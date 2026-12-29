// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Policy-hook contract (service spec §4.1/§4.4): shapes and declarations are checked before a
//! transform commits. The effective violation policy decides whether the batch is rejected
//! (`fail`), committed with records (`warn`) or diverted to `urn:graph:quarantine`.

use crate::discover::{PolicyMode, Validation, ViolationPolicy};
use crate::model::{GraphName, Quad, Term};
use crate::pack::SHAPES_GRAPH;
use crate::query::{self, now_rfc3339};
use crate::store::{Store, TransformRequest};
use crate::transform;
use std::collections::HashSet;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const QUARANTINE_GRAPH: &str = "urn:graph:quarantine";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub shape: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyOutcome {
    Allow,
    Warn(Vec<Violation>),
    /// The batch is kept out of target graphs and written to `urn:graph:quarantine`.
    Quarantine(Vec<Violation>),
    Reject(Vec<Violation>),
    /// The hook could not read its validation input; the transform must not commit.
    Fault(String),
}

impl PolicyOutcome {
    /// Whether the transform may commit: `warn` and `quarantine` commit, `reject` does not.
    pub fn may_commit(&self) -> bool {
        matches!(self, Self::Allow | Self::Warn(_) | Self::Quarantine(_))
    }
}

pub trait PolicyHook: Send + Sync {
    fn check(&self, request: &TransformRequest<'_>) -> PolicyOutcome;
}

/// Declared-term and SHACL checks over the installed pack, under the effective policy.
pub struct PolicyChecks<'a> {
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
    installation: ViolationPolicy,
    requested: ViolationPolicy,
    validation: Validation,
}

impl<'a> PolicyChecks<'a> {
    pub fn new(
        store: &'a (dyn Store + Send + Sync),
        mode: PolicyMode,
        installation: ViolationPolicy,
        requested: ViolationPolicy,
        validation: Validation,
    ) -> Self {
        Self {
            store,
            mode,
            installation,
            requested,
            validation,
        }
    }
}

impl PolicyHook for PolicyChecks<'_> {
    fn check(&self, request: &TransformRequest<'_>) -> PolicyOutcome {
        // The trust boundary fails closed: an unreadable validation input is never an allow.
        let quads = match self.store.snapshot().and_then(|snapshot| snapshot.quads()) {
            Ok(quads) => quads,
            Err(error) => return PolicyOutcome::Fault(error.to_string()),
        };
        let effective = self.requested.bounded_by(self.installation);

        let declared = query::declarations(&quads);
        let mut violations = declared_term_violations(&declared, request.add);
        let strict_undeclared = self.mode == PolicyMode::Strict && !violations.is_empty();
        // A declared predicate given an object of the wrong kind is a structural error, not a
        // vocabulary policy: it rejects under `fail` in every mode.
        let range_violations = range_kind_violations(&declared, request.add);
        let declared_failure = strict_undeclared || !range_violations.is_empty();
        violations.extend(range_violations);

        let shapes: Vec<Quad> = quads
            .iter()
            .filter(|quad| is_graph(quad, SHAPES_GRAPH))
            .cloned()
            .collect();
        if shapes.is_empty() && self.validation != Validation::Unvalidated {
            // The installation says shapes were checked; an empty shapes graph means the
            // configuration is gone. Never fall through to an unchecked commit.
            return PolicyOutcome::Fault(
                "the installation reports shapes but urn:graph:shapes is empty".to_owned(),
            );
        }
        let mut shape_failure = false;
        if !shapes.is_empty() {
            let mut data = match current_data(self.store, &quads) {
                Ok(data) => data,
                Err(error) => return PolicyOutcome::Fault(error),
            };
            data.extend_from_slice(request.add);
            match crate::validation::validate(&shapes, &data) {
                Ok(crate::validation::Report::Violations(found)) => {
                    shape_failure = true;
                    violations.extend(found.iter().map(shape_violation));
                }
                Ok(_) => {}
                Err(error) => return PolicyOutcome::Fault(error.to_string()),
            }
        }

        if violations.is_empty() {
            return PolicyOutcome::Allow;
        }
        if effective == ViolationPolicy::Fail && (declared_failure || shape_failure) {
            return PolicyOutcome::Reject(violations);
        }
        match effective {
            ViolationPolicy::Warn => PolicyOutcome::Warn(violations),
            ViolationPolicy::Quarantine => PolicyOutcome::Quarantine(violations),
            ViolationPolicy::Fail => {
                // Lenient undeclared terms are accepted-and-flagged (§4.4).
                PolicyOutcome::Warn(violations)
            }
        }
    }
}

fn declared_term_violations(declared: &query::Declarations, add: &[Quad]) -> Vec<Violation> {
    let mut violations = Vec::new();
    for quad in add {
        let predicate = quad.predicate.as_str();
        if !query::is_builtin(predicate) && !declared.properties.contains(predicate) {
            violations.push(Violation {
                shape: "undeclared-predicate".into(),
                detail: format!("transform uses undeclared predicate <{predicate}>"),
            });
        }
        if predicate == RDF_TYPE
            && let Term::NamedNode(class) = &quad.object
            && !query::is_builtin(class.as_str())
            && !declared.classes.contains(class.as_str())
        {
            violations.push(Violation {
                shape: "undeclared-class".into(),
                detail: format!("transform uses undeclared class <{}>", class.as_str()),
            });
        }
    }
    violations
}

/// The `rdfs:range` kind check (#101 W2): a literal where the pack declares a class, or a resource
/// where it declares a datatype, is refused by name. Domain is not checked: RDF subjects are never
/// literals, so the only meaningful domain check is class membership, which is inference.
fn range_kind_violations(declared: &query::Declarations, add: &[Quad]) -> Vec<Violation> {
    let mut violations = Vec::new();
    for quad in add {
        let Some(ranges) = declared.ranges.get(quad.predicate.as_str()) else {
            continue;
        };
        let datatype = ranges.iter().all(|range| is_datatype(range));
        let class = ranges.iter().all(|range| !is_datatype(range));
        if datatype == class {
            // No range, or mixed datatype/class ranges: an OWL intersection, which is inference.
            continue;
        }
        let literal = matches!(quad.object, Term::Literal(_));
        if (datatype && !literal) || (class && literal) {
            let expected = if datatype { "a literal" } else { "a resource" };
            violations.push(Violation {
                shape: "range-mismatch".into(),
                detail: format!(
                    "transform asserts <{}> with an object that is not {expected}, against its \
                     declared range {ranges:?}",
                    quad.predicate.as_str()
                ),
            });
        }
    }
    violations
}

fn is_datatype(iri: &str) -> bool {
    iri.starts_with("http://www.w3.org/2001/XMLSchema#")
        || iri == "http://www.w3.org/2000/01/rdf-schema#Literal"
}

/// A shape-derived violation keeps the fields §4.4 requires in the record.
fn shape_violation(violation: &crate::validation::Violation) -> Violation {
    Violation {
        shape: violation.shape.clone(),
        detail: format!(
            "path <{}>, focus <{}>, value <{}>, component <{}>: {}",
            violation.path.as_deref().unwrap_or(""),
            violation.focus,
            violation.value.as_deref().unwrap_or(""),
            violation.component,
            violation.message
        ),
    }
}

/// The data a default read sees (current, service graphs excluded), before the batch is added.
fn current_data(store: &dyn Store, quads: &[Quad]) -> Result<Vec<Quad>, String> {
    let provenance: Vec<Quad> = quads
        .iter()
        .filter(|quad| is_graph(quad, PROVENANCE_GRAPH))
        .cloned()
        .collect();
    let folded =
        transform::folded_assertions(store, &now_rfc3339()).map_err(|error| error.to_string())?;
    let current: HashSet<Quad> = folded
        .into_iter()
        .filter(|assertion| assertion.current)
        .filter_map(|assertion| assertion.quad)
        .collect();
    let managed = query::managed_quads(&provenance);
    Ok(quads
        .iter()
        .filter(|quad| !is_service_graph(quad))
        .filter(|quad| !managed.contains(quad) || current.contains(quad))
        .cloned()
        .collect())
}

fn is_graph(quad: &Quad, graph: &str) -> bool {
    quad.graph_name
        == GraphName::NamedNode(crate::model::NamedNode::new(graph).expect("static IRI"))
}

fn is_service_graph(quad: &Quad) -> bool {
    is_graph(quad, PROVENANCE_GRAPH)
        || is_graph(quad, SHAPES_GRAPH)
        || is_graph(quad, QUARANTINE_GRAPH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Declarations;
    use std::collections::{HashMap, HashSet};

    fn declared(ranges: &[(&str, &str)]) -> Declarations {
        let mut map: HashMap<String, HashSet<String>> = HashMap::new();
        for (predicate, range) in ranges {
            map.entry((*predicate).to_owned())
                .or_default()
                .insert((*range).to_owned());
        }
        Declarations {
            classes: HashSet::new(),
            properties: HashSet::new(),
            ranges: map,
        }
    }

    fn quad(predicate: &str, object: Term) -> Quad {
        Quad::new(
            crate::model::NamedNode::new("urn:ex:s").expect("IRI"),
            crate::model::NamedNode::new(predicate).expect("IRI"),
            object,
            GraphName::DefaultGraph,
        )
    }

    fn iri(value: &str) -> Term {
        Term::NamedNode(crate::model::NamedNode::new(value).expect("IRI"))
    }

    fn literal() -> Term {
        Term::Literal(crate::model::Literal::new_simple_literal("x"))
    }

    #[test]
    fn a_class_range_refuses_a_literal_and_allows_a_resource() {
        let rules = declared(&[("urn:ex:p", "urn:ex:Class")]);
        assert!(
            range_kind_violations(&rules, &[quad("urn:ex:p", iri("urn:ex:o"))]).is_empty(),
            "a resource under a class range is fine"
        );
        let violations = range_kind_violations(&rules, &[quad("urn:ex:p", literal())]);
        assert_eq!(
            violations.len(),
            1,
            "a literal under a class range is refused"
        );
        assert_eq!(violations[0].shape, "range-mismatch");
        assert!(
            violations[0].detail.contains("urn:ex:p"),
            "{}",
            violations[0].detail
        );
    }

    #[test]
    fn a_datatype_range_refuses_a_resource_and_allows_a_literal() {
        let rules = declared(&[("urn:ex:p", "http://www.w3.org/2001/XMLSchema#string")]);
        let violations = range_kind_violations(&rules, &[quad("urn:ex:p", iri("urn:ex:o"))]);
        assert_eq!(
            violations.len(),
            1,
            "a resource under a datatype range is refused"
        );
        assert!(
            range_kind_violations(&rules, &[quad("urn:ex:p", literal())]).is_empty(),
            "a literal under a datatype range is fine"
        );
    }

    #[test]
    fn a_mixed_range_is_not_kind_checked_and_an_undeclared_predicate_is_skipped() {
        let mixed = declared(&[
            ("urn:ex:p", "urn:ex:Class"),
            ("urn:ex:p", "http://www.w3.org/2001/XMLSchema#string"),
        ]);
        assert!(
            range_kind_violations(&mixed, &[quad("urn:ex:p", literal())]).is_empty(),
            "mixed ranges are an OWL intersection, which is inference"
        );
        let none = declared(&[]);
        assert!(range_kind_violations(&none, &[quad("urn:ex:q", literal())]).is_empty());
    }
}
