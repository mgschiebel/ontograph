// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `explain` (#59, service spec §2.3/§3.2/§3.3/§5; ADR-0003/ADR-0004/ADR-0005).
//!
//! Provenance for a node, an assertion or a path: the PROV-O derivation that generated a
//! statement, the activity and actor that produced it, and the ADR-0005 validity and extraction
//! trust terms — each returned as a fact with its own citation, never as an uncited text blob.
//! A path answer is `trace`'s path, because it is the same walk. An unknown entity is
//! `no_results`, not an error and not `no_path`.

use crate::describe::term_text;
use crate::model::{GraphName, NamedNode, Quad, Term};
use crate::query::{
    AssertionStatus, QueryError, QueryErrorKind, ReadView, citation_for, ensure_scope_citable,
    graph_text, is_service_graph, view_for,
};
use crate::response::{Citation, Completeness, ExtractionTrust, Fact, Status, ToolResponse};
use crate::scope::Scope;
use crate::store::Store;
use crate::trace;
use oxrdf::NamedOrBlankNode;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";

const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const DEFAULT_GRAPH: &str = "urn:graph:default";

const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";
const TG_EXTRACTION_TRUST: &str = "urn:tg:extractionTrust";
const TG_APPROVES: &str = "urn:tg:approves";

/// Explain one node/assertion IRI, or a path out of one entity.
///
/// # Errors
/// `QueryErrorKind::Store` when no snapshot can be read; `QueryErrorKind::Unsupported` when the
/// arguments name no unique subject; `QueryErrorKind::Uncited` when a fact cannot be cited
/// (ADR-0004; an approval is cited from the graph its own data quad lives in).
pub fn explain(
    store: &dyn Store,
    iri: Option<&str>,
    from: Option<&str>,
) -> Result<ToolResponse, QueryError> {
    explain_in(store, iri, from, &Scope::default(), None)
}

/// `explain` over an explicit attach set (#86) and, when `pin` is set, at a pinned commit.
pub fn explain_in(
    store: &dyn Store,
    iri: Option<&str>,
    from: Option<&str>,
    scope: &Scope,
    pin: Option<&crate::asof::Pin>,
) -> Result<ToolResponse, QueryError> {
    let view = view_for(store, pin)?;
    match (iri, from) {
        // A direct assertion IRI is a provenance record, read by IRI and not scoped by the attach
        // set; #87 scopes provenance reads themselves.
        (Some(iri), None) => explain_iri(&view, iri, scope),
        (None, Some(from)) => {
            let response = trace::trace_in(store, Some(from), None, scope, pin)?;
            // `trace` calls an existing entity with no sanctioned path `no_path`; `explain`
            // reserves that for a real gap and answers `no_results` when the entity is unknown.
            if response.status == Status::NoPath && !has_entity(&view, from, scope) {
                Ok(empty())
            } else {
                Ok(response)
            }
        }
        (Some(_), Some(_)) => Err(refusal(
            "explain takes either `iri` or `from`, not both",
            "pass `{\"iri\": \"<iri>\"}` for a node or assertion, or `{\"from\": \"<iri>\"}` for a path",
        )),
        (None, None) => Err(refusal(
            "explain needs a subject",
            "pass `{\"iri\": \"<iri>\"}` for a node or assertion, or `{\"from\": \"<iri>\"}` for a path",
        )),
    }
}

/// Whether any data graph mentions `iri` as a subject or object.
fn has_entity(view: &ReadView, iri: &str, scope: &Scope) -> bool {
    let node = Term::NamedNode(named(iri));
    view.all.iter().any(|quad| {
        !is_service_graph(quad)
            && scope.contains(&graph_text(&quad.graph_name))
            && (Term::from(quad.subject.clone()) == node || quad.object == node)
    })
}

fn explain_iri(view: &ReadView, iri: &str, scope: &Scope) -> Result<ToolResponse, QueryError> {
    let Ok(name) = NamedNode::new(iri) else {
        return Ok(empty());
    };
    let ReadView {
        all,
        assertions,
        folded,
        ..
    } = view;
    let provenance_graph =
        GraphName::NamedNode(NamedNode::new(PROVENANCE_GRAPH).expect("static IRI is absolute"));
    let provenance: Vec<Quad> = all
        .iter()
        .filter(|quad| quad.graph_name == provenance_graph)
        .cloned()
        .collect();

    // `assertions` lists every recorded assertion (a later commit's as not-current, for citation
    // selection); `folded` is only what exists at this read. A record of a later commit is in the
    // first but not the second, so it is not an assertion this read can explain (#55, #92).
    if folded.iter().any(|assertion| assertion.iri == iri) && is_assertion(&provenance, &name) {
        return explain_assertion(&provenance, assertions, folded, iri);
    }
    ensure_scope_citable(scope, all, &provenance, assertions)?;
    explain_node(folded, &provenance, assertions, &name, scope)
}

/// A managed assertion is a reified `rdf:Statement` in `urn:graph:provenance`.
fn is_assertion(provenance: &[Quad], iri: &NamedNode) -> bool {
    provenance.iter().any(|quad| {
        subject_is(quad, iri)
            && quad.predicate.as_str() == RDF_TYPE
            && matches!(&quad.object, Term::NamedNode(kind) if kind.as_str() == RDF_STATEMENT)
    })
}

/// One reified assertion's provenance terms, as the explain answer reports them.
struct Record {
    assertion: String,
    subject: Term,
    predicate: NamedNode,
    object: Term,
    graph: GraphName,
    assertor: String,
    valid_from: Option<String>,
    valid_to: Option<String>,
    activity: Option<String>,
    trust: ExtractionTrust,
}

fn record(provenance: &[Quad], assertion: &str) -> Option<Record> {
    let statement = NamedNode::new(assertion).ok()?;
    let statement_term = Term::NamedNode(statement);
    let about: Vec<&Quad> = provenance
        .iter()
        .filter(|quad| Term::from(quad.subject.clone()) == statement_term)
        .collect();
    let field = |predicate: &str| {
        about
            .iter()
            .find(|quad| quad.predicate.as_str() == predicate)
            .map(|quad| quad.object.clone())
    };
    let subject = field(RDF_SUBJECT)?;
    let Term::NamedNode(predicate) = field(RDF_PREDICATE)? else {
        return None;
    };
    let object = field(RDF_OBJECT)?;
    let graph = match field(DCTERMS_IS_PART_OF)? {
        Term::NamedNode(node) if node.as_str() == DEFAULT_GRAPH => GraphName::DefaultGraph,
        Term::NamedNode(node) => GraphName::NamedNode(node),
        _ => return None,
    };
    let Term::NamedNode(assertor) = field(PROV_ATTRIBUTED_TO)? else {
        return None;
    };
    Some(Record {
        assertion: assertion.to_owned(),
        subject,
        predicate,
        object,
        graph,
        assertor: assertor.as_str().to_owned(),
        valid_from: literal_at(&about, TG_VALID_FROM),
        valid_to: literal_at(&about, TG_VALID_TO),
        activity: match field(PROV_GENERATED_BY) {
            Some(Term::NamedNode(activity)) => Some(activity.as_str().to_owned()),
            _ => None,
        },
        trust: field(TG_EXTRACTION_TRUST)
            .and_then(|term| match term {
                Term::Literal(literal) => Some(literal.value().to_owned()),
                _ => None,
            })
            .map(|value| match value.as_str() {
                "machine-extracted" => ExtractionTrust::MachineExtracted,
                _ => ExtractionTrust::Curated,
            })
            .unwrap_or(ExtractionTrust::Curated),
    })
}

fn literal_at(about: &[&Quad], predicate: &str) -> Option<String> {
    about
        .iter()
        .find(|quad| quad.predicate.as_str() == predicate)
        .and_then(|quad| match &quad.object {
            Term::Literal(literal) => Some(literal.value().to_owned()),
            _ => None,
        })
}

fn explain_assertion(
    provenance: &[Quad],
    assertions: &AssertionStatus,
    folded: &[crate::transform::FoldedAssertion],
    iri: &str,
) -> Result<ToolResponse, QueryError> {
    let Some(found) = record(provenance, iri) else {
        return Ok(empty());
    };
    let Some(data) = data_quad(&found) else {
        return Ok(empty());
    };
    let citation = citation_for(&data, provenance, assertions)?;
    let mut facts = Vec::new();
    let mut citations = Vec::new();

    // The derivation itself: the statement, the activity that generated it, the actor and the
    // ADR-0005 validity terms, each carried by the assertion's own citation.
    facts.push(Fact {
        text: statement_text(&found),
        extraction_trust: found.trust,
    });
    citations.push(citation.clone());
    if let Some(activity) = &found.activity {
        facts.push(Fact {
            text: format!(
                "{} prov:generated {}",
                term_text(&Term::NamedNode(named(activity))),
                term_text(&Term::NamedNode(named(iri)))
            ),
            extraction_trust: ExtractionTrust::Curated,
        });
        citations.push(citation.clone());
    }
    facts.push(Fact {
        text: format!(
            "{} prov:wasAttributedTo {}",
            term_text(&Term::NamedNode(named(iri))),
            term_text(&Term::NamedNode(named(&found.assertor)))
        ),
        extraction_trust: ExtractionTrust::Curated,
    });
    citations.push(citation.clone());
    facts.push(Fact {
        text: validity_text(&found),
        extraction_trust: ExtractionTrust::Curated,
    });
    citations.push(citation.clone());

    // Approval is its own dated assertion (ADR-0005); cite it by its own assertor and validity.
    // Only approvals this read can see: at a pin, an approval recorded by a later commit is not
    // part of the answer (#92).
    for approval in approvals_for(provenance, iri)
        .into_iter()
        .filter(|approval| folded.iter().any(|assertion| assertion.iri == *approval))
    {
        let Some(approval_record) = record(provenance, &approval) else {
            continue;
        };
        // ADR-0005 item 3: the approval's data quad is cited from the graph it asserts into,
        // never from the approved assertion's graph binding.
        let Some(approval_data) = data_quad(&approval_record) else {
            continue;
        };
        let approval_citation = citation_for(&approval_data, provenance, assertions)?;
        facts.push(Fact {
            text: format!(
                "{} <{}> {} [approval assertion {}; {}; generated by {}]",
                term_text(&approval_record.subject),
                TG_APPROVES,
                term_text(&approval_record.object),
                term_text(&Term::NamedNode(named(&approval_record.assertion))),
                validity_text(&approval_record),
                approval_record
                    .activity
                    .as_deref()
                    .map(|activity| term_text(&Term::NamedNode(named(activity))))
                    .unwrap_or_default()
            ),
            extraction_trust: approval_record.trust,
        });
        citations.push(approval_citation);
    }

    Ok(envelope(Status::Ok, facts, citations))
}

/// The approval assertion whose object is `approved`: found by the predicate/object, never by a
/// subject spelling (ADR-0005 leaves the subject open).
fn approvals_for(provenance: &[Quad], approved: &str) -> Vec<String> {
    let approved_term = Term::NamedNode(named(approved));
    let approves = Term::NamedNode(named(TG_APPROVES));
    let statement_kind = Term::NamedNode(named(RDF_STATEMENT));
    provenance
        .iter()
        .filter(|quad| quad.predicate.as_str() == RDF_TYPE && quad.object == statement_kind)
        .filter_map(|quad| match Term::from(quad.subject.clone()) {
            Term::NamedNode(assertion) => Some(assertion),
            _ => None,
        })
        .filter(|assertion| {
            let statement = Term::NamedNode(assertion.clone());
            let about = |predicate: &str, object: &Term| {
                provenance.iter().any(|quad| {
                    Term::from(quad.subject.clone()) == statement
                        && quad.predicate.as_str() == predicate
                        && quad.object == *object
                })
            };
            about(RDF_PREDICATE, &approves) && about(RDF_OBJECT, &approved_term)
        })
        .map(|assertion| assertion.as_str().to_owned())
        .collect()
}

fn explain_node(
    folded: &[crate::transform::FoldedAssertion],
    provenance: &[Quad],
    assertions: &AssertionStatus,
    node: &NamedNode,
    scope: &Scope,
) -> Result<ToolResponse, QueryError> {
    let node_term = Term::NamedNode(node.clone());
    let provenance_graph =
        GraphName::NamedNode(NamedNode::new(PROVENANCE_GRAPH).expect("static IRI is absolute"));
    let mut facts = Vec::new();
    let mut citations = Vec::new();
    for assertion in folded.iter().filter(|assertion| assertion.current) {
        let Some(quad) = &assertion.quad else {
            continue;
        };
        if quad.graph_name == provenance_graph
            || !scope.contains(&graph_text(&quad.graph_name))
            || (Term::from(quad.subject.clone()) != node_term && quad.object != node_term)
        {
            continue;
        }
        let Some(found) = record(provenance, &assertion.iri) else {
            continue;
        };
        let Some(data) = data_quad(&found) else {
            continue;
        };
        let citation = citation_for(&data, provenance, assertions)?;
        facts.push(Fact {
            text: statement_text(&found),
            extraction_trust: found.trust,
        });
        citations.push(citation.clone());
        if let Some(activity) = &found.activity {
            facts.push(Fact {
                text: format!(
                    "{} prov:generated {}",
                    term_text(&Term::NamedNode(named(activity))),
                    term_text(&Term::NamedNode(named(&assertion.iri)))
                ),
                extraction_trust: ExtractionTrust::Curated,
            });
            citations.push(citation.clone());
        }
        facts.push(Fact {
            text: format!(
                "{} prov:wasAttributedTo {}",
                term_text(&Term::NamedNode(named(&assertion.iri))),
                term_text(&Term::NamedNode(named(&found.assertor)))
            ),
            extraction_trust: ExtractionTrust::Curated,
        });
        citations.push(citation.clone());
        facts.push(Fact {
            text: validity_text(&found),
            extraction_trust: ExtractionTrust::Curated,
        });
        citations.push(citation);
    }

    if facts.is_empty() {
        return Ok(empty());
    }
    Ok(envelope(Status::Ok, facts, citations))
}

fn statement_text(record: &Record) -> String {
    format!(
        "{} <{}> {}",
        term_text(&record.subject),
        record.predicate.as_str(),
        term_text(&record.object)
    )
}

fn validity_text(record: &Record) -> String {
    format!(
        "{} urn:tg:validFrom {} ; urn:tg:validTo {}",
        term_text(&Term::NamedNode(named(&record.assertion))),
        record
            .valid_from
            .as_deref()
            .map(
                |from| term_text(&Term::Literal(crate::model::Literal::new_simple_literal(
                    from
                )))
            )
            .unwrap_or_else(|| "none".to_owned()),
        record
            .valid_to
            .as_deref()
            .map(
                |to| term_text(&Term::Literal(crate::model::Literal::new_simple_literal(
                    to
                )))
            )
            .unwrap_or_else(|| "none".to_owned()),
    )
}

/// Reconstruct the data quad a reified assertion describes, to reuse the one citation selector.
fn data_quad(record: &Record) -> Option<Quad> {
    let subject = match &record.subject {
        Term::NamedNode(node) => NamedOrBlankNode::NamedNode(node.clone()),
        Term::BlankNode(node) => NamedOrBlankNode::BlankNode(node.clone()),
        // A literal subject is not an RDF statement; a malformed record yields no citation.
        Term::Literal(_) => return None,
    };
    Some(Quad::new(
        subject,
        record.predicate.clone(),
        record.object.clone(),
        record.graph.clone(),
    ))
}

fn subject_is(quad: &Quad, iri: &NamedNode) -> bool {
    Term::from(quad.subject.clone()) == Term::NamedNode(iri.clone())
}

fn named(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("IRIs assembled here are absolute")
}

fn refusal(message: impl Into<String>, hint: &str) -> QueryError {
    QueryError::new(QueryErrorKind::Unsupported, message, Some(hint.to_owned()))
}

fn empty() -> ToolResponse {
    envelope(Status::NoResults, Vec::new(), Vec::new())
}

fn envelope(status: Status, facts: Vec<Fact>, citations: Vec<Citation>) -> ToolResponse {
    let returned = facts.len().max(citations.len());
    ToolResponse {
        meta: None,
        status,
        facts,
        citations,
        path: Vec::new(),
        ontology_terms: Vec::new(),
        completeness: Completeness {
            returned,
            offset: 0,
            total_matches: returned,
            remaining: 0,
            complete: true,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: None,
        },
    }
}
