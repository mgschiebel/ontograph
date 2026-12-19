// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `extractionTrust` (ticket #62; service spec §2.3, §3.3, §4; ADR-0005, ADR-0004).
//!
//! What these tests lock down, and nothing more:
//! - a pack-loaded fact reads back as `curated`, and the store really carries a `curated`
//!   `urn:tg:extractionTrust` literal for the pack data (the current hardcoded read is not
//!   evidence of a stored value);
//! - a transform may declare `machine-extracted`; that fact reads back as machine-extracted and
//!   its assertion carries the literal, while a transform with no declaration stays curated;
//! - curated and machine-extracted facts in the same result are distinguishable per fact, with no
//!   dependence on row order;
//! - no result invents `confidence`, `score` or `certainty`, and trust never travels as a number;
//! - a trust value outside the closed pair is refused with zero state;
//! - `describe` and `trace` expose the same trust as `query` for the same assertion. `trace`
//!   carries trust on its citations (ADR-0005: every citation carries `extractionTrust`), so the
//!   test parses `citations[].extractionTrust` instead of scanning the serialized envelope.
//!
//! **Assumed write argument shape (not settled by #62).** The smallest addition to the existing
//! flat transform schema is one optional top-level field:
//!
//! ```json
//! {"actor": "...", "client_id": "...", "expected_head": 1, "policy": "fail",
//!  "at": "...", "valid_from": "...", "valid_to": null,
//!  "trust": "machine-extracted",
//!  "assert": [{"subject": "...", "predicate": "...", "object": "..."}]}
//! ```
//!
//! `trust` is absent => `curated`; present => one value of the closed pair. A per-assertion
//! `trust` field is the alternative; these tests would need only the helper changed, not the
//! criteria. The response carrier is the §3.3 envelope plus MCP's `content`/`structuredContent`,
//! pinned by `tests/mcp_carrier.rs` (#84); the helper's older shapes are historical tolerance.
//!
//! **Storage carrier note.** ADR-0005 says one trust literal per *assertion*, while ADR-0004 makes
//! the graph binding the citation unit for bulk-loaded pack data (no per-quad assertion nodes).
//! The pack test therefore scans the provenance graph for a curated trust literal instead of
//! pinning its subject; the transform tests do pin the per-assertion subject.

use ontograph::discover::{DiscoverConfig, PackIdentity, PolicyMode, WritePolicy, Validation, ViolationPolicy, };
use ontograph::model::{GraphName, NamedNode, Quad, Term};
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use oxrdf::NamedOrBlankNode;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const STORY: &str = "https://graph-rag.example/t37/pack#Story";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const TG_EXTRACTION_TRUST: &str = "urn:tg:extractionTrust";
const ACTOR: &str = "urn:actor:t62";
const AT: &str = "2026-12-12T22:00:00.000Z";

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

fn discover_config(digest: &str, writes: WritePolicy) -> DiscoverConfig {
    DiscoverConfig {
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{digest}"),
        },
        writes,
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

/// The §3.3 tool envelope, whether the server returns it directly, as `structuredContent`, or as
/// a serialized text block.
fn envelope_of(result: &Value) -> Option<Value> {
    if result.get("status").is_some() {
        return Some(result.clone());
    }
    if result["structuredContent"].get("status").is_some() {
        return Some(result["structuredContent"].clone());
    }
    if let Some(blocks) = result["content"].as_array() {
        for block in blocks {
            if let Some(text) = block["text"].as_str()
                && let Ok(envelope) = serde_json::from_str::<Value>(text)
                && envelope.get("status").is_some()
            {
                return Some(envelope);
            }
        }
    }
    None
}

fn tool_envelope(reply: &Value) -> Value {
    let result = rpc_result(reply);
    envelope_of(result)
        .unwrap_or_else(|| panic!("tools/call result carries no §3.3 envelope: {result}"))
}

// ---------------------------------------------------------------------------
// Transform arguments: the shape assumed in the header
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
    expected_head: u64,
    trust: Option<&str>,
    assert: Value,
) -> Value {
    let mut arguments = json!({
        "actor": ACTOR,
        "client_id": client_id,
        "expected_head": expected_head,
        "policy": "fail",
        "at": AT,
        "valid_from": AT,
        "valid_to": null,
        "assert": assert,
        "retract": [],
        "reinstate": [],
    });
    if let Some(trust) = trust {
        arguments["trust"] = json!(trust);
    }
    arguments
}

fn data_quad(subject: &str, predicate: &str, object: &str) -> Quad {
    Quad::new(
        NamedNode::new(subject).expect("absolute subject IRI"),
        NamedNode::new(predicate).expect("absolute predicate IRI"),
        Term::NamedNode(NamedNode::new(object).expect("absolute object IRI")),
        GraphName::DefaultGraph,
    )
}

// ---------------------------------------------------------------------------
// Store inspection: the literal that makes trust a stored fact, not a read constant
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
struct StoreState {
    head: u64,
    quads: Vec<Quad>,
}

fn state(store: &MemoryStore) -> StoreState {
    StoreState {
        head: store.commit_version().expect("head version"),
        quads: store
            .snapshot()
            .expect("snapshot opens")
            .quads()
            .expect("snapshot quads"),
    }
}

fn snapshot_quads(store: &MemoryStore) -> Vec<Quad> {
    store
        .snapshot()
        .expect("snapshot opens")
        .quads()
        .expect("snapshot quads")
}

fn prov_graph() -> GraphName {
    GraphName::NamedNode(NamedNode::new(PROVENANCE_GRAPH).expect("provenance graph IRI"))
}

fn default_graph_term() -> Term {
    Term::NamedNode(NamedNode::new(DEFAULT_GRAPH).expect("default graph sentinel IRI"))
}

fn subject_iri(quad: &Quad) -> Option<&str> {
    match &quad.subject {
        NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        NamedOrBlankNode::BlankNode(_) => None,
    }
}

/// Every stored `urn:tg:extractionTrust` literal, optionally for one assertion subject.
fn trust_quads(store: &MemoryStore, subject: Option<&str>) -> Vec<Quad> {
    snapshot_quads(store)
        .into_iter()
        .filter(|quad| quad.predicate.as_str() == TG_EXTRACTION_TRUST)
        .filter(|quad| subject.is_none_or(|subject| subject_iri(quad) == Some(subject)))
        .collect()
}

fn one_trust_literal(store: &MemoryStore, assertion: &str) -> String {
    let found = trust_quads(store, Some(assertion));
    assert_eq!(
        found.len(),
        1,
        "ADR-0005: exactly one urn:tg:extractionTrust literal on assertion <{assertion}>: {found:?}"
    );
    assert_eq!(
        found[0].graph_name,
        prov_graph(),
        "the assertion's trust literal belongs in {PROVENANCE_GRAPH}: {found:?}"
    );
    match &found[0].object {
        Term::Literal(literal) => literal.value().to_owned(),
        other => panic!("extractionTrust must be a literal, found {other:?}"),
    }
}

/// The reified assertion node the store wrote for `quad`; the subject the trust literal is on.
fn assertion_for(store: &MemoryStore, quad: &Quad) -> String {
    let quads = snapshot_quads(store);
    let provenance = prov_graph();
    let subject_term = Term::from(quad.subject.clone());
    let predicate_term = Term::NamedNode(quad.predicate.clone());
    let graph_term = default_graph_term();

    let mut statements: HashSet<String> = HashSet::new();
    for candidate in &quads {
        if candidate.graph_name == provenance
            && candidate.predicate.as_str() == RDF_TYPE
            && matches!(&candidate.object, Term::NamedNode(node) if node.as_str() == RDF_STATEMENT)
            && let Some(subject) = subject_iri(candidate)
            && subject.starts_with("urn:assertion:")
        {
            statements.insert(subject.to_owned());
        }
    }

    let mut found = Vec::new();
    for statement in &statements {
        let has = |predicate: &str, object: &Term| {
            quads.iter().any(|candidate| {
                candidate.graph_name == provenance
                    && subject_iri(candidate) == Some(statement.as_str())
                    && candidate.predicate.as_str() == predicate
                    && &candidate.object == object
            })
        };
        if has(RDF_SUBJECT, &subject_term)
            && has(RDF_PREDICATE, &predicate_term)
            && has(RDF_OBJECT, &quad.object)
            && has(DCTERMS_IS_PART_OF, &graph_term)
        {
            found.push(statement.clone());
        }
    }
    assert_eq!(
        found.len(),
        1,
        "exactly one assertion node for data quad {quad:?}; found {found:?}"
    );
    found.pop().expect("one assertion")
}

// ---------------------------------------------------------------------------
// Envelope inspection
// ---------------------------------------------------------------------------

fn fact_for_subject(envelope: &Value, subject: &str) -> Value {
    envelope["facts"]
        .as_array()
        .unwrap_or_else(|| panic!("envelope carries no facts array: {envelope}"))
        .iter()
        .find(|fact| {
            fact["text"]
                .as_str()
                .is_some_and(|text| text.contains(subject))
        })
        .cloned()
        .unwrap_or_else(|| panic!("no fact mentions <{subject}>: {envelope}"))
}

fn fact_trust(fact: &Value, what: &str) -> String {
    let trust = fact
        .get("extractionTrust")
        .unwrap_or_else(|| panic!("{what}: every fact carries extractionTrust: {fact}"));
    trust
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| panic!("{what}: extractionTrust is a string, never a number: {fact}"))
}

// ---------------------------------------------------------------------------
// Criterion 1: pack data is curated, and the store says so.
// ---------------------------------------------------------------------------

#[test]
fn pack_loaded_fact_reads_curated_and_the_store_holds_a_curated_trust_literal() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Disabled);

    let sparql = format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}");
    let replies = serve_frames(
        &store,
        &config,
        &[tools_call(1, "query", json!({"sparql": sparql}))],
    );
    let query = tool_envelope(&replies[0]);
    assert_eq!(
        query["status"], "ok",
        "a loaded pack is queryable: {query}"
    );

    let facts = query["facts"]
        .as_array()
        .unwrap_or_else(|| panic!("query facts are an array: {query}"));
    assert!(!facts.is_empty(), "the fixture pack has a Story: {query}");
    for fact in facts {
        assert_eq!(
            fact_trust(fact, "pack-loaded fact"),
            "curated",
            "pack statements are supplied, not machine-extracted (ADR-0005): {fact}"
        );
    }

    let stored = trust_quads(&store, None);
    assert!(
        !stored.is_empty(),
        "the read value must come from a stored urn:tg:extractionTrust literal, not a hardcoded constant; no such literal exists"
    );
    for quad in &stored {
        assert_eq!(
            quad.graph_name,
            prov_graph(),
            "ADR-0005 puts extraction trust in the assertion provenance: {quad:?}"
        );
        let value = match &quad.object {
            Term::Literal(literal) => literal.value(),
            other => panic!("extractionTrust must be a literal, found {other:?}"),
        };
        assert_eq!(
            value, "curated",
            "pack data defaults to curated (ADR-0005): {quad:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Criterion 2: a transform declaration is written and read back; no declaration is curated.
// ---------------------------------------------------------------------------

#[test]
fn transform_declaring_machine_extracted_reads_and_stores_machine_extracted() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled);
    let head = store.commit_version().expect("head version");
    let subject = "urn:ex:t62-machine-story";
    let satisfies = format!("{FX}satisfies");
    let requirement = format!("{FX}requirement-1");

    let frames = [
        tools_call(
            1,
            "transform",
            transform_arguments(
                "t62-machine",
                head,
                Some("machine-extracted"),
                json!([
                    assertion(subject, RDF_TYPE, STORY),
                    assertion(subject, &satisfies, &requirement),
                ]),
            ),
        ),
        tools_call(
            2,
            "query",
            json!({"sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}")}),
        ),
    ];
    let replies = serve_frames(&store, &config, &frames);

    let transform = tool_envelope(&replies[0]);
    assert_eq!(
        transform["status"], "ok",
        "a closed-vocabulary trust declaration commits: {transform}"
    );

    let query = tool_envelope(&replies[1]);
    assert_eq!(query["status"], "ok", "the fact is readable: {query}");
    let fact = fact_for_subject(&query, subject);
    assert_eq!(
        fact_trust(&fact, "machine-extracted transform fact"),
        "machine-extracted",
        "the read must carry the declared trust, not the old curated constant: {fact}"
    );

    let assertion = assertion_for(&store, &data_quad(subject, RDF_TYPE, STORY));
    assert_eq!(
        one_trust_literal(&store, &assertion),
        "machine-extracted",
        "ADR-0005: the machine-extracted declaration is stored on the assertion <{assertion}>"
    );
}

#[test]
fn transform_without_a_trust_declaration_is_curated_in_the_store_and_on_read() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled);
    let head = store.commit_version().expect("head version");
    let subject = "urn:ex:t62-undeclared-story";

    let frames = [
        tools_call(
            1,
            "transform",
            transform_arguments(
                "t62-undeclared",
                head,
                None,
                json!([assertion(subject, RDF_TYPE, STORY)]),
            ),
        ),
        tools_call(
            2,
            "query",
            json!({"sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}")}),
        ),
    ];
    let replies = serve_frames(&store, &config, &frames);

    assert_eq!(
        tool_envelope(&replies[0])["status"],
        "ok",
        "a transform with no trust field uses the default"
    );
    let query = tool_envelope(&replies[1]);
    let fact = fact_for_subject(&query, subject);
    assert_eq!(
        fact_trust(&fact, "undeclared transform fact"),
        "curated",
        "no declaration defaults to curated (ADR-0005): {fact}"
    );
    let assertion = assertion_for(&store, &data_quad(subject, RDF_TYPE, STORY));
    assert_eq!(
        one_trust_literal(&store, &assertion),
        "curated",
        "the default is written on the assertion, not inferred only at read"
    );
}

// ---------------------------------------------------------------------------
// Criterion 3: one result, both trusts, per fact and order-independent.
// ---------------------------------------------------------------------------

#[test]
fn one_result_distinguishes_curated_and_machine_extracted_facts() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled);
    let head = store.commit_version().expect("head version");
    let machine = "urn:ex:t62-mixed-machine";
    let curated = format!("{FX}story-1");

    let frames = [
        tools_call(
            1,
            "transform",
            transform_arguments(
                "t62-mixed",
                head,
                Some("machine-extracted"),
                json!([assertion(machine, RDF_TYPE, STORY)]),
            ),
        ),
        tools_call(
            2,
            "query",
            json!({"sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}")}),
        ),
    ];
    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(tool_envelope(&replies[0])["status"], "ok");
    let query = tool_envelope(&replies[1]);
    assert_eq!(query["status"], "ok", "both facts are in one result: {query}");

    let facts = query["facts"].as_array().expect("facts array");
    assert_eq!(
        facts.len(),
        2,
        "the same result contains the pack fact and the transformed fact: {query}"
    );

    let machine_fact = fact_for_subject(&query, machine);
    let curated_fact = fact_for_subject(&query, &curated);
    assert_eq!(
        fact_trust(&machine_fact, "machine fact in mixed result"),
        "machine-extracted",
        "trust is per fact: {machine_fact}"
    );
    assert_eq!(
        fact_trust(&curated_fact, "curated fact in mixed result"),
        "curated",
        "trust is per fact: {curated_fact}"
    );
    assert_ne!(
        fact_trust(&machine_fact, "machine fact in mixed result"),
        fact_trust(&curated_fact, "curated fact in mixed result"),
        "the two facts are distinguishable without relying on row order"
    );
}

// ---------------------------------------------------------------------------
// Criterion 4: no invented confidence; trust is not numeric.
// ---------------------------------------------------------------------------

fn assert_no_invented_confidence(value: &Value, path: &str) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let lower = key.to_ascii_lowercase();
                for forbidden in ["confidence", "score", "certainty"] {
                    assert!(
                        !lower.contains(forbidden),
                        "{path}.{key}: no invented {forbidden} field exists (§3.3, ADR-0005)"
                    );
                }
                if key == "extractionTrust" {
                    assert!(
                        child.is_string(),
                        "{path}.{key}: extraction trust is the closed string pair, never a number: {child}"
                    );
                }
                if lower.contains("trust") {
                    assert!(
                        !child.is_number(),
                        "{path}.{key}: trust never travels as a number: {child}"
                    );
                }
                assert_no_invented_confidence(child, &format!("{path}.{key}"));
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                assert_no_invented_confidence(child, &format!("{path}[{index}]"));
            }
        }
        _ => {}
    }
}

#[test]
fn no_result_invents_a_confidence_score_or_certainty_and_trust_is_never_numeric() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled);
    let head = store.commit_version().expect("head version");
    let subject = "urn:ex:t62-no-confidence";
    let satisfies = format!("{FX}satisfies");
    let requirement = format!("{FX}requirement-1");

    let frames = [
        tools_call(
            1,
            "transform",
            transform_arguments(
                "t62-no-confidence",
                head,
                Some("machine-extracted"),
                json!([
                    assertion(subject, RDF_TYPE, STORY),
                    assertion(subject, &satisfies, &requirement),
                ]),
            ),
        ),
        tools_call(
            2,
            "query",
            json!({"sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}")}),
        ),
        tools_call(3, "describe", json!({"iri": STORY})),
        tools_call(4, "trace", json!({"from": subject})),
    ];
    let replies = serve_frames(&store, &config, &frames);

    for (index, reply) in replies.iter().enumerate() {
        let envelope = tool_envelope(reply);
        assert_ne!(
            envelope["status"], "refused",
            "result {index} is an answer to inspect, not a refusal: {envelope}"
        );
        assert_no_invented_confidence(&envelope, &format!("result[{index}]"));
    }

    // A numeric trust would also hide in a fact's own field.
    let query = tool_envelope(&replies[1]);
    for fact in query["facts"].as_array().expect("facts array") {
        let trust = fact
            .get("extractionTrust")
            .unwrap_or_else(|| panic!("every fact carries extractionTrust: {fact}"));
        assert!(
            trust.is_string(),
            "extractionTrust is never numeric: {fact}"
        );
    }
}

// ---------------------------------------------------------------------------
// Criterion 5: the closed pair is enforced at write, with zero state.
// ---------------------------------------------------------------------------

#[test]
fn out_of_vocabulary_trust_is_refused_with_zero_state() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled);
    let head = store.commit_version().expect("head version");
    let subject = "urn:ex:t62-bad-trust";

    for (index, trust) in ["high", "Curated", "machine"].into_iter().enumerate() {
        let before = state(&store);
        let reply = serve_frames(
            &store,
            &config,
            &[tools_call(
                index as u64 + 1,
                "transform",
                transform_arguments(
                    &format!("t62-bad-trust-{index}"),
                    head,
                    Some(trust),
                    json!([assertion(subject, RDF_TYPE, STORY)]),
                ),
            )],
        )
        .pop()
        .expect("one reply");

        let envelope = tool_envelope(&reply);
        assert_eq!(
            envelope["status"], "refused",
            "trust {trust:?} is outside the closed pair curated/machine-extracted: {envelope}"
        );
        assert_eq!(
            state(&store),
            before,
            "a refused trust value writes zero state (no commit, no activity, no assertion)"
        );
    }
}

// ---------------------------------------------------------------------------
// Criterion 6: describe and trace agree with query for the same assertion.
// ---------------------------------------------------------------------------

#[test]
fn describe_and_trace_expose_the_same_trust_as_query() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled);
    let head = store.commit_version().expect("head version");
    let machine = "urn:ex:t62-consistent-machine";
    let curated_story = format!("{FX}story-1");
    let satisfies = format!("{FX}satisfies");
    let requirement = format!("{FX}requirement-1");

    let frames = [
        tools_call(
            1,
            "transform",
            transform_arguments(
                "t62-consistent",
                head,
                Some("machine-extracted"),
                json!([
                    assertion(machine, RDF_TYPE, STORY),
                    assertion(machine, &satisfies, &requirement),
                ]),
            ),
        ),
        tools_call(
            2,
            "query",
            json!({"sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}")}),
        ),
        tools_call(3, "describe", json!({"iri": STORY})),
        tools_call(4, "trace", json!({"from": machine})),
        tools_call(5, "trace", json!({"from": curated_story})),
    ];
    let replies = serve_frames(&store, &config, &frames);

    assert_eq!(tool_envelope(&replies[0])["status"], "ok");

    let query = tool_envelope(&replies[1]);
    let query_fact = fact_for_subject(&query, machine);
    let query_trust = fact_trust(&query_fact, "query machine fact");
    assert_eq!(query_trust, "machine-extracted", "{query_fact}");

    let describe = tool_envelope(&replies[2]);
    assert_eq!(
        describe["status"], "ok",
        "describe answers for the same assertion: {describe}"
    );
    let describe_fact = fact_for_subject(&describe, machine);
    assert_eq!(
        fact_trust(&describe_fact, "describe machine fact"),
        query_trust,
        "describe and query must not disagree about the same assertion: {describe_fact}"
    );

    let machine_trace = tool_envelope(&replies[3]);
    assert_eq!(
        machine_trace["status"], "ok",
        "trace reaches the machine-extracted edge: {machine_trace}"
    );
    assert!(
        citation_trusts(&machine_trace).contains(&query_trust),
        "trace must carry the same machine-extracted trust as query for the same edge, on the \
         parsed citation (ADR-0005): {machine_trace}"
    );

    let curated_trace = tool_envelope(&replies[4]);
    assert_eq!(
        curated_trace["status"], "ok",
        "trace reaches the curated pack edge: {curated_trace}"
    );
    assert!(
        citation_trusts(&curated_trace).contains("curated"),
        "trace must distinguish a curated pack edge, not just omit trust: {curated_trace}"
    );
}

// ---------------------------------------------------------------------------
// Criterion 7: a mixed-trust instance fact is machine-extracted (ADR-0005 item 5, spec §3.3).
//
// `describe` builds one fact per instance out of all its currently applicable statements, so the
// instance's trust is the trust of *any* constituent: one machine-extracted statement makes the
// whole fact machine-extracted. The defect is that the label is taken from
// `statements.first()` (src/describe.rs:104), which is the curated pack row in this repro.
// ---------------------------------------------------------------------------

const STORY_1: &str = "https://graph-rag.example/t37/pack#story-1";
const REQUIREMENT_2: &str = "https://graph-rag.example/t37/pack#requirement-2";

fn mixed_instance_store() -> (MemoryStore, DiscoverConfig) {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled);
    (store, config)
}

/// The repro write: `fx:story-1 fx:satisfies fx:requirement-2` as `machine-extracted`, leaving the
/// pack's other `fx:story-1` statements curated.
fn mixed_instance_transform(id: u64, head: u64) -> Value {
    tools_call(
        id,
        "transform",
        transform_arguments(
            "t62-mixed-instance",
            head,
            Some("machine-extracted"),
            json!([assertion(
                STORY_1,
                &format!("{FX}satisfies"),
                REQUIREMENT_2,
            )]),
        ),
    )
}

fn citation_trusts(envelope: &Value) -> HashSet<String> {
    envelope["citations"]
        .as_array()
        .unwrap_or_else(|| panic!("envelope carries no citations array: {envelope}"))
        .iter()
        .map(|citation| {
            citation["extractionTrust"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("every citation carries a string extractionTrust: {citation}")
                })
                .to_owned()
        })
        .collect()
}

/// The `(graph, extractionTrust)` identities of a set of citations. ADR-0005 item 5 splits a
/// citation per distinct trust, so this is the shape to compare across tools.
fn citation_pairs(envelope: &Value) -> HashSet<(String, String)> {
    envelope["citations"]
        .as_array()
        .unwrap_or_else(|| panic!("envelope carries no citations array: {envelope}"))
        .iter()
        .map(|citation| {
            let graph = citation["graph"]
                .as_str()
                .unwrap_or_else(|| panic!("every citation names its graph: {citation}"));
            let trust = citation["extractionTrust"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("every citation carries a string extractionTrust: {citation}")
                });
            (graph.to_owned(), trust.to_owned())
        })
        .collect()
}

#[test]
fn a_mixed_instance_fact_is_machine_extracted() {
    let (store, config) = mixed_instance_store();
    let head = store.commit_version().expect("head version");
    let satisfies = format!("{FX}satisfies");

    let frames = [
        mixed_instance_transform(1, head),
        tools_call(2, "describe", json!({"iri": STORY})),
    ];
    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(
        tool_envelope(&replies[0])["status"],
        "ok",
        "the mixed-trust transform commits: {}",
        tool_envelope(&replies[0])
    );

    let describe = tool_envelope(&replies[1]);
    assert_eq!(
        describe["status"], "ok",
        "describe answers for fx:Story: {describe}"
    );
    let fact = fact_for_subject(&describe, STORY_1);

    // Identity: the fact really is the aggregate that contains the transform-written triple.
    let text = fact["text"]
        .as_str()
        .unwrap_or_else(|| panic!("a fact carries text: {fact}"));
    assert!(
        text.contains(&format!("<{satisfies}>")) && text.contains(&format!("<{REQUIREMENT_2}>")),
        "the fx:story-1 fact aggregates all its current statements, including the \
         transform-written fx:satisfies fx:requirement-2 triple: {fact}"
    );

    assert_eq!(
        fact_trust(&fact, "mixed fx:story-1 fact"),
        "machine-extracted",
        "a fact aggregated from any machine-extracted statement is machine-extracted, not the \
         first statement's trust (ADR-0005 item 5, spec §3.3): {fact}"
    );
}

#[test]
fn a_mixed_instance_cite_is_split_per_trust() {
    let (store, config) = mixed_instance_store();
    let head = store.commit_version().expect("head version");
    let satisfies = format!("{FX}satisfies");

    let frames = [
        mixed_instance_transform(1, head),
        tools_call(2, "describe", json!({"iri": STORY})),
        tools_call(
            3,
            "query",
            json!({"sparql": format!(
                "SELECT ?s WHERE {{ ?s <{satisfies}> <{REQUIREMENT_2}> }}"
            )}),
        ),
    ];
    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(tool_envelope(&replies[0])["status"], "ok");

    let describe = tool_envelope(&replies[1]);
    assert_eq!(
        describe["status"], "ok",
        "describe answers for fx:Story: {describe}"
    );

    // The query isolates the transform-written triple: one row, its citation names the graph.
    let query = tool_envelope(&replies[2]);
    let machine_row = fact_for_subject(&query, STORY_1);
    assert_eq!(
        fact_trust(&machine_row, "query machine row"),
        "machine-extracted",
        "the transform-written triple is machine-extracted: {machine_row}"
    );
    let machine_graph = query["citations"]
        .as_array()
        .and_then(|citations| citations.first())
        .and_then(|citation| citation["graph"].as_str())
        .unwrap_or_else(|| panic!("the queried machine row names its graph: {query}"))
        .to_owned();

    let trusts = citation_trusts(&describe);
    assert!(
        trusts.contains("curated") && trusts.contains("machine-extracted"),
        "a citation covering a mixed-trust instance is split into one citation per distinct \
         trust present, never inheriting the first statement's trust; describe cites only \
         {trusts:?}: {describe}"
    );

    let describe_citations = describe["citations"].as_array().expect("citations array");
    assert!(
        describe_citations.iter().any(|citation| {
            citation["graph"].as_str() == Some(machine_graph.as_str())
                && citation["extractionTrust"].as_str() == Some("machine-extracted")
        }),
        "the machine-extracted row in <{machine_graph}> is covered by a machine-extracted \
         citation, never only by a curated one: {describe}"
    );
}

/// A multi-triple query row aggregates support quads from different assertions. Its fact folds
/// conservatively (machine-extracted if any constituent is) and its citations split per distinct
/// trust, exactly as `describe` splits them (ADR-0005 items 4–5, spec §3.3).
#[test]
fn a_multi_triple_query_row_folds_trust_conservatively_and_splits_citations_like_describe() {
    let (store, config) = mixed_instance_store();
    let head = store.commit_version().expect("head version");
    let satisfies = format!("{FX}satisfies");
    let requirement_1 = format!("{FX}requirement-1");

    let frames = [
        mixed_instance_transform(1, head),
        tools_call(2, "describe", json!({"iri": STORY})),
        tools_call(
            3,
            "query",
            json!({"sparql": format!(
                "SELECT ?s WHERE {{ ?s <{satisfies}> <{REQUIREMENT_2}> . ?s <{satisfies}> <{requirement_1}> }}"
            )}),
        ),
    ];
    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(
        tool_envelope(&replies[0])["status"],
        "ok",
        "the machine-extracted triple commits"
    );

    let describe = tool_envelope(&replies[1]);
    assert_eq!(describe["status"], "ok", "describe answers for fx:Story: {describe}");

    let query = tool_envelope(&replies[2]);
    assert_eq!(
        query["status"], "ok",
        "the join produces one row out of both statements: {query}"
    );
    let facts = query["facts"].as_array().expect("facts array");
    assert_eq!(facts.len(), 1, "one row, one fact: {query}");
    assert_eq!(
        fact_trust(&facts[0], "multi-triple query row"),
        "machine-extracted",
        "a row aggregated from any machine-extracted support quad is machine-extracted, never \
         under-reported as curated (ADR-0005 item 5): {query}"
    );

    let expected: HashSet<(String, String)> = HashSet::from([
        (DEFAULT_GRAPH.to_owned(), "curated".to_owned()),
        (DEFAULT_GRAPH.to_owned(), "machine-extracted".to_owned()),
    ]);
    assert_eq!(
        citation_pairs(&query),
        expected,
        "a query row covering statements with different trusts cites one citation per distinct \
         trust, in the same default graph: {query}"
    );
    assert_eq!(
        citation_pairs(&query),
        citation_pairs(&describe),
        "query must split a mixed-trust row exactly as describe splits a mixed-trust instance: \
         query {query}; describe {describe}"
    );
}

#[test]
fn query_and_describe_agree_on_a_mixed_instance() {
    let (store, config) = mixed_instance_store();
    let head = store.commit_version().expect("head version");
    let satisfies = format!("{FX}satisfies");

    let frames = [
        mixed_instance_transform(1, head),
        tools_call(
            2,
            "query",
            json!({"sparql": format!(
                "SELECT ?s WHERE {{ ?s <{satisfies}> <{REQUIREMENT_2}> }}"
            )}),
        ),
        tools_call(3, "describe", json!({"iri": STORY})),
    ];
    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(tool_envelope(&replies[0])["status"], "ok");

    let query = tool_envelope(&replies[1]);
    let query_fact = fact_for_subject(&query, STORY_1);
    let query_trust = fact_trust(&query_fact, "query machine row");
    assert_eq!(
        query_trust, "machine-extracted",
        "query labels the transform-written triple machine-extracted: {query_fact}"
    );

    let describe = tool_envelope(&replies[2]);
    assert_eq!(
        describe["status"], "ok",
        "describe answers for the same assertion: {describe}"
    );
    let describe_fact = fact_for_subject(&describe, STORY_1);
    let describe_trust = fact_trust(&describe_fact, "describe mixed instance fact");
    assert_eq!(
        describe_trust, query_trust,
        "query and describe must agree about a mixed instance: the transform-written triple is \
         machine-extracted, while the aggregated fact currently inherits another statement's \
         trust. query fact {query_fact}; describe fact {describe_fact}"
    );
    assert_eq!(
        describe_trust, "machine-extracted",
        "the conservative rule makes the aggregated fact machine-extracted whenever any \
         constituent is (ADR-0005 item 5): {describe_fact}"
    );
}
