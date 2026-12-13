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
//! **Not encoded: specificity.** §3.3 says "validity, then recency, then specificity", but
//! neither the spec nor GLOSSARY.md defines specificity. This file therefore does not assert
//! any third-key ordering: that is a decision the owner has to settle.
//!
//! Data is the #37 fixture pack's `fx:test-1 fx:verifies` statements, given per-quad assertions
//! with chosen validity and assertion time, exactly as `tests/query.rs` seeds citations. Every
//! assertion is driven through `tools/call` over the newline JSON-RPC transport, so ranking is
//! exercised as external behaviour on fixture data through the §3.3 envelope.
//!
//! The envelope may be the result directly or wrapped the way the #15 client accepted; the
//! helper below accepts the same three carriers as `tests/tool_refusals.rs`.

use graph_rag::discover::{DiscoverConfig, PackIdentity, PolicyMode, WritePolicy};
use graph_rag::model::{GraphName, Literal, NamedNode, Quad, Term};
use graph_rag::pack::load_pack;
use graph_rag::store::{MemoryStore, Store, TransformRequest};
use graph_rag::transport;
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
fn activity_quads(
    activity: &str,
    started_at: &str,
    version: u64,
    generated: &str,
) -> Vec<Quad> {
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
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{digest}"),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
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
                validity.is_object() && validity.get("from").is_some() && validity.get("to").is_some(),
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
            (iri("story-2"), Some("2020-01-01T00:00:00Z".to_owned()), None),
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
/// and same commit order. Only specificity could separate them, and specificity is undefined
/// (see the module note), so the guarantee under test is stability, not a particular winner.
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
        .env("GRAPH_RAG_RANKING_CHILD", "1")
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
        .find_map(|line| line.strip_prefix("GRAPH_RAG_RANKING_FACTS="))
        .unwrap_or_else(|| panic!("the child printed no fact order; stdout: {stdout}"))
        .to_owned()
}

/// Runs the tie scenario in a spawned process; a no-op in a normal test run.
#[test]
fn ranking_probe_child() {
    if std::env::var_os("GRAPH_RAG_RANKING_CHILD").is_none() {
        return;
    }
    let (store, digest) = seed_ranked(&tied_ranked());
    let envelope = ranked_envelope(&store, &digest);
    println!("GRAPH_RAG_RANKING_FACTS={}", tied_facts(&envelope));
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
