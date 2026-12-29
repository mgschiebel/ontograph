// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `schema` (#101 W4): the declared vocabulary of the attach set, one paged fact per term with its
//! kind and `rdfs:domain`/`rdfs:range`, so a skill learns the terms instead of being refused first.
//!
//! What these tests lock down:
//! - the example pack's classes and properties are listed with their domains and ranges;
//! - a declared term from a graph outside the attach set is not listed;
//! - the result carries the pack citation and a term's `ontology_terms` are its IRIs;
//! - a store with no declarations answers `no_results`, not an error.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const PACK: &str = "https://example.org/minimal-pack#";

fn pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/minimal-pack")
}

fn config(digest: &str) -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "schema-test".to_owned(),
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

fn serve(store: &MemoryStore, config: &DiscoverConfig, frames: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for frame in frames {
        input.push_str(&frame.to_string());
        input.push('\n');
    }
    let mut output = Vec::new();
    transport::serve(store, config, input.as_bytes(), &mut output)
        .expect("the transport answers the frames");
    String::from_utf8(output)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON frame per line"))
        .collect()
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    })
}

fn loaded() -> (MemoryStore, DiscoverConfig) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&pack_dir(), &store).expect("the example pack loads");
    let config = config(&loaded.pack_digest);
    (store, config)
}

fn facts_text(envelope: &Value) -> Vec<String> {
    envelope["facts"]
        .as_array()
        .unwrap_or_else(|| panic!("facts array: {envelope}"))
        .iter()
        .map(|fact| fact["text"].as_str().expect("a text fact").to_owned())
        .collect()
}

#[test]
fn schema_lists_declared_terms_with_domain_and_range() {
    let (store, config) = loaded();
    let replies = serve(&store, &config, &[call(1, "schema", json!({}))]);
    let envelope = &replies[0]["result"];
    assert_eq!(envelope["status"], "ok", "{envelope}");
    let facts = facts_text(envelope);

    let component = facts
        .iter()
        .find(|text| text.starts_with(&format!("<{PACK}Component>")))
        .unwrap_or_else(|| panic!("Component is declared: {facts:?}"));
    assert!(
        component.contains("http://www.w3.org/2002/07/owl#Class"),
        "the class's kind is named: {component}"
    );

    let depends_on = facts
        .iter()
        .find(|text| text.starts_with(&format!("<{PACK}dependsOn>")))
        .unwrap_or_else(|| panic!("dependsOn is declared: {facts:?}"));
    assert!(
        depends_on.contains("http://www.w3.org/2000/01/rdf-schema#domain"),
        "domain is published: {depends_on}"
    );
    assert!(
        depends_on.contains(&format!("<{PACK}Component>")),
        "the range target is named: {depends_on}"
    );

    let terms = envelope["ontology_terms"]
        .as_array()
        .expect("ontology_terms lists the terms");
    assert!(
        terms
            .iter()
            .any(|term| term == &json!(format!("{PACK}Component"))),
        "ontology_terms names the listed terms: {terms:?}"
    );
    assert!(
        envelope["citations"]
            .as_array()
            .is_some_and(|c| !c.is_empty()),
        "the facts cite the pack binding: {envelope}"
    );
}

#[test]
fn schema_reads_only_the_attach_set() {
    let (store, config) = loaded();
    let out_of_scope = serve(
        &store,
        &config,
        &[call(1, "schema", json!({"graphs": ["urn:graph:other"]}))],
    );
    assert_eq!(
        out_of_scope[0]["result"]["status"], "no_results",
        "a graph with nothing declared in it lists nothing: {}",
        out_of_scope[0]
    );
    assert_eq!(
        out_of_scope[0]["result"]["facts"].as_array().map(Vec::len),
        Some(0),
        "the default graph's terms do not leak into another attach set"
    );
}

#[test]
fn schema_on_an_empty_store_is_no_results() {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let config = config("0000000000000000000000000000000000000000000000000000000000000000");
    let replies = serve(&store, &config, &[call(1, "schema", json!({}))]);
    assert_eq!(
        replies[0]["result"]["status"], "no_results",
        "no declarations is an answer, not an error: {}",
        replies[0]
    );
}
