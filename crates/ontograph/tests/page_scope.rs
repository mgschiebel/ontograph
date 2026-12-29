// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #72 red tests: a page's citations are exactly the citations of the entries on that page.
//!
//! The defect this pins: `src/page.rs::page()` cloned the whole result's `citations` (and `path`)
//! into every facts page, and the whole `facts` into every path page. With the per-citation
//! `extractionTrust` of #62 a page then cost the ~28.5 KB of the whole citation array before it
//! returned a single row, so the 120-row `query` fixture needed ~100 pages, one row each.
//!
//! What is pinned here, and nothing else:
//! - on every paged `query` frame, `citations.len() == facts.len()` and the citations are the
//!   citations of *those* rows, proven with a distinct assertion actor per row;
//! - a paged result needs roughly `ceil(full_result_bytes / usable_body)` pages, not one page
//!   per row;
//! - on every paged `trace` frame, `path.len() == citations.len()` and each citation belongs to
//!   that frame's path entry;
//! - the #48 contract survives: every row once, one `full_result_bytes` on every page, handle and
//!   cursor required together, every body under the usable page body, and the final page's
//!   `complete`/`remaining`;
//! - `explain`'s path form is paged by the tool through the shared page store and keeps path and
//!   citations parallel (#75).
//!
//! Paging needs one server-side page store across several calls, which `transport::serve` does
//! not expose (it mints a fresh store per invocation). These tests therefore drive `tools/call`
//! through the transport-agnostic `service_registry` with one persistent `PageStore`, exactly as
//! `tests/trace.rs` and `tests/size_discipline.rs` do.
//!
//! A page is measured as the carried `tools/call` result the transport emits (#84): the §3.3
//! envelope at top level plus one serialized `text` content block and `structuredContent`. The
//! JSON-RPC envelope rides on top and is paid for by `ENVELOPE_RESERVE_BYTES`, so the usable
//! carried body is `PAGE_CAP_BYTES - ENVELOPE_RESERVE_BYTES`.
//!
//! `explain`'s path form runs through `ExplainTool`, which shares the server's `PageStore`; the
//! tool pages the path rather than sending it whole (#75).

use ontograph::discover::{PolicyMode, Validation, ViolationPolicy, WritePolicy};
use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::pack::load_pack;
use ontograph::page::{PageConfig, PageStore};
use ontograph::response::{
    Citation, Completeness, ExtractionTrust, Fact, PAGE_CAP_BYTES, STATE_HANDLE_TTL_SECONDS,
    Status, ToolResponse, Validity,
};
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::tools::{ToolRequest, service_registry};
use ontograph::transport::usable_payload_bytes;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const DEFAULT_GRAPH: &str = "urn:graph:default";
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const PACK_IRI_PREFIX: &str = "urn:graph:pack:";

const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_GENERATED: &str = "http://www.w3.org/ns/prov#generated";
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const OWL_DATATYPE_PROPERTY: &str = "http://www.w3.org/2002/07/owl#DatatypeProperty";

// #32 owns the validity vocabulary; the `urn:tg:` spike terms are the interim stand-ins.
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";
const VALID_FROM: &str = "2020-01-01T00:00:00Z";

const FX: &str = "https://graph-rag.example/t37/pack#";

/// Each query row's assertion actor names the row, so a citation can be tied back to its fact.
const ROW_ASSERTOR_PREFIX: &str = "did:example:t72-row-";
/// Each fan-out trace edge's assertion actor names the edge.
const EDGE_ASSERTOR_PREFIX: &str = "did:example:t72-edge-";

/// The 120-row fixture `tests/http_transport.rs` pages, queried at its `LIMIT 100` row cap.
const FIXTURE_ROWS: usize = 120;
const FIXTURE_LIMIT: usize = 100;

/// A page count no honest pager needs; a runaway loop fails here instead of hanging the suite.
const MAX_PAGES: usize = 200;

/// How many pages beyond the byte-ideal count a row-granular pager may waste.
const PAGE_SLACK: usize = 2;

// ---------------------------------------------------------------------------
// Shared fixtures
// ---------------------------------------------------------------------------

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

fn iri(local: &str) -> String {
    format!("{FX}{local}")
}

fn config() -> PageConfig {
    PageConfig {
        page_bytes: PAGE_CAP_BYTES,
        ttl_seconds: STATE_HANDLE_TTL_SECONDS,
    }
}

fn fresh_pages() -> Mutex<PageStore> {
    Mutex::new(PageStore::new(config()))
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

/// The #66 per-graph pack digest binding, so rows in the default graph are citable.
fn binding_quads(digest: &str) -> Vec<Quad> {
    let pack = format!("{PACK_IRI_PREFIX}{digest}");
    vec![
        Quad::new(
            node(DEFAULT_GRAPH),
            node(PROV_DERIVED_FROM),
            Term::NamedNode(node(&pack)),
            provenance(),
        ),
        Quad::new(
            node(&pack),
            node(PROV_VALUE),
            literal(&format!("sha256:{digest}")),
            provenance(),
        ),
    ]
}

/// A managed assertion (#35): identity, data graph, an actor and an open validity interval.
fn assertion_quads(data: &Quad, assertion: &str, assertor: &str, from: &str) -> Vec<Quad> {
    let graph = provenance();
    let statement = node(assertion);
    vec![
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
            named(DEFAULT_GRAPH),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(PROV_ATTRIBUTED_TO),
            named(assertor),
            graph.clone(),
        ),
        Quad::new(statement, node(TG_VALID_FROM), literal(from), graph),
    ]
}

/// One dated `prov:Activity` that created `generated`; the #43 fold needs it for an edge to
/// count as managed and current.
fn activity_quads(activity: &str, at: &str, version: u64, generated: &[&str]) -> Vec<Quad> {
    let mut quads = vec![
        Quad::new(
            node(activity),
            node(RDF_TYPE),
            named(PROV_ACTIVITY),
            provenance(),
        ),
        Quad::new(
            node(activity),
            node(PROV_STARTED),
            literal(at),
            provenance(),
        ),
        Quad::new(
            node(activity),
            node(TG_VALID_FROM),
            literal(at),
            provenance(),
        ),
        Quad::new(
            node(activity),
            node(TG_HEAD_VERSION),
            literal(&version.to_string()),
            provenance(),
        ),
    ];
    for target in generated {
        quads.push(Quad::new(
            node(activity),
            node(PROV_GENERATED),
            named(target),
            provenance(),
        ));
    }
    quads
}

// ---------------------------------------------------------------------------
// `query`: a 120-row fixture whose rows have distinguishable citations
// ---------------------------------------------------------------------------

fn row_assertor(index: usize) -> String {
    format!("{ROW_ASSERTOR_PREFIX}{index:03}")
}

/// The 120-row fixture with one reified assertion per row, each naming the row's actor, so a
/// page's citation array can be matched back to the rows it actually returned.
fn query_store(rows: usize) -> MemoryStore {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let digest = "0".repeat(64);
    let filler = "x".repeat(700);
    let mut quads = vec![Quad::new(
        node("urn:ex:label"),
        node(RDF_TYPE),
        named(OWL_DATATYPE_PROPERTY),
        GraphName::DefaultGraph,
    )];
    for index in 0..rows {
        let data = Quad::new(
            node(&format!("urn:ex:item{index:03}")),
            node("urn:ex:label"),
            literal(&format!("{index:03}-{filler}")),
            GraphName::DefaultGraph,
        );
        quads.push(data.clone());
        quads.extend(assertion_quads(
            &data,
            &format!("urn:assertion:t72-row-{index:03}"),
            &row_assertor(index),
            VALID_FROM,
        ));
    }
    quads.extend(binding_quads(&digest));
    commit(&store, &quads, "t72-query-fixture");
    store
}

const QUERY: &str = "SELECT ?s ?o WHERE { ?s <urn:ex:label> ?o } LIMIT 100";

// ---------------------------------------------------------------------------
// `trace`: a fan-out whose edges have distinguishable citations
// ---------------------------------------------------------------------------

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn fixture_store() -> (MemoryStore, String) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the fixture pack loads");
    (store, loaded.pack_digest)
}

fn edge_assertor(index: usize) -> String {
    format!("{EDGE_ASSERTOR_PREFIX}{index:04}")
}

/// A current managed assertion for one fan-out edge.
fn edge_assertion(index: usize, data: &Quad) -> Vec<Quad> {
    let assertion = format!("urn:assertion:t72-edge-{index:04}");
    let activity = format!("urn:activity:t72-edge-{index:04}");
    let mut quads = assertion_quads(&data, &assertion, &edge_assertor(index), VALID_FROM);
    quads.push(Quad::new(
        node(&assertion),
        node(PROV_GENERATED_BY),
        named(&activity),
        provenance(),
    ));
    quads.extend(activity_quads(
        &activity,
        VALID_FROM,
        index as u64 + 2,
        &[assertion.as_str()],
    ));
    quads
}

/// The fixture path (`test-1 verifies story-1`, `story-1 satisfies requirement-1`) plus a fan-out
/// of `fx:satisfies` edges from `story-1`, each with its own assertion actor.
fn fan_out_store(edges: usize, width: usize) -> (MemoryStore, String, Vec<String>) {
    let (store, digest) = fixture_store();
    let mut quads = Vec::new();
    let mut leaves = Vec::new();
    for index in 0..edges {
        let leaf = format!("urn:ex:t72-requirement-{index:04}-{}", "x".repeat(width));
        quads.push(Quad::new(
            node(&leaf),
            node(RDF_TYPE),
            named(&iri("Requirement")),
            GraphName::DefaultGraph,
        ));
        let data = Quad::new(
            node(&iri("story-1")),
            node(&iri("satisfies")),
            Term::NamedNode(node(&leaf)),
            GraphName::DefaultGraph,
        );
        quads.extend(edge_assertion(index, &data));
        quads.push(data);
        leaves.push(leaf);
    }
    commit(&store, &quads, "t72-fan-out");
    (store, digest, leaves)
}

// ---------------------------------------------------------------------------
// Driving `tools/call` through the registry with one persistent page store
// ---------------------------------------------------------------------------

fn try_dispatch(
    store: &MemoryStore,
    pages: &Mutex<PageStore>,
    tool: &str,
    arguments: Value,
) -> Result<ToolResponse, String> {
    let store: &(dyn Store + Send + Sync) = store;
    let registry = service_registry(
        store,
        PolicyMode::Lenient,
        pages,
        WritePolicy::Disabled,
        ViolationPolicy::Fail,
        Validation::Unvalidated,
    );
    let request = ToolRequest {
        tool: tool.to_owned(),
        input: arguments.to_string(),
    };
    match registry.dispatch(&request) {
        Some(Ok(response)) => Ok(response),
        Some(Err(error)) => Err(error.to_string()),
        None => panic!("{tool} is registered"),
    }
}

fn dispatch(store: &MemoryStore, pages: &Mutex<PageStore>, tool: &str, arguments: Value) -> Value {
    let response = try_dispatch(store, pages, tool, arguments).unwrap_or_else(|error| {
        panic!("{tool} must answer with a tool result, not a fault: {error}")
    });
    serde_json::to_value(response).expect("the tool result serializes")
}

/// Page a first call to completion: every continuation carries only the minted handle and cursor.
fn page_through(
    store: &MemoryStore,
    pages: &Mutex<PageStore>,
    tool: &str,
    first_arguments: Value,
) -> Vec<Value> {
    let mut frames = vec![dispatch(store, pages, tool, first_arguments)];
    loop {
        let last = frames.last().expect("at least one page");
        assert_eq!(
            last["status"],
            json!("ok"),
            "page {} of {tool} must be an answer: {last}",
            frames.len()
        );
        if last["completeness"]["complete"] == json!(true) {
            break;
        }
        assert!(
            frames.len() < MAX_PAGES,
            "paging never converged after {} pages",
            frames.len()
        );
        let handle = field(last, "handle")
            .unwrap_or_else(|| panic!("page {} mints a state handle: {last}", frames.len()));
        let cursor = field(last, "next_cursor")
            .unwrap_or_else(|| panic!("page {} carries a next cursor: {last}", frames.len()));
        frames.push(dispatch(
            store,
            pages,
            tool,
            json!({"handle": handle, "cursor": cursor}),
        ));
    }
    frames
}

// ---------------------------------------------------------------------------
// Wire helpers
// ---------------------------------------------------------------------------

fn field(page: &Value, name: &str) -> Option<String> {
    page["completeness"][name].as_str().map(str::to_owned)
}

fn number(page: &Value, name: &str) -> usize {
    page["completeness"][name]
        .as_u64()
        .unwrap_or_else(|| panic!("a page reports completeness.{name}: {page}")) as usize
}

fn facts(page: &Value) -> Vec<Value> {
    page["facts"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("a query page carries its facts: {page}"))
}

fn path(page: &Value) -> Vec<String> {
    page["path"]
        .as_array()
        .unwrap_or_else(|| panic!("a trace page carries its path: {page}"))
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn citations(page: &Value) -> Vec<Citation> {
    serde_json::from_value(page["citations"].clone())
        .expect("citations are the §3.3 citation objects")
}

/// The `tools/call` result the transport emits (#84): the §3.3 envelope at top level plus the
/// same envelope as one serialized `text` content block and as `structuredContent`.
fn carried(page: &Value) -> Value {
    let text = page.to_string();
    let structured = page.clone();
    let mut object = page.clone();
    object
        .as_object_mut()
        .expect("a page is a JSON object")
        .insert("resultType".to_owned(), json!("complete"));
    object
        .as_object_mut()
        .expect("a page is a JSON object")
        .insert(
            "content".to_owned(),
            json!([{"type": "text", "text": text}]),
        );
    object
        .as_object_mut()
        .expect("a page is a JSON object")
        .insert("structuredContent".to_owned(), structured);
    object
}

/// The wire-frame size the page cap applies to: the carried result, not the bare envelope.
fn carried_bytes(page: &Value) -> usize {
    serde_json::to_vec(&carried(page))
        .expect("the carried page serializes")
        .len()
}

/// The complete, unpaged query result rebuilt from its pages, so the byte-ideal bound uses the
/// carried payload rather than trusting the pager's own `full_result_bytes`.
fn carried_full_query_bytes(frames: &[Value], total: usize) -> usize {
    let mut full_facts = Vec::new();
    let mut citations = Vec::new();
    for frame in frames {
        full_facts.extend(facts(frame));
        citations.extend(
            frame["citations"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| panic!("a query page carries its citations: {frame}")),
        );
    }
    // `path` and `ontology_terms` are off-span: they ride whole on every page, not sliced.
    let path = frames
        .first()
        .and_then(|frame| frame["path"].as_array().cloned())
        .unwrap_or_default();
    let ontology_terms = frames
        .first()
        .and_then(|frame| frame["ontology_terms"].as_array().cloned())
        .unwrap_or_default();
    let full = json!({
        "status": "ok",
        "facts": full_facts,
        "citations": citations,
        "path": path,
        "ontology_terms": ontology_terms,
        "completeness": {
            "returned": total,
            "offset": 0,
            "total_matches": total,
            "remaining": 0,
            "complete": true,
        },
    });
    carried_bytes(&full)
}

/// The row index a query fact names: the fixture's subject is `<urn:ex:itemNNN>`.
fn row_index(fact: &Value) -> usize {
    let text = fact["text"]
        .as_str()
        .unwrap_or_else(|| panic!("a query row carries text: {fact}"));
    let marker = "urn:ex:item";
    let at = text
        .find(marker)
        .unwrap_or_else(|| panic!("the row names its subject: {text}"));
    let digits: String = text[at + marker.len()..]
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("the row's subject carries its index: {text}"))
}

/// The fan-out index a trace path entry names, if it names one of the fixture's leaves.
fn leaf_index(entry: &str) -> Option<usize> {
    let marker = "t72-requirement-";
    let at = entry.find(marker)?;
    let digits: String = entry[at + marker.len()..]
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// The usable body under the declared page cap, as `src/transport.rs` defines it.
fn usable() -> usize {
    usable_payload_bytes(PAGE_CAP_BYTES)
}

// ---------------------------------------------------------------------------
// Criterion 1: a page's citations are exactly the citations of its rows.
// ---------------------------------------------------------------------------

#[test]
fn every_paged_query_row_carries_exactly_its_own_citation() {
    let store = query_store(FIXTURE_ROWS);
    let pages = fresh_pages();

    let frames = page_through(&store, &pages, "query", json!({"sparql": QUERY}));
    assert!(
        frames.len() > 1,
        "the 120-row fixture is larger than one page, got {} page(s)",
        frames.len()
    );

    let total = number(&frames[0], "total_matches");
    assert_eq!(
        total, FIXTURE_LIMIT,
        "the fixture is queried at its {FIXTURE_LIMIT}-row cap"
    );

    for (index, frame) in frames.iter().enumerate() {
        let rows = facts(frame);
        let page_citations = citations(frame);
        assert!(
            !rows.is_empty(),
            "page {} returns rows, not an empty shell: {frame}",
            index + 1
        );
        assert_eq!(
            page_citations.len(),
            rows.len(),
            "page {} must cite each of its {} rows exactly once, not carry the whole result's \
             {} citations: {frame}",
            index + 1,
            rows.len(),
            total
        );
        for (row, citation) in rows.iter().zip(&page_citations) {
            let row_index = row_index(row);
            assert_eq!(
                citation.assertor,
                row_assertor(row_index),
                "page {} cites row {row_index} with another row's assertor: {frame}",
                index + 1
            );
        }
    }

    // A scoped page cannot be carrying the first page's array: it has fewer rows than the result.
    assert!(
        facts(&frames[0]).len() < total,
        "page 1 already returns all {total} rows, so it cannot distinguish scoped citations"
    );
}

// ---------------------------------------------------------------------------
// Criterion 2: pages track bytes, not one page per row.
// ---------------------------------------------------------------------------

#[test]
fn paged_query_converges_on_bytes_not_one_page_per_row() {
    let store = query_store(FIXTURE_ROWS);
    let pages = fresh_pages();

    let frames = page_through(&store, &pages, "query", json!({"sparql": QUERY}));
    let total = number(&frames[0], "total_matches");
    assert_eq!(total, FIXTURE_LIMIT);

    let full_bytes = field(&frames[0], "full_result_bytes")
        .unwrap_or_else(|| panic!("a paged result publishes full_result_bytes: {}", frames[0]));
    let carried_full = carried_full_query_bytes(&frames, total);
    assert_eq!(
        full_bytes
            .parse::<usize>()
            .expect("full_result_bytes is a byte count"),
        carried_full,
        "full_result_bytes counts the carried payload (#84), not the bare envelope: {}",
        frames[0]
    );
    let budget = usable();
    let ideal = carried_full.div_ceil(budget);

    assert!(
        frames.len() <= ideal + PAGE_SLACK,
        "a result of {total} rows and {carried_full} carried bytes fits about {ideal} pages of \
         {budget} usable bytes; the pager took {} pages because every page carries the whole \
         citation array",
        frames.len()
    );
    assert!(
        frames.len() < total,
        "paging must cost fewer pages than there are rows ({total}); got {}",
        frames.len()
    );
}

// ---------------------------------------------------------------------------
// Criterion 3: trace frames scope path and citations to their entries.
// ---------------------------------------------------------------------------

#[test]
fn every_paged_trace_frame_scopes_path_and_citations_to_its_entries() {
    let (store, digest, leaves) = fan_out_store(140, 180);
    let pages = fresh_pages();

    let frames = page_through(&store, &pages, "trace", json!({"from": iri("test-1")}));
    assert!(
        frames.len() > 1,
        "the fan-out path is larger than one page, got {} page(s)",
        frames.len()
    );

    let mut entries = Vec::new();
    for (index, frame) in frames.iter().enumerate() {
        let page_path = path(frame);
        let page_citations = citations(frame);
        let returned = number(frame, "returned");
        assert_eq!(
            page_path.len(),
            returned,
            "page {} returns the path entries it counts: {frame}",
            index + 1
        );
        assert_eq!(
            page_path.len(),
            page_citations.len(),
            "page {} must cite every path entry it returns, {} entries but {} citations: {frame}",
            index + 1,
            page_path.len(),
            page_citations.len()
        );
        for (entry, citation) in page_path.iter().zip(&page_citations) {
            if let Some(leaf) = leaf_index(entry) {
                assert_eq!(
                    citation.assertor,
                    edge_assertor(leaf),
                    "page {} pairs `{entry}` with another edge's citation: {frame}",
                    index + 1
                );
            } else {
                assert_eq!(
                    citation.assertor,
                    format!("{PACK_IRI_PREFIX}{digest}"),
                    "page {} pairs the pack edge `{entry}` with the wrong citation: {frame}",
                    index + 1
                );
            }
            entries.push(entry.clone());
        }
    }

    for leaf in &leaves {
        let count = entries.iter().filter(|entry| entry.contains(leaf)).count();
        assert_eq!(
            count, 1,
            "the fan-out edge to {leaf} must arrive exactly once, got {count}"
        );
    }
}

// ---------------------------------------------------------------------------
// Criterion 4: the #48 paging contract keeps its meaning.
// ---------------------------------------------------------------------------

#[test]
fn paged_query_keeps_the_page_contract_fields_and_rows() {
    let store = query_store(FIXTURE_ROWS);
    let pages = fresh_pages();

    let frames = page_through(&store, &pages, "query", json!({"sparql": QUERY}));
    let total = number(&frames[0], "total_matches");
    let full_bytes =
        field(&frames[0], "full_result_bytes").expect("a paged result publishes full_result_bytes");

    let mut offset = 0usize;
    let mut rows = Vec::new();
    for (index, frame) in frames.iter().enumerate() {
        let body = carried_bytes(frame);
        assert!(
            body <= usable(),
            "page {} is {body} carried bytes, over the {} usable under the {PAGE_CAP_BYTES} byte \
             cap",
            index + 1,
            usable()
        );

        let returned = number(frame, "returned");
        let page_offset = number(frame, "offset");
        let remaining = number(frame, "remaining");
        let page_total = number(frame, "total_matches");
        assert_eq!(
            page_offset,
            offset,
            "page {} starts where the previous page stopped: {frame}",
            index + 1
        );
        assert_eq!(
            page_total,
            total,
            "page {} reports the whole result's size: {frame}",
            index + 1
        );
        assert_eq!(
            returned + page_offset + remaining,
            total,
            "page {} counts add up: returned + offset + remaining = total_matches",
            index + 1
        );
        assert_eq!(
            field(frame, "full_result_bytes"),
            Some(full_bytes.clone()),
            "page {} publishes one unchanged full_result_bytes: {frame}",
            index + 1
        );

        let page_rows = facts(frame);
        assert_eq!(
            page_rows.len(),
            returned,
            "page {} returns the rows it counts: {frame}",
            index + 1
        );
        rows.extend(page_rows.iter().map(row_index));

        let last = index + 1 == frames.len();
        assert_eq!(
            frame["completeness"]["complete"],
            json!(last),
            "page {} marks itself complete only when it is the last page: {frame}",
            index + 1
        );
        if last {
            assert_eq!(
                remaining, 0,
                "the final page has nothing remaining: {frame}"
            );
            assert!(
                field(frame, "next_cursor").is_none(),
                "the final page offers no further cursor: {frame}"
            );
        } else {
            assert!(
                remaining > 0,
                "an intermediate page leaves a remainder: {frame}"
            );
            assert!(
                field(frame, "handle").is_some_and(|handle| !handle.is_empty()),
                "an intermediate page names its state handle: {frame}"
            );
            assert!(
                field(frame, "next_cursor").is_some_and(|cursor| !cursor.is_empty()),
                "an intermediate page carries its next cursor: {frame}"
            );
        }
        offset += returned;
    }

    assert_eq!(offset, total, "every row was returned");
    rows.sort_unstable();
    rows.dedup();
    assert_eq!(
        rows.len(),
        total,
        "a row was returned twice across the pages: {rows:?}"
    );
    assert_eq!(
        rows,
        (0..total).collect::<Vec<_>>(),
        "the pages reassemble every fixture row exactly once"
    );

    // A continuation is not implied by state: the cursor without its handle, and the handle
    // without its cursor, each fail to continue the result.
    let first = &frames[0];
    let handle = field(first, "handle").expect("page 1 mints a handle");
    let cursor = field(first, "next_cursor").expect("page 1 carries a cursor");
    for (what, arguments) in [
        ("a cursor without its handle", json!({"cursor": cursor})),
        ("a handle without its cursor", json!({"handle": handle})),
    ] {
        let outcome = try_dispatch(&store, &pages, "query", arguments);
        match outcome {
            Ok(response) => {
                let value = serde_json::to_value(&response).expect("a refusal serializes");
                assert_ne!(
                    value["status"],
                    json!("ok"),
                    "{what} must not be answered as a page: {value}"
                );
            }
            // An argument fault is also a refusal to continue; either way it is not a page.
            Err(_) => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Criterion 5: `explain`'s path form is paged by the tool itself and stays parallel (#75).
//
// The tool shares the server's `PageStore`; every page must cite each path entry with that
// entry's citation, and every entry must arrive exactly once.
// ---------------------------------------------------------------------------

#[test]
fn paged_explain_path_keeps_path_and_citations_parallel() {
    let (store, digest, leaves) = fan_out_store(140, 180);
    let tool_pages = fresh_pages();

    let frames = page_through(
        &store,
        &tool_pages,
        "explain",
        json!({"from": iri("test-1")}),
    );
    assert!(
        frames.len() > 1,
        "the fan-out path is larger than one page, got {} page(s)",
        frames.len()
    );

    let mut entries: Vec<String> = Vec::new();
    for (index, frame) in frames.iter().enumerate() {
        let page_path = path(frame);
        let page_citations = citations(frame);
        assert_eq!(
            page_path.len(),
            page_citations.len(),
            "page {} must cite every path entry it returns, {} entries but {} citations",
            index + 1,
            page_path.len(),
            page_citations.len()
        );
        for (entry, citation) in page_path.iter().zip(&page_citations) {
            if let Some(leaf) = leaf_index(entry) {
                assert_eq!(
                    citation.assertor,
                    edge_assertor(leaf),
                    "page {} pairs `{entry}` with another edge's citation",
                    index + 1
                );
            } else {
                assert_eq!(
                    citation.assertor,
                    format!("{PACK_IRI_PREFIX}{digest}"),
                    "page {} pairs the pack edge `{entry}` with the wrong citation",
                    index + 1
                );
            }
            entries.push(entry.clone());
        }
    }

    for leaf in &leaves {
        let count = entries.iter().filter(|entry| entry.contains(leaf)).count();
        assert_eq!(
            count, 1,
            "the fan-out edge to {leaf} must arrive exactly once, got {count}"
        );
    }
}

// ---------------------------------------------------------------------------
// Review guard: `page()` drops the off-span vector, and `first` serves the single-page case too.
// A facts result that carries a path loses the path silently; `first` on a path result empties the
// path and still says complete. Neither is a legal answer (§3.4: refusal over truncation).
// ---------------------------------------------------------------------------

fn fact(text: &str) -> Fact {
    Fact {
        text: text.to_owned(),
        extraction_trust: ExtractionTrust::Curated,
    }
}

fn citation(assertor: &str) -> Citation {
    Citation {
        graph: DEFAULT_GRAPH.to_owned(),
        assertor: assertor.to_owned(),
        validity: Validity {
            from: None,
            to: None,
        },
        pack_digest: Some(format!("sha256:{}", "0".repeat(64))),
        extraction_trust: ExtractionTrust::Curated,
    }
}

/// An already-complete result whose own completeness counts cover its `entries` span entries.
fn unpaged_response(
    facts: Vec<Fact>,
    citations: Vec<Citation>,
    path: Vec<String>,
    entries: usize,
) -> ToolResponse {
    ToolResponse {
        meta: None,
        status: Status::Ok,
        facts,
        citations,
        path,
        ontology_terms: Vec::new(),
        completeness: Completeness {
            returned: entries,
            offset: 0,
            total_matches: entries,
            remaining: 0,
            complete: true,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: None,
        },
    }
}

#[test]
fn an_unpaged_result_keeps_its_off_span_vector() {
    let full_facts = vec![fact("fact 00000"), fact("fact 00001"), fact("fact 00002")];
    let full_citations: Vec<Citation> = (0..full_facts.len())
        .map(|index| citation(&format!("did:example:t72-citation-{index:03}")))
        .collect();
    let full_path: Vec<String> = (0..2)
        .map(|index| format!("urn:ex:t72-path-{index}"))
        .collect();
    let response = unpaged_response(
        full_facts.clone(),
        full_citations.clone(),
        full_path.clone(),
        full_facts.len(),
    );

    let mut pager = PageStore::new(config());
    let page = pager
        .first(response, 1_000)
        .expect("a result inside the cap is answered as one page, not refused");

    assert!(page.completeness.complete, "one page is complete: {page:?}");
    assert_eq!(
        page.facts, full_facts,
        "every fact survives the single-page path"
    );
    assert_eq!(
        page.citations, full_citations,
        "every citation survives the single-page path"
    );
    assert_eq!(
        page.path, full_path,
        "an unpaged result that carries a path must keep it; dropping it is a silent loss on a \
         page that still says complete"
    );
}

#[test]
fn first_on_a_path_result_does_not_return_an_empty_page() {
    let full_path: Vec<String> = (0..3)
        .map(|index| format!("urn:ex:t72-path-{index}"))
        .collect();
    let full_citations: Vec<Citation> = full_path
        .iter()
        .enumerate()
        .map(|(index, _)| citation(&format!("did:example:t72-path-citation-{index:03}")))
        .collect();
    let response = unpaged_response(
        Vec::new(),
        full_citations.clone(),
        full_path.clone(),
        full_path.len(),
    );

    let mut pager = PageStore::new(config());
    let page = pager.first(response, 1_000).expect(
        "a complete path result is a legal unpaged result; `first` must page its path, not empty it",
    );

    assert!(
        page.completeness.complete,
        "the returned page claims to be complete: {page:?}"
    );
    assert!(
        !page.path.is_empty(),
        "`first` must not answer a path result with an empty page while claiming complete: {page:?}"
    );
    assert_eq!(
        page.path, full_path,
        "the path survives `first`, entry for entry"
    );
    assert_eq!(
        page.citations, full_citations,
        "the path's parallel citations survive `first`"
    );
}

// ---------------------------------------------------------------------------
// Criterion 6 (#75): `explain` by IRI is one frame or a refusal, never an over-cap frame.
// ---------------------------------------------------------------------------

/// One managed assertion whose object literal exceeds the page cap on its own.
fn oversized_explanation_store() -> MemoryStore {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let data = Quad::new(
        node("urn:ex:t75-big"),
        node("urn:ex:blob"),
        literal(&"x".repeat(40_000)),
        GraphName::DefaultGraph,
    );
    let assertion = "urn:assertion:t75-big";
    let activity = "urn:activity:t75-big";
    let mut quads = vec![data.clone()];
    quads.extend(assertion_quads(
        &data,
        assertion,
        "did:example:t75",
        VALID_FROM,
    ));
    quads.push(Quad::new(
        node(assertion),
        node(PROV_GENERATED_BY),
        named(activity),
        provenance(),
    ));
    quads.extend(activity_quads(activity, VALID_FROM, 2, &[assertion]));
    commit(&store, &quads, "t75-oversized");
    store
}

#[test]
fn an_over_cap_explain_by_iri_is_refused_with_a_hint() {
    let store = oversized_explanation_store();
    let pages = fresh_pages();
    let refusal = dispatch(&store, &pages, "explain", json!({"iri": "urn:ex:t75-big"}));

    assert_eq!(
        refusal["status"],
        json!("refused"),
        "one explanation larger than the page cap is refused, not sent whole: {refusal}"
    );
    assert_eq!(
        refusal["completeness"]["handle"],
        Value::Null,
        "a refused explanation mints no paging handle: {refusal}"
    );
    let note = refusal["completeness"]["note"]
        .as_str()
        .unwrap_or_else(|| panic!("the refusal carries its corrective hint: {refusal}"));
    assert!(
        note.contains("narrow") || note.contains("assertion"),
        "the hint tells the caller how to narrow the request: {note}"
    );
}

#[test]
fn a_small_explain_by_iri_stays_one_complete_frame() {
    let (store, _digest, _leaves) = fan_out_store(2, 10);
    let pages = fresh_pages();
    let answer = dispatch(
        &store,
        &pages,
        "explain",
        json!({"iri": "urn:assertion:t72-edge-0000"}),
    );

    assert_eq!(
        answer["status"],
        json!("ok"),
        "the small explanation answers: {answer}"
    );
    assert_eq!(
        answer["completeness"]["complete"],
        json!(true),
        "an explanation that fits is not made partial: {answer}"
    );
    assert_eq!(
        answer["completeness"]["handle"],
        Value::Null,
        "an unpaged explanation mints no handle: {answer}"
    );
}

#[test]
fn an_unknown_explain_page_handle_is_a_refusal_not_a_fault() {
    let store = oversized_explanation_store();
    let pages = fresh_pages();
    let refusal = dispatch(
        &store,
        &pages,
        "explain",
        json!({"handle": "0123456789abcdef0123456789abcdef", "cursor": "c1"}),
    );

    assert_eq!(
        refusal["status"],
        json!("refused"),
        "a page failure is a refusal result, not -32603: {refusal}"
    );
    assert!(
        refusal["completeness"]["note"].as_str().is_some(),
        "the refusal carries its corrective hint: {refusal}"
    );
}
