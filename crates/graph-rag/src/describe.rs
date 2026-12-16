//! `describe` over a loaded pack (#47, service spec §3.2–3.3, ADR-0004).
//!
//! The deep view the compact discover manifest deliberately omits: one class or predicate's
//! instances/predicate uses as facts, the properties a class's instances use or a predicate's
//! domain/range, and the graph-level pack citation of each graph the facts were read from.
//! Facts come from the current assertion view (#35/ADR-0003), so a retracted row is neither
//! counted nor cited. A term the graph knows nothing about is `no_results`, never an error; data
//! the store cannot cite is the typed `Uncited` refusal, never an `ok` with zero citations.

use crate::model::{GraphName, NamedNode, Quad, Term};
use crate::query::{
    AssertionStatus, QueryError, QueryErrorKind, citation_for, ensure_scope_citable,
    is_service_graph, managed_quads, now_rfc3339, store_error,
};
use crate::response::{Citation, Completeness, ExtractionTrust, Fact, Status, ToolResponse};
use crate::scope::Scope;
use crate::store::Store;
use crate::transform;
use std::collections::{BTreeMap, BTreeSet, HashSet};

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

/// Describe one class or predicate by absolute IRI. Unknown terms answer `no_results`.
///
/// # Errors
/// `QueryErrorKind::Store` when no snapshot can be read; `QueryErrorKind::Uncited` naming the
/// graph when a fact comes from a graph the store cannot cite.
pub fn describe(store: &dyn Store, term: &str) -> Result<ToolResponse, QueryError> {
    describe_in(store, term, &Scope::default())
}

/// `describe` over an explicit attach set (#86).
pub fn describe_in(
    store: &dyn Store,
    term: &str,
    scope: &Scope,
) -> Result<ToolResponse, QueryError> {
    let Ok(name) = NamedNode::new(term) else {
        return Ok(empty());
    };
    let snapshot = store.snapshot().map_err(store_error)?;
    let all = snapshot.quads().map_err(store_error)?;
    let provenance_graph =
        GraphName::NamedNode(NamedNode::new(PROVENANCE_GRAPH).expect("static IRI is absolute"));
    let provenance: Vec<Quad> = all
        .iter()
        .filter(|quad| quad.graph_name == provenance_graph)
        .cloned()
        .collect();
    // The same current-assertion read as `query::execute` (#35): a retracted managed row leaves
    // the data, and the fold's state is what `citation_for` selects a citation from.
    let folded = transform::folded_assertions(store, &now_rfc3339())
        .map_err(|error| QueryError::new(QueryErrorKind::Store, error.to_string(), None))?;
    let current: HashSet<Quad> = folded
        .iter()
        .filter(|assertion| assertion.current)
        .filter_map(|assertion| assertion.quad.clone())
        .collect();
    let assertions: AssertionStatus = folded
        .into_iter()
        .map(|assertion| (assertion.iri, (assertion.current, assertion.order)))
        .collect();
    let managed = managed_quads(&provenance);
    // Provenance is service structure, not the data a class or predicate describes.
    ensure_scope_citable(scope, &all, &provenance, &assertions)?;
    let data: Vec<Quad> = all
        .into_iter()
        .filter(|quad| !is_service_graph(quad))
        .filter(|quad| !managed.contains(quad) || current.contains(quad))
        .collect();
    let data = scope.filter(data);
    let term_node = Term::NamedNode(name.clone());

    let mut instances: Vec<Term> = data
        .iter()
        .filter(|quad| quad.predicate.as_str() == RDF_TYPE && quad.object == term_node)
        .map(|quad| Term::from(quad.subject.clone()))
        .collect();
    instances.sort_by_key(term_text);
    instances.dedup();
    let declared_class = data.iter().any(|quad| {
        is_about(quad, &term_node)
            && quad.predicate.as_str() == RDF_TYPE
            && matches!(&quad.object, Term::NamedNode(kind) if matches!(kind.as_str(), RDFS_CLASS | OWL_CLASS))
    });
    if declared_class || !instances.is_empty() {
        let mut properties = BTreeSet::new();
        let mut support = Vec::new();
        let mut facts = Vec::new();
        for instance in &instances {
            let statements: Vec<&Quad> = data
                .iter()
                .filter(|quad| Term::from(quad.subject.clone()) == *instance)
                .collect();
            properties.extend(
                statements
                    .iter()
                    .map(|quad| quad.predicate.as_str().to_owned()),
            );
            support.extend(statements.iter().map(|quad| (*quad).clone()));
            // ADR-0005 item 5: any machine-extracted constituent makes the aggregate so; the
            // fact is curated only when every constituent is.
            let mut trust = ExtractionTrust::Curated;
            for quad in &statements {
                if citation_for(quad, &provenance, &assertions)?.extraction_trust
                    == ExtractionTrust::MachineExtracted
                {
                    trust = ExtractionTrust::MachineExtracted;
                }
            }
            facts.push(fact(
                statements
                    .iter()
                    .map(|quad| statement_text(quad))
                    .collect::<Vec<_>>()
                    .join(" ; "),
                trust,
            ));
        }
        return Ok(envelope(
            Status::Ok,
            facts,
            citations(&support, &provenance, &assertions)?,
            properties.into_iter().collect(),
            instances.len(),
        ));
    }

    let uses: Vec<&Quad> = data.iter().filter(|quad| quad.predicate == name).collect();
    let declared_property = data.iter().any(|quad| {
        is_about(quad, &term_node)
            && quad.predicate.as_str() == RDF_TYPE
            && matches!(&quad.object, Term::NamedNode(kind) if is_property_kind(kind.as_str()))
    });
    if declared_property || !uses.is_empty() {
        let mut terms = BTreeSet::new();
        for quad in &data {
            if !is_about(quad, &term_node)
                || !matches!(quad.predicate.as_str(), RDFS_DOMAIN | RDFS_RANGE)
            {
                continue;
            }
            if let Term::NamedNode(class) = &quad.object {
                terms.insert(class.as_str().to_owned());
            }
        }
        let support: Vec<Quad> = uses.iter().map(|quad| (*quad).clone()).collect();
        let facts = uses
            .iter()
            .map(|quad| {
                Ok(fact(
                    statement_text(quad),
                    citation_for(quad, &provenance, &assertions)?.extraction_trust,
                ))
            })
            .collect::<Result<Vec<_>, QueryError>>()?;
        return Ok(envelope(
            Status::Ok,
            facts,
            citations(&support, &provenance, &assertions)?,
            terms.into_iter().collect(),
            uses.len(),
        ));
    }

    Ok(empty())
}

fn empty() -> ToolResponse {
    envelope(Status::NoResults, Vec::new(), Vec::new(), Vec::new(), 0)
}

fn is_about(quad: &Quad, term: &Term) -> bool {
    Term::from(quad.subject.clone()) == *term
}

fn is_property_kind(kind: &str) -> bool {
    matches!(
        kind,
        RDF_PROPERTY
            | OWL_OBJECT_PROPERTY
            | OWL_DATATYPE_PROPERTY
            | OWL_ANNOTATION_PROPERTY
            | OWL_FUNCTIONAL_PROPERTY
            | OWL_INVERSE_FUNCTIONAL_PROPERTY
            | OWL_TRANSITIVE_PROPERTY
            | OWL_SYMMETRIC_PROPERTY
    )
}

fn fact(text: String, extraction_trust: ExtractionTrust) -> Fact {
    Fact {
        text,
        extraction_trust,
    }
}

fn statement_text(quad: &Quad) -> String {
    format!(
        "{} <{}> {}",
        term_text(&Term::from(quad.subject.clone())),
        quad.predicate.as_str(),
        term_text(&quad.object)
    )
}

pub(crate) fn term_text(term: &Term) -> String {
    match term {
        Term::NamedNode(node) => format!("<{}>", node.as_str()),
        Term::BlankNode(node) => format!("_:{}", node.as_str()),
        Term::Literal(literal) => match literal.language() {
            Some(language) => format!("\"{}\"@{}", literal.value(), language),
            // A simple literal is xsd:string by definition; only an explicit datatype is shown.
            None if literal.datatype().as_str() == "http://www.w3.org/2001/XMLSchema#string" => {
                format!("\"{}\"", literal.value())
            }
            None => format!("\"{}\"^^<{}>", literal.value(), literal.datatype().as_str()),
        },
    }
}

/// One citation per `(graph, extractionTrust)` the facts were read from (ADR-0004, ADR-0005 item
/// 5): a graph whose supporting statements carry different trusts is split, never represented by
/// its first statement's citation. A graph the store cannot cite fails the whole answer with
/// `Uncited`, naming the graph: no invented digest and no uncited `ok`.
fn citations(
    support: &[Quad],
    provenance: &[Quad],
    assertions: &AssertionStatus,
) -> Result<Vec<Citation>, QueryError> {
    let mut by_graph_trust: BTreeMap<(String, &'static str), Citation> = BTreeMap::new();
    for quad in support {
        let citation = citation_for(quad, provenance, assertions)?;
        let key = (citation.graph.clone(), citation.extraction_trust.as_str());
        by_graph_trust.entry(key).or_insert(citation);
    }
    Ok(by_graph_trust.into_values().collect())
}

fn envelope(
    status: Status,
    facts: Vec<Fact>,
    citations: Vec<Citation>,
    ontology_terms: Vec<String>,
    total_matches: usize,
) -> ToolResponse {
    let returned = facts.len();
    ToolResponse {
        meta: None,
        status,
        facts,
        citations,
        path: Vec::new(),
        ontology_terms,
        completeness: Completeness {
            returned,
            offset: 0,
            total_matches,
            remaining: total_matches.saturating_sub(returned),
            complete: returned >= total_matches,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: None,
        },
    }
}
