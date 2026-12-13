//! #58 red tests: `trace` in both directions over the reference fixture, reporting stale and
//! retracted edges honestly (service spec §3.2, §3.3, §5; ADR-0003; ADR-0004).
//!
//! What these tests lock down, and nothing more:
//! - a forward trace from the fixture's test walks the fixture path in order:
//!   `test-1 verifies story-1`, then `story-1 satisfies requirement-1`;
//! - a reverse trace into the fixture's requirement returns the same path inverted
//!   ("why does it exist?", §5);
//! - the two directions are the same path traversed both ways — the reference factory's
//!   two-direction trace shape, at fixture level;
//! - every path triple carries a complete citation (§3.3): graph, assertor, validity,
//!   pack digest, read from the store;
//! - a stale edge (its supporting assertion's validity is closed) is reported stale,
//!   never as current (§3.2: "reports stale edges explicitly rather than leaving
//!   validity to the consumer");
//! - a retracted edge (ADR-0003: a dated `prov:invalidated` entry; the data quad and
//!   the assertion are not deleted) is not reported as current.
//!
//! The tool arguments are **not settled by #58**. The shape asserted here is the one
//! §3.2's "Path from/to an entity" implies: `{"from": "<entity IRI>"}` walks the
//! entity's outgoing path (forward), `{"to": "<entity IRI>"}` walks into it from the
//! things that depend on it (reverse). That choice is the test's, not a contract.
//!
//! The result carrier shape is likewise not settled, so these tests assert only the
//! §3.3 envelope's landed fields — `status`, `path`, `citations` — and never a
//! trace-specific structure. A path entry is expected to name the triple it carries;
//! citations are expected to be parallel to the path, one per triple (as `query`'s
//! rows and citations are parallel).
//!
//! The fixture path is the pack's own spine:
//!
//! ```text
//! fx:test-1   fx:verifies   fx:story-1 .
//! fx:story-1  fx:satisfies  fx:requirement-1 .
//! ```
//!
//! Seeded stale and retracted traces write a managed `rdf:Statement` (#35, ADR-0003) for
//! `story-1 satisfies requirement-1`, exactly as `tests/query.rs` seeds its own:
//! subject/predicate/object, `dcterms:isPartOf`, `prov:wasAttributedTo`, validity on the
//! statement, and a dated `prov:Activity` carrying the `generated`/`invalidated` entry.
//! A stale edge closes the statement's validity (`urn:tg:validTo`); a retracted edge adds
//! a later `prov:invalidated` entry and never deletes the data.

use graph_rag::discover::{DiscoverConfig, PackIdentity, PolicyMode, WritePolicy};
use graph_rag::model::{GraphName, Literal, NamedNode, Quad, Term};
use graph_rag::pack::load_pack;
use graph_rag::response::{Citation, Validity};
use graph_rag::store::{MemoryStore, Store, TransformRequest};
use graph_rag::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const PACK_IRI_PREFIX: &str = "urn:graph:pack:";

// #35 reified assertion vocabulary, plus the #66/#69 provenance the loader already wrote.
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_GENERATED: &str = "http://www.w3.org/ns/prov#generated";
const PROV_INVALIDATED: &str = "http://www.w3.org/ns/prov#invalidated";
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";
// #32 owns the validity vocabulary; the `urn:tg:` spike terms are the interim stand-ins.
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";

const ASSERTOR: &str = "did:example:t58-author";
const ASSERTED_AT: &str = "2020-01-01T00:00:00Z";
const CLOSED_AT: &str = "2020-06-01T00:00:00Z";

// ---------------------------------------------------------------------------
// Fixture and provenance helpers (the shapes `tests/query.rs` established)
// ---------------------------------------------------------------------------

fn iri(local: &str) -> String {
    format!("{FX}{local}")
}

fn node(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI is absolute")
}

fn named(iri: &str) -> Term {
    Term::NamedNode(node(iri))
}

fn literal(value: &str) -> Term {
    Term::Literal(Literal::new_simple_literal(value))
}

fn provenance() -> GraphName {
    GraphName::NamedNode(node(PROVENANCE_GRAPH))
}

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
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

/// The #37 fixture pack loaded into a fresh store: the reference path plus its citations.
fn fixture_store() -> (MemoryStore, String) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the #37 fixture pack loads");
    (store, loaded.pack_digest)
}

/// The fixture-path edge whose support the stale and retracted traces manipulate.
fn satisfies_edge() -> Quad {
    Quad::new(
        node(&iri("story-1")),
        node(&iri("satisfies")),
        named(&iri("requirement-1")),
        GraphName::DefaultGraph,
    )
}

fn prov(subject: &str, predicate: &str, object: Term) -> Quad {
    Quad::new(node(subject), node(predicate), object, provenance())
}

/// The #35 assertion node for one data quad: identity, data graph, assertor and validity.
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
            named(RDF_STATEMENT),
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
            named(data.predicate.as_str()),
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
            named(DEFAULT_GRAPH),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(PROV_ATTRIBUTED_TO),
            named(assertor),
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

/// One dated `prov:Activity`: its entry interval and the `generated`/`invalidated` entries it
/// makes. `headVersion` is the commit order the fold compares.
fn activity_quads(
    activity: &str,
    at: &str,
    version: u64,
    generated: &[&str],
    invalidated: &[&str],
) -> Vec<Quad> {
    let mut quads = vec![
        prov(activity, RDF_TYPE, named(PROV_ACTIVITY)),
        prov(activity, PROV_STARTED, literal(at)),
        prov(activity, TG_VALID_FROM, literal(at)),
        prov(activity, TG_HEAD_VERSION, literal(&version.to_string())),
    ];
    for target in generated {
        quads.push(prov(activity, PROV_GENERATED, named(target)));
    }
    for target in invalidated {
        quads.push(prov(activity, PROV_INVALIDATED, named(target)));
    }
    quads
}

/// A managed assertion (#35 + its creating activity), current at the read time. `to` closes the
/// statement's validity interval — a lapsed edge.
fn created_assertion(
    data: &Quad,
    assertion: &str,
    activity: &str,
    assertor: &str,
    at: &str,
    version: u64,
    to: Option<&str>,
) -> Vec<Quad> {
    let mut quads = assertion_quads(data, assertion, assertor, at, to);
    quads.push(prov(assertion, PROV_GENERATED_BY, named(activity)));
    quads.extend(activity_quads(activity, at, version, &[assertion], &[]));
    quads
}

/// The dated retraction of a managed assertion: a new `invalidated` entry, never a deletion.
fn retracted_assertion(assertion: &str, activity: &str, at: &str, version: u64) -> Vec<Quad> {
    activity_quads(activity, at, version, &[], &[assertion])
}

// ---------------------------------------------------------------------------
// JSON-RPC driver: the same newline `tools/call` seam `tests/tool_refusals.rs` uses
// ---------------------------------------------------------------------------

fn trace(store: &MemoryStore, digest: &str, arguments: Value) -> Value {
    let config = DiscoverConfig {
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{digest}"),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Lenient,
    };
    let frame = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": "trace", "arguments": arguments},
    });
    let mut input = frame.to_string();
    input.push('\n');
    let mut output = Vec::new();
    transport::serve(store, &config, input.as_bytes(), &mut output)
        .expect("the transport answers the frame");

    let text = String::from_utf8(output).expect("replies are UTF-8 JSON-RPC frames");
    let replies: Vec<Value> = text
        .lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("reply is not one JSON frame: {line:?}: {error}"))
        })
        .collect();
    assert_eq!(replies.len(), 1, "one request gets one reply");
    envelope(&replies[0])
}

/// The §3.3 envelope, directly, as `structuredContent`, or as a serialized text block. `trace`
/// must answer as a tool result, never an unknown-tool or internal protocol error.
fn envelope(reply: &Value) -> Value {
    assert_eq!(reply["jsonrpc"], "2.0", "JSON-RPC 2.0 envelope");
    assert!(
        reply.get("error").is_none(),
        "trace must answer as a tool result, not a protocol error: {}",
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

/// The envelope's `path` entries. The presentation spelling is fog, so an entry is matched by
/// the fixture local names it names, never by an exact string.
fn path_entries(envelope: &Value) -> Vec<String> {
    envelope["path"]
        .as_array()
        .expect("trace returns the §3.3 path array")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Where a trace can describe an edge: the path, or the facts' text. Both are §3.3 fields; the
/// tests never assume a trace-specific one.
fn descriptions(envelope: &Value) -> Vec<String> {
    let mut out = path_entries(envelope);
    if let Some(facts) = envelope["facts"].as_array() {
        out.extend(
            facts
                .iter()
                .filter_map(|fact| fact["text"].as_str())
                .map(str::to_owned),
        );
    }
    out
}

fn first_describing(envelope: &Value, first: &str, second: &str) -> Option<usize> {
    descriptions(envelope)
        .iter()
        .position(|entry| entry.contains(first) && entry.contains(second))
}

/// True when the response names both endpoints of an edge anywhere — path, facts, or a
/// trace-specific field. Presentation is fog, so the endpoint local names are the anchor.
fn reports_edge(envelope: &Value, first: &str, second: &str) -> bool {
    let text = envelope.to_string();
    text.contains(first) && text.contains(second)
}

/// A stale/retracted marker: §3.2 requires the state to be explicit. Accept a status value or a
/// marker word anywhere in the envelope, so the presentation shape stays unencoded.
fn marked_stale(envelope: &Value) -> bool {
    if envelope["status"].as_str() == Some("stale") {
        return true;
    }
    let text = envelope.to_string().to_lowercase();
    text.contains("stale") || text.contains("lapsed") || text.contains("retract")
}

fn citations(envelope: &Value) -> Vec<Citation> {
    serde_json::from_value(envelope["citations"].clone())
        .expect("trace citations are the §3.3 citation objects")
}

/// The citation ADR-0004 implies for pack data in the default graph.
fn pack_citation(digest: &str) -> Citation {
    Citation {
        graph: DEFAULT_GRAPH.to_owned(),
        assertor: format!("{PACK_IRI_PREFIX}{digest}"),
        validity: Validity {
            from: None,
            to: None,
        },
        pack_digest: format!("sha256:{digest}"),
    }
}

fn trace_from(store: &MemoryStore, digest: &str, local: &str) -> Value {
    trace(store, digest, json!({"from": iri(local)}))
}

fn trace_to(store: &MemoryStore, digest: &str, local: &str) -> Value {
    trace(store, digest, json!({"to": iri(local)}))
}

// ---------------------------------------------------------------------------
// AC: a forward trace from an entity along the fixture path returns the path
// triples in order.
// ---------------------------------------------------------------------------

#[test]
fn forward_trace_returns_the_fixture_path_in_order() {
    let (store, digest) = fixture_store();

    let envelope = trace_from(&store, &digest, "test-1");
    assert_eq!(
        envelope["status"], "ok",
        "the fixture path exists, so the forward trace is an answer: {envelope}"
    );

    let verifies = first_describing(&envelope, "test-1", "story-1")
        .unwrap_or_else(|| panic!("the forward path must carry `test-1 verifies story-1`: {envelope}"));
    let satisfies = first_describing(&envelope, "story-1", "requirement-1").unwrap_or_else(|| {
        panic!("the forward path must continue to `story-1 satisfies requirement-1`: {envelope}")
    });
    assert!(
        verifies < satisfies,
        "the forward path triples must be in fixture order (verifies, then satisfies): {envelope}"
    );
}

// ---------------------------------------------------------------------------
// AC: a reverse trace into the entity returns the same path inverted (the
// "why does it exist?" direction of §5).
// ---------------------------------------------------------------------------

#[test]
fn reverse_trace_returns_the_fixture_path_inverted() {
    let (store, digest) = fixture_store();

    let envelope = trace_to(&store, &digest, "requirement-1");
    assert_eq!(
        envelope["status"], "ok",
        "the fixture path exists, so the reverse trace is an answer: {envelope}"
    );

    let satisfies = first_describing(&envelope, "story-1", "requirement-1").unwrap_or_else(|| {
        panic!("the reverse path must start from `story-1 satisfies requirement-1`: {envelope}")
    });
    let verifies = first_describing(&envelope, "test-1", "story-1").unwrap_or_else(|| {
        panic!("the reverse path must continue to `test-1 verifies story-1`: {envelope}")
    });
    assert!(
        satisfies < verifies,
        "the reverse path triples must be inverted (satisfies, then verifies): {envelope}"
    );
}

// ---------------------------------------------------------------------------
// AC: the reference factory's two-direction trace shape is met at fixture level.
// ---------------------------------------------------------------------------

#[test]
fn forward_and_reverse_are_the_same_path_in_both_directions() {
    let (store, digest) = fixture_store();

    let forward = trace_from(&store, &digest, "test-1");
    let reverse = trace_to(&store, &digest, "requirement-1");

    let forward_edges = (
        first_describing(&forward, "test-1", "story-1"),
        first_describing(&forward, "story-1", "requirement-1"),
    );
    let reverse_edges = (
        first_describing(&reverse, "story-1", "requirement-1"),
        first_describing(&reverse, "test-1", "story-1"),
    );

    let (Some(forward_verifies), Some(forward_satisfies)) = forward_edges else {
        panic!("the forward direction must return both fixture edges: {forward}");
    };
    let (Some(reverse_satisfies), Some(reverse_verifies)) = reverse_edges else {
        panic!("the reverse direction must return both fixture edges: {reverse}");
    };
    assert!(
        forward_verifies < forward_satisfies,
        "the forward direction must walk verifies then satisfies: {forward}"
    );
    assert!(
        reverse_satisfies < reverse_verifies,
        "the reverse direction must walk the same two triples in the opposite order: {reverse}"
    );
}

// ---------------------------------------------------------------------------
// AC: every path triple carries a citation; assert none is missing individually.
// ---------------------------------------------------------------------------

#[test]
fn every_path_triple_carries_its_own_citation() {
    let (store, digest) = fixture_store();
    let expected = pack_citation(&digest);

    for (direction, envelope) in [
        ("forward", trace_from(&store, &digest, "test-1")),
        ("reverse", trace_to(&store, &digest, "requirement-1")),
    ] {
        assert_eq!(
            envelope["status"], "ok",
            "the {direction} trace is an answer: {envelope}"
        );
        let path = path_entries(&envelope);
        assert!(
            !path.is_empty(),
            "the {direction} trace must return path triples: {envelope}"
        );
        let citations = citations(&envelope);
        assert_eq!(
            citations.len(),
            path.len(),
            "the {direction} trace must cite every path triple individually; \
             {} triples but {} citations: {envelope}",
            path.len(),
            citations.len()
        );
        for (index, triple) in path.iter().enumerate() {
            let citation = &citations[index];
            assert_eq!(
                citation, &expected,
                "path triple {index} ({triple}) must carry the store's pack citation \
                 (graph, assertor, validity, digest)"
            );
            assert!(
                !citation.graph.is_empty()
                    && !citation.assertor.is_empty()
                    && !citation.pack_digest.is_empty(),
                "path triple {index} ({triple}) has an incomplete citation: {citation:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// AC: a stale edge appears with a stale marker — never as current.
// ---------------------------------------------------------------------------

/// The fixture edge with a closed validity interval: its support lapsed at `CLOSED_AT`.
fn store_with_lapsed_edge() -> (MemoryStore, String) {
    let (store, digest) = fixture_store();
    let mutation = created_assertion(
        &satisfies_edge(),
        "urn:assertion:01JQ8Z0000000000000058A",
        "urn:activity:t58-assert-lapsed",
        ASSERTOR,
        ASSERTED_AT,
        2,
        Some(CLOSED_AT),
    );
    commit(&store, &mutation, "trace-lapsed-edge");
    (store, digest)
}

#[test]
fn a_stale_edge_is_reported_stale_and_never_current() {
    let (store, digest) = store_with_lapsed_edge();

    let envelope = trace_from(&store, &digest, "test-1");
    assert_eq!(
        envelope["status"], "ok",
        "a stale edge is reported, not hidden nor refused: {envelope}"
    );

    assert!(
        reports_edge(&envelope, "story-1", "requirement-1"),
        "the stale edge must still be reported, never silently dropped: {envelope}"
    );
    assert!(
        marked_stale(&envelope),
        "the stale edge must be marked stale/lapsed, never presented as current: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// AC: a retracted edge is not reported as current (ADR-0003: a new dated
// `invalidated` entry; the assertion and its data are never deleted).
// ---------------------------------------------------------------------------

/// The fixture edge asserted and then retracted: the data quad and the `rdf:Statement` survive.
fn store_with_retracted_edge() -> (MemoryStore, String) {
    let (store, digest) = fixture_store();
    let quad = satisfies_edge();
    let assertion = "urn:assertion:01JQ8Z0000000000000058B";
    let mut mutation = created_assertion(
        &quad,
        assertion,
        "urn:activity:t58-assert-retracted",
        ASSERTOR,
        ASSERTED_AT,
        2,
        None,
    );
    mutation.extend(retracted_assertion(
        assertion,
        "urn:activity:t58-retract",
        CLOSED_AT,
        3,
    ));
    commit(&store, &mutation, "trace-retracted-edge");

    let snapshot = store.snapshot().expect("snapshot");
    assert!(
        snapshot.contains(&quad).expect("contains"),
        "ADR-0003: a retraction never deletes the data quad"
    );
    for quad in assertion_quads(&quad, assertion, ASSERTOR, ASSERTED_AT, None) {
        assert!(
            snapshot.contains(&quad).expect("contains"),
            "ADR-0003: a retraction never deletes the assertion's reification: {quad:?}"
        );
    }

    (store, digest)
}

#[test]
fn a_retracted_edge_is_not_reported_as_current() {
    let (store, digest) = store_with_retracted_edge();

    let envelope = trace_from(&store, &digest, "test-1");
    assert_ne!(
        envelope["status"], "error",
        "a retracted edge is an answer about the graph, not a fault: {envelope}"
    );

    let reported = reports_edge(&envelope, "story-1", "requirement-1");
    assert!(
        !reported || marked_stale(&envelope),
        "the retracted edge must not be reported as a current path triple; it may be \
         omitted or marked stale/retracted: {envelope}"
    );
}
