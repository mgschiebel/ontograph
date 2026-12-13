//! `describe` over a loaded pack (#47, service spec §3.2–3.3, ADR-0004).
//!
//! The deep view the compact discover manifest deliberately omits: one class or predicate's
//! instances/predicate uses as facts, the properties a class's instances use or a predicate's
//! domain/range, and the graph-level pack citation of each graph the facts were read from.
//! A term the graph knows nothing about is `no_results`, never an error; a graph with no pack
//! binding cites nothing instead of an invented digest.

use crate::model::{GraphName, NamedNode, Quad, Term};
use crate::query::{citation_for, graph_text};
use crate::response::{Citation, Completeness, ExtractionTrust, Fact, Status, ToolResponse};
use crate::store::{Store, StoreError};
use std::collections::{BTreeMap, BTreeSet, HashMap};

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
/// Propagates the store error when no snapshot can be read; an unknown term is not an error.
pub fn describe(store: &dyn Store, term: &str) -> Result<ToolResponse, StoreError> {
    let Ok(name) = NamedNode::new(term) else {
        return Ok(envelope(
            Status::NoResults,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            0,
        ));
    };
    let all = store.snapshot()?.quads()?;
    let provenance_graph =
        GraphName::NamedNode(NamedNode::new(PROVENANCE_GRAPH).expect("static IRI is absolute"));
    let provenance: Vec<Quad> = all
        .iter()
        .filter(|quad| quad.graph_name == provenance_graph)
        .cloned()
        .collect();
    // Provenance is service structure, not the data a class or predicate describes.
    let data: Vec<Quad> = all
        .into_iter()
        .filter(|quad| quad.graph_name != provenance_graph)
        .collect();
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
            facts.push(fact(
                statements
                    .iter()
                    .map(|quad| statement_text(quad))
                    .collect::<Vec<_>>()
                    .join(" ; "),
            ));
        }
        return Ok(envelope(
            Status::Ok,
            facts,
            citations(&support, &provenance),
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
        let facts = uses.iter().map(|quad| fact(statement_text(quad))).collect();
        return Ok(envelope(
            Status::Ok,
            facts,
            citations(&support, &provenance),
            terms.into_iter().collect(),
            uses.len(),
        ));
    }

    Ok(envelope(
        Status::NoResults,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        0,
    ))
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

fn fact(text: String) -> Fact {
    Fact {
        text,
        extraction_trust: ExtractionTrust::Curated,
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

fn term_text(term: &Term) -> String {
    match term {
        Term::NamedNode(node) => format!("<{}>", node.as_str()),
        Term::BlankNode(node) => format!("_:{}", node.as_str()),
        Term::Literal(literal) => format!("\"{}\"", literal.value()),
    }
}

/// One graph-level pack citation per graph the facts were read from (ADR-0004). A graph with no
/// binding contributes nothing: no invented digest.
fn citations(support: &[Quad], provenance: &[Quad]) -> Vec<Citation> {
    // shortcut: describe counts the physical quads, so a retracted transform row still appears;
    // switch to the current-view read when #35's per-assertion read is shared with describe.
    let assertions = HashMap::new();
    let mut by_graph: BTreeMap<String, Citation> = BTreeMap::new();
    for quad in support {
        let graph = graph_text(&quad.graph_name);
        if by_graph.contains_key(&graph) {
            continue;
        }
        if let Ok(citation) = citation_for(quad, provenance, &assertions) {
            by_graph.entry(graph).or_insert(citation);
        }
    }
    by_graph.into_values().collect()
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
        },
    }
}
