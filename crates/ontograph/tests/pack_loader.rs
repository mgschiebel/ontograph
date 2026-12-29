// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #41 red tests: the validated offline pack loader (service spec §2.2, §4.4).
//!
//! Contract under test: `ontograph::pack::load_pack(dir, &store)` runs
//! manifest -> path safety -> size/SHA-256 verify of every payload before any
//! parse -> parse verified bytes -> resolve imports to entries or refusals ->
//! topological order with cycle detection -> one commit that also writes the
//! #66 digest binding into `urn:graph:provenance`. No socket or DNS path exists.
//!
//! Error classes are asserted by `PackErrorKind`, never by matching prose; the
//! prose is only checked where the spec names what the failure must say (the
//! IRI, the file, both digests). Media taxonomy is #65: non-Turtle entries are
//! `UnsupportedMediaType`, remote/unpinned import IRIs are `RemoteReference`;
//! the loader does not claim to observe `SERVICE` (#46).

mod support;

use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::pack::{LoadedPack, PackError, PackErrorKind, load_pack, load_pack_with_policy};
use ontograph::store::{MemoryStore, RedbStore, Store};
use serde_json::json;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use support::{Entry, TempPack, build_pack, sha256_hex};

const NS: &str = "https://pack.example/ns#";
const ONTOLOGY: &str = "https://pack.example/a.ttl";
const DEPENDENCY: &str = "https://pack.example/b.ttl";
const OWL_IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";

// #66: the per-graph digest binding lives in the provenance graph.
const PROVENANCE: &str = "urn:graph:provenance";
const DEFAULT_GRAPH: &str = "urn:graph:default";
const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";

/// #82: blank nodes are skolemised from the pinned bytes, not exposed as labels.
#[test]
fn blank_nodes_are_skolemised_and_stable_across_loads() {
    // Two anonymous nodes, nested: oxttl emits the inner property list first, so the inner node
    // is numbered :0 and the outer :1 (the stated rule: first occurrence in the parser's stream).
    let payload = concat!(
        "@prefix ex: <https://pack.example/ns#> .\n",
        "ex:a ex:rel [ ex:q [ ex:r \"v\" ] ] .\n",
    );
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", payload)], &[]);
    let entry_digest = sha256_hex(payload.as_bytes());

    let first = MemoryStore::open(Path::new("memory")).expect("store");
    load_ok(pack.dir(), &first);
    let second = MemoryStore::open(Path::new("memory")).expect("store");
    load_ok(pack.dir(), &second);

    let first_skolems = skolems(&first);
    let expected: std::collections::BTreeSet<String> = [
        format!("urn:skolem:{entry_digest}:0"),
        format!("urn:skolem:{entry_digest}:1"),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        first_skolems, expected,
        "numbering starts at 0 and covers both nested nodes"
    );
    assert_eq!(
        first_skolems,
        skolems(&second),
        "the same pinned bytes mint the same Skolem IRIs in another store"
    );
    assert!(
        !has_blank_terms(&first),
        "no blank node reaches the data the store serves"
    );
}

/// Two entries in one pack: each node is keyed by its own entry digest, so their `:0` cannot
/// collide.
#[test]
fn skolem_iris_are_keyed_per_entry() {
    let a = "@prefix ex: <https://pack.example/ns#> .\nex:a ex:rel [ ex:q 1 ] .\n";
    let b = "@prefix ex: <https://pack.example/ns#> .\nex:b ex:rel [ ex:q 2 ] .\n";
    let pack = build_pack(
        &[
            Entry::turtle(ONTOLOGY, "payloads/a.ttl", a),
            Entry::turtle(DEPENDENCY, "payloads/b.ttl", b),
        ],
        &[],
    );
    let store = MemoryStore::open(Path::new("memory")).expect("store");
    load_ok(pack.dir(), &store);
    let skolems = skolems(&store);
    assert_eq!(skolems.len(), 2, "{skolems:?}");
    let prefixes: std::collections::BTreeSet<String> = skolems
        .iter()
        .filter_map(|iri| iri.strip_suffix(":0").map(str::to_owned))
        .collect();
    assert_eq!(
        prefixes.len(),
        2,
        "each entry's `:0` carries its own digest: {skolems:?}"
    );
}

/// #82: shapes entries are not skolemised, so an unsupported blank-node construct still refuses
/// the install instead of compiling to an inert IRI.
#[test]
fn a_blank_shapes_construct_still_refuses_the_install() {
    let shapes = concat!(
        "@prefix ex: <https://pack.example/ns#> .\n",
        "@prefix sh: <http://www.w3.org/ns/shacl#> .\n",
        "ex:S a sh:NodeShape ; sh:targetClass ex:Thing ;\n",
        // A blank class: the validator refuses it *by node kind* (must be an IRI), which
        // skolemising the shapes would silently turn into a legal-looking IRI.
        "  sh:property [ sh:path ex:p ; sh:class [ ex:label \"anonymous\" ] ] .\n",
    );
    let pack = build_pack(&[Entry::shapes(SHAPES, "payloads/shapes.ttl", shapes)], &[]);
    let store = MemoryStore::open(Path::new("memory")).expect("store");
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::Shapes);
    assert_eq!(
        store.commit_version().expect("head"),
        0,
        "nothing committed"
    );
}

fn skolems(store: &MemoryStore) -> std::collections::BTreeSet<String> {
    store
        .snapshot()
        .expect("snapshot")
        .quads()
        .expect("quads")
        .iter()
        .flat_map(|quad| {
            let subject = match Term::from(quad.subject.clone()) {
                Term::NamedNode(node) => Some(node.as_str().to_owned()),
                _ => None,
            };
            let object = match &quad.object {
                Term::NamedNode(node) => Some(node.as_str().to_owned()),
                _ => None,
            };
            [subject, object].into_iter().flatten()
        })
        .filter(|iri| iri.starts_with("urn:skolem:"))
        .collect()
}

fn has_blank_terms(store: &MemoryStore) -> bool {
    store
        .snapshot()
        .expect("snapshot")
        .quads()
        .expect("quads")
        .iter()
        .any(|quad| {
            matches!(&quad.object, Term::BlankNode(_))
                || matches!(&quad.subject, oxrdf::NamedOrBlankNode::BlankNode(_))
                || matches!(&quad.graph_name, GraphName::BlankNode(_))
        })
}

const CYCLE_A: &str = "https://pack.example/cycle-a.ttl";
const CYCLE_B: &str = "https://pack.example/cycle-b.ttl";

const A_TTL: &str = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix fx: <https://pack.example/ns#> .
<https://pack.example/a.ttl> a owl:Ontology .
fx:alpha a fx:Thing .
"#;

const B_TTL: &str = r#"@prefix fx: <https://pack.example/ns#> .
fx:beta a fx:Thing ;
    fx:label "dependency payload" .
"#;

fn memory() -> MemoryStore {
    MemoryStore::open(Path::new("memory")).expect("in-memory store")
}

fn load_ok<S: Store>(dir: &Path, store: &S) -> LoadedPack {
    match load_pack(dir, store) {
        Ok(loaded) => loaded,
        Err(error) => panic!("pack should load: {error}"),
    }
}

fn load_err<S: Store>(dir: &Path, store: &S) -> PackError {
    match load_pack(dir, store) {
        Ok(_) => panic!("pack should have been refused"),
        Err(error) => error,
    }
}

fn assert_nothing_committed(store: &MemoryStore) {
    assert_eq!(
        store.commit_version().expect("commit version"),
        0,
        "a failed load must not allocate a commit version"
    );
    assert!(
        store
            .snapshot()
            .expect("snapshot")
            .quads()
            .expect("quads")
            .is_empty(),
        "a failed load must not commit any quads"
    );
}

fn assert_sha256(value: &str) {
    assert_eq!(value.len(), 64, "{value:?} must be a hex SHA-256");
    assert!(
        value.bytes().all(|b| b.is_ascii_hexdigit()),
        "{value:?} must be hex"
    );
}

fn quads(store: &MemoryStore) -> Vec<Quad> {
    store.snapshot().expect("snapshot").quads().expect("quads")
}

/// IRI comparison is string comparison (#36 seam: `NamedNode::as_str`), never
/// `Term`/`NamedOrBlankNode` `Display`, whose Turtle spelling may include `<…>`.
fn named(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI is absolute")
}

fn object_iri(term: &Term) -> Option<&str> {
    match term {
        Term::NamedNode(node) => Some(node.as_str()),
        _ => None,
    }
}

fn subject_is(quad: &Quad, iri: &str) -> bool {
    quad.subject == named(iri).into()
}

fn has_subject(store: &MemoryStore, subject: &str) -> bool {
    quads(store).iter().any(|quad| subject_is(quad, subject))
}

fn has_import(store: &MemoryStore, source: &str, target: &str) -> bool {
    quads(store).iter().any(|quad| {
        subject_is(quad, source)
            && quad.predicate.as_str() == OWL_IMPORTS
            && object_iri(&quad.object) == Some(target)
    })
}

fn store_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ontograph-pack-store-{tag}-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn pack_iri(hex: &str) -> String {
    format!("urn:graph:pack:{hex}")
}

/// The two #66 binding quads, in `urn:graph:provenance`: default graph derived
/// from the content-addressed pack, whose `prov:value` is the prefixed digest.
fn binding_quads(digest: &str) -> [Quad; 2] {
    [
        Quad::new(
            named(DEFAULT_GRAPH),
            named(PROV_DERIVED_FROM),
            named(&pack_iri(digest)),
            named(PROVENANCE),
        ),
        Quad::new(
            named(&pack_iri(digest)),
            named(PROV_VALUE),
            Literal::new_simple_literal(format!("sha256:{digest}")),
            named(PROVENANCE),
        ),
    ]
}

// ---------------------------------------------------------------------------
// AC: offline load in one commit, with the manifest digest on every graph.
//
// The pack is built here, not taken from `fixtures/test-pack`. That fixture
// carries an unused refusal, so requiring it to load would silently answer
// #33's open question "is an unused refusal entry an error?". #49 owns refusal
// semantics; this suite keeps refusals out of the happy path.
// ---------------------------------------------------------------------------

#[test]
fn pack_loads_offline_in_one_commit_and_records_its_digest() {
    let pack = build_pack(
        &[
            Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL),
            Entry::turtle(DEPENDENCY, "payloads/b.ttl", B_TTL),
        ],
        &[],
    );
    let expected = pack.manifest_digest();

    let store = memory();
    let loaded = load_ok(pack.dir(), &store);

    assert_sha256(&loaded.pack_digest);
    assert_eq!(
        loaded.pack_digest, expected,
        "the pack digest must be the SHA-256 of the manifest bytes"
    );

    assert_eq!(loaded.commit.version, 1, "a pack load commits exactly once");
    assert_eq!(store.commit_version().expect("version"), 1);
    assert_eq!(loaded.graphs.len(), 2, "both entries are ingested graphs");
    for graph in &loaded.graphs {
        assert_eq!(
            graph.pack_digest, loaded.pack_digest,
            "each ingested graph records the pack digest"
        );
    }

    assert!(
        has_subject(&store, &format!("{NS}alpha")),
        "the ontology payload was not ingested"
    );
}

// ---------------------------------------------------------------------------
// AC: tamper refusal before any parse, naming file and both digests.
// ---------------------------------------------------------------------------

#[test]
fn tampered_payload_is_refused_before_parse_and_nothing_is_committed() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL)], &[]);
    let expected = sha256_hex(A_TTL.as_bytes());
    let payload = pack.payload("payloads/a.ttl");

    // Same byte length, digest broken, and no longer valid Turtle: if the
    // loader parsed before verifying, this would surface as a parse failure.
    let mut bytes = fs::read(&payload).expect("payload");
    let index = bytes
        .iter()
        .position(|byte| *byte == b'T')
        .expect("A_TTL contains a capital T");
    bytes[index] = b'!';
    fs::write(&payload, &bytes).expect("tamper");

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(
        error.kind(),
        PackErrorKind::Verify,
        "tampering must fail verification, before parse: {error}"
    );

    let actual = sha256_hex(&bytes);
    let message = error.to_string();
    assert!(message.contains("payloads/a.ttl"), "{message}");
    assert!(
        message.contains(&expected),
        "failure must name the expected digest {expected}: {message}"
    );
    assert!(
        message.contains(&actual),
        "failure must name the actual digest {actual}: {message}"
    );
    assert_nothing_committed(&store);
}

// ---------------------------------------------------------------------------
// AC: missing-payload refusal, naming the missing reference, no partial load.
// ---------------------------------------------------------------------------

#[test]
fn missing_payload_is_refused_naming_the_reference_and_nothing_is_committed() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL)], &[]);
    fs::remove_file(pack.payload("payloads/a.ttl")).expect("remove payload");

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::Verify, "{error}");

    let message = error.to_string();
    assert!(message.contains(ONTOLOGY), "missing reference: {message}");
    assert!(message.contains("payloads/a.ttl"), "{message}");
    assert_nothing_committed(&store);
}

// ---------------------------------------------------------------------------
// AC: unpinned owl:imports refused by IRI.
// ---------------------------------------------------------------------------

const UNPINNED: &str = "https://example.org/onto/unpinned.ttl";

#[test]
fn unpinned_import_is_refused_by_iri() {
    let payload = format!(
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix fx: <{NS}> .
<{ONTOLOGY}> a owl:Ontology ; owl:imports <{UNPINNED}> .
fx:alpha a fx:Thing .
"#
    );
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", &payload)], &[]);

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(
        error.kind(),
        PackErrorKind::RemoteReference,
        "an unpinned import must be refused: {error}"
    );

    let message = error.to_string();
    assert!(message.contains(UNPINNED), "{message}");
    assert!(
        message.contains(ONTOLOGY),
        "the importing document: {message}"
    );
    assert_nothing_committed(&store);
}

// ---------------------------------------------------------------------------
// AC: import redirection loads the pinned target offline (OWL 2 §3.4 redirect
// is loader code: Oxigraph stores owl:imports as a plain triple, #29).
// ---------------------------------------------------------------------------

#[test]
fn import_redirection_loads_the_pinned_target_offline() {
    let payload = format!(
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix fx: <{NS}> .
<{ONTOLOGY}> a owl:Ontology ; owl:imports <{DEPENDENCY}> .
fx:alpha a fx:Thing .
"#
    );
    let pack = build_pack(
        &[
            Entry::turtle(ONTOLOGY, "payloads/a.ttl", &payload),
            Entry::turtle(DEPENDENCY, "payloads/b.ttl", B_TTL),
        ],
        &[],
    );

    let store = memory();
    let loaded = load_ok(pack.dir(), &store);
    assert_eq!(loaded.commit.version, 1);
    assert_eq!(loaded.graphs.len(), 2);

    assert!(
        has_subject(&store, &format!("{NS}beta")),
        "the imported payload's triples were not ingested; the loader did not redirect the import"
    );
    assert!(
        has_import(&store, ONTOLOGY, DEPENDENCY),
        "the mapped owl:imports edge must survive in the store"
    );
}

// ---------------------------------------------------------------------------
// AC: imports are topologically ordered with cycle detection.
//
// A cycle cannot be topologically ordered, so the pack is refused as a whole:
// the error names every document in the cycle, no commit version is allocated
// and nothing reaches the store.
// ---------------------------------------------------------------------------

#[test]
fn import_cycle_is_refused_naming_the_cycle_with_nothing_committed() {
    let a = format!(
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix fx: <{NS}> .
<{CYCLE_A}> a owl:Ontology ; owl:imports <{CYCLE_B}> .
fx:cycleA a fx:Thing .
"#
    );
    let b = format!(
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix fx: <{NS}> .
<{CYCLE_B}> a owl:Ontology ; owl:imports <{CYCLE_A}> .
fx:cycleB a fx:Thing .
"#
    );
    let pack = build_pack(
        &[
            Entry::turtle(CYCLE_A, "payloads/cycle-a.ttl", &a),
            Entry::turtle(CYCLE_B, "payloads/cycle-b.ttl", &b),
        ],
        &[],
    );

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(
        error.kind(),
        PackErrorKind::ImportCycle,
        "a cyclic import graph must be a typed refusal: {error}"
    );

    let message = error.to_string();
    assert!(
        message.contains(CYCLE_A) && message.contains(CYCLE_B),
        "the refusal must name the cycle {CYCLE_A} <-> {CYCLE_B}: {message}"
    );
    assert_nothing_committed(&store);
}

// ---------------------------------------------------------------------------
// AC: a file:/// import is refused, not read from disk.
// ---------------------------------------------------------------------------

#[test]
fn file_uri_import_is_refused_by_iri_and_not_read_from_disk() {
    // /etc/hostname exists and is not Turtle; reading or parsing it would be
    // observable as a different failure. The loader must refuse the IRI.
    let target = "file:///etc/hostname";
    let payload = format!(
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix fx: <{NS}> .
<{ONTOLOGY}> a owl:Ontology ; owl:imports <{target}> .
fx:alpha a fx:Thing .
"#
    );
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", &payload)], &[]);

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(
        error.kind(),
        PackErrorKind::RemoteReference,
        "a file:/// import must be redirected to a pinned entry or refused: {error}"
    );
    assert!(
        error.to_string().contains(target),
        "the refusal must name the IRI: {error}"
    );
    assert_nothing_committed(&store);
}

// ---------------------------------------------------------------------------
// AC (#65): the loader accepts Turtle/SHACL only. Any other media type is
// `UnsupportedMediaType`; `RemoteReference` is reserved for an entry or
// `owl:imports` IRI naming a remote/unpinned resource. The loader cannot
// observe `SERVICE`/remote `@context`, so it does not claim to (#46).
// ---------------------------------------------------------------------------

#[test]
fn non_turtle_entries_are_refused_as_unsupported_media_type() {
    // A JSON-LD entry stands in for a remote @context; a SPARQL query entry
    // would carry SERVICE, but the loader only sees the media type.
    let cases = [
        (
            "application/ld+json",
            "payloads/context.jsonld",
            r#"{"@context":"https://schema.org/"}"#,
        ),
        (
            "application/sparql-query",
            "payloads/service.rq",
            "SELECT * WHERE { SERVICE <https://sparql.example/endpoint> { ?s ?p ?o } }",
        ),
    ];

    for (media_type, path, content) in cases {
        let iri = format!("https://pack.example/{path}");
        let entry = Entry {
            iri: &iri,
            path,
            media_type,
            content,
            role: "ontology",
        };
        let pack = build_pack(&[entry], &[]);

        let store = memory();
        let error = load_err(pack.dir(), &store);
        assert_eq!(
            error.kind(),
            PackErrorKind::UnsupportedMediaType,
            "non-Turtle media type {media_type} must be an unsupported-media refusal: {error}"
        );
        assert!(
            error.to_string().contains(&iri),
            "the refusal must name the entry IRI {iri}: {error}"
        );
        assert_nothing_committed(&store);
    }
}

// ---------------------------------------------------------------------------
// AC: every ingested graph records the pack digest.
// ---------------------------------------------------------------------------

#[test]
fn every_ingested_graph_records_the_pack_digest() {
    let pack = build_pack(
        &[
            Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL),
            Entry::turtle(DEPENDENCY, "payloads/b.ttl", B_TTL),
        ],
        &[],
    );
    let expected = pack.manifest_digest();

    let store = memory();
    let loaded = load_ok(pack.dir(), &store);
    assert_eq!(loaded.pack_digest, expected);
    assert_sha256(&loaded.pack_digest);

    let mut entries: Vec<&str> = loaded
        .graphs
        .iter()
        .map(|graph| graph.entry_iri.as_str())
        .collect();
    entries.sort_unstable();
    assert_eq!(entries, vec![ONTOLOGY, DEPENDENCY]);
    for graph in &loaded.graphs {
        assert_sha256(&graph.pack_digest);
        assert_eq!(
            graph.pack_digest, loaded.pack_digest,
            "graph {} does not record the pack digest",
            graph.entry_iri
        );
    }
}

// ---------------------------------------------------------------------------
// AC (#66): the digest binding is committed with the data into
// `urn:graph:provenance` and is still readable after a reopen.
// ---------------------------------------------------------------------------

#[test]
fn pack_digest_binding_is_committed_and_survives_reopen() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL)], &[]);
    let digest = pack.manifest_digest();
    let dir = store_dir("digest-reopen");
    let expected = binding_quads(&digest);

    {
        let store = RedbStore::open(&dir).expect("redb store");
        let loaded = load_ok(pack.dir(), &store);
        assert_eq!(loaded.pack_digest, digest);
        assert_eq!(
            loaded.commit.version, 1,
            "binding and data share one commit"
        );

        let snapshot = store.snapshot().expect("snapshot");
        for quad in &expected {
            assert!(
                snapshot.contains(quad).expect("contains"),
                "the load must commit the #66 digest binding into <{PROVENANCE}> (predicate {})",
                quad.predicate.as_str()
            );
        }
    }

    // Reopen: the binding is store state, not a transient `LoadedPack` field.
    let reopened = RedbStore::open(&dir).expect("reopen");
    let snapshot = reopened.snapshot().expect("snapshot");
    for quad in &expected {
        assert!(
            snapshot.contains(quad).expect("contains"),
            "the digest binding must survive a reopen"
        );
    }
    drop(reopened);
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// AC (#66): the same digest reloads as a no-op; a different digest for the
// same graph is refused with nothing committed.
// ---------------------------------------------------------------------------

#[test]
fn reloading_the_same_digest_is_an_idempotent_no_op() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL)], &[]);
    let dir = store_dir("digest-reload");
    let store = RedbStore::open(&dir).expect("redb store");

    let first = load_ok(pack.dir(), &store);
    let version = store.commit_version().expect("version");
    let before = store.snapshot().expect("snapshot").quads().expect("quads");

    let second = load_ok(pack.dir(), &store);
    assert_eq!(
        second.commit.version, first.commit.version,
        "reloading the same digest must not allocate a new commit version"
    );
    assert_eq!(store.commit_version().expect("version"), version);
    assert_eq!(
        store.snapshot().expect("snapshot").quads().expect("quads"),
        before,
        "reloading the same digest must not change the store"
    );

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_different_digest_for_the_same_graph_is_refused_with_nothing_committed() {
    let first_pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL)], &[]);
    let dir = store_dir("digest-mismatch");
    let store = RedbStore::open(&dir).expect("redb store");
    load_ok(first_pack.dir(), &store);

    let version = store.commit_version().expect("version");
    let before = store.snapshot().expect("snapshot").quads().expect("quads");

    // Same entry IRI (the graph), different manifest bytes (the pack digest).
    let changed = format!("{A_TTL}fx:gamma a fx:Thing .\n");
    let second_pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", &changed)], &[]);
    assert_ne!(
        first_pack.manifest_digest(),
        second_pack.manifest_digest(),
        "the second pack must have a different digest"
    );

    let _refusal = load_err(second_pack.dir(), &store);
    assert_eq!(
        store.commit_version().expect("version"),
        version,
        "a refused rebind must not commit"
    );
    assert_eq!(
        store.snapshot().expect("snapshot").quads().expect("quads"),
        before,
        "a refused rebind must leave the store untouched"
    );

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Path safety: an entry may not escape the pack directory.
// ---------------------------------------------------------------------------

#[test]
fn entry_path_escaping_the_pack_is_refused() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "../escaped.ttl", A_TTL)], &[]);
    assert!(
        pack.dir()
            .parent()
            .expect("temp parent")
            .join("escaped.ttl")
            .exists(),
        "the escape fixture must exist outside the pack directory"
    );

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::UnsafePath, "{error}");
    assert_nothing_committed(&store);
}

// ---------------------------------------------------------------------------
// Path safety: lexical checks are not enough; a symlink that resolves outside
// the pack must be refused after canonicalisation, before verification.
// ---------------------------------------------------------------------------

#[test]
fn symlink_payload_escaping_the_pack_is_refused() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL)], &[]);
    let outside = pack
        .dir()
        .parent()
        .expect("temp parent")
        .join("outside.ttl");
    // The target verifies: same bytes, same size and digest. Only the resolved
    // path is unsafe, so a loader without canonicalisation would ingest it.
    fs::write(&outside, A_TTL).expect("outside payload");
    let payload = pack.payload("payloads/a.ttl");
    fs::remove_file(&payload).expect("remove payload");
    std::os::unix::fs::symlink(&outside, &payload).expect("symlink payload to outside file");

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(
        error.kind(),
        PackErrorKind::UnsafePath,
        "a symlink payload resolving outside the pack must be unsafe: {error}"
    );
    assert_nothing_committed(&store);
}

// ---------------------------------------------------------------------------
// AC: no socket or DNS call during load. A fresh network namespace alone is
// not proof (#29 §5.2): glibc still reaches the host's systemd-resolved over
// its unix socket. The run therefore also enters a mount namespace, masks the
// resolver socket over /dev/null, and asserts the mask is effective (the path
// is a character device and DNS genuinely fails) before loading.
// ---------------------------------------------------------------------------

const CHILD_DIR: &str = "ONTOGRAPH_PACK_CHILD_DIR";
const RESOLVER_SOCKET: &str = "/run/systemd/resolve/io.systemd.Resolve";

const MASK_SCRIPT: &str = concat!(
    "resolver=/run/systemd/resolve/io.systemd.Resolve; ",
    "if [ -e \"$resolver\" ]; then ",
    "mount --bind /dev/null \"$resolver\" || { echo 'cannot mask the resolver socket' >&2; exit 97; }; ",
    "fi; ",
    "exec \"$0\" \"$@\""
);

#[test]
fn offline_child_loads_pack_without_network() {
    let Ok(dir) = std::env::var(CHILD_DIR) else {
        // Only meaningful when re-executed by the test below.
        return;
    };

    // Control: the resolver socket must actually be masked. Without this the
    // network namespace can false-pass while DNS still resolves via the host.
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if let Ok(metadata) = fs::metadata(RESOLVER_SOCKET) {
            assert!(
                metadata.file_type().is_char_device(),
                "{RESOLVER_SOCKET} is not masked over /dev/null; the offline check cannot pass"
            );
        }
    }

    // Control: a hostname must not resolve. `getaddrinfo` is the path a loader
    // would take if it dereferenced an import.
    let dns = ("example.com", 443)
        .to_socket_addrs()
        .map(|addrs| addrs.collect::<Vec<_>>());
    assert!(
        !matches!(&dns, Ok(addrs) if !addrs.is_empty()),
        "DNS still resolves inside the masked namespace; the mask is not effective: {dns:?}"
    );

    let unreachable = TcpStream::connect_timeout(
        &SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443),
        Duration::from_secs(5),
    );
    assert!(
        unreachable.is_err(),
        "the network is reachable here; this run cannot prove an offline load"
    );

    let store = memory();
    let loaded = load_ok(Path::new(&dir), &store);
    assert_eq!(loaded.commit.version, 1);
    assert!(
        !quads(&store).is_empty(),
        "the offline load produced no quads"
    );
    println!("OFFLINE_CHILD_LOAD_OK");
}

#[test]
fn no_socket_or_dns_call_during_load_inside_a_masked_namespace() {
    // GitHub-hosted runners restrict unprivileged user namespaces (AppArmor), so the check skips
    // loudly there rather than failing a run it cannot prove. It still runs on hosts that allow it.
    let probe = Command::new("unshare")
        .args(["-r", "-n", "-m", "true"])
        .status();
    match probe {
        Ok(status) if status.success() => {}
        Ok(_) | Err(_) => {
            eprintln!(
                "skipped: this host cannot create a user+network+mount namespace \
                 (`unshare -r -n -m`); the offline-load proof runs where it can"
            );
            return;
        }
    }
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL)], &[]);
    let exe = std::env::current_exe().expect("test binary path");
    let output = Command::new("unshare")
        .args(["-r", "-n", "-m", "sh", "-c", MASK_SCRIPT])
        .arg(&exe)
        .args([
            "--exact",
            "offline_child_loads_pack_without_network",
            "--nocapture",
        ])
        .env(CHILD_DIR, pack.dir())
        .output()
        .map_err(|error| {
            format!(
                "the offline check needs `unshare -r -n -m` (util-linux) for its mount namespace: {error}"
            )
        })
        .expect("network + mount namespace");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "offline load failed inside the masked namespace:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("OFFLINE_CHILD_LOAD_OK"),
        "offline child did not report success:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}

// ---------------------------------------------------------------------------
// #33/#49: refusal semantics — a used refusal is a caveat; a stale or pinned one fails.
// ---------------------------------------------------------------------------

const IMPORT_A: &str = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix fx: <https://pack.example/ns#> .
<https://pack.example/a.ttl> a owl:Ontology ;
    owl:imports <https://pack.example/c.ttl> .
fx:alpha a fx:Thing .
"#;

const UNUSED: &str = "https://pack.example/unused.ttl";
const IMPORTED: &str = "https://pack.example/c.ttl";

#[test]
fn a_used_refusal_is_a_loadable_caveat() {
    let pack = build_pack(
        &[Entry::turtle(ONTOLOGY, "a.ttl", IMPORT_A)],
        &[(IMPORTED, "living vocabulary not pinned")],
    );
    let store = memory();
    let loaded = load_ok(pack.dir(), &store);
    assert_eq!(loaded.graphs.len(), 1, "the import is recorded and skipped");
}

#[test]
fn an_unused_refusal_is_a_manifest_error() {
    let pack = build_pack(
        &[Entry::turtle(ONTOLOGY, "a.ttl", A_TTL)],
        &[(UNUSED, "stale manifest entry")],
    );
    let error = load_err(pack.dir(), &memory());
    assert_eq!(error.kind(), PackErrorKind::Manifest);
    assert!(
        error.to_string().contains("unused refusal"),
        "the refusal names the stale entry: {error}"
    );
}

#[test]
fn a_refusal_naming_a_pinned_entry_is_a_manifest_error() {
    let pack = build_pack(
        &[Entry::turtle(ONTOLOGY, "a.ttl", A_TTL)],
        &[(ONTOLOGY, "cannot refuse what is pinned")],
    );
    let error = load_err(pack.dir(), &memory());
    assert_eq!(error.kind(), PackErrorKind::Manifest);
    assert!(
        error.to_string().contains("already pins"),
        "the refusal says the entry is pinned: {error}"
    );
}

#[test]
fn duplicate_entry_iris_fail_closed() {
    let pack = build_pack(
        &[
            Entry::turtle(ONTOLOGY, "a.ttl", A_TTL),
            Entry::turtle(ONTOLOGY, "second.ttl", B_TTL),
        ],
        &[],
    );
    let error = load_err(pack.dir(), &memory());
    assert_eq!(error.kind(), PackErrorKind::Manifest);
    assert!(
        error.to_string().contains("duplicate entry IRI"),
        "the duplicate is named: {error}"
    );
}

// ---------------------------------------------------------------------------
// #44: shapes entries validate the pack before the single commit
// ---------------------------------------------------------------------------

const SHAPES: &str = "https://pack.example/shapes.ttl";

const SHAPES_TTL: &str = r#"@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix fx: <https://pack.example/ns#> .
fx:ThingShape a sh:NodeShape ;
    sh:targetClass fx:Thing ;
    sh:property [ sh:path fx:label ; sh:minCount 1 ] .
"#;

#[test]
fn a_conforming_pack_with_shapes_is_validated() {
    let pack = build_pack(
        &[
            Entry::turtle(DEPENDENCY, "b.ttl", B_TTL),
            Entry::shapes(SHAPES, "shapes.ttl", SHAPES_TTL),
        ],
        &[],
    );
    let loaded = load_ok(pack.dir(), &memory());
    assert_eq!(
        loaded.validation,
        ontograph::discover::Validation::Validated,
        "shapes were supplied and the batch produced zero violations"
    );
}

#[test]
fn a_pack_without_shapes_is_unvalidated_not_validated() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "a.ttl", A_TTL)], &[]);
    let loaded = load_ok(pack.dir(), &memory());
    assert_eq!(
        loaded.validation,
        ontograph::discover::Validation::Unvalidated
    );
}

#[test]
fn a_violating_batch_is_refused_before_anything_is_committed() {
    let pack = build_pack(
        &[
            Entry::turtle(ONTOLOGY, "a.ttl", A_TTL),
            Entry::shapes(SHAPES, "shapes.ttl", SHAPES_TTL),
        ],
        &[],
    );
    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::Violations);
    let message = error.to_string();
    assert!(
        message.contains("validation violation") && message.contains("shacl#minCount"),
        "the refusal names the component: {message}"
    );
    assert_nothing_committed(&store);
}

#[test]
fn an_unsupported_shape_construct_is_refused_before_anything_is_committed() {
    let unsupported = SHAPES_TTL.replace("sh:minCount 1", "sh:or ( [ sh:class fx:Thing ] )");
    let pack = build_pack(
        &[
            Entry::turtle(DEPENDENCY, "b.ttl", B_TTL),
            Entry::shapes(SHAPES, "shapes.ttl", &unsupported),
        ],
        &[],
    );
    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::Shapes);
    assert!(
        error.to_string().contains("unsupported constraint"),
        "{error}"
    );
    assert_nothing_committed(&store);
}

#[test]
fn malformed_shapes_turtle_is_refused_as_a_verify_error() {
    let pack = build_pack(
        &[
            Entry::turtle(DEPENDENCY, "b.ttl", B_TTL),
            Entry::shapes(SHAPES, "shapes.ttl", "this is not turtle"),
        ],
        &[],
    );
    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::Verify);
    assert!(
        error.to_string().contains("shapes.ttl"),
        "the refusal names the payload: {error}"
    );
    assert_nothing_committed(&store);
}

// ---------------------------------------------------------------------------
// #83: the manifest metadata check (spec §2.2)
// ---------------------------------------------------------------------------

/// Rewrite the manifest in place; the payload pins stay valid because only metadata changes.
fn rewrite_manifest(pack: &TempPack, mutate: impl FnOnce(&mut serde_json::Value)) {
    let path = pack.payload("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("manifest")).expect("manifest JSON");
    mutate(&mut manifest);
    fs::write(
        &path,
        serde_json::to_vec(&manifest).expect("manifest bytes"),
    )
    .expect("rewrite");
}

#[test]
fn verified_manifest_metadata_is_reported_field_by_field() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "a.ttl", A_TTL)], &[]);
    let loaded = load_ok(pack.dir(), &memory());
    assert_eq!(
        loaded.manifest.verified,
        vec!["origin", "license", "publisherVersion", "role"],
        "every supplied metadata field is checked"
    );
    assert!(
        loaded.manifest.accepted_unverified.is_empty(),
        "nothing is accepted unverified: {:?}",
        loaded.manifest.accepted_unverified
    );
}

#[test]
fn an_unknown_licence_id_is_accepted_unverified_not_refused() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "a.ttl", A_TTL)], &[]);
    rewrite_manifest(&pack, |manifest| {
        manifest["entries"][0]["license"]["id"] = json!("proprietary-local");
    });
    let loaded = load_ok(pack.dir(), &memory());
    assert!(!loaded.manifest.verified.contains(&"license".to_owned()));
    let caveat = loaded
        .manifest
        .accepted_unverified
        .iter()
        .find(|item| item.field == "license")
        .expect("the licence id is reported as a caveat");
    assert_eq!(caveat.entry, ONTOLOGY);
    assert!(
        caveat.reason.contains("proprietary-local"),
        "the caveat names the id: {caveat:?}"
    );
}

#[test]
fn an_unknown_role_is_accepted_unverified_not_refused() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "a.ttl", A_TTL)], &[]);
    rewrite_manifest(&pack, |manifest| {
        manifest["entries"][0]["role"] = json!("vendor-extension");
    });
    let loaded = load_ok(pack.dir(), &memory());
    assert!(!loaded.manifest.verified.contains(&"role".to_owned()));
    assert!(
        loaded
            .manifest
            .accepted_unverified
            .iter()
            .any(|item| item.field == "role" && item.reason.contains("vendor-extension")),
        "the unknown role is a caveat: {:?}",
        loaded.manifest.accepted_unverified
    );
}

#[test]
fn malformed_manifest_metadata_is_refused_with_nothing_committed() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "a.ttl", A_TTL)], &[]);
    rewrite_manifest(&pack, |manifest| {
        manifest["entries"][0]["license"]["url"] = json!("not-an-iri");
    });
    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::Manifest);
    assert!(
        error.to_string().contains("license url"),
        "the refusal names the field: {error}"
    );
    assert_nothing_committed(&store);

    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "a.ttl", A_TTL)], &[]);
    rewrite_manifest(&pack, |manifest| {
        manifest["entries"][0]["origin"] = json!(42);
    });
    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::Manifest);
    assert!(
        error.to_string().contains("origin"),
        "the refusal names the field: {error}"
    );
    assert_nothing_committed(&store);
}

#[test]
fn a_fact_in_a_shapes_payload_is_configuration_not_data() {
    // The shapes graph is not a data graph: a fact riding with the shapes does not become a
    // validated (or queryable) data fact. It stays in urn:graph:shapes, which no default read
    // exposes.
    let shapes =
        format!("{SHAPES_TTL}\n@prefix fx: <https://pack.example/ns#> .\nfx:gamma a fx:Thing .\n");
    let pack = build_pack(
        &[
            Entry::turtle(DEPENDENCY, "b.ttl", B_TTL),
            Entry::shapes(SHAPES, "shapes.ttl", &shapes),
        ],
        &[],
    );
    let store = memory();
    let loaded = load_ok(pack.dir(), &store);
    assert_eq!(
        loaded.validation,
        ontograph::discover::Validation::Validated,
        "the data entries validate; the shapes payload is configuration"
    );
    let shapes_graph = GraphName::NamedNode(NamedNode::new("urn:graph:shapes").unwrap());
    let gamma = NamedNode::new("https://pack.example/ns#gamma").unwrap();
    let quads = quads(&store);
    assert!(
        quads
            .iter()
            .any(|quad| quad.graph_name == shapes_graph && quad.subject == gamma.clone().into()),
        "the shapes payload is committed to urn:graph:shapes"
    );
    assert!(
        !quads
            .iter()
            .any(|quad| quad.graph_name == GraphName::DefaultGraph
                && quad.subject == gamma.clone().into()),
        "no shape-payload fact leaks into the data graph"
    );
}

#[test]
fn shapes_with_no_target_are_unvalidated() {
    let shapes = r#"@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix fx: <https://pack.example/ns#> .
fx:ThingShape a sh:NodeShape .
"#;
    let pack = build_pack(
        &[
            Entry::turtle(DEPENDENCY, "b.ttl", B_TTL),
            Entry::shapes(SHAPES, "shapes.ttl", shapes),
        ],
        &[],
    );
    let loaded = load_ok(pack.dir(), &memory());
    assert_eq!(
        loaded.validation,
        ontograph::discover::Validation::Unvalidated,
        "a bare shape triple is not a validation result"
    );
}

#[test]
fn shape_triples_in_a_non_shapes_entry_are_data_not_shapes() {
    let shapes_as_data = format!("{A_TTL}\n{SHAPES_TTL}");
    let pack = build_pack(
        &[
            Entry::turtle(ONTOLOGY, "a.ttl", &shapes_as_data),
            Entry::turtle(DEPENDENCY, "b.ttl", A_TTL),
        ],
        &[],
    );
    let loaded = load_ok(pack.dir(), &memory());
    assert_eq!(
        loaded.validation,
        ontograph::discover::Validation::Unvalidated,
        "without role: shapes, SHACL triples are ordinary data"
    );
}

#[test]
fn every_violation_is_named_in_the_refusal() {
    let data = r#"@prefix fx: <https://pack.example/ns#> .
fx:a a fx:Thing .
fx:b a fx:Thing .
fx:c a fx:Thing .
fx:d a fx:Thing .
"#;
    let pack = build_pack(
        &[
            Entry::turtle(DEPENDENCY, "data.ttl", data),
            Entry::shapes(SHAPES, "shapes.ttl", SHAPES_TTL),
        ],
        &[],
    );
    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::Violations);
    let message = error.to_string();
    assert!(
        message.contains("4 validation violation(s)"),
        "the refusal states the full count: {message}"
    );
    assert!(
        message.contains("https://pack.example/ns#d"),
        "a violation past the first three is named: {message}"
    );
    assert_nothing_committed(&store);
}

#[test]
fn a_warn_load_records_each_violation_on_the_pack_activity() {
    let pack = build_pack(
        &[
            Entry::turtle(ONTOLOGY, "a.ttl", A_TTL),
            Entry::shapes(SHAPES, "shapes.ttl", SHAPES_TTL),
        ],
        &[],
    );
    let store = memory();
    let loaded = load_pack_with_policy(
        pack.dir(),
        &store,
        ontograph::discover::ViolationPolicy::Warn,
    )
    .expect("a warn load commits the violating pack");
    assert_eq!(
        loaded.validation,
        ontograph::discover::Validation::Violations
    );
    let activity = format!("urn:activity:pack:{}", loaded.pack_digest);
    let provenance = GraphName::NamedNode(NamedNode::new("urn:graph:provenance").unwrap());
    let quads = quads(&store);
    assert!(
        quads.iter().any(|quad| {
            quad.graph_name == provenance
                && quad.predicate.as_str() == "urn:tg:violation"
                && quad.subject == NamedNode::new(&activity).unwrap().into()
        }),
        "the violation is attached to the pack activity"
    );
}
