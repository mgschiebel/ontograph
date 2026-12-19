// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #45 red tests for the versioned evaluation fixture and the harness's
//! independence from the production server and pack loader.
//!
//! The smoke fixture at `fixtures/eval/smoke.json` does not exist yet; the
//! builder authors it to satisfy this contract.

mod support;

use eval_harness::{Fixture, JobClass, evaluate, fixture_dir, load_fixture};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use support::{FakeServer, sha256_hex};

fn smoke_path() -> PathBuf {
    fixture_dir().join("smoke.json")
}

fn load_smoke() -> Fixture {
    let path = smoke_path();
    assert!(
        path.is_file(),
        "the versioned evaluation fixture {} is missing",
        path.display()
    );
    load_fixture(&path).unwrap_or_else(|error| {
        panic!(
            "the versioned evaluation fixture {} is invalid: {error}",
            path.display()
        )
    })
}

fn assert_iri(value: &str) {
    assert!(
        value.starts_with("urn:") || value.contains("://"),
        "{value:?} must be an absolute IRI"
    );
}

fn assert_utc_timestamp(value: &str) {
    let bytes = value.as_bytes();
    assert_eq!(bytes.len(), 20, "{value:?} must be YYYY-MM-DDTHH:MM:SSZ");
    assert_eq!(bytes[4], b'-', "{value:?}");
    assert_eq!(bytes[7], b'-', "{value:?}");
    assert_eq!(bytes[10], b'T', "{value:?}");
    assert_eq!(bytes[13], b':', "{value:?}");
    assert_eq!(bytes[16], b':', "{value:?}");
    assert_eq!(bytes[19], b'Z', "{value:?}");
}

// ---------------------------------------------------------------------------
// AC 1: the smoke fixture is versioned and scores deterministically.
// ---------------------------------------------------------------------------

#[test]
fn the_smoke_fixture_is_versioned_and_change_recorded() {
    let fixture = load_smoke();

    assert!(!fixture.fixture.is_empty(), "the fixture must name itself");
    assert!(
        !fixture.fixture_version.is_empty(),
        "the fixture must carry a version"
    );
    assert_utc_timestamp(&fixture.created);

    let bytes = fs::read(smoke_path()).expect("the smoke fixture bytes");
    let digest = sha256_hex(&bytes);
    let changelog_path = fixture_dir().join("CHANGELOG.md");
    let changelog = fs::read_to_string(&changelog_path).unwrap_or_else(|error| {
        panic!(
            "the fixture change record {} is missing: {error}",
            changelog_path.display()
        )
    });

    let marker = format!("v{}", fixture.fixture_version);
    let line = changelog
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_else(|| {
            panic!(
                "{} does not record the current fixture version {marker}",
                changelog_path.display()
            )
        });
    assert!(
        line.contains(&digest),
        "the {marker} record must pin the current fixture digest {digest}, got {line:?}"
    );
}

#[test]
fn the_smoke_fixture_has_mechanical_gold_paths_and_scripted_calls() {
    let fixture = load_smoke();

    assert!(
        !fixture.questions.is_empty(),
        "the smoke fixture must carry at least one question"
    );

    let mut ids = HashSet::new();
    for question in &fixture.questions {
        assert!(
            ids.insert(question.id.clone()),
            "duplicate question id {}",
            question.id
        );
        assert!(
            !question.question.is_empty(),
            "{}: the question text is required",
            question.id
        );
        assert!(
            matches!(question.job, JobClass::Lookup | JobClass::MultiHop),
            "{}: the job class must be lookup or multi-hop (#2)",
            question.id
        );

        assert!(
            !question.calls.is_empty(),
            "{}: the scripted client needs at least one call",
            question.id
        );
        for call in &question.calls {
            assert!(
                !call.tool.is_empty(),
                "{}: every scripted call names its tool",
                question.id
            );
            assert!(
                call.arguments.is_object(),
                "{}: every scripted call carries a JSON argument object",
                question.id
            );
            assert!(
                call.response.is_some() ^ call.error.is_some(),
                "{}: every scripted call needs exactly one scripted outcome so the fake test server can replay it",
                question.id
            );
            if let Some(response) = &call.response {
                for field in ["status", "rows", "citations"] {
                    assert!(
                        response.get(field).is_some(),
                        "{}: a §3.3 envelope must carry {field}",
                        question.id
                    );
                }
            }
        }

        assert!(
            !question.gold.answer_nodes.is_empty(),
            "{}: a mechanical gold answer needs at least one node",
            question.id
        );
        for node in &question.gold.answer_nodes {
            assert_iri(node);
        }
        assert!(
            !question.gold.triples.is_empty(),
            "{}: a gold path needs at least one triple",
            question.id
        );
        for triple in &question.gold.triples {
            assert_iri(&triple.subject);
            assert_iri(&triple.predicate);
            assert_iri(&triple.object);
        }
    }
}

#[test]
fn the_smoke_fixture_scores_deterministically() {
    let fixture = load_smoke();

    let mut first_server = FakeServer::new(&fixture);
    let first = evaluate(&mut first_server, &fixture).expect("first scripted run");
    let mut second_server = FakeServer::new(&fixture);
    let second = evaluate(&mut second_server, &fixture).expect("second scripted run");

    assert_eq!(
        first.scorecard, second.scorecard,
        "a smoke fixture must score identically on repeated runs"
    );
    assert_eq!(
        first.scorecard.fixture_version, fixture.fixture_version,
        "the scorecard must name the fixture version it scored"
    );
    assert_eq!(
        serde_json::to_string(&first.scorecard).unwrap(),
        serde_json::to_string(&second.scorecard).unwrap(),
        "the serialized scorecard must be identical on repeated runs"
    );
    assert_eq!(
        first.scorecard.aggregate.total,
        fixture.questions.len(),
        "every scripted question is scored"
    );
    assert_eq!(
        first
            .scorecard
            .questions
            .iter()
            .map(|question| question.id.clone())
            .collect::<Vec<_>>(),
        fixture
            .questions
            .iter()
            .map(|question| question.id.clone())
            .collect::<Vec<_>>(),
        "the report preserves the fixture's question order"
    );
    assert_eq!(
        first_server.observed.len(),
        first_server.scripted_len(),
        "the smoke run must replay every scripted call"
    );
}

// ---------------------------------------------------------------------------
// AC 4: the fixture is pinned to the #37 test pack and synthetic graph, and the
// harness runs without the production pack loader.
// ---------------------------------------------------------------------------

#[test]
fn the_smoke_fixture_pins_the_test_pack_and_synthetic_graph() {
    let fixture = load_smoke();
    let fixtures = fixture_dir()
        .parent()
        .expect("fixtures/eval lives under fixtures")
        .to_path_buf();

    let pack: Value = read_json(&fixtures.join("test-pack").join("manifest.json"));
    let graph: Value = read_json(&fixtures.join("synthetic-graph").join("manifest.json"));

    assert_eq!(
        fixture.pack.id,
        pack["pack"].as_str().expect("pack id"),
        "the smoke fixture must name the pinned test pack"
    );
    assert_eq!(
        fixture.pack.version,
        pack["packVersion"].as_str().expect("pack version"),
        "the smoke fixture must pin the test pack version"
    );
    assert_eq!(
        fixture.graph.version,
        graph["graphVersion"].as_str().expect("graph version"),
        "the smoke fixture must pin the synthetic graph version"
    );
    assert_eq!(
        fixture.graph.sha256.to_ascii_lowercase(),
        graph["sha256"]
            .as_str()
            .expect("graph sha256")
            .to_ascii_lowercase(),
        "the smoke fixture must pin the synthetic graph digest"
    );
}

#[test]
fn the_harness_runs_without_the_production_loader_or_a_network() {
    // The harness must be usable by every tool slice without the production
    // service or its pack loader (#41); the test server is supplied by tests.
    let manifest = include_str!("../Cargo.toml");
    assert!(
        manifest.contains("[workspace]"),
        "eval must stay a standalone crate outside the service workspace"
    );
    for forbidden in [
        "graph-rag",
        "graph_rag",
        "ontograph",
        "reqwest",
        "hyper",
        "ureq",
        "curl",
        "oxigraph",
        "tokio",
    ] {
        assert!(
            !manifest.contains(forbidden),
            "eval/Cargo.toml must not depend on {forbidden:?}"
        );
    }
}

fn read_json(path: &PathBuf) -> Value {
    let bytes = fs::read(path)
        .unwrap_or_else(|error| panic!("pinned fixture {} is missing: {error}", path.display()));
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("{} is not valid JSON: {error}", path.display()))
}
