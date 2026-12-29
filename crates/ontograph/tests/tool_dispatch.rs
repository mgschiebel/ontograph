// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `tools/call` dispatch (ticket #70, service spec §3.1–§3.3/§3.5).
//!
//! What these tests lock down, and nothing more:
//! - `tools/call` with `{"name":"query","arguments":{"sparql":"..."}}` reaches the query
//!   library entry point and answers through the shared §3.3 envelope;
//! - `tools/call` with `{"name":"describe","arguments":{"iri":"..."}}` answers the same way;
//! - an unknown tool name is a JSON-RPC error reply, not a panic or a dropped frame, and the
//!   per-frame loop keeps serving;
//! - a follow-up page's arguments (`{"handle","cursor"}` only, per #15/#51) reach the same
//!   dispatcher for every registered tool, not a query-only branch;
//! - non-`tools/call` frames are unchanged: discover answers and an unknown method keeps
//!   `-32601`.
//!
//! The seam under test is the existing newline JSON-RPC transport:
//! [`ontograph::transport::serve`] over an in-memory store, exactly as
//! `tests/stdio_transport.rs` and `tests/discover.rs` already exercise the transport and the
//! library separately.
//!
//! The tool argument shapes are the ones #51 pins: `query` takes `{"sparql": "..."}`,
//! `describe` takes `{"iri": "..."}` (research #22: tool arguments take IRIs), and a subsequent
//! page takes only `{"handle": "...", "cursor": "..."}` (service spec §3.4, #15). The result
//! carries the §3.3 envelope alongside MCP's `content`/`structuredContent` carrier, pinned by
//! `tests/mcp_carrier.rs` (#84); the helper's other shapes are historical tolerance.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";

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

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    })
}

fn tools_call(id: u64, name: &str, arguments: Value) -> Value {
    request(
        id,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    )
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

/// The §3.3 tool envelope, whether the server returns it directly, as `structuredContent`, or
/// as a serialized text block — the three shapes the #15 spike's client accepted (#51 pins the
/// same choice for the remote transport).
fn tool_envelope(reply: &Value) -> Value {
    let result = rpc_result(reply);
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

fn assert_one_reply_per_request(frames: &[Value], replies: &[Value]) {
    assert_eq!(
        replies.len(),
        frames.len(),
        "every request gets exactly one reply frame: {replies:?}"
    );
    for (frame, reply) in frames.iter().zip(replies) {
        assert_eq!(
            reply["id"], frame["id"],
            "the reply echoes its request id, so no frame was dropped or reordered"
        );
    }
}

// ---------------------------------------------------------------------------
// Criterion: `query` answers through `tools/call`.
// ---------------------------------------------------------------------------

#[test]
fn tools_call_query_answers_through_the_shared_envelope() {
    let (store, digest) = loaded_store();
    let sparql = format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}");
    let frames = [tools_call(1, "query", json!({"sparql": sparql}))];

    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    assert_one_reply_per_request(&frames, &replies);

    let envelope = tool_envelope(&replies[0]);
    assert_eq!(
        envelope["status"], "ok",
        "the query matches the pack's declared Story: {envelope}"
    );
    assert!(
        envelope["facts"]
            .as_array()
            .is_some_and(|facts| !facts.is_empty()),
        "the matched row travels in the envelope's facts: {envelope}"
    );
    assert!(
        envelope["citations"]
            .as_array()
            .is_some_and(|citations| !citations.is_empty()),
        "a query answer carries its store citation: {envelope}"
    );
    assert_eq!(
        envelope["completeness"]["total_matches"], 1,
        "the pack has exactly one Story row: {envelope}"
    );
    assert_eq!(
        envelope["completeness"]["returned"], 1,
        "the complete one-row result is returned, not silently dropped: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Criterion: `describe` answers through `tools/call` the same way.
// ---------------------------------------------------------------------------

#[test]
fn tools_call_describe_answers_the_same_way() {
    let (store, digest) = loaded_store();
    let frames = [tools_call(
        1,
        "describe",
        json!({"iri": format!("{FX}Story")}),
    )];

    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    assert_one_reply_per_request(&frames, &replies);

    let envelope = tool_envelope(&replies[0]);
    assert_eq!(
        envelope["status"], "ok",
        "the pack declares fx:Story: {envelope}"
    );
    assert_eq!(
        envelope["completeness"]["total_matches"], 1,
        "fx:Story has one instance in the pack: {envelope}"
    );
    assert_eq!(
        envelope["completeness"]["returned"], 1,
        "the instance travels in the envelope's facts: {envelope}"
    );
    let citation = envelope["citations"]
        .as_array()
        .and_then(|citations| citations.first())
        .unwrap_or_else(|| panic!("describe carries no citation: {envelope}"));
    assert_eq!(
        citation["graph"], DEFAULT_GRAPH,
        "the fact is cited from the graph it was read from: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Criterion: an unknown tool name is a JSON-RPC error, and the loop keeps serving.
// ---------------------------------------------------------------------------

#[test]
fn unknown_tool_name_is_a_jsonrpc_error_and_the_loop_keeps_serving() {
    let (store, digest) = loaded_store();
    let sparql = format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}");
    let frames = [
        tools_call(1, "query", json!({"sparql": sparql})),
        tools_call(2, "no-such-tool", json!({})),
        request(3, "server/discover", json!({})),
    ];

    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    assert_one_reply_per_request(&frames, &replies);

    // A known tool answers, so a rejected tools/call is about the unknown name, not about
    // `tools/call` being absent from the dispatch table.
    let known = tool_envelope(&replies[0]);
    assert_eq!(
        known["status"], "ok",
        "a known tool answers before the unknown one: {known}"
    );

    let reply = &replies[1];
    assert!(
        reply.get("result").is_none(),
        "an unknown tool must not be answered as a tool result: {reply}"
    );
    let error = reply
        .get("error")
        .unwrap_or_else(|| panic!("an unknown tool yields a JSON-RPC error: {reply}"));
    assert!(
        error["code"].as_i64().is_some_and(|code| code < 0),
        "the error carries a JSON-RPC error code: {error}"
    );

    // Criterion: the bad tools/call does not poison the stream.
    assert_eq!(replies[2]["id"], 3, "the next frame is still served");
    let discover = rpc_result(&replies[2]);
    assert_eq!(
        discover["supportedVersions"],
        json!(["2026-07-28"]),
        "discover still answers after an unknown tool: {discover}"
    );
}

// ---------------------------------------------------------------------------
// Criterion: page-follow-up arguments reach the same, non-query-specific dispatcher.
//
// A follow-up page carries only `handle` and `cursor` (#15, #51); the first-page arguments are
// gone. Dispatch is therefore selected by the tool name, not by which argument keys are
// present, and it must be one code path for query and describe alike. Paging itself is #48/#51,
// so this test only requires that the frame reaches the tool dispatcher rather than being
// refused as an unknown method before any tool sees it.
// ---------------------------------------------------------------------------

#[test]
fn follow_up_page_arguments_reach_the_dispatcher_for_query_and_describe() {
    let (store, digest) = loaded_store();
    let page = json!({
        "handle": "0123456789abcdef0123456789abcdef",
        "cursor": "0123456789abcdef0123456789abcdef.000000000001",
    });
    let frames = [
        tools_call(1, "query", page.clone()),
        tools_call(2, "describe", page),
        request(3, "server/discover", json!({})),
    ];

    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    assert_one_reply_per_request(&frames, &replies);

    for (reply, name) in replies[..2].iter().zip(["query", "describe"]) {
        assert_eq!(
            reply["jsonrpc"], "2.0",
            "{name}: a follow-up page still gets one JSON-RPC frame"
        );
        if let Some(error) = reply.get("error") {
            assert_ne!(
                error["code"].as_i64(),
                Some(-32601),
                "{name}: a known tool's page arguments must reach the dispatcher, not be refused as an unknown method: {reply}"
            );
        } else {
            assert!(
                reply.get("result").is_some(),
                "{name}: a dispatched page frame must carry a result or an error: {reply}"
            );
        }
    }

    assert_eq!(
        replies[2]["id"], 3,
        "the loop keeps serving after page-shaped frames"
    );
    assert!(
        replies[2].get("result").is_some(),
        "discover is unchanged after tools/call traffic: {}",
        replies[2]
    );
}

// ---------------------------------------------------------------------------
// Criterion: no non-`tools/call` behaviour changed.
// ---------------------------------------------------------------------------

#[test]
fn discover_and_unknown_method_frames_are_unchanged() {
    let (store, digest) = loaded_store();
    let frames = [
        request(1, "server/discover", json!({})),
        request(2, "resources/list", json!({})),
    ];

    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    assert_one_reply_per_request(&frames, &replies);

    let discover = rpc_result(&replies[0]);
    assert_eq!(
        discover["supportedVersions"],
        json!(["2026-07-28"]),
        "discover still answers the same way: {discover}"
    );
    assert_eq!(
        discover["capabilities"]["tools"],
        json!({}),
        "the tools capability did not change shape: {discover}"
    );

    let reply = &replies[1];
    assert!(
        reply.get("result").is_none(),
        "an unserved method is still an error: {reply}"
    );
    assert_eq!(
        reply["error"]["code"], -32601,
        "an unknown method is still JSON-RPC method-not-found: {reply}"
    );
}
