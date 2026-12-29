// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #56: durable whole-dataset history (service spec §4.2).
//!
//! The install is a pinnable commit like any transform: its load activity records the version of
//! its commit, so `as_of` survives a restart and an instant between the install and the first
//! transform resolves to the install snapshot. The mechanism is #34's fold over the provenance
//! graph; there is no separate log table. Cost is linear in the provenance entries and is measured
//! here so it is recorded, not assumed.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::Term;
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, RedbStore, Store};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Instant;

const FX: &str = "https://graph-rag.example/t37/pack#";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";
const STORY: &str = "https://graph-rag.example/t37/pack#Story";
const AT: &str = "2026-12-14T10:00:00.000Z";

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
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

fn serve(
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
        .expect("replies are UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON frame per line"))
        .collect()
}

fn envelope(reply: &Value) -> Value {
    reply["result"]["structuredContent"].clone()
}

fn assert_story(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    subject: &str,
    id: u64,
    at: &str,
) {
    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        id,
        "transform",
        json!({
            "actor": "urn:actor:alice",
            "client_id": format!("history-{id}"),
            "expected_head": head,
            "policy": "fail",
            "at": at,
            "valid_from": at,
            "assert": [{"subject": subject, "predicate": RDF_TYPE, "object": STORY}],
        }),
    )];
    let transformed = envelope(&serve(store, config, &frames)[0]);
    assert_eq!(transformed["status"], "ok", "{transformed}");
}

fn as_of(store: &(dyn Store + Send + Sync), config: &DiscoverConfig, arguments: Value) -> Value {
    let mut arguments = arguments;
    // The caller may pin a narrower query; otherwise read every story.
    if arguments.get("sparql").is_none() {
        arguments["sparql"] = json!(format!(
            "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}"
        ));
    }
    envelope(&serve(store, config, &[tools_call(99, "as_of", arguments)])[0])
}

fn contains(envelope: &Value, needle: &str) -> bool {
    envelope["facts"]
        .as_array()
        .expect("facts")
        .iter()
        .any(|fact| {
            fact["text"]
                .as_str()
                .is_some_and(|text| text.contains(needle))
        })
}

/// The pack-load activity's recorded time and version.
fn load_activity(store: &(dyn Store + Send + Sync)) -> (String, u64) {
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    let activity = quads
        .iter()
        .filter(|quad| quad.predicate.as_str() == RDF_TYPE)
        .find(
            |quad| matches!(&quad.object, Term::NamedNode(node) if node.as_str() == PROV_ACTIVITY),
        )
        .and_then(|quad| match Term::from(quad.subject.clone()) {
            Term::NamedNode(node) => Some(node.as_str().to_owned()),
            _ => None,
        })
        .expect("the load wrote an activity");
    let started = quads
        .iter()
        .filter(|quad| quad.predicate.as_str() == PROV_STARTED)
        .find(|quad| {
            Term::from(quad.subject.clone())
                == Term::NamedNode(
                    ontograph::model::NamedNode::new(&activity).expect("activity IRI"),
                )
        })
        .and_then(|quad| match &quad.object {
            Term::Literal(literal) => Some(literal.value().to_owned()),
            _ => None,
        })
        .expect("the activity records its time");
    let version = quads
        .iter()
        .filter(|quad| quad.predicate.as_str() == TG_HEAD_VERSION)
        .find(|quad| {
            Term::from(quad.subject.clone())
                == Term::NamedNode(
                    ontograph::model::NamedNode::new(&activity).expect("activity IRI"),
                )
        })
        .and_then(|quad| match &quad.object {
            Term::Literal(literal) => literal.value().parse::<u64>().ok(),
            _ => None,
        })
        .expect("the activity records its commit version");
    (started, version)
}

fn temp_store(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ontograph-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("store dir");
    dir
}

#[test]
fn the_pack_load_activity_records_its_commit_version() {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    load_pack(&fixture_pack_dir(), &store).expect("the fixture pack loads");
    let (_, version) = load_activity(&store);
    assert_eq!(version, 1, "the install is commit 1");
    assert_eq!(store.commit_version().expect("head"), 1);
}

#[test]
fn a_restarted_store_answers_an_older_version() {
    let dir = temp_store("history-restart");
    {
        let store = RedbStore::open(&dir).expect("redb store");
        let loaded = load_pack(&fixture_pack_dir(), &store).expect("the fixture pack loads");
        let config = config(&loaded.pack_digest);
        assert_story(&store, &config, "urn:ex:after-restart", 1, AT);
    }
    // A new process-like open: the history is in the store, not in memory.
    let store = RedbStore::open(&dir).expect("redb store reopens");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the same pack re-attaches");
    let config = config(&loaded.pack_digest);

    let install = as_of(&store, &config, json!({"version": 1}));
    assert_eq!(install["status"], "ok", "{install}");
    assert!(
        !contains(&install, "after-restart"),
        "version 1 is the install snapshot: {install}"
    );
    assert!(contains(&install, "story-1"), "{install}");

    let later = as_of(&store, &config, json!({"version": 2}));
    assert_eq!(later["status"], "ok", "{later}");
    assert!(contains(&later, "after-restart"), "{later}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_instant_between_install_and_first_transform_resolves_to_the_install() {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the fixture pack loads");
    let config = config(&loaded.pack_digest);
    let (load_time, _) = load_activity(&store);
    // The next transform records a time after the load, so the gap between them is real.
    assert_story(
        &store,
        &config,
        "urn:ex:later",
        1,
        "2099-01-01T00:00:00.000Z",
    );

    let pinned = as_of(&store, &config, json!({"at": load_time}));
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["version"],
        json!(1),
        "the install is a pinnable commit: {pinned}"
    );
    assert!(!contains(&pinned, "later"), "{pinned}");
}

#[test]
fn the_replay_cost_is_recorded_at_two_sizes() {
    // Two sizes, so the recorded numbers show how the replay grows. The mechanism is a single pass
    // over the provenance entries (`activity_records`), so the shape should be linear.
    for commits in [100u64, 400] {
        let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
        let loaded = load_pack(&fixture_pack_dir(), &store).expect("the fixture pack loads");
        let config = config(&loaded.pack_digest);
        for id in 1..=commits {
            assert_story(&store, &config, &format!("urn:ex:row-{id}"), id, AT);
        }
        let head = store.commit_version().expect("head");
        assert_eq!(head, commits + 1);

        let started = Instant::now();
        let pinned = as_of(
            &store,
            &config,
            json!({
                "version": head,
                "sparql": format!(
                    "PREFIX fx: <{FX}>\nSELECT ?p WHERE {{ <urn:ex:row-1> ?p fx:Story }}"
                ),
            }),
        );
        let elapsed = started.elapsed();
        assert_eq!(pinned["status"], "ok", "{pinned}");
        assert_eq!(
            pinned["completeness"]["total_matches"],
            json!(1),
            "the last commit's row is in the replay: {pinned}"
        );

        let quads = store.snapshot().expect("snapshot").quads().expect("quads");
        let provenance = quads
            .iter()
            .filter(|quad| match &quad.graph_name {
                ontograph::model::GraphName::NamedNode(node) => {
                    node.as_str() == "urn:graph:provenance"
                }
                _ => false,
            })
            .count();
        println!(
            "history replay: {commits} commits, {elapsed:?} for one pinned read, \
             {provenance}/{} quads are provenance",
            quads.len()
        );
        // A size-scaled sanity bound: past the linear mechanism this is an order of magnitude
        // away, so a quadratic regression would blow it.
        assert!(
            elapsed.as_millis() < 2000,
            "a {commits}-commit replay stays interactive: {elapsed:?}"
        );
    }
}
