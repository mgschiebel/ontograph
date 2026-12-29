// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Refusal behaviour of `query` through `tools/call` (ticket #70 review findings; service spec
//! §3.2 line 196, §3.3 envelope, §3.4 refusal with narrowing hint).
//!
//! What these tests lock down, and nothing more:
//! - a lenient query naming an undeclared term answers `status: "ok"`, keeps its matching facts,
//!   and carries the undeclared term IRI in the envelope's `ontology_terms` (§3.2: "answered-and-
//!   flagged under lenient, naming the term");
//! - the same query under strict policy refuses and still names the term in `ontology_terms`;
//! - every refusal (strict undeclared term, over-limit, SPARQL Update) is a JSON-RPC *result*
//!   carrying `status: "refused"`, never a `-32603` protocol frame (research #04: tool execution
//!   errors are results, so the agent can self-correct);
//! - an over-limit query preserves its narrowing hint in `completeness.note` (§3.4);
//! - what stays protocol-level stays protocol-level: an unknown tool is a JSON-RPC error frame,
//!   and a store fault still maps to `-32603`.
//!
//! The seam is the existing newline JSON-RPC transport, [`ontograph::transport::serve`], exactly
//! as `tests/tool_dispatch.rs` exercises it. The tool argument shape is the one #51 pins:
//! `query` takes `{"sparql": "..."}`.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::{GraphName, NamedNode, Quad};
use ontograph::pack::load_pack;
use ontograph::store::{Commit, MemoryStore, Snapshot, Store, StoreError, TransformRequest};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const UNDECLARED: &str = "https://graph-rag.example/t37/pack#ghostPredicate";

// ---------------------------------------------------------------------------
// Fixture: the #37 test pack loaded into an in-memory store
// ---------------------------------------------------------------------------

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn loaded_store() -> (MemoryStore, String) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the #37 fixture pack loads");
    (store, loaded.pack_digest)
}

fn discover_config(digest: &str, mode: PolicyMode) -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{digest}"),
        },
        writes: WritePolicy::Disabled,
        mode,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    }
}

// ---------------------------------------------------------------------------
// Newline JSON-RPC driver
// ---------------------------------------------------------------------------

fn tools_call(id: u64, name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    })
}

/// Writes every frame to one stdio stream and returns the reply frames in order. `serve` runs
/// in-process and returns when the input closes, so a dropped frame or a panic shows up here.
fn serve_frames(store: &MemoryStore, config: &DiscoverConfig, frames: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for frame in frames {
        input.push_str(&frame.to_string());
        input.push('\n');
    }
    let mut output = Vec::new();
    transport::serve(store, config, input.as_bytes(), &mut output)
        .expect("the transport answers every frame it is given");
    let text = String::from_utf8(output).expect("replies are UTF-8 JSON-RPC frames");
    text.lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("reply is not one JSON frame: {line:?}: {error}"))
        })
        .collect()
}

/// A refusal is still a JSON-RPC *result*: any `error` frame fails this test before the envelope
/// is looked at, which is exactly the finding under test.
fn result_envelope(reply: &Value) -> Value {
    assert_eq!(reply["jsonrpc"], "2.0", "JSON-RPC 2.0 envelope");
    assert!(
        reply.get("error").is_none(),
        "a refusal must be a result, not a protocol error: {}",
        reply["error"]
    );
    let result = reply
        .get("result")
        .unwrap_or_else(|| panic!("reply carries no result: {reply}"));
    // The §3.3 envelope, directly, as `structuredContent`, or as a serialized text block — the
    // three shapes the #15 client accepted (#51 pins the same choice).
    if result.get("status").is_some() {
        return result.clone();
    }
    if result["structuredContent"].get("status").is_some() {
        return result["structuredContent"].clone();
    }
    if let Some(blocks) = result["content"].as_array() {
        for block in blocks {
            if let Some(text) = block["text"].as_str()
                && let Ok(envelope) = serde_json::from_str::<Value>(text)
                && envelope.get("status").is_some()
            {
                return envelope;
            }
        }
    }
    panic!("tools/call result carries no §3.3 envelope: {result}");
}

/// The ticket fixes `ontology_terms` as the carrier for the named term, but not the entry's
/// spelling; accept the IRI as its own entry or embedded in one (e.g. `<iri>`).
fn names_term(envelope: &Value, iri: &str) -> bool {
    envelope["ontology_terms"].as_array().is_some_and(|terms| {
        terms
            .iter()
            .filter_map(Value::as_str)
            .any(|term| term == iri || term.contains(iri))
    })
}

// ---------------------------------------------------------------------------
// Finding 1, criterion 1: lenient policy answers, flags, and keeps the facts.
// ---------------------------------------------------------------------------

#[test]
fn lenient_undeclared_term_is_answered_flagged_and_still_returns_facts() {
    let (store, digest) = loaded_store();
    // OPTIONAL keeps the declared `fx:Story` match while still naming an undeclared predicate.
    let sparql = format!(
        "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story . OPTIONAL {{ ?s <{UNDECLARED}> ?o }} }}"
    );
    let frames = [tools_call(1, "query", json!({"sparql": sparql}))];

    let replies = serve_frames(
        &store,
        &discover_config(&digest, PolicyMode::Lenient),
        &frames,
    );
    assert_eq!(replies.len(), 1, "one request gets one reply");

    let envelope = result_envelope(&replies[0]);
    assert_eq!(
        envelope["status"], "ok",
        "lenient policy answers an undeclared term instead of refusing: {envelope}"
    );
    assert!(
        envelope["facts"]
            .as_array()
            .is_some_and(|facts| !facts.is_empty()),
        "the declared match still travels in the facts: {envelope}"
    );
    assert!(
        names_term(&envelope, UNDECLARED),
        "the undeclared term IRI is flagged in ontology_terms: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Finding 1, criterion 2: strict policy refuses and still names the term.
// ---------------------------------------------------------------------------

#[test]
fn strict_undeclared_term_is_refused_and_named_in_ontology_terms() {
    let (store, digest) = loaded_store();
    let sparql = format!(
        "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story . OPTIONAL {{ ?s <{UNDECLARED}> ?o }} }}"
    );
    let frames = [tools_call(1, "query", json!({"sparql": sparql}))];

    let replies = serve_frames(
        &store,
        &discover_config(&digest, PolicyMode::Strict),
        &frames,
    );

    let envelope = result_envelope(&replies[0]);
    assert_eq!(
        envelope["status"], "refused",
        "strict policy refuses an undeclared term: {envelope}"
    );
    assert!(
        names_term(&envelope, UNDECLARED),
        "the refused term IRI is named in ontology_terms: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Finding 2, criterion 3: the strict refusal is a JSON-RPC result, never `-32603`.
// ---------------------------------------------------------------------------

#[test]
fn strict_undeclared_term_reply_is_a_result_not_a_protocol_error() {
    let (store, digest) = loaded_store();
    let sparql = format!(
        "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story . OPTIONAL {{ ?s <{UNDECLARED}> ?o }} }}"
    );
    let frames = [tools_call(1, "query", json!({"sparql": sparql}))];

    let replies = serve_frames(
        &store,
        &discover_config(&digest, PolicyMode::Strict),
        &frames,
    );

    let reply = &replies[0];
    assert_ne!(
        reply["error"]["code"], -32603,
        "an undeclared-term refusal must not be an internal protocol error: {reply}"
    );
    let envelope = result_envelope(reply);
    assert_eq!(
        envelope["status"], "refused",
        "the refusal travels as a tool result: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Finding 2, criterion 4: an over-limit legal query refuses with the narrowing hint.
// ---------------------------------------------------------------------------

/// Seeds enough `fx:Story` instances to push a limitless query past the engine's `LIMIT ≤ 100`.
fn seed_stories(store: &MemoryStore, count: usize) {
    let quads: Vec<Quad> = (0..count)
        .map(|index| {
            Quad::new(
                NamedNode::new(format!("urn:ex:story-{index}")).expect("subject IRI"),
                NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type")
                    .expect("rdf:type"),
                NamedNode::new(format!("{FX}Story")).expect("Story class IRI"),
                GraphName::DefaultGraph,
            )
        })
        .collect();
    store
        .commit_transform(&TransformRequest {
            add: &quads,
            retract: &[],
            expected_head: None,
            transform_id: "over-limit-seed",
        })
        .expect("seed stories past the row cap");
}

#[test]
fn over_limit_query_is_a_refusal_with_the_narrowing_hint() {
    let (store, digest) = loaded_store();
    // 101 seeded + the pack's one Story > MAX_LIMIT (100); the query itself is legal.
    seed_stories(&store, 101);
    let sparql = format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}");
    let frames = [tools_call(1, "query", json!({"sparql": sparql}))];

    let replies = serve_frames(
        &store,
        &discover_config(&digest, PolicyMode::Strict),
        &frames,
    );

    let envelope = result_envelope(&replies[0]);
    assert_eq!(
        envelope["status"], "refused",
        "an over-limit query is refused, not truncated: {envelope}"
    );
    assert!(
        envelope["completeness"]["note"]
            .as_str()
            .is_some_and(|note| note.contains("LIMIT")),
        "the refusal keeps the narrowing hint naming LIMIT in completeness.note: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Finding 2, criterion 5: SPARQL Update is a refusal result, not a protocol error.
// ---------------------------------------------------------------------------

#[test]
fn sparql_update_is_a_refusal_result_not_a_protocol_error() {
    let (store, digest) = loaded_store();
    let sparql = "INSERT DATA { <urn:ex:s> <urn:ex:p> <urn:ex:o> }";
    let frames = [tools_call(1, "query", json!({"sparql": sparql}))];

    let replies = serve_frames(
        &store,
        &discover_config(&digest, PolicyMode::Strict),
        &frames,
    );

    let envelope = result_envelope(&replies[0]);
    assert_eq!(
        envelope["status"], "refused",
        "SPARQL Update is refused as a tool result (§3.2: no Update): {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Finding 2, criterion 6: protocol errors stay protocol errors.
// ---------------------------------------------------------------------------

/// A store that cannot snapshot: the query engine's store fault, which must remain `-32603`.
struct FaultStore;

impl Store for FaultStore {
    fn open(_: &Path) -> Result<Self, StoreError> {
        Ok(FaultStore)
    }

    fn commit_version(&self) -> Result<u64, StoreError> {
        Err(StoreError::Backend("fault-store cannot read".to_owned()))
    }

    fn commit_transform(&self, _: &TransformRequest<'_>) -> Result<Commit, StoreError> {
        Err(StoreError::Backend("fault-store cannot write".to_owned()))
    }

    fn snapshot(&self) -> Result<Snapshot, StoreError> {
        Err(StoreError::Backend(
            "fault-store cannot snapshot".to_owned(),
        ))
    }
}

#[test]
fn unknown_tool_and_store_fault_stay_protocol_errors() {
    let (store, digest) = loaded_store();
    let frames = [
        tools_call(1, "no-such-tool", json!({})),
        tools_call(
            2,
            "query",
            json!({"sparql": "SELECT ?s WHERE { ?s ?p ?o }"}),
        ),
    ];

    let replies = serve_frames(
        &store,
        &discover_config(&digest, PolicyMode::Strict),
        &frames,
    );

    // Unknown tool: an error frame, not a tool result.
    let unknown = &replies[0];
    assert!(
        unknown.get("result").is_none(),
        "an unknown tool must not be answered as a tool result: {unknown}"
    );
    assert!(
        unknown.get("error").is_some(),
        "an unknown tool yields a JSON-RPC error frame: {unknown}"
    );

    // Store fault: still the internal-error code.
    let digest = digest.clone();
    let fault_config = discover_config(&digest, PolicyMode::Strict);
    let fault_frames = [tools_call(
        1,
        "query",
        json!({"sparql": "SELECT ?s WHERE { ?s ?p ?o }"}),
    )];
    let fault = FaultStore;
    let fault_replies = {
        let mut input = String::new();
        for frame in &fault_frames {
            input.push_str(&frame.to_string());
            input.push('\n');
        }
        let mut output = Vec::new();
        transport::serve(&fault, &fault_config, input.as_bytes(), &mut output)
            .expect("the transport answers every frame it is given");
        String::from_utf8(output)
            .expect("replies are UTF-8 JSON-RPC frames")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("one JSON frame"))
            .collect::<Vec<_>>()
    };
    let fault_reply = &fault_replies[0];
    assert!(
        fault_reply.get("result").is_none(),
        "a store fault is not answered as a tool result: {fault_reply}"
    );
    assert_eq!(
        fault_reply["error"]["code"], -32603,
        "a store fault still maps to JSON-RPC internal error: {fault_reply}"
    );
}

// ---------------------------------------------------------------------------
// Finding 3: uncited data is a refusal, not a protocol error.
//
// `Uncited` is the ADR-0004 refusal for data the store cannot cite: no pack binding for the
// graph it was read from (src/query.rs `citation_for`). Its message names the graph and carries
// the corrective hint ("load the graph through the pack loader before querying it"), and
// `describe` documents it as a typed refusal (src/describe.rs:40). Both tools must therefore
// answer `status: "refused"` in a JSON-RPC *result*, exactly like the other refusals above.
// ---------------------------------------------------------------------------

const UNBOUND_GRAPH: &str = "urn:graph:unbound";
const UNBOUND_SUBJECT: &str = "urn:ex:uncited-story";

/// Loads the fixture pack (so `fx:Story` is declared, not an undeclared term) and then seeds an
/// `fx:Story` instance in a named graph with no `urn:graph:provenance` binding — the same shape
/// `tests/query.rs:899` and `tests/pack_citations.rs:386` use: data committed directly, without
/// the #66 graph binding the pack loader adds.
fn uncited_store() -> (MemoryStore, String) {
    let (store, digest) = loaded_store();
    let quad = Quad::new(
        NamedNode::new(UNBOUND_SUBJECT).expect("subject IRI"),
        NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type").expect("rdf:type"),
        NamedNode::new(format!("{FX}Story")).expect("Story class IRI"),
        GraphName::NamedNode(NamedNode::new(UNBOUND_GRAPH).expect("graph IRI")),
    );
    store
        .commit_transform(&TransformRequest {
            add: &[quad],
            retract: &[],
            expected_head: None,
            transform_id: "uncited-seed",
        })
        .expect("seed data the store cannot cite");
    (store, digest)
}

/// ADR-0004 names the graph (or the subject read from it); `ontology_terms` is the settled
/// carrier for named terms in a refusal envelope.
fn names_uncited_thing(envelope: &Value) -> bool {
    names_term(envelope, UNBOUND_GRAPH) || names_term(envelope, UNBOUND_SUBJECT)
}

/// The hint is preserved in `completeness.note`; accept its substance, not exact wording.
fn note_preserves_hint(envelope: &Value) -> bool {
    envelope["completeness"]["note"]
        .as_str()
        .is_some_and(|note| {
            let note = note.to_lowercase();
            note.contains("pack loader") || note.contains("cite") || note.contains("assertion")
        })
}

#[test]
fn uncited_query_is_a_refusal_result_not_a_protocol_error() {
    let (store, digest) = uncited_store();
    let sparql = format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}");
    // #86: the uncitable graph must be attached, or the read would simply not see it.
    let frames = [tools_call(
        1,
        "query",
        json!({"sparql": sparql, "graphs": [UNBOUND_GRAPH]}),
    )];

    let replies = serve_frames(
        &store,
        &discover_config(&digest, PolicyMode::Strict),
        &frames,
    );
    let reply = &replies[0];
    assert_ne!(
        reply["error"]["code"], -32603,
        "an uncited-data refusal must not be an internal protocol error: {reply}"
    );
    let envelope = result_envelope(reply);
    assert_eq!(
        envelope["status"], "refused",
        "uncited data is a refusal result, not a protocol error: {envelope}"
    );
    assert!(
        names_uncited_thing(&envelope),
        "the uncited graph or subject is named in ontology_terms: {envelope}"
    );
    assert!(
        note_preserves_hint(&envelope),
        "the corrective hint is preserved in completeness.note: {envelope}"
    );
}

#[test]
fn uncited_describe_is_a_refusal_result_not_a_protocol_error() {
    let (store, digest) = uncited_store();
    let frames = [tools_call(
        1,
        "describe",
        json!({"iri": format!("{FX}Story"), "graphs": [UNBOUND_GRAPH]}),
    )];

    let replies = serve_frames(
        &store,
        &discover_config(&digest, PolicyMode::Strict),
        &frames,
    );
    let reply = &replies[0];
    assert_ne!(
        reply["error"]["code"], -32603,
        "an uncited-data refusal must not be an internal protocol error: {reply}"
    );
    let envelope = result_envelope(reply);
    assert_eq!(
        envelope["status"], "refused",
        "uncited data is a refusal result, not a protocol error: {envelope}"
    );
    assert!(
        names_uncited_thing(&envelope),
        "the uncited graph or subject is named in ontology_terms: {envelope}"
    );
    assert!(
        note_preserves_hint(&envelope),
        "the corrective hint is preserved in completeness.note: {envelope}"
    );
}
