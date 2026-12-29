// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #48 red tests: size discipline — page cap, explicit handle + cursor, refusal, partial
//! marking (service spec §3.3–§3.4).
//!
//! Pinned here, and nothing else:
//! - the declared page cap is 32 KiB and every page leaves at least 4 KiB for the JSON-RPC
//!   envelope; a page is never sized by row count alone (#15);
//! - a 779,431-byte legal result pages through an explicit, server-minted state handle plus an
//!   opaque cursor; every emitted frame parses as JSON and the facts reassemble exactly, in
//!   order, with none dropped or truncated;
//! - a result that cannot fit one page — one fact larger than the usable body, or a cap below
//!   the envelope reserve — is **refused** with a narrowing hint, never emitted as a partial
//!   or truncated answer;
//! - every partial page sets the completeness fields (`returned`, `offset`, `total_matches`,
//!   `remaining`, `complete`, `handle`, `next_cursor`, `full_result_bytes`, `note`), and only
//!   the final page says `complete: true`;
//! - the handle expires at the **configured** TTL, is minted per server and is useless without
//!   its cursor: no session and no implicit state (#8, #15);
//! - the query engine's implicit `.take(100)` refuses an over-limit result with a hint instead
//!   of silently dropping the rows past the cap (the #46 review note on #48).
//!
//! None of it is implemented here. The seam these tests assume:
//!
//! ```ignore
//! // ontograph::page
//! pub struct PageConfig {
//!     /// Declared page cap in bytes, JSON-RPC envelope included.
//!     pub page_bytes: usize,
//!     /// Lifetime of a minted state handle, in seconds.
//!     pub ttl_seconds: u64,
//! }
//!
//! pub struct PageStore { /* the full results this server minted handles for */ }
//!
//! impl PageStore {
//!     pub fn new(config: PageConfig) -> Self;
//!
//!     /// Page 1 of one complete result. Mints a handle only when the result does not fit one
//!     /// page. `now_seconds` is the read's wall clock: production passes `SystemTime`, tests
//!     /// pin it so the TTL is observable without sleeping.
//!     pub fn first(&mut self, response: ToolResponse, now_seconds: u64)
//!         -> Result<ToolResponse, PageError>;
//!
//!     /// The next page of a result this store already minted. The call carries only the
//!     /// handle and cursor — no session, no re-submitted tool request.
//!     pub fn follow(&mut self, handle: &str, cursor: &str, now_seconds: u64)
//!         -> Result<ToolResponse, PageError>;
//! }
//!
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! pub enum PageErrorKind { OverCap, StateHandleExpired, UnknownStateHandle, UnknownCursor }
//!
//! pub struct PageError { /* kind, message, hint */ }
//! impl PageError {
//!     pub fn kind(&self) -> PageErrorKind;
//!     pub fn hint(&self) -> Option<&str>;
//! }
//! impl std::fmt::Display for PageError { /* message, like QueryError */ }
//! impl std::error::Error for PageError {}
//! ```
//!
//! A page is measured as the carried `tools/call` result the transport emits (#84): the §3.3
//! envelope at top level plus one serialized `text` content block and `structuredContent`. The
//! JSON-RPC envelope rides on top, and that is what the reserve pays for. The pagination fields
//! travel inside `completeness`, as §3.3 writes them.
//!
//! The refusals are asserted on `PageError` (kind + hint): mapping a refusal to
//! `status: "refused"` on the wire is the tool handler's job (#47, #49) and is not re-pinned
//! here.

use ontograph::discover::PolicyMode;
use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::page::{PageConfig, PageError, PageErrorKind, PageStore};
use ontograph::query::{MAX_LIMIT, QueryConfig, execute, parse};
use ontograph::response::{
    ENVELOPE_RESERVE_BYTES, ExtractionTrust, Fact, PAGE_CAP_BYTES, STATE_HANDLE_TTL_SECONDS,
    ToolResponse,
};
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::transport::usable_payload_bytes;
use serde_json::{Value, json};
use std::path::Path;

/// The #15 oversized result that must page cleanly (service spec §3.4).
const SPIKE_FULL_RESULT_BYTES: usize = 779_431;

/// A page count no honest pager needs; a runaway loop fails here instead of hanging the suite.
const MAX_PAGES: usize = 200;

fn config(page_bytes: usize) -> PageConfig {
    PageConfig {
        page_bytes,
        ttl_seconds: STATE_HANDLE_TTL_SECONDS,
    }
}

fn fact(index: usize) -> Fact {
    Fact {
        text: format!("fact {index:05}"),
        extraction_trust: ExtractionTrust::Curated,
    }
}

/// The complete, unpaged result: `complete: true` until the pager decides otherwise.
///
/// Built from its wire form so the fixture stays a legal `ToolResponse` when `completeness`
/// grows the pagination fields (#48) — the envelope, not this test, owns those keys.
fn full_response(facts: Vec<Fact>) -> ToolResponse {
    let total = facts.len();
    let value = json!({
        "status": "ok",
        "facts": facts,
        "citations": [{
            "graph": "urn:graph:default",
            "assertor": "did:example:pack-authority",
            "validity": {"from": null, "to": null},
            "packDigest": format!("sha256:{}", "0".repeat(64)),
        }],
        "path": [],
        "ontology_terms": ["urn:ex:postedTo"],
        "completeness": {
            "returned": total,
            "offset": 0,
            "total_matches": total,
            "remaining": 0,
            "complete": true,
        },
    });
    serde_json::from_value(value).expect("the fixture is a legal tool result")
}

/// The `tools/call` result the transport emits (#84): the §3.3 envelope at top level plus the
/// same envelope as one serialized `text` content block and as `structuredContent`.
fn carried(response: &ToolResponse) -> Value {
    let envelope = serde_json::to_value(response).expect("the tool result serializes");
    let text = envelope.to_string();
    let structured = envelope.clone();
    let mut object = envelope;
    object
        .as_object_mut()
        .expect("a tool result serializes to a JSON object")
        .insert("resultType".to_owned(), json!("complete"));
    object
        .as_object_mut()
        .expect("a tool result serializes to a JSON object")
        .insert(
            "content".to_owned(),
            json!([{"type": "text", "text": text}]),
        );
    object
        .as_object_mut()
        .expect("a tool result serializes to a JSON object")
        .insert("structuredContent".to_owned(), structured);
    object
}

/// The wire-frame size the page cap applies to: the carried result, not the bare envelope.
fn carried_bytes(response: &ToolResponse) -> usize {
    serde_json::to_vec(&carried(response))
        .expect("the carried tool result serializes")
        .len()
}

fn wire(response: &ToolResponse) -> Value {
    serde_json::to_value(response).expect("the tool result serializes")
}

fn completeness(response: &ToolResponse) -> Value {
    wire(response)["completeness"].clone()
}

fn text_field(value: &Value, field: &str) -> Option<String> {
    value[field].as_str().map(str::to_owned)
}

fn text_field_of(response: &ToolResponse, field: &str) -> Option<String> {
    text_field(&completeness(response), field)
}

fn page_facts(response: &ToolResponse) -> Vec<Fact> {
    let wire = wire(response);
    serde_json::from_value(wire["facts"].clone()).expect("a page's facts deserialize")
}

/// The usable body budget under a declared cap: everything but the envelope reserve.
fn usable(page_bytes: usize) -> usize {
    page_bytes - ENVELOPE_RESERVE_BYTES
}

/// A narrowing hint tells the caller what to change; a bare "too large" does not.
fn is_narrowing_hint(hint: &str) -> bool {
    let hint = hint.to_lowercase();
    [
        "narrow",
        "smaller",
        "fewer",
        "reduce",
        "limit",
        "split",
        "shorter",
        "page size",
    ]
    .iter()
    .any(|word| hint.contains(word))
}

fn over_cap(error: &PageError, what: &str) {
    assert_eq!(
        error.kind(),
        PageErrorKind::OverCap,
        "{what} must be refused as over-cap, got {error}"
    );
    let hint = error
        .hint()
        .unwrap_or_else(|| panic!("{what} must carry a narrowing hint, got none"));
    assert!(
        is_narrowing_hint(hint),
        "{what}: the hint must tell the caller how to narrow the request, got {hint:?}"
    );
}

// ---------------------------------------------------------------------------
// AC 1: a 32 KiB page cap that reserves at least 4 KiB for the envelope.
// ---------------------------------------------------------------------------

#[test]
fn the_declared_cap_is_32_kib_and_reserves_at_least_4_kib_for_the_envelope() {
    assert_eq!(PAGE_CAP_BYTES, 32 * 1024, "the declared page cap is 32 KiB");
    assert!(
        ENVELOPE_RESERVE_BYTES >= 4 * 1024,
        "at least 4 KiB of every page is held back for the JSON-RPC envelope (#15)"
    );
    assert_eq!(
        usable_payload_bytes(PAGE_CAP_BYTES),
        PAGE_CAP_BYTES - ENVELOPE_RESERVE_BYTES,
        "the usable body is the cap minus the reserve, not the cap"
    );
    assert!(
        usable_payload_bytes(ENVELOPE_RESERVE_BYTES / 2) == 0,
        "a cap smaller than the reserve leaves no usable body at all"
    );
    assert_eq!(
        STATE_HANDLE_TTL_SECONDS, 900,
        "the state handle's baseline lifetime is 900 s (§3.4)"
    );
}

#[test]
fn a_result_that_fits_one_page_is_not_paged_and_mints_no_handle() {
    let full = full_response(vec![fact(0), fact(1), fact(2)]);
    let mut store = PageStore::new(config(PAGE_CAP_BYTES));

    let page = store
        .first(full.clone(), 1_000)
        .expect("a legal result inside the cap is answered, not refused");

    assert!(
        carried_bytes(&page) <= usable(PAGE_CAP_BYTES),
        "a single page's carried wire form still leaves the envelope reserve: {} > {}",
        carried_bytes(&page),
        usable(PAGE_CAP_BYTES)
    );
    assert_eq!(
        page.facts, full.facts,
        "the facts are the result, unchanged"
    );
    let completeness = completeness(&page);
    assert_eq!(completeness["complete"], serde_json::json!(true));
    assert_eq!(completeness["returned"], serde_json::json!(3));
    assert_eq!(completeness["total_matches"], serde_json::json!(3));
    assert_eq!(completeness["remaining"], serde_json::json!(0));
    assert!(
        text_field_of(&page, "handle").is_none(),
        "nothing left over means no state handle is minted"
    );
    assert!(
        text_field_of(&page, "next_cursor").is_none(),
        "a complete page carries no continuation cursor"
    );
}

#[test]
fn the_page_cap_is_enforced_at_the_declared_size_not_only_at_the_default() {
    // 8 KiB declared: 4 KiB body budget. If the size is hard-coded (or counted in rows), these
    // pages blow the declared cap.
    let declared = 8 * 1024;
    let full = full_response((0..200).map(fact).collect());
    let mut store = PageStore::new(config(declared));

    let mut pages = vec![
        store
            .first(full.clone(), 1_000)
            .expect("a legal result of 200 small facts pages"),
    ];
    let handle = text_field_of(&pages[0], "handle")
        .expect("a result past one page mints an explicit handle");
    while let Some(cursor) = text_field_of(pages.last().unwrap(), "next_cursor") {
        assert!(
            pages.len() < MAX_PAGES,
            "paging stopped making progress after {} pages",
            pages.len()
        );
        pages.push(
            store
                .follow(&handle, &cursor, 1_000)
                .expect("a live handle and its cursor continue the result"),
        );
    }

    assert!(pages.len() > 1, "200 facts do not fit 4 KiB of body");
    for page in &pages {
        assert!(
            carried_bytes(page) <= usable(declared),
            "every page's carried wire form fits the declared cap minus the reserve: {} > {}",
            carried_bytes(page),
            usable(declared)
        );
    }
    let reassembled: Vec<Fact> = pages.iter().flat_map(page_facts).collect();
    assert_eq!(
        reassembled, full.facts,
        "every fact arrives exactly once, in order"
    );
}

// ---------------------------------------------------------------------------
// AC 2 + AC 4: the #15 oversized result pages cleanly; every partial page is marked.
// ---------------------------------------------------------------------------

/// Build a legal result of at least `target` bytes out of small facts, like #15's 3,631 rows.
fn bulk_response(target: usize) -> ToolResponse {
    let seed = Fact {
        text: "x".repeat(190),
        extraction_trust: ExtractionTrust::MachineExtracted,
    };
    let per_fact = serde_json::to_vec(&seed).expect("a fact serializes").len() + 1;
    let count = target / per_fact + 1;
    let facts = (0..count)
        .map(|index| Fact {
            text: format!("{index:05} {}", "x".repeat(190)),
            extraction_trust: ExtractionTrust::MachineExtracted,
        })
        .collect();
    full_response(facts)
}

#[test]
fn a_779_kb_legal_result_pages_cleanly_with_no_truncated_frame() {
    let full = bulk_response(SPIKE_FULL_RESULT_BYTES);
    let full_bytes = carried_bytes(&full);
    let total = full.facts.len();
    assert!(
        full_bytes >= SPIKE_FULL_RESULT_BYTES,
        "the fixture's carried form is at least the 779,431-byte spike result, got {full_bytes}"
    );

    let mut store = PageStore::new(config(PAGE_CAP_BYTES));
    let mut pages = vec![
        store
            .first(full.clone(), 1_000)
            .expect("a 779 KB legal result pages; it is not refused and not truncated"),
    ];
    let handle = text_field_of(&pages[0], "handle")
        .expect("a result this large mints an explicit state handle");
    assert!(
        text_field_of(&pages[0], "next_cursor").is_some(),
        "page 1 of a partial result carries its continuation cursor"
    );

    while let Some(cursor) = text_field_of(pages.last().unwrap(), "next_cursor") {
        assert!(
            pages.len() < MAX_PAGES,
            "paging stopped making progress after {} pages",
            pages.len()
        );
        // Only the handle and cursor travel: no session, no re-submitted result.
        pages.push(
            store
                .follow(&handle, &cursor, 1_000)
                .expect("the server continues the result from its explicit handle and cursor"),
        );
    }

    assert!(
        pages.len() > 1,
        "a 779 KB result does not fit one 32 KiB page"
    );

    let mut offset = 0;
    for (index, page) in pages.iter().enumerate() {
        let body = serde_json::to_vec(page).expect("a page serializes");
        // The failure #15 found: a declared cap that the frame exceeds because the carrier was
        // not counted. Every page's carried wire form must fit the body budget.
        let wire_bytes = carried_bytes(page);
        assert!(
            wire_bytes <= usable(PAGE_CAP_BYTES),
            "page {} is {wire_bytes} carried bytes, over the {} usable under the 32 KiB cap",
            index + 1,
            usable(PAGE_CAP_BYTES)
        );

        // Every frame parses; nothing is cut mid-JSON.
        let frame: Value = serde_json::from_slice(&body)
            .unwrap_or_else(|error| panic!("page {} must parse as JSON: {error}", index + 1));
        assert_eq!(frame["status"], serde_json::json!("ok"));
        assert!(
            frame["facts"]
                .as_array()
                .is_some_and(|facts| !facts.is_empty()),
            "page {} returns facts, not an empty shell",
            index + 1
        );

        // Every partial page sets the completeness fields (§3.3).
        let completeness = &frame["completeness"];
        let returned = completeness["returned"].as_u64().expect("returned") as usize;
        let page_offset = completeness["offset"].as_u64().expect("offset") as usize;
        let remaining = completeness["remaining"].as_u64().expect("remaining") as usize;
        let total_matches = completeness["total_matches"]
            .as_u64()
            .expect("total_matches");
        assert_eq!(
            page_offset,
            offset,
            "page {} starts where the previous page stopped",
            index + 1
        );
        assert_eq!(
            total_matches as usize,
            total,
            "page {} reports the whole result's size",
            index + 1
        );
        assert_eq!(
            returned + page_offset + remaining,
            total,
            "page {} counts add up: returned + offset + remaining = total_matches",
            index + 1
        );
        assert_eq!(
            text_field(completeness, "full_result_bytes"),
            Some(full_bytes.to_string()),
            "page {} publishes the full result's size so the client can verify receipt",
            index + 1
        );
        assert!(
            text_field(completeness, "note").is_some(),
            "page {} carries the partial-result note",
            index + 1
        );

        let last = index + 1 == pages.len();
        assert_eq!(
            completeness["complete"],
            serde_json::json!(last),
            "page {} marks itself complete only when it is the last page",
            index + 1
        );
        if last {
            assert_eq!(remaining, 0, "the final page has nothing remaining");
            assert!(
                text_field(completeness, "next_cursor").is_none(),
                "the final page offers no further cursor"
            );
        } else {
            assert!(remaining > 0, "an intermediate page leaves a remainder");
            assert_eq!(
                text_field(completeness, "handle"),
                Some(handle.clone()),
                "page {} names the same minted state handle to continue with",
                index + 1
            );
            assert!(
                text_field(completeness, "next_cursor").is_some(),
                "an intermediate page carries the next cursor"
            );
            assert!(
                frame["citations"].as_array().is_some_and(|c| !c.is_empty()),
                "page {} still carries its citations; facts never arrive uncited",
                index + 1
            );
        }
        offset += returned;
    }

    // The reassembly is exact: no fact dropped, duplicated, reordered or clipped.
    let reassembled: Vec<Fact> = pages.iter().flat_map(page_facts).collect();
    assert_eq!(
        reassembled.len(),
        total,
        "{} of {total} facts came back",
        reassembled.len()
    );
    assert_eq!(
        reassembled, full.facts,
        "every fact is byte-for-byte intact"
    );
}

// ---------------------------------------------------------------------------
// AC 3: an over-cap request is refused with a narrowing hint, not a partial answer.
// ---------------------------------------------------------------------------

#[test]
fn a_fact_too_large_for_one_page_is_refused_with_a_narrowing_hint() {
    let indivisible = Fact {
        text: "y".repeat(PAGE_CAP_BYTES),
        extraction_trust: ExtractionTrust::Curated,
    };
    let mut store = PageStore::new(config(PAGE_CAP_BYTES));

    let error = store
        .first(full_response(vec![fact(0), indivisible]), 1_000)
        .expect_err("a single fact over the usable body cannot be paged and must not be cut");

    over_cap(&error, "a fact larger than one page's body");
}

#[test]
fn a_declared_cap_below_the_envelope_reserve_refuses_instead_of_overshooting() {
    // No page can leave 4 KiB under a 2 KiB cap, so every answer would break the declaration.
    let mut store = PageStore::new(config(2 * 1024));

    let error = store
        .first(full_response(vec![fact(0)]), 1_000)
        .expect_err("a cap with no usable body refuses rather than emitting an over-cap page");

    over_cap(&error, "a page cap smaller than the envelope reserve");
}

// ---------------------------------------------------------------------------
// AC 5: the handle and cursor are explicit and expire at the configured TTL; no session.
// ---------------------------------------------------------------------------

#[test]
fn the_state_handle_and_cursor_are_required_together_and_are_not_session_state() {
    // 800 small facts serialize past the 28 KiB usable body, so this result pages.
    let full = full_response((0..800).map(fact).collect());
    let mut store = PageStore::new(config(PAGE_CAP_BYTES));
    let page = store
        .first(full, 1_000)
        .expect("a result past one page mints a handle");
    let handle = text_field_of(&page, "handle").expect("explicit state handle");
    let cursor = text_field_of(&page, "next_cursor").expect("explicit cursor");

    assert!(
        !handle.is_empty() && !cursor.is_empty(),
        "the handle and cursor are non-empty tokens on the wire, not implied state"
    );

    // The cursor alone is not a result: the handle is required, and vice versa.
    let mut other = PageStore::new(config(PAGE_CAP_BYTES));
    assert_eq!(
        other
            .follow(&handle, &cursor, 1_000)
            .expect_err("a handle is minted by one server, not adopted by another")
            .kind(),
        PageErrorKind::UnknownStateHandle,
        "no session state: a store that never minted the handle does not know it"
    );
    assert_eq!(
        store
            .follow("", &cursor, 1_000)
            .expect_err("a cursor without its handle is not a continuation")
            .kind(),
        PageErrorKind::UnknownStateHandle
    );
    assert_eq!(
        store
            .follow(&handle, "", 1_000)
            .expect_err("a handle without its cursor does not name a position")
            .kind(),
        PageErrorKind::UnknownCursor
    );

    // With both, the result continues; the client never re-sends the request or its rows.
    let next = store
        .follow(&handle, &cursor, 1_000)
        .expect("handle plus cursor is the whole continuation request");
    assert!(
        !next.facts.is_empty(),
        "the continuation returns the next facts, not an empty page"
    );
}

#[test]
fn the_state_handle_expires_at_the_configured_ttl() {
    // 800 small facts serialize past the 28 KiB usable body, so this result pages.
    let full = full_response((0..800).map(fact).collect());
    let ttl = 30;

    // Live just before the configured lifetime: pinning the TTL, not a hard-coded 900 s.
    let mut live = PageStore::new(PageConfig {
        page_bytes: PAGE_CAP_BYTES,
        ttl_seconds: ttl,
    });
    let page = live.first(full.clone(), 1_000).expect("mints a handle");
    let handle = text_field_of(&page, "handle").expect("handle");
    let cursor = text_field_of(&page, "next_cursor").expect("cursor");
    live.follow(&handle, &cursor, 1_000 + ttl - 1)
        .expect("one second before the TTL the handle still pages");

    // Past the lifetime: refused, with a hint that says how to recover.
    let mut expired = PageStore::new(PageConfig {
        page_bytes: PAGE_CAP_BYTES,
        ttl_seconds: ttl,
    });
    let page = expired.first(full, 1_000).expect("mints a handle");
    let handle = text_field_of(&page, "handle").expect("handle");
    let cursor = text_field_of(&page, "next_cursor").expect("cursor");
    let error = expired
        .follow(&handle, &cursor, 1_000 + ttl + 1)
        .expect_err("an expired handle must not page silently");
    assert_eq!(
        error.kind(),
        PageErrorKind::StateHandleExpired,
        "an expired handle is distinguishable from an unknown one: {error}"
    );
    let hint = error.hint().expect("an expired handle names the recovery");
    assert!(
        !hint.is_empty(),
        "the expiry hint tells the caller to repeat the request"
    );
}

// ---------------------------------------------------------------------------
// The #46 review note: `.take(MAX_LIMIT)` must not silently drop rows.
// ---------------------------------------------------------------------------

const FX: &str = "https://graph-rag.example/t48/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const PACK_IRI_PREFIX: &str = "urn:graph:pack:";
const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

fn iri(local: &str) -> String {
    format!("{FX}{local}")
}

fn node(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI is absolute")
}

fn provenance() -> GraphName {
    GraphName::NamedNode(node(PROVENANCE_GRAPH))
}

/// A store with `stories` matching quads in the default graph, plus the #66 binding that lets
/// every row cite its graph (ADR-0004: pack data has no assertion nodes).
fn store_with_stories(stories: usize) -> MemoryStore {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let digest = "0".repeat(64);
    let mut quads: Vec<Quad> = (0..stories)
        .map(|index| {
            Quad::new(
                node(&iri(&format!("story-{index}"))),
                node(RDF_TYPE),
                NamedNode::new(iri("Story")).unwrap(),
                GraphName::DefaultGraph,
            )
        })
        .collect();
    let pack = format!("{PACK_IRI_PREFIX}{digest}");
    quads.push(Quad::new(
        node(DEFAULT_GRAPH),
        node(PROV_DERIVED_FROM),
        NamedNode::new(pack.clone()).unwrap(),
        provenance(),
    ));
    quads.push(Quad::new(
        node(&pack),
        node(PROV_VALUE),
        Term::Literal(Literal::new_simple_literal(&format!("sha256:{digest}"))),
        provenance(),
    ));

    let expected_head = store.commit_version().expect("head version");
    store
        .commit_transform(&TransformRequest {
            add: &quads,
            retract: &[],
            expected_head: Some(expected_head),
            transform_id: "t48-stories",
        })
        .expect("fixture commits");
    store
}

fn lenient() -> QueryConfig {
    QueryConfig {
        mode: PolicyMode::Lenient,
    }
}

const STORY_QUERY: &str =
    "PREFIX fx: <https://graph-rag.example/t48/pack#>\nSELECT ?s WHERE { ?s a fx:Story }";

#[test]
fn a_query_past_the_row_cap_refuses_with_a_hint_instead_of_silently_taking_100() {
    let store = store_with_stories(MAX_LIMIT + 1);
    let query = parse(STORY_QUERY).expect("the query is inside the supported subset");

    let error = execute(&store, &query, &lenient()).expect_err(
        "MAX_LIMIT + 1 matches with no LIMIT is over the row cap: dropping the extra row \
         silently is exactly what §3.3 forbids",
    );

    let hint = error
        .hint()
        .unwrap_or_else(|| panic!("an over-limit refusal must narrow the request: {error}"));
    assert!(
        hint.to_lowercase().contains("limit"),
        "the hint points at the bounded way out (a smaller LIMIT or a narrower pattern), got \
         {hint:?}"
    );
}

#[test]
fn a_query_within_the_row_cap_still_answers() {
    let store = store_with_stories(MAX_LIMIT);
    let query = parse(STORY_QUERY).expect("the query is inside the supported subset");

    let result = execute(&store, &query, &lenient())
        .expect("exactly MAX_LIMIT matches is a legal result, not an over-limit refusal");
    assert_eq!(
        result.rows.len(),
        MAX_LIMIT,
        "every match inside the cap is returned"
    );
}

#[test]
fn an_explicit_limit_inside_the_cap_is_a_chosen_bound_not_a_truncation() {
    let store = store_with_stories(MAX_LIMIT + 50);
    let query = parse(&format!("{STORY_QUERY} LIMIT 10")).expect("LIMIT 10 is inside the cap");

    let result = execute(&store, &query, &lenient()).expect(
        "a query that states its own bound inside the cap answers; refusing it would break the \
         supported subset",
    );
    assert_eq!(
        result.rows.len(),
        10,
        "the caller's own LIMIT bounds the rows"
    );
}
