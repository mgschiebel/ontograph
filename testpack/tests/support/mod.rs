// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Query helpers shared by the fixture tests.

use fixture_pack_check::{
    FX_CASE, FX_CASE_KIND, RDF_TYPE, graph_path, load_graph_into, load_pack, pack_dir,
};
use oxigraph::model::{NamedNodeRef, Term};
use oxigraph::store::Store;

/// Loads the pack and the synthetic graph into one in-memory store.
pub fn loaded() -> (Store, fixture_pack_check::Manifest) {
    let pack = load_pack(&pack_dir()).unwrap_or_else(|e| panic!("test pack does not load: {e}"));
    load_graph_into(&pack.store, &graph_path()).unwrap_or_else(|e| panic!("{e}"));
    (pack.store, pack.manifest)
}

fn iri(value: &str) -> NamedNodeRef<'_> {
    NamedNodeRef::new(value)
        .unwrap_or_else(|e| panic!("test constant {value:?} is not an IRI: {e}"))
}

fn term(value: &str) -> Term {
    Term::NamedNode(oxigraph::model::NamedNode::new(value).unwrap())
}

/// All objects of `(subject, predicate, *)`, as RDF terms.
pub fn objects(store: &Store, subject: &str, predicate: &str) -> Vec<Term> {
    store
        .quads_for_pattern(Some(iri(subject).into()), Some(iri(predicate)), None, None)
        .map(|quad| quad.expect("store read").object)
        .collect()
}

/// Literal values of `(subject, predicate, *)`.
pub fn literals(store: &Store, subject: &str, predicate: &str) -> Vec<String> {
    objects(store, subject, predicate)
        .into_iter()
        .map(|object| match object {
            Term::Literal(literal) => literal.value().to_owned(),
            other => panic!("{predicate} must be a literal, got {other}"),
        })
        .collect()
}

/// IRI values of `(subject, predicate, *)`.
pub fn iris(store: &Store, subject: &str, predicate: &str) -> Vec<String> {
    objects(store, subject, predicate)
        .into_iter()
        .map(|object| match object {
            Term::NamedNode(node) => node.into_string(),
            other => panic!("{predicate} must be an IRI, got {other}"),
        })
        .collect()
}

pub fn exactly_one_iri(store: &Store, subject: &str, predicate: &str) -> String {
    let values = iris(store, subject, predicate);
    assert_eq!(
        values.len(),
        1,
        "{subject} must have exactly one {predicate}: {values:?}"
    );
    values.into_iter().next().unwrap()
}

pub fn exactly_one_literal(store: &Store, subject: &str, predicate: &str) -> String {
    let values = literals(store, subject, predicate);
    assert_eq!(
        values.len(),
        1,
        "{subject} must have exactly one {predicate}: {values:?}"
    );
    values.into_iter().next().unwrap()
}

/// The single case resource of the given kind, typed `fx:Case`.
pub fn case(store: &Store, kind: &str) -> String {
    let matches: Vec<String> = store
        .quads_for_pattern(None, Some(iri(FX_CASE_KIND)), None, None)
        .map(|quad| quad.expect("store read"))
        .filter(|quad| matches!(&quad.object, Term::Literal(literal) if literal.value() == kind))
        .map(|quad| match quad.subject {
            oxigraph::model::NamedOrBlankNode::NamedNode(node) => node.into_string(),
            other => panic!("case {kind:?} must be an IRI, got {other}"),
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "the synthetic graph must declare exactly one {kind:?} case, found {matches:?}"
    );
    let node = matches.into_iter().next().unwrap();
    assert!(
        has_quad(store, &node, RDF_TYPE, FX_CASE),
        "{node} must be typed fx:Case"
    );
    node
}

/// `(subject, predicate, object)` read from a case record.
pub fn edge(store: &Store, case: &str) -> (String, String, String) {
    (
        exactly_one_iri(store, case, fixture_pack_check::FX_SUBJECT),
        exactly_one_iri(store, case, fixture_pack_check::FX_PREDICATE),
        exactly_one_iri(store, case, fixture_pack_check::FX_OBJECT),
    )
}

pub fn has_quad(store: &Store, subject: &str, predicate: &str, object: &str) -> bool {
    let object = term(object);
    store
        .quads_for_pattern(
            Some(iri(subject).into()),
            Some(iri(predicate)),
            Some(object.as_ref()),
            None,
        )
        .next()
        .is_some()
}

/// Any triple at all from `subject` to `object`, regardless of predicate.
pub fn has_any_edge(store: &Store, subject: &str, object: &str) -> bool {
    let object = term(object);
    store
        .quads_for_pattern(Some(iri(subject).into()), None, Some(object.as_ref()), None)
        .next()
        .is_some()
}

/// Fixed-width UTC timestamps sort lexicographically, so the tests compare
/// strings after checking the format.
pub fn assert_utc_timestamp(value: &str) {
    let bytes = value.as_bytes();
    assert_eq!(bytes.len(), 20, "{value:?} must be YYYY-MM-DDTHH:MM:SSZ");
    assert_eq!(bytes[4], b'-', "{value:?}");
    assert_eq!(bytes[7], b'-', "{value:?}");
    assert_eq!(bytes[10], b'T', "{value:?}");
    assert_eq!(bytes[13], b':', "{value:?}");
    assert_eq!(bytes[16], b':', "{value:?}");
    assert_eq!(bytes[19], b'Z', "{value:?}");
    for index in [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18] {
        assert!(
            bytes[index].is_ascii_digit(),
            "{value:?} must be a UTC timestamp"
        );
    }
}
