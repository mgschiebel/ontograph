// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #37 red tests: the test pack manifest, the synthetic graph cases, loading
//! through an in-memory store, and no-network loading.
//!
//! The fixture payloads and the synthetic graph do not exist yet; the builder
//! authors them to satisfy this contract.

mod support;

use fixture_pack_check::{
    CASE_CURATED_FACT, CASE_EXECUTABLE_NOT_REQUIREMENT_BEARING, CASE_MACHINE_EXTRACTED_FACT,
    CASE_RETRACTED_EDGE, CASE_STALE_EDGE, CASE_THREE_HOP_PATH, FX_ASSERTED_AT, FX_ASSERTED_BY,
    FX_EXECUTED, FX_EXTRACTED_BY, FX_EXTRACTED_FROM, FX_NODE_PREFIX, FX_RESULT, FX_RETRACTED_AT,
    FX_SATISFIES, FX_VALID_TO, FX_VERIFIES, fixture_dir, graph_path, is_sha256_hex, load_pack,
    pack_dir, read_manifest, sha256_hex,
};
use oxigraph::model::NamedNode;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

// ---------------------------------------------------------------------------
// AC 1: the pack manifest and payloads validate against the #29 loader schema.
// ---------------------------------------------------------------------------

#[test]
fn manifest_validates_against_the_loader_schema() {
    let (manifest, _) = read_manifest(&pack_dir()).expect("test pack manifest");

    assert!(
        !manifest.pack.is_empty(),
        "manifest.pack must name the pack"
    );
    assert!(
        !manifest.pack_version.is_empty(),
        "manifest.packVersion must version the fixture"
    );
    support::assert_utc_timestamp(&manifest.created);

    assert!(
        !manifest.entries.is_empty(),
        "the test pack must pin at least one payload (a handful of ontology terms)"
    );
    assert!(
        manifest
            .entries
            .iter()
            .any(|entry| entry.role == "ontology"),
        "the test pack must carry an ontology payload with role \"ontology\""
    );

    let mut iris = HashSet::new();
    let mut paths = HashSet::new();
    for entry in &manifest.entries {
        NamedNode::new(&entry.iri)
            .unwrap_or_else(|e| panic!("entry iri {:?} is not absolute: {e}", entry.iri));
        assert!(!entry.path.is_empty(), "{}: path is required", entry.iri);
        assert!(
            is_sha256_hex(&entry.sha256),
            "{}: sha256 must be 64 hex characters, got {:?}",
            entry.iri,
            entry.sha256
        );
        assert!(
            entry.size > 0,
            "{}: size must be the payload byte length",
            entry.iri
        );
        assert!(
            !entry.origin.is_empty(),
            "{}: origin is required",
            entry.iri
        );
        assert!(
            !entry.license.id.is_empty(),
            "{}: license.id is required",
            entry.iri
        );
        assert!(
            !entry.publisher_version.is_empty(),
            "{}: publisherVersion is required",
            entry.iri
        );
        assert!(
            !entry.media_type.is_empty(),
            "{}: mediaType is required",
            entry.iri
        );
        assert_eq!(
            entry.media_type, "text/turtle",
            "{}: this test pack pins Turtle payloads",
            entry.iri
        );
        assert!(!entry.role.is_empty(), "{}: role is required", entry.iri);
        assert!(iris.insert(&entry.iri), "duplicate entry iri {}", entry.iri);
        assert!(
            paths.insert(&entry.path),
            "duplicate entry path {}",
            entry.path
        );
    }

    for refusal in &manifest.refusals {
        NamedNode::new(&refusal.iri)
            .unwrap_or_else(|e| panic!("refusal iri {:?} is not absolute: {e}", refusal.iri));
        assert!(
            !refusal.reason.is_empty(),
            "refusal {} needs a reason",
            refusal.iri
        );
    }
}

#[test]
fn manifest_payload_digests_and_sizes_match_the_bytes() {
    let (manifest, _) = read_manifest(&pack_dir()).expect("test pack manifest");

    for entry in &manifest.entries {
        let payload = pack_dir().join(&entry.path);
        let bytes = fs::read(&payload)
            .unwrap_or_else(|e| panic!("pinned payload {} is missing: {e}", payload.display()));
        assert_eq!(
            bytes.len() as u64,
            entry.size,
            "{}: size does not match the pinned bytes",
            entry.iri
        );
        assert_eq!(
            sha256_hex(&bytes),
            entry.sha256.to_ascii_lowercase(),
            "{}: sha256 does not match the pinned bytes",
            entry.iri
        );
    }
}

#[test]
fn manifest_paths_stay_inside_the_pack() {
    let (manifest, _) = read_manifest(&pack_dir()).expect("test pack manifest");
    let root = pack_dir()
        .canonicalize()
        .unwrap_or_else(|e| panic!("pack directory is missing: {e}"));

    for entry in &manifest.entries {
        let relative = Path::new(&entry.path);
        assert!(
            !relative.is_absolute(),
            "{}: path must be relative",
            entry.iri
        );
        assert!(
            !relative.components().any(|c| matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )),
            "{}: path {:?} escapes the pack",
            entry.iri,
            entry.path
        );
        let canonical = root
            .join(relative)
            .canonicalize()
            .unwrap_or_else(|e| panic!("{}: payload {} is missing: {e}", entry.iri, entry.path));
        assert!(
            canonical.starts_with(&root),
            "{}: path {:?} resolves outside the pack",
            entry.iri,
            entry.path
        );
    }
}

// ---------------------------------------------------------------------------
// AC 3: fixtures load through the in-memory backend and are versioned.
// ---------------------------------------------------------------------------

#[test]
fn pack_payloads_load_into_the_in_memory_backend() {
    let pack = load_pack(&pack_dir()).expect("test pack must load into an in-memory store");

    assert!(
        pack.store.iter().count() > 0,
        "loading the pinned payloads must put quads into the in-memory store"
    );
    assert!(
        !pack.manifest.pack_version.is_empty(),
        "a loaded pack must report its version"
    );
    assert!(
        is_sha256_hex(&pack.pack_digest),
        "a loaded pack must record its manifest digest, got {:?}",
        pack.pack_digest
    );
}

#[test]
fn fixture_changes_are_recorded_against_the_pack_version() {
    let (manifest, manifest_digest) = read_manifest(&pack_dir()).expect("test pack manifest");
    let changelog_path = pack_dir().join("CHANGELOG.md");
    let changelog = fs::read_to_string(&changelog_path).unwrap_or_else(|e| {
        panic!(
            "fixture change record {} is missing: {e}",
            changelog_path.display()
        )
    });

    let version_marker = format!("v{}", manifest.pack_version);
    let line = changelog
        .lines()
        .find(|line| line.contains(&version_marker))
        .unwrap_or_else(|| {
            panic!(
                "{} does not record the current fixture version {version_marker}",
                changelog_path.display()
            )
        });
    assert!(
        line.contains(&manifest_digest),
        "the {version_marker} record must pin the current manifest digest {manifest_digest}, got {line:?}"
    );
}

// ---------------------------------------------------------------------------
// AC 2: the synthetic graph covers 3-hop, stale, retracted, curated and
// machine-extracted cases.
// ---------------------------------------------------------------------------

#[test]
fn synthetic_graph_has_a_three_hop_path() {
    let (store, _) = support::loaded();
    let case = support::case(&store, CASE_THREE_HOP_PATH);

    let nodes: Vec<String> = (1..=4)
        .map(|step| support::exactly_one_iri(&store, &case, &format!("{FX_NODE_PREFIX}{step}")))
        .collect();
    assert_eq!(
        nodes.iter().collect::<HashSet<_>>().len(),
        4,
        "the 3-hop path must have four distinct nodes, got {nodes:?}"
    );
    for pair in nodes.windows(2) {
        assert!(
            support::has_any_edge(&store, &pair[0], &pair[1]),
            "the 3-hop path is missing the edge {} -> {}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn synthetic_graph_seeds_a_stale_edge() {
    let (store, manifest) = support::loaded();
    let case = support::case(&store, CASE_STALE_EDGE);
    let (subject, predicate, object) = support::edge(&store, &case);

    assert!(
        support::has_quad(&store, &subject, &predicate, &object),
        "a stale edge is still stored; the fixture must contain the edge"
    );

    let asserted_at = support::exactly_one_literal(&store, &case, FX_ASSERTED_AT);
    let valid_to = support::exactly_one_literal(&store, &case, FX_VALID_TO);
    support::assert_utc_timestamp(&asserted_at);
    support::assert_utc_timestamp(&valid_to);
    assert!(
        asserted_at < valid_to,
        "the stale edge must have had a valid interval"
    );
    assert!(
        valid_to < manifest.created,
        "the stale edge's validity must have lapsed before the fixture was pinned ({valid_to} >= {})",
        manifest.created
    );
}

#[test]
fn synthetic_graph_seeds_a_retracted_edge() {
    let (store, _) = support::loaded();
    let case = support::case(&store, CASE_RETRACTED_EDGE);
    let (subject, predicate, object) = support::edge(&store, &case);

    let asserted_at = support::exactly_one_literal(&store, &case, FX_ASSERTED_AT);
    let retracted_at = support::exactly_one_literal(&store, &case, FX_RETRACTED_AT);
    support::assert_utc_timestamp(&asserted_at);
    support::assert_utc_timestamp(&retracted_at);
    assert!(
        asserted_at <= retracted_at,
        "a retraction cannot precede the assertion ({asserted_at} > {retracted_at})"
    );

    assert!(
        support::has_quad(&store, &subject, &predicate, &object),
        "retraction ends validity without deleting the record; the fixture must keep the edge"
    );
    let valid_to = support::literals(&store, &case, FX_VALID_TO);
    if let Some(valid_to) = valid_to.first() {
        support::assert_utc_timestamp(valid_to);
        assert!(
            valid_to.as_str() <= retracted_at.as_str(),
            "a retracted edge's validity cannot outlive the retraction ({valid_to} > {retracted_at})"
        );
    }
}

#[test]
fn synthetic_graph_seeds_a_curated_fact() {
    let (store, _) = support::loaded();
    let case = support::case(&store, CASE_CURATED_FACT);
    let (subject, predicate, object) = support::edge(&store, &case);

    assert!(
        support::has_quad(&store, &subject, &predicate, &object),
        "the curated fact must be present in the graph"
    );
    let assertor = support::exactly_one_iri(&store, &case, FX_ASSERTED_BY);
    assert!(
        !assertor.is_empty(),
        "a curated fact must name its assertor"
    );
    assert!(
        support::iris(&store, &case, FX_EXTRACTED_FROM).is_empty(),
        "a curated fact must not be derived from a source document"
    );
}

#[test]
fn synthetic_graph_seeds_a_machine_extracted_fact() {
    let (store, _) = support::loaded();
    let case = support::case(&store, CASE_MACHINE_EXTRACTED_FACT);
    let (subject, predicate, object) = support::edge(&store, &case);

    assert!(
        support::has_quad(&store, &subject, &predicate, &object),
        "the machine-extracted fact must be present in the graph"
    );
    let source = support::exactly_one_iri(&store, &case, FX_EXTRACTED_FROM);
    let extractor = support::exactly_one_iri(&store, &case, FX_EXTRACTED_BY);
    assert_ne!(
        source, extractor,
        "the source document and the extractor must be distinct"
    );

    let curated_case = support::case(&store, CASE_CURATED_FACT);
    let curated = support::edge(&store, &curated_case);
    assert_ne!(
        (subject, predicate, object),
        curated,
        "the curated and machine-extracted cases must be different facts"
    );
}

#[test]
fn synthetic_graph_seeds_an_executable_but_not_requirement_bearing_test() {
    let (store, _) = support::loaded();
    let case = support::case(&store, CASE_EXECUTABLE_NOT_REQUIREMENT_BEARING);
    let (test, predicate, run) = support::edge(&store, &case);

    assert_eq!(
        predicate, FX_EXECUTED,
        "the seeded case must record the executable test's execution edge"
    );
    assert!(
        support::has_quad(&store, &test, FX_EXECUTED, &run),
        "the test {test} must be executable: expected {FX_EXECUTED} -> {run}"
    );
    assert_eq!(
        support::exactly_one_literal(&store, &run, FX_RESULT),
        "passed",
        "{run} must record the execution result"
    );

    for predicate in [FX_VERIFIES, FX_SATISFIES] {
        assert!(
            support::iris(&store, &test, predicate).is_empty(),
            "executable is not requirement-bearing: {test} must not link to a requirement via {predicate}"
        );
    }
    assert!(
        support::iris(&store, &case, FX_ASSERTED_BY).is_empty(),
        "no assertor may claim this executable test bears on a requirement"
    );
}

// ---------------------------------------------------------------------------
// AC 3: the synthetic graph is digest-pinned and change-recorded alongside
// its bytes, so a graph edit cannot silently invalidate the seeded cases.
// ---------------------------------------------------------------------------

#[test]
fn synthetic_graph_is_digest_pinned() {
    let (manifest_path, pin) = graph_pin();

    let version = pin["graphVersion"]
        .as_str()
        .unwrap_or_else(|| panic!("{} needs a string graphVersion", manifest_path.display()));
    assert!(
        !version.is_empty(),
        "graphVersion must version the synthetic graph"
    );

    let pinned = pin["sha256"]
        .as_str()
        .unwrap_or_else(|| panic!("{} needs a string sha256", manifest_path.display()));
    assert!(
        is_sha256_hex(pinned),
        "synthetic graph sha256 must be 64 hex characters, got {pinned:?}"
    );

    let graph = fs::read(graph_path())
        .unwrap_or_else(|e| panic!("synthetic graph {} is missing: {e}", graph_path().display()));
    assert_eq!(
        sha256_hex(&graph),
        pinned.to_ascii_lowercase(),
        "fixtures/synthetic-graph/synthetic.ttl changed; update graphVersion and sha256 in {}",
        manifest_path.display()
    );
}

#[test]
fn synthetic_graph_changes_are_recorded() {
    let (manifest_path, pin) = graph_pin();

    let version = pin["graphVersion"]
        .as_str()
        .unwrap_or_else(|| panic!("{} needs a string graphVersion", manifest_path.display()));
    let pinned = pin["sha256"]
        .as_str()
        .unwrap_or_else(|| panic!("{} needs a string sha256", manifest_path.display()));

    let changelog_path = fixture_dir().join("synthetic-graph").join("CHANGELOG.md");
    let changelog = fs::read_to_string(&changelog_path).unwrap_or_else(|e| {
        panic!(
            "synthetic graph change record {} is missing: {e}",
            changelog_path.display()
        )
    });

    let marker = format!("v{version}");
    let line = changelog
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_else(|| {
            panic!(
                "{} does not record the current synthetic graph version {marker}",
                changelog_path.display()
            )
        });
    assert!(
        line.contains(&pinned.to_ascii_lowercase()),
        "the {marker} record must pin the current synthetic graph digest {pinned}, got {line:?}"
    );
}

fn graph_pin() -> (PathBuf, serde_json::Value) {
    let manifest_path = fixture_dir().join("synthetic-graph").join("manifest.json");
    let bytes = fs::read(&manifest_path).unwrap_or_else(|e| {
        panic!(
            "synthetic graph pin {} is missing: {e}",
            manifest_path.display()
        )
    });
    let pin = serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("{} is not valid JSON: {e}", manifest_path.display()));
    (manifest_path, pin)
}

// ---------------------------------------------------------------------------
// AC 4: loading performs no network call and does not depend on the
// production pack loader.
// ---------------------------------------------------------------------------

#[test]
fn fixtures_load_inside_a_network_namespace() {
    let offline_bin = env!("CARGO_BIN_EXE_fixture-offline");
    let output = Command::new("unshare")
        .args(["-r", "-n", offline_bin])
        .output()
        .expect("unshare is required to prove an offline fixture load");

    assert!(
        output.status.success(),
        "offline load failed inside a network namespace:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("OFFLINE_LOAD_OK"),
        "the offline loader did not report success:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn fixture_harness_has_no_production_or_network_dependency() {
    // The pack must be usable by every tool slice without the production pack
    // loader (#41) and without a network stack.
    let manifest = include_str!("../Cargo.toml");
    for forbidden in ["graph-rag", "ontograph", "graph_rag", "reqwest", "hyper", "ureq", "curl"] {
        assert!(
            !manifest.contains(forbidden),
            "testpack/Cargo.toml must not depend on {forbidden:?}"
        );
    }
}
