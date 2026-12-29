// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #47 red tests: `describe` over a loaded pack (service spec §3.2–3.3, ADR-0004).
//!
//! No `describe` seam exists yet, so these tests pin the smallest public API the ticket
//! implies: the module `ontograph::describe` with one function, following `discover`:
//!
//! ```ignore
//! pub fn describe(store: &dyn Store, term: &str) -> Result<ToolResponse, QueryError>;
//! ```
//!
//! `term` is the absolute IRI the manifest publishes (prefixed-name resolution is not part of
//! this slice). The error is the query path's typed error, so a tool can tell the two apart: a
//! store failure is `QueryErrorKind::Store`, and data the store cannot cite is
//! `QueryErrorKind::Uncited`, naming the graph (ADR-0004). `describe` never answers `ok` with
//! facts and zero citations. "The graph knows nothing about this term" is an answer, never an
//! error.
//!
//! The envelope mapping the tests require (§3.3). A describe result *is* a tool result, so it
//! arrives in the shared envelope rather than a private shape:
//!
//! - `status`: `ok` when the pack declares the term or the data uses it; `no_results`
//!   otherwise.
//! - `facts`: the usage — one curated fact per instance of a class, one per statement using a
//!   predicate. This is the "deep view" the compact manifest deliberately omits.
//! - `ontology_terms`: the properties attached to a class (the predicates its instances use),
//!   or the domain/range classes of a predicate.
//! - `citations`: the graph-level pack citation of each data graph the facts were read from
//!   (ADR-0004: `graph`, pack entity as assertor, open validity, bound digest). One citation
//!   per cited graph, not one per fact; a graph with no binding is `Uncited`, naming the graph,
//!   never an invented digest and never an uncited `ok` (ADR-0004, `query::execute`).
//! - `completeness`: `total_matches` is the count (instances for a class, uses for a
//!   predicate), `returned` the facts, so a bounded result can be marked partial from counts.
//!
//! Facts are read from the current assertion view (ADR-0003 / #35): an assertion retracted at
//! the read's time is neither counted nor cited, and its row leaves the current view.
//!
//! Extraction trust is `curated`: pack statements are supplied, not derived by the service
//! (GLOSSARY: extraction is what the service derives).
//!
//! The discover-manifest test is the AC-3 guard and is green today: `describe` must stay the
//! deep view while the manifest stays a couple of KiB with no per-term ontology in it.

use ontograph::describe::describe;
use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy, discover,
};
use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::pack::{LoadedPack, load_pack};
use ontograph::policy::{PolicyHook, PolicyOutcome};
use ontograph::query::QueryErrorKind;
use ontograph::response::{Citation, ExtractionTrust, Status, ToolResponse, Validity};
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::transform::{Committed, Transform, commit as commit_transform};
use serde_json::Value;
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const PACK_IRI_PREFIX: &str = "urn:graph:pack:";
const ACTOR: &str = "did:example:t47-agent";
const T0: &str = "2026-01-01T00:00:00Z";
const T1: &str = "2026-01-02T00:00:00Z";
/// The tools the server actually serves (settled 2026-12-13 on #76); the manifest advertises
/// these and no others.
const SERVED_TOOLS: [&str; 7] = [
    "query",
    "as_of",
    "describe",
    "trace",
    "explain",
    "transform",
    "schema",
];

// ---------------------------------------------------------------------------
// Fixtures and helpers
// ---------------------------------------------------------------------------

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn memory() -> MemoryStore {
    MemoryStore::open(Path::new("memory")).expect("in-memory store")
}

fn load_fixture() -> (MemoryStore, LoadedPack) {
    let store = memory();
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the #37 fixture pack loads");
    (store, loaded)
}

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

fn data_quad(subject: &str, predicate: &str, object: Term) -> Quad {
    Quad::new(
        node(subject),
        node(predicate),
        object,
        GraphName::DefaultGraph,
    )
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

/// One policy hook for the #35 assertions below; policy behaviour is #8's.
struct Allow;

impl PolicyHook for Allow {
    fn check(&self, _: &TransformRequest<'_>) -> PolicyOutcome {
        PolicyOutcome::Allow
    }
}

/// One #35 transform against the current head, so a per-quad assertion exists to retract.
fn commit_assertion(
    store: &MemoryStore,
    add: &[Quad],
    retract: &[&str],
    client_id: &str,
    at: &str,
) -> Committed {
    commit_transform(
        store,
        &Allow,
        &Transform {
            actor: ACTOR,
            client_id,
            expected_head: Some(store.commit_version().expect("head version")),
            policy: "fail",
            at,
            valid_from: at,
            valid_to: None,
            assert: add,
            retract,
            reinstate: &[],
        },
    )
    .expect("the test transform commits")
}

fn describe_term(store: &MemoryStore, term_iri: &str) -> ToolResponse {
    describe(store, term_iri)
        .unwrap_or_else(|error| panic!("describe <{term_iri}> must answer: {error}"))
}

/// ADR-0004 graph-level pack citation for a fact read from `graph`.
fn pack_citation(graph: &str, digest: &str) -> Citation {
    Citation {
        graph: graph.to_owned(),
        assertor: format!("{PACK_IRI_PREFIX}{digest}"),
        validity: Validity {
            from: None,
            to: None,
        },
        pack_digest: Some(format!("sha256:{digest}")),
        extraction_trust: ExtractionTrust::Curated,
    }
}

/// All fact text as one blob: the tests pin what a fact says, not how it is split.
fn fact_text(response: &ToolResponse) -> String {
    response
        .facts
        .iter()
        .map(|fact| fact.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_complete_count(response: &ToolResponse, count: usize) {
    assert_eq!(
        response.completeness.total_matches, count,
        "the count is the number of instances (class) or uses (predicate)"
    );
    assert_eq!(
        response.completeness.returned,
        response.facts.len(),
        "`returned` reports the facts actually returned"
    );
    assert_eq!(
        response.completeness.offset, 0,
        "no offset for a full result"
    );
    assert_eq!(
        response.completeness.remaining, 0,
        "a complete result leaves nothing behind"
    );
    assert!(
        response.completeness.complete,
        "nothing was left out, so the result is complete"
    );
}

fn sorted_keys(object: &serde_json::Map<String, Value>) -> Vec<&str> {
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

// ---------------------------------------------------------------------------
// AC 1: class and predicate describe return counts, properties and usage (loaded pack).
// ---------------------------------------------------------------------------

#[test]
fn class_describe_reports_count_properties_usage_and_pack_citation() {
    let (store, loaded) = load_fixture();

    let response = describe_term(&store, &iri("Story"));

    assert_eq!(
        response.status,
        Status::Ok,
        "the pack declares fx:Story, so describe answers"
    );
    assert_complete_count(&response, 1);
    assert_eq!(
        response.facts.len(),
        1,
        "fx:Story has one instance in the pack"
    );

    let text = fact_text(&response);
    assert!(
        text.contains("story-1"),
        "the class usage is the instance, named in a fact: {text}"
    );
    assert!(
        response
            .facts
            .iter()
            .all(|fact| fact.extraction_trust == ExtractionTrust::Curated),
        "pack statements are curated, not service extraction"
    );

    for property in [iri("satisfies"), RDFS_LABEL.to_owned()] {
        assert!(
            response.ontology_terms.contains(&property),
            "the properties Story instances use include <{property}>: {:?}",
            response.ontology_terms
        );
    }
    assert!(
        !response.ontology_terms.contains(&iri("verifies")),
        "fx:verifies is used on fx:Test instances, not on fx:Story: {:?}",
        response.ontology_terms
    );

    assert_eq!(
        response.citations,
        vec![pack_citation(DEFAULT_GRAPH, &loaded.pack_digest)],
        "the facts are pack data, so they cite the default graph's binding once (ADR-0004)"
    );
}

#[test]
fn predicate_describe_reports_usage_domain_and_range() {
    let (store, loaded) = load_fixture();

    let response = describe_term(&store, &iri("satisfies"));

    assert_eq!(
        response.status,
        Status::Ok,
        "the pack declares fx:satisfies as an object property"
    );
    assert_complete_count(&response, 1);
    assert_eq!(
        response.facts.len(),
        1,
        "fx:satisfies is used by exactly one statement in the pack"
    );

    let text = fact_text(&response);
    assert!(
        text.contains("story-1") && text.contains("requirement-1"),
        "a predicate's usage names the statement it appears in: {text}"
    );

    for class in [iri("Story"), iri("Requirement")] {
        assert!(
            response.ontology_terms.contains(&class),
            "fx:satisfies has rdfs:domain/range {class}: {:?}",
            response.ontology_terms
        );
    }

    assert_eq!(
        response.citations,
        vec![pack_citation(DEFAULT_GRAPH, &loaded.pack_digest)],
        "predicate usage is read from the same bound graph, cited once"
    );
}

// ---------------------------------------------------------------------------
// AC 2: an unknown term answers `no_results`, not an error.
// ---------------------------------------------------------------------------

#[test]
fn unknown_term_answers_no_results_not_an_error() {
    let (store, _) = load_fixture();

    // `describe` returns `Result`: an unknown term must take the `Ok` path.
    let response = describe(&store, &iri("NotInThePack"))
        .expect("an unknown term is an answer, not a failure");

    assert_eq!(
        response.status,
        Status::NoResults,
        "the graph knows nothing about the term, so no_results is the honest answer"
    );
    assert!(
        response.facts.is_empty(),
        "no_results carries no fact and no invented detail: {:?}",
        response.facts
    );
    assert_eq!(
        response.completeness.total_matches, 0,
        "nothing matched, and the envelope says so"
    );
    assert_eq!(response.completeness.returned, 0);
    assert_eq!(response.completeness.remaining, 0);
    assert!(
        response.completeness.complete,
        "an empty answer is a complete answer"
    );
    assert!(
        response.citations.is_empty(),
        "no fact means no citation: {:?}",
        response.citations
    );
}

// ---------------------------------------------------------------------------
// AC 3: the describe result uses the shared tool-result envelope (§3.3).
// ---------------------------------------------------------------------------

#[test]
fn describe_result_carries_the_shared_envelope() {
    let (store, loaded) = load_fixture();

    let response = describe_term(&store, &iri("Story"));
    let value = serde_json::to_value(&response).expect("the envelope serializes");
    let object = value.as_object().expect("the envelope is a JSON object");

    assert_eq!(
        sorted_keys(object),
        [
            "citations",
            "completeness",
            "facts",
            "ontology_terms",
            "path",
            "status",
        ],
        "a describe result is a tool result: the same six envelope fields, none added"
    );
    assert_eq!(value["status"], serde_json::json!("ok"));
    assert!(
        value["facts"]
            .as_array()
            .is_some_and(|facts| !facts.is_empty()),
        "facts travel as an array in the envelope"
    );
    assert_eq!(
        value["facts"][0]["extractionTrust"],
        serde_json::json!("curated"),
        "per-fact extraction trust is on the wire (§3.3)"
    );

    let citation = object["citations"]
        .as_array()
        .and_then(|citations| citations.first())
        .expect("pack data is cited");
    assert_eq!(
        citation["graph"],
        serde_json::json!(DEFAULT_GRAPH),
        "the citation names the graph the facts came from"
    );
    assert_eq!(
        citation["assertor"],
        serde_json::json!(format!("{PACK_IRI_PREFIX}{}", loaded.pack_digest)),
        "the assertor is the pack entity, not an invented actor (ADR-0004)"
    );
    assert_eq!(
        citation["validity"],
        serde_json::json!({"from": null, "to": null}),
        "pack validity is open, rendered as explicit nulls"
    );
    assert_eq!(
        citation["packDigest"],
        serde_json::json!(format!("sha256:{}", loaded.pack_digest)),
        "the citation carries the digest bound to the graph"
    );

    let completeness = object["completeness"]
        .as_object()
        .expect("completeness is an object");
    assert_eq!(
        sorted_keys(completeness),
        [
            "complete",
            "offset",
            "remaining",
            "returned",
            "total_matches",
        ],
        "the completeness marker is the shared one, not a private counter"
    );
    assert_eq!(value["completeness"]["total_matches"], serde_json::json!(1));
}

// ---------------------------------------------------------------------------
// AC 4: the memory backend answers through the same reader; an unbound graph refuses.
// ---------------------------------------------------------------------------

fn memory_store_with_ontology() -> MemoryStore {
    let store = memory();
    let invoice = "urn:ex:Invoice";
    let amount = "urn:ex:amount";
    let quads = vec![
        data_quad(
            invoice,
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
            named("http://www.w3.org/2002/07/owl#Class"),
        ),
        data_quad(
            amount,
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
            named("http://www.w3.org/2002/07/owl#DatatypeProperty"),
        ),
        data_quad(
            amount,
            "http://www.w3.org/2000/01/rdf-schema#domain",
            named(invoice),
        ),
        // Three instances, each with an amount; only two carry a label.
        data_quad(
            "urn:ex:inv-1",
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
            named(invoice),
        ),
        data_quad("urn:ex:inv-1", RDFS_LABEL, literal("one")),
        data_quad("urn:ex:inv-1", amount, literal("10")),
        data_quad(
            "urn:ex:inv-2",
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
            named(invoice),
        ),
        data_quad("urn:ex:inv-2", RDFS_LABEL, literal("two")),
        data_quad("urn:ex:inv-2", amount, literal("20")),
        data_quad(
            "urn:ex:inv-3",
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
            named(invoice),
        ),
        data_quad("urn:ex:inv-3", amount, literal("30")),
    ];
    commit(&store, &quads, "describe-memory-ontology");
    store
}

#[test]
fn describe_refuses_uncited_data_from_an_unbound_graph() {
    // AC 4 + ADR-0004: the memory backend answers through the same reader, so data with no pack
    // binding and no current per-quad assertion cannot be cited. That is the typed `Uncited`
    // refusal the query path gives, naming the graph — never `ok` with facts and no citation.
    let store = memory_store_with_ontology();

    let error = describe(&store, "urn:ex:Invoice")
        .expect_err("uncited data must be refused, not presented as an uncited `ok`");

    assert_eq!(error.kind(), QueryErrorKind::Uncited);
    assert!(
        error.to_string().contains(DEFAULT_GRAPH),
        "the refusal must name the graph that has no binding: {error}"
    );
}

// ---------------------------------------------------------------------------
// Guard (ADR-0003/#35): retracted `Transform` rows leave the current view, so describe must
// not count them out of the physical snapshot nor cite a stale per-quad assertion.
// ---------------------------------------------------------------------------

#[test]
fn a_retracted_transform_assertion_is_neither_counted_nor_cited() {
    let (store, loaded) = load_fixture();

    // A statement the pack does not carry (the pack has `fx:test-1 fx:verifies fx:story-1`),
    // written through the #35 path into the pack's own bound graph, then retracted. Retraction
    // never deletes the row, so only the current-view fold can hide it.
    let asserted = commit_assertion(
        &store,
        &[data_quad(
            &iri("test-1"),
            &iri("verifies"),
            named(&iri("requirement-1")),
        )],
        &[],
        "t47-assert",
        T0,
    );
    let assertion = asserted.assertions[0].clone();
    commit_assertion(&store, &[], &[assertion.as_str()], "t47-retract", T1);

    let response = describe_term(&store, &iri("verifies"));

    assert_eq!(
        response.status,
        Status::Ok,
        "the predicate is still declared and still used by the pack"
    );
    assert_complete_count(&response, 1);
    let text = fact_text(&response);
    assert!(
        !text.contains("requirement-1"),
        "the retracted statement left the current view, so it is not described: {text}"
    );
    assert_eq!(
        response.citations,
        vec![pack_citation(DEFAULT_GRAPH, &loaded.pack_digest)],
        "the surviving pack row cites the graph binding, not the retracted assertion"
    );
    assert!(
        response
            .citations
            .iter()
            .all(|citation| citation.assertor != ACTOR),
        "no stale per-quad citation from the retracted assertion: {:?}",
        response.citations
    );
}

// ---------------------------------------------------------------------------
// AC 3 (guard): the discover manifest stays compact; describe is the deep view.
// This one passes before #47 lands and must keep passing after it.
// ---------------------------------------------------------------------------

#[test]
fn discover_manifest_stays_compact_after_a_pack_load() {
    let (store, loaded) = load_fixture();
    let config = DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{}", loaded.pack_digest),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    };

    let manifest = discover(&store, &config).expect("discover reads the loaded pack");
    let names: Vec<&str> = manifest
        .manifest
        .tools
        .iter()
        .map(|tool| tool.name)
        .collect();
    assert_eq!(
        names.len(),
        SERVED_TOOLS.len(),
        "the manifest names exactly the served tools, describe included: {names:?}"
    );
    for served in SERVED_TOOLS {
        assert!(
            names.contains(&served),
            "the tool list is missing {served}: {names:?}"
        );
    }
    for unserved in ["ask", "validate"] {
        assert!(
            !names.contains(&unserved),
            "{unserved} is not served yet, so the manifest must not advertise it: {names:?}"
        );
    }
    for tool in &manifest.manifest.tools {
        assert!(
            !tool.semantics.trim().is_empty(),
            "{} ships a one-line semantic description",
            tool.name
        );
    }
    assert!(
        manifest.manifest.capabilities.as_of,
        "capabilities.as_of is true now that `as_of` is advertised and served (#55)"
    );
    assert!(
        manifest
            .manifest
            .tools
            .iter()
            .any(|tool| tool.name == "describe"),
        "describe is advertised; its depth is the call, not the manifest"
    );

    // The manifest has no `Serialize` yet (#42's JSON layer owns the wire form), so the
    // compactness guard reads the typed shape: counts are numbers and the only place a term
    // IRI could ride along is a tool's one-line semantics.
    let text = format!("{:?}", manifest.manifest);
    assert!(
        text.len() < 8_192,
        "the manifest is a compact orientation, not an ontology dump: {} bytes",
        text.len()
    );
    for dump in [iri("Story"), iri("satisfies"), iri("Requirement")] {
        assert!(
            !text.contains(&dump),
            "deep ontology term <{dump}> belongs to describe, not the manifest: {text}"
        );
    }
}
