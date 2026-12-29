// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #59 red tests: `explain` returns cited provenance for a node, an assertion or a path
//! (service spec §2.3 assertion model, §3.2 `explain` row, §3.3 envelope/citations/no uncited
//! summary, §5; ADR-0003 assertion identity, ADR-0004 pack-data citations, ADR-0005 service
//! vocabulary).
//!
//! What these tests lock down, and nothing more:
//! - explaining a node returns its PROV-O derivation — the generating activity, the actor and the
//!   generated statement — as cited facts, not as an uncited text blob;
//! - explaining an assertion (an `urn:assertion:<ULID>` IRI) returns the activity that derived it
//!   and its validity interval (`urn:tg:validFrom`/`urn:tg:validTo` on the statement, ADR-0005);
//! - explaining a path returns the same path triples `trace` walks, each with its own citation
//!   (`path.len() == citations.len()`, the shape `tests/trace.rs` established);
//! - where an assertion carries all three ADR-0005 terms — a validity interval, a `urn:tg:approves`
//!   approval assertion and a `urn:tg:extractionTrust` literal — each appears in the explanation
//!   and is cited: validity in `citations[].validity`, extraction trust in the per-fact
//!   `extractionTrust` field, approval by its own assertor and dated validity;
//! - an unknown entity answers `status: "no_results"` — not an error frame, not `no_path`;
//! - no uncited summary: every fact (or path entry) has a corresponding citation, and no
//!   provenance-bearing identifier sits in a free-text field outside the cited arrays.
//!
//! **Argument shape is assumed, not pinned by #59.** These tests pass
//! `{"iri": "<absolute IRI>"}` for a node or an assertion (the name `describe` already pins, #51)
//! and `{"from": "<absolute entity IRI>"}` for a path (the forward direction `trace` pins, #58).
//! If #59 chooses different names, rename the arguments in the helpers below; the criteria do not
//! depend on the spelling.
//!
//! **The result carrier is pinned (#84).** A `tools/call` result carries the §3.3 envelope at the
//! top level alongside MCP's `content` (one text block) and `structuredContent`, as
//! `tests/mcp_carrier.rs` locks down. The helper below also accepts the three historical shapes
//! for tolerance, not because the carrier is unknown.
//!
//! **The approval shape is ADR-0005's, with one part it leaves open.** ADR-0005 pins the predicate
//! `urn:tg:approves`, the object (the approved assertion IRI), the asserting actor
//! (`prov:wasAttributedTo`) and a dated validity interval on the approval's own assertion. It does
//! not pin the approval statement's subject; these tests use the approving actor as the subject.
//! Explain must find the approval by its object, not by a subject spelling.
//!
//! Seeded assertions follow `tests/query.rs`: subject/predicate/object, `dcterms:isPartOf`, actor,
//! validity and extraction trust on the `rdf:Statement` in `urn:graph:provenance`, plus a dated
//! `prov:Activity` carrying the `generated` entry. A creation entry's interval is the activity's
//! `prov:startedAtTime`; the statement's `urn:tg:validFrom`/`validTo` is the truth interval
//! (ADR-0005).

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::pack::load_pack;
use ontograph::response::{Citation, ExtractionTrust, Validity};
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";

// #35 / ADR-0003: the reified assertion node.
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
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";
const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";

// #74: the datatype of a literal `rdf:subject` — not an RDF statement, so not citable.
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

// ADR-0005 service vocabulary.
const TG_EXTRACTION_TRUST: &str = "urn:tg:extractionTrust";
const TG_APPROVES: &str = "urn:tg:approves";

const ASSERTOR_NODE: &str = "did:example:t59-node-author";
const ASSERTOR_CURATOR: &str = "did:example:t59-curator";
const APPROVER: &str = "did:example:t59-approver";

// #74: a service-written approval lives in the default graph; the approved assertion is in a
// named graph bound to a different digest, so a borrowed digest is distinguishable.
const WRITER_ACTOR: &str = "urn:actor:t74-writer";
const APPROVED_GRAPH: &str = "urn:graph:t74-approved";
const APPROVED_DIGEST: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
const APPROVED_DATA_AT: &str = "2026-01-15T00:00:00Z";

const ASSERTION_NODE: &str = "urn:assertion:01JQ8Z000000000000059A";
const ASSERTION_CURATED: &str = "urn:assertion:01JQ8Z000000000000059B";
const ASSERTION_APPROVAL: &str = "urn:assertion:01JQ8Z000000000000059C";

const ACTIVITY_NODE: &str = "urn:activity:t59-node";
const ACTIVITY_CURATED: &str = "urn:activity:t59-curator";
const ACTIVITY_APPROVAL: &str = "urn:activity:t59-approver";

// In the past relative to the read, so every seeded assertion is current; `TO` stays far in the
// future so a closed validity interval is still current (staleness is `trace`'s subject, #58).
// Anchored to 2099, not a near date: a fixture that becomes past changes the test's meaning
// without any code change (#90).
const VALID_FROM: &str = "2026-01-01T00:00:00Z";
const VALID_TO: &str = "2099-12-31T00:00:00Z";
const APPROVED_AT: &str = "2026-02-01T00:00:00Z";

// ---------------------------------------------------------------------------
// Fixture and provenance helpers (the shapes `tests/query.rs` and `tests/trace.rs` established)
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

/// The graph name as it appears in a citation (#66 sentinel for the default graph).
fn graph_text(graph: &GraphName) -> String {
    match graph {
        GraphName::DefaultGraph => DEFAULT_GRAPH.to_owned(),
        GraphName::NamedNode(node) => node.as_str().to_owned(),
        GraphName::BlankNode(node) => format!("_:{}", node.as_str()),
    }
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

fn fixture_store() -> (MemoryStore, String) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the #37 fixture pack loads");
    (store, loaded.pack_digest)
}

fn verifies_edge() -> Quad {
    Quad::new(
        node(&iri("test-1")),
        node(&iri("verifies")),
        named(&iri("story-1")),
        GraphName::DefaultGraph,
    )
}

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

/// A managed assertion's reification (#35) with the ADR-0005 validity and extraction-trust terms.
fn assertion_quads(
    data: &Quad,
    assertion: &str,
    assertor: &str,
    from: &str,
    to: Option<&str>,
    trust: &str,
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
            named(&graph_text(&data.graph_name)),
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
        Quad::new(
            statement.clone(),
            node(TG_EXTRACTION_TRUST),
            literal(trust),
            graph.clone(),
        ),
    ];
    if let Some(to) = to {
        quads.push(Quad::new(statement, node(TG_VALID_TO), literal(to), graph));
    }
    quads
}

fn activity_quads(activity: &str, at: &str, version: u64, generated: &[&str]) -> Vec<Quad> {
    let mut quads = vec![
        prov(activity, RDF_TYPE, named(PROV_ACTIVITY)),
        prov(activity, PROV_STARTED, literal(at)),
        prov(activity, TG_HEAD_VERSION, literal(&version.to_string())),
    ];
    for target in generated {
        quads.push(prov(activity, PROV_GENERATED, named(target)));
    }
    quads
}

/// A managed assertion plus the activity that created it (the #35/ADR-0003 shape).
fn created_assertion(
    data: &Quad,
    assertion: &str,
    activity: &str,
    assertor: &str,
    at: &str,
    version: u64,
    to: Option<&str>,
    trust: &str,
) -> Vec<Quad> {
    let mut quads = assertion_quads(data, assertion, assertor, at, to, trust);
    quads.push(prov(assertion, PROV_GENERATED_BY, named(activity)));
    quads.extend(activity_quads(activity, at, version, &[assertion]));
    quads
}

/// ADR-0005 item 3: approval is its own dated assertion whose object is the approved assertion
/// IRI. Its data quad lives in the graph it asserts into (the default graph here); only its
/// reified `rdf:Statement` is in `urn:graph:provenance`. The subject is the approving actor; the
/// ADR does not pin it.
fn approval_quads(
    approved: &str,
    approval: &str,
    activity: &str,
    approver: &str,
    at: &str,
    version: u64,
) -> Vec<Quad> {
    // #74: the approval data quad lives in the default graph, where `citation_for` can cite it
    // through the graph binding. Only its `rdf:Statement` reification is in provenance.
    let statement = Quad::new(
        node(approver),
        node(TG_APPROVES),
        named(approved),
        GraphName::DefaultGraph,
    );
    created_assertion(
        &statement, approval, activity, approver, at, version, None, "curated",
    )
}

/// The fixture path with a current, fully-cited assertion per edge: one curated edge with an
/// open interval, one machine-extracted edge with a closed interval and an approval assertion.
fn explain_store() -> (MemoryStore, String) {
    let (store, digest) = fixture_store();
    let mut quads = created_assertion(
        &verifies_edge(),
        ASSERTION_NODE,
        ACTIVITY_NODE,
        ASSERTOR_NODE,
        VALID_FROM,
        2,
        None,
        "curated",
    );
    quads.extend(created_assertion(
        &satisfies_edge(),
        ASSERTION_CURATED,
        ACTIVITY_CURATED,
        ASSERTOR_CURATOR,
        VALID_FROM,
        3,
        Some(VALID_TO),
        "machine-extracted",
    ));
    quads.extend(approval_quads(
        ASSERTION_CURATED,
        ASSERTION_APPROVAL,
        ACTIVITY_APPROVAL,
        APPROVER,
        APPROVED_AT,
        4,
    ));
    commit(&store, &quads, "explain-seeded-assertions");
    (store, digest)
}

// ---------------------------------------------------------------------------
// Newline JSON-RPC driver: the seam `tests/trace.rs` and `tests/tool_dispatch.rs` use
// ---------------------------------------------------------------------------

fn explain(store: &MemoryStore, digest: &str, arguments: Value) -> Value {
    let config = DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{digest}"),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Lenient,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    };
    let frame = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": "explain", "arguments": arguments},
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

/// The §3.3 envelope, directly, as `structuredContent`, or as a serialized text block. `explain`
/// must answer as a tool result, never an unknown-tool or internal protocol error.
fn envelope(reply: &Value) -> Value {
    assert_eq!(reply["jsonrpc"], "2.0", "JSON-RPC 2.0 envelope");
    assert!(
        reply.get("error").is_none(),
        "explain must answer as a tool result, not a protocol error: {}",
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
// #74: service-written approval over the transform tool, plus the store seam it needs
// ---------------------------------------------------------------------------

fn writer_config(digest: &str) -> DiscoverConfig {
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

fn call_tool(store: &MemoryStore, config: &DiscoverConfig, name: &str, arguments: Value) -> Value {
    let frame = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    });
    let mut input = frame.to_string();
    input.push('\n');
    let mut output = Vec::new();
    transport::serve(store, config, input.as_bytes(), &mut output)
        .expect("the transport answers the frame");
    let text = String::from_utf8(output).expect("replies are UTF-8 JSON-RPC frames");
    let reply: Value = serde_json::from_str(text.lines().next().expect("one reply"))
        .unwrap_or_else(|error| panic!("reply is not one JSON frame: {text:?}: {error}"));
    envelope(&reply)
}

fn transform_arguments(
    actor: &str,
    client_id: &str,
    at: &str,
    valid_from: &str,
    valid_to: Option<&str>,
    assert: Value,
) -> Value {
    json!({
        "actor": actor,
        "client_id": client_id,
        "policy": "fail",
        "at": at,
        "valid_from": valid_from,
        "valid_to": valid_to,
        "assert": assert,
        "retract": [],
        "reinstate": [],
    })
}

fn snapshot_quads(store: &MemoryStore) -> Vec<Quad> {
    store
        .snapshot()
        .expect("snapshot opens")
        .quads()
        .expect("snapshot quads")
}

fn subject_iri(quad: &Quad) -> Option<&str> {
    match &quad.subject {
        oxrdf::NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        oxrdf::NamedOrBlankNode::BlankNode(_) => None,
    }
}

/// The service-written `rdf:Statement` for one data quad, read back from the store.
fn assertion_for(store: &MemoryStore, data: &Quad) -> String {
    let quads = snapshot_quads(store);
    let prov = provenance();
    for quad in quads.iter().filter(|quad| {
        quad.graph_name == prov
            && quad.predicate.as_str() == RDF_TYPE
            && matches!(&quad.object, Term::NamedNode(node) if node.as_str() == RDF_STATEMENT)
    }) {
        let Some(statement) = subject_iri(quad) else {
            continue;
        };
        let has = |predicate: &str, object: &Term| {
            quads.iter().any(|candidate| {
                candidate.graph_name == prov
                    && subject_iri(candidate) == Some(statement)
                    && candidate.predicate.as_str() == predicate
                    && &candidate.object == object
            })
        };
        if has(RDF_SUBJECT, &Term::from(data.subject.clone()))
            && has(RDF_PREDICATE, &Term::NamedNode(data.predicate.clone()))
            && has(RDF_OBJECT, &data.object)
            && has(DCTERMS_IS_PART_OF, &named(&graph_text(&data.graph_name)))
        {
            return statement.to_owned();
        }
    }
    panic!("the transform wrote an rdf:Statement for {data:?}");
}

/// A second graph binding with a digest distinct from the default graph's, so the approval
/// citation's digest proves where it was cited from.
fn approved_graph_binding() -> Vec<Quad> {
    let pack = format!("urn:graph:pack:{APPROVED_DIGEST}");
    vec![
        Quad::new(
            node(APPROVED_GRAPH),
            node(PROV_DERIVED_FROM),
            named(&pack),
            provenance(),
        ),
        Quad::new(
            node(&pack),
            node(PROV_VALUE),
            literal(&format!("sha256:{APPROVED_DIGEST}")),
            provenance(),
        ),
    ]
}

fn fact_texts(envelope: &Value) -> Vec<String> {
    envelope["facts"]
        .as_array()
        .map(|facts| {
            facts
                .iter()
                .filter_map(|fact| fact["text"].as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn fact_values(envelope: &Value) -> Vec<Value> {
    envelope["facts"].as_array().cloned().unwrap_or_default()
}

fn path_entries(envelope: &Value) -> Vec<String> {
    envelope["path"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Every text carrier the explanation can use for a cited description. Facts and path entries are
/// the §3.3 "facts" and "path/explanation" fields; the tests never assume a tool-specific one.
fn descriptions(envelope: &Value) -> Vec<String> {
    let mut out = fact_texts(envelope);
    out.extend(path_entries(envelope));
    out
}

fn citations(envelope: &Value) -> Vec<Citation> {
    serde_json::from_value(envelope["citations"].clone())
        .expect("explain citations are the §3.3 citation objects")
}

fn contains_any(entries: &[String], anchor: &str) -> bool {
    entries.iter().any(|entry| entry.contains(anchor))
}

fn first_describing(envelope: &Value, first: &str, second: &str) -> Option<usize> {
    descriptions(envelope)
        .iter()
        .position(|entry| entry.contains(first) && entry.contains(second))
}

/// §3.3: every fact/path entry carries its own citation. A descriptor array is parallel to
/// `citations`; a tool that returns neither is not an explanation at all.
fn assert_every_description_is_cited(label: &str, envelope: &Value) {
    let facts = fact_texts(envelope);
    let path = path_entries(envelope);
    let citations = citations(envelope);

    assert!(
        !facts.is_empty() || !path.is_empty(),
        "{label}: an ok explanation must carry cited facts or path entries: {envelope}"
    );
    assert!(
        !citations.is_empty(),
        "{label}: an ok explanation must carry citations: {envelope}"
    );
    if !facts.is_empty() {
        assert_eq!(
            citations.len(),
            facts.len(),
            "{label}: every fact must have a corresponding citation, \
             {} facts but {} citations: {envelope}",
            facts.len(),
            citations.len()
        );
    }
    if !path.is_empty() {
        assert_eq!(
            citations.len(),
            path.len(),
            "{label}: every path entry must have a per-triple citation, \
             {} path entries but {} citations: {envelope}",
            path.len(),
            citations.len()
        );
    }
    for (index, fact) in facts.iter().enumerate() {
        assert!(
            !fact.trim().is_empty(),
            "{label}: fact {index} is empty: {envelope}"
        );
    }
}

// ---------------------------------------------------------------------------
// AC: explaining a node returns its PROV-O derivation — activity, actor, generated
// statement — and the derivation is cited, not a text blob.
// ---------------------------------------------------------------------------

#[test]
fn explaining_a_node_returns_its_prov_o_derivation_with_citations() {
    let (store, digest) = explain_store();

    let envelope = explain(&store, &digest, json!({"iri": iri("test-1")}));
    assert_eq!(
        envelope["status"], "ok",
        "the fixture node has a stored assertion, so its derivation is an answer: {envelope}"
    );

    let cited = descriptions(&envelope);
    for anchor in [
        ACTIVITY_NODE,
        ASSERTOR_NODE,
        &iri("test-1"),
        &iri("verifies"),
        &iri("story-1"),
    ] {
        assert!(
            contains_any(&cited, anchor),
            "the node's PROV-O derivation must name {anchor} in a cited fact/path entry: {envelope}"
        );
    }
    assert_every_description_is_cited("node", &envelope);

    // The derivation is the stored assertion, so the citation is the assertion's, not the
    // graph-level pack fallback (ADR-0004 precedence).
    let expected = Citation {
        graph: DEFAULT_GRAPH.to_owned(),
        assertor: ASSERTOR_NODE.to_owned(),
        validity: Validity {
            from: Some(VALID_FROM.to_owned()),
            to: None,
        },
        pack_digest: Some(format!("sha256:{digest}")),
        extraction_trust: ExtractionTrust::Curated,
    };
    assert!(
        citations(&envelope).contains(&expected),
        "the node's generating assertion must be cited with its assertor, validity and digest; \
         expected {expected:?}: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// AC: explaining an assertion returns the activity that derived it and its validity interval.
// ---------------------------------------------------------------------------

#[test]
fn explaining_an_assertion_returns_its_activity_and_validity_interval() {
    let (store, digest) = explain_store();

    let envelope = explain(&store, &digest, json!({"iri": ASSERTION_CURATED}));
    assert_eq!(
        envelope["status"], "ok",
        "a stored assertion IRI is explainable: {envelope}"
    );

    let cited = descriptions(&envelope);
    for anchor in [
        ASSERTION_CURATED,
        ACTIVITY_CURATED,
        ASSERTOR_CURATOR,
        VALID_FROM,
        VALID_TO,
    ] {
        assert!(
            contains_any(&cited, anchor),
            "the assertion explanation must name {anchor} in a cited fact/path entry: {envelope}"
        );
    }
    assert_every_description_is_cited("assertion", &envelope);

    let expected = Citation {
        graph: DEFAULT_GRAPH.to_owned(),
        assertor: ASSERTOR_CURATOR.to_owned(),
        validity: Validity {
            from: Some(VALID_FROM.to_owned()),
            to: Some(VALID_TO.to_owned()),
        },
        pack_digest: Some(format!("sha256:{digest}")),
        extraction_trust: ExtractionTrust::MachineExtracted,
    };
    assert!(
        citations(&envelope).contains(&expected),
        "the assertion explanation must cite its deriving assertion with the statement's \
         validity interval (ADR-0005); expected {expected:?}: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// AC: explaining a path returns the same path triples with per-triple citations
// (the `trace` shape: `path.len() == citations.len()`).
// ---------------------------------------------------------------------------

#[test]
fn explaining_a_path_returns_the_same_triples_with_per_triple_citations() {
    let (store, digest) = explain_store();

    let envelope = explain(&store, &digest, json!({"from": iri("test-1")}));
    assert_eq!(
        envelope["status"], "ok",
        "the fixture path is explainable: {envelope}"
    );

    let path = path_entries(&envelope);
    let citations = citations(&envelope);
    assert_eq!(
        citations.len(),
        path.len(),
        "explain must cite every path triple individually, as `trace` does; \
         {} triples but {} citations: {envelope}",
        path.len(),
        citations.len()
    );

    let verifies = first_describing(&envelope, "test-1", "story-1").unwrap_or_else(|| {
        panic!("the path explanation must carry `test-1 verifies story-1`: {envelope}")
    });
    let satisfies = first_describing(&envelope, "story-1", "requirement-1").unwrap_or_else(|| {
        panic!(
            "the path explanation must continue to `story-1 satisfies requirement-1`: {envelope}"
        )
    });
    assert!(
        verifies < satisfies,
        "the path explanation must walk the fixture path in order: {envelope}"
    );

    for (index, citation) in citations.iter().enumerate() {
        assert!(
            !citation.graph.is_empty()
                && !citation.assertor.is_empty()
                && citation
                    .pack_digest
                    .as_ref()
                    .is_some_and(|digest| !digest.is_empty()),
            "path triple {index} ({}) has an incomplete citation: {citation:?}",
            path[index]
        );
    }
    assert_eq!(
        citations[verifies].assertor, ASSERTOR_NODE,
        "the `test-1 verifies story-1` triple must cite its own assertion: {envelope}"
    );
    assert_eq!(
        citations[satisfies].assertor, ASSERTOR_CURATOR,
        "the `story-1 satisfies requirement-1` triple must cite its own assertion, \
         not the first triple's: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// AC: approval, validity and extraction trust are cited where present (ADR-0005).
// ---------------------------------------------------------------------------

#[test]
fn approval_validity_and_extraction_trust_are_cited_where_present() {
    let (store, digest) = explain_store();

    let envelope = explain(&store, &digest, json!({"iri": ASSERTION_CURATED}));
    assert_eq!(
        envelope["status"], "ok",
        "the approved assertion is explainable: {envelope}"
    );

    // Validity: the interval is on the statement (ADR-0005) and appears in the citation.
    let cited = descriptions(&envelope);
    assert!(
        contains_any(&cited, VALID_FROM) && contains_any(&cited, VALID_TO),
        "the assertion's validity interval must appear in the explanation: {envelope}"
    );
    assert!(
        citations(&envelope).iter().any(|citation| {
            citation.assertor == ASSERTOR_CURATOR
                && citation.validity
                    == (Validity {
                        from: Some(VALID_FROM.to_owned()),
                        to: Some(VALID_TO.to_owned()),
                    })
        }),
        "the validity interval must be cited on the assertion's citation: {envelope}"
    );

    // Extraction trust: one literal per assertion, carried per fact in the envelope (§3.3,
    // ADR-0005). The approved, machine-extracted statement's fact says so.
    let facts = fact_values(&envelope);
    let trusted_fact = facts
        .iter()
        .find(|fact| {
            fact["text"]
                .as_str()
                .is_some_and(|text| text.contains("satisfies") && text.contains("requirement-1"))
        })
        .unwrap_or_else(|| {
            panic!(
                "the explanation must return the approved statement, so its extraction trust \
                 can be carried: {envelope}"
            )
        });
    assert_eq!(
        trusted_fact["extractionTrust"], "machine-extracted",
        "the fact for the machine-extracted assertion must carry its \
         `urn:tg:extractionTrust` value, not a default: {envelope}"
    );

    // Approval: its own assertion, named in the explanation and cited by its own assertor and
    // dated validity.
    let text = envelope.to_string();
    assert!(
        text.contains(TG_APPROVES),
        "the explanation must report the `urn:tg:approves` assertion: {envelope}"
    );
    assert!(
        contains_any(&cited, APPROVER),
        "the explanation must name the approving actor in a cited fact/path entry: {envelope}"
    );
    assert!(
        text.contains(APPROVED_AT),
        "the explanation must report the approval's date: {envelope}"
    );
    assert!(
        citations(&envelope).iter().any(|citation| {
            citation.assertor == APPROVER && citation.validity.from.as_deref() == Some(APPROVED_AT)
        }),
        "the approval must be cited with its own assertor and dated validity: {envelope}"
    );

    assert_every_description_is_cited("approval", &envelope);
}

// ---------------------------------------------------------------------------
// AC: an unknown entity answers `no_results`, not an error and not `no_path`.
// ---------------------------------------------------------------------------

#[test]
fn an_unknown_entity_answers_no_results_not_an_error() {
    let (store, digest) = explain_store();

    for unknown in [
        "urn:ex:t59-unknown-entity",
        "urn:assertion:01JQ8Z000000000000059Z",
    ] {
        let envelope = explain(&store, &digest, json!({"iri": unknown}));
        assert_eq!(
            envelope["status"], "no_results",
            "the graph has nothing for {unknown}, so the answer is no_results: {envelope}"
        );
        assert_ne!(
            envelope["status"], "no_path",
            "no_results means the graph has nothing; no_path would name a missing sanctioned \
             path, which explain did not ask for: {envelope}"
        );
        assert_ne!(
            envelope["status"], "error",
            "an unknown entity is an answer, not a fault: {envelope}"
        );
        assert!(
            fact_texts(&envelope).is_empty() && citations(&envelope).is_empty(),
            "no_results carries no facts and no citations: {envelope}"
        );
    }
}

/// #74: the path form (`{"from": …}`) of `explain` uses `no_results` for an entity the graph
/// does not hold, exactly like the node form. `no_path` is reserved for a missing sanctioned
/// path, and an unknown entity is not an error.
#[test]
fn explaining_from_an_unknown_entity_answers_no_results_not_no_path() {
    let (store, digest) = explain_store();

    let unknown = "urn:ex:t74-unknown-from";
    let envelope = explain(&store, &digest, json!({"from": unknown}));
    assert_eq!(
        envelope["status"], "no_results",
        "the graph has nothing on a path from {unknown}, so the answer is no_results: {envelope}"
    );
    assert_ne!(
        envelope["status"], "no_path",
        "no_path would name a missing sanctioned path, which an unknown entity does not have: \
         {envelope}"
    );
    assert_ne!(
        envelope["status"], "error",
        "an unknown entity is an answer, not a fault: {envelope}"
    );
    assert!(
        path_entries(&envelope).is_empty()
            && fact_texts(&envelope).is_empty()
            && citations(&envelope).is_empty(),
        "no_results carries no path, facts or citations: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// AC: a service-written approval is explainable and cites its own graph binding.
// ---------------------------------------------------------------------------

#[test]
fn a_service_written_approval_is_explainable_and_cites_its_own_graph_binding() {
    let (store, digest) = fixture_store();
    commit(&store, &approved_graph_binding(), "t74-approved-binding");
    let config = writer_config(&digest);

    let approved = "urn:ex:t74-approved";
    let data = Quad::new(
        node(approved),
        node(&iri("satisfies")),
        named(&iri("requirement-1")),
        GraphName::NamedNode(node(APPROVED_GRAPH)),
    );
    let written = call_tool(
        &store,
        &config,
        "transform",
        transform_arguments(
            WRITER_ACTOR,
            "t74-approved-write",
            APPROVED_DATA_AT,
            APPROVED_DATA_AT,
            None,
            json!([{
                "subject": approved,
                "predicate": iri("satisfies"),
                "object": iri("requirement-1"),
                "graph": APPROVED_GRAPH,
            }]),
        ),
    );
    assert_eq!(
        written["status"], "ok",
        "the approved assertion is service-written: {written}"
    );
    let assertion = assertion_for(&store, &data);

    let approval = call_tool(
        &store,
        &config,
        "transform",
        transform_arguments(
            APPROVER,
            "t74-approval-write",
            APPROVED_AT,
            APPROVED_AT,
            None,
            json!([{
                "subject": APPROVER,
                "predicate": TG_APPROVES,
                "object": assertion,
            }]),
        ),
    );
    assert_eq!(
        approval["status"], "ok",
        "approval is its own dated service-written assertion: {approval}"
    );

    let envelope = explain(&store, &digest, json!({"iri": assertion}));
    assert_eq!(
        envelope["status"], "ok",
        "a service-written approval is readable through explain: {envelope}"
    );

    let facts = fact_values(&envelope);
    let approval_fact = facts
        .iter()
        .find(|fact| {
            fact["text"]
                .as_str()
                .is_some_and(|text| text.contains(TG_APPROVES) && text.contains(APPROVER))
        })
        .unwrap_or_else(|| {
            panic!("the explanation must report the service-written approval: {envelope}")
        });
    assert_eq!(
        approval_fact["extractionTrust"], "curated",
        "the approval carries its own trust: {approval_fact}"
    );

    let citations = citations(&envelope);
    let approval_citation = citations
        .iter()
        .find(|citation| {
            citation.assertor == APPROVER && citation.validity.from.as_deref() == Some(APPROVED_AT)
        })
        .unwrap_or_else(|| {
            panic!("the approval must be cited by its own assertor and date: {envelope}")
        });
    assert_eq!(
        approval_citation.graph, DEFAULT_GRAPH,
        "the approval data quad lives in the default graph, so its citation does: {envelope}"
    );
    assert_eq!(
        approval_citation.pack_digest,
        Some(format!("sha256:{digest}")),
        "the approval citation must come from the default graph's binding it actually lives in, \
         not borrow a digest it cannot justify: {envelope}"
    );
    assert_ne!(
        approval_citation.pack_digest,
        Some(format!("sha256:{APPROVED_DIGEST}")),
        "the approved assertion's named-graph digest cannot justify the approval: {envelope}"
    );

    let approved_citation = citations
        .iter()
        .find(|citation| citation.assertor == WRITER_ACTOR)
        .unwrap_or_else(|| {
            panic!("the approved assertion must cite its own service-written statement: {envelope}")
        });
    assert_eq!(
        approved_citation.graph, APPROVED_GRAPH,
        "the approved assertion is cited from its own graph: {envelope}"
    );
    assert_eq!(
        approved_citation.pack_digest,
        Some(format!("sha256:{APPROVED_DIGEST}")),
        "the approved assertion is cited from its own graph binding: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// AC: no uncited summary — every fact has a citation, and no provenance-bearing identifier
// rides in a free-text field outside the cited arrays.
// ---------------------------------------------------------------------------

#[test]
fn no_uncited_summary_is_produced() {
    let (store, digest) = explain_store();

    let anchors = [
        ACTIVITY_NODE,
        ACTIVITY_CURATED,
        ACTIVITY_APPROVAL,
        ASSERTOR_NODE,
        ASSERTOR_CURATOR,
        APPROVER,
    ];

    for (label, arguments) in [
        ("node", json!({"iri": iri("test-1")})),
        ("assertion", json!({"iri": ASSERTION_CURATED})),
        ("path", json!({"from": iri("test-1")})),
    ] {
        let envelope = explain(&store, &digest, arguments);
        assert_eq!(
            envelope["status"], "ok",
            "{label}: the seeded explanation is an answer: {envelope}"
        );
        assert_every_description_is_cited(label, &envelope);

        for (index, citation) in citations(&envelope).iter().enumerate() {
            assert!(
                !citation.graph.is_empty()
                    && !citation.assertor.is_empty()
                    && citation
                        .pack_digest
                        .as_ref()
                        .is_some_and(|digest| !digest.is_empty()),
                "{label}: citation {index} is incomplete, so a fact is effectively uncited: \
                 {citation:?}"
            );
        }

        // Strip the cited arrays. Any provenance identifier left in the remainder (a summary
        // field, `completeness.note`, `ontology_terms`, …) is an uncited claim. The `tools/call`
        // carrier repeats the envelope in `content`/`structuredContent` (#84); those are copies
        // of the cited arrays, not a summary, so scan the canonical top-level envelope only.
        let mut remainder = envelope.clone();
        if let Some(object) = remainder.as_object_mut() {
            object.remove("facts");
            object.remove("path");
            object.remove("citations");
            object.remove("content");
            object.remove("structuredContent");
        }
        let remainder = remainder.to_string();
        for anchor in anchors {
            assert!(
                !remainder.contains(anchor),
                "{label}: provenance {anchor} appears outside a cited fact or path entry, \
                 which is an uncited summary: {remainder}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// #74 review round 1: an assertion whose reified `rdf:subject` is a literal is not an RDF
// statement. `explain` must not fabricate a subject IRI to make it citable, so the assertion
// answers `no_results` and produces no fact or citation.
// ---------------------------------------------------------------------------

#[test]
fn an_assertion_with_a_literal_subject_answers_no_results() {
    let (store, digest) = fixture_store();
    let assertion = "urn:assertion:01JQ8Z000000000000074A";
    let activity = "urn:activity:t74-literal-subject";

    // Otherwise well-formed: rdf:type, predicate, object, graph and a dated activity. Only the
    // subject is an `xsd:string` literal, which no RDF statement can have.
    let mut quads = vec![
        prov(assertion, RDF_TYPE, named(RDF_STATEMENT)),
        prov(
            assertion,
            RDF_SUBJECT,
            Term::Literal(Literal::new_typed_literal(
                "literal-subject",
                node(XSD_STRING),
            )),
        ),
        prov(assertion, RDF_PREDICATE, named(&iri("verifies"))),
        prov(assertion, RDF_OBJECT, named(&iri("story-1"))),
        prov(assertion, DCTERMS_IS_PART_OF, named(DEFAULT_GRAPH)),
        prov(assertion, PROV_ATTRIBUTED_TO, named(ASSERTOR_NODE)),
        prov(assertion, PROV_GENERATED_BY, named(activity)),
    ];
    quads.extend(activity_quads(activity, VALID_FROM, 5, &[assertion]));
    commit(&store, &quads, "t74-literal-subject");

    let envelope = explain(&store, &digest, json!({"iri": assertion}));
    assert_eq!(
        envelope["status"], "no_results",
        "a literal `rdf:subject` is not a statement the graph can cite, so explaining that \
         assertion is no_results: {envelope}"
    );
    assert!(
        fact_texts(&envelope).is_empty() && citations(&envelope).is_empty(),
        "no_results carries no fact and no citation: {envelope}"
    );
    assert!(
        !fact_texts(&envelope)
            .iter()
            .any(|fact| fact.contains(assertion)),
        "no fact may cite the unjustifiable assertion: {envelope}"
    );
}

/// Service graphs are not data: a node that exists only in `urn:graph:provenance` must not make
/// the path form answer `no_path` (which would disclose that the service graph holds it).
#[test]
fn a_service_graph_node_is_not_a_data_entity() {
    let (store, digest) = explain_store();
    let envelope = explain(&store, &digest, json!({"from": ACTIVITY_NODE}));
    assert_eq!(
        envelope["status"], "no_results",
        "the activity is provenance, not data: {envelope}"
    );
    assert_ne!(envelope["status"], "no_path");
}
