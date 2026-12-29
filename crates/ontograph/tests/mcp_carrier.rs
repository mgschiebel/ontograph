// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! The standard MCP tool-result carrier on `tools/call` (ticket #84; service spec §3.3, #15).
//!
//! Owner decision: a `tools/call` result carries MCP's standard `content` +
//! `structuredContent` carrier **alongside** the existing §3.3 envelope fields, not instead of
//! them. What these tests lock down, and nothing more:
//! - an `ok` query result has one `type: "text"` content block whose text parses to the
//!   `structuredContent` object, while `status`/`facts`/`citations`/`path`/`ontology_terms`/
//!   `completeness` remain at the top level of `result` and agree with it;
//! - a strict-policy refusal carries the same carrier, `status: "refused"` in both places;
//! - a genuine fault (the store fault the existing refusal tests use) is still a JSON-RPC
//!   `error` frame with no `result`;
//! - `server/discover` is unchanged: a plain result object, no carrier (the carrier belongs to
//!   `tools/call` only).
//! - neither result kind sets `isError`; refusals are self-correctable answers, not tool
//!   execution errors (research #04, service spec §3.4).
//!
//! The seam is the existing newline JSON-RPC transport, [`ontograph::transport::serve`], exactly
//! as `tests/tool_dispatch.rs` and `tests/tool_refusals.rs` exercise it. The argument shapes are
//! the ones #51 pins: `query` takes `{"sparql": "..."}`.
//!
//! The text wording is deliberately not pinned: the test only requires that the text parses to
//! the same JSON object as `structuredContent`.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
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

fn discover_config(digest: &str) -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{digest}"),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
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

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn serve_frames(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    frames: &[Value],
) -> Vec<Value> {
    let mut input = String::new();
    for frame in frames {
        input.push_str(&frame.to_string());
        input.push('\n');
    }
    let mut output = Vec::new();
    transport::serve(store, config, input.as_bytes(), &mut output)
        .expect("the transport answers every frame it is given");
    String::from_utf8(output)
        .expect("replies are UTF-8 JSON-RPC frames")
        .lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("reply is not one JSON frame: {line:?}: {error}"))
        })
        .collect()
}

/// A successful `tools/call` reply's `result`; an `error` frame fails before the carrier is
/// looked at.
fn rpc_result(reply: &Value) -> &Value {
    assert_eq!(reply["jsonrpc"], "2.0", "JSON-RPC 2.0 envelope");
    assert!(
        reply.get("error").is_none(),
        "unexpected JSON-RPC error: {}",
        reply["error"]
    );
    reply
        .get("result")
        .unwrap_or_else(|| panic!("reply carries no result: {reply}"))
}

/// Reads back the MCP carrier: exactly one `type: "text"` block, non-empty text that parses to
/// a JSON object. Returns the parsed object so the caller can compare it with
/// `structuredContent`.
fn carrier_text_object(result: &Value) -> Value {
    let blocks = result
        .get("content")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("tools/call result carries no `content` array (the MCP carrier): {result}")
        });
    assert_eq!(
        blocks.len(),
        1,
        "the result carries exactly one content block: {result}"
    );
    let block = &blocks[0];
    assert_eq!(
        block["type"], "text",
        "the content block is a text block: {block}"
    );
    let text = block["text"]
        .as_str()
        .unwrap_or_else(|| panic!("the text block carries string `text`: {block}"));
    assert!(!text.is_empty(), "the text block is non-empty: {block}");
    let parsed: Value = serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("the text block is serialized JSON: {text:?}: {error}"));
    assert!(
        parsed.is_object(),
        "the text block parses to a JSON object: {parsed}"
    );
    parsed
}

/// The carrier's structured half, and the claim that it equals the text block's object.
fn structured_content(result: &Value) -> Value {
    let parsed = carrier_text_object(result);
    let structured = result.get("structuredContent").unwrap_or_else(|| {
        panic!("tools/call result carries no `structuredContent` (the MCP carrier): {result}")
    });
    assert_eq!(
        structured, &parsed,
        "structuredContent equals the object parsed from the text block: {result}"
    );
    structured.clone()
}

/// §3.2/§3.4: tool execution answers are results, not `isError` tool errors. `isError` is
/// allowed only when explicitly false.
fn assert_not_is_error(result: &Value) {
    match result.get("isError") {
        None => {}
        Some(Value::Bool(false)) => {}
        Some(other) => {
            panic!("a tool result must not set `isError` (refusals are answers): {other}")
        }
    }
}

const ENVELOPE_FIELDS: [&str; 6] = [
    "status",
    "facts",
    "citations",
    "path",
    "ontology_terms",
    "completeness",
];

/// Criterion 1: the top-level envelope survives next to the carrier, and agrees with it.
#[test]
fn ok_tools_call_carries_content_and_structured_content_alongside_the_envelope() {
    let (store, digest) = loaded_store();
    let sparql = format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}");
    let frames = [tools_call(1, "query", json!({"sparql": sparql}))];

    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    let result = rpc_result(&replies[0]);

    let structured = structured_content(result);
    assert!(
        structured.is_object(),
        "structuredContent is the envelope object: {structured}"
    );

    // The existing envelope fields are still at the top level of `result`, not only inside the
    // carrier (the owner decision: alongside, not instead of).
    for field in ENVELOPE_FIELDS {
        assert!(
            result.get(field).is_some(),
            "the top-level envelope field `{field}` is still present: {result}"
        );
        assert!(
            structured.get(field).is_some(),
            "structuredContent carries the envelope field `{field}`: {structured}"
        );
    }

    assert_eq!(
        result["status"], "ok",
        "the query matches the pack's declared Story: {result}"
    );
    assert_eq!(
        result["status"], structured["status"],
        "the top-level status agrees with structuredContent: {result}"
    );

    let top_facts = result["facts"]
        .as_array()
        .unwrap_or_else(|| panic!("top-level facts is an array: {result}"));
    let structured_facts = structured["facts"]
        .as_array()
        .unwrap_or_else(|| panic!("structuredContent facts is an array: {structured}"));
    assert!(
        !top_facts.is_empty(),
        "the matched row travels at the top level too: {result}"
    );
    assert_eq!(
        top_facts.len(),
        structured_facts.len(),
        "the top-level fact count agrees with structuredContent: {result}"
    );

    assert_not_is_error(result);
}

// ---------------------------------------------------------------------------
// Criterion 2: a refusal carries the same shape and status in both places.
// ---------------------------------------------------------------------------

#[test]
fn refusal_tools_call_carries_content_and_structured_content_with_refused_status() {
    let (store, digest) = loaded_store();
    // OPTIONAL keeps a declared match while naming an undeclared predicate: strict policy
    // refuses the undeclared term (same query as `tests/tool_refusals.rs`).
    let sparql = format!(
        "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story . OPTIONAL {{ ?s <{UNDECLARED}> ?o }} }}"
    );
    let frames = [tools_call(1, "query", json!({"sparql": sparql}))];

    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    let result = rpc_result(&replies[0]);

    let structured = structured_content(result);

    assert_eq!(
        result["status"], "refused",
        "strict policy refuses the undeclared term at the top level: {result}"
    );
    assert_eq!(
        structured["status"], "refused",
        "structuredContent also carries the refusal status: {structured}"
    );
    assert!(
        result["facts"]
            .as_array()
            .is_some_and(|facts| facts.is_empty()),
        "a refusal carries no facts at the top level: {result}"
    );
    assert!(
        structured["facts"]
            .as_array()
            .is_some_and(|facts| facts.is_empty()),
        "a refusal carries no facts in structuredContent: {structured}"
    );

    for field in ENVELOPE_FIELDS {
        assert!(
            result.get(field).is_some(),
            "the refusal keeps the top-level envelope field `{field}`: {result}"
        );
    }

    assert_not_is_error(result);
}

// ---------------------------------------------------------------------------
// Criterion 3: a genuine fault stays a JSON-RPC error frame.
// ---------------------------------------------------------------------------

/// A store that cannot snapshot: the query engine's store fault, which must remain `-32603`
/// (the same fake `tests/tool_refusals.rs` uses).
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
fn store_fault_stays_a_jsonrpc_error_frame_not_a_tool_result() {
    let (_, digest) = loaded_store();
    let frames = [tools_call(
        1,
        "query",
        json!({"sparql": "SELECT ?s WHERE { ?s ?p ?o }"}),
    )];

    let replies = serve_frames(&FaultStore, &discover_config(&digest), &frames);
    let reply = &replies[0];

    assert!(
        reply.get("result").is_none(),
        "a store fault is not answered as a tool result (no content/isError carrier): {reply}"
    );
    let error = reply
        .get("error")
        .unwrap_or_else(|| panic!("a store fault yields a JSON-RPC error frame: {reply}"));
    assert_eq!(
        error["code"], -32603,
        "a store fault still maps to JSON-RPC internal error: {reply}"
    );
}

// ---------------------------------------------------------------------------
// Criterion 4: `server/discover` is unchanged by the carrier.
// ---------------------------------------------------------------------------

#[test]
fn discover_result_is_plain_with_no_tool_result_carrier() {
    let (store, digest) = loaded_store();
    let frames = [request(1, "server/discover", json!({}))];

    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    let result = rpc_result(&replies[0]);

    assert!(
        result.get("content").is_none(),
        "discover is not a tools/call result and carries no `content` wrapper: {result}"
    );
    assert!(
        result.get("structuredContent").is_none(),
        "discover carries no `structuredContent` carrier: {result}"
    );
    assert!(
        result.get("isError").is_none(),
        "discover is not a tool result and carries no `isError`: {result}"
    );
    assert_eq!(
        result["supportedVersions"],
        json!(["2026-07-28"]),
        "discover still answers its own payload: {result}"
    );
}
