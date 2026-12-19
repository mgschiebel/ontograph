// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #69 red tests: pack-data citations from the graph binding (ADR-0004).
//!
//! Contract under test: a row loaded from a pack cites its graph binding when no current
//! per-quad assertion exists. The assertor is the content-addressed pack entity
//! (`urn:graph:pack:<hex>`), the validity is open and the digest is the bound
//! `prov:value`. A current per-quad `rdf:Statement` (#35) still supplies its assertor;
//! per-quad validity is #32/#61, not this slice. A graph with no
//! binding is `Uncited`, naming the graph. The loader writes the four provenance quads
//! (attribution, generation, activity type and start) in the data's single commit, and a
//! reload of the same digest changes nothing. Everything here is offline.
//!
//! The #66 binding under test, written by the loader in `urn:graph:provenance`:
//!
//! ```text
//! <urn:graph:default> prov:wasDerivedFrom <urn:graph:pack:<sha256 hex>> .
//! <urn:graph:pack:<sha256 hex>> prov:value "sha256:<sha256 hex>" .
//! ```
//!
//! The #69 additions, also in `urn:graph:provenance`:
//!
//! ```text
//! <urn:graph:default> prov:wasAttributedTo <urn:graph:pack:<sha256 hex>> .
//! <urn:graph:default> prov:wasGeneratedBy <activity> .
//! <activity> a prov:Activity .
//! <activity> prov:startedAtTime "<load time>"^^xsd:dateTime .
//! ```

use ontograph::discover::PolicyMode;
use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::pack::{LoadedPack, load_pack};
use ontograph::policy::{PolicyHook, PolicyOutcome};
use ontograph::query::{QueryConfig, QueryErrorKind, QueryResult, execute, execute_in, parse};
use ontograph::response::{Citation, ExtractionTrust, Validity};
use ontograph::scope::Scope;
use ontograph::store::{MemoryStore, RedbStore, Store, TransformRequest};
use ontograph::transform::{Transform, commit as commit_transform};
use std::fs;
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const PACK_IRI_PREFIX: &str = "urn:graph:pack:";

// #66 binding.
const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";

// #69 graph-level citation provenance.
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_STARTED_AT_TIME: &str = "http://www.w3.org/ns/prov#startedAtTime";
const XSD_DATETIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";

const ACTOR: &str = "did:example:t69-agent";
const AT: &str = "2026-01-01T00:00:00Z";

fn node(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI is absolute")
}

fn iri(local: &str) -> String {
    format!("{FX}{local}")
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

fn memory() -> MemoryStore {
    MemoryStore::open(Path::new("memory")).expect("in-memory store")
}

fn config(mode: PolicyMode) -> QueryConfig {
    QueryConfig { mode }
}

fn plan(sparql: &str) -> ontograph::query::Query {
    parse(sparql).unwrap_or_else(|error| panic!("should parse ({sparql}): {error}"))
}

fn run(store: &impl Store, sparql: &str, config: &QueryConfig) -> QueryResult {
    execute(store, &plan(sparql), config).unwrap_or_else(|error| panic!("should execute: {error}"))
}

fn commit_raw(store: &impl Store, add: &[Quad], transform_id: &str) {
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

/// The two #66 binding quads for one data graph.
fn binding_quads(graph: &str, digest: &str) -> [Quad; 2] {
    let pack = format!("{PACK_IRI_PREFIX}{digest}");
    [
        Quad::new(
            node(graph),
            node(PROV_DERIVED_FROM),
            named(&pack),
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

fn pack_iri(digest: &str) -> String {
    format!("{PACK_IRI_PREFIX}{digest}")
}

/// The citation ADR-0004 implies for a row in a graph bound to `digest`.
fn pack_citation(graph: &str, digest: &str) -> Citation {
    Citation {
        graph: graph.to_owned(),
        assertor: pack_iri(digest),
        validity: Validity {
            from: None,
            to: None,
        },
        pack_digest: Some(format!("sha256:{digest}")),
        extraction_trust: ExtractionTrust::Curated,
    }
}

fn store_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ontograph-t69-{tag}-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn is_date_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 20
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'Z'
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .iter()
            .all(|index| bytes[*index].is_ascii_digit())
}

fn objects<'a>(quads: &'a [Quad], subject: &str, predicate: &str) -> Vec<&'a Term> {
    quads
        .iter()
        .filter(|quad| {
            quad.subject == node(subject).into()
                && quad.predicate.as_str() == predicate
                && quad.graph_name == provenance()
        })
        .map(|quad| &quad.object)
        .collect()
}

/// One policy hook for the #35 assertions this suite writes; policy behaviour is #8's.
struct Allow;

impl PolicyHook for Allow {
    fn check(&self, _: &TransformRequest<'_>) -> PolicyOutcome {
        PolicyOutcome::Allow
    }
}

// ---------------------------------------------------------------------------
// AC: load `fixtures/test-pack`, query a `facts.ttl` triple and cite the graph
// binding: graph, pack entity as assertor, open validity, bound digest.
// ---------------------------------------------------------------------------

#[test]
fn a_loaded_pack_fact_cites_its_graph_binding() {
    let store = memory();
    let loaded: LoadedPack = load_pack(&fixture_pack_dir(), &store).expect("fixture pack loads");

    let result = run(
        &store,
        &format!(
            "PREFIX fx: <{FX}>\nPREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
             SELECT ?label WHERE {{ fx:requirement-1 rdfs:label ?label }}"
        ),
        &config(PolicyMode::Strict),
    );

    assert_eq!(
        result.rows.len(),
        1,
        "the fixture's requirement fact must be queryable"
    );
    assert_eq!(
        result.rows[0].citation,
        pack_citation(DEFAULT_GRAPH, &loaded.pack_digest),
        "a pack fact cites the graph binding: pack entity, open validity, bound digest"
    );
}

// ---------------------------------------------------------------------------
// AC: the same load writes the four provenance quads in the data's commit; the
// activity's `startedAtTime` exists, is typed `xsd:dateTime` and parses, but its
// exact value is the loader's business.
// ---------------------------------------------------------------------------

#[test]
fn the_load_writes_the_four_provenance_quads_in_the_same_commit() {
    let store = memory();
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("fixture pack loads");

    assert_eq!(loaded.commit.version, 1, "a pack load commits exactly once");
    assert_eq!(
        store.commit_version().expect("version"),
        1,
        "data and provenance share the one load commit"
    );

    let snapshot = store.snapshot().expect("snapshot");
    assert_eq!(
        snapshot.version().expect("snapshot version"),
        1,
        "the four provenance quads must be in the data's commit, not a later one"
    );
    let quads = snapshot.quads().expect("quads");
    let pack = pack_iri(&loaded.pack_digest);

    assert_eq!(
        objects(&quads, DEFAULT_GRAPH, PROV_ATTRIBUTED_TO),
        vec![&named(&pack)],
        "the graph must be attributed to the pack entity"
    );

    let generated = objects(&quads, DEFAULT_GRAPH, PROV_GENERATED_BY);
    assert_eq!(
        generated.len(),
        1,
        "the graph must name exactly one load activity"
    );
    let Term::NamedNode(activity) = generated[0] else {
        panic!("prov:wasGeneratedBy must name an activity IRI: {generated:?}");
    };
    let activity = activity.as_str().to_owned();

    assert_eq!(
        objects(&quads, &activity, RDF_TYPE),
        vec![&named(PROV_ACTIVITY)],
        "the named activity must be typed prov:Activity"
    );

    let started = objects(&quads, &activity, PROV_STARTED_AT_TIME);
    assert_eq!(
        started.len(),
        1,
        "the activity must record exactly one prov:startedAtTime"
    );
    let Term::Literal(started) = started[0] else {
        panic!("prov:startedAtTime must be a literal: {started:?}");
    };
    assert_eq!(
        started.datatype().as_str(),
        XSD_DATETIME,
        "the load time must be typed xsd:dateTime"
    );
    assert!(
        is_date_time(started.value()),
        "the load time must parse as an RFC 3339 dateTime: {:?}",
        started.value()
    );
}

#[test]
fn reloading_the_same_digest_leaves_the_provenance_unchanged() {
    let store = memory();
    let first = load_pack(&fixture_pack_dir(), &store).expect("fixture pack loads");
    let version = store.commit_version().expect("version");
    let before = store.snapshot().expect("snapshot").quads().expect("quads");

    let second = load_pack(&fixture_pack_dir(), &store).expect("reload is a no-op");
    assert_eq!(
        second.commit.version, first.commit.version,
        "reloading the same digest must not allocate a commit version"
    );
    assert_eq!(store.commit_version().expect("version"), version);
    assert_eq!(
        store.snapshot().expect("snapshot").quads().expect("quads"),
        before,
        "reloading the same digest must not add or rewrite provenance"
    );
}

// ---------------------------------------------------------------------------
// AC: a current per-quad `Transform` assertion in the same graph cites its own
// assertor, while a pack fact in that graph still falls back to the graph binding.
// Per-quad validity is #32/#61, not this slice. The transformed statement is not a
// pack fact, so retraction is out of scope here.
// ---------------------------------------------------------------------------

#[test]
fn a_transform_assertion_cites_its_per_quad_assertor() {
    let store = memory();
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("fixture pack loads");

    // `fx:test-1 fx:verifies fx:requirement-1` is not in `facts.ttl`
    // (the pack has `fx:test-1 fx:verifies fx:story-1`).
    let asserted = [Quad::new(
        node(&iri("test-1")),
        node(&iri("verifies")),
        named(&iri("requirement-1")),
        GraphName::DefaultGraph,
    )];
    let committed = commit_transform(
        &store,
        &Allow,
        &Transform {
            actor: ACTOR,
            client_id: "t69-transform",
            expected_head: Some(store.commit_version().expect("head")),
            policy: "fail",
            at: AT,
            valid_from: AT,
            valid_to: None,
            assert: &asserted,
            retract: &[],
            reinstate: &[],
        },
    )
    .expect("the transform assertion commits");
    assert_eq!(committed.assertions.len(), 1);

    let result = run(
        &store,
        &format!("PREFIX fx: <{FX}>\nSELECT ?o WHERE {{ fx:test-1 fx:verifies fx:requirement-1 }}"),
        &config(PolicyMode::Lenient),
    );
    assert_eq!(
        result.rows.len(),
        1,
        "only the transformed statement matches this query"
    );
    assert_eq!(
        result.rows[0].citation.assertor, ACTOR,
        "a current per-quad assertion supplies the assertor"
    );

    // The pack's own statement in the same graph still cites the graph binding.
    let pack_row = run(
        &store,
        &format!("PREFIX fx: <{FX}>\nSELECT ?o WHERE {{ fx:test-1 fx:verifies fx:story-1 }}"),
        &config(PolicyMode::Lenient),
    );
    assert_eq!(pack_row.rows.len(), 1);
    assert_eq!(
        pack_row.rows[0].citation,
        pack_citation(DEFAULT_GRAPH, &loaded.pack_digest),
        "the graph-level fallback still cites pack data without a per-quad assertion"
    );
}

// ---------------------------------------------------------------------------
// AC: a graph with no binding is `Uncited` and the refusal names the graph.
// ---------------------------------------------------------------------------

#[test]
fn a_graph_with_no_binding_is_uncited_and_named() {
    let store = memory();
    let unbound = "urn:graph:unbound";
    commit_raw(
        &store,
        &[Quad::new(
            node(&iri("story-1")),
            node(RDF_TYPE),
            named(&iri("Story")),
            GraphName::NamedNode(node(unbound)),
        )],
        "t69-unbound",
    );

    // #86: the read must attach the graph; an attached graph that cannot be cited refuses.
    let scope = Scope::parse(Some(vec![unbound.to_owned()])).expect("a valid attach set");
    let error = execute_in(
        &store,
        &plan(&format!(
            "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}"
        )),
        &config(PolicyMode::Lenient),
        &scope,
    )
    .expect_err("a graph with no binding must be refused, not given an invented citation");

    assert_eq!(error.kind(), QueryErrorKind::Uncited);
    assert!(
        error.to_string().contains(unbound),
        "the refusal must name the graph that has no binding: {error}"
    );
}

// ---------------------------------------------------------------------------
// AC: a graph carrying only the #66 binding (no attribution, no activity — a
// store loaded before ADR-0004) still cites the pack entity with open validity.
// ---------------------------------------------------------------------------

#[test]
fn a_binding_only_graph_cites_the_pack_entity() {
    let digest = "0123456789abcdef".repeat(4);
    let store = memory();
    let quad = Quad::new(
        node(&iri("story-1")),
        node(RDF_TYPE),
        named(&iri("Story")),
        GraphName::DefaultGraph,
    );
    let mut quads = vec![quad];
    quads.extend(binding_quads(DEFAULT_GRAPH, &digest));
    commit_raw(&store, &quads, "t69-binding-only");

    let result = run(
        &store,
        &format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}"),
        &config(PolicyMode::Lenient),
    );
    assert_eq!(result.rows.len(), 1);
    assert_eq!(
        result.rows[0].citation,
        pack_citation(DEFAULT_GRAPH, &digest),
        "a binding-only graph still cites: pack entity, open validity, bound digest"
    );
}

// ---------------------------------------------------------------------------
// AC: reopening the store after load yields the same citation — the citation is
// store state, not live-process state.
// ---------------------------------------------------------------------------

#[test]
fn a_reopened_store_yields_the_same_citation() {
    let dir = store_dir("reopen");
    let query = format!(
        "PREFIX fx: <{FX}>\nPREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
         SELECT ?label WHERE {{ fx:requirement-1 rdfs:label ?label }}"
    );
    let config = config(PolicyMode::Strict);

    let (digest, before) = {
        let store = RedbStore::open(&dir).expect("redb store");
        let loaded = load_pack(&fixture_pack_dir(), &store).expect("fixture pack loads");
        let result = run(&store, &query, &config);
        assert_eq!(result.rows.len(), 1);
        (loaded.pack_digest, result.rows[0].citation.clone())
    };

    let reopened = RedbStore::open(&dir).expect("reopen");
    let result = run(&reopened, &query, &config);
    assert_eq!(result.rows.len(), 1);
    assert_eq!(
        result.rows[0].citation, before,
        "the citation must survive a reopen"
    );
    assert_eq!(
        result.rows[0].citation,
        pack_citation(DEFAULT_GRAPH, &digest)
    );

    drop(reopened);
    let _ = fs::remove_dir_all(&dir);
}
