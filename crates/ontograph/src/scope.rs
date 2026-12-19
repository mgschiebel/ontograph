// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Attach sets: a client's per-call graph scope (service spec §10.3, ticket #86).
//!
//! A workspace is client-side, so the service only sees graph names: a read names the bounded
//! graphs it wants in `graphs`, and omitting it means `urn:graph:default` only. There is no graph
//! registry — a graph exists iff it has quads — so attaching an unpopulated graph reads as
//! `no_results` and a transform write with `graph: <iri>` creates it implicitly.

use crate::model::Quad;
use crate::query::{
    DEFAULT_GRAPH, PROVENANCE_GRAPH, QUARANTINE_GRAPH, QueryError, QueryErrorKind, SHAPES_GRAPH,
    graph_text,
};

/// The graphs one read is scoped to, in the order the client named them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    graphs: Vec<String>,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            graphs: vec![DEFAULT_GRAPH.to_owned()],
        }
    }
}

impl Scope {
    /// Parse the per-call `graphs` argument. `None` is the default graph; an explicit set is
    /// validated as absolute IRIs that are not service structure.
    ///
    /// # Errors
    /// An empty set, a non-absolute IRI, or a service graph.
    pub fn parse(requested: Option<Vec<String>>) -> Result<Self, QueryError> {
        let Some(requested) = requested else {
            return Ok(Self::default());
        };
        if requested.is_empty() {
            return Err(QueryError::new(
                QueryErrorKind::Unsupported,
                "an empty attach set reads nothing",
                Some(format!(
                    "omit `graphs` to read <{DEFAULT_GRAPH}>, or name at least one graph"
                )),
            ));
        }
        let mut graphs: Vec<String> = Vec::with_capacity(requested.len());
        for graph in requested {
            if oxrdf::NamedNode::new(&graph).is_err() {
                return Err(QueryError::new(
                    QueryErrorKind::Unsupported,
                    format!("attach graph {graph:?} is not an absolute IRI"),
                    Some("name each graph with its absolute IRI".into()),
                ));
            }
            if matches!(
                graph.as_str(),
                PROVENANCE_GRAPH | SHAPES_GRAPH | QUARANTINE_GRAPH
            ) {
                return Err(QueryError::new(
                    QueryErrorKind::Unsupported,
                    format!("graph <{graph}> is service structure and cannot be attached"),
                    Some(
                        "attach data graphs; service graphs are read by the service, not attached"
                            .into(),
                    ),
                ));
            }
            if !graphs.contains(&graph) {
                graphs.push(graph);
            }
        }
        Ok(Self { graphs })
    }

    pub fn graphs(&self) -> &[String] {
        &self.graphs
    }

    pub fn contains(&self, graph: &str) -> bool {
        self.graphs.iter().any(|candidate| candidate == graph)
    }

    /// Keep only quads whose graph is attached. Per-graph citations ride along unchanged.
    pub fn filter(&self, quads: Vec<Quad>) -> Vec<Quad> {
        quads
            .into_iter()
            .filter(|quad| self.contains(&graph_text(&quad.graph_name)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_scope_is_the_default_graph() {
        assert_eq!(Scope::parse(None).unwrap().graphs(), [DEFAULT_GRAPH]);
    }

    #[test]
    fn an_explicit_set_keeps_first_seen_order_and_dedupes() {
        let scope = Scope::parse(Some(vec![
            "urn:graph:b".to_owned(),
            "urn:graph:a".to_owned(),
            "urn:graph:b".to_owned(),
        ]))
        .unwrap();
        assert_eq!(scope.graphs(), ["urn:graph:b", "urn:graph:a"]);
    }

    #[test]
    fn an_empty_set_is_refused() {
        let error = Scope::parse(Some(Vec::new())).unwrap_err();
        assert_eq!(error.kind(), QueryErrorKind::Unsupported);
        assert!(error.to_string().contains("empty attach set"), "{error}");
    }

    #[test]
    fn a_relative_iri_is_refused() {
        let error = Scope::parse(Some(vec!["not an iri".to_owned()])).unwrap_err();
        assert!(error.to_string().contains("not an absolute IRI"), "{error}");
    }

    #[test]
    fn service_graphs_are_refused() {
        for graph in [PROVENANCE_GRAPH, SHAPES_GRAPH, QUARANTINE_GRAPH] {
            let error = Scope::parse(Some(vec![graph.to_owned()])).unwrap_err();
            assert!(
                error.to_string().contains("service structure"),
                "{graph}: {error}"
            );
        }
    }
}
