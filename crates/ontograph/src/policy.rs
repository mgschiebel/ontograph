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

        let mut violations = declared_term_violations(&quads, request.add);
        let strict_undeclared = self.mode == PolicyMode::Strict && !violations.is_empty();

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
        if effective == ViolationPolicy::Fail && (strict_undeclared || shape_failure) {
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

fn declared_term_violations(quads: &[Quad], add: &[Quad]) -> Vec<Violation> {
    let declared = query::declarations(quads);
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
