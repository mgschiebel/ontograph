// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `tools/list` (MCP revision 2026-07-28, tools § "Capabilities").
//!
//! What these tests lock down:
//! - a server that declares the `tools` capability answers `tools/list` instead of `-32601`;
//! - the catalog is the discover manifest's served set, in the same order, with a JSON Schema
//!   per tool, and it does not change between calls;
//! - every result carries `resultType`, and a list result carries its caching hints.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::Path;

const SERVED: [&str; 7] = [
    "query",
    "as_of",
    "describe",
    "trace",
    "explain",
    "transform",
    "schema",
];

fn fixture_store() -> (MemoryStore, DiscoverConfig) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack");
    let loaded = load_pack(&pack, &store).expect("the #37 fixture pack loads");
    let config = DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{}", loaded.pack_digest),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    };
    (store, config)
}

fn serve_frames(store: &MemoryStore, config: &DiscoverConfig, frames: &[Value]) -> Vec<Value> {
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
        .map(|line| serde_json::from_str(line).expect("one JSON frame per line"))
        .collect()
}

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

#[test]
fn tools_list_serves_the_catalog_with_schemas_and_caching_hints() {
    let (store, config) = fixture_store();
    let replies = serve_frames(&store, &config, &[request(1, "tools/list", json!({}))]);
    let result = &replies[0]["result"];

    assert_eq!(
        result["resultType"], "complete",
        "a result carries its type"
    );
    assert!(
        result["ttlMs"].as_u64().is_some(),
        "a list result carries its TTL: {result}"
    );
    assert_eq!(
        result["cacheScope"], "public",
        "the catalog does not vary by caller"
    );

    let tools = result["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(names, SERVED, "the served set, in a stable order");

    for tool in tools {
        let schema = &tool["inputSchema"];
        assert_eq!(
            schema["type"], "object",
            "{} needs an object inputSchema",
            tool["name"]
        );
        assert!(
            tool["description"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "{} needs a description",
            tool["name"]
        );
    }
    assert_eq!(
        tools[2]["inputSchema"]["required"],
        json!(["iri"]),
        "describe takes one IRI"
    );
    assert_eq!(
        tools[5]["inputSchema"]["required"],
        json!(["actor"]),
        "transform takes an actor"
    );
}

#[test]
fn tools_list_is_deterministic_and_tools_call_results_carry_a_result_type() {
    let (store, config) = fixture_store();
    let replies = serve_frames(
        &store,
        &config,
        &[
            request(1, "tools/list", json!({})),
            request(2, "tools/list", json!({})),
            request(
                3,
                "tools/call",
                json!({"name": "query", "arguments": {"sparql": "SELECT ?s WHERE { ?s a ?o } LIMIT 1"}}),
            ),
        ],
    );

    assert_eq!(
        replies[0]["result"], replies[1]["result"],
        "the catalog does not change between calls"
    );
    assert_eq!(
        replies[2]["result"]["resultType"], "complete",
        "every tools/call result carries its type"
    );
}
