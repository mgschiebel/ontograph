// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `transform` tool (ticket #53): the opt-in write over the #43 primitive.
//!
//! What these tests lock down, and nothing more:
//! - a transform carrying an actor, validity and assertions commits as one atomic version and its
//!   assertions are readable afterwards through `query`;
//! - an assertion's object is an IRI string (the existing form) or a literal
//!   `{"literal": "...", "datatype"?: "<iri>", "language"?: "<tag>"}`; a typed literal commits
//!   atomically and is readable back through `query` with its value and datatype preserved;
//! - a replayed idempotency id and a stale `expected_head` are refused as results only — a
//!   `-32603` is a fault, not a rejection — with no partial state and the frame loop still
//!   serving;
//! - write mode is off by default, reported as `disabled` in `server/discover`, and `transform` is
//!   refused while it is off;
//! - the validation hook rejects a violating transform under a `fail` policy with zero state;
//! - a genuine store fault during validation is a `-32603` protocol error, never a refusal
//!   result, and never commits unvalidated (#70);
//! - approval is not a transform field, is never written onto the transform record, and is asserted
//!   separately.
//!
//! The seam is `tools/call` over the existing newline JSON-RPC transport
//! (`ontograph::transport::serve`), exactly as `tests/tool_dispatch.rs` and
//! `tests/tool_refusals.rs` drive it. The result carries the §3.3 envelope plus MCP's
//! `content`/`structuredContent` carrier, pinned by `tests/mcp_carrier.rs` (#84); the helper's
//! older direct and text-block shapes remain for historical tolerance.
//!
//! **Tool arguments are not settled by #53.** These tests fix the shape the primitive implies
//! (`src/transform.rs`'s `Transform`): `actor`, `client_id`, `expected_head`, `policy`, `at`,
//! `valid_from`, `valid_to`, `assert`, `retract`, `reinstate`. An assertion is
//! `{subject, predicate, object, graph?}`. `object` is an IRI string, or (for a literal, #71) an
//! object `{"literal": "...", "datatype"?: "<iri>", "language"?: "<tag>"}`. The implementation may
//! keep these names; this file is the contract the builder makes pass.
//!
//! Approval's IRI and shape are `UNRESOLVED` (#32). The separate-approval half of the criterion
//! therefore uses a test-local placeholder predicate and only asserts separation, never the
//! service vocabulary.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::pack::load_pack;
use ontograph::store::{Commit, MemoryStore, Snapshot, Store, StoreError, TransformRequest};
use ontograph::transport;
use oxrdf::NamedOrBlankNode;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const FX: &str = "https://graph-rag.example/t37/pack#";
const STORY: &str = "https://graph-rag.example/t37/pack#Story";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_GRAPH: &str = "urn:graph:provenance";
const ACTOR: &str = "urn:actor:alice";
const AT: &str = "2026-12-13T10:00:00.000Z";
const UNDECLARED_PREDICATE: &str = "https://graph-rag.example/t37/pack#ghostPredicate";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
/// Placeholder only: #32 owns the service approval shape.
const APPROVAL_PREDICATE: &str = "urn:ex:approvedBy";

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

/// Writes every frame to one stdio stream and returns the reply frames in order. `serve` runs
/// in-process and returns when the input closes, so a dropped frame or a panic shows up here.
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
/// a serialized text block — the three shapes the #15 client accepted (#51 pins the same choice).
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

/// A duplicate id or a stale CAS is an agent-correctable refusal result (#70), never a `-32603`
/// fault: the store's rejection is a decision about the request, not a server failure. A reply
/// carrying an error frame fails here through [`tool_envelope`].
fn assert_rejected(reply: &Value, what: &str) {
    let envelope = tool_envelope(reply);
    assert_eq!(
        envelope["status"], "refused",
        "{what}: expected a refusal result: {envelope}"
    );
}

/// A refusal the agent can correct (§3.4) is a tool result with `status: refused`, not a protocol
/// error. This is the settled refusal layer (#65, #70).
fn assert_refused(reply: &Value, what: &str) -> Value {
    let envelope = tool_envelope(reply);
    assert_eq!(
        envelope["status"], "refused",
        "{what}: expected a refusal result: {envelope}"
    );
    envelope
}

// ---------------------------------------------------------------------------
// Store state: zero partial state is observed at the store, not guessed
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

fn prov_graph() -> GraphName {
    GraphName::NamedNode(NamedNode::new(PROV_GRAPH).expect("provenance graph IRI"))
}

fn subject_iri(quad: &Quad) -> Option<&str> {
    match &quad.subject {
        NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        NamedOrBlankNode::BlankNode(_) => None,
    }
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

// ---------------------------------------------------------------------------
// Transform arguments: the shape the primitive implies (see the file header)
// ---------------------------------------------------------------------------

/// One assertion's data quad. IRI terms only; the test scenarios need nothing else.
fn assertion(subject: &str, predicate: &str, object: &str) -> Value {
    json!({
        "subject": subject,
        "predicate": predicate,
        "object": object,
    })
}

/// One assertion whose object is a typed literal (#71 item 4). The IRI form above is unchanged;
/// a literal object is the nested `{"literal", "datatype"}` shape the file header documents.
fn literal_assertion(subject: &str, predicate: &str, value: &str, datatype: &str) -> Value {
    json!({
        "subject": subject,
        "predicate": predicate,
        "object": {"literal": value, "datatype": datatype},
    })
}

fn transform_arguments(client_id: &str, expected_head: u64, assert: Value) -> Value {
    json!({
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
    })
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
// Criterion 1: a transform commits atomically, and the assertion is readable through query.
// ---------------------------------------------------------------------------

#[test]
fn ac1_transform_commits_atomically_and_the_assertion_is_queryable() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");
    let before = state(&store);
    let story = "urn:ex:t53-story";

    let sparql = format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}");
    let frames = [
        tools_call(
            1,
            "transform",
            transform_arguments("t53-ac1", head, json!([assertion(story, RDF_TYPE, STORY)])),
        ),
        tools_call(2, "query", json!({"sparql": sparql})),
    ];

    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(replies.len(), 2, "one reply per request: {replies:?}");

    let transform = tool_envelope(&replies[0]);
    assert_eq!(
        transform["status"], "ok",
        "the transform with actor and validity commits: {transform}"
    );

    // "Atomically": one commit allocates the next version, and the data quad is physically there.
    let after = state(&store);
    assert_eq!(
        after.head,
        before.head + 1,
        "a transform is one atomic commit, not a data write plus a record write: {after:?}"
    );
    assert!(
        after.quads.contains(&data_quad(story, RDF_TYPE, STORY)),
        "the asserted data quad is stored: {after:?}"
    );
    assert_eq!(
        activity_subjects(&after.quads).len(),
        activity_subjects(&before.quads).len() + 1,
        "the transform record lands in the same commit as the data: {after:?}"
    );

    let query = tool_envelope(&replies[1]);
    assert_eq!(
        query["status"], "ok",
        "the transformed assertion is readable through query: {query}"
    );
    assert!(
        query["facts"].as_array().is_some_and(|facts| facts
            .iter()
            .filter_map(|fact| fact["text"].as_str())
            .any(|text| text.contains(story))),
        "the new assertion appears in the query facts: {query}"
    );
}

// ---------------------------------------------------------------------------
// Criterion 7 (#71 item 4): a literal-valued assertion commits atomically and reads back through
// query with its value and datatype preserved.
// ---------------------------------------------------------------------------

#[test]
fn a_literal_valued_assertion_commits_atomically_and_keeps_its_datatype() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");
    let before = state(&store);
    let subject = "urn:ex:t71-literal-story";
    // A builtin predicate declares no range in the pack, so a literal is legal here; the class
    // ranges on fx:satisfies are refused by the range check instead.
    let label = RDFS_LABEL;
    let value = "42";

    let sparql = format!("SELECT ?o WHERE {{ <{subject}> <{label}> ?o }}");
    let frames = [
        tools_call(
            1,
            "transform",
            transform_arguments(
                "t71-literal",
                head,
                json!([literal_assertion(subject, label, value, XSD_INTEGER)]),
            ),
        ),
        tools_call(2, "query", json!({"sparql": sparql})),
    ];

    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(replies.len(), 2, "one reply per request: {replies:?}");

    let transform = tool_envelope(&replies[0]);
    assert_eq!(
        transform["status"], "ok",
        "a typed-literal object is a legal assertion: {transform}"
    );

    // "Atomically": a literal-valued transform is still one commit with one activity record.
    let after = state(&store);
    assert_eq!(
        after.head,
        before.head + 1,
        "a literal transform is one atomic commit: {after:?}"
    );
    assert_eq!(
        activity_subjects(&after.quads).len(),
        activity_subjects(&before.quads).len() + 1,
        "the transform record lands with the literal data: {after:?}"
    );

    let query = tool_envelope(&replies[1]);
    assert_eq!(
        query["status"], "ok",
        "the literal-valued assertion is readable through query: {query}"
    );
    let facts = query["facts"].to_string();
    assert!(
        facts.contains(value),
        "the literal's value survives the read: {query}"
    );
    assert!(
        facts.contains(XSD_INTEGER),
        "the literal's datatype survives the read, not flattened to a plain string: {query}"
    );
}

// ---------------------------------------------------------------------------
// Criterion 2: a replayed idempotency id rejects cleanly with zero partial state.
//
// The client-supplied idempotency key is the transform id (`client_id`); assertion IRIs are
// minted server-side and cannot be replayed (spec §4.1; src/transform.rs).
// ---------------------------------------------------------------------------

#[test]
fn ac2_duplicate_transform_id_is_rejected_cleanly_with_zero_partial_state() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");

    let first = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t53-duplicate",
            head,
            json!([assertion("urn:ex:t53-dup-a", RDF_TYPE, STORY)]),
        ),
    )];
    let first_replies = serve_frames(&store, &config, &first);
    assert_eq!(
        tool_envelope(&first_replies[0])["status"],
        "ok",
        "the first transform commits"
    );
    let baseline = state(&store);

    // Same id again, on the new head. The store's unique check is in the same transaction.
    let replay = [
        tools_call(
            1,
            "transform",
            transform_arguments(
                "t53-duplicate",
                baseline.head,
                json!([assertion("urn:ex:t53-dup-b", RDF_TYPE, STORY)]),
            ),
        ),
        request(2, "server/discover", json!({})),
    ];
    let replies = serve_frames(&store, &config, &replay);
    assert_eq!(replies.len(), 2, "one reply per request: {replies:?}");

    assert_rejected(&replies[0], "a duplicate transform id");
    assert_eq!(
        state(&store),
        baseline,
        "the replay leaves zero partial state: no quad, no activity, no version bump"
    );
    assert_eq!(
        replies[1]["id"], 2,
        "the stream keeps serving after the rejection"
    );
    assert!(
        replies[1].get("result").is_some(),
        "discover still answers after a rejected transform: {}",
        replies[1]
    );
}

// ---------------------------------------------------------------------------
// Criterion 3: a stale compare-and-swap rejects cleanly with zero partial state.
//
// The primitive's actual conflict condition (src/transform.rs): `expected_head` must equal the
// store head inside `commit_transform`; a transform built on an old head gets `StoreError::Stale`.
// ---------------------------------------------------------------------------

#[test]
fn ac3_stale_expected_head_is_rejected_cleanly_with_zero_partial_state() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");

    let first = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t53-cas-first",
            head,
            json!([assertion("urn:ex:t53-cas-a", RDF_TYPE, STORY)]),
        ),
    )];
    let first_replies = serve_frames(&store, &config, &first);
    assert_eq!(
        tool_envelope(&first_replies[0])["status"],
        "ok",
        "the first transform wins the base"
    );
    let baseline = state(&store);
    assert_eq!(baseline.head, head + 1, "the head moved");

    // Build on the old head: the CAS must lose and write nothing.
    let stale = [
        tools_call(
            1,
            "transform",
            transform_arguments(
                "t53-cas-stale",
                head,
                json!([assertion("urn:ex:t53-cas-b", RDF_TYPE, STORY)]),
            ),
        ),
        request(2, "server/discover", json!({})),
    ];
    let replies = serve_frames(&store, &config, &stale);
    assert_eq!(replies.len(), 2, "one reply per request: {replies:?}");

    assert_rejected(&replies[0], "a stale expected_head");
    assert_eq!(
        state(&store),
        baseline,
        "the stale transform leaves zero partial state: no quad, no activity, no version bump"
    );
    assert_eq!(
        replies[1]["id"], 2,
        "the stream keeps serving after the conflict"
    );
    assert!(
        replies[1].get("result").is_some(),
        "discover still answers after a rejected transform: {}",
        replies[1]
    );
}

// ---------------------------------------------------------------------------
// Criterion 4: writes default off, are reported in `server/discover`, and transform is refused.
// ---------------------------------------------------------------------------

#[test]
fn ac4_writes_are_disabled_by_default_and_transform_is_refused_with_zero_state() {
    let (store, digest) = loaded_store();
    // The default deployment: no write opt-in.
    let config = discover_config(&digest, WritePolicy::Disabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");
    let baseline = state(&store);

    let frames = [
        request(1, "server/discover", json!({})),
        tools_call(
            2,
            "transform",
            transform_arguments(
                "t53-disabled",
                head,
                json!([assertion("urn:ex:t53-disabled-story", RDF_TYPE, STORY)]),
            ),
        ),
    ];

    let replies = serve_frames(&store, &config, &frames);
    assert_eq!(replies.len(), 2, "one reply per request: {replies:?}");

    let discover = rpc_result(&replies[0]);
    let manifest = &discover["_meta"]["ontograph/manifest"];
    assert_eq!(
        manifest["policies"]["writes"], "disabled",
        "write mode is reported as disabled in server/discover: {discover}"
    );
    assert_eq!(
        manifest["capabilities"]["transform"],
        json!(false),
        "the transform capability is not advertised while writes are off: {discover}"
    );

    assert_refused(&replies[1], "transform while writes are disabled");
    assert_eq!(
        state(&store),
        baseline,
        "a refused disabled-mode transform leaves zero state"
    );
}

// ---------------------------------------------------------------------------
// Criterion 5: the validation hook is wired; a `fail` policy rejects with zero state.
//
// The hook sees the transform before the store. A strict install refuses an undeclared predicate
// (spec §4.4); the transform names `policy: "fail"`, so the rejection is the fail policy's.
// ---------------------------------------------------------------------------

#[test]
fn ac5_fail_policy_rejects_a_violating_transform_with_zero_state() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");

    // Control: the same hook and policy allow a declared assertion, so the refusal below is about
    // the violation, not about the hook rejecting every transform.
    let control = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t53-fail-control",
            head,
            json!([assertion("urn:ex:t53-control", RDF_TYPE, STORY)]),
        ),
    )];
    let control_replies = serve_frames(&store, &config, &control);
    assert_eq!(
        tool_envelope(&control_replies[0])["status"],
        "ok",
        "a declared assertion commits under the fail policy"
    );
    let baseline = state(&store);

    // Violation: a predicate the pack does not declare, under strict mode and `policy: "fail"`.
    let violating = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t53-fail-violation",
            baseline.head,
            json!([assertion(
                "urn:ex:t53-violation",
                UNDECLARED_PREDICATE,
                "urn:ex:anything",
            )]),
        ),
    )];
    let replies = serve_frames(&store, &config, &violating);

    assert_refused(&replies[0], "a fail-policy validation violation");
    assert_eq!(
        state(&store),
        baseline,
        "the rejected transform leaves zero state: no quad, no activity, no version bump"
    );
}

// ---------------------------------------------------------------------------
// Criterion 5b: a declared range is enforced at write time, not only at read time (#101 W2).
// ---------------------------------------------------------------------------

#[test]
fn a_declared_class_range_refuses_a_literal_object_with_zero_state() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");
    let satisfies = format!("{FX}satisfies");
    let requirement = format!("{FX}Requirement");

    // Control: fx:satisfies declares rdfs:range fx:Requirement, so a resource object commits.
    let control = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t101-range-control",
            head,
            json!([assertion("urn:ex:s101-control", &satisfies, &requirement)]),
        ),
    )];
    let control_replies = serve_frames(&store, &config, &control);
    assert_eq!(
        tool_envelope(&control_replies[0])["status"],
        "ok",
        "a resource object satisfies the declared class range"
    );
    let baseline = state(&store);

    // Violation: the predicate is declared, so the only violation is the object's kind.
    let violating = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t101-range-violation",
            baseline.head,
            json!([literal_assertion(
                "urn:ex:s101-violation",
                &satisfies,
                "not a resource",
                "http://www.w3.org/2001/XMLSchema#string",
            )]),
        ),
    )];
    let replies = serve_frames(&store, &config, &violating);

    let envelope = assert_refused(&replies[0], "a literal under a declared class range");
    let note = envelope["completeness"]["note"]
        .as_str()
        .unwrap_or_else(|| panic!("a refusal carries its hint: {envelope}"));
    assert!(
        note.contains(&satisfies),
        "the refusal names the offending predicate {satisfies}: {note}"
    );
    assert_eq!(
        state(&store),
        baseline,
        "the range refusal leaves zero state: no quad, no activity, no version bump"
    );
}

// ---------------------------------------------------------------------------
// Criterion 5c: a batch is all-or-nothing. One bad triple in a delta of many applies zero times
// (#101 W3), so a story half-written is impossible.
// ---------------------------------------------------------------------------

#[test]
fn a_batch_with_one_bad_triple_commits_nothing() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");
    let before = state(&store);
    let satisfies = format!("{FX}satisfies");
    let requirement = format!("{FX}Requirement");

    // A plausible delta: two good assertions and one that uses a predicate the pack does not
    // declare, all under one transform.
    let frames = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t101-atomic-batch",
            head,
            json!([
                assertion("urn:ex:t101-story-a", RDF_TYPE, STORY),
                assertion("urn:ex:t101-story-b", RDF_TYPE, STORY),
                assertion("urn:ex:t101-story-a", &satisfies, &requirement),
                assertion("urn:ex:t101-story-a", UNDECLARED_PREDICATE, &requirement),
            ]),
        ),
    )];
    let replies = serve_frames(&store, &config, &frames);

    assert_refused(&replies[0], "a batch containing one undeclared predicate");
    assert_eq!(
        state(&store),
        before,
        "not one of the four triples landed: no quad, no activity, no version bump"
    );
}

// ---------------------------------------------------------------------------
// Criterion 6: approval is not a transform field, is absent from the record, and is a separate
// assertion.
// ---------------------------------------------------------------------------

#[test]
fn ac6_approval_is_not_a_transform_field_and_is_asserted_separately() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let clean_story = "urn:ex:t53-approved-story";

    // A transform that names approval as a field is refused, and leaves zero state.
    let head = store.commit_version().expect("head version");
    let baseline = state(&store);
    let mut with_approval = transform_arguments(
        "t53-approval-field",
        head,
        json!([assertion(clean_story, RDF_TYPE, STORY)]),
    );
    with_approval["approval"] = json!({"actor": "urn:actor:carol", "at": AT});
    let frames = [tools_call(1, "transform", with_approval)];
    let replies = serve_frames(&store, &config, &frames);

    let refused = assert_refused(&replies[0], "a transform naming an approval field");
    assert!(
        refused.get("approval").is_none(),
        "the transform result does not echo an approval field: {refused}"
    );
    assert_eq!(
        state(&store),
        baseline,
        "a transform naming approval leaves zero state"
    );

    // The same transform without the approval field commits. Its activity record carries no
    // approval predicate: approval is not part of the transform record.
    let before = state(&store);
    let frames = [tools_call(
        1,
        "transform",
        transform_arguments(
            "t53-approval-clean",
            before.head,
            json!([assertion(clean_story, RDF_TYPE, STORY)]),
        ),
    )];
    let replies = serve_frames(&store, &config, &frames);
    let clean = tool_envelope(&replies[0]);
    assert_eq!(
        clean["status"], "ok",
        "a transform without an approval field commits: {clean}"
    );
    assert!(
        clean.get("approval").is_none(),
        "the transform result carries no approval field: {clean}"
    );

    let after = state(&store);
    let old_activities = activity_subjects(&before.quads);
    let new_activities: Vec<String> = activity_subjects(&after.quads)
        .into_iter()
        .filter(|activity| !old_activities.contains(activity))
        .collect();
    assert_eq!(
        new_activities.len(),
        1,
        "the transform writes exactly one activity record: {new_activities:?}"
    );
    for activity in &new_activities {
        for quad in &after.quads {
            if quad.graph_name == prov_graph() && subject_iri(quad) == Some(activity.as_str()) {
                let predicate = quad.predicate.as_str().to_lowercase();
                assert!(
                    !predicate.contains("approval") && !predicate.contains("approved"),
                    "the transform record carries no approval predicate: {quad}"
                );
            }
        }
    }

    // Approval is written as its own dated assertion, not as a transform field. The predicate is a
    // test placeholder because #32 owns the approval shape; lenient mode accepts the undeclared
    // term-and-flags it, so this test pins the separation only.
    let lenient = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Lenient);
    let head = store.commit_version().expect("head version");
    let approval_subject = "urn:ex:t53-approval";
    let sparql = format!("SELECT ?s WHERE {{ ?s <{APPROVAL_PREDICATE}> <urn:actor:carol> }}");
    let mut approval = transform_arguments(
        "t53-approval-assertion",
        head,
        json!([assertion(
            approval_subject,
            APPROVAL_PREDICATE,
            "urn:actor:carol"
        )]),
    );
    // The undeclared placeholder is accepted-and-flagged, not rejected: warn commits the assertion.
    approval["policy"] = json!("warn");
    let frames = [
        tools_call(1, "transform", approval),
        tools_call(2, "query", json!({"sparql": sparql})),
    ];
    let replies = serve_frames(&store, &lenient, &frames);
    assert_eq!(
        tool_envelope(&replies[0])["status"],
        "ok",
        "approval is asserted as a separate transform"
    );
    let query = tool_envelope(&replies[1]);
    assert_eq!(
        query["status"], "ok",
        "the separate approval assertion is readable: {query}"
    );
    assert!(
        query["facts"].as_array().is_some_and(|facts| facts
            .iter()
            .filter_map(|fact| fact["text"].as_str())
            .any(|text| text.contains(approval_subject))),
        "the approval is a separate assertion in the graph: {query}"
    );
}

// ---------------------------------------------------------------------------
// Review finding 1: the `policy` argument is free-form; a value the service does not implement
// must be refused with zero state, never coerced to `warn`. `quarantine` is implemented as of
// #54 and is exercised below; `warn` still commits and records its violation (§4.4, #30).
//
// The violating transform is deliberate: it is the case where coercion to `warn` would commit, so
// a clean transform would not pin the `else` branch at all.
// ---------------------------------------------------------------------------

const TG_VIOLATION: &str = "urn:tg:violation";

/// A transform whose undeclared predicate is a policy violation under a strict install, carrying
/// the named `policy` value. Only the policy under test varies between the cases below.
fn policy_arguments(client_id: &str, head: u64, policy: &str) -> Value {
    let mut arguments = transform_arguments(
        client_id,
        head,
        json!([assertion(
            "urn:ex:t53-policy",
            UNDECLARED_PREDICATE,
            "urn:ex:anything",
        )]),
    );
    arguments["policy"] = json!(policy);
    arguments
}

#[test]
fn an_unsupported_policy_value_is_refused_with_zero_state() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");
    let baseline = state(&store);

    let frames = [tools_call(
        1,
        "transform",
        policy_arguments("t53-policy-unknown", head, "ignore"),
    )];
    let replies = serve_frames(&store, &config, &frames);

    assert_refused(
        &replies[0],
        "policy: \"ignore\" is not implemented and must not be coerced to warn",
    );
    assert_eq!(
        state(&store),
        baseline,
        "an unsupported policy value commits nothing: no head bump, no quad, no activity"
    );
}

#[test]
fn a_misspelled_policy_value_is_refused_with_zero_state() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let head = store.commit_version().expect("head version");
    let baseline = state(&store);

    let frames = [tools_call(
        1,
        "transform",
        policy_arguments("t53-policy-misspelled", head, "fial"),
    )];
    let replies = serve_frames(&store, &config, &frames);

    assert_refused(
        &replies[0],
        "policy: \"fial\" is a misspelling and must not be coerced to warn",
    );
    assert_eq!(
        state(&store),
        baseline,
        "a misspelled policy value commits nothing: no head bump, no quad, no activity"
    );
}

#[test]
fn warn_policy_commits_a_violating_transform_and_records_the_violation() {
    let (store, digest) = loaded_store();
    let config = config_with_policy(&digest, ViolationPolicy::Warn);
    let head = store.commit_version().expect("head version");
    let before = state(&store);

    let frames = [tools_call(
        1,
        "transform",
        policy_arguments("t53-policy-warn", head, "warn"),
    )];
    let replies = serve_frames(&store, &config, &frames);

    let result = tool_envelope(&replies[0]);
    assert_eq!(
        result["status"], "ok",
        "the settled warn policy commits a violating transform: {result}"
    );

    let after = state(&store);
    assert_eq!(
        after.head,
        before.head + 1,
        "warn is one commit with zero partial state: {after:?}"
    );
    let old_activities = activity_subjects(&before.quads);
    let new_activities: Vec<String> = activity_subjects(&after.quads)
        .into_iter()
        .filter(|activity| !old_activities.contains(activity))
        .collect();
    assert_eq!(
        new_activities.len(),
        1,
        "warn writes exactly one activity record: {new_activities:?}"
    );
    // #30's violation record (service vocabulary, ADR-0005 item 6): the violation is a provenance
    // quad on the committing activity.
    assert!(
        after.quads.iter().any(|quad| {
            quad.graph_name == prov_graph()
                && subject_iri(quad) == Some(new_activities[0].as_str())
                && quad.predicate.as_str() == TG_VIOLATION
        }),
        "warn commits and records the violation on its activity: {new_activities:?}"
    );
}

// ---------------------------------------------------------------------------
// Review finding 2: the validation hook swallows a store fault while reading declarations and
// answers `Allow` (src/policy.rs:60-62), so `strict` + `policy: "fail"` can commit unvalidated.
//
// The store below is the adversarial shape that exposes the swallow: `commit_transform` succeeds
// (so an `Allow` really commits), while `snapshot` — the hook's read path — faults. `commits`
// counts `commit_transform` calls and is the zero-state witness; head bump and effects in a real
// backend are allocated by that call, so no call means no commit. The fault is genuine, so the
// wire answer is `-32603`, never a refusal result (#70).
// ---------------------------------------------------------------------------

struct UnreadableDeclarationsStore {
    commits: AtomicUsize,
}

impl Store for UnreadableDeclarationsStore {
    fn open(_: &Path) -> Result<Self, StoreError> {
        Ok(Self {
            commits: AtomicUsize::new(0),
        })
    }

    fn commit_version(&self) -> Result<u64, StoreError> {
        Ok(0)
    }

    fn commit_transform(&self, _: &TransformRequest<'_>) -> Result<Commit, StoreError> {
        self.commits.fetch_add(1, Ordering::SeqCst);
        Ok(Commit { version: 1 })
    }

    fn snapshot(&self) -> Result<Snapshot, StoreError> {
        Err(StoreError::Backend(
            "declarations are unreadable in this test store".to_owned(),
        ))
    }
}

/// A genuine store fault is a `-32603` protocol error, never a `status: refused` result (#70):
/// the caller cannot correct it, so it must not be presented as a decision about the request.
fn assert_internal_fault(reply: &Value, what: &str) {
    let error = reply
        .get("error")
        .unwrap_or_else(|| panic!("{what}: expected a -32603 fault, got: {reply}"));
    assert!(
        reply.get("result").is_none(),
        "{what}: an error frame carries no result: {reply}"
    );
    assert_eq!(
        error["code"].as_i64(),
        Some(-32603),
        "{what}: a genuine store fault is the internal-error code, not another error: {error}"
    );
}

#[test]
fn a_store_fault_during_validation_never_commits_unvalidated() {
    let store = UnreadableDeclarationsStore::open(Path::new("memory")).expect("in-memory store");
    let config = discover_config("fault", WritePolicy::Enabled, PolicyMode::Strict);

    // A declared assertion under `policy: "fail"`: if the declarations were readable, the hook
    // would allow it. The fault is the only reason it must not commit.
    let mut arguments = transform_arguments(
        "t53-fault-validation",
        0,
        json!([assertion("urn:ex:t53-fault-story", RDF_TYPE, STORY)]),
    );
    arguments["policy"] = json!("fail");
    let frames = [tools_call(1, "transform", arguments)];

    let mut input = String::new();
    for frame in &frames {
        input.push_str(&frame.to_string());
        input.push('\n');
    }
    let mut output = Vec::new();
    transport::serve(&store, &config, input.as_bytes(), &mut output)
        .expect("the transport answers every frame it is given");
    let replies: Vec<Value> = String::from_utf8(output)
        .expect("replies are UTF-8 JSON-RPC frames")
        .lines()
        .map(|line| serde_json::from_str(line).expect("reply is one JSON frame"))
        .collect();

    assert_eq!(replies.len(), 1, "one reply per request: {replies:?}");
    assert_internal_fault(
        &replies[0],
        "a store fault while reading declarations is a -32603 fault, not a refusal",
    );
    assert_eq!(
        store.commits.load(Ordering::SeqCst),
        0,
        "an unreadable validation input never reaches commit_transform: no head bump, no effects"
    );
}

// ---------------------------------------------------------------------------
// #54: fail | warn | quarantine over SHACL violations, bounded by the installation policy.
// ---------------------------------------------------------------------------

const SHAPES_GRAPH: &str = "urn:graph:shapes";
const QUARANTINE_GRAPH: &str = "urn:graph:quarantine";
const SH: &str = "http://www.w3.org/ns/shacl#";
const BATCH_SUBJECT: &str = "https://graph-rag.example/t37/pack#requirement-1";
const BATCH_PREDICATE: &str = "https://graph-rag.example/t37/pack#satisfies";
const BATCH_OBJECT: &str = "https://graph-rag.example/t37/pack#story-1";

/// fx:StoryShape requires fx:verifies; the fixture's story-1 does not have it, so the current
/// data violates the shape before any transform.
fn add_story_shape(store: &MemoryStore) {
    let graph = GraphName::NamedNode(NamedNode::new(SHAPES_GRAPH).expect("graph IRI"));
    let sh = |name: &str| NamedNode::new(format!("{SH}{name}")).expect("SHACL IRI");
    let shape = NamedNode::new(format!("{FX}StoryShape")).expect("shape IRI");
    let property = oxrdf::BlankNode::default();
    let quads = [
        Quad::new(
            shape.clone(),
            sh("targetClass"),
            Term::NamedNode(NamedNode::new(STORY).expect("class IRI")),
            graph.clone(),
        ),
        Quad::new(
            shape,
            sh("property"),
            Term::BlankNode(property.clone()),
            graph.clone(),
        ),
        Quad::new(
            NamedOrBlankNode::BlankNode(property.clone()),
            sh("path"),
            Term::NamedNode(NamedNode::new(format!("{FX}verifies")).expect("path IRI")),
            graph.clone(),
        ),
        Quad::new(
            NamedOrBlankNode::BlankNode(property),
            sh("minCount"),
            Term::Literal(Literal::new_typed_literal(
                "1",
                NamedNode::new("http://www.w3.org/2001/XMLSchema#integer").expect("integer"),
            )),
            graph,
        ),
    ];
    let head = store.commit_version().expect("head");
    store
        .commit_transform(&TransformRequest {
            add: &quads,
            retract: &[],
            expected_head: Some(head),
            transform_id: "test-shapes",
        })
        .expect("shapes commit");
}

fn config_with_policy(digest: &str, policy: ViolationPolicy) -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        violation_policy: policy,
        ..discover_config(digest, WritePolicy::Enabled, PolicyMode::Strict)
    }
}

fn declared_batch(client_id: &str, head: u64, policy: &str) -> Value {
    let mut arguments = transform_arguments(
        client_id,
        head,
        json!([assertion(BATCH_SUBJECT, BATCH_PREDICATE, BATCH_OBJECT)]),
    );
    arguments["policy"] = json!(policy);
    arguments
}

fn has_data_quad(quads: &[Quad]) -> bool {
    quads.iter().any(|quad| {
        quad.graph_name == GraphName::DefaultGraph
            && subject_iri(quad) == Some(BATCH_SUBJECT)
            && quad.predicate.as_str() == BATCH_PREDICATE
    })
}

fn has_quarantine_quad(quads: &[Quad]) -> bool {
    quads.iter().any(|quad| {
        quad.graph_name
            == GraphName::NamedNode(NamedNode::new(QUARANTINE_GRAPH).expect("quarantine IRI"))
            && subject_iri(quad) == Some(BATCH_SUBJECT)
            && quad.predicate.as_str() == BATCH_PREDICATE
    })
}

fn has_violation_record(quads: &[Quad]) -> bool {
    quads.iter().any(|quad| {
        quad.graph_name == prov_graph()
            && quad.predicate.as_str() == TG_VIOLATION
            && matches!(quad.object, Term::BlankNode(_))
    })
}

fn recorded_policy(quads: &[Quad], activity: &str) -> Option<String> {
    quads.iter().find_map(|quad| {
        (subject_iri(quad) == Some(activity) && quad.predicate.as_str() == "urn:tg:policy")
            .then(|| match &quad.object {
                Term::Literal(literal) => Some(literal.value().to_owned()),
                _ => None,
            })
            .flatten()
    })
}

#[test]
fn fail_policy_rejects_shape_violations_with_zero_state() {
    let (store, digest) = loaded_store();
    add_story_shape(&store);
    let config = config_with_policy(&digest, ViolationPolicy::Fail);
    let baseline = state(&store);
    let head = store.commit_version().expect("head");

    let replies = serve_frames(
        &store,
        &config,
        &[tools_call(
            1,
            "transform",
            declared_batch("t54-fail", head, "fail"),
        )],
    );
    assert_refused(&replies[0], "a shape violation under fail");
    assert_eq!(state(&store), baseline, "fail commits nothing");
}

#[test]
fn warn_policy_commits_shape_violations_and_records_them() {
    let (store, digest) = loaded_store();
    add_story_shape(&store);
    let config = config_with_policy(&digest, ViolationPolicy::Warn);
    let head = store.commit_version().expect("head");

    let replies = serve_frames(
        &store,
        &config,
        &[tools_call(
            1,
            "transform",
            declared_batch("t54-warn", head, "warn"),
        )],
    );
    assert_eq!(tool_envelope(&replies[0])["status"], "ok");
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    assert!(has_data_quad(&quads), "warn commits the batch");
    assert!(
        has_violation_record(&quads),
        "warn records the violation in provenance"
    );
}

#[test]
fn quarantine_policy_keeps_the_batch_out_of_target_graphs() {
    let (store, digest) = loaded_store();
    add_story_shape(&store);
    let config = config_with_policy(&digest, ViolationPolicy::Quarantine);
    let head = store.commit_version().expect("head");
    let before = state(&store);

    let replies = serve_frames(
        &store,
        &config,
        &[
            tools_call(
                1,
                "transform",
                declared_batch("t54-quarantine", head, "quarantine"),
            ),
            tools_call(
                2,
                "query",
                json!({"sparql": format!(
                    "SELECT ?o WHERE {{ <{BATCH_SUBJECT}> <{BATCH_PREDICATE}> ?o }}"
                )}),
            ),
        ],
    );
    assert_eq!(tool_envelope(&replies[0])["status"], "ok");
    let query = tool_envelope(&replies[1]);
    assert_eq!(
        query["status"], "no_results",
        "quarantine is never part of a default read: {query}"
    );
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    assert!(
        !has_data_quad(&quads),
        "quarantine commits zero target-graph quads"
    );
    assert!(
        has_quarantine_quad(&quads),
        "the rejected batch is kept in urn:graph:quarantine"
    );
    assert!(
        has_violation_record(&quads),
        "quarantine records its violations"
    );
    let activity = activity_subjects(&quads)
        .into_iter()
        .find(|activity| recorded_policy(&quads, activity).as_deref() == Some("quarantine"))
        .expect("the quarantine activity records the effective policy");
    assert_eq!(
        recorded_policy(&quads, &activity).as_deref(),
        Some("quarantine")
    );
    assert_ne!(
        state(&store).head,
        before.head,
        "the quarantine write is a committed version"
    );
}

#[test]
fn the_installation_policy_is_the_floor_not_the_ceiling() {
    let (store, digest) = loaded_store();
    add_story_shape(&store);
    let config = config_with_policy(&digest, ViolationPolicy::Fail);
    let baseline = state(&store);
    let head = store.commit_version().expect("head");

    let replies = serve_frames(
        &store,
        &config,
        &[tools_call(
            1,
            "transform",
            declared_batch("t54-floor", head, "warn"),
        )],
    );
    assert_refused(
        &replies[0],
        "a fail installation cannot be relaxed by a warn request",
    );
    assert_eq!(state(&store), baseline, "the floor rejects with zero state");
}

#[test]
fn discover_reports_the_installation_violation_policy() {
    let (store, digest) = loaded_store();
    let config = config_with_policy(&digest, ViolationPolicy::Quarantine);
    let result = ontograph::discover::discover(&store, &config).expect("discover reads the store");
    assert_eq!(
        result.manifest.policies.violation_policy,
        ViolationPolicy::Quarantine
    );
}

#[test]
fn the_shapes_graph_is_not_a_default_read() {
    let (store, digest) = loaded_store();
    add_story_shape(&store);
    let config = discover_config(&digest, WritePolicy::Disabled, PolicyMode::Lenient);
    let replies = serve_frames(
        &store,
        &config,
        &[tools_call(
            1,
            "query",
            json!({"sparql": "SELECT ?shape ?class WHERE { ?shape <http://www.w3.org/ns/shacl#targetClass> ?class }"}),
        )],
    );
    let result = tool_envelope(&replies[0]);
    assert_eq!(
        result["facts"].as_array().map(Vec::len),
        Some(0),
        "urn:graph:shapes is service structure, not data: {result}"
    );
}

#[test]
fn a_quarantine_transform_cannot_claim_a_retraction_it_did_not_apply() {
    let (store, digest) = loaded_store();
    add_story_shape(&store);
    let config = config_with_policy(&digest, ViolationPolicy::Quarantine);
    let baseline = state(&store);
    let head = store.commit_version().expect("head");
    let mut arguments = declared_batch("t54-quarantine-retract", head, "quarantine");
    arguments["retract"] = json!(["urn:assertion:00000000000000000000000000"]);

    let replies = serve_frames(&store, &config, &[tools_call(1, "transform", arguments)]);
    assert_refused(
        &replies[0],
        "quarantine cannot hold a retraction: the change would not be applied",
    );
    assert_eq!(state(&store), baseline, "the refusal leaves zero state");
}

#[test]
fn a_transform_cannot_target_a_service_graph() {
    let (store, digest) = loaded_store();
    let config = discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict);
    let baseline = state(&store);
    let head = store.commit_version().expect("head");
    let mut arguments = transform_arguments(
        "t54-service-graph",
        head,
        json!([assertion(BATCH_SUBJECT, BATCH_PREDICATE, BATCH_OBJECT)]),
    );
    arguments["assert"][0]["graph"] = json!("urn:graph:shapes");

    let replies = serve_frames(&store, &config, &[tools_call(1, "transform", arguments)]);
    assert_refused(&replies[0], "service graphs are not transform targets");
    assert_eq!(state(&store), baseline, "the refusal leaves zero state");
}

#[test]
fn a_missing_shapes_graph_fails_closed_when_the_install_reports_shapes() {
    let (store, digest) = loaded_store();
    let config = DiscoverConfig {
        graph_bindings: Vec::new(),
        validation: Validation::Validated,
        ..discover_config(&digest, WritePolicy::Enabled, PolicyMode::Strict)
    };
    let head = store.commit_version().expect("head");

    let replies = serve_frames(
        &store,
        &config,
        &[tools_call(
            1,
            "transform",
            declared_batch("t54-missing-shapes", head, "warn"),
        )],
    );
    assert!(
        replies[0].get("error").is_some(),
        "a reported-validated install with no shapes graph is a fault, not a silent commit: {}",
        replies[0]
    );
}

#[test]
fn a_warn_installation_still_rejects_when_the_request_is_fail() {
    let (store, digest) = loaded_store();
    add_story_shape(&store);
    let config = config_with_policy(&digest, ViolationPolicy::Warn);
    let baseline = state(&store);
    let head = store.commit_version().expect("head");

    let replies = serve_frames(
        &store,
        &config,
        &[tools_call(
            1,
            "transform",
            declared_batch("t54-warn-fail", head, "fail"),
        )],
    );
    assert_refused(
        &replies[0],
        "a fail request rejects even under a warn install",
    );
    assert_eq!(state(&store), baseline);
}

#[test]
fn a_quarantine_installation_permits_a_warn_request() {
    let (store, digest) = loaded_store();
    add_story_shape(&store);
    let config = config_with_policy(&digest, ViolationPolicy::Quarantine);
    let head = store.commit_version().expect("head");

    let replies = serve_frames(
        &store,
        &config,
        &[tools_call(
            1,
            "transform",
            declared_batch("t54-quarantine-warn", head, "warn"),
        )],
    );
    assert_eq!(tool_envelope(&replies[0])["status"], "ok");
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    assert!(
        has_data_quad(&quads),
        "a warn request commits to the target graph"
    );
    assert!(!has_quarantine_quad(&quads), "nothing is quarantined");
}

#[test]
fn discover_keeps_the_installation_policy_after_a_transform_request() {
    let (store, digest) = loaded_store();
    let config = config_with_policy(&digest, ViolationPolicy::Warn);
    let head = store.commit_version().expect("head");

    let replies = serve_frames(
        &store,
        &config,
        &[
            tools_call(1, "transform", declared_batch("t54-discover", head, "fail")),
            request(2, "server/discover", json!({})),
        ],
    );
    assert_eq!(tool_envelope(&replies[0])["status"], "ok");
    let discovered = &replies[1]["result"]["_meta"]["ontograph/manifest"];
    assert_eq!(
        discovered["policies"]["violation_policy"], "warn",
        "discover reports the installation policy, not the last request: {discovered}"
    );
}
