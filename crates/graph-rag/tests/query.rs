//! #46 red tests: `query` over the bounded, read-only SPARQL subset (service spec §3.2–3.3).
//!
//! What these tests lock down, and nothing more:
//! - a named supported subset has conformance cases (SELECT, BGP, OPTIONAL, FILTER with
//!   `=`/`!=`/`&&`/BOUND, property paths `/` `^` `|` `*` `+`, ORDER BY, LIMIT/OFFSET);
//! - anything outside that subset is refused with a narrowing hint pointing at a supported
//!   alternative;
//! - `SERVICE`, Update and federation (`FROM`/`FROM NAMED`) are refused at **parse level**,
//!   before evaluation, naming the construct (the moved #41 test: the loader cannot observe
//!   `SERVICE`, so #46 owns it);
//! - strict mode refuses a term the pack does not declare and names it; lenient mode answers
//!   and flags it, both against the store's own declarations;
//! - a row's citation is **read from the store**, never supplied by the deployment and never
//!   invented (#66, #35). It is refused when the store cannot supply one;
//! - there is no remote-fetch path in the query module.
//!
//! Envelope serialization, completeness marking and statuses are #42 and are deliberately not
//! re-asserted here.
//!
//! Citation shape (#66 + #35), both blocks committed in `urn:graph:provenance`:
//!
//! ```text
//! #66 graph binding: one pair per ingested graph, written by the loader.
//! <graph> prov:wasDerivedFrom <urn:graph:pack:<sha256 hex>> .
//! <urn:graph:pack:<sha256 hex>> prov:value "sha256:<sha256 hex>" .
//!
//! #35 assertion node: one reified statement per asserted quad.
//! <urn:assertion:<ULID>> a rdf:Statement ;
//!     rdf:subject <s> ;
//!     rdf:predicate <p> ;
//!     rdf:object <o> ;
//!     dcterms:isPartOf <graph> ;          # the data graph, `urn:graph:default` for the default
//!     prov:wasAttributedTo <actor> ;      # the citation's assertor
//!     urn:tg:validFrom "…" .              # validity; #32 replaces these interim terms
//! ```
//!
//! The RDF default graph is named by the sentinel `urn:graph:default` in the binding and in
//! `citation.graph`. The test suite commits the assertion nodes for its own sample data; the
//! loader (#41) already commits the binding with the data in the same transform.
//!
//! The seam these tests assume — the builder fills it in `graph_rag::query`:
//!
//! ```ignore
//! pub fn parse(sparql: &str) -> Result<Query, QueryError>;
//! // `Query` is opaque: its fields are private, so `execute` is reachable only through `parse`.
//! // Public types derive Debug so a failed `Result::expect_err` can print them.
//!
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! pub enum QueryErrorKind {
//!     Service, Update, Federation, Unsupported, UndeclaredTerm, Uncited, Store,
//! }
//!
//! pub struct QueryError { /* kind, message, hint */ }
//! impl QueryError {
//!     pub fn kind(&self) -> QueryErrorKind;
//!     pub fn hint(&self) -> Option<&str>;
//! }
//!
//! pub struct QueryConfig {
//!     pub mode: graph_rag::discover::PolicyMode,
//!     // No citation registry: the per-graph pack digest and the assertion metadata
//!     // live in the store (`urn:graph:provenance`).
//! }
//! pub struct Row {
//!     pub bindings: Vec<(String, graph_rag::model::Term)>,
//!     pub citation: graph_rag::response::Citation,
//! }
//! pub struct QueryResult {
//!     pub rows: Vec<Row>,
//!     /// Lenient mode only: terms used by the query that the pack does not declare.
//!     pub undeclared_terms: Vec<String>,
//! }
//!
//! pub fn execute<S: graph_rag::store::Store>(
//!     store: &S,
//!     query: &Query,
//!     config: &QueryConfig,
//! ) -> Result<QueryResult, QueryError>;
//! ```
//!
//! For every row `execute` resolves the matched quad's data graph and cites, in order
//! (ADR-0004): the quad's current `rdf:Statement` assertion node when one exists (`assertor`
//! from `prov:wasAttributedTo`, `validity` from the `urn:tg:` interim terms); otherwise the
//! graph's #66 binding read from `urn:graph:provenance` (`graph`, `packDigest` from
//! `prov:value`), with the pack entity as assertor and open validity. Only a row whose graph has
//! no binding is `Uncited`, naming the missing binding: the service refuses rather than invent a
//! graph/assertor/validity/digest.
//!
//! Review blockers (#46), pinned below:
//!
//! - **Citation currency.** A quad may carry several assertion nodes. The engine selects the
//!   one **current at the read time**, not the lexicographically first IRI: a retracted
//!   assertion never supplies the assertor/validity of a row whose other assertion is current.
//!   Where more than one assertion is current, selection is deterministic by validity then
//!   recency. A quad whose every assertion is retracted is not in the current view, so it
//!   yields no row and no citation.
//! - **Read time.** `execute` folds at the read's `T`, never at a fixed `9999-12-31`. Future
//!   assertion and invalidation entries do not apply at the read time. Proposed seam: the
//!   builder adds either `as_of: Option<String>` to `QueryConfig` (setting `as_of: None` in the
//!   `config` helper below) or an additive read-time parameter to `execute`; the default means
//!   "the time of this read" and `Some(T)` pins an as-of read (#18). These tests pin the
//!   default against a 2000 past entry and a 2999 future entry.

use graph_rag::discover::PolicyMode;
use graph_rag::model::{GraphName, Literal, NamedNode, Quad, Term};
use graph_rag::pack::{LoadedPack, load_pack};
use graph_rag::query::{QueryConfig, QueryError, QueryErrorKind, QueryResult, execute, parse};
use graph_rag::response::{Citation, ExtractionTrust, Validity};
use graph_rag::store::{MemoryStore, Store, TransformRequest};
use std::fs;
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const PREFIXES: &str = "PREFIX fx: <https://graph-rag.example/t37/pack#>\n";

// #66: the per-graph pack digest binding.
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const PACK_IRI_PREFIX: &str = "urn:graph:pack:";
const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";

// #35: the reified assertion node.
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
// #32 owns the validity vocabulary; the `urn:tg:` spike terms are the interim stand-ins.
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";

// #43 activity vocabulary needed to make an assertion *managed* (and therefore folded) by
// `transform::current_quads`. Hand-written statements without these stay outside the fold.
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_GENERATED: &str = "http://www.w3.org/ns/prov#generated";
const PROV_INVALIDATED: &str = "http://www.w3.org/ns/prov#invalidated";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";

const ASSERTOR: &str = "did:example:pack-authority";
const VALID_FROM: &str = "2026-12-12T22:00:00Z";

fn iri(local: &str) -> String {
    format!("{FX}{local}")
}

fn node(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI is absolute")
}

fn named(local: &str) -> Term {
    Term::NamedNode(node(&iri(local)))
}

fn literal(value: &str) -> Term {
    Term::Literal(Literal::new_simple_literal(value))
}

fn provenance() -> GraphName {
    GraphName::NamedNode(node(PROVENANCE_GRAPH))
}

/// The graph name as it appears in a binding and in `citation.graph` (#66 sentinel).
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

fn memory() -> MemoryStore {
    MemoryStore::open(Path::new("memory")).expect("in-memory store")
}

fn load_fixture() -> (MemoryStore, LoadedPack) {
    let store = memory();
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the #37 fixture pack loads");
    (store, loaded)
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

/// A stable `urn:assertion:<26-char ULID>` per sample quad (#35).
fn assertion_iri(index: usize) -> String {
    format!("urn:assertion:01JQ8Z{index:020}")
}

/// The two #66 binding quads for one data graph.
fn binding_quads(graph: &str, digest: &str) -> Vec<Quad> {
    let pack = format!("{PACK_IRI_PREFIX}{digest}");
    vec![
        Quad::new(
            node(graph),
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
            Term::NamedNode(node(RDF_STATEMENT)),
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
            Term::NamedNode(node(&graph_text(&data.graph_name))),
            graph.clone(),
        ),
        Quad::new(
            statement.clone(),
            node(PROV_ATTRIBUTED_TO),
            Term::NamedNode(node(assertor)),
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

fn prov(subject: &str, predicate: &str, object: Term) -> Quad {
    Quad::new(node(subject), node(predicate), object, provenance())
}

fn data_quad(subject: &str, predicate: &str, object: &str) -> Quad {
    Quad::new(
        node(subject),
        node(predicate),
        Term::NamedNode(node(object)),
        GraphName::DefaultGraph,
    )
}

/// One `prov:Activity` with its record time (`startedAtTime`) plus the copied truth interval
/// (`validFrom`), and the entries it decides. Every entry's `since` is the activity's record time,
/// creation or modification; `validFrom` is the assertion's truth interval, never the entry's
/// dating. Both use `headVersion` as the commit order, exactly as `transform::commit` writes them.
fn activity_quads(
    activity: &str,
    at: &str,
    version: u64,
    generated: &[&str],
    invalidated: &[&str],
) -> Vec<Quad> {
    let mut quads = vec![
        prov(activity, RDF_TYPE, Term::NamedNode(node(PROV_ACTIVITY))),
        prov(activity, PROV_STARTED, literal(at)),
        prov(activity, TG_VALID_FROM, literal(at)),
        prov(activity, TG_HEAD_VERSION, literal(&version.to_string())),
    ];
    for target in generated {
        quads.push(prov(
            activity,
            PROV_GENERATED,
            Term::NamedNode(node(target)),
        ));
    }
    for target in invalidated {
        quads.push(prov(
            activity,
            PROV_INVALIDATED,
            Term::NamedNode(node(target)),
        ));
    }
    quads
}

/// A managed assertion: its #35 reification plus the activity that created it, so the #43 fold
/// treats the assertion (and its data quad) as managed rather than passing it through.
fn created_assertion(
    data: &Quad,
    assertion: &str,
    activity: &str,
    assertor: &str,
    at: &str,
    version: u64,
) -> Vec<Quad> {
    let mut quads = assertion_quads(data, assertion, assertor, at, None);
    quads.push(prov(
        assertion,
        PROV_GENERATED_BY,
        Term::NamedNode(node(activity)),
    ));
    quads.extend(activity_quads(activity, at, version, &[assertion], &[]));
    quads
}

/// The dated retraction of a managed assertion (`prov:invalidated` on a later activity).
fn retracted_assertion(assertion: &str, activity: &str, at: &str, version: u64) -> Vec<Quad> {
    activity_quads(activity, at, version, &[], &[assertion])
}

/// The fixture pack plus an assertion node for every quad it put in the default graph, so
/// every matching row has a store-supplied citation. The loader has already committed the
/// #66 binding for `urn:graph:default` in its single load transform.
fn load_fixture_with_assertions() -> (MemoryStore, LoadedPack) {
    let (store, loaded) = load_fixture();
    let data: Vec<Quad> = store
        .snapshot()
        .expect("snapshot")
        .quads()
        .expect("quads")
        .into_iter()
        .filter(|quad| quad.graph_name == GraphName::DefaultGraph)
        .collect();
    let mut quads = Vec::new();
    for (index, quad) in data.iter().enumerate() {
        quads.extend(assertion_quads(
            quad,
            &assertion_iri(index),
            ASSERTOR,
            VALID_FROM,
            None,
        ));
    }
    commit(&store, &quads, "query-assertions");
    (store, loaded)
}

/// The citation the store's binding and assertion nodes imply for a default-graph row.
fn expected_citation(digest: &str) -> Citation {
    Citation {
        graph: DEFAULT_GRAPH.to_owned(),
        assertor: ASSERTOR.to_owned(),
        validity: Validity {
            from: Some(VALID_FROM.to_owned()),
            to: None,
        },
        pack_digest: Some(format!("sha256:{digest}")),
        extraction_trust: ExtractionTrust::Curated,
    }
}

fn config(mode: PolicyMode) -> QueryConfig {
    QueryConfig { mode }
}

fn plan(sparql: &str) -> graph_rag::query::Query {
    parse(sparql).unwrap_or_else(|error| panic!("should parse ({sparql}): {error}"))
}

fn run(store: &MemoryStore, sparql: &str, config: &QueryConfig) -> QueryResult {
    execute(store, &plan(sparql), config).unwrap_or_else(|error| panic!("should execute: {error}"))
}

fn term_text(term: &Term) -> String {
    match term {
        Term::NamedNode(node) => node.as_str().to_owned(),
        Term::Literal(literal) => literal.value().to_owned(),
        Term::BlankNode(node) => format!("_:{}", node.as_str()),
    }
}

/// Rows as sorted `(variable, value)` pairs, so conformance compares sets, not engine order.
fn canonical_rows(result: &QueryResult) -> Vec<Vec<(String, String)>> {
    let mut rows: Vec<Vec<(String, String)>> = result
        .rows
        .iter()
        .map(|row| {
            let mut bindings: Vec<(String, String)> = row
                .bindings
                .iter()
                .map(|(name, term)| (name.clone(), term_text(term)))
                .collect();
            bindings.sort();
            bindings
        })
        .collect();
    rows.sort();
    rows
}

fn canonical_expectation(expected: &[(String, Term)]) -> Vec<(String, String)> {
    let mut bindings: Vec<(String, String)> = expected
        .iter()
        .map(|(name, term)| (name.clone(), term_text(term)))
        .collect();
    bindings.sort();
    bindings
}

fn bindings(pairs: &[(&str, Term)]) -> Vec<(String, Term)> {
    pairs
        .iter()
        .map(|(name, term)| ((*name).to_owned(), term.clone()))
        .collect()
}

// ---------------------------------------------------------------------------
// AC: the supported operator/property-path subset has conformance cases.
// ---------------------------------------------------------------------------

struct Case {
    name: &'static str,
    sparql: String,
    expected: Vec<Vec<(String, Term)>>,
}

fn conformance_cases() -> Vec<Case> {
    let cases = [
        (
            "basic graph pattern",
            "SELECT ?story WHERE { ?story a fx:Story . ?story fx:satisfies fx:requirement-1 }",
            vec![bindings(&[("story", named("story-1"))])],
        ),
        (
            "sequence path /",
            "SELECT ?req WHERE { fx:test-1 fx:verifies/fx:satisfies ?req }",
            vec![bindings(&[("req", named("requirement-1"))])],
        ),
        (
            "inverse path ^",
            "SELECT ?test WHERE { fx:story-1 ^fx:verifies ?test }",
            vec![bindings(&[("test", named("test-1"))])],
        ),
        (
            "alternative path |",
            "SELECT ?y WHERE { fx:test-1 (fx:verifies|fx:satisfies) ?y }",
            vec![bindings(&[("y", named("story-1"))])],
        ),
        (
            "one-or-more path +",
            "SELECT ?y WHERE { fx:test-1 (fx:verifies|fx:satisfies)+ ?y }",
            vec![
                bindings(&[("y", named("story-1"))]),
                bindings(&[("y", named("requirement-1"))]),
            ],
        ),
        (
            "zero-or-more path *",
            "SELECT ?x WHERE { fx:test-1 (fx:verifies|fx:satisfies)* ?x }",
            vec![
                bindings(&[("x", named("test-1"))]),
                bindings(&[("x", named("story-1"))]),
                bindings(&[("x", named("requirement-1"))]),
            ],
        ),
        (
            "FILTER equality",
            "SELECT ?s WHERE { ?s a fx:Story . FILTER(?s = fx:story-1) }",
            vec![bindings(&[("s", named("story-1"))])],
        ),
        (
            "OPTIONAL with FILTER BOUND and !=",
            "SELECT ?label WHERE { ?s a fx:Story . OPTIONAL { ?s rdfs:label ?label } FILTER(BOUND(?label) && ?label != \"\") }",
            vec![bindings(&[("label", literal("Identity lookup over the graph."))])],
        ),
    ];
    cases
        .into_iter()
        .map(|(name, body, expected)| Case {
            name,
            sparql: format!(
                "{PREFIXES}PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n{body}"
            ),
            expected,
        })
        .collect()
}

#[test]
fn supported_subset_conformance_cases() {
    let (store, _) = load_fixture_with_assertions();
    let config = config(PolicyMode::Strict);

    for case in conformance_cases() {
        let result = run(&store, &case.sparql, &config);
        let mut expected: Vec<Vec<(String, String)>> = case
            .expected
            .iter()
            .map(|row| canonical_expectation(row))
            .collect();
        expected.sort();
        assert_eq!(
            canonical_rows(&result),
            expected,
            "conformance case `{}` must return exactly the graph's matching rows",
            case.name
        );
    }
}

#[test]
fn order_by_limit_and_offset_conformance() {
    // Three declared, ordered triples in the default graph, each with a store citation.
    let store = memory();
    let triples: Vec<Quad> = ["n3", "n2", "n1"]
        .into_iter()
        .map(|node| {
            Quad::new(
                NamedNode::new(format!("urn:ex:{node}")).unwrap(),
                NamedNode::new("urn:ex:p").unwrap(),
                NamedNode::new("urn:ex:o").unwrap(),
                GraphName::DefaultGraph,
            )
        })
        .collect();
    let declaration = Quad::new(
        NamedNode::new("urn:ex:p").unwrap(),
        NamedNode::new(RDF_TYPE).unwrap(),
        NamedNode::new("http://www.w3.org/2002/07/owl#ObjectProperty").unwrap(),
        GraphName::DefaultGraph,
    );
    let digest = "0".repeat(64);
    let mut quads = vec![declaration];
    quads.extend(triples.iter().cloned());
    quads.extend(binding_quads(DEFAULT_GRAPH, &digest));
    for (index, triple) in triples.iter().enumerate() {
        quads.extend(assertion_quads(
            triple,
            &assertion_iri(index),
            ASSERTOR,
            VALID_FROM,
            None,
        ));
    }
    commit(&store, &quads, "query-order");

    let result = run(
        &store,
        "SELECT ?s WHERE { ?s <urn:ex:p> ?o } ORDER BY ?s LIMIT 1 OFFSET 1",
        &config(PolicyMode::Strict),
    );
    assert_eq!(
        canonical_rows(&result),
        vec![vec![("s".to_owned(), "urn:ex:n2".to_owned())]],
        "ORDER BY/LIMIT/OFFSET must select the second row deterministically"
    );
}

#[test]
fn parser_is_bounded_to_limit_100() {
    let ok = format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }} LIMIT 100");
    assert!(parse(&ok).is_ok(), "LIMIT 100 is inside the baseline cap");

    let over = format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }} LIMIT 101");
    let error = parse(&over).expect_err("LIMIT above 100 must be refused");
    assert_eq!(error.kind(), QueryErrorKind::Unsupported);
    assert!(
        error.to_string().to_lowercase().contains("limit"),
        "the refusal must name LIMIT: {error}"
    );
    let hint = error
        .hint()
        .expect("a bounded refusal carries a narrowing hint");
    assert!(
        hint.contains("100"),
        "the narrowing hint must name the cap (100): {hint}"
    );
}

// ---------------------------------------------------------------------------
// AC: SERVICE, Update and federation are refused at parse level, before
// evaluation, naming the construct (moved from #41: the loader never sees
// SERVICE; #65 settled that the query layer owns it).
// ---------------------------------------------------------------------------

#[test]
fn service_update_and_federation_are_refused_at_parse_before_evaluation() {
    // Pins the parse seam: it takes the query text only, so the refusal is decided
    // before any store is read, and the opaque `Query` cannot be built another way.
    let _parser: fn(&str) -> Result<graph_rag::query::Query, QueryError> = parse;

    let cases = [
        (
            QueryErrorKind::Service,
            "SELECT * WHERE { SERVICE <https://sparql.example/endpoint> { ?s ?p ?o } }",
            "service",
        ),
        (
            QueryErrorKind::Federation,
            "SELECT * FROM <https://remote.example/graph> WHERE { ?s ?p ?o }",
            "from",
        ),
        (
            QueryErrorKind::Federation,
            "SELECT * FROM NAMED <https://remote.example/graph> WHERE { ?s ?p ?o }",
            "from named",
        ),
        (
            QueryErrorKind::Federation,
            "SELECT * FROM <file:///etc/hostname> WHERE { ?s ?p ?o }",
            "from",
        ),
        (
            QueryErrorKind::Update,
            "DELETE WHERE { ?s ?p ?o }",
            "delete",
        ),
        (
            QueryErrorKind::Update,
            "INSERT DATA { <urn:s> <urn:p> <urn:o> }",
            "insert",
        ),
        (
            QueryErrorKind::Update,
            "LOAD <file:///etc/hostname>",
            "load",
        ),
        (QueryErrorKind::Update, "CLEAR ALL", "clear"),
        (QueryErrorKind::Update, "DROP GRAPH <urn:g>", "drop"),
    ];

    for (kind, sparql, construct) in cases {
        let error = parse(sparql)
            .map(|_| ())
            .expect_err("the construct must be refused before evaluation");
        assert_eq!(error.kind(), kind, "{sparql}: wrong refusal class");
        assert!(
            error.to_string().to_lowercase().contains(construct),
            "the refusal must name `{construct}`: {error}"
        );
        assert!(
            parse(sparql).is_err(),
            "parse must keep refusing `{construct}`; nothing may fall through to evaluation"
        );
    }
}

// ---------------------------------------------------------------------------
// AC: unsupported constructs are refused with a narrowing hint.
// ---------------------------------------------------------------------------

#[test]
fn unsupported_constructs_are_refused_with_a_narrowing_hint() {
    let cases = [
        (
            "CONSTRUCT { ?s ?p ?o } WHERE { ?s ?p ?o }",
            "construct",
            "select",
        ),
        (
            "DESCRIBE <https://graph-rag.example/t37/pack#story-1>",
            "describe",
            "describe",
        ),
        ("ASK { ?s ?p ?o }", "ask", "select"),
        (
            "SELECT ?s WHERE { ?s ?p ?o BIND(1 AS ?n) }",
            "bind",
            "filter",
        ),
        (
            "SELECT ?s WHERE { VALUES ?s { <urn:ex:a> } ?s ?p ?o }",
            "values",
            "iri",
        ),
        (
            "SELECT ?s WHERE { { SELECT ?s WHERE { ?s ?p ?o } } }",
            "sub",
            "select",
        ),
        (
            "SELECT (COUNT(?s) AS ?n) WHERE { ?s ?p ?o }",
            "count",
            "select",
        ),
        (
            "SELECT ?s WHERE { ?s ?p ?o MINUS { ?s <urn:ex:p> ?o } }",
            "minus",
            "optional",
        ),
        ("SELECT ?s WHERE { ?s !<urn:ex:p> ?o }", "!", "path"),
    ];

    for (sparql, construct, supported) in cases {
        let error = parse(sparql).expect_err("an unsupported construct must be refused");
        assert_eq!(
            error.kind(),
            QueryErrorKind::Unsupported,
            "{sparql}: wrong refusal class"
        );
        assert!(
            error.to_string().to_lowercase().contains(construct),
            "the refusal must name the construct `{construct}`: {error}"
        );
        let hint = error
            .hint()
            .unwrap_or_else(|| panic!("{sparql}: refusal must carry a narrowing hint"));
        assert!(
            hint.to_lowercase().contains(supported),
            "the hint must point at the supported alternative `{supported}`: {hint}"
        );
    }
}

// ---------------------------------------------------------------------------
// AC: strict and lenient undeclared-term behaviour are separately tested.
// ---------------------------------------------------------------------------

const UNDECLARED_PREDICATE: &str = "https://graph-rag.example/t37/pack#mystery";

fn store_with_undeclared_data() -> (MemoryStore, LoadedPack) {
    let (store, loaded) = load_fixture_with_assertions();
    let quad = Quad::new(
        NamedNode::new(iri("story-1")).unwrap(),
        NamedNode::new(UNDECLARED_PREDICATE).unwrap(),
        NamedNode::new(iri("untyped-object")).unwrap(),
        GraphName::DefaultGraph,
    );
    let mut quads = vec![quad.clone()];
    quads.extend(assertion_quads(
        &quad,
        &assertion_iri(100_000),
        ASSERTOR,
        VALID_FROM,
        None,
    ));
    commit(&store, &quads, "query-undeclared");
    (store, loaded)
}

#[test]
fn strict_mode_refuses_an_undeclared_term_and_names_it() {
    let (store, _) = store_with_undeclared_data();
    let sparql = format!("{PREFIXES}SELECT ?o WHERE {{ fx:story-1 fx:mystery ?o }}");

    let error = execute(&store, &plan(&sparql), &config(PolicyMode::Strict))
        .expect_err("strict mode must refuse a term the pack does not declare");
    assert_eq!(error.kind(), QueryErrorKind::UndeclaredTerm);
    assert!(
        error.to_string().contains(UNDECLARED_PREDICATE),
        "the refusal must name the undeclared term: {error}"
    );
}

#[test]
fn lenient_mode_answers_and_flags_an_undeclared_term() {
    let (store, _) = store_with_undeclared_data();
    let sparql = format!("{PREFIXES}SELECT ?o WHERE {{ fx:story-1 fx:mystery ?o }}");

    let result = execute(&store, &plan(&sparql), &config(PolicyMode::Lenient))
        .expect("lenient mode answers instead of refusing");
    assert_eq!(
        canonical_rows(&result),
        vec![vec![("o".to_owned(), iri("untyped-object"))]],
        "lenient mode returns the matching data"
    );
    assert_eq!(
        result.undeclared_terms,
        vec![UNDECLARED_PREDICATE.to_owned()],
        "lenient mode must flag exactly the undeclared term it used"
    );
    assert!(
        !result.rows.is_empty() && result.rows.iter().all(|row| !row.citation.graph.is_empty()),
        "a lenient answer still carries its citations"
    );
}

#[test]
fn declared_terms_come_from_the_store_not_a_hardcoded_list() {
    // Only a data quad and its citation, with no declaration of fx:Story as a class.
    let store = memory();
    let quad = Quad::new(
        NamedNode::new(iri("story-1")).unwrap(),
        NamedNode::new(RDF_TYPE).unwrap(),
        NamedNode::new(iri("Story")).unwrap(),
        GraphName::DefaultGraph,
    );
    let mut quads = vec![quad.clone()];
    quads.extend(binding_quads(DEFAULT_GRAPH, &"0".repeat(64)));
    quads.extend(assertion_quads(
        &quad,
        &assertion_iri(0),
        ASSERTOR,
        VALID_FROM,
        None,
    ));
    commit(&store, &quads, "query-no-ontology");

    let sparql = format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}");
    let error = execute(&store, &plan(&sparql), &config(PolicyMode::Strict))
        .expect_err("an undeclared class must be refused under strict mode");
    assert_eq!(error.kind(), QueryErrorKind::UndeclaredTerm);
    assert!(
        error.to_string().contains(&iri("Story")),
        "the refusal must name the undeclared class: {error}"
    );

    let lenient = execute(&store, &plan(&sparql), &config(PolicyMode::Lenient))
        .expect("lenient mode answers");
    assert_eq!(
        lenient.undeclared_terms,
        vec![iri("Story")],
        "the class the pack does not declare is flagged"
    );
}

#[test]
fn a_query_over_only_declared_and_builtin_terms_flags_nothing() {
    let (store, _) = load_fixture_with_assertions();
    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}"),
        &config(PolicyMode::Lenient),
    );
    assert!(
        result.undeclared_terms.is_empty(),
        "rdf:type and declared fixture terms are not undeclared: {:?}",
        result.undeclared_terms
    );
}

// ---------------------------------------------------------------------------
// AC: rows carry the envelope citations; no value is invented.
// ---------------------------------------------------------------------------

#[test]
fn rows_carry_the_citation_read_from_the_store() {
    let (store, loaded) = load_fixture_with_assertions();
    let expected = expected_citation(&loaded.pack_digest);

    // The digest is store state: the loader committed the #66 binding with the data.
    let snapshot = store.snapshot().expect("snapshot");
    for quad in binding_quads(DEFAULT_GRAPH, &loaded.pack_digest) {
        assert!(
            snapshot.contains(&quad).expect("contains"),
            "the #66 binding must be in <{PROVENANCE_GRAPH}> before a row can cite it"
        );
    }

    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}"),
        &config(PolicyMode::Strict),
    );
    assert!(!result.rows.is_empty(), "the fixture declares a Story");
    for row in &result.rows {
        assert_eq!(
            row.citation, expected,
            "every row carries the graph/assertor/validity/digest read from the store"
        );
    }
}

#[test]
fn a_row_with_a_current_assertion_is_cited_without_a_pack_binding() {
    // Data and its current assertion node, but no `urn:graph:provenance` pack binding for the
    // graph. ADR-0004 resolves the assertion first, so the row is cited; with no binding there
    // is no pack digest to name, and the citation says so with null.
    let store = memory();
    let quad = Quad::new(
        NamedNode::new(iri("story-1")).unwrap(),
        NamedNode::new(RDF_TYPE).unwrap(),
        NamedNode::new(iri("Story")).unwrap(),
        GraphName::DefaultGraph,
    );
    let mut quads = vec![quad.clone()];
    quads.extend(assertion_quads(
        &quad,
        &assertion_iri(0),
        ASSERTOR,
        VALID_FROM,
        None,
    ));
    commit(&store, &quads, "query-unbound");

    let query = format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}");
    let result = execute(&store, &plan(&query), &config(PolicyMode::Lenient))
        .expect("a current per-quad assertion is citable without a pack binding");
    assert_eq!(result.rows.len(), 1, "the asserted row is returned");
    assert_eq!(
        result.rows[0].citation,
        Citation {
            graph: DEFAULT_GRAPH.to_owned(),
            assertor: ASSERTOR.to_owned(),
            validity: Validity {
                from: Some(VALID_FROM.to_owned()),
                to: None,
            },
            pack_digest: None,
            extraction_trust: ExtractionTrust::Curated,
        },
        "the row cites its own assertion, with no digest it cannot justify"
    );
}

#[test]
fn a_row_with_neither_an_assertion_nor_a_binding_is_uncited_and_named() {
    // The genuinely unciteable case: data committed directly, no assertion node, no binding.
    let store = memory();
    commit(
        &store,
        &[Quad::new(
            NamedNode::new(iri("story-1")).unwrap(),
            NamedNode::new(RDF_TYPE).unwrap(),
            NamedNode::new(iri("Story")).unwrap(),
            GraphName::DefaultGraph,
        )],
        "query-uncited",
    );

    let query = format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}");
    let error = execute(&store, &plan(&query), &config(PolicyMode::Lenient))
        .expect_err("data with neither assertion nor binding must be refused");
    assert_eq!(error.kind(), QueryErrorKind::Uncited);
    assert!(
        error.to_string().contains(DEFAULT_GRAPH),
        "the refusal must name the graph that has no binding: {error}"
    );
    assert!(
        error.to_string().contains("no current per-quad assertion"),
        "the refusal must say both sources were absent: {error}"
    );
}

#[test]
fn a_row_whose_quad_has_no_assertion_node_cites_its_graph_binding() {
    // ADR-0004: pack data has no `rdf:Statement` nodes, so a row in a bound graph cites the
    // graph binding itself: the pack entity as assertor, open validity, the bound digest.
    let store = memory();
    let digest = "0".repeat(64);
    let quad = Quad::new(
        NamedNode::new(iri("story-1")).unwrap(),
        NamedNode::new(RDF_TYPE).unwrap(),
        NamedNode::new(iri("Story")).unwrap(),
        GraphName::DefaultGraph,
    );
    let mut quads = vec![quad];
    quads.extend(binding_quads(DEFAULT_GRAPH, &digest));
    commit(&store, &quads, "query-unasserted");

    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}"),
        &config(PolicyMode::Lenient),
    );
    assert_eq!(result.rows.len(), 1, "the bound quad is cited, not dropped");
    assert_eq!(
        result.rows[0].citation,
        Citation {
            graph: DEFAULT_GRAPH.to_owned(),
            assertor: format!("{PACK_IRI_PREFIX}{digest}"),
            validity: Validity {
                from: None,
                to: None,
            },
            pack_digest: Some(format!("sha256:{digest}")),
            extraction_trust: ExtractionTrust::Curated,
        },
        "the row cites its graph binding: graph, pack entity, open validity, bound digest"
    );
}

// ---------------------------------------------------------------------------
// AC: citation currency. A row cites the assertion that is current at the read
// time; a retracted assertion never supplies its assertor/validity just because
// its IRI sorts first.
// ---------------------------------------------------------------------------

#[test]
fn a_row_cites_the_current_assertion_not_the_lexicographically_first() {
    let store = memory();
    let quad = Quad::new(
        node(&iri("story-1")),
        node(RDF_TYPE),
        Term::NamedNode(node(&iri("Story"))),
        GraphName::DefaultGraph,
    );
    // A sorts before B, but A was retracted; B is the current assertion.
    let retracted = "urn:assertion:01JQ8Z0000000000000000A";
    let current = "urn:assertion:01JQ8Z9999999999999999B";
    let mut quads = vec![quad.clone()];
    quads.extend(binding_quads(DEFAULT_GRAPH, &"0".repeat(64)));
    quads.extend(created_assertion(
        &quad,
        retracted,
        "urn:activity:assert-a",
        "did:example:retracted",
        "2020-01-01T00:00:00Z",
        1,
    ));
    quads.extend(created_assertion(
        &quad,
        current,
        "urn:activity:assert-b",
        "did:example:current",
        "2020-06-01T00:00:00Z",
        3,
    ));
    quads.extend(retracted_assertion(
        retracted,
        "urn:activity:retract-a",
        "2020-03-01T00:00:00Z",
        2,
    ));
    commit(&store, &quads, "query-citation-currency");

    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}"),
        &config(PolicyMode::Lenient),
    );
    assert_eq!(
        result.rows.len(),
        1,
        "the quad has exactly one current assertion, so one row"
    );
    let citation = &result.rows[0].citation;
    assert_eq!(
        citation.assertor, "did:example:current",
        "the row must cite B's assertor, not the retracted A's (A's IRI sorts first)"
    );
    assert_eq!(
        citation.validity.from.as_deref(),
        Some("2020-06-01T00:00:00Z"),
        "the row must cite B's validity, not the retracted A's"
    );
    assert_eq!(
        citation.pack_digest,
        Some(format!("sha256:{}", "0".repeat(64))),
        "the graph's #66 digest is still read from the store"
    );
}

#[test]
fn a_row_prefers_the_latest_current_assertion_by_validity_then_recency() {
    let store = memory();
    let quad = Quad::new(
        node(&iri("story-1")),
        node(RDF_TYPE),
        Term::NamedNode(node(&iri("Story"))),
        GraphName::DefaultGraph,
    );
    // Both assertions are current; only validity then recency can choose between them,
    // and both oppose the lexicographic order.
    let older = "urn:assertion:01JQ8Z0000000000000000A";
    let newer = "urn:assertion:01JQ8Z9999999999999999B";
    let mut quads = vec![quad.clone()];
    quads.extend(binding_quads(DEFAULT_GRAPH, &"0".repeat(64)));
    quads.extend(created_assertion(
        &quad,
        older,
        "urn:activity:assert-older",
        "did:example:older",
        "2020-01-01T00:00:00Z",
        1,
    ));
    quads.extend(created_assertion(
        &quad,
        newer,
        "urn:activity:assert-newer",
        "did:example:newer",
        "2020-06-01T00:00:00Z",
        2,
    ));
    commit(&store, &quads, "query-citation-recency");

    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}"),
        &config(PolicyMode::Lenient),
    );
    assert_eq!(result.rows.len(), 1, "one row for the one current quad");
    let citation = &result.rows[0].citation;
    assert_eq!(
        citation.assertor, "did:example:newer",
        "among current assertions the later validity/recency wins, not the first IRI"
    );
    assert_eq!(
        citation.validity.from.as_deref(),
        Some("2020-06-01T00:00:00Z"),
        "the citation carries the selected assertion's validity"
    );
}

#[test]
fn a_quad_whose_only_assertion_is_retracted_is_not_a_current_row() {
    let store = memory();
    let quad = Quad::new(
        node(&iri("story-1")),
        node(RDF_TYPE),
        Term::NamedNode(node(&iri("Story"))),
        GraphName::DefaultGraph,
    );
    let assertion = assertion_iri(0);
    let mut quads = vec![quad.clone()];
    quads.extend(binding_quads(DEFAULT_GRAPH, &"0".repeat(64)));
    quads.extend(created_assertion(
        &quad,
        &assertion,
        "urn:activity:assert-only",
        ASSERTOR,
        "2020-01-01T00:00:00Z",
        1,
    ));
    quads.extend(retracted_assertion(
        &assertion,
        "urn:activity:retract-only",
        "2020-03-01T00:00:00Z",
        2,
    ));
    commit(&store, &quads, "query-retracted-only");

    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}"),
        &config(PolicyMode::Lenient),
    );
    assert!(
        result.rows.is_empty(),
        "a quad whose only assertion is retracted is not current: no row, no citation"
    );
}

// ---------------------------------------------------------------------------
// AC: read time. `execute` folds at the read's T, so an entry dated after the
// read does not apply. A fixed `9999-12-31` would make both of these pass early.
// ---------------------------------------------------------------------------

#[test]
fn a_future_assertion_is_not_current_at_the_read_time() {
    let store = memory();
    let past = data_quad("urn:ex:past", "urn:ex:p", "urn:ex:o");
    let future = data_quad("urn:ex:future", "urn:ex:p", "urn:ex:o");
    let mut quads = vec![past.clone(), future.clone()];
    quads.extend(binding_quads(DEFAULT_GRAPH, &"0".repeat(64)));
    quads.extend(created_assertion(
        &past,
        "urn:assertion:past",
        "urn:activity:past",
        ASSERTOR,
        "2000-01-01T00:00:00Z",
        1,
    ));
    // Dated centuries ahead of the read (but still before a `9999-12-31` constant).
    quads.extend(created_assertion(
        &future,
        "urn:assertion:future",
        "urn:activity:future",
        ASSERTOR,
        "2999-01-01T00:00:00Z",
        2,
    ));
    commit(&store, &quads, "query-future-assertion");

    let result = run(
        &store,
        "SELECT ?s WHERE { ?s <urn:ex:p> ?o }",
        &config(PolicyMode::Lenient),
    );
    assert_eq!(
        canonical_rows(&result),
        vec![vec![("s".to_owned(), "urn:ex:past".to_owned())]],
        "only the assertion whose entry is at or before the read time is current"
    );
}

#[test]
fn a_future_retraction_does_not_apply_at_the_read_time() {
    let store = memory();
    let quad = data_quad("urn:ex:current", "urn:ex:p", "urn:ex:o");
    let assertion = "urn:assertion:current";
    let mut quads = vec![quad.clone()];
    quads.extend(binding_quads(DEFAULT_GRAPH, &"0".repeat(64)));
    quads.extend(created_assertion(
        &quad,
        assertion,
        "urn:activity:assert-current",
        ASSERTOR,
        "2000-01-01T00:00:00Z",
        1,
    ));
    // A retraction dated after the read must not hide the current row.
    quads.extend(retracted_assertion(
        assertion,
        "urn:activity:retract-later",
        "2999-01-01T00:00:00Z",
        2,
    ));
    commit(&store, &quads, "query-future-retraction");

    let result = run(
        &store,
        "SELECT ?s WHERE { ?s <urn:ex:p> ?o }",
        &config(PolicyMode::Lenient),
    );
    assert_eq!(
        canonical_rows(&result),
        vec![vec![("s".to_owned(), "urn:ex:current".to_owned())]],
        "a retraction dated after the read time is not yet applicable"
    );
    assert_eq!(
        result.rows[0].citation.assertor, ASSERTOR,
        "the row still cites the assertion that is current now"
    );
    assert_eq!(
        result.rows[0].citation.validity.from.as_deref(),
        Some("2000-01-01T00:00:00Z"),
        "the citation validity is the current assertion's, not the future retraction's"
    );
}

#[test]
fn a_query_that_matches_nothing_returns_no_rows_and_no_citation() {
    let (store, _) = load_fixture_with_assertions();
    // Both terms are declared, but no node is both a Requirement and a Story.
    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Requirement . ?s a fx:Story }}"),
        &config(PolicyMode::Strict),
    );
    assert!(
        result.rows.is_empty(),
        "nothing matches, so no row and no citation may be produced"
    );
}

// ---------------------------------------------------------------------------
// AC: no Update, SERVICE, federation or remote-fetch path exists.
// ---------------------------------------------------------------------------

#[test]
fn query_module_has_no_remote_fetch_path() {
    // Either a single module file or a directory of submodules: scan all of it.
    let module_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/query");
    let single = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/query.rs");
    let mut paths = Vec::new();
    if single.exists() {
        paths.push(single);
    }
    if module_dir.is_dir() {
        for entry in fs::read_dir(&module_dir).expect("query module directory reads") {
            let path = entry.expect("query module entry").path();
            if path.extension().is_some_and(|extension| extension == "rs") {
                paths.push(path);
            }
        }
    }
    assert!(
        !paths.is_empty(),
        "the query module must live at src/query.rs or src/query/"
    );

    for path in &paths {
        let source = fs::read_to_string(path).expect("query module source reads");
        for forbidden in [
            "std::net",
            "TcpStream",
            "UdpSocket",
            "ToSocketAddrs",
            "reqwest",
            "ureq",
            "hyper",
            "curl",
        ] {
            assert!(
                !source.contains(forbidden),
                "{} must have no remote-fetch path; found {forbidden}",
                path.display()
            );
        }
    }

    let cargo = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .expect("the crate manifest exists");
    let dependencies = cargo
        .split("[dependencies]")
        .nth(1)
        .expect("Cargo.toml has a dependencies section");
    for forbidden in ["reqwest", "ureq", "hyper", "curl", "isahc", "awc"] {
        assert!(
            !dependencies.contains(forbidden),
            "no HTTP client may be added for query; found {forbidden}"
        );
    }
}
