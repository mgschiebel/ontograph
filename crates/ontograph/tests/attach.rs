// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #86: attach sets — a per-call `graphs` scope on every read (service spec §10.3).
//!
//! A workspace is client-side, so the service only sees graph names. Omitted `graphs` means
//! `urn:graph:default` only; naming graphs scopes the read to their union, and each row keeps the
//! citation of the graph it came from. There is no registry: an unpopulated graph reads as
//! `no_results`, and a transform write creates it implicitly. A graph with data that cannot be
//! cited refuses the whole read, naming the graph.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::{GraphName, NamedNode, Quad};
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const STORY: &str = "https://graph-rag.example/t37/pack#Story";
const ACTOR: &str = "urn:actor:alice";
const AT: &str = "2026-12-14T10:00:00.000Z";
const DOCS: &str = "urn:graph:docs";
const TEAM: &str = "urn:graph:team";
const STORY_ONE: &str = "https://graph-rag.example/t37/pack#story-1";

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn loaded_store() -> (MemoryStore, String) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the fixture pack loads");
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
        writes: WritePolicy::Enabled,
        mode: PolicyMode::Lenient,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    }
}

fn tools_call(id: u64, name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    })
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
        .expect("replies are UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON frame per line"))
        .collect()
}

fn envelope(reply: &Value) -> Value {
    reply["result"]["structuredContent"].clone()
}

/// Assert one triple into a named graph through the served transform tool.
fn assert_in_graph(
    store: &MemoryStore,
    config: &DiscoverConfig,
    graph: &str,
    subject: &str,
    id: u64,
) {
    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        id,
        "transform",
        json!({
            "actor": ACTOR,
            "client_id": format!("attach-{id}-{}", graph.rsplit(':').next().unwrap_or("g")),
            "policy": "fail",
            "at": AT,
            "valid_from": AT,
            "assert": [{
                "subject": subject,
                "predicate": RDF_TYPE,
                "object": STORY,
                "graph": graph,
            }],
            "expected_head": head,
        }),
    )];
    let reply = &serve_frames(store, config, &frames)[0];
    let transformed = envelope(reply);
    assert_eq!(
        transformed["status"], "ok",
        "the transform commits: {transformed}"
    );
}

fn query(store: &MemoryStore, config: &DiscoverConfig, graphs: Option<Value>) -> Value {
    let sparql = format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}");
    let mut arguments = json!({"sparql": sparql});
    if let Some(graphs) = graphs {
        arguments["graphs"] = graphs;
    }
    let frames = [tools_call(1, "query", arguments)];
    envelope(&serve_frames(store, config, &frames)[0])
}

fn subjects(envelope: &Value) -> Vec<String> {
    envelope["facts"]
        .as_array()
        .expect("facts array")
        .iter()
        .map(|fact| fact["text"].as_str().expect("fact text").to_owned())
        .collect()
}

// ---------------------------------------------------------------------------
// Scope
// ---------------------------------------------------------------------------

#[test]
fn omitted_graphs_reads_the_default_graph_only() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    assert_in_graph(&store, &config, DOCS, "urn:ex:docs-story", 1);

    let default = query(&store, &config, None);
    assert_eq!(default["status"], "ok", "{default}");
    let facts = subjects(&default);
    assert!(
        facts
            .iter()
            .all(|fact| fact.contains(FX) && !fact.contains("docs-story")),
        "a bare read is the default graph: {facts:?}"
    );

    let docs = query(&store, &config, Some(json!([DOCS])));
    let facts = subjects(&docs);
    assert_eq!(facts.len(), 1, "the attached graph's one row: {facts:?}");
    assert!(facts[0].contains("docs-story"), "{facts:?}");
    assert_eq!(
        docs["citations"][0]["graph"], DOCS,
        "the row keeps its own graph citation: {docs}"
    );
}

#[test]
fn an_attach_set_is_the_union_and_rows_keep_their_graphs() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    assert_in_graph(&store, &config, DOCS, "urn:ex:docs-story", 1);
    assert_in_graph(&store, &config, TEAM, "urn:ex:team-story", 2);

    let union = query(&store, &config, Some(json!([DOCS, TEAM])));
    assert_eq!(union["status"], "ok", "{union}");
    let mut graphs: Vec<String> = union["citations"]
        .as_array()
        .expect("citations")
        .iter()
        .map(|citation| citation["graph"].as_str().expect("graph").to_owned())
        .collect();
    graphs.sort();
    assert_eq!(
        graphs,
        [DOCS, TEAM],
        "each row cites its own graph: {union}"
    );

    let only_team = query(&store, &config, Some(json!([TEAM])));
    assert_eq!(subjects(&only_team).len(), 1, "{only_team}");
    assert!(subjects(&only_team)[0].contains("team-story"));
}

#[test]
fn an_unpopulated_attached_graph_is_no_results_not_an_error() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    let envelope = query(&store, &config, Some(json!(["urn:graph:never-written"])));
    assert_eq!(
        envelope["status"], "no_results",
        "lazy creation: attaching an empty graph creates nothing and is not an error: {envelope}"
    );
}

#[test]
fn trace_on_an_empty_attach_set_is_no_results() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    let frames = [tools_call(
        1,
        "trace",
        json!({"from": STORY_ONE, "graphs": ["urn:graph:never-written"]}),
    )];
    let traced = envelope(&serve_frames(&store, &config, &frames)[0]);
    assert_eq!(
        traced["status"], "no_results",
        "an attach set with no data is an answer, not a path gap: {traced}"
    );
}

#[test]
fn the_default_graph_is_exempt_from_the_attach_pre_check() {
    // A bare store: the default graph has raw data and no pack binding, and the query matches
    // nothing. Decision 4 exempts the default graph from the scope pre-check, so this is
    // `no_results`; a matching query (citation_priority.rs) still refuses at row level.
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    store
        .commit_transform(&TransformRequest {
            add: &[Quad::new(
                NamedNode::new("urn:ex:raw").expect("subject"),
                NamedNode::new(RDFS_LABEL).expect("predicate"),
                NamedNode::new("urn:ex:label").expect("object"),
                GraphName::DefaultGraph,
            )],
            retract: &[],
            expected_head: None,
            transform_id: "attach-default-raw",
        })
        .expect("seed raw default data");
    let config = DiscoverConfig {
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
    };
    let envelope = query(&store, &config, None);
    assert_eq!(
        envelope["status"], "no_results",
        "the default graph is not refused by the scope pre-check: {envelope}"
    );
}

#[test]
fn discover_reports_the_attach_mechanism_not_a_set() {
    let (store, digest) = loaded_store();
    let frame = json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": {}});
    let reply = &serve_frames(&store, &discover_config(&digest), &[frame])[0];
    let manifest = &reply["result"]["_meta"]["ontograph/manifest"];
    assert_eq!(
        manifest["graphs"]["scope"], "per-call",
        "the mechanism, not a set: {manifest}"
    );
    assert_eq!(
        manifest["graphs"]["default"], "urn:graph:default",
        "{manifest}"
    );
}

#[test]
fn a_transform_creates_a_named_graph_implicitly() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    let before = query(&store, &config, Some(json!([TEAM])));
    assert_eq!(before["status"], "no_results", "{before}");

    assert_in_graph(&store, &config, TEAM, "urn:ex:team-story", 1);
    let after = query(&store, &config, Some(json!([TEAM])));
    assert_eq!(
        after["status"], "ok",
        "the write created the graph: {after}"
    );
    assert_eq!(subjects(&after).len(), 1);
}

#[test]
fn an_attached_graph_with_uncitable_data_refuses_the_whole_read() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    // Raw quads with neither a per-quad assertion nor a pack binding. Deliberately *not* a
    // `fx:Story`, so the default graph's rows match the query and only the pre-check can refuse:
    // without it the read would answer `ok` while silently dropping the attached graph.
    store
        .commit_transform(&TransformRequest {
            add: &[Quad::new(
                NamedNode::new("urn:ex:raw").expect("subject"),
                NamedNode::new(RDFS_LABEL).expect("predicate"),
                NamedNode::new("urn:ex:label").expect("object"),
                GraphName::NamedNode(NamedNode::new("urn:graph:raw").expect("graph")),
            )],
            retract: &[],
            expected_head: None,
            transform_id: "attach-raw",
        })
        .expect("seed uncitable data");

    let envelope = query(
        &store,
        &config,
        Some(json!(["urn:graph:default", "urn:graph:raw"])),
    );
    assert_eq!(
        envelope["status"], "refused",
        "an uncitable attached graph refuses rather than answering from the rest: {envelope}"
    );
    assert!(
        envelope["ontology_terms"]
            .as_array()
            .is_some_and(|terms| terms.iter().any(|term| term == "urn:graph:raw")),
        "the refusal names the graph: {envelope}"
    );
}

#[test]
fn an_empty_or_service_attach_set_is_refused() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    let empty = query(&store, &config, Some(json!([])));
    assert_eq!(empty["status"], "refused", "an empty attach set: {empty}");

    let shapes = query(&store, &config, Some(json!(["urn:graph:shapes"])));
    assert_eq!(
        shapes["status"], "refused",
        "service structure cannot be attached: {shapes}"
    );
}

// ---------------------------------------------------------------------------
// The other reads take the same scope
// ---------------------------------------------------------------------------

#[test]
fn describe_and_explain_are_scoped_by_the_attach_set() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    assert_in_graph(&store, &config, DOCS, "urn:ex:docs-story", 1);

    // `describe` answers for a class or predicate: the class's instances follow the attach set.
    let unscoped = [tools_call(1, "describe", json!({"iri": STORY}))];
    let described = envelope(&serve_frames(&store, &config, &unscoped)[0]);
    assert!(
        !subjects(&described)
            .iter()
            .any(|fact| fact.contains("docs-story")),
        "the default read does not see the docs graph: {described}"
    );

    let scoped = [tools_call(
        2,
        "describe",
        json!({"iri": STORY, "graphs": [DOCS]}),
    )];
    let described = envelope(&serve_frames(&store, &config, &scoped)[0]);
    assert_eq!(described["status"], "ok", "{described}");
    assert_eq!(subjects(&described).len(), 1, "{described}");
    assert!(
        subjects(&described)[0].contains("docs-story"),
        "{described}"
    );

    let scoped_explain = [tools_call(
        3,
        "explain",
        json!({"iri": "urn:ex:docs-story", "graphs": [DOCS]}),
    )];
    let explained = envelope(&serve_frames(&store, &config, &scoped_explain)[0]);
    assert_eq!(explained["status"], "ok", "{explained}");

    let unscoped_explain = [tools_call(
        4,
        "explain",
        json!({"iri": "urn:ex:docs-story"}),
    )];
    let explained = envelope(&serve_frames(&store, &config, &unscoped_explain)[0]);
    assert_eq!(
        explained["status"], "no_results",
        "an explanation is scoped like the other reads: {explained}"
    );
}

#[test]
fn trace_walks_only_attached_graphs() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest);
    // The fixture's own story graph lives in urn:graph:default.
    let story = "https://graph-rag.example/t37/pack#story-1";
    let scoped = [tools_call(
        1,
        "trace",
        json!({"from": story, "graphs": [DOCS]}),
    )];
    let traced = envelope(&serve_frames(&store, &config, &scoped)[0]);
    assert_ne!(
        traced["status"], "ok",
        "an unattached graph's edges are not walked: {traced}"
    );

    let default = [tools_call(2, "trace", json!({"from": story}))];
    let traced = envelope(&serve_frames(&store, &config, &default)[0]);
    assert_eq!(
        traced["status"], "ok",
        "the default graph is walked: {traced}"
    );
}
