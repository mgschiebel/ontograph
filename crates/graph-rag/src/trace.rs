//! `trace` in both directions (#58, service spec §3.2/§3.3/§5; ADR-0003/ADR-0004).
//!
//! A path walked outward from an entity (`from`) or inward into it (`to`) over the current
//! assertion view. Structural RDF/RDFS/OWL predicates are ontology scaffolding, not trace edges.
//! Every returned triple carries its own citation, read from the store; a stale edge (its
//! citation's validity has ended) stays in the path with an explicit marker, while a retracted
//! assertion never enters the current view. Traversal is bounded at [`MAX_DEPTH`]; a reachable
//! edge past the bound is a refusal with a narrowing hint, never a silent truncation.

use crate::describe::term_text;
use crate::model::{GraphName, NamedNode, Quad, Term};
use crate::query::{
    AssertionStatus, QueryError, QueryErrorKind, citation_for, managed_quads, now_rfc3339,
    store_error,
};
use crate::response::{Citation, Completeness, Status, ToolResponse};
use crate::store::Store;
use crate::transform;
use std::collections::HashSet;

const PROVENANCE_GRAPH: &str = "urn:graph:provenance";

/// Validated baseline (service spec §3.4): a trace path is at most four edges.
pub const MAX_DEPTH: usize = 4;

#[derive(Clone, Copy)]
enum Direction {
    /// Walk the entity's outgoing edges (`from`).
    Out,
    /// Walk into the entity from its dependents (`to`, the "why does it exist?" direction).
    In,
}

/// Trace from one entity outwards or into one entity backwards. The two directions are the same
/// path traversed both ways.
///
/// # Errors
/// `QueryErrorKind::Store` when no snapshot can be read; `QueryErrorKind::Unsupported` for
/// arguments that name no unique direction; `QueryErrorKind::OverLimit` when the path runs past
/// [`MAX_DEPTH`]; `QueryErrorKind::Uncited` naming the graph when an edge cannot be cited.
pub fn trace(
    store: &dyn Store,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<ToolResponse, QueryError> {
    let (start, direction) = match (from, to) {
        (Some(from), None) => (
            NamedNode::new(from).map_err(|_| invalid_entity("from", from))?,
            Direction::Out,
        ),
        (None, Some(to)) => (
            NamedNode::new(to).map_err(|_| invalid_entity("to", to))?,
            Direction::In,
        ),
        (Some(_), Some(_)) => {
            return Err(refusal(
                "trace takes exactly one direction",
                "pass only `from` for an outgoing path or only `to` for a reverse path",
            ));
        }
        (None, None) => {
            return Err(refusal(
                "trace needs a start entity",
                "pass `{\"from\": \"<iri>\"}` to walk outwards or `{\"to\": \"<iri>\"}` to walk backwards",
            ));
        }
    };

    // The same current-assertion read as `query::execute` and `describe` (#35/ADR-0003): a
    // retracted managed row leaves the data, and the fold's state is what `citation_for` reads.
    let read_time = now_rfc3339();
    let snapshot = store.snapshot().map_err(store_error)?;
    let all = snapshot.quads().map_err(store_error)?;
    let provenance_graph = GraphName::NamedNode(
        NamedNode::new(PROVENANCE_GRAPH).expect("static IRI is absolute"),
    );
    let provenance: Vec<Quad> = all
        .iter()
        .filter(|quad| quad.graph_name == provenance_graph)
        .cloned()
        .collect();
    let folded = transform::folded_assertions(store, &read_time)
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
    let data: Vec<Quad> = all
        .into_iter()
        .filter(|quad| quad.graph_name != provenance_graph)
        .filter(|quad| !managed.contains(quad) || current.contains(quad))
        .collect();

    let mut path = Vec::new();
    let mut citations = Vec::new();
    let mut frontier = vec![Term::NamedNode(start.clone())];
    let mut seen: HashSet<Term> = frontier.iter().cloned().collect();
    let mut depth = 0;
    while !frontier.is_empty() {
        if depth == MAX_DEPTH {
            // Edges past the bound: refuse, never cut the path short (§3.4).
            if frontier
                .iter()
                .any(|node| !edges(&data, node, direction).is_empty())
            {
                return Err(over_depth());
            }
            break;
        }
        let mut next = Vec::new();
        for node in &frontier {
            for quad in edges(&data, node, direction) {
                let citation = citation_for(quad, &provenance, &assertions)?;
                let stale = citation
                    .validity
                    .to
                    .as_deref()
                    .is_some_and(|to| to <= read_time.as_str());
                path.push(entry(quad, stale));
                citations.push(citation);
                let target = match direction {
                    Direction::Out => quad.object.clone(),
                    Direction::In => Term::from(quad.subject.clone()),
                };
                if matches!(target, Term::NamedNode(_)) && seen.insert(target.clone()) {
                    next.push(target);
                }
            }
        }
        frontier = next;
        depth += 1;
    }

    if path.is_empty() {
        return Ok(envelope(
            Status::NoPath,
            path,
            citations,
            Some(format!("no trace edge from <{}>", start.as_str())),
        ));
    }
    Ok(envelope(Status::Ok, path, citations, None))
}

/// The domain edges out of `node` (or into it, reversed). A predicate in the RDF/RDFS/OWL/XSD
/// namespaces is schema, not a trace edge, and a literal object is not an entity to walk to.
fn edges<'a>(data: &'a [Quad], node: &Term, direction: Direction) -> Vec<&'a Quad> {
    data.iter()
        .filter(|quad| !structural(quad.predicate.as_str()))
        .filter(|quad| match direction {
            Direction::Out => {
                Term::from(quad.subject.clone()) == *node
                    && matches!(quad.object, Term::NamedNode(_))
            }
            Direction::In => quad.object == *node,
        })
        .collect()
}

fn structural(predicate: &str) -> bool {
    [
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "http://www.w3.org/2000/01/rdf-schema#",
        "http://www.w3.org/2002/07/owl#",
        "http://www.w3.org/2001/XMLSchema#",
    ]
    .iter()
    .any(|prefix| predicate.starts_with(prefix))
}

/// One path entry names the triple it carries; a stale edge says so explicitly (§3.2).
fn entry(quad: &Quad, stale: bool) -> String {
    let triple = format!(
        "{} <{}> {}",
        term_text(&Term::from(quad.subject.clone())),
        quad.predicate.as_str(),
        term_text(&quad.object)
    );
    if stale {
        format!("{triple} [stale: validity closed]")
    } else {
        triple
    }
}

fn envelope(
    status: Status,
    path: Vec<String>,
    citations: Vec<Citation>,
    note: Option<String>,
) -> ToolResponse {
    let total = path.len();
    ToolResponse {
        status,
        facts: Vec::new(),
        citations,
        path,
        ontology_terms: Vec::new(),
        completeness: Completeness {
            returned: total,
            offset: 0,
            total_matches: total,
            remaining: 0,
            complete: true,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note,
        },
    }
}

fn refusal(message: impl Into<String>, hint: &str) -> QueryError {
    QueryError::new(
        QueryErrorKind::Unsupported,
        message,
        Some(hint.to_owned()),
    )
}

fn invalid_entity(argument: &str, value: &str) -> QueryError {
    refusal(
        format!("trace `{argument}` is not an absolute IRI: {value}"),
        "pass an absolute entity IRI such as \"https://example.org/entity\"",
    )
}

fn over_depth() -> QueryError {
    QueryError::new(
        QueryErrorKind::OverLimit,
        format!("trace reaches an edge beyond the depth cap of {MAX_DEPTH}"),
        Some(format!(
            "trace from or to an entity within {MAX_DEPTH} edges of the answer"
        )),
    )
}
