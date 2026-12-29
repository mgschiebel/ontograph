// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `schema` over a loaded pack (#101 W4): the declared classes and properties of the attach set,
//! one fact per term with its kind and its `rdfs:domain`/`rdfs:range`, so a skill can learn the
//! vocabulary without being refused by strict mode first.
//!
//! Reads the same current assertion view as `describe` (#35/ADR-0003) and pages through the one
//! shared page store. A store with no declarations is `no_results`, never an error; data the store
//! cannot cite is the typed `Uncited` refusal, never an `ok` with zero citations.

use crate::describe::{citations, statement_text};
use crate::model::{GraphName, NamedNode, Quad, Term};
use crate::query::{
    QueryError, ReadView, citation_for, ensure_scope_citable, is_service_graph, managed_quads,
    view_for,
};
use crate::response::{Completeness, ExtractionTrust, Fact, Status, ToolResponse};
use crate::scope::Scope;
use crate::store::Store;
use std::collections::{BTreeMap, HashSet};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_PROPERTY: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property";
const RDFS_CLASS: &str = "http://www.w3.org/2000/01/rdf-schema#Class";
const RDFS_DOMAIN: &str = "http://www.w3.org/2000/01/rdf-schema#domain";
const RDFS_RANGE: &str = "http://www.w3.org/2000/01/rdf-schema#range";
const OWL_CLASS: &str = "http://www.w3.org/2002/07/owl#Class";
const OWL_OBJECT_PROPERTY: &str = "http://www.w3.org/2002/07/owl#ObjectProperty";
const OWL_DATATYPE_PROPERTY: &str = "http://www.w3.org/2002/07/owl#DatatypeProperty";
const OWL_ANNOTATION_PROPERTY: &str = "http://www.w3.org/2002/07/owl#AnnotationProperty";
const OWL_FUNCTIONAL_PROPERTY: &str = "http://www.w3.org/2002/07/owl#FunctionalProperty";
const OWL_INVERSE_FUNCTIONAL_PROPERTY: &str =
    "http://www.w3.org/2002/07/owl#InverseFunctionalProperty";
const OWL_TRANSITIVE_PROPERTY: &str = "http://www.w3.org/2002/07/owl#TransitiveProperty";
const OWL_SYMMETRIC_PROPERTY: &str = "http://www.w3.org/2002/07/owl#SymmetricProperty";

const PROVENANCE_GRAPH: &str = "urn:graph:provenance";

/// The declared vocabulary of the attach set, at the current state or pinned to a commit.
///
/// # Errors
/// `QueryErrorKind::Store` when no snapshot can be read; `QueryErrorKind::Uncited` naming the
/// graph when a term comes from a graph the store cannot cite.
pub fn schema(
    store: &dyn Store,
    scope: &Scope,
    pin: Option<&crate::asof::Pin>,
) -> Result<ToolResponse, QueryError> {
    let ReadView {
        all,
        assertions,
        folded,
        ..
    } = view_for(store, pin)?;
    let provenance_graph =
        GraphName::NamedNode(NamedNode::new(PROVENANCE_GRAPH).expect("static IRI is absolute"));
    let provenance: Vec<Quad> = all
        .iter()
        .filter(|quad| quad.graph_name == provenance_graph)
        .cloned()
        .collect();
    let current: HashSet<Quad> = folded
        .iter()
        .filter(|assertion| assertion.current)
        .filter_map(|assertion| assertion.quad.clone())
        .collect();
    let managed = managed_quads(&provenance);
    ensure_scope_citable(scope, &all, &provenance, &assertions)?;
    let data: Vec<Quad> = all
        .into_iter()
        .filter(|quad| !is_service_graph(quad))
        .filter(|quad| !managed.contains(quad) || current.contains(quad))
        .collect();
    let data = scope.filter(data);

    // One record per declared term: its kind triples and its domain/range triples, all from the
    // current attach-scoped view, in deterministic order.
    let mut declarations: BTreeMap<String, Vec<Quad>> = BTreeMap::new();
    for quad in &data {
        if quad.predicate.as_str() != RDF_TYPE {
            continue;
        }
        let (Some(subject), Term::NamedNode(kind)) = (named_subject(&quad.subject), &quad.object)
        else {
            continue;
        };
        if is_term_kind(kind.as_str()) {
            declarations
                .entry(subject.to_owned())
                .or_default()
                .push(quad.clone());
        }
    }
    for quad in &data {
        if !matches!(quad.predicate.as_str(), RDFS_DOMAIN | RDFS_RANGE) {
            continue;
        }
        let Some(subject) = named_subject(&quad.subject) else {
            continue;
        };
        if let Some(support) = declarations.get_mut(subject) {
            support.push(quad.clone());
        }
    }

    let terms: Vec<String> = declarations.keys().cloned().collect();
    let mut facts = Vec::with_capacity(declarations.len());
    let mut support: Vec<Quad> = Vec::new();
    for quads in declarations.values() {
        let mut statements: Vec<(u8, String)> = quads
            .iter()
            .map(|quad| {
                let rank = match quad.predicate.as_str() {
                    RDF_TYPE => 0,
                    RDFS_DOMAIN => 1,
                    _ => 2,
                };
                (rank, statement_text(quad))
            })
            .collect();
        statements.sort();
        statements.dedup();
        let mut trust = ExtractionTrust::Curated;
        for quad in quads {
            if citation_for(quad, &provenance, &assertions)?.extraction_trust
                == ExtractionTrust::MachineExtracted
            {
                trust = ExtractionTrust::MachineExtracted;
            }
        }
        support.extend(quads.iter().cloned());
        facts.push(Fact {
            text: statements
                .into_iter()
                .map(|(_, text)| text)
                .collect::<Vec<_>>()
                .join(" ; "),
            extraction_trust: trust,
        });
    }
    let citations = citations(&support, &provenance, &assertions)?;

    let total_matches = facts.len();
    let returned = facts.len();
    Ok(ToolResponse {
        meta: None,
        status: if returned == 0 {
            Status::NoResults
        } else {
            Status::Ok
        },
        facts,
        citations,
        path: Vec::new(),
        ontology_terms: terms,
        completeness: Completeness {
            returned,
            offset: 0,
            total_matches,
            remaining: 0,
            complete: true,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: None,
        },
    })
}

fn named_subject(subject: &oxrdf::NamedOrBlankNode) -> Option<&str> {
    match subject {
        oxrdf::NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        oxrdf::NamedOrBlankNode::BlankNode(_) => None,
    }
}

fn is_term_kind(kind: &str) -> bool {
    matches!(
        kind,
        RDFS_CLASS
            | OWL_CLASS
            | RDF_PROPERTY
            | OWL_OBJECT_PROPERTY
            | OWL_DATATYPE_PROPERTY
            | OWL_ANNOTATION_PROPERTY
            | OWL_FUNCTIONAL_PROPERTY
            | OWL_INVERSE_FUNCTIONAL_PROPERTY
            | OWL_TRANSITIVE_PROPERTY
            | OWL_SYMMETRIC_PROPERTY
    )
}
