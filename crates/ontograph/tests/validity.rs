// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #61 red tests: validity intervals and retraction (service spec §2.3, §3.3, §4; ADR-0003,
//! ADR-0005).
//!
//! What these tests lock down, and nothing more:
//! - a transform's `valid_from`/`valid_to` are stored on the **assertion statement**
//!   (`urn:assertion:<ULID>`) as `urn:tg:validFrom`/`urn:tg:validTo` `xsd:dateTime`, and the row's
//!   citation carries the same interval;
//! - record lifetime is distinct from truth: `prov:startedAtTime` is not the citation interval,
//!   and a retraction changes currency without changing the assertion's identity, its reification
//!   or its data;
//! - a lapsed interval is not presented as current evidence: `query` keeps the row and the
//!   citation carries its closed validity (ADR-0005: "query's citation path already reads the
//!   statement, so it needs no change"), so the staleness is explicit, and the data and
//!   reification remain in the snapshot;
//! - after a retraction the assertion is not current, its data and reification still exist, and
//!   `trace` reports the edge as retracted, never as current (GLOSSARY *current*, *stale edge*);
//! - a service-written edge whose interval has lapsed is reported stale by `trace` — the
//!   write/read divergence ADR-0005 records;
//! - an open-ended assertion (no `validTo`) stays current.
//!
//! The seam is `tools/call` over the existing newline JSON-RPC transport
//! (`ontograph::transport::serve`), exactly as `tests/transform_tool.rs` and `tests/trace.rs`
//! drive it. `query`/`trace` answers carry the §3.3 envelope at the top level alongside MCP's
//! `content`/`structuredContent` carrier, pinned by `tests/mcp_carrier.rs` (#84); the helper also
//! accepts the older direct and text-block shapes for historical tolerance.
//!
//! The transform argument names are the ones `tests/transform_tool.rs` pins, and the assertion
//! node is the `rdf:Statement` ADR-0003 already writes. Stored-quad assertions read the service's
//! own snapshot; `as_of` (#55) reads a pinned commit, and here "historically readable" means the
//! snapshot still holds the data, the reification and the interval.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::pack::load_pack;
use ontograph::response::Citation;
use ontograph::store::{MemoryStore, Store};
use ontograph::transform;
use ontograph::transport;
use oxrdf::NamedOrBlankNode;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const ACTOR: &str = "urn:actor:t61-author";
const DEFAULT_GRAPH: &str = "urn:graph:default";

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const PROV_GRAPH: &str = "urn:graph:provenance";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_INVALIDATED: &str = "http://www.w3.org/ns/prov#invalidated";
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";
const XSD_DATETIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";

// ADR-0005: the `urn:tg:` service vocabulary, on the assertion statement.
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";

// Record lifetime, deliberately distinct from the truth interval.
const AT: &str = "2020-01-01T00:00:00Z";
const RETRACT_AT: &str = "2020-06-01T00:00:00Z";

// #74: a retraction's own record lifetime is later than the copied truth interval. The
// retraction must apply from `at` (2026-06-01), not from the truth interval it copied
// (2020-01-01), so a read between the two still sees the assertion current.
const LATE_TRUTH_FROM: &str = "2020-01-01T00:00:00Z";
const LATE_RETRACT_AT: &str = "2026-06-01T00:00:00Z";
const READ_BETWEEN: &str = "2024-01-01T00:00:00Z";
const READ_AFTER: &str = "2026-07-01T00:00:00Z";

// A truth interval that is current at the read time (closed in the future, not lapsed).
const VALID_FROM: &str = "1999-01-01T00:00:00Z";
const VALID_TO: &str = "2099-01-01T00:00:00Z";

// A truth interval that has already lapsed.
const LAPSED_FROM: &str = "1999-01-01T00:00:00Z";
const LAPSED_TO: &str = "2000-01-01T00:00:00Z";

// ---------------------------------------------------------------------------
// Fixture and config
// ---------------------------------------------------------------------------

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn loaded_store() -> (MemoryStore, String) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the #37 fixture pack loads");
    (store, loaded.pack_digest)
}

/// Writes enabled: validity and retraction are only reachable on service-written data.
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

// ---------------------------------------------------------------------------
// Newline JSON-RPC driver (the seam `tests/transform_tool.rs` uses)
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

fn tool_envelope(reply: &Value) -> Value {
    assert_eq!(reply["jsonrpc"], "2.0", "JSON-RPC 2.0 envelope");
    assert!(
        reply.get("error").is_none(),
        "the tool must answer as a result, not a protocol error: {}",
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

fn tool_call(store: &MemoryStore, config: &DiscoverConfig, tool: &str, arguments: Value) -> Value {
    let frames = [tools_call(1, tool, arguments)];
    let replies = serve_frames(store, config, &frames);
    assert_eq!(replies.len(), 1, "one request gets one reply");
    tool_envelope(&replies[0])
}

fn assert_ok(envelope: &Value, what: &str) {
    assert_eq!(
        envelope["status"], "ok",
        "{what}: expected an ok result: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Transform arguments (the shape `tests/transform_tool.rs` pins)
// ---------------------------------------------------------------------------

fn assertion(subject: &str, predicate: &str, object: &str) -> Value {
    json!({
        "subject": subject,
        "predicate": predicate,
        "object": object,
    })
}

fn transform_arguments(
    client_id: &str,
    at: &str,
    valid_from: &str,
    valid_to: Option<&str>,
    assert: Value,
    retract: Vec<String>,
) -> Value {
    json!({
        "actor": ACTOR,
        "client_id": client_id,
        "policy": "fail",
        "at": at,
        "valid_from": valid_from,
        "valid_to": valid_to,
        "assert": assert,
        "retract": retract,
        "reinstate": [],
    })
}

fn assert_transform(store: &MemoryStore, config: &DiscoverConfig, arguments: Value) -> Value {
    let envelope = tool_call(store, config, "transform", arguments);
    assert_ok(&envelope, "the transform commits");
    envelope
}

fn query(
    store: &MemoryStore,
    config: &DiscoverConfig,
    predicate_local: &str,
    object_local: &str,
) -> Value {
    let sparql = format!(
        "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s fx:{predicate_local} fx:{object_local} }}"
    );
    tool_call(store, config, "query", json!({"sparql": sparql}))
}

fn trace_from(store: &MemoryStore, config: &DiscoverConfig, subject: &str) -> Value {
    tool_call(store, config, "trace", json!({"from": subject}))
}

// ---------------------------------------------------------------------------
// Snapshot: stored quads are the service's own, never hand-seeded
// ---------------------------------------------------------------------------

fn snapshot_quads(store: &MemoryStore) -> Vec<Quad> {
    store
        .snapshot()
        .expect("snapshot opens")
        .quads()
        .expect("snapshot quads")
}

fn node(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI is absolute")
}

fn prov_graph() -> GraphName {
    GraphName::NamedNode(node(PROV_GRAPH))
}

fn data_quad(subject: &str, predicate: &str, object: &str) -> Quad {
    Quad::new(
        node(subject),
        node(predicate),
        Term::NamedNode(node(object)),
        GraphName::DefaultGraph,
    )
}

fn subject_iri(quad: &Quad) -> Option<&str> {
    match &quad.subject {
        NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        NamedOrBlankNode::BlankNode(_) => None,
    }
}

fn in_prov(quad: &Quad) -> bool {
    quad.graph_name == prov_graph()
}

fn is_type(quad: &Quad, iri: &str) -> bool {
    quad.predicate.as_str() == RDF_TYPE
        && matches!(&quad.object, Term::NamedNode(node) if node.as_str() == iri)
}

fn object_is(quads: &[Quad], subject: &str, predicate: &str, expected: &Term) -> bool {
    quads.iter().any(|quad| {
        in_prov(quad)
            && subject_iri(quad) == Some(subject)
            && quad.predicate.as_str() == predicate
            && &quad.object == expected
    })
}

fn statement_matches(quads: &[Quad], statement: &str, data: &Quad) -> bool {
    object_is(
        quads,
        statement,
        RDF_SUBJECT,
        &Term::from(data.subject.clone()),
    ) && object_is(
        quads,
        statement,
        RDF_PREDICATE,
        &Term::NamedNode(data.predicate.clone()),
    ) && object_is(quads, statement, RDF_OBJECT, &data.object)
}

/// The service-written `rdf:Statement` identity for one data quad. The transform mints it; the
/// test only reads it back.
fn find_assertion(quads: &[Quad], data: &Quad) -> String {
    for quad in quads
        .iter()
        .filter(|quad| in_prov(quad) && is_type(quad, RDF_STATEMENT))
    {
        let Some(statement) = subject_iri(quad) else {
            continue;
        };
        if statement_matches(quads, statement, data) {
            return statement.to_owned();
        }
    }
    panic!("the transform wrote an rdf:Statement for {data:?}: {quads:?}");
}

fn object_of<'a>(quads: &'a [Quad], subject: &str, predicate: &str) -> Option<&'a Term> {
    quads
        .iter()
        .find(|quad| {
            in_prov(quad)
                && subject_iri(quad) == Some(subject)
                && quad.predicate.as_str() == predicate
        })
        .map(|quad| &quad.object)
}

fn literal_of<'a>(quads: &'a [Quad], subject: &str, predicate: &str) -> Option<&'a Literal> {
    match object_of(quads, subject, predicate) {
        Some(Term::Literal(literal)) => Some(literal),
        _ => None,
    }
}

fn named_object_of<'a>(quads: &'a [Quad], subject: &str, predicate: &str) -> Option<&'a str> {
    match object_of(quads, subject, predicate) {
        Some(Term::NamedNode(node)) => Some(node.as_str()),
        _ => None,
    }
}

fn count_predicate(quads: &[Quad], subject: &str, predicate: &str) -> usize {
    quads
        .iter()
        .filter(|quad| {
            in_prov(quad)
                && subject_iri(quad) == Some(subject)
                && quad.predicate.as_str() == predicate
        })
        .count()
}

/// All provenance quads about one assertion, before and after a retraction: identity and
/// reification must not move.
fn assertion_quads(quads: &[Quad], assertion: &str) -> Vec<Quad> {
    quads
        .iter()
        .filter(|quad| in_prov(quad) && subject_iri(quad) == Some(assertion))
        .cloned()
        .collect()
}

fn activity_of(quads: &[Quad], assertion: &str) -> String {
    named_object_of(quads, assertion, PROV_GENERATED_BY)
        .expect("the assertion records the activity that generated it")
        .to_owned()
}

fn assert_statement_interval(quads: &[Quad], assertion: &str, from: &str, to: Option<&str>) {
    assert_eq!(
        count_predicate(quads, assertion, TG_VALID_FROM),
        1,
        "exactly one urn:tg:validFrom on the assertion statement: {assertion}"
    );
    let start = literal_of(quads, assertion, TG_VALID_FROM)
        .unwrap_or_else(|| panic!("urn:tg:validFrom is a literal on {assertion}"));
    assert_eq!(
        start.value(),
        from,
        "the assertion statement carries the transform's validity start"
    );
    assert_eq!(
        start.datatype().as_str(),
        XSD_DATETIME,
        "urn:tg:validFrom is xsd:dateTime (ADR-0005)"
    );
    match to {
        Some(to) => {
            assert_eq!(
                count_predicate(quads, assertion, TG_VALID_TO),
                1,
                "at most one urn:tg:validTo on the assertion statement: {assertion}"
            );
            let end = literal_of(quads, assertion, TG_VALID_TO)
                .unwrap_or_else(|| panic!("urn:tg:validTo is a literal on {assertion}"));
            assert_eq!(
                end.value(),
                to,
                "the assertion statement carries the transform's validity end"
            );
            assert_eq!(
                end.datatype().as_str(),
                XSD_DATETIME,
                "urn:tg:validTo is xsd:dateTime (ADR-0005)"
            );
        }
        None => assert_eq!(
            count_predicate(quads, assertion, TG_VALID_TO),
            0,
            "an open-ended assertion has no urn:tg:validTo: {assertion}"
        ),
    }
}

fn assert_assertion_iri(assertion: &str) {
    let ulid = assertion
        .strip_prefix("urn:assertion:")
        .unwrap_or_else(|| panic!("the assertion IRI is urn:assertion:<ULID>: {assertion}"));
    assert_eq!(
        ulid.len(),
        26,
        "the assertion ULID is 26 characters: {assertion}"
    );
    assert!(
        ulid.bytes()
            .all(|byte| byte.is_ascii_digit() || (b'A'..=b'Z').contains(&byte)),
        "the assertion ULID is Crockford base32: {assertion}"
    );
}

// ---------------------------------------------------------------------------
// Envelope readers
// ---------------------------------------------------------------------------

fn fact_texts(envelope: &Value) -> Vec<String> {
    envelope["facts"]
        .as_array()
        .expect("the §3.3 facts array")
        .iter()
        .filter_map(|fact| fact["text"].as_str())
        .map(str::to_owned)
        .collect()
}

fn citations(envelope: &Value) -> Vec<Citation> {
    serde_json::from_value(envelope["citations"].clone())
        .expect("citations are the §3.3 citation objects")
}

fn descriptions(envelope: &Value) -> Vec<String> {
    let mut out = envelope["path"]
        .as_array()
        .map(|path| {
            path.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    out.extend(fact_texts(envelope));
    out
}

fn reports_edge(envelope: &Value, first: &str, second: &str) -> bool {
    descriptions(envelope)
        .iter()
        .any(|entry| entry.contains(first) && entry.contains(second))
}

/// §2.3 / §3.2: a lapsed or retracted edge must say so explicitly, never be presented as
/// current. The marker belongs in the parsed fact/path text (the carrier `trace` already uses),
/// not anywhere in the serialized envelope, so an incidental field cannot satisfy it.
fn marked_stale_or_retracted(envelope: &Value) -> bool {
    descriptions(envelope).iter().any(|entry| {
        let lower = entry.to_lowercase();
        lower.contains("stale") || lower.contains("lapsed") || lower.contains("retract")
    })
}

fn assert_snapshot_contains(quads: &[Quad], quad: &Quad, what: &str) {
    assert!(
        quads.contains(quad),
        "{what}: the snapshot still holds {quad:?}"
    );
}

// ---------------------------------------------------------------------------
// AC 1: the interval is stored on the assertion statement and cited.
// ---------------------------------------------------------------------------

#[test]
fn ac1_transform_validity_lives_on_the_assertion_statement_and_is_cited() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t61-ac1-source";
    let data = data_quad(
        subject,
        &format!("{FX}verifies"),
        &format!("{FX}requirement-1"),
    );

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t61-ac1-assert",
            AT,
            VALID_FROM,
            Some(VALID_TO),
            json!([assertion(
                subject,
                &format!("{FX}verifies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );

    // Stored quads: ADR-0005 puts the interval on `urn:assertion:<ULID>`, not the activity.
    let quads = snapshot_quads(&store);
    let assertion = find_assertion(&quads, &data);
    assert_assertion_iri(&assertion);
    assert_statement_interval(&quads, &assertion, VALID_FROM, Some(VALID_TO));

    // The row cites the same interval the statement carries.
    let envelope = query(&store, &config, "verifies", "requirement-1");
    assert_ok(&envelope, "the asserted row is readable");
    let citations = citations(&envelope);
    assert_eq!(citations.len(), 1, "one row, one citation: {envelope}");
    let citation = &citations[0];
    assert_eq!(
        citation.validity.from.as_deref(),
        Some(VALID_FROM),
        "the citation carries the assertion statement's validFrom, not the activity's: {citation:?}"
    );
    assert_eq!(
        citation.validity.to.as_deref(),
        Some(VALID_TO),
        "the citation carries the assertion statement's validTo: {citation:?}"
    );
    assert_eq!(
        citation.assertor, ACTOR,
        "the citation's assertor is the transform's actor"
    );
    assert_eq!(
        citation.graph, DEFAULT_GRAPH,
        "the row is in the default graph"
    );
}

// ---------------------------------------------------------------------------
// AC 2: record lifetime is distinct, and retraction preserves identity and data.
// ---------------------------------------------------------------------------

#[test]
fn ac2_record_lifetime_is_not_the_truth_interval_and_retraction_keeps_identity() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t61-ac2-source";
    let data = data_quad(
        subject,
        &format!("{FX}verifies"),
        &format!("{FX}requirement-1"),
    );

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t61-ac2-assert",
            AT,
            VALID_FROM,
            Some(VALID_TO),
            json!([assertion(
                subject,
                &format!("{FX}verifies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );

    let before = snapshot_quads(&store);
    let assertion = find_assertion(&before, &data);
    let reification_before = assertion_quads(&before, &assertion);

    // Record lifetime (`prov:startedAtTime`) is not the truth interval.
    let activity = activity_of(&before, &assertion);
    let started = literal_of(&before, &activity, PROV_STARTED)
        .expect("the activity carries prov:startedAtTime");
    assert_eq!(
        started.value(),
        AT,
        "the activity carries its own start time"
    );
    assert_ne!(
        started.value(),
        VALID_FROM,
        "the record lifetime and the truth interval are deliberately distinct inputs"
    );

    let envelope = query(&store, &config, "verifies", "requirement-1");
    assert_ok(&envelope, "the assertion is current before retraction");
    let citation = citations(&envelope)[0].clone();
    assert_eq!(
        citation.validity.from.as_deref(),
        Some(VALID_FROM),
        "the citation reads the truth interval, not prov:startedAtTime: {citation:?}"
    );
    assert_eq!(
        citation.validity.to.as_deref(),
        Some(VALID_TO),
        "the citation reads the truth interval, not prov:startedAtTime: {citation:?}"
    );

    // A retraction: a later dated `prov:invalidated`, never a delete or a rewrite.
    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t61-ac2-retract",
            RETRACT_AT,
            RETRACT_AT,
            None,
            json!([]),
            vec![assertion.clone()],
        ),
    );

    let after = snapshot_quads(&store);
    assert_eq!(
        find_assertion(&after, &data),
        assertion,
        "the assertion's identity (urn:assertion:<ULID>) is unchanged by a retraction"
    );
    assert_snapshot_contains(&after, &data, "the data quad survives the retraction");
    assert_eq!(
        assertion_quads(&after, &assertion),
        reification_before,
        "the reification, assertor and validity interval are not rewritten by a retraction"
    );

    let retracted = query(&store, &config, "verifies", "requirement-1");
    assert_eq!(
        retracted["status"], "no_results",
        "the retraction changes current state: the assertion is no longer current evidence: \
         {retracted}"
    );
    assert!(
        fact_texts(&retracted).is_empty(),
        "#46: a retracted assertion is not in query's current view, so it yields no fact: \
         {retracted}"
    );
}

// ---------------------------------------------------------------------------
// AC 3: a lapsed interval is not current evidence, but remains historically readable.
//
// ADR-0005 pins the read-time behaviour: `query`'s citation path already reads the assertion
// statement and "needs no change", so the row is kept and its closed validity is the explicit
// stale mark. Filtering it out would be a change this ADR says is not needed.
// ---------------------------------------------------------------------------

#[test]
fn ac3_a_lapsed_assertion_is_not_current_evidence_and_stays_historically_readable() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t61-ac3-source";
    let data = data_quad(
        subject,
        &format!("{FX}verifies"),
        &format!("{FX}requirement-1"),
    );

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t61-ac3-assert",
            AT,
            LAPSED_FROM,
            Some(LAPSED_TO),
            json!([assertion(
                subject,
                &format!("{FX}verifies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );

    let envelope = query(&store, &config, "verifies", "requirement-1");
    assert_ok(
        &envelope,
        "the lapsed row is still answered, marked by its validity",
    );
    let citations = citations(&envelope);
    assert_eq!(citations.len(), 1, "one row, one citation: {envelope}");
    let citation = &citations[0];
    assert_eq!(
        citation.validity.from.as_deref(),
        Some(LAPSED_FROM),
        "the citation carries the statement's start: {citation:?}"
    );
    assert_eq!(
        citation.validity.to.as_deref(),
        Some(LAPSED_TO),
        "a lapsed row is never presented as open-ended/current: its citation carries the closed \
         validity: {citation:?}"
    );

    // Historically readable: the data, reification and interval are still stored. (#55 owns the
    // as-of read; the snapshot is the service's own store.)
    let quads = snapshot_quads(&store);
    let assertion = find_assertion(&quads, &data);
    assert_snapshot_contains(&quads, &data, "the lapsed assertion's data is retained");
    assert_statement_interval(&quads, &assertion, LAPSED_FROM, Some(LAPSED_TO));
}

// ---------------------------------------------------------------------------
// AC 4: retraction is not current, data and reification remain, trace reports it retracted.
// ---------------------------------------------------------------------------

#[test]
fn ac4_a_retracted_assertion_is_not_current_and_trace_reports_it_retracted() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t61-ac4-source";
    let data = data_quad(
        subject,
        &format!("{FX}verifies"),
        &format!("{FX}requirement-1"),
    );

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t61-ac4-assert",
            AT,
            VALID_FROM,
            Some(VALID_TO),
            json!([assertion(
                subject,
                &format!("{FX}verifies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );
    let quads = snapshot_quads(&store);
    let assertion = find_assertion(&quads, &data);

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t61-ac4-retract",
            RETRACT_AT,
            RETRACT_AT,
            None,
            json!([]),
            vec![assertion.clone()],
        ),
    );

    let envelope = query(&store, &config, "verifies", "requirement-1");
    assert_eq!(
        envelope["status"], "no_results",
        "a retracted assertion is not current evidence: {envelope}"
    );
    assert!(
        fact_texts(&envelope).is_empty(),
        "#46: a retracted assertion is not in query's current view, so it yields no fact: \
         {envelope}"
    );

    let quads = snapshot_quads(&store);
    assert_snapshot_contains(&quads, &data, "the data quad survives the retraction");
    assert!(
        quads.iter().any(|quad| {
            in_prov(quad)
                && is_type(quad, RDF_STATEMENT)
                && subject_iri(quad) == Some(assertion.as_str())
        }),
        "the assertion's rdf:Statement reification survives the retraction"
    );

    let trace = trace_from(&store, &config, subject);
    assert_eq!(
        trace["status"], "ok",
        "a retracted edge is still an answer about the graph: {trace}"
    );
    assert!(
        reports_edge(&trace, "t61-ac4-source", "requirement-1"),
        "the retracted edge is reported, never silently dropped: {trace}"
    );
    assert!(
        marked_stale_or_retracted(&trace),
        "the retracted edge is explicitly marked stale/retracted, never current: {trace}"
    );
}

// ---------------------------------------------------------------------------
// AC 5: the divergence test — trace reports a lapsed edge on *service-written* data.
// ---------------------------------------------------------------------------

#[test]
fn ac5_trace_reports_a_lapsed_service_written_edge_as_stale() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t61-ac5-source";
    let data = data_quad(
        subject,
        &format!("{FX}satisfies"),
        &format!("{FX}requirement-1"),
    );

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t61-ac5-assert",
            AT,
            LAPSED_FROM,
            Some(LAPSED_TO),
            json!([assertion(
                subject,
                &format!("{FX}satisfies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );

    // The edge is service-written: its rdf:Statement exists, not a hand-seeded record.
    let quads = snapshot_quads(&store);
    let assertion = find_assertion(&quads, &data);

    let trace = trace_from(&store, &config, subject);
    assert_eq!(
        trace["status"], "ok",
        "a lapsed edge is reported, not hidden nor refused: {trace}"
    );
    assert!(
        reports_edge(&trace, "t61-ac5-source", "requirement-1"),
        "the lapsed edge must still be reported: {trace}"
    );
    assert!(
        marked_stale_or_retracted(&trace),
        "a lapsed service-written edge must be marked stale, never presented as current \
         (ADR-0005's write/read divergence): {trace}"
    );

    // The interval lives on the service's own assertion statement, not hand-seeded.
    assert_statement_interval(&quads, &assertion, LAPSED_FROM, Some(LAPSED_TO));
}

// ---------------------------------------------------------------------------
// AC 6: guard — an open-ended assertion (no validTo) is current.
// ---------------------------------------------------------------------------

#[test]
fn ac6_an_open_ended_assertion_is_current() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t61-ac6-source";
    let data = data_quad(
        subject,
        &format!("{FX}verifies"),
        &format!("{FX}requirement-1"),
    );

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t61-ac6-assert",
            AT,
            VALID_FROM,
            None,
            json!([assertion(
                subject,
                &format!("{FX}verifies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );

    let quads = snapshot_quads(&store);
    let assertion = find_assertion(&quads, &data);
    assert_statement_interval(&quads, &assertion, VALID_FROM, None);

    let envelope = query(&store, &config, "verifies", "requirement-1");
    assert_ok(&envelope, "an open-ended assertion is current evidence");
    let citations = citations(&envelope);
    assert_eq!(citations.len(), 1, "one row, one citation: {envelope}");
    let citation = &citations[0];
    assert_eq!(
        citation.validity.from.as_deref(),
        Some(VALID_FROM),
        "the open-ended assertion still carries its start: {citation:?}"
    );
    assert!(
        citation.validity.to.is_none(),
        "no validTo means open-ended: {citation:?}"
    );

    let trace = trace_from(&store, &config, subject);
    assert_eq!(
        trace["status"], "ok",
        "the open-ended edge is reachable: {trace}"
    );
    assert!(
        reports_edge(&trace, "t61-ac6-source", "requirement-1"),
        "the open-ended edge is reported: {trace}"
    );
    assert!(
        !marked_stale_or_retracted(&trace),
        "an open-ended edge is current, so trace must not mark it stale/retracted: {trace}"
    );
}

// ---------------------------------------------------------------------------
// #74 item 2: record lifetime, not the copied truth interval, dates a retraction.
//
// A transform writes `at` as the activity's `prov:startedAtTime` (record lifetime) and
// `valid_from` as both the activity's copy and the assertion statement's truth interval
// (ADR-0005 item 2). A retraction is a later `prov:invalidated` entry, so it must take effect
// from `at`; reading the copied truth interval would make the retraction retroactive.
// ---------------------------------------------------------------------------

#[test]
fn a_retraction_applies_from_its_record_lifetime_not_the_copied_truth_interval() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t74-lifetime-source";
    let data = data_quad(
        subject,
        &format!("{FX}verifies"),
        &format!("{FX}requirement-1"),
    );

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t74-lifetime-assert",
            AT,
            LATE_TRUTH_FROM,
            None,
            json!([assertion(
                subject,
                &format!("{FX}verifies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );
    let quads = snapshot_quads(&store);
    let assertion = find_assertion(&quads, &data);

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t74-lifetime-retract",
            LATE_RETRACT_AT,
            LATE_TRUTH_FROM,
            None,
            json!([]),
            vec![assertion.clone()],
        ),
    );

    // Prove the seed really separates the two times on the retraction activity.
    let quads = snapshot_quads(&store);
    let retraction_activity = quads
        .iter()
        .filter(|quad| in_prov(quad) && quad.predicate.as_str() == PROV_INVALIDATED)
        .find(|quad| matches!(&quad.object, Term::NamedNode(node) if node.as_str() == assertion))
        .and_then(subject_iri)
        .expect("the retraction names itself as the invalidating activity")
        .to_owned();
    assert_eq!(
        literal_of(&quads, &retraction_activity, PROV_STARTED)
            .expect("the retraction activity carries prov:startedAtTime")
            .value(),
        LATE_RETRACT_AT,
        "record lifetime is the retraction's `at`, not the truth interval"
    );
    assert_eq!(
        literal_of(&quads, &retraction_activity, TG_VALID_FROM)
            .expect("the retraction activity copies the truth interval")
            .value(),
        LATE_TRUTH_FROM,
        "the copied truth interval is still 2020-01-01"
    );

    let before = transform::current_quads(&store, READ_BETWEEN).expect("the historical view opens");
    assert!(
        before.contains(&data),
        "the retraction is dated {LATE_RETRACT_AT}; a read at {READ_BETWEEN} must still see the \
         assertion current, never apply the retraction retroactively: {before:?}"
    );

    let after = transform::current_quads(&store, READ_AFTER).expect("the later view opens");
    assert!(
        !after.contains(&data),
        "after its record lifetime ({LATE_RETRACT_AT}) the retraction does apply: {after:?}"
    );
}

// ---------------------------------------------------------------------------
// #74 item 3: a lapsed query row is returned, marked in its fact text with the `[stale: …]`
// vocabulary `trace` uses, never silently current. #46 stands for retraction: a retracted row is
// not in `query`'s current view at all.
// ---------------------------------------------------------------------------

#[test]
fn a_lapsed_query_fact_is_returned_with_a_stale_marker_in_its_text() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t74-lapsed-marked";
    let data = data_quad(
        subject,
        &format!("{FX}verifies"),
        &format!("{FX}requirement-1"),
    );

    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t74-lapsed-marked",
            AT,
            LAPSED_FROM,
            Some(LAPSED_TO),
            json!([assertion(
                subject,
                &format!("{FX}verifies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );
    let quads = snapshot_quads(&store);
    let assertion = find_assertion(&quads, &data);
    assert_statement_interval(&quads, &assertion, LAPSED_FROM, Some(LAPSED_TO));

    let envelope = query(&store, &config, "verifies", "requirement-1");
    assert_ok(&envelope, "a lapsed row is still returned");
    let facts = fact_texts(&envelope);
    assert_eq!(facts.len(), 1, "one row, one fact: {envelope}");
    assert!(
        facts[0].contains("[stale:"),
        "§3.3: a lapsed fact is marked in its own text with the `[stale: …]` vocabulary trace \
         uses, not silently presented as current: {facts:?}"
    );
}

// ---------------------------------------------------------------------------
// #74 review round 1: the stale mark is over *every* supporting statement, not only the one
// citation surviving the `(graph, extractionTrust)` split (ADR-0005 item 5). A join whose
// solution is supported by both a current and a lapsed statement in the same graph/trust must
// still be stale when the current one happens to sort first.
// ---------------------------------------------------------------------------

#[test]
fn a_row_with_any_lapsed_support_fact_is_marked_stale() {
    let (store, digest) = loaded_store();
    let config = config(&digest);
    let subject = "urn:ex:t74-stale-a-current";
    let middle = "urn:ex:t74-stale-mid";
    // Predicates the #37 fixture pack does not carry, so the join matches only these two edges.
    let current = data_quad(subject, &format!("{FX}t74-verifies"), middle);
    let lapsed = data_quad(
        middle,
        &format!("{FX}t74-satisfies"),
        &format!("{FX}requirement-1"),
    );

    // Two service-written statements in the same default graph and the same (curated) trust:
    // the first open-ended, the second closed in the past.
    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t74-stale-current",
            AT,
            VALID_FROM,
            None,
            json!([assertion(subject, &format!("{FX}t74-verifies"), middle)]),
            Vec::new(),
        ),
    );
    assert_transform(
        &store,
        &config,
        transform_arguments(
            "t74-stale-lapsed",
            AT,
            LAPSED_FROM,
            Some(LAPSED_TO),
            json!([assertion(
                middle,
                &format!("{FX}t74-satisfies"),
                &format!("{FX}requirement-1")
            )]),
            Vec::new(),
        ),
    );

    let quads = snapshot_quads(&store);
    let current_assertion = find_assertion(&quads, &current);
    let lapsed_assertion = find_assertion(&quads, &lapsed);
    assert_statement_interval(&quads, &current_assertion, VALID_FROM, None);
    assert_statement_interval(&quads, &lapsed_assertion, LAPSED_FROM, Some(LAPSED_TO));

    // The join's one solution is supported by both quads. Support is ordered by `quad_key`
    // (graph, subject, predicate, object), and `urn:ex:t74-stale-a-current` sorts before
    // `urn:ex:t74-stale-mid`, so the open-ended statement is the first citation of the shared
    // `(urn:graph:default, curated)` pair. The stale mark must still see the lapsed one behind it.
    let sparql = format!(
        "PREFIX fx: <{FX}>\nSELECT ?s ?req WHERE {{ ?s fx:t74-verifies ?mid . ?mid fx:t74-satisfies ?req }}"
    );
    let envelope = tool_call(&store, &config, "query", json!({"sparql": sparql}));
    assert_ok(&envelope, "the join is answered");

    let facts = fact_texts(&envelope);
    assert_eq!(
        facts.len(),
        1,
        "the joined solution is one row, returned exactly once: {envelope}"
    );
    assert!(
        facts[0].contains(subject) && facts[0].contains("requirement-1"),
        "the row still carries the joined solution's bindings: {facts:?}"
    );
    assert!(
        facts[0].contains("[stale:"),
        "§3.3: a row with any lapsed support fact is stale, even when a current statement of the \
         same graph/trust sorts first and its citation is the one kept: {facts:?}"
    );
}
