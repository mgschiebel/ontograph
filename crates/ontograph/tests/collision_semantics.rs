// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #88: fact-level collision semantics from spec §10.3 (decided in #34/#78).
//!
//! - an identical quad is one row **within one graph**;
//! - the same triple in two graphs is two rows, each cited from its own graph;
//! - contradictory current assertions are returned together, each cited;
//! - `skos:exactMatch` / `owl:sameAs` are assertions, never joins;
//! - `total_matches` counts returned rows and dedupe never crosses a graph boundary.
//!
//! Data is written through the served `transform` tool so every row has a real per-quad assertion
//! and citation. The query subset has no `GRAPH` block: a read attaches its graphs (#86), and the
//! union of the attached graphs is the view. The rows' citations are what preserve the boundary.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use serde_json::{Value, json};

const ACTOR: &str = "urn:actor:alice";
const AT: &str = "2026-12-14T10:00:00.000Z";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const SKOS_EXACT_MATCH: &str = "http://www.w3.org/2004/02/skos/core#exactMatch";

const A: &str = "urn:ex:a";
const B: &str = "urn:ex:b";
const P: &str = "urn:ex:p";
const ONE: &str = "urn:ex:one";
const TWO: &str = "urn:ex:two";
const G1: &str = "urn:graph:team-a";
const G2: &str = "urn:graph:team-b";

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

fn call(store: &MemoryStore, name: &str, arguments: Value) -> Value {
    let reply = &serve_frames(
        store,
        &[json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        })],
    )[0];
    assert!(reply.get("error").is_none(), "unexpected fault: {reply}");
    let result = &reply["result"];
    if result.get("status").is_some() {
        result.clone()
    } else if result["structuredContent"].get("status").is_some() {
        result["structuredContent"].clone()
    } else {
        panic!("no envelope: {result}")
    }
}

fn assertion(subject: &str, predicate: &str, object: &str, graph: &str) -> Value {
    json!({"subject": subject, "predicate": predicate, "object": object, "graph": graph})
}

fn assert_quads(store: &MemoryStore, quads: Vec<Value>) {
    let head = store.commit_version().expect("head version");
    let envelope = call(
        store,
        "transform",
        json!({
            "actor": ACTOR,
            "client_id": format!("t88-{head}"),
            "expected_head": head,
            "policy": "warn",
            "at": AT,
            "valid_from": AT,
            "assert": quads,
            "retract": [],
            "reinstate": [],
        }),
    );
    assert_eq!(
        envelope["status"], "ok",
        "the transform commits: {envelope}"
    );
}

/// An attach-scoped read of both teams' graphs: the union view these tests are about (#86).
fn query(store: &MemoryStore, sparql: &str) -> Value {
    call(
        store,
        "query",
        json!({"sparql": sparql, "graphs": [G1, G2]}),
    )
}

fn graph_of(citation: &Value) -> &str {
    citation["graph"].as_str().expect("citation graph")
}

// ---------------------------------------------------------------------------
// AC1: the same triple in two graphs is two rows, each cited from its own graph.
// ---------------------------------------------------------------------------

#[test]
fn the_same_triple_in_two_graphs_returns_two_rows_with_their_own_graphs() {
    let store = MemoryStore::open(std::path::Path::new("memory")).expect("memory store");
    assert_quads(
        &store,
        vec![assertion(A, P, ONE, G1), assertion(A, P, ONE, G2)],
    );

    let read = query(&store, &format!("SELECT ?o WHERE {{ <{A}> <{P}> ?o }}"));
    assert_eq!(read["status"], "ok", "the rows answer: {read}");
    assert_eq!(
        read["completeness"]["total_matches"], 2,
        "the same triple in two graphs is two rows: {read}"
    );
    assert_eq!(
        read["facts"].as_array().expect("facts").len(),
        2,
        "both graph-scoped rows are returned: {read}"
    );

    let graphs: Vec<&str> = read["citations"]
        .as_array()
        .expect("citations")
        .iter()
        .map(graph_of)
        .collect();
    assert_eq!(
        graphs.len(),
        2,
        "each row is cited from the graph it came from: {read}"
    );
    assert!(
        graphs.contains(&G1) && graphs.contains(&G2),
        "both graphs cite: {graphs:?}"
    );
    assert!(
        read["completeness"]["complete"].as_bool().unwrap_or(false),
        "a two-row result is complete: {read}"
    );
}

// ---------------------------------------------------------------------------
// AC2: the same quad asserted twice in one graph is one row.
// ---------------------------------------------------------------------------

#[test]
fn the_same_quad_asserted_twice_in_one_graph_is_one_row() {
    let store = MemoryStore::open(std::path::Path::new("memory")).expect("memory store");
    assert_quads(&store, vec![assertion(A, P, ONE, G1)]);
    assert_quads(&store, vec![assertion(A, P, ONE, G1)]);

    let read = query(&store, &format!("SELECT ?o WHERE {{ <{A}> <{P}> ?o }}"));
    assert_eq!(read["status"], "ok", "the row answers: {read}");
    assert_eq!(
        read["completeness"]["total_matches"], 1,
        "RDF set semantics dedupe the identical quad within its graph: {read}"
    );
    assert_eq!(read["facts"].as_array().expect("facts").len(), 1);
    assert_eq!(
        graph_of(&read["citations"][0]),
        G1,
        "the one row cites its graph: {read}"
    );
}

// ---------------------------------------------------------------------------
// AC3: contradictory current assertions are returned together, each cited.
// ---------------------------------------------------------------------------

#[test]
fn contradictory_current_assertions_are_returned_together_and_cited() {
    let store = MemoryStore::open(std::path::Path::new("memory")).expect("memory store");
    assert_quads(
        &store,
        vec![assertion(A, P, ONE, G1), assertion(A, P, TWO, G1)],
    );

    let read = query(&store, &format!("SELECT ?o WHERE {{ <{A}> <{P}> ?o }}"));
    assert_eq!(read["status"], "ok", "contradiction is an answer: {read}");
    assert_eq!(
        read["completeness"]["total_matches"], 2,
        "both contradictory values are rows: {read}"
    );
    let facts = read["facts"].as_array().expect("facts");
    assert!(
        facts
            .iter()
            .any(|fact| fact["text"] == format!("?o = <{ONE}>"))
            && facts
                .iter()
                .any(|fact| fact["text"] == format!("?o = <{TWO}>")),
        "both values are visible, neither is merged away: {read}"
    );
    assert_eq!(
        read["citations"].as_array().expect("citations").len(),
        2,
        "each contradictory row carries its own citation: {read}"
    );
}

// ---------------------------------------------------------------------------
// AC4: a mapping is an assertion, never a join across graphs.
// ---------------------------------------------------------------------------

#[test]
fn a_cross_graph_mapping_never_joins_the_graphs() {
    let store = MemoryStore::open(std::path::Path::new("memory")).expect("memory store");
    assert_quads(
        &store,
        vec![
            assertion(A, SKOS_EXACT_MATCH, B, G1),
            assertion(B, RDFS_LABEL, ONE, G2),
        ],
    );

    // The mapping is itself an answer, cited from the graph that claims it.
    let mapping = query(
        &store,
        &format!("SELECT ?o WHERE {{ <{A}> <{SKOS_EXACT_MATCH}> ?o }}"),
    );
    assert_eq!(
        mapping["status"], "ok",
        "the mapping claim is a row: {mapping}"
    );
    assert_eq!(graph_of(&mapping["citations"][0]), G1);

    // It does not make A's label B's label: no join, no inferred row.
    let joined = query(
        &store,
        &format!("SELECT ?l WHERE {{ <{A}> <{RDFS_LABEL}> ?l }}"),
    );
    assert_eq!(
        joined["status"], "no_results",
        "a mapping claim is not used as a join: {joined}"
    );
}

// ---------------------------------------------------------------------------
// AC5: the class declaration is unaffected (guard that the fixture is a real store).
// ---------------------------------------------------------------------------

#[test]
fn totals_count_rows_not_supporting_assertions() {
    let store = MemoryStore::open(std::path::Path::new("memory")).expect("memory store");
    assert_quads(
        &store,
        vec![
            assertion(A, RDF_TYPE, ONE, G1),
            assertion(A, P, ONE, G1),
            assertion(A, P, ONE, G2),
        ],
    );

    let read = query(&store, &format!("SELECT ?p WHERE {{ <{A}> ?p <{ONE}> }}"));
    assert_eq!(read["status"], "ok", "the query answers: {read}");
    assert_eq!(
        read["completeness"]["total_matches"], 3,
        "three data quads, including the cross-graph pair, are three rows: {read}"
    );
}
