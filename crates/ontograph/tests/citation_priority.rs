// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #73: a current per-quad assertion cites before the graph-level pack binding (ADR-0004).
//!
//! `query::citation_for` used to require a pack binding before it would consider a current
//! per-quad assertion, so a transform-written assertion — approval included — was `Uncited` on a
//! store with no pack. ADR-0004's order is the reverse: assertion first, binding as fallback,
//! `Uncited` only when neither exists.
//!
//! The store here is a bare `MemoryStore`: no pack load, no `urn:graph:* prov:wasDerivedFrom`
//! binding. Data is written through the served `transform` tool so it carries real assertion
//! provenance, not a raw commit.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::{GraphName, NamedNode, Quad, Term};
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::transport;
use serde_json::{Value, json};

const ACTOR: &str = "urn:actor:alice";
const AT: &str = "2026-12-14T10:00:00.000Z";
const STORY_IRI: &str = "urn:ex:t73-story";
const STORY: &str = "urn:ex:Story";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const TG_APPROVES: &str = "urn:tg:approves";
const UNBOUND_GRAPH: &str = "urn:graph:unbound";

fn config() -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "unconfigured".to_owned(),
            version: "unconfigured".to_owned(),
            digest: "sha256:unconfigured".to_owned(),
        },
        writes: WritePolicy::Enabled,
        mode: PolicyMode::Lenient,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    }
}

fn serve_frames(store: &MemoryStore, frames: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for frame in frames {
        input.push_str(&frame.to_string());
        input.push('\n');
    }
    let mut output = Vec::new();
    transport::serve(store, &config(), input.as_bytes(), &mut output)
        .expect("the transport answers every frame it is given");
    String::from_utf8(output)
        .expect("replies are UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON frame per line"))
        .collect()
}

fn tools_call(id: u64, name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    })
}

fn call(store: &MemoryStore, name: &str, arguments: Value) -> Value {
    let reply = &serve_frames(store, &[tools_call(1, name, arguments)])[0];
    assert!(reply.get("error").is_none(), "unexpected fault: {reply}");
    let result = &reply["result"];
    if result.get("status").is_some() {
        result.clone()
    } else if result["structuredContent"].get("status").is_some() {
        result["structuredContent"].clone()
    } else {
        panic!("tools/call result carries no envelope: {result}")
    }
}

fn transform(store: &MemoryStore, head: u64, client_id: &str, assert: Value) -> Value {
    call(
        store,
        "transform",
        json!({
            "actor": ACTOR,
            "client_id": client_id,
            "expected_head": head,
            "policy": "warn",
            "at": AT,
            "valid_from": AT,
            "assert": assert,
            "retract": [],
            "reinstate": [],
        }),
    )
}

fn assertion(subject: &str, predicate: &str, object: &str) -> Value {
    json!({"subject": subject, "predicate": predicate, "object": object})
}

fn subject_iri(quad: &Quad) -> Option<&str> {
    match &quad.subject {
        oxrdf::NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        oxrdf::NamedOrBlankNode::BlankNode(_) => None,
    }
}

fn object_of<'a>(quads: &'a [Quad], subject: &str, predicate: &str) -> Option<&'a Term> {
    quads.iter().find_map(|quad| {
        (subject_iri(quad) == Some(subject) && quad.predicate.as_str() == predicate)
            .then_some(&quad.object)
    })
}

/// The `urn:assertion:<ULID>` reified statement for one data triple.
fn assertion_for(store: &MemoryStore, subject: &str, predicate: &str, object: &str) -> String {
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    let expected = |iri: &str| Term::NamedNode(NamedNode::new(iri).expect("absolute IRI"));
    quads
        .iter()
        .filter(|quad| {
            quad.predicate.as_str() == RDF_TYPE
                && matches!(&quad.object, Term::NamedNode(node) if node.as_str() == RDF_STATEMENT)
        })
        .filter_map(subject_iri)
        .find(|statement| {
            object_of(&quads, statement, RDF_SUBJECT) == Some(&expected(subject))
                && object_of(&quads, statement, RDF_PREDICATE) == Some(&expected(predicate))
                && object_of(&quads, statement, RDF_OBJECT) == Some(&expected(object))
        })
        .unwrap_or_else(|| panic!("no assertion reifies <{subject}> <{predicate}> <{object}>"))
        .to_owned()
}

/// Assert one story and approve it, both through the served tool, on a store with no pack.
fn store_with_approved_story() -> (MemoryStore, String) {
    let store = MemoryStore::open(std::path::Path::new("memory")).expect("in-memory store");

    let asserted = transform(
        &store,
        0,
        "t73-assert-story",
        json!([assertion(STORY_IRI, RDF_TYPE, STORY)]),
    );
    assert_eq!(
        asserted["status"], "ok",
        "the story assertion commits: {asserted}"
    );
    let story_assertion = assertion_for(&store, STORY_IRI, RDF_TYPE, STORY);

    let approved = transform(
        &store,
        1,
        "t73-approve",
        json!([assertion(ACTOR, TG_APPROVES, &story_assertion)]),
    );
    assert_eq!(
        approved["status"], "ok",
        "the approval assertion commits: {approved}"
    );

    (store, story_assertion)
}

// ---------------------------------------------------------------------------
// AC1: an unbound store cites a transform-written assertion, with no invented digest.
// ---------------------------------------------------------------------------

#[test]
fn ac1_an_assertion_on_an_unbound_store_is_cited_with_a_null_digest() {
    let (store, _approved) = store_with_approved_story();

    let read = call(
        &store,
        "query",
        json!({"sparql": format!("SELECT ?s WHERE {{ ?s <{RDF_TYPE}> <{STORY}> }}")}),
    );
    assert_eq!(read["status"], "ok", "the asserted row answers: {read}");

    let citation = &read["citations"][0];
    assert_eq!(
        citation["graph"], "urn:graph:default",
        "the citation names the graph the quad lives in: {read}"
    );
    assert_eq!(
        citation["assertor"], ACTOR,
        "the per-quad assertion supplies its own assertor: {read}"
    );
    assert_eq!(
        citation["validity"]["from"], AT,
        "the per-quad assertion supplies its dated interval: {read}"
    );
    assert!(
        citation["packDigest"].is_null(),
        "no graph binding means no pack digest to claim: {citation}"
    );
    assert_eq!(
        citation["extractionTrust"], "curated",
        "the per-quad assertion carries its trust: {citation}"
    );
}

// ---------------------------------------------------------------------------
// AC2: approval written on an unbound store is readable and cited on a trace path.
// ---------------------------------------------------------------------------

#[test]
fn ac2_approval_on_an_unbound_store_is_readable_and_cited_on_trace() {
    let (store, approved) = store_with_approved_story();

    let read = call(
        &store,
        "query",
        json!({"sparql": format!("SELECT ?a WHERE {{ <{ACTOR}> <{TG_APPROVES}> ?a }}")}),
    );
    assert_eq!(read["status"], "ok", "the approval is readable: {read}");
    assert_eq!(
        read["citations"][0]["assertor"], ACTOR,
        "the approval cites the approving actor: {read}"
    );
    assert!(
        read["citations"][0]["packDigest"].is_null(),
        "the approval has no pack digest to borrow: {read}"
    );

    let traced = call(&store, "trace", json!({"to": approved}));
    assert_eq!(
        traced["status"], "ok",
        "the approval is reachable on a cited trace path: {traced}"
    );
    let path = traced["path"].as_array().expect("path entries");
    let citations = traced["citations"].as_array().expect("path citations");
    let index = path
        .iter()
        .position(|entry| {
            entry
                .as_str()
                .is_some_and(|text| text.contains(TG_APPROVES))
        })
        .unwrap_or_else(|| panic!("the approval edge is on the path: {traced}"));
    assert_eq!(
        citations[index]["assertor"], ACTOR,
        "the approval path entry cites the actor, not an invented source: {traced}"
    );
    assert!(
        citations[index]["packDigest"].is_null(),
        "the approval path entry claims no pack digest: {traced}"
    );
}

// ---------------------------------------------------------------------------
// AC3: neither source still refuses, with the corrective hint.
// ---------------------------------------------------------------------------

#[test]
fn ac3_data_with_neither_assertion_nor_binding_is_uncited_with_the_hint() {
    let store = MemoryStore::open(std::path::Path::new("memory")).expect("in-memory store");
    store
        .commit_transform(&TransformRequest {
            add: &[Quad::new(
                NamedNode::new(STORY_IRI).expect("subject IRI"),
                NamedNode::new(RDF_TYPE).expect("rdf:type"),
                NamedNode::new(STORY).expect("Story IRI"),
                GraphName::NamedNode(NamedNode::new(UNBOUND_GRAPH).expect("graph IRI")),
            )],
            retract: &[],
            expected_head: None,
            transform_id: "t73-raw",
        })
        .expect("seed data with neither citation source");

    // #86: a read only sees the graphs it attaches, so the uncitable graph must be attached for
    // the refusal to be about citation rather than about scope.
    let read = call(
        &store,
        "query",
        json!({
            "sparql": format!("SELECT ?s WHERE {{ ?s <{RDF_TYPE}> <{STORY}> }}"),
            "graphs": [UNBOUND_GRAPH],
        }),
    );
    assert_eq!(
        read["status"], "refused",
        "genuinely unciteable data is refused: {read}"
    );
    let note = read["completeness"]["note"]
        .as_str()
        .unwrap_or_else(|| panic!("the refusal carries a hint: {read}"));
    assert!(
        note.contains("assertion") || note.contains("cite"),
        "the hint names the corrective action: {note}"
    );
}
