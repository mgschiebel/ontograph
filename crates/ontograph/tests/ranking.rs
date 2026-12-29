// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #57 red tests: deterministic ranking of `query` rows (service spec §3.3, §3.2 `query` row).
//!
//! What these tests lock down, and nothing more:
//! - **Validity first.** A fact whose validity is still open (current, wider) outranks a fact
//!   whose validity has lapsed, even when the lapsed fact was asserted later. The exact fact
//!   order is asserted.
//! - **Recency second.** With equal validity, the more recently asserted fact ranks first.
//! - **Determinism.** The same query, run twice in this process and once in each of two separate
//!   OS processes, returns a byte-identical `facts` array. A genuine tie (identical validity,
//!   assertion time and commit order) keeps the same relative order across those runs; the test
//!   asserts stability, never which tied fact wins.
//! - **No invented confidence.** The envelope carries no `confidence`, `score` or `certainty`
//!   key; uncertainty is carried by validity and extraction trust (§3.3, GLOSSARY "Extraction
//!   trust").
//! - **Per-fact trust and validity.** Every ranked fact carries an `extractionTrust`, and every
//!   ranked fact has a citation whose `validity` interval is present (`from`/`to`, nulls
//!   allowed).
//!
//! **Specificity, and the key order.** §3.3 says "validity, then recency, then specificity".
//! Specificity is the owner's settled definition: a fact whose class or predicate sits deeper
//! in the store's declared `rdfs:subClassOf` / `rdfs:subPropertyOf` chain ranks first, with no
//! invented score. The settled precedence is guarded pairwise: validity before recency, recency
//! before specificity, and validity before specificity, each seeded so the key order, not a tie,
//! decides the winner.
//!
//! **Bounds are hybrid** (owner decision on #31). An explicit `ORDER BY` is the agent's order:
//! evaluate and bound as written, never re-rank. A bare `LIMIT`/`OFFSET` with no `ORDER BY`
//! bounds the ranked solution: evaluate unbounded, rank by validity, then recency, then
//! specificity, and only then bound.
//!
//! Data is the #37 fixture pack's `fx:test-1 fx:verifies` statements, given per-quad assertions
//! with chosen validity and assertion time, exactly as `tests/query.rs` seeds citations. Every
//! assertion is driven through `tools/call` over the newline JSON-RPC transport, so ranking is
//! exercised as external behaviour on fixture data through the §3.3 envelope.
//!
//! The result carries the §3.3 envelope at the top level alongside MCP's `content` and
//! `structuredContent`, pinned by `tests/mcp_carrier.rs` (#84); the helper below still accepts the
//! same three historical shapes as `tests/tool_refusals.rs`, for tolerance rather than uncertainty.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const FX: &str = "https://graph-rag.example/t37/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";

// #35 reified assertion node.
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
// #43 activity vocabulary the fold reads.
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_GENERATED: &str = "http://www.w3.org/ns/prov#generated";
// #32 owns the validity vocabulary; the `urn:tg:` spike terms are the interim stand-ins.
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";

const ASSERTOR: &str = "did:example:ranking";

// ---------------------------------------------------------------------------
// Fixture data and citations
// ---------------------------------------------------------------------------

fn iri(local: &str) -> String {
    format!("{FX}{local}")
}

fn node(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI is absolute")
}

fn literal(value: &str) -> Term {
    Term::Literal(Literal::new_simple_literal(value))
}

fn provenance() -> GraphName {
    GraphName::NamedNode(node("urn:graph:provenance"))
}

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn memory() -> MemoryStore {
    MemoryStore::open(Path::new("memory")).expect("in-memory store")
}

fn loaded_store() -> (MemoryStore, String) {
    let store = memory();
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the #37 fixture pack loads");
    (store, loaded.pack_digest)
}

fn commit(store: &MemoryStore, add: &[Quad], transform_id: &str) {
    let expected_head = store.commit_version().expect("head version");
    store
        .commit_transform(&TransformRequest {
            add,
            retract: &[],
            expected_head: Some(expected_head),
            transform_id,
        })
        .expect("test data commits");
}

fn assertion_iri(index: usize) -> String {
    format!("urn:assertion:01JQ8Z{index:020}")
}

fn activity_iri(index: usize) -> String {
    format!("urn:activity:01JQ8Z{index:020}")
}

fn prov(subject: &str, predicate: &str, object: Term) -> Quad {
    Quad::new(node(subject), node(predicate), object, provenance())
}

/// The `rdf:Statement` node that makes one data quad citable (shape of `tests/query.rs`).
fn assertion_quads(
    data: &Quad,
    assertion: &str,
    assertor: &str,
    from: &str,
    to: Option<&str>,
) -> Vec<Quad> {
    let graph = provenance();
    let statement = node(assertion);
    let mut quads = vec![
        Quad::new(
            statement.clone(),
            node(RDF_TYPE),
            Term::NamedNode(node(RDF_STATEMENT)),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(RDF_SUBJECT),
            Term::from(data.subject.clone()),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(RDF_PREDICATE),
            Term::NamedNode(data.predicate.clone()),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(RDF_OBJECT),
            data.object.clone(),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(DCTERMS_IS_PART_OF),
            Term::NamedNode(node(DEFAULT_GRAPH)),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(PROV_ATTRIBUTED_TO),
            Term::NamedNode(node(assertor)),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(TG_VALID_FROM),
            literal(from),
            graph.clone(),
        ),
    ];
    if let Some(to) = to {
        quads.push(Quad::new(statement, node(TG_VALID_TO), literal(to), graph));
    }
    quads
}

/// A creation entry: `startedAtTime` is the assertion time the fold and recency read, and
/// `headVersion` is the commit order.
fn activity_quads(activity: &str, started_at: &str, version: u64, generated: &str) -> Vec<Quad> {
    let mut quads = vec![
        prov(activity, RDF_TYPE, Term::NamedNode(node(PROV_ACTIVITY))),
        prov(activity, PROV_STARTED, literal(started_at)),
        prov(activity, TG_VALID_FROM, literal(started_at)),
        prov(activity, TG_HEAD_VERSION, literal(&version.to_string())),
        prov(activity, PROV_GENERATED, Term::NamedNode(node(generated))),
    ];
    quads.push(prov(
        generated,
        PROV_GENERATED_BY,
        Term::NamedNode(node(activity)),
    ));
    quads
}

/// One ranked row's inputs: the validity it claims and when it was asserted.
struct Ranked {
    /// Object of the fixture statement `fx:test-1 fx:verifies ?o`.
    object: &'static str,
    valid_from: &'static str,
    valid_to: Option<&'static str>,
    asserted_at: &'static str,
    /// The commit order the fold reads for this assertion.
    order: u64,
}

/// The fixture pack, plus one current assertion for each ranked statement. The fixture's own
/// `fx:test-1 fx:verifies fx:story-1` needs no new data quad; the other objects are added in
/// the fixture's own graph (ADR-0004 binding already committed by the loader).
fn seed_ranked(rows: &[Ranked]) -> (MemoryStore, String) {
    let (store, digest) = loaded_store();
    let snapshot = store.snapshot().expect("snapshot");
    let mut quads = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let data = Quad::new(
            node(&iri("test-1")),
            node(&iri("verifies")),
            Term::NamedNode(node(&iri(row.object))),
            GraphName::DefaultGraph,
        );
        if !snapshot.contains(&data).expect("snapshot contains") {
            quads.push(data.clone());
        }
        quads.extend(assertion_quads(
            &data,
            &assertion_iri(index),
            ASSERTOR,
            row.valid_from,
            row.valid_to,
        ));
        quads.extend(activity_quads(
            &activity_iri(index),
            row.asserted_at,
            row.order,
            &assertion_iri(index),
        ));
    }
    commit(&store, &quads, "ranking-seed");
    (store, digest)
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
// JSON-RPC driver (same seam as tests/tool_refusals.rs)
// ---------------------------------------------------------------------------

fn ranking_query() -> String {
    format!("PREFIX fx: <{FX}>\nSELECT ?o WHERE {{ fx:test-1 fx:verifies ?o }}")
}

fn tools_call(id: u64, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {"name": "query", "arguments": arguments},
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
    let text = String::from_utf8(output).expect("replies are UTF-8 JSON-RPC frames");
    text.lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("reply is not one JSON frame: {line:?}: {error}"))
        })
        .collect()
}

/// The §3.3 envelope, directly or wrapped as the #15 client accepted it.
fn result_envelope(reply: &Value) -> Value {
    assert_eq!(reply["jsonrpc"], "2.0", "JSON-RPC 2.0 envelope");
    assert!(
        reply.get("error").is_none(),
        "a ranked answer must be a result, not a protocol error: {}",
        reply["error"]
    );
    let result = reply
        .get("result")
        .unwrap_or_else(|| panic!("reply carries no result: {reply}"));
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

fn ranked_envelope(store: &MemoryStore, digest: &str) -> Value {
    let frames = [tools_call(1, json!({"sparql": ranking_query()}))];
    let replies = serve_frames(store, &discover_config(digest), &frames);
    assert_eq!(replies.len(), 1, "one request gets one reply");
    let envelope = result_envelope(&replies[0]);
    assert_eq!(
        envelope["status"], "ok",
        "the seeded fixture rows answer `ok`: {envelope}"
    );
    envelope
}

fn facts(envelope: &Value) -> &Vec<Value> {
    envelope["facts"]
        .as_array()
        .unwrap_or_else(|| panic!("envelope carries a facts array: {envelope}"))
}

/// Map each fact back to the object it binds, from the fact text. Independent of any prefix
/// formatting around the IRI, so the assertion is about order, not the rendered text.
fn ranked_objects(envelope: &Value) -> Vec<String> {
    let known = [iri("story-1"), iri("story-2")];
    facts(envelope)
        .iter()
        .map(|fact| {
            let text = fact["text"]
                .as_str()
                .unwrap_or_else(|| panic!("fact carries text: {fact}"));
            let found: Vec<&String> = known
                .iter()
                .filter(|object| text.contains(&format!("<{object}>")))
                .collect();
            assert_eq!(
                found.len(),
                1,
                "each fact binds exactly one seeded object: {text}"
            );
            found[0].clone()
        })
        .collect()
}

/// `object IRI -> (from, to)` from the fact-aligned citations.
fn validity_by_object(envelope: &Value) -> Vec<(String, Option<String>, Option<String>)> {
    let objects = ranked_objects(envelope);
    let citations = envelope["citations"]
        .as_array()
        .unwrap_or_else(|| panic!("envelope carries a citations array: {envelope}"));
    assert_eq!(
        citations.len(),
        objects.len(),
        "each ranked fact has its citation at the same index"
    );
    objects
        .into_iter()
        .zip(citations)
        .map(|(object, citation)| {
            let validity = &citation["validity"];
            assert!(
                validity.is_object()
                    && validity.get("from").is_some()
                    && validity.get("to").is_some(),
                "citation validity carries `from` and `to` for {object}: {citation}"
            );
            (
                object,
                validity["from"].as_str().map(str::to_owned),
                validity["to"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// AC: validity first. An open/current fact outranks an expired fact asserted later.
// ---------------------------------------------------------------------------

#[test]
fn validity_outranks_recency() {
    // `story-1` (the fixture's own statement) claims a lapsed interval but was asserted in
    // 2026; `story-2` claims an open interval since 2020 but was asserted first. Validity is
    // the first key, so the open fact wins despite being the older assertion.
    let expired = Ranked {
        object: "story-1",
        valid_from: "2025-01-01T00:00:00Z",
        valid_to: Some("2025-06-01T00:00:00Z"),
        asserted_at: "2026-01-01T00:00:00Z",
        order: 3,
    };
    let open = Ranked {
        object: "story-2",
        valid_from: "2020-01-01T00:00:00Z",
        valid_to: None,
        asserted_at: "2020-01-01T00:00:00Z",
        order: 1,
    };
    let (store, digest) = seed_ranked(&[expired, open]);

    let envelope = ranked_envelope(&store, &digest);
    assert_eq!(
        ranked_objects(&envelope),
        vec![iri("story-2"), iri("story-1")],
        "the wider/current-validity fact must rank first; the more recently asserted but expired \
         fact must rank second"
    );

    // The store really carries the intended comparison: open vs lapsed.
    let validity = validity_by_object(&envelope);
    assert_eq!(
        validity,
        vec![
            (
                iri("story-2"),
                Some("2020-01-01T00:00:00Z".to_owned()),
                None
            ),
            (
                iri("story-1"),
                Some("2025-01-01T00:00:00Z".to_owned()),
                Some("2025-06-01T00:00:00Z".to_owned())
            ),
        ],
        "the ranked rows carry the open and the lapsed validity they were seeded with"
    );
}

// ---------------------------------------------------------------------------
// AC: recency second. Equal validity, newer assertion first.
// ---------------------------------------------------------------------------

#[test]
fn recency_ranks_the_newer_assertion_first() {
    // Identical validity interval for both facts; only the assertion time (and the commit order
    // the fold records) differs, and it favours the row the current evaluation emits last.
    let older = Ranked {
        object: "story-1",
        valid_from: "2020-01-01T00:00:00Z",
        valid_to: None,
        asserted_at: "2020-01-01T00:00:00Z",
        order: 1,
    };
    let newer = Ranked {
        object: "story-2",
        valid_from: "2020-01-01T00:00:00Z",
        valid_to: None,
        asserted_at: "2026-01-01T00:00:00Z",
        order: 3,
    };
    let (store, digest) = seed_ranked(&[older, newer]);

    let envelope = ranked_envelope(&store, &digest);
    assert_eq!(
        ranked_objects(&envelope),
        vec![iri("story-2"), iri("story-1")],
        "with equal validity the more recently asserted fact ranks first"
    );

    let validity = validity_by_object(&envelope);
    assert_eq!(
        validity[0].1, validity[1].1,
        "the test seeds a genuine validity tie, so only recency can order these facts: {validity:?}"
    );
    assert_eq!(
        validity[0].2, validity[1].2,
        "the test seeds a genuine validity tie, so only recency can order these facts: {validity:?}"
    );
}

// ---------------------------------------------------------------------------
// AC: determinism. Same order twice in one process, and across two processes.
// A genuine tie keeps the same winner; which fact wins is deliberately not asserted.
// ---------------------------------------------------------------------------

/// Both facts tie on every carried ranking input: same validity interval, same assertion time
/// and same commit order. This seed declares no class/property hierarchy, so specificity also
/// ties (see the module note); the guarantee under test is stability, not a particular winner.
fn tied_ranked() -> [Ranked; 2] {
    [
        Ranked {
            object: "story-1",
            valid_from: "2020-01-01T00:00:00Z",
            valid_to: None,
            asserted_at: "2020-01-01T00:00:00Z",
            order: 1,
        },
        Ranked {
            object: "story-2",
            valid_from: "2020-01-01T00:00:00Z",
            valid_to: None,
            asserted_at: "2020-01-01T00:00:00Z",
            order: 1,
        },
    ]
}

fn tied_facts(envelope: &Value) -> String {
    serde_json::to_string(&facts(envelope)).expect("facts serialize")
}

#[test]
fn identical_order_within_one_process_and_across_processes() {
    let (store, digest) = seed_ranked(&tied_ranked());
    let frames = [
        tools_call(1, json!({"sparql": ranking_query()})),
        tools_call(2, json!({"sparql": ranking_query()})),
    ];
    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    assert_eq!(replies.len(), 2, "two requests get two replies");
    let first = result_envelope(&replies[0]);
    let second = result_envelope(&replies[1]);
    assert_eq!(
        ranked_objects(&first).len(),
        2,
        "the tie scenario returns both fixture statements: {first}"
    );

    let in_process = tied_facts(&first);
    assert_eq!(
        in_process,
        tied_facts(&second),
        "the same query twice in the same process must return a byte-identical fact order"
    );

    let child = ranking_child_facts();
    let child_again = ranking_child_facts();
    assert_eq!(
        child, child_again,
        "two separate server processes must return a byte-identical fact order"
    );
    assert_eq!(
        in_process, child,
        "a separate process must return the same byte-identical fact order as this one"
    );
}

/// Spawn this test binary to build the same seeded store in a fresh process and print its
/// `facts` array.
fn ranking_child_facts() -> String {
    let exe = std::env::current_exe().expect("the test binary path");
    let output = Command::new(exe)
        .args(["--exact", "ranking_probe_child", "--nocapture"])
        .env("ONTOGRAPH_RANKING_CHILD", "1")
        .output()
        .expect("the child test process runs");
    assert!(
        output.status.success(),
        "the child process must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("child output is UTF-8");
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("ONTOGRAPH_RANKING_FACTS="))
        .unwrap_or_else(|| panic!("the child printed no fact order; stdout: {stdout}"))
        .to_owned()
}

/// Runs the tie scenario in a spawned process; a no-op in a normal test run.
#[test]
fn ranking_probe_child() {
    if std::env::var_os("ONTOGRAPH_RANKING_CHILD").is_none() {
        return;
    }
    let (store, digest) = seed_ranked(&tied_ranked());
    let envelope = ranked_envelope(&store, &digest);
    println!("ONTOGRAPH_RANKING_FACTS={}", tied_facts(&envelope));
}

// ---------------------------------------------------------------------------
// AC: no invented confidence score.
// ---------------------------------------------------------------------------

/// Every JSON object key in the envelope, at any depth.
fn all_keys(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                out.push(key.clone());
                all_keys(value, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                all_keys(item, out);
            }
        }
        _ => {}
    }
}

#[test]
fn envelope_invents_no_confidence_field() {
    let (store, digest) = seed_ranked(&[
        Ranked {
            object: "story-1",
            valid_from: "2020-01-01T00:00:00Z",
            valid_to: None,
            asserted_at: "2020-01-01T00:00:00Z",
            order: 1,
        },
        Ranked {
            object: "story-2",
            valid_from: "2026-01-01T00:00:00Z",
            valid_to: None,
            asserted_at: "2026-01-01T00:00:00Z",
            order: 2,
        },
    ]);
    let envelope = ranked_envelope(&store, &digest);
    assert!(!facts(&envelope).is_empty());

    // Facts must not carry a confidence-like field of their own.
    for fact in facts(&envelope) {
        let object = fact
            .as_object()
            .unwrap_or_else(|| panic!("a fact is an object: {fact}"));
        for key in object.keys() {
            let key = key.to_lowercase();
            assert!(
                !key.contains("confidence") && !key.contains("score") && !key.contains("certainty"),
                "facts must carry validity and extraction trust, not a confidence score: {fact}"
            );
        }
    }

    // Nor may the envelope introduce one anywhere else (§3.3: "No invented confidence score").
    let mut keys = Vec::new();
    all_keys(&envelope, &mut keys);
    for key in &keys {
        let key = key.to_lowercase();
        assert!(
            !key.contains("confidence") && !key.contains("score") && !key.contains("certainty"),
            "the envelope must not invent a confidence-like field: found key {key:?} in {envelope}"
        );
    }
}

// ---------------------------------------------------------------------------
// AC: validity and extraction trust present on every ranked row.
// ---------------------------------------------------------------------------

#[test]
fn ranked_rows_carry_validity_and_extraction_trust() {
    let (store, digest) = seed_ranked(&[
        Ranked {
            object: "story-1",
            valid_from: "2025-01-01T00:00:00Z",
            valid_to: Some("2025-06-01T00:00:00Z"),
            asserted_at: "2026-01-01T00:00:00Z",
            order: 3,
        },
        Ranked {
            object: "story-2",
            valid_from: "2020-01-01T00:00:00Z",
            valid_to: None,
            asserted_at: "2020-01-01T00:00:00Z",
            order: 1,
        },
    ]);
    let envelope = ranked_envelope(&store, &digest);
    let facts = facts(&envelope);
    assert_eq!(facts.len(), 2, "both fixture statements are ranked");

    for fact in facts {
        let trust = fact["extractionTrust"]
            .as_str()
            .unwrap_or_else(|| panic!("every ranked fact carries extractionTrust: {fact}"));
        assert!(
            trust == "curated" || trust == "machine-extracted",
            "extraction trust is the settled curated/machine-extracted pair: {fact}"
        );
    }

    // Each ranked fact is paired with a citation whose validity interval is present.
    let validity = validity_by_object(&envelope);
    assert_eq!(validity.len(), facts.len());
}

// ---------------------------------------------------------------------------
// #57 extension (appended, owner decision): specificity is ontology depth.
// A fact whose class or predicate sits deeper in the pack's declared
// `rdfs:subClassOf` / `rdfs:subPropertyOf` chain ranks first. Deeper wins;
// there is no invented score. See service spec §3.3 "validity, then recency,
// then specificity".
//
// The hierarchy is declared in the seeded graph: the #37 fixture pack carries
// none (fixtures/test-pack/payloads/ontology.ttl has only flat classes and
// properties). Each declared term is also typed as `owl:ObjectProperty` or
// `owl:Class`, because strict mode reads declarations from `rdf:type` and would
// otherwise turn the query into an `UndeclaredTerm` refusal.
// ---------------------------------------------------------------------------

const RDFS_SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const RDFS_SUBPROPERTY: &str = "http://www.w3.org/2000/01/rdf-schema#subPropertyOf";
const OWL_CLASS: &str = "http://www.w3.org/2002/07/owl#Class";
const OWL_OBJECT_PROPERTY: &str = "http://www.w3.org/2002/07/owl#ObjectProperty";

/// The comparison prices both facts identically: open validity from 2020, asserted at the
/// same instant with the same commit order.
const SAME_VALID_FROM: &str = "2020-01-01T00:00:00Z";

fn default_graph_quad(subject: &str, predicate: &str, object: Term) -> Quad {
    Quad::new(
        node(subject),
        node(predicate),
        object,
        GraphName::DefaultGraph,
    )
}

fn declaration(local: &str, kind: &str) -> Quad {
    default_graph_quad(&iri(local), RDF_TYPE, Term::NamedNode(node(kind)))
}

fn sub_property(child: &str, parent: &str) -> Quad {
    default_graph_quad(
        &iri(child),
        RDFS_SUBPROPERTY,
        Term::NamedNode(node(&iri(parent))),
    )
}

fn sub_class(child: &str, parent: &str) -> Quad {
    default_graph_quad(
        &iri(child),
        RDFS_SUBCLASS,
        Term::NamedNode(node(&iri(parent))),
    )
}

/// Assert one data quad at the shared ranking inputs (open validity, one assertion time).
fn assert_tied(quads: &mut Vec<Quad>, fact: &Quad, index: usize) {
    quads.extend(assertion_quads(
        fact,
        &assertion_iri(index),
        ASSERTOR,
        SAME_VALID_FROM,
        None,
    ));
    quads.extend(activity_quads(
        &activity_iri(index),
        SAME_VALID_FROM,
        1,
        &assertion_iri(index),
    ));
}

/// The fixture's own `fx:test-1 fx:verifies fx:story-1` plus `fx:test-1 fx:subVerifies
/// fx:story-2`. With `with_hierarchy`, `fx:subVerifies rdfs:subPropertyOf fx:verifies` is
/// declared; without it the two predicates have equal depth.
fn seed_predicate_hierarchy(with_hierarchy: bool) -> (MemoryStore, String) {
    let (store, digest) = loaded_store();
    let super_fact = default_graph_quad(
        &iri("test-1"),
        &iri("verifies"),
        Term::NamedNode(node(&iri("story-1"))),
    );
    let sub_fact = default_graph_quad(
        &iri("test-1"),
        &iri("subVerifies"),
        Term::NamedNode(node(&iri("story-2"))),
    );

    let mut quads = vec![declaration("subVerifies", OWL_OBJECT_PROPERTY)];
    if with_hierarchy {
        quads.push(sub_property("subVerifies", "verifies"));
    }
    quads.push(super_fact.clone());
    quads.extend(assertion_quads(
        &super_fact,
        &assertion_iri(0),
        ASSERTOR,
        SAME_VALID_FROM,
        None,
    ));
    quads.extend(activity_quads(
        &activity_iri(0),
        SAME_VALID_FROM,
        1,
        &assertion_iri(0),
    ));
    quads.push(sub_fact.clone());
    assert_tied(&mut quads, &sub_fact, 1);

    commit_only_new(&store, &quads, "ranking-specificity-predicate");
    (store, digest)
}

/// The fixture's `fx:story-1 a fx:Story` plus `fx:story-2 a fx:SubStory`, with
/// `fx:SubStory rdfs:subClassOf fx:Story` declared.
fn seed_class_hierarchy() -> (MemoryStore, String) {
    let (store, digest) = loaded_store();
    let super_fact = default_graph_quad(
        &iri("story-1"),
        RDF_TYPE,
        Term::NamedNode(node(&iri("Story"))),
    );
    let sub_fact = default_graph_quad(
        &iri("story-2"),
        RDF_TYPE,
        Term::NamedNode(node(&iri("SubStory"))),
    );

    let mut quads = vec![
        declaration("SubStory", OWL_CLASS),
        sub_class("SubStory", "Story"),
        super_fact.clone(),
    ];
    quads.extend(assertion_quads(
        &super_fact,
        &assertion_iri(0),
        ASSERTOR,
        SAME_VALID_FROM,
        None,
    ));
    quads.extend(activity_quads(
        &activity_iri(0),
        SAME_VALID_FROM,
        1,
        &assertion_iri(0),
    ));
    quads.push(sub_fact.clone());
    assert_tied(&mut quads, &sub_fact, 1);

    commit_only_new(&store, &quads, "ranking-specificity-class");
    (store, digest)
}

/// Commit the given quads, dropping any the pack already committed (the fixture's own data
/// quad is reused, so only its assertion node is added).
fn commit_only_new(store: &MemoryStore, quads: &[Quad], transform_id: &str) {
    let snapshot = store.snapshot().expect("snapshot");
    let add: Vec<Quad> = quads
        .iter()
        .filter(|quad| !snapshot.contains(quad).expect("snapshot contains"))
        .cloned()
        .collect();
    commit(store, &add, transform_id);
}

fn query_envelope(store: &MemoryStore, digest: &str, sparql: &str) -> Value {
    let frames = [tools_call(1, json!({"sparql": sparql}))];
    let replies = serve_frames(store, &discover_config(digest), &frames);
    assert_eq!(replies.len(), 1, "one request gets one reply");
    let envelope = result_envelope(&replies[0]);
    assert_eq!(
        envelope["status"], "ok",
        "the seeded rows answer `ok`: {envelope}"
    );
    envelope
}

/// Matches the two facts whose predicates are `fx:verifies` and its declared subproperty.
fn predicate_ranking_query() -> String {
    format!("PREFIX fx: <{FX}>\nSELECT ?o WHERE {{ fx:test-1 (fx:verifies|fx:subVerifies) ?o }}")
}

/// Matches typed subjects whose class is `fx:Story` or its declared subclass.
fn class_ranking_query() -> String {
    format!(
        "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a ?c . FILTER(?c = fx:Story || ?c = fx:SubStory) }}"
    )
}

/// The two seeded facts carry the same validity interval and the same assertion inputs, so
/// only specificity (ontology depth) can order them.
fn assert_specificity_tie(envelope: &Value) {
    let validity = validity_by_object(envelope);
    assert_eq!(
        validity.len(),
        2,
        "both specificity candidates are ranked: {envelope}"
    );
    assert_eq!(
        validity[0].1, validity[1].1,
        "the test seeds a validity tie, so only specificity can order these facts: {validity:?}"
    );
    assert_eq!(
        validity[0].2, validity[1].2,
        "the test seeds a validity tie, so only specificity can order these facts: {validity:?}"
    );
}

// ---------------------------------------------------------------------------
// AC: specificity is ontology depth — the deeper predicate ranks first.
// ---------------------------------------------------------------------------

#[test]
fn specificity_ranks_the_deeper_predicate_first() {
    let (store, digest) = seed_predicate_hierarchy(true);
    let envelope = query_envelope(&store, &digest, &predicate_ranking_query());

    assert_eq!(
        ranked_objects(&envelope),
        vec![iri("story-2"), iri("story-1")],
        "the fact carried by fx:subVerifies (declared rdfs:subPropertyOf fx:verifies) must rank \
         above the fact carried by the super-predicate fx:verifies"
    );
    assert_specificity_tie(&envelope);
}

// ---------------------------------------------------------------------------
// AC: specificity is ontology depth — the deeper class ranks first.
// ---------------------------------------------------------------------------

#[test]
fn specificity_ranks_the_deeper_class_first() {
    let (store, digest) = seed_class_hierarchy();
    let envelope = query_envelope(&store, &digest, &class_ranking_query());

    assert_eq!(
        ranked_objects(&envelope),
        vec![iri("story-2"), iri("story-1")],
        "the subject whose class is declared rdfs:subClassOf the other subject's class must rank \
         above the superclass subject"
    );
    assert_specificity_tie(&envelope);
}

// ---------------------------------------------------------------------------
// AC: the specificity winner is graph-derived and stable in and across processes.
// Specificity is graph-derived: it comes from the declared `rdfs:subPropertyOf` /
// `rdfs:subClassOf` chain in the store, never from row position or an invented score.
// This is the tie scenario of `identical_order_within_one_process_and_across_processes`
// extended with a declared hierarchy, so it asserts the actual winner, not only stability.
// ---------------------------------------------------------------------------

const SPECIFICITY_CHILD: &str = "ONTOGRAPH_SPECIFICITY_CHILD";

#[test]
fn specificity_breaks_the_tie_identically_across_processes() {
    let (store, digest) = seed_predicate_hierarchy(true);
    let frames = [
        tools_call(1, json!({"sparql": predicate_ranking_query()})),
        tools_call(2, json!({"sparql": predicate_ranking_query()})),
    ];
    let replies = serve_frames(&store, &discover_config(&digest), &frames);
    assert_eq!(replies.len(), 2, "two requests get two replies");
    let first = result_envelope(&replies[0]);
    let second = result_envelope(&replies[1]);

    assert_eq!(
        ranked_objects(&first),
        vec![iri("story-2"), iri("story-1")],
        "the deeper predicate's fact must win the equal-validity, equal-recency tie"
    );
    let in_process = tied_facts(&first);
    assert_eq!(
        in_process,
        tied_facts(&second),
        "the specificity winner must not change between two runs in one process"
    );

    let child = specificity_child_facts();
    let child_again = specificity_child_facts();
    assert_eq!(
        child, child_again,
        "two separate server processes must return the same specificity winner"
    );
    assert_eq!(
        in_process, child,
        "a separate process must return the same byte-identical fact order as this one"
    );
}

fn specificity_child_facts() -> String {
    let exe = std::env::current_exe().expect("the test binary path");
    let output = Command::new(exe)
        .args(["--exact", "specificity_probe_child", "--nocapture"])
        .env(SPECIFICITY_CHILD, "1")
        .output()
        .expect("the child test process runs");
    assert!(
        output.status.success(),
        "the child process must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("child output is UTF-8");
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("ONTOGRAPH_SPECIFICITY_FACTS="))
        .unwrap_or_else(|| panic!("the child printed no fact order; stdout: {stdout}"))
        .to_owned()
}

/// Runs the hierarchy tie scenario in a spawned process; a no-op in a normal test run.
#[test]
fn specificity_probe_child() {
    if std::env::var_os(SPECIFICITY_CHILD).is_none() {
        return;
    }
    let (store, digest) = seed_predicate_hierarchy(true);
    let envelope = query_envelope(&store, &digest, &predicate_ranking_query());
    println!("ONTOGRAPH_SPECIFICITY_FACTS={}", tied_facts(&envelope));
}

// ---------------------------------------------------------------------------
// AC: with no hierarchy, the fallback winner is still deterministic (not pinned).
// ---------------------------------------------------------------------------

#[test]
fn no_hierarchy_falls_back_deterministically() {
    let (first_store, first_digest) = seed_predicate_hierarchy(false);
    let (second_store, second_digest) = seed_predicate_hierarchy(false);

    let first = query_envelope(&first_store, &first_digest, &predicate_ranking_query());
    let second = query_envelope(&second_store, &second_digest, &predicate_ranking_query());

    assert_eq!(
        ranked_objects(&first).len(),
        2,
        "both facts are ranked without a declared hierarchy: {first}"
    );
    assert!(
        !facts(&first).is_empty() && facts(&first).len() == facts(&second).len(),
        "both runs return the same fact count: {first} vs {second}"
    );
    assert_eq!(
        tied_facts(&first),
        tied_facts(&second),
        "with no rdfs:subPropertyOf declared for either fact, two runs must agree on the winner"
    );
}

// ---------------------------------------------------------------------------
// #57 extension (appended, owner decision on #31): ranking vs query bounds is
// hybrid.
//
// - An explicit `ORDER BY`, with or without `LIMIT`/`OFFSET`, is the agent's
//   instruction: evaluate and bound as written. The returned set is NOT
//   re-ranked.
// - A bare `LIMIT`/`OFFSET` with no `ORDER BY` bounds the *ranked* solution:
//   evaluate unbounded, rank by validity -> recency -> ontology depth, then
//   bound, so a bounded answer never omits a higher-ranked fact.
//
// The seed lists five facts in evaluation order (the fixture's own
// `fx:test-1 fx:verifies fx:story-1` quad first, then these rows as listed),
// with the assertion time rising across that order. Every fact is current-valid
// and carried by `fx:verifies`, so recency alone ranks them, newest first: the
// ranked order is the exact reverse of the evaluation order.
// ---------------------------------------------------------------------------

fn five_ranked_facts() -> (MemoryStore, String) {
    let rows = [
        Ranked {
            object: "story-1",
            valid_from: SAME_VALID_FROM,
            valid_to: None,
            asserted_at: "2020-01-01T00:00:00Z",
            order: 1,
        },
        Ranked {
            object: "story-2",
            valid_from: SAME_VALID_FROM,
            valid_to: None,
            asserted_at: "2021-01-01T00:00:00Z",
            order: 2,
        },
        Ranked {
            object: "story-3",
            valid_from: SAME_VALID_FROM,
            valid_to: None,
            asserted_at: "2022-01-01T00:00:00Z",
            order: 3,
        },
        Ranked {
            object: "story-4",
            valid_from: SAME_VALID_FROM,
            valid_to: None,
            asserted_at: "2023-01-01T00:00:00Z",
            order: 4,
        },
        Ranked {
            object: "story-5",
            valid_from: SAME_VALID_FROM,
            valid_to: None,
            asserted_at: "2024-01-01T00:00:00Z",
            order: 5,
        },
    ];
    seed_ranked(&rows)
}

/// The five seeded objects, in the order the ranking puts them: newest assertion first.
fn ranked_five() -> Vec<String> {
    ["story-5", "story-4", "story-3", "story-2", "story-1"]
        .iter()
        .map(|object| iri(object))
        .collect()
}

/// The five-object query with the given solution-modifier suffix (`""`, `" LIMIT 2"`, ...).
fn five_object_query(suffix: &str) -> String {
    format!("{}{suffix}", ranking_query())
}

/// Map each fact back to its seeded object, in envelope order. Unlike `ranked_objects`, this
/// knows all five seeded objects; the assertion is about order, never the rendered text.
fn five_objects(envelope: &Value) -> Vec<String> {
    let known: Vec<String> = ["story-1", "story-2", "story-3", "story-4", "story-5"]
        .iter()
        .map(|object| iri(object))
        .collect();
    facts(envelope)
        .iter()
        .map(|fact| {
            let text = fact["text"]
                .as_str()
                .unwrap_or_else(|| panic!("fact carries text: {fact}"));
            let found: Vec<&String> = known
                .iter()
                .filter(|object| text.contains(&format!("<{object}>")))
                .collect();
            assert_eq!(
                found.len(),
                1,
                "each fact binds exactly one seeded object: {text}"
            );
            found[0].clone()
        })
        .collect()
}

fn five_ranked_envelope(store: &MemoryStore, digest: &str, suffix: &str) -> Value {
    query_envelope(store, digest, &five_object_query(suffix))
}

// ---------------------------------------------------------------------------
// AC: a bare LIMIT bounds the ranked solution, not evaluation order.
// ---------------------------------------------------------------------------

#[test]
fn bare_limit_returns_the_highest_ranked_facts() {
    let (store, digest) = five_ranked_facts();
    let ranked = five_objects(&five_ranked_envelope(&store, &digest, ""));
    assert_eq!(
        ranked,
        ranked_five(),
        "the seed's ranked order is newest assertion first; evaluation order is the reverse"
    );

    let bounded = five_objects(&five_ranked_envelope(&store, &digest, " LIMIT 2"));
    assert_eq!(
        bounded,
        vec![iri("story-5"), iri("story-4")],
        "a bare LIMIT must bound the ranked solution: the two highest-ranked facts, in ranked \
         order, not the first two in evaluation order"
    );
    assert_eq!(
        bounded,
        ranked[..2].to_vec(),
        "a bounded answer is the prefix of the unbounded ranked answer, so it never omits a \
         higher-ranked fact"
    );
}

// ---------------------------------------------------------------------------
// AC: a bare LIMIT with OFFSET pages through the ranked solution.
// ---------------------------------------------------------------------------

#[test]
fn bare_limit_with_offset_bounds_the_ranked_order() {
    let (store, digest) = five_ranked_facts();
    let ranked = five_objects(&five_ranked_envelope(&store, &digest, ""));
    assert_eq!(
        ranked,
        ranked_five(),
        "the seed's ranked order is newest assertion first; evaluation order is the reverse"
    );

    let page = five_objects(&five_ranked_envelope(&store, &digest, " LIMIT 2 OFFSET 1"));
    assert_eq!(
        page,
        vec![iri("story-4"), iri("story-3")],
        "a bare LIMIT/OFFSET must page through the ranked solution: SKIP one ranked fact, take \
         the next two, in ranked order"
    );
    assert_eq!(
        page,
        ranked[1..3].to_vec(),
        "OFFSET 1 must skip the highest-ranked fact, not the first fact in evaluation order"
    );
}

// ---------------------------------------------------------------------------
// AC: an explicit ORDER BY is the agent's instruction and is never re-ranked.
// ---------------------------------------------------------------------------

#[test]
fn explicit_order_by_is_not_reranked() {
    let (store, digest) = five_ranked_facts();
    let ranked = five_objects(&five_ranked_envelope(&store, &digest, ""));
    assert_eq!(
        ranked,
        ranked_five(),
        "the service ranking is newest assertion first, the opposite of ascending ?o"
    );

    let ordered = five_objects(&five_ranked_envelope(
        &store,
        &digest,
        " ORDER BY ?o LIMIT 2",
    ));
    assert_eq!(
        ordered,
        vec![iri("story-1"), iri("story-2")],
        "an explicit ORDER BY ?o LIMIT 2 must evaluate and bound as written: the lexicographically \
         smallest two objects, in ascending order"
    );
    assert_eq!(
        ordered.len(),
        2,
        "the explicit LIMIT 2 is the bound as written: {ordered:?}"
    );
    assert_ne!(
        ordered,
        ranked[..2].to_vec(),
        "the service ranking must NOT be applied after an explicit ORDER BY: the result is the \
         agent's order, not the ranked prefix"
    );
}

// ---------------------------------------------------------------------------
// AC: a full explicit ORDER BY result is returned in the agent's order.
// ---------------------------------------------------------------------------

#[test]
fn explicit_order_by_without_limit_is_agent_ordered() {
    let (store, digest) = five_ranked_facts();
    let ordered = five_objects(&five_ranked_envelope(&store, &digest, " ORDER BY ?o"));
    assert_eq!(
        ordered,
        vec![
            iri("story-1"),
            iri("story-2"),
            iri("story-3"),
            iri("story-4"),
            iri("story-5"),
        ],
        "with no LIMIT, a full ORDER BY ?o result must be returned in the agent's ascending \
         order, not re-ranked"
    );
    assert_ne!(
        ordered,
        ranked_five(),
        "the service ranking must NOT be applied to an explicit ORDER BY result; ascending ?o \
         contradicts newest-assertion-first"
    );
}

// ---------------------------------------------------------------------------
// Guard: the new five-fact seed must not change the un-ordered, unbounded rule.
// ---------------------------------------------------------------------------

#[test]
fn unordered_unbounded_query_is_still_ranked() {
    let (store, digest) = five_ranked_facts();
    let ranked = five_objects(&five_ranked_envelope(&store, &digest, ""));
    assert_eq!(
        ranked,
        ranked_five(),
        "with no ORDER BY and no bound the whole solution is still ranked by validity, then \
         recency, then specificity"
    );
}

// ---------------------------------------------------------------------------
// #57 precedence guards (appended): the settled key order is validity -> recency
// -> specificity. Each case seeds two facts where two keys disagree, and the
// key order — not a tie — must decide, so a comparator that swaps the keys fails.
// ---------------------------------------------------------------------------

/// One fact's assertion inputs in the predicate-hierarchy precedence seeds.
struct Precedence {
    valid_from: &'static str,
    valid_to: Option<&'static str>,
    asserted_at: &'static str,
    order: u64,
}

/// The fixture's `fx:test-1 fx:verifies fx:story-1` against a deeper
/// `fx:test-1 fx:subVerifies fx:story-2` (`fx:subVerifies rdfs:subPropertyOf fx:verifies`),
/// each asserted with the supplied validity interval and assertion time, so validity, recency
/// and specificity can be made to disagree. Same declarations as `seed_predicate_hierarchy`.
fn seed_predicate_precedence(super_row: Precedence, sub_row: Precedence) -> (MemoryStore, String) {
    let (store, digest) = loaded_store();
    let super_fact = default_graph_quad(
        &iri("test-1"),
        &iri("verifies"),
        Term::NamedNode(node(&iri("story-1"))),
    );
    let sub_fact = default_graph_quad(
        &iri("test-1"),
        &iri("subVerifies"),
        Term::NamedNode(node(&iri("story-2"))),
    );

    let mut quads = vec![
        declaration("subVerifies", OWL_OBJECT_PROPERTY),
        sub_property("subVerifies", "verifies"),
        super_fact.clone(),
    ];
    quads.extend(assertion_quads(
        &super_fact,
        &assertion_iri(0),
        ASSERTOR,
        super_row.valid_from,
        super_row.valid_to,
    ));
    quads.extend(activity_quads(
        &activity_iri(0),
        super_row.asserted_at,
        super_row.order,
        &assertion_iri(0),
    ));
    quads.push(sub_fact.clone());
    quads.extend(assertion_quads(
        &sub_fact,
        &assertion_iri(1),
        ASSERTOR,
        sub_row.valid_from,
        sub_row.valid_to,
    ));
    quads.extend(activity_quads(
        &activity_iri(1),
        sub_row.asserted_at,
        sub_row.order,
        &assertion_iri(1),
    ));

    commit_only_new(&store, &quads, "ranking-precedence");
    (store, digest)
}

// ---------------------------------------------------------------------------
// AC: recency outranks specificity. A shallower-predicate fact asserted newer
// beats a deeper-predicate fact asserted older, with equal (open) validity.
// ---------------------------------------------------------------------------

#[test]
fn recency_outranks_specificity() {
    // The deeper fact (`fx:subVerifies`, depth 1) is the older assertion; the shallower fact
    // (`fx:verifies`, depth 0) is newer. Both are current-valid over the same interval, so only
    // recency may put the shallower/newer fact first. Specificity would pick the other order.
    let shallower_but_newer = Precedence {
        valid_from: SAME_VALID_FROM,
        valid_to: None,
        asserted_at: "2026-01-01T00:00:00Z",
        order: 3,
    };
    let deeper_but_older = Precedence {
        valid_from: SAME_VALID_FROM,
        valid_to: None,
        asserted_at: "2020-01-01T00:00:00Z",
        order: 1,
    };
    let (store, digest) = seed_predicate_precedence(shallower_but_newer, deeper_but_older);
    let envelope = query_envelope(&store, &digest, &predicate_ranking_query());

    assert_eq!(
        ranked_objects(&envelope),
        vec![iri("story-1"), iri("story-2")],
        "recency must outrank specificity: the newer assertion carried by the shallower \
         predicate must rank above the older fact carried by the deeper predicate"
    );

    let validity = validity_by_object(&envelope);
    assert_eq!(
        validity,
        vec![
            (iri("story-1"), Some(SAME_VALID_FROM.to_owned()), None),
            (iri("story-2"), Some(SAME_VALID_FROM.to_owned()), None),
        ],
        "the seed ties validity (both open over the same interval), so only the key order can \
         put the newer fact first"
    );
}

// ---------------------------------------------------------------------------
// AC: validity outranks specificity. A shallower-predicate fact with open
// validity beats a deeper-predicate fact whose validity has lapsed, with equal
// recency (same assertion time and commit order).
// ---------------------------------------------------------------------------

#[test]
fn validity_outranks_specificity() {
    // The deeper fact (`fx:subVerifies`, depth 1) has lapsed; the shallower fact (`fx:verifies`,
    // depth 0) is open. Recency ties (same assertion time and commit order), so only validity
    // may put the shallower/open fact first. Specificity would pick the other order.
    let shallower_and_open = Precedence {
        valid_from: SAME_VALID_FROM,
        valid_to: None,
        asserted_at: SAME_VALID_FROM,
        order: 1,
    };
    let deeper_but_lapsed = Precedence {
        valid_from: SAME_VALID_FROM,
        valid_to: Some("2025-06-01T00:00:00Z"),
        asserted_at: SAME_VALID_FROM,
        order: 1,
    };
    let (store, digest) = seed_predicate_precedence(shallower_and_open, deeper_but_lapsed);
    let envelope = query_envelope(&store, &digest, &predicate_ranking_query());

    assert_eq!(
        ranked_objects(&envelope),
        vec![iri("story-1"), iri("story-2")],
        "validity must outrank specificity: the open-validity fact carried by the shallower \
         predicate must rank above the lapsed fact carried by the deeper predicate"
    );

    let validity = validity_by_object(&envelope);
    assert_eq!(
        validity,
        vec![
            (iri("story-1"), Some(SAME_VALID_FROM.to_owned()), None),
            (
                iri("story-2"),
                Some(SAME_VALID_FROM.to_owned()),
                Some("2025-06-01T00:00:00Z".to_owned())
            ),
        ],
        "the seed holds recency equal (same assertion time and commit order) and differs only \
         in validity: the open interval versus the lapsed one"
    );
}
