//! #41 red tests: the validated offline pack loader (service spec §2.2, §4.4).
//!
//! Contract under test: `graph_rag::pack::load_pack(dir, &store)` runs
//! manifest -> path safety -> size/SHA-256 verify of every payload before any
//! parse -> parse verified bytes -> resolve imports to entries or refusals ->
//! topological order with cycle detection -> one commit. No socket or DNS path
//! exists.
//!
//! Error classes are asserted by `PackErrorKind`, never by matching prose; the
//! prose is only checked where the spec names what the failure must say (the
//! IRI, the file, both digests).

mod support;

use graph_rag::pack::{LoadedPack, PackError, PackErrorKind, load_pack};
use graph_rag::store::{MemoryStore, Store};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use support::{Entry, build_pack, sha256_hex};

const NS: &str = "https://pack.example/ns#";
const ONTOLOGY: &str = "https://pack.example/a.ttl";
const DEPENDENCY: &str = "https://pack.example/b.ttl";
const OWL_IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";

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

fn load_ok(dir: &Path, store: &MemoryStore) -> LoadedPack {
    match load_pack(dir, store) {
        Ok(loaded) => loaded,
        Err(error) => panic!("pack should load: {error}"),
    }
}

fn load_err(dir: &Path, store: &MemoryStore) -> PackError {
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

fn quads(store: &MemoryStore) -> Vec<graph_rag::model::Quad> {
    store.snapshot().expect("snapshot").quads().expect("quads")
}

fn has_subject(store: &MemoryStore, subject: &str) -> bool {
    quads(store)
        .iter()
        .any(|quad| quad.subject.to_string() == subject)
}

fn has_import(store: &MemoryStore, source: &str, target: &str) -> bool {
    quads(store).iter().any(|quad| {
        quad.subject.to_string() == source
            && quad.predicate.as_str() == OWL_IMPORTS
            && quad.object.to_string() == target
    })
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
// AC: SERVICE and remote @context are refused by IRI.
//
// Neither can be seen inside Turtle, so the reference arrives as a non-Turtle
// pack entry; the entry IRI is the refused IRI. See the report's ambiguity note.
// ---------------------------------------------------------------------------

#[test]
fn sparql_service_entry_is_refused_by_iri() {
    let endpoint = "https://sparql.example/endpoint";
    let mut service = Entry::turtle(endpoint, "payloads/service.rq", "");
    service.media_type = "application/sparql-query";
    service.content = "SELECT * WHERE { SERVICE <https://sparql.example/endpoint> { ?s ?p ?o } }";
    let pack = build_pack(&[service], &[]);

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::RemoteReference, "{error}");
    assert!(
        error.to_string().contains(endpoint),
        "the refusal must name the IRI: {error}"
    );
    assert_nothing_committed(&store);
}

#[test]
fn remote_jsonld_context_entry_is_refused_by_iri() {
    let context = "https://schema.org/";
    let mut remote_context = Entry::turtle(context, "payloads/context.jsonld", "");
    remote_context.media_type = "application/ld+json";
    remote_context.content = r#"{"@context":"https://schema.org/"}"#;
    let pack = build_pack(&[remote_context], &[]);

    let store = memory();
    let error = load_err(pack.dir(), &store);
    assert_eq!(error.kind(), PackErrorKind::RemoteReference, "{error}");
    assert!(
        error.to_string().contains(context),
        "the refusal must name the IRI: {error}"
    );
    assert_nothing_committed(&store);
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
// AC: no socket or DNS call during load. The load runs in a fresh network
// namespace (`unshare -r -n`), so any network use would fail the load.
// ---------------------------------------------------------------------------

const CHILD_DIR: &str = "GRAPH_RAG_PACK_CHILD_DIR";

#[test]
fn offline_child_loads_pack_without_network() {
    let Ok(dir) = std::env::var(CHILD_DIR) else {
        // Only meaningful when re-executed by the test below.
        return;
    };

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
fn no_socket_or_dns_call_during_load_inside_a_network_namespace() {
    let pack = build_pack(&[Entry::turtle(ONTOLOGY, "payloads/a.ttl", A_TTL)], &[]);
    let exe = std::env::current_exe().expect("test binary path");
    let output = Command::new("unshare")
        .args(["-r", "-n", "--"])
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
                "the offline check needs `unshare -r -n` (util-linux): {error}; \
                 mask the resolver socket or run the suite in a network namespace"
            )
        })
        .expect("network namespace");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "offline load failed inside the network namespace:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("OFFLINE_CHILD_LOAD_OK"),
        "offline child did not report success:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}
