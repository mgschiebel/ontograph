// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Approval assertion (ticket #60; service spec §2.3, §3.2 `transform`, §3.5, §4.1, §8 item 9;
//! ADR-0005; ADR-0003).
//!
//! What these tests lock down, and nothing more:
//! - approving an existing assertion writes a **second** assertion whose predicate is
//!   `urn:tg:approves` and whose object is the approved `urn:assertion:<ULID>`, carrying the
//!   approving actor through `prov:wasAttributedTo` and a dated interval on the assertion
//!   statement; approval is never a field on the transform Activity;
//! - an unapproved assertion is still stored and readable, and the read distinguishes
//!   "no approval" from "approved";
//! - the approval is reachable on a cited `trace` path, not merely present in the store;
//! - retracting the approval assertion leaves the approved assertion readable and flips the
//!   approval state explicitly;
//! - the stored predicates are exactly ADR-0005's IRIs;
//! - a transform carrying an `approval` argument is still refused with zero state.
//!
//! The seam is `tools/call` over the newline JSON-RPC transport (`ontograph::transport::serve`),
//! as `tests/transform_tool.rs` and `tests/tool_refusals.rs` drive it.
//! `explain` (#59) does not exist in this worktree, so its half of the acceptance criterion is
//! reported as pending, not tested here.
//!
//! **Argument shape (unpinned).** Approval has no tool of its own in the ticket; the smallest
//! shape consistent with `transform` is a second `transform` call whose `assert` is one quad:
//! `{subject: <approving actor>, predicate: "urn:tg:approves", object: "<approved assertion IRI>"}`
//! (no `graph`; the assertion statement lands in `urn:graph:provenance` per ADR-0003). The
//! approval's actor is the transform's `actor`, and the interval is the transform's
//! `valid_from`/`valid_to`. The **subject of the approval quad is not pinned by ADR-0005**; these
//! tests choose the approving actor, the smallest value the caller already supplies.
//!
//! **Why the assertion IRI comes from the store.** No tool exposes a newly minted
//! `urn:assertion:<ULID>` today, so a real client cannot learn the approval target from
//! `transform`'s result. These tests read it from the store snapshot (the public `Store` seam the
//! existing suites use) and drive every behaviour over `tools/call`; exposing assertion IRIs is
//! left to `explain` (#59) or a later decision.
//!
//! **Dated interval.** ADR-0005 puts validity on the assertion statement, so the approval
//! assertion carries `urn:tg:validFrom` (`xsd:dateTime`); `urn:tg:validTo` is absent because the
//! approving transform leaves it open-ended. This overlaps #61 (validity intervals), which is
//! in flight in another worktree; it is asserted here because the ticket requires a *dated*
//! approval assertion.
//!
//! **Policy.** `urn:tg:approves` is service vocabulary, not a term declared by the installed
//! fixture pack. ADR-0005 item 6 declares the `urn:tg:` service terms in every policy mode, so a
//! strict install can write and trace its own approval; `docs_contract`'s
//! `strict_mode_declares_service_terms_for_the_approval_transform` proves it. The approval writes
//! here still run under `PolicyMode::Lenient` with `warn`, as #53's placeholder approval did, so
//! the shape is tested over the same seam as the rest of this file.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::{GraphName, NamedNode, Quad, Term};
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use oxrdf::NamedOrBlankNode;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const STORY: &str = "https://graph-rag.example/t37/pack#Story";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";

const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
const XSD_DATETIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";
const PROV_GRAPH: &str = "urn:graph:provenance";

const TG_APPROVES: &str = "urn:tg:approves";
const TG_VALID_FROM: &str = "urn:tg:validFrom";

const ACTOR: &str = "urn:actor:alice";
const AT: &str = "2026-12-13T10:00:00.000Z";
const STORY_IRI: &str = "urn:ex:t60-story";
const STORY_ASSERTION_PREFIX: &str = "urn:assertion:";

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

fn discover_config(digest: &str, writes: WritePolicy, mode: PolicyMode) -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{digest}"),
        },
        writes,
        mode,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    }
}

/// Approval writes run lenient because `urn:tg:approves` is not declared by the fixture pack;
/// the writer is still explicitly `warn`, so an undeclared term is accepted-and-flagged rather
/// than silently coerced.
fn approval_config(digest: &str) -> DiscoverConfig {
    discover_config(digest, WritePolicy::Enabled, PolicyMode::Lenient)
}

// ---------------------------------------------------------------------------
// Newline JSON-RPC driver
// ---------------------------------------------------------------------------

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
        "unexpected JSON-RPC error: {}",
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

// ---------------------------------------------------------------------------
// Transform arguments: the shape the primitive implies (see the file header)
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
    assert: Value,
    retract: Value,
    policy: &str,
) -> Value {
    json!({
        "actor": ACTOR,
        "client_id": client_id,
        "expected_head": expected_head,
        "policy": policy,
        "at": AT,
        "valid_from": AT,
        "valid_to": null,
        "assert": assert,
        "retract": retract,
        "reinstate": [],
    })
}

/// The approval write: a second transform asserting one `urn:tg:approves` quad. The subject is
/// the approving actor (unpinned by ADR-0005, stated in the file header).
fn approve_arguments(client_id: &str, expected_head: u64, approved: &str) -> Value {
    transform_arguments(
        client_id,
        expected_head,
        json!([assertion(ACTOR, TG_APPROVES, approved)]),
        json!([]),
        "warn",
    )
}

fn write_data_quad(subject: &str, predicate: &str, object: &str) -> Quad {
    Quad::new(
        NamedNode::new(subject).expect("absolute subject IRI"),
        NamedNode::new(predicate).expect("absolute predicate IRI"),
        Term::NamedNode(NamedNode::new(object).expect("absolute object IRI")),
        GraphName::DefaultGraph,
    )
}

// ---------------------------------------------------------------------------
// Store state helpers
// ---------------------------------------------------------------------------

fn prov_graph() -> GraphName {
    GraphName::NamedNode(NamedNode::new(PROV_GRAPH).expect("provenance graph IRI"))
}

fn subject_iri(quad: &Quad) -> Option<&str> {
    match &quad.subject {
        NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        NamedOrBlankNode::BlankNode(_) => None,
    }
}

fn object_of<'a>(quads: &'a [Quad], subject: &str, predicate: &str) -> Option<&'a Term> {
    quads.iter().find_map(|quad| {
        (subject_iri(quad) == Some(subject) && quad.predicate.as_str() == predicate)
            .then_some(&quad.object)
    })
}

fn activity_subjects(quads: &[Quad]) -> Vec<String> {
    quads
        .iter()
        .filter(|quad| {
            quad.graph_name == prov_graph()
                && quad.predicate.as_str() == RDF_TYPE
                && matches!(&quad.object, Term::NamedNode(node) if node.as_str() == PROV_ACTIVITY)
        })
        .filter_map(|quad| subject_iri(quad).map(str::to_owned))
        .collect()
}

/// The `urn:assertion:<ULID>` reified statement whose `rdf:subject/predicate/object` is the
/// given data triple. Approval needs that IRI as its object (ADR-0005).
fn assertion_for(quads: &[Quad], subject: &str, predicate: &str, object: &str) -> String {
    let statements: Vec<&str> = quads
        .iter()
        .filter(|quad| {
            quad.predicate.as_str() == RDF_TYPE
                && matches!(&quad.object, Term::NamedNode(node) if node.as_str() == RDF_STATEMENT)
        })
        .filter_map(|quad| subject_iri(quad))
        .collect();

    let expected = |iri: &str| Term::NamedNode(NamedNode::new(iri).expect("absolute IRI"));
    for statement in statements {
        let matches = |field: &str, term: &Term| object_of(quads, statement, field) == Some(term);
        if matches(RDF_SUBJECT, &expected(subject))
            && matches(RDF_PREDICATE, &expected(predicate))
            && matches(RDF_OBJECT, &expected(object))
        {
            return statement.to_owned();
        }
    }
    panic!(
        "no assertion reifies the data triple <{subject}> <{predicate}> <{object}>; \
         quads: {quads:?}"
    );
}

fn literal_value<'a>(
    quads: &'a [Quad],
    subject: &str,
    predicate: &str,
) -> Option<&'a oxrdf::Literal> {
    match object_of(quads, subject, predicate) {
        Some(Term::Literal(literal)) => Some(literal),
        _ => None,
    }
}

fn query_story(store: &MemoryStore, config: &DiscoverConfig) -> Value {
    let sparql = format!("SELECT ?s ?o WHERE {{ ?s <{RDF_TYPE}> <{STORY}> }}");
    tool_envelope(
        &serve_frames(
            store,
            config,
            &[tools_call(1, "query", json!({"sparql": sparql}))],
        )[0],
    )
}

fn query_approval(store: &MemoryStore, config: &DiscoverConfig) -> Value {
    let sparql = format!("SELECT ?a WHERE {{ <{ACTOR}> <{TG_APPROVES}> ?a }}");
    tool_envelope(
        &serve_frames(
            store,
            config,
            &[tools_call(1, "query", json!({"sparql": sparql}))],
        )[0],
    )
}

fn trace_to(store: &MemoryStore, config: &DiscoverConfig, entity: &str) -> Value {
    tool_envelope(
        &serve_frames(
            store,
            config,
            &[tools_call(1, "trace", json!({"to": entity}))],
        )[0],
    )
}

fn facts_contain(envelope: &Value, needle: &str) -> bool {
    envelope["facts"].as_array().is_some_and(|facts| {
        facts
            .iter()
            .filter_map(|fact| fact["text"].as_str())
            .any(|text| text.contains(needle))
    })
}

fn path_entries(envelope: &Value) -> Vec<&str> {
    envelope["path"]
        .as_array()
        .map(|entries| entries.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Setup: assert one story, then approve it. Returns the two assertion IRIs.
// ---------------------------------------------------------------------------

fn store_with_approval() -> (MemoryStore, DiscoverConfig, String, String) {
    let (store, digest) = loaded_store();
    let config = approval_config(&digest);

    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t60-assert-story",
            head,
            json!([assertion(STORY_IRI, RDF_TYPE, STORY)]),
            json!([]),
            "fail",
        ),
    )];
    let replies = serve_frames(&store, &config, &frames);
    let asserted = tool_envelope(&replies[0]);
    assert_eq!(
        asserted["status"], "ok",
        "the story assertion commits first: {asserted}"
    );

    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    let approved = assertion_for(&quads, STORY_IRI, RDF_TYPE, STORY);
    assert!(
        approved.starts_with(STORY_ASSERTION_PREFIX),
        "the approved assertion has the ADR-0003 IRI shape: {approved}"
    );

    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        2,
        "transform",
        approve_arguments("t60-approve", head, &approved),
    )];
    let replies = serve_frames(&store, &config, &frames);
    let approved_envelope = tool_envelope(&replies[0]);
    assert_eq!(
        approved_envelope["status"], "ok",
        "the approval is written as its own assertion: {approved_envelope}"
    );

    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    let approval = assertion_for(&quads, ACTOR, TG_APPROVES, &approved);
    (store, config, approved, approval)
}

// ---------------------------------------------------------------------------
// Criterion 1: approval is a second dated assertion with actor and target, never a transform
// Activity field.
// ---------------------------------------------------------------------------

#[test]
fn ac1_approval_writes_a_second_dated_assertion_with_actor_and_target() {
    let (store, _config, approved, approval) = store_with_approval();
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");

    assert_ne!(
        approval, approved,
        "approval is a second assertion, not the approved record"
    );
    assert!(
        approval.starts_with(STORY_ASSERTION_PREFIX),
        "the approval gets its own urn:assertion:<ULID>: {approval}"
    );

    // Both assertions exist in the snapshot, with their data quads.
    assert!(
        quads.contains(&write_data_quad(STORY_IRI, RDF_TYPE, STORY)),
        "the approved data quad is still stored: {quads:?}"
    );
    assert!(
        quads.contains(&write_data_quad(ACTOR, TG_APPROVES, &approved)),
        "the approval data quad is stored: {quads:?}"
    );

    // The approval assertion's own statement points at the approved assertion IRI.
    assert_eq!(
        object_of(&quads, &approval, RDF_OBJECT),
        Some(&Term::NamedNode(
            NamedNode::new(&approved).expect("assertion IRI")
        )),
        "the approval assertion's object is the approved assertion IRI: {quads:?}"
    );
    assert_eq!(
        object_of(&quads, &approval, RDF_PREDICATE),
        Some(&Term::NamedNode(
            NamedNode::new(TG_APPROVES).expect("approval predicate IRI")
        )),
        "the approval assertion's predicate is urn:tg:approves: {quads:?}"
    );

    // Actor and a dated interval on the approval assertion statement (ADR-0005).
    assert_eq!(
        object_of(&quads, &approval, PROV_ATTRIBUTED_TO),
        Some(&Term::NamedNode(NamedNode::new(ACTOR).expect("actor IRI"))),
        "the approving actor is prov:wasAttributedTo on the approval assertion: {quads:?}"
    );
    let from = literal_value(&quads, &approval, TG_VALID_FROM).unwrap_or_else(|| {
        panic!("the approval assertion <{approval}> carries no urn:tg:validFrom")
    });
    assert_eq!(
        from.datatype().as_str(),
        XSD_DATETIME,
        "the approval interval is xsd:dateTime: {from}"
    );
    assert_eq!(
        from.value(),
        AT,
        "the approval interval starts at the transform's valid_from"
    );

    // Approval is never a field on the transform Activity.
    let activities = activity_subjects(&quads);
    assert!(
        !activities.is_empty(),
        "the transforms wrote Activities: {activities:?}"
    );
    for activity in &activities {
        for quad in &quads {
            if quad.graph_name == prov_graph() && subject_iri(quad) == Some(activity.as_str()) {
                assert_ne!(
                    quad.predicate.as_str(),
                    TG_APPROVES,
                    "approval is not a field on the transform Activity: {quad}"
                );
                assert!(
                    !quad.predicate.as_str().to_lowercase().contains("approv"),
                    "the Activity record carries no approval field: {quad}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Criterion 2: an unapproved assertion is stored and readable, and approval state is explicit.
// ---------------------------------------------------------------------------

#[test]
fn ac2_an_unapproved_assertion_is_stored_and_its_approval_state_is_explicit() {
    let (store, digest) = loaded_store();
    let config = approval_config(&digest);

    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t60-unapproved-story",
            head,
            json!([assertion(STORY_IRI, RDF_TYPE, STORY)]),
            json!([]),
            "fail",
        ),
    )];
    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(
        tool_envelope(&replies[0])["status"],
        "ok",
        "an unapproved assertion still commits"
    );

    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    let approved = assertion_for(&quads, STORY_IRI, RDF_TYPE, STORY);

    // Stored and readable.
    let story = query_story(&store, &config);
    assert_eq!(
        story["status"], "ok",
        "the unapproved assertion is readable: {story}"
    );
    assert!(
        facts_contain(&story, STORY_IRI),
        "the unapproved assertion appears in the read: {story}"
    );

    // "No approval" is explicit: the approval read has a distinct status from an approved one.
    let unapproved_read = query_approval(&store, &config);
    assert_eq!(
        unapproved_read["status"], "no_results",
        "an unapproved assertion reports no approval: {unapproved_read}"
    );

    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        2,
        "transform",
        approve_arguments("t60-mark-approved", head, &approved),
    )];
    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(
        tool_envelope(&replies[0])["status"],
        "ok",
        "the approval commits"
    );

    let approved_read = query_approval(&store, &config);
    assert_eq!(
        approved_read["status"], "ok",
        "an approved assertion reports its approval: {approved_read}"
    );
    assert!(
        facts_contain(&approved_read, &approved),
        "the approval read names the approved assertion IRI: {approved_read}"
    );
    assert_ne!(
        unapproved_read["status"], approved_read["status"],
        "\"no approval\" and \"approved\" are distinguishable states, not just silence"
    );
}

// ---------------------------------------------------------------------------
// Criterion 3: approval is reachable on a cited trace path, not merely stored.
// ---------------------------------------------------------------------------

#[test]
fn ac3_approval_is_reachable_on_a_cited_trace_path() {
    let (store, config, approved, _approval) = store_with_approval();

    let read = trace_to(&store, &config, &approved);
    assert_eq!(
        read["status"], "ok",
        "tracing into the approved assertion reaches its approval: {read}"
    );

    let path = path_entries(&read);
    assert!(
        path.iter()
            .any(|entry| entry.contains(TG_APPROVES) && entry.contains(&approved)),
        "the approval is on the trace path: {read}"
    );

    let citations = read["citations"]
        .as_array()
        .unwrap_or_else(|| panic!("trace carries citations: {read}"));
    assert!(
        !citations.is_empty(),
        "the approval edge is cited, not merely present: {read}"
    );
    assert_eq!(
        citations.len(),
        path.len(),
        "every trace path entry is cited: {read}"
    );
    let citation = &citations[0];
    assert_eq!(
        citation["assertor"], ACTOR,
        "the approval citation names the approving actor: {citation}"
    );
    assert_eq!(
        citation["validity"]["from"], AT,
        "the approval citation carries the dated interval: {citation}"
    );
}

// ---------------------------------------------------------------------------
// Criterion 4: retracting the approval keeps the approved assertion and flips the state.
// ---------------------------------------------------------------------------

#[test]
fn ac4_retracting_approval_keeps_the_approved_assertion_and_flips_its_state() {
    let (store, config, approved, approval) = store_with_approval();

    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t60-retract-approval",
            head,
            json!([]),
            json!([approval.clone()]),
            "fail",
        ),
    )];
    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(
        tool_envelope(&replies[0])["status"],
        "ok",
        "retracting the approval assertion is a legal transform: {replies:?}"
    );

    // The approved assertion is not deleted: its data quad and assertion record survive.
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    assert!(
        quads.contains(&write_data_quad(STORY_IRI, RDF_TYPE, STORY)),
        "retracting approval does not delete the approved data quad: {quads:?}"
    );
    assert!(
        object_of(&quads, &approval, RDF_OBJECT)
            == Some(&Term::NamedNode(
                NamedNode::new(&approved).expect("assertion IRI")
            )),
        "the approval assertion record survives its retraction: {quads:?}"
    );

    // The approved assertion stays readable.
    let story = query_story(&store, &config);
    assert_eq!(
        story["status"], "ok",
        "the approved assertion stays readable after approval is retracted: {story}"
    );
    assert!(
        facts_contain(&story, STORY_IRI),
        "the approved assertion still appears in the read: {story}"
    );

    // The approval state flips explicitly: from an approval fact to no approval.
    let after = query_approval(&store, &config);
    assert_eq!(
        after["status"], "no_results",
        "the retracted approval is no longer current: {after}"
    );
}

// ---------------------------------------------------------------------------
// Criterion 5: the stored predicates are exactly ADR-0005's IRIs.
// ---------------------------------------------------------------------------

#[test]
fn ac5_stored_approval_predicates_match_adr_0005_exactly() {
    let (store, _config, approved, approval) = store_with_approval();
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");

    let approval_quad = write_data_quad(ACTOR, TG_APPROVES, &approved);
    assert!(
        quads.contains(&approval_quad),
        "the stored approval data quad uses the exact predicate: {quads:?}"
    );

    assert_eq!(
        object_of(&quads, &approval, RDF_PREDICATE),
        Some(&Term::NamedNode(
            NamedNode::new(TG_APPROVES).expect("approval predicate IRI")
        )),
        "the reified approval predicate is exactly urn:tg:approves: {quads:?}"
    );
    assert_eq!(
        object_of(&quads, &approval, PROV_ATTRIBUTED_TO),
        Some(&Term::NamedNode(NamedNode::new(ACTOR).expect("actor IRI"))),
        "the actor predicate is exactly prov:wasAttributedTo: {quads:?}"
    );
}

// ---------------------------------------------------------------------------
// Criterion 6: the `approval` transform field is still refused with zero state (guard).
// ---------------------------------------------------------------------------

#[test]
fn ac6_a_transform_carrying_an_approval_field_is_refused_with_zero_state() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");
    let before = store.snapshot().expect("snapshot").quads().expect("quads");

    let mut arguments = transform_arguments(
        "t60-approval-field",
        head,
        json!([assertion(STORY_IRI, RDF_TYPE, STORY)]),
        json!([]),
        "fail",
    );
    arguments["approval"] = json!({"actor": ACTOR, "at": AT});

    let frames = [tools_call(1, "transform", arguments)];
    let replies = serve_frames(&store, &config, &frames);
    let refused = tool_envelope(&replies[0]);
    assert_eq!(
        refused["status"], "refused",
        "a transform carrying an approval field is refused, not committed: {refused}"
    );

    assert_eq!(
        store.commit_version().expect("head version"),
        head,
        "a refused approval-field transform leaves no commit"
    );
    let after = store.snapshot().expect("snapshot").quads().expect("quads");
    assert_eq!(
        after, before,
        "a refused approval-field transform leaves zero state"
    );
}
