// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! SPARQL-subset contract (#101 R4): `docs/reference/sparql-subset.md` is the published table, and
//! this file runs one probe per row against the served surface. A row whose construct the service
//! starts accepting or refusing differently fails here, with the page and the observed status named.
//!
//! The page is read, never the source, so "documented" and "served" cannot drift apart silently.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const PACK: &str = "https://example.org/minimal-pack#";

fn page() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference/sparql-subset.md");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// The rows between the docs-contract markers: `status | id | hint?`.
fn rows() -> Vec<(String, String, Option<String>)> {
    let text = page();
    let open = "<!-- docs-contract:subset -->";
    let close = "<!-- /docs-contract:subset -->";
    let start = text
        .find(open)
        .unwrap_or_else(|| panic!("sparql-subset.md has no {open} marker"));
    let rest = &text[start + open.len()..];
    let end = rest
        .find(close)
        .unwrap_or_else(|| panic!("sparql-subset.md has no {close} marker"));
    rest[..end]
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut parts = line.trim_start_matches("- ").splitn(3, '|').map(str::trim);
            let status = parts.next().expect("a status column").to_owned();
            let id = parts.next().expect("an id column").to_owned();
            let hint = parts.next().map(str::to_owned);
            (status, id, hint)
        })
        .collect()
}

fn probe(id: &str) -> &'static str {
    match id {
        "bgp" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l }"
        }
        "optional" => {
            "SELECT ?l ?d WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l OPTIONAL { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn> ?d } }"
        }
        "filter-equality" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l FILTER (?l = \"alpha\") }"
        }
        "order-by" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l } ORDER BY ?l"
        }
        "limit" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l } LIMIT 10"
        }
        "offset" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l } LIMIT 10 OFFSET 0"
        }
        "path-sequence" => {
            "SELECT ?g WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn>/<https://example.org/minimal-pack#dependsOn> ?g }"
        }
        "path-inverse" => {
            "SELECT ?s WHERE { ?s ^<https://example.org/minimal-pack#dependsOn> <https://example.org/minimal-pack#beta> }"
        }
        "path-alternative" => {
            "SELECT ?o WHERE { <https://example.org/minimal-pack#alpha> (<https://example.org/minimal-pack#dependsOn>|<https://example.org/minimal-pack#hasLabel>) ?o }"
        }
        "path-zero-or-more" => {
            "SELECT ?g WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn>* ?g }"
        }
        "path-one-or-more" => {
            "SELECT ?g WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn>+ ?g }"
        }
        "zero-or-one-path" => {
            "SELECT ?g WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn>? ?g }"
        }
        "negated-property-set" => {
            "SELECT ?o WHERE { <https://example.org/minimal-pack#alpha> !<https://example.org/minimal-pack#dependsOn> ?o }"
        }
        "minus" => {
            "SELECT ?c WHERE { ?c a <http://www.w3.org/2002/07/owl#Class> MINUS { ?c <https://example.org/minimal-pack#hasLabel> \"alpha\" } }"
        }
        "exists" => {
            "SELECT ?c WHERE { ?c a <http://www.w3.org/2002/07/owl#Class> FILTER NOT EXISTS { ?c <https://example.org/minimal-pack#hasLabel> ?l } }"
        }
        "union" => {
            "SELECT ?o WHERE { { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn> ?o } UNION { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?o } }"
        }
        "graph" => "SELECT ?s WHERE { GRAPH ?g { ?s ?p ?o } }",
        "bind" => {
            "SELECT ?d WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn> ?x BIND(?x AS ?d) }"
        }
        "values" => {
            "SELECT ?o WHERE { VALUES ?o { <https://example.org/minimal-pack#beta> } <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn> ?o }"
        }
        "distinct" => {
            "SELECT DISTINCT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l }"
        }
        "subquery" => {
            "SELECT ?l WHERE { { SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l } } }"
        }
        "count" => "SELECT (COUNT(*) AS ?n) WHERE { ?s ?p ?o }",
        "group-by" => "SELECT ?p (COUNT(?o) AS ?n) WHERE { ?s ?p ?o } GROUP BY ?p",
        "regex" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l FILTER (REGEX(?l, \"alp\")) }"
        }
        "strstarts" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l FILTER (STRSTARTS(?l, \"al\")) }"
        }
        "strends" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l FILTER (STRENDS(?l, \"ha\")) }"
        }
        "contains" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l FILTER (CONTAINS(?l, \"ph\")) }"
        }
        "ask" => {
            "ASK { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l }"
        }
        "describe" => "DESCRIBE <https://example.org/minimal-pack#alpha>",
        "from" => "SELECT ?s FROM <urn:graph:default> WHERE { ?s ?p ?o }",
        "limit-over-cap" => {
            "SELECT ?l WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?l } LIMIT 101"
        }
        "service" => "SELECT ?s WHERE { SERVICE <https://example.org/s> { ?s ?p ?o } }",
        other => {
            panic!("docs/reference/sparql-subset.md names a probe the test does not know: {other}")
        }
    }
}

fn pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/minimal-pack")
}

fn served(store: &MemoryStore, sparql: &str) -> Value {
    let config = DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "docs-subset".to_owned(),
            version: "1".to_owned(),
            digest: "sha256:0".to_owned(),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    };
    let frame = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": "query", "arguments": {"sparql": sparql}},
    });
    let input = format!("{frame}\n");
    let mut output = Vec::new();
    transport::serve(store, &config, input.as_bytes(), &mut output)
        .expect("the transport answers the frame");
    let text = String::from_utf8(output).expect("UTF-8 replies");
    let reply: Value = serde_json::from_str(text.trim()).expect("one JSON-RPC frame");
    reply["result"].clone()
}

#[test]
fn every_documented_construct_answers_as_the_page_says() {
    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");
    load_pack(&pack_dir(), &store).expect("the example pack loads");

    let rows = rows();
    assert!(
        rows.len() >= 20,
        "the subset page lists the probes: {}",
        rows.len()
    );

    for (status, id, hint) in rows {
        let result = served(&store, probe(&id));
        let observed = result["status"].as_str().unwrap_or("");
        let note = result["completeness"]["note"].as_str();

        match status.as_str() {
            "supported" => assert!(
                observed == "ok" || observed == "no_results",
                "{id}: the page says supported, the service says {observed}: {result}"
            ),
            "refused" => {
                assert_eq!(
                    observed, "refused",
                    "{id}: the page says refused, the service says {observed}: {result}"
                );
                assert_eq!(
                    note,
                    hint.as_deref(),
                    "{id}: the page publishes a different hint than the service emits"
                );
            }
            other => panic!("sparql-subset.md row {id} has an unknown status {other:?}"),
        }
    }
}

/// The page's own point: a supported path that finds nothing is an answer, and the construct the
/// reader guessed about (`+`) is not silently inert.
#[test]
fn an_empty_supported_path_is_no_results_not_a_refusal() {
    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");
    load_pack(&pack_dir(), &store).expect("the example pack loads");

    let result = served(&store, probe("path-one-or-more"));
    assert_eq!(result["status"], "ok", "alpha -> beta -> gamma: {result}");
    assert_eq!(
        result["facts"].as_array().map(Vec::len),
        Some(2),
        "{result}"
    );

    let missing = served(
        &store,
        &format!("SELECT ?g WHERE {{ <{PACK}gamma> <{PACK}dependsOn>+ ?g }}"),
    );
    assert_eq!(
        missing["status"], "no_results",
        "a supported path with no match is an answer: {missing}"
    );
}

/// The three string predicates are real matching, not accepted-and-inert: a wrong prefix filters
/// the row out, and a non-string argument is a type error (FILTER false), not a refusal.
#[test]
fn string_filters_match_and_a_type_error_is_false_not_a_refusal() {
    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");
    load_pack(&pack_dir(), &store).expect("the example pack loads");

    let matching = served(
        &store,
        &format!(
            "SELECT ?l WHERE {{ <{PACK}alpha> <{PACK}hasLabel> ?l FILTER (STRSTARTS(?l, \"al\")) }}"
        ),
    );
    assert_eq!(matching["status"], "ok", "{matching}");
    assert_eq!(
        matching["facts"].as_array().map(Vec::len),
        Some(1),
        "{matching}"
    );

    let not_matching = served(
        &store,
        &format!(
            "SELECT ?l WHERE {{ <{PACK}alpha> <{PACK}hasLabel> ?l FILTER (STRSTARTS(?l, \"zz\")) }}"
        ),
    );
    assert_eq!(not_matching["status"], "no_results", "{not_matching}");

    let type_error = served(
        &store,
        &format!(
            "SELECT ?l WHERE {{ <{PACK}alpha> <{PACK}hasLabel> ?l FILTER (CONTAINS(?l, 42)) }}"
        ),
    );
    assert_eq!(
        type_error["status"], "no_results",
        "a non-string argument is a SPARQL type error, so the filter is false: {type_error}"
    );
}

/// MINUS removes on compatibility, not on mere presence: a right-hand pattern that shares no
/// variable must remove nothing, and a shared variable with the same value does remove the row.
#[test]
fn minus_removes_only_compatible_rows_that_share_a_variable() {
    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");
    load_pack(&pack_dir(), &store).expect("the example pack loads");

    // Left: the three Component instances. Right: only alpha, matched through a shared `?s`.
    let removed = served(
        &store,
        &format!(
            "SELECT ?s WHERE {{ ?s a <{PACK}Component> MINUS {{ ?s <{PACK}hasLabel> \"alpha\" }} }}"
        ),
    );
    assert_eq!(removed["status"], "ok", "{removed}");
    assert_eq!(
        removed["facts"].as_array().map(Vec::len),
        Some(2),
        "alpha is removed by the shared-variable join: {removed}"
    );

    // Disjoint variable sets: SPARQL MINUS removes nothing, so all three rows survive.
    let disjoint = served(
        &store,
        &format!("SELECT ?s WHERE {{ ?s a <{PACK}Component> MINUS {{ ?x a ?y }} }}"),
    );
    assert_eq!(
        disjoint["facts"].as_array().map(Vec::len),
        Some(3),
        "a disjoint MINUS pattern removes nothing: {disjoint}"
    );
}
