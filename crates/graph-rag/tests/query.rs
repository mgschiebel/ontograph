//! #46 red tests: `query` over the bounded, read-only SPARQL subset (service spec §3.2–3.3).
//!
//! What these tests lock down, and nothing more:
//! - a named supported subset has conformance cases (SELECT, BGP, OPTIONAL, FILTER with
//!   `=`/`!=`/`&&`/`BOUND`, property paths `/` `^` `|` `*` `+`, ORDER BY, LIMIT/OFFSET);
//! - anything outside that subset is refused with a narrowing hint pointing at a supported
//!   alternative;
//! - `SERVICE`, Update and federation (`FROM`/`FROM NAMED`) are refused at **parse level**,
//!   before evaluation, naming the construct (the moved #41 test: the loader cannot observe
//!   `SERVICE`, so #46 owns it);
//! - strict mode refuses a term the pack does not declare and names it; lenient mode answers
//!   and flags it;
//! - rows carry the envelope citation (graph, assertor, validity, pack digest) supplied by the
//!   deployment; the engine never mints one, and a row without a registered citation is refused;
//! - there is no remote-fetch path in the query module.
//!
//! Envelope serialization, completeness marking and statuses are #42 and are deliberately not
//! re-asserted here.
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
//!     /// One citation per source graph, from the deployment that ingested the pack.
//!     pub citations: Vec<graph_rag::response::Citation>,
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
//! A row whose matched quad is in a graph with no registered citation is `Uncited`, naming the
//! graph: the service refuses rather than invent a graph/assertor/validity/digest.

use graph_rag::discover::PolicyMode;
use graph_rag::model::{Literal, NamedNode, Quad, Term, GraphName};
use graph_rag::pack::{LoadedPack, load_pack};
use graph_rag::query::{QueryConfig, QueryError, QueryErrorKind, QueryResult, execute, parse};
use graph_rag::response::{Citation, Validity};
use graph_rag::store::{MemoryStore, Store, TransformRequest};
use std::fs;
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const PREFIXES: &str = "PREFIX fx: <https://graph-rag.example/t37/pack#>\n";

fn iri(local: &str) -> String {
    format!("{FX}{local}")
}

fn named(local: &str) -> Term {
    Term::NamedNode(NamedNode::new(iri(local)).expect("fixture IRI is absolute"))
}

fn literal(value: &str) -> Term {
    Term::Literal(Literal::new_simple_literal(value))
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

fn citation(pack_digest: &str) -> Citation {
    Citation {
        graph: DEFAULT_GRAPH.to_owned(),
        assertor: "did:example:pack-authority".to_owned(),
        validity: Validity {
            from: Some("2026-12-12T22:00:00Z".to_owned()),
            to: None,
        },
        pack_digest: format!("sha256:{pack_digest}"),
    }
}

fn config_with(pack_digest: &str) -> QueryConfig {
    QueryConfig {
        mode: PolicyMode::Strict,
        citations: vec![citation(pack_digest)],
    }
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
            vec![bindings(&[("label", literal("Story"))])],
        ),
    ];
    cases
        .into_iter()
        .map(|(name, body, expected)| Case {
            name,
            sparql: format!("{PREFIXES}PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n{body}"),
            expected,
        })
        .collect()
}

#[test]
fn supported_subset_conformance_cases() {
    let (store, loaded) = load_fixture();
    let config = config_with(&loaded.pack_digest);

    for case in conformance_cases() {
        let result = run(&store, &case.sparql, &config);
        let expected: Vec<Vec<(String, String)>> = case
            .expected
            .iter()
            .map(|row| canonical_expectation(row))
            .collect();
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
    // Three declared, ordered triples in the default graph.
    let store = memory();
    let triples = ["n3", "n2", "n1"]
        .into_iter()
        .map(|node| {
            Quad::new(
                NamedNode::new(format!("urn:ex:{node}")).unwrap(),
                NamedNode::new("urn:ex:p").unwrap(),
                NamedNode::new("urn:ex:o").unwrap(),
                GraphName::DefaultGraph,
            )
        })
        .collect::<Vec<_>>();
    let declaration = Quad::new(
        NamedNode::new("urn:ex:p").unwrap(),
        NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type").unwrap(),
        NamedNode::new("http://www.w3.org/2002/07/owl#ObjectProperty").unwrap(),
        GraphName::DefaultGraph,
    );
    let mut quads = vec![declaration];
    quads.extend(triples);
    commit(&store, &quads, "query-order");

    let result = run(
        &store,
        "SELECT ?s WHERE { ?s <urn:ex:p> ?o } ORDER BY ?s LIMIT 1 OFFSET 1",
        &QueryConfig {
            mode: PolicyMode::Strict,
            citations: vec![citation("0".repeat(64).as_str())],
        },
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
    let hint = error.hint().expect("a bounded refusal carries a narrowing hint");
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
        (QueryErrorKind::Update, "DELETE WHERE { ?s ?p ?o }", "delete"),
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
        (
            "SELECT ?s WHERE { ?s !<urn:ex:p> ?o }",
            "!",
            "path",
        ),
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
    let (store, loaded) = load_fixture();
    commit(
        &store,
        &[Quad::new(
            NamedNode::new(iri("story-1")).unwrap(),
            NamedNode::new(UNDECLARED_PREDICATE).unwrap(),
            NamedNode::new(iri("untyped-object")).unwrap(),
            GraphName::DefaultGraph,
        )],
        "query-undeclared",
    );
    (store, loaded)
}

#[test]
fn strict_mode_refuses_an_undeclared_term_and_names_it() {
    let (store, loaded) = store_with_undeclared_data();
    let sparql = "SELECT ?o WHERE { fx:story-1 fx:mystery ?o }";

    let error = execute(&store, &plan(sparql), &config_with(&loaded.pack_digest))
        .expect_err("strict mode must refuse a term the pack does not declare");
    assert_eq!(error.kind(), QueryErrorKind::UndeclaredTerm);
    assert!(
        error.to_string().contains(UNDECLARED_PREDICATE),
        "the refusal must name the undeclared term: {error}"
    );
}

#[test]
fn lenient_mode_answers_and_flags_an_undeclared_term() {
    let (store, loaded) = store_with_undeclared_data();
    let sparql = "SELECT ?o WHERE { fx:story-1 fx:mystery ?o }";
    let config = QueryConfig {
        mode: PolicyMode::Lenient,
        citations: vec![citation(&loaded.pack_digest)],
    };

    let result = execute(&store, &plan(sparql), &config)
        .expect("lenient mode answers instead of refusing");
    assert_eq!(
        canonical_rows(&result),
        vec![vec![(
            "o".to_owned(),
            iri("untyped-object")
        )]],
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
    // Only a data quad; nothing declares fx:Story as a class.
    let store = memory();
    commit(
        &store,
        &[Quad::new(
            NamedNode::new(iri("story-1")).unwrap(),
            NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type").unwrap(),
            NamedNode::new(iri("Story")).unwrap(),
            GraphName::DefaultGraph,
        )],
        "query-no-ontology",
    );

    let error = execute(
        &store,
        &plan(&format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}")),
        &config_with(&"0".repeat(64)),
    )
    .expect_err("an undeclared class must be refused under strict mode");
    assert_eq!(error.kind(), QueryErrorKind::UndeclaredTerm);
    assert!(
        error.to_string().contains(&iri("Story")),
        "the refusal must name the undeclared class: {error}"
    );

    let lenient = execute(
        &store,
        &plan(&format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}")),
        &QueryConfig {
            mode: PolicyMode::Lenient,
            citations: vec![citation(&"0".repeat(64))],
        },
    )
    .expect("lenient mode answers");
    assert_eq!(
        lenient.undeclared_terms,
        vec![iri("Story")],
        "the class the pack does not declare is flagged"
    );
}

#[test]
fn a_query_over_only_declared_and_builtin_terms_flags_nothing() {
    let (store, loaded) = load_fixture();
    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}"),
        &QueryConfig {
            mode: PolicyMode::Lenient,
            citations: vec![citation(&loaded.pack_digest)],
        },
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
fn rows_carry_the_configured_envelope_citation_verbatim() {
    let (store, loaded) = load_fixture();
    let expected = citation(&loaded.pack_digest);
    assert_eq!(
        expected.pack_digest,
        format!("sha256:{}", loaded.pack_digest),
        "the citation must carry the digest the loader actually committed"
    );

    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}"),
        &QueryConfig {
            mode: PolicyMode::Strict,
            citations: vec![expected.clone()],
        },
    );
    assert!(!result.rows.is_empty(), "the fixture declares a Story");
    for row in &result.rows {
        assert_eq!(
            row.citation, expected,
            "every row carries the registered citation unchanged"
        );
    }
}

#[test]
fn a_row_with_no_registered_citation_is_refused_not_invented() {
    let (store, _) = load_fixture();
    let error = execute(
        &store,
        &plan(&format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Story }}")),
        &QueryConfig {
            mode: PolicyMode::Strict,
            citations: vec![],
        },
    )
    .expect_err("a row without a registered citation must be refused");
    assert_eq!(error.kind(), QueryErrorKind::Uncited);
    assert!(
        error.to_string().contains(DEFAULT_GRAPH),
        "the refusal must name the graph that has no citation: {error}"
    );
}

#[test]
fn a_query_that_matches_nothing_returns_no_rows_and_no_citation() {
    let (store, loaded) = load_fixture();
    // Both terms are declared, but no node is both a Requirement and a Story.
    let result = run(
        &store,
        &format!("{PREFIXES}SELECT ?s WHERE {{ ?s a fx:Requirement . ?s a fx:Story }}"),
        &config_with(&loaded.pack_digest),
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
