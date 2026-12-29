// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #87: provenance reads are scoped by `dcterms:isPartOf` (service spec §10.4).
//!
//! One `urn:graph:provenance` store holds every graph's activity; an attach-scoped read returns
//! provenance only for statements whose `dcterms:isPartOf` graph is attached. A direct **assertion**
//! IRI remains readable by IRI (an `urn:activity:` IRI is not: it is not an assertion record). The
//! single provenance graph is not an access-control boundary: a same-uid caller who knows an
//! assertion IRI can read its activity.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::Term;
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const STORY: &str = "https://graph-rag.example/t37/pack#Story";
const SHARED: &str = "urn:ex:shared";
const TEAM: &str = "urn:graph:team";
const AT: &str = "2026-12-14T10:00:00.000Z";

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn loaded_store() -> (MemoryStore, String) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the fixture pack loads");
    (store, loaded.pack_digest)
}

fn config(digest: &str) -> DiscoverConfig {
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

fn serve(store: &MemoryStore, config: &DiscoverConfig, frames: &[Value]) -> Vec<Value> {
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

fn assert_shared_in(
    store: &MemoryStore,
    config: &DiscoverConfig,
    graph: &str,
    actor: &str,
    id: u64,
) {
    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        id,
        "transform",
        json!({
            "actor": actor,
            "client_id": format!("prov-{graph}-{id}"),
            "expected_head": head,
            "policy": "fail",
            "at": AT,
            "valid_from": AT,
            "assert": [{
                "subject": SHARED,
                "predicate": RDF_TYPE,
                "object": STORY,
                "graph": graph,
            }],
        }),
    )];
    let transformed = envelope(&serve(store, config, &frames)[0]);
    assert_eq!(transformed["status"], "ok", "{transformed}");
}

/// The assertion IRI whose `dcterms:isPartOf` names `graph`.
fn assertion_in(store: &MemoryStore, graph: &str) -> String {
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    let provenance = ontograph::model::GraphName::NamedNode(
        ontograph::model::NamedNode::new("urn:graph:provenance").expect("provenance IRI"),
    );
    quads
        .iter()
        .filter(|quad| quad.graph_name == provenance)
        .filter(|quad| quad.predicate.as_str() == DCTERMS_IS_PART_OF)
        .find(|quad| {
            quad.object == Term::NamedNode(ontograph::model::NamedNode::new(graph).unwrap())
        })
        .map(|quad| match Term::from(quad.subject.clone()) {
            Term::NamedNode(node) => node.as_str().to_owned(),
            other => panic!("an assertion subject is an IRI: {other:?}"),
        })
        .expect("the transform wrote a provenance record")
}

fn facts(envelope: &Value) -> Vec<String> {
    envelope["facts"]
        .as_array()
        .expect("facts")
        .iter()
        .map(|fact| fact["text"].as_str().expect("fact text").to_owned())
        .collect()
}

#[test]
fn an_attach_scoped_explanation_returns_only_the_attached_graphs_provenance() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    assert_shared_in(&store, &config, "urn:graph:default", "urn:actor:alice", 1);
    assert_shared_in(&store, &config, TEAM, "urn:actor:bob", 2);

    let default = [tools_call(3, "explain", json!({"iri": SHARED}))];
    let default = envelope(&serve(&store, &config, &default)[0]);
    assert_eq!(default["status"], "ok", "{default}");
    let text = facts(&default).join("\n");
    assert!(
        text.contains("urn:actor:alice"),
        "the default graph's activity: {text}"
    );
    assert!(
        !text.contains("urn:actor:bob"),
        "one provenance graph, scoped by dcterms:isPartOf: {text}"
    );

    let team = [tools_call(
        4,
        "explain",
        json!({"iri": SHARED, "graphs": [TEAM]}),
    )];
    let team = envelope(&serve(&store, &config, &team)[0]);
    assert_eq!(team["status"], "ok", "{team}");
    let text = facts(&team).join("\n");
    assert!(
        text.contains("urn:actor:bob"),
        "the attached graph's activity: {text}"
    );
    assert!(
        !text.contains("urn:actor:alice"),
        "the unattached graph's activity is not returned: {text}"
    );
}

#[test]
fn a_direct_assertion_iri_remains_readable_and_provenance_is_not_an_access_boundary() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    assert_shared_in(&store, &config, TEAM, "urn:actor:bob", 1);
    let assertion = assertion_in(&store, TEAM);

    // An uncitable attached graph: had the scope pre-check run before the assertion branch, this
    // read would refuse. A direct assertion IRI is a provenance read, answered first.
    store
        .commit_transform(&ontograph::store::TransformRequest {
            add: &[ontograph::model::Quad::new(
                ontograph::model::NamedNode::new("urn:ex:raw").expect("subject"),
                ontograph::model::NamedNode::new("http://www.w3.org/2000/01/rdf-schema#label")
                    .expect("predicate"),
                ontograph::model::NamedNode::new("urn:ex:label").expect("object"),
                ontograph::model::GraphName::NamedNode(
                    ontograph::model::NamedNode::new("urn:graph:raw").expect("graph"),
                ),
            )],
            retract: &[],
            expected_head: None,
            transform_id: "prov-raw",
        })
        .expect("seed uncitable data");

    // Read by IRI, with no attach set, with a scope that excludes the graph, and with an
    // uncitable graph attached: a direct provenance read is not scoped.
    for (id, arguments) in [
        (2, json!({"iri": assertion})),
        (
            3,
            json!({"iri": assertion, "graphs": ["urn:graph:default"]}),
        ),
        (4, json!({"iri": assertion, "graphs": ["urn:graph:raw"]})),
    ] {
        let frames = [tools_call(id, "explain", arguments)];
        let explained = envelope(&serve(&store, &config, &frames)[0]);
        assert_eq!(
            explained["status"], "ok",
            "a direct assertion IRI is readable: {explained}"
        );
        assert!(
            facts(&explained).join("\n").contains("urn:actor:bob"),
            "the record names its assertor: {explained}"
        );
    }
}

#[test]
fn the_provenance_graph_cannot_be_attached() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let frames = [tools_call(
        1,
        "query",
        json!({
            "sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}"),
            "graphs": ["urn:graph:provenance"],
        }),
    )];
    let refused = envelope(&serve(&store, &config, &frames)[0]);
    assert_eq!(refused["status"], "refused", "{refused}");
    // The *service-structure* rule must refuse it: provenance holds data and no citable quad, so
    // the citable pre-check would refuse too. Assert the rule that is documented.
    assert_eq!(
        refused["completeness"]["note"],
        "attach data graphs; service graphs are read by the service, not attached",
        "refused as service structure, not as uncitable data: {refused}"
    );
}
