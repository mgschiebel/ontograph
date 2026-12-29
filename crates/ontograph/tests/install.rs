// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #64 red tests: the first-run install path (service spec §2.2, §3.5, §6.2; ADR-0002, ADR-0005).
//!
//! The shipped binary cannot load a pack today: `src/install.rs` only exposes `install_report()`
//! and `ontograph <store-dir> [--http addr]` has no install verb. These tests encode the ticket's
//! acceptance criteria as process-level behaviour, not as module calls.
//!
//! Command shapes these tests assume (the ticket pins only `install`; the rest is reported as
//! unpinned to the ticket owner):
//!
//! ```text
//! ontograph install <store-dir> <pack-dir>   # exit 0, one JSON install report on stdout
//! ontograph <store-dir>                      # stdio server, unchanged, serving the installed pack
//! ontograph rollback <store-dir>             # exit 0, previous snapshot live again
//! ```
//!
//! Report shape assumed to mirror the `server/discover` manifest: `pack {id, version, digest}`,
//! `counts {classes, properties, nodes, edges}`, `validation` (the string `unvalidated` for a pack
//! with no shapes), and `refusals` (the pack's declared refusal list). The tests accept that
//! object either at the top level or under a `manifest` key, because the wrapper is unpinned; the
//! field names and values are what the criteria name.
//!
//! AC3 vs AC4: the ticket says a *different digest for the same store is refused* (never in
//! place) and also that a *successful second install of a different pack* can be rolled back.
//! ADR-0002 settles the first narrowly: a different digest for the same graph is refused. These
//! tests therefore treat "same pack, changed manifest digest" as the refusal (same entry IRIs =
//! same graphs), and a genuinely different pack (different entry IRIs) as the installable second
//! snapshot. If the builder resolves it otherwise, the command shape is unpinned and this header
//! is the place that says so.
//!
//! `fixtures/test-pack` is the only shipped pack. A second pack is built here by copying the
//! fixture, rewording one `fx:satisfies` statement, recomputing the payload digest/size and giving
//! it new entry IRIs, so "the previous pack answers again" is observable in a fact, not in a
//! report field.
//!
//! Nothing here inspects the store internals or asserts human wording: every assertion is an exit
//! code, a report/JSON field, or a `tools/call` answer.

use ontograph::transport::StdioClient;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const MANIFEST_KEY: &str = "ontograph/manifest";
const FX: &str = "https://graph-rag.example/t37/pack#";
const SECOND_PACK_ID: &str = "ontograph-t64-second";

// ---------------------------------------------------------------------------
// Temp directories
// ---------------------------------------------------------------------------

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ontograph-t64-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("copy dir");
    for entry in fs::read_dir(from).expect("read source dir") {
        let entry = entry.expect("dir entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

/// Relative path and byte length for every file under `root`, sorted: proof the install input was
/// not mutated.
fn tree_listing(root: &Path) -> Vec<(String, u64)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if entry.file_type().expect("file type").is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("path under root")
                    .to_string_lossy()
                    .into_owned();
                out.push((relative, entry.metadata().expect("file metadata").len()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

// ---------------------------------------------------------------------------
// Process driver
// ---------------------------------------------------------------------------

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_ontograph")
}

/// Every invocation runs with stdin closed and no TTY: the command must never prompt.
fn run(args: Vec<OsString>) -> Output {
    Command::new(binary())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("ontograph runs")
}

fn install(store: &Path, pack: &Path) -> Output {
    run(vec![
        "install".into(),
        store.as_os_str().to_owned(),
        pack.as_os_str().to_owned(),
    ])
}

fn rollback(store: &Path) -> Output {
    run(vec!["rollback".into(), store.as_os_str().to_owned()])
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_success(output: &Output, what: &str) {
    assert!(
        output.status.success(),
        "{what} exited {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        stdout_text(output),
        stderr_text(output),
    );
}

/// The machine-readable install report: one JSON object on stdout.
fn install_report(output: &Output) -> Value {
    serde_json::from_str(stdout_text(output).trim()).unwrap_or_else(|error| {
        panic!(
            "install did not print one JSON report: {error}\nstdout: {}\nstderr: {}",
            stdout_text(output),
            stderr_text(output)
        )
    })
}

// ---------------------------------------------------------------------------
// Report helpers (field names are pinned by the criteria, the wrapper is not)
// ---------------------------------------------------------------------------

fn section<'a>(report: &'a Value, key: &str) -> &'a Value {
    report
        .get(key)
        .or_else(|| {
            report
                .get("manifest")
                .and_then(|manifest| manifest.get(key))
        })
        .unwrap_or_else(|| panic!("install report has no `{key}`: {report}"))
}

fn digest_hex(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_else(|| panic!("digest is not a string: {value}"))
        .trim_start_matches("sha256:")
        .to_owned()
}

fn manifest_digest(pack: &Path) -> String {
    sha256_hex(&fs::read(pack.join("manifest.json")).expect("pack manifest"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn counts_are_populated(counts: &Value) {
    for field in ["classes", "properties", "nodes", "edges"] {
        assert!(
            counts[field].as_u64().is_some_and(|value| value > 0),
            "`counts.{field}` must be a positive number: {counts}"
        );
    }
}

// ---------------------------------------------------------------------------
// Server driver
// ---------------------------------------------------------------------------

fn spawn_server(store: &Path) -> StdioClient {
    let mut command = Command::new(binary());
    command.arg(store);
    StdioClient::spawn(&mut command).expect("ontograph <store-dir> starts a stdio server")
}

fn discover_manifest(client: &mut StdioClient) -> Value {
    let discovered = client
        .discover()
        .unwrap_or_else(|error| panic!("server/discover over stdio: {error:?}"));
    discovered["_meta"][MANIFEST_KEY].clone()
}

fn query(client: &mut StdioClient, sparql: &str) -> Value {
    let reply = client
        .request(
            "tools/call",
            json!({"name": "query", "arguments": {"sparql": sparql}}),
        )
        .unwrap_or_else(|error| panic!("tools/call query: {error}"));
    tool_envelope(
        &reply
            .result
            .unwrap_or_else(|| panic!("query returned no result")),
    )
}

/// The §3.3 envelope, whether the server returns it directly, as `structuredContent`, or as the
/// serialized text block (the shapes the existing transport tests accept).
fn tool_envelope(result: &Value) -> Value {
    if result.get("status").is_some() {
        return result.clone();
    }
    if result["structuredContent"].get("status").is_some() {
        return result["structuredContent"].clone();
    }
    if let Some(blocks) = result["content"].as_array() {
        for block in blocks {
            if let Some(text) = block["text"].as_str()
                && let Ok(envelope) = serde_json::from_str::<Value>(text)
                && envelope.get("status").is_some()
            {
                return envelope;
            }
        }
    }
    panic!("tools/call result carries no §3.3 envelope: {result}");
}

fn fact_texts(envelope: &Value) -> String {
    envelope["facts"]
        .as_array()
        .map(|facts| {
            facts
                .iter()
                .filter_map(|fact| fact["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// `fx:story-1`'s one outgoing `fx:satisfies` edge; each pack words the object differently.
const SATISFIES_QUERY: &str = "PREFIX fx: <https://graph-rag.example/t37/pack#>\nSELECT ?o WHERE { fx:story-1 fx:satisfies ?o }";

fn assert_answers_with(client: &mut StdioClient, digest: &str, object_local: &str) {
    let envelope = query(client, SATISFIES_QUERY);
    assert_eq!(
        envelope["status"], "ok",
        "the installed pack answers over tools/call: {envelope}"
    );
    let facts = fact_texts(&envelope);
    assert!(
        facts.contains(object_local),
        "query answers from {object_local}: {facts}"
    );
    let citations = envelope["citations"]
        .as_array()
        .unwrap_or_else(|| panic!("query envelope has no citations: {envelope}"));
    assert!(
        citations
            .iter()
            .any(|citation| digest_hex(&citation["packDigest"]) == digest),
        "the answer cites the pack digest {digest}: {citations:?}"
    );
}

// ---------------------------------------------------------------------------
// Second pack: a distinct pack, not a changed digest of the first
// ---------------------------------------------------------------------------

fn second_pack(base: &Path) -> (PathBuf, String) {
    let dir = base.join("pack-second");
    copy_tree(&fixture_pack(), &dir);

    let facts_path = dir.join("payloads/facts.ttl");
    let facts = fs::read_to_string(&facts_path)
        .expect("fixture facts")
        .replace(
            "fx:satisfies fx:requirement-1",
            "fx:satisfies fx:requirement-2",
        );
    fs::write(&facts_path, &facts).expect("rewrite facts");

    let manifest_path = dir.join("manifest.json");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("fixture manifest"))
            .expect("manifest JSON");
    manifest["pack"] = json!(SECOND_PACK_ID);
    manifest["packVersion"] = json!("2");
    for entry in manifest["entries"]
        .as_array_mut()
        .expect("manifest entries")
    {
        let iri = entry["iri"]
            .as_str()
            .expect("entry IRI")
            .replace("t37", "t64-second");
        entry["iri"] = json!(iri);
        if entry["path"] == "payloads/facts.ttl" {
            entry["sha256"] = json!(sha256_hex(facts.as_bytes()));
            entry["size"] = json!(facts.len());
        }
    }
    let bytes = serde_json::to_vec_pretty(&manifest).expect("manifest bytes");
    fs::write(&manifest_path, &bytes).expect("write manifest");
    (dir, sha256_hex(&bytes))
}

/// A copy of the fixture with one `role: shapes` entry appended (#44).
fn pack_with_shapes(base: &Path, shapes: &str) -> PathBuf {
    let dir = base.join("pack-shapes");
    copy_tree(&fixture_pack(), &dir);
    fs::write(dir.join("payloads/shapes.ttl"), shapes).expect("shapes payload");
    let manifest_path = dir.join("manifest.json");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("fixture manifest"))
            .expect("manifest JSON");
    manifest["entries"]
        .as_array_mut()
        .expect("manifest entries")
        .push(json!({
            "iri": "https://graph-rag.example/t37/pack/shapes.ttl",
            "path": "payloads/shapes.ttl",
            "sha256": sha256_hex(shapes.as_bytes()),
            "size": shapes.len(),
            "origin": "test fixture authored for ontograph #44 (2026-12-15)",
            "license": {"id": "CC0-1.0", "url": "https://creativecommons.org/publicdomain/zero/1.0/"},
            "publisherVersion": "1",
            "mediaType": "text/turtle",
            "role": "shapes"
        }));
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).expect("manifest bytes"),
    )
    .expect("write manifest");
    dir
}

/// A copy of the fixture whose manifest says version 9: same entry IRIs, new digest.
fn same_pack_new_digest(base: &Path) -> (PathBuf, String) {
    let dir = base.join("pack-repacked");
    copy_tree(&fixture_pack(), &dir);
    let manifest_path = dir.join("manifest.json");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("fixture manifest"))
            .expect("manifest JSON");
    manifest["packVersion"] = json!("9");
    let bytes = serde_json::to_vec_pretty(&manifest).expect("manifest bytes");
    fs::write(&manifest_path, &bytes).expect("write manifest");
    (dir, sha256_hex(&bytes))
}

/// A copy whose payload no longer matches its pinned digest: install must fail before any commit.
fn corrupt_pack(base: &Path) -> PathBuf {
    let dir = base.join("pack-corrupt");
    copy_tree(&fixture_pack(), &dir);
    let facts_path = dir.join("payloads/facts.ttl");
    let mut facts = fs::read(&facts_path).expect("fixture facts");
    facts.extend_from_slice(b"\n# corrupted after pinning\n");
    fs::write(&facts_path, facts).expect("corrupt facts");
    dir
}

// ---------------------------------------------------------------------------
// AC1: install on a fresh directory reports the pack, counts, validation and refusals
// ---------------------------------------------------------------------------

#[test]
fn install_loads_the_fixture_pack_and_prints_a_machine_readable_report() {
    let temp = TempDir::new("install");
    let store = temp.path().join("store");
    let expected_digest = manifest_digest(&fixture_pack());
    let pack_before = tree_listing(&fixture_pack());

    let output = install(&store, &fixture_pack());
    assert_success(&output, "ontograph install");
    let report = install_report(&output);

    assert_eq!(
        tree_listing(&fixture_pack()),
        pack_before,
        "install keeps its state outside the install input (§6.2)"
    );

    let pack = section(&report, "pack");
    assert!(
        pack["id"].as_str().is_some_and(|id| !id.is_empty()),
        "the report names the pack id: {pack}"
    );
    assert!(
        pack["version"]
            .as_str()
            .is_some_and(|version| !version.is_empty()),
        "the report names the pack version: {pack}"
    );
    assert_eq!(
        digest_hex(&pack["digest"]),
        expected_digest,
        "the report names the digest of the manifest bytes that were loaded: {pack}"
    );

    let counts = section(&report, "counts");
    counts_are_populated(counts);

    assert_eq!(
        section(&report, "validation")
            .as_str()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("unvalidated"),
        "a pack with no shapes is disclosed as unvalidated (§4.4): {report}"
    );

    let refusals = section(&report, "refusals");
    assert!(
        refusals
            .as_array()
            .is_some_and(|refusals| !refusals.is_empty()),
        "the fixture's declared refusal is reported: {refusals}"
    );
    assert!(
        refusals.to_string().contains("schema.org"),
        "the refusal names the refused entry: {refusals}"
    );
}

#[test]
fn install_report_separates_verified_from_accepted_unverified_metadata() {
    let temp = TempDir::new("metadata");
    let store = temp.path().join("store");
    let output = install(&store, &fixture_pack());
    assert_success(&output, "ontograph install");
    let report = install_report(&output);

    let manifest = section(&report, "manifest");
    let verified: Vec<&str> = manifest["verified"]
        .as_array()
        .unwrap_or_else(|| panic!("manifest.verified is a list: {manifest}"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        verified,
        vec!["origin", "license", "publisherVersion", "role"],
        "the fixture's metadata is all checked: {manifest}"
    );
    assert_eq!(
        manifest["accepted_unverified"],
        json!([]),
        "nothing is accepted unverified: {manifest}"
    );
}

#[test]
fn install_report_keeps_an_unknown_licence_id_as_a_caveat() {
    let temp = TempDir::new("metadata-caveat");
    let store = temp.path().join("store");
    let pack = temp.path().join("pack");
    copy_tree(&fixture_pack(), &pack);
    let manifest_path = pack.join("manifest.json");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("fixture manifest"))
            .expect("manifest JSON");
    manifest["entries"][0]["license"]["id"] = json!("proprietary-local");
    fs::write(
        &manifest_path,
        serde_json::to_vec(&manifest).expect("bytes"),
    )
    .expect("rewrite");

    let output = install(&store, &pack);
    assert_success(&output, "ontograph install with an unknown licence id");
    let report = install_report(&output);
    let unverified = section(&report, "manifest")["accepted_unverified"]
        .as_array()
        .unwrap_or_else(|| panic!("accepted_unverified is a list: {report}"));
    assert!(
        unverified.iter().any(|item| item["field"] == "license"
            && item["entry"]
                .as_str()
                .is_some_and(|iri| iri.contains("ontology.ttl"))
            && item["reason"]
                .as_str()
                .is_some_and(|reason| reason.contains("proprietary-local"))),
        "the unknown licence id is a caveat naming the id: {unverified:?}"
    );
}

#[test]
fn a_shapes_install_reports_and_discovers_validated() {
    let temp = TempDir::new("validated");
    let store = temp.path().join("store");
    let pack = pack_with_shapes(
        temp.path(),
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix fx: <https://graph-rag.example/t37/pack#> .
        fx:StoryShape a sh:NodeShape ;
            sh:targetClass fx:Story ;
            sh:property [ sh:path fx:satisfies ; sh:minCount 1 ] .
        "#,
    );

    let output = install(&store, &pack);
    assert_success(&output, "ontograph install with shapes");
    let report = install_report(&output);
    assert_eq!(
        section(&report, "validation"),
        "validated",
        "shapes were supplied and the fixture satisfies them: {report}"
    );

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(
        manifest["validation"], "validated",
        "discover must carry the install-time validation result: {manifest}"
    );
}

#[test]
fn a_violating_install_is_refused_and_leaves_no_store() {
    let temp = TempDir::new("violations");
    let store = temp.path().join("store");
    let pack = pack_with_shapes(
        temp.path(),
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix fx: <https://graph-rag.example/t37/pack#> .
        fx:StoryShape a sh:NodeShape ;
            sh:targetClass fx:Story ;
            sh:property [ sh:path fx:verifies ; sh:minCount 1 ] .
        "#,
    );

    let output = install(&store, &pack);
    assert!(
        !output.status.success(),
        "a failing batch must not install: {}",
        stdout_text(&output)
    );
    assert!(
        stderr_text(&output).contains("validation violation"),
        "the refusal names the violations: {}",
        stderr_text(&output)
    );
    assert!(
        !store.exists(),
        "a refused install swaps nothing into place"
    );
}

// ---------------------------------------------------------------------------
// AC2: the installed store is queryable through the shipped stdio surface
// ---------------------------------------------------------------------------

#[test]
fn installed_store_answers_discover_and_query_over_stdio() {
    let temp = TempDir::new("query");
    let store = temp.path().join("store");
    let expected_digest = manifest_digest(&fixture_pack());

    let output = install(&store, &fixture_pack());
    assert_success(&output, "ontograph install");
    let report = install_report(&output);

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(
        digest_hex(&manifest["pack"]["digest"]),
        expected_digest,
        "discover reports the installed pack, not an unconfigured store: {manifest}"
    );
    assert_eq!(
        &manifest["counts"],
        section(&report, "counts"),
        "discover and the install report cannot disagree about the counts"
    );
    assert_eq!(
        manifest["validation"], "unvalidated",
        "discover discloses the same validation state as the report: {manifest}"
    );
    assert_eq!(
        &manifest["refusals"],
        section(&report, "refusals"),
        "discover lists the same refusal caveats as the install report: {manifest}"
    );
    assert!(
        manifest["refusals"]
            .as_array()
            .is_some_and(|refusals| !refusals.is_empty()),
        "the fixture's used refusal is disclosed by discover: {manifest}"
    );

    assert_answers_with(&mut client, &expected_digest, "requirement-1");
}

// ---------------------------------------------------------------------------
// AC3: idempotent reinstall of the same pack
// ---------------------------------------------------------------------------

#[test]
fn installing_the_same_pack_again_is_idempotent() {
    let temp = TempDir::new("idempotent");
    let store = temp.path().join("store");
    let expected_digest = manifest_digest(&fixture_pack());

    let first = install(&store, &fixture_pack());
    assert_success(&first, "first install");
    let first_report = install_report(&first);
    let first_counts = section(&first_report, "counts").clone();

    let second = install(&store, &fixture_pack());
    assert_success(&second, "reinstall of the same pack");
    let second_report = install_report(&second);
    assert_eq!(
        section(&second_report, "pack"),
        section(&first_report, "pack"),
        "the same digest binding is reported both times"
    );
    assert_eq!(
        section(&second_report, "counts"),
        &first_counts,
        "reinstall neither duplicates nor drops data"
    );

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(
        digest_hex(&manifest["pack"]["digest"]),
        expected_digest,
        "the store still carries the one binding: {manifest}"
    );
    assert_eq!(
        &manifest["counts"], &first_counts,
        "the stored graph shape is unchanged by the reinstall"
    );
    assert_answers_with(&mut client, &expected_digest, "requirement-1");
}

// ---------------------------------------------------------------------------
// AC3: a different digest for the same pack is refused, never applied in place
// ---------------------------------------------------------------------------

#[test]
fn a_different_digest_for_the_same_pack_is_refused_and_leaves_the_store_untouched() {
    let temp = TempDir::new("refusal");
    let store = temp.path().join("store");
    let original_digest = manifest_digest(&fixture_pack());

    let first = install(&store, &fixture_pack());
    assert_success(&first, "first install");
    let first_report = install_report(&first);

    let (repacked, repacked_digest) = same_pack_new_digest(temp.path());
    let refused = install(&store, &repacked);
    assert!(
        !refused.status.success(),
        "a different digest for the same store must be refused, not applied in place"
    );
    assert_ne!(
        refused.status.code(),
        Some(0),
        "a refusal is a non-zero exit: {:?}",
        refused.status.code()
    );
    assert!(
        !stderr_text(&refused).trim().is_empty(),
        "the refusal names its reason on stderr (stdout: {})",
        stdout_text(&refused)
    );

    // The failed attempt left the previous pack live: same binding, same counts, still answers.
    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(
        digest_hex(&manifest["pack"]["digest"]),
        original_digest,
        "the original digest is still bound after the refusal: {manifest}"
    );
    assert_ne!(
        digest_hex(&manifest["pack"]["digest"]),
        repacked_digest,
        "the refused digest is not live: {manifest}"
    );
    assert_eq!(
        &manifest["counts"],
        section(&first_report, "counts"),
        "the refusal did not change the graph"
    );
    assert_answers_with(&mut client, &original_digest, "requirement-1");
}

// ---------------------------------------------------------------------------
// AC4: rollback restores the previous snapshot after a second, different pack
// ---------------------------------------------------------------------------

#[test]
fn rollback_restores_the_previous_pack_after_a_second_install() {
    let temp = TempDir::new("rollback");
    let store = temp.path().join("store");
    let first_digest = manifest_digest(&fixture_pack());

    let first = install(&store, &fixture_pack());
    assert_success(&first, "first install");
    let first_counts = section(&install_report(&first), "counts").clone();

    let (second_dir, second_digest) = second_pack(temp.path());
    assert_ne!(
        first_digest, second_digest,
        "the second pack is a new digest"
    );
    let second = install(&store, &second_dir);
    assert_success(&second, "second install of a different pack");
    let second_report = install_report(&second);
    assert_eq!(
        digest_hex(&section(&second_report, "pack")["digest"]),
        second_digest,
        "the second install reports its own pack"
    );

    {
        let mut client = spawn_server(&store);
        let manifest = discover_manifest(&mut client);
        assert_eq!(
            digest_hex(&manifest["pack"]["digest"]),
            second_digest,
            "the second pack is live after its install: {manifest}"
        );
        assert_answers_with(&mut client, &second_digest, "requirement-2");
    }

    let rolled_back = rollback(&store);
    assert_success(&rolled_back, "ontograph rollback");

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(
        digest_hex(&manifest["pack"]["digest"]),
        first_digest,
        "rollback restores the previous snapshot's pack: {manifest}"
    );
    assert_eq!(
        &manifest["counts"], &first_counts,
        "rollback restores the previous snapshot's counts"
    );
    let facts = fact_texts(&query(&mut client, SATISFIES_QUERY));
    assert!(
        facts.contains("requirement-1"),
        "the previous pack answers again after rollback: {facts}"
    );
    assert!(
        !facts.contains("requirement-2"),
        "the second pack's answer is gone after rollback: {facts}"
    );
}

// ---------------------------------------------------------------------------
// AC5: non-interactive failure leaves no half-installed store
// ---------------------------------------------------------------------------

#[test]
fn failed_install_on_a_fresh_store_leaves_no_half_installed_store() {
    let temp = TempDir::new("fresh-failure");
    let store = temp.path().join("store");
    let corrupt = corrupt_pack(temp.path());

    let output = install(&store, &corrupt);
    assert!(
        !output.status.success(),
        "installing a pack whose payload no longer matches its pin must fail"
    );
    assert_ne!(
        output.status.code(),
        Some(0),
        "a failed install is a non-zero exit: {:?}",
        output.status.code()
    );
    assert!(
        stderr_text(&output).contains("facts.ttl"),
        "the failure names the payload that no longer matches its pin: {}",
        stderr_text(&output)
    );

    // The failed run may leave nothing openable, or an empty store; it must never be a store that
    // pretends the corrupt pack was installed.
    match try_discover(&store) {
        None => {}
        Some(manifest) => assert_eq!(
            manifest["counts"]["edges"], 0,
            "a failed install must not leave pack data behind: {manifest}"
        ),
    }
}

#[test]
fn failed_install_leaves_the_previous_store_intact() {
    let temp = TempDir::new("failure-intact");
    let store = temp.path().join("store");
    let original_digest = manifest_digest(&fixture_pack());

    let first = install(&store, &fixture_pack());
    assert_success(&first, "first install");
    let first_counts = section(&install_report(&first), "counts").clone();

    let corrupt = corrupt_pack(temp.path());
    let failed = install(&store, &corrupt);
    assert!(
        !failed.status.success(),
        "the corrupt install must fail against the live store"
    );
    assert!(
        !stderr_text(&failed).trim().is_empty(),
        "the failure names its reason on stderr"
    );

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(
        digest_hex(&manifest["pack"]["digest"]),
        original_digest,
        "the previous pack is unchanged by the failed install: {manifest}"
    );
    assert_eq!(
        &manifest["counts"], &first_counts,
        "the failed install did not touch the live graph"
    );
    assert_answers_with(&mut client, &original_digest, "requirement-1");
}

/// `None` when no server can be opened on the directory at all: that is also "no store".
fn try_discover(store: &Path) -> Option<Value> {
    let mut command = Command::new(binary());
    command.arg(store);
    let mut client = StdioClient::spawn(&mut command).ok()?;
    client
        .discover()
        .ok()
        .map(|discovered| discovered["_meta"][MANIFEST_KEY].clone())
}

#[test]
fn validation_is_not_read_from_a_sidecar_that_does_not_match_the_binding() {
    let temp = TempDir::new("stale-validation");
    let store = temp.path().join("store");
    let output = install(&store, &fixture_pack());
    assert_success(&output, "ontograph install");

    let record_path = store.join("pack.json");
    let mut record: Value =
        serde_json::from_slice(&fs::read(&record_path).expect("pack record")).expect("JSON");
    record["digest"] = json!("sha256:not-the-binding");
    record["validation"] = json!("validated");
    fs::write(
        &record_path,
        serde_json::to_vec_pretty(&record).expect("bytes"),
    )
    .expect("rewrite");

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(
        manifest["validation"], "unvalidated",
        "a sidecar for different bytes cannot claim this graph was validated: {manifest}"
    );

    let stale = temp.path().join("stale-store");
    fs::create_dir_all(&stale).expect("stale store");
    fs::write(
        stale.join("pack.json"),
        serde_json::to_vec(&json!({
            "id": "leftover",
            "version": "1",
            "digest": "sha256:leftover",
            "entries": [],
            "refusals": [],
            "validation": "validated"
        }))
        .expect("bytes"),
    )
    .expect("stale sidecar");
    let mut client = spawn_server(&stale);
    let manifest = discover_manifest(&mut client);
    assert_eq!(
        manifest["validation"], "unvalidated",
        "a sidecar with no binding behind it cannot claim validation: {manifest}"
    );
}

// ---------------------------------------------------------------------------
// #54: per-install violation policy, reported in discover.
// ---------------------------------------------------------------------------

fn install_with_policy(store: &Path, pack: &Path, policy: &str) -> Output {
    run(vec![
        "install".into(),
        store.as_os_str().to_owned(),
        pack.as_os_str().to_owned(),
        "--policy".into(),
        policy.into(),
    ])
}

fn violating_shapes() -> &'static str {
    r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix fx: <https://graph-rag.example/t37/pack#> .
        fx:StoryShape a sh:NodeShape ;
            sh:targetClass fx:Story ;
            sh:property [ sh:path fx:verifies ; sh:minCount 1 ] .
        "#
}

#[test]
fn a_warn_install_commits_and_reports_violations() {
    let temp = TempDir::new("policy-warn");
    let store = temp.path().join("store");
    let pack = pack_with_shapes(temp.path(), violating_shapes());

    let output = install_with_policy(&store, &pack, "warn");
    assert_success(&output, "ontograph install --policy warn");
    let report = install_report(&output);
    assert_eq!(section(&report, "validation"), "violations");

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(manifest["validation"], "violations");
    assert_eq!(manifest["policies"]["violation_policy"], "warn");
}

#[test]
fn a_quarantine_install_refuses_and_swaps_nothing() {
    let temp = TempDir::new("policy-quarantine");
    let store = temp.path().join("store");
    let pack = pack_with_shapes(temp.path(), violating_shapes());

    let output = install_with_policy(&store, &pack, "quarantine");
    assert!(
        !output.status.success(),
        "quarantine refuses the install: {}",
        stdout_text(&output)
    );
    assert!(
        stderr_text(&output).contains("validation violation"),
        "the refusal names the violations: {}",
        stderr_text(&output)
    );
    assert!(
        !store.exists(),
        "a refused install swaps nothing into place"
    );
}

#[test]
fn discover_reports_the_default_violation_policy() {
    let temp = TempDir::new("policy-default");
    let store = temp.path().join("store");
    let output = install(&store, &fixture_pack());
    assert_success(&output, "ontograph install");

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(manifest["policies"]["violation_policy"], "fail");
}

#[test]
fn an_idempotent_reinstall_cannot_change_the_policy() {
    let temp = TempDir::new("policy-change");
    let store = temp.path().join("store");
    let pack = pack_with_shapes(temp.path(), violating_shapes());
    let first = install_with_policy(&store, &pack, "warn");
    assert_success(&first, "ontograph install --policy warn");

    let second = install_with_policy(&store, &pack, "fail");
    assert!(
        !second.status.success(),
        "a stricter policy change on an existing install is refused"
    );
    assert!(
        stderr_text(&second).contains("policy change"),
        "the refusal names the policy change: {}",
        stderr_text(&second)
    );

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(manifest["policies"]["violation_policy"], "warn");
}

// ---------------------------------------------------------------------------
// #101 W1: writes are a per-install deployment choice, recorded in the sidecar and reported by
// discover. Enabling them does not relax the write-time gate, which is covered by
// tests/transform_tool.rs.
// ---------------------------------------------------------------------------

fn install_with_writes(store: &Path, pack: &Path, writes: &str) -> Output {
    run(vec![
        "install".into(),
        store.as_os_str().to_owned(),
        pack.as_os_str().to_owned(),
        "--writes".into(),
        writes.into(),
    ])
}

fn transform_with_no_arguments(client: &mut StdioClient) -> Value {
    let reply = client
        .request("tools/call", json!({"name": "transform", "arguments": {}}))
        .expect("tools/call answers");
    if let Some(error) = reply.error {
        return json!({"error": error.message});
    }
    reply.result.expect("a tools/call result")
}

#[test]
fn writes_are_disabled_by_default_and_enabled_by_the_install_flag() {
    let temp = TempDir::new("writes-policy");
    let store = temp.path().join("store");
    let pack = fixture_pack();

    assert_success(
        &run(vec![
            "install".into(),
            store.as_os_str().to_owned(),
            pack.as_os_str().to_owned(),
        ]),
        "ontograph install",
    );

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(manifest["policies"]["writes"], "disabled");
    assert_eq!(manifest["capabilities"]["transform"], false);
    let refused = transform_with_no_arguments(&mut client);
    assert_eq!(
        refused["status"], "refused",
        "a disabled installation refuses before parsing arguments: {refused}"
    );
    drop(client);

    // A matching reinstall applies the deployment choice; the data is untouched because the
    // loader sees the same binding and commits nothing.
    assert_success(
        &install_with_writes(&store, &pack, "enabled"),
        "ontograph install --writes enabled",
    );

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    assert_eq!(manifest["policies"]["writes"], "enabled");
    assert_eq!(manifest["capabilities"]["transform"], true);
    let reached = transform_with_no_arguments(&mut client);
    assert!(
        reached["error"].is_string(),
        "an enabled installation parses the arguments and faults on the missing actor: {reached}"
    );
    drop(client);

    // The choice is durable: a fresh server reads it from the sidecar.
    let mut client = spawn_server(&store);
    assert_eq!(
        discover_manifest(&mut client)["policies"]["writes"],
        "enabled"
    );
}

// ---------------------------------------------------------------------------
// #101 W8: install --graph adds a named graph to an existing store; bindings are per graph.
// ---------------------------------------------------------------------------

fn install_graph(store: &Path, pack: &Path, graph: &str) -> Output {
    run(vec![
        "install".into(),
        store.as_os_str().to_owned(),
        pack.as_os_str().to_owned(),
        "--graph".into(),
        graph.into(),
    ])
}

#[test]
fn install_graph_adds_a_named_graph_without_rebuilding_the_store() {
    let temp = TempDir::new("named-graph");
    let store = temp.path().join("store");
    let first_digest = manifest_digest(&fixture_pack());
    let (second_dir, second_digest) = second_pack(temp.path());

    assert_success(&install(&store, &fixture_pack()), "first install");
    let ctx = "https://example.org/ctx/schema";
    let added = install_graph(&store, &second_dir, ctx);
    assert_success(&added, "install --graph");
    assert_eq!(
        digest_hex(&section(&install_report(&added), "pack")["digest"]),
        second_digest,
        "the report names the graph's own pack"
    );

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    let installed = manifest["graphs"]["installed"]
        .as_array()
        .unwrap_or_else(|| panic!("installed graphs are listed: {manifest}"));
    let by_iri = |iri: &str| {
        installed
            .iter()
            .find(|entry| entry["iri"] == json!(iri))
            .unwrap_or_else(|| panic!("no installed entry for {iri}: {installed:?}"))
            .clone()
    };
    assert_eq!(
        digest_hex(&by_iri("urn:graph:default")["pack"]["digest"]),
        first_digest,
        "the default graph keeps its own binding"
    );
    assert_eq!(
        digest_hex(&by_iri(ctx)["pack"]["digest"]),
        second_digest,
        "the named graph carries its own digest"
    );
    assert_eq!(
        digest_hex(&manifest["pack"]["digest"]),
        first_digest,
        "the top-level pack stays the default graph's"
    );

    // The named graph answers in its attach set, and the default graph is untouched.
    let scoped = client
        .request(
            "tools/call",
            json!({"name": "query", "arguments": {
                "sparql": SATISFIES_QUERY,
                "graphs": [ctx],
            }}),
        )
        .expect("attach-scoped query");
    let scoped = scoped.result.expect("a result frame");
    let facts = fact_texts(&tool_envelope(&scoped));
    assert!(
        facts.contains("requirement-2"),
        "the named graph holds the second pack's facts: {facts}"
    );
    let default_facts = fact_texts(&query(&mut client, SATISFIES_QUERY));
    assert!(
        default_facts.contains("requirement-1") && !default_facts.contains("requirement-2"),
        "the default graph is not rebuilt by an additive install: {default_facts}"
    );

    // Same digest into the same graph is idempotent.
    let again = install_graph(&store, &second_dir, ctx);
    assert_success(&again, "idempotent named reinstall");

    // A different digest for a bound graph is refused and leaves the store untouched.
    let refused = install_graph(&store, &fixture_pack(), ctx);
    assert!(
        !refused.status.success(),
        "a different digest for a bound named graph is refused"
    );
    assert!(
        stderr_text(&refused).contains("refused rebind"),
        "the refusal names the rebind: {}",
        stderr_text(&refused)
    );

    // An invalid or service target is refused on the CLI.
    let bad = install_graph(&store, &fixture_pack(), "not an iri");
    assert!(!bad.status.success(), "a relative graph IRI is refused");
    let service = install_graph(&store, &fixture_pack(), "urn:graph:shapes");
    assert!(
        !service.status.success(),
        "a service graph target is refused"
    );
}

#[test]
fn rollback_restores_the_store_before_an_additive_install() {
    let temp = TempDir::new("named-rollback");
    let store = temp.path().join("store");
    let (second_dir, _) = second_pack(temp.path());
    assert_success(&install(&store, &fixture_pack()), "first install");
    let ctx = "https://example.org/ctx/schema";
    assert_success(&install_graph(&store, &second_dir, ctx), "additive install");

    assert_success(&rollback(&store), "rollback");

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    let installed: Vec<&str> = manifest["graphs"]["installed"]
        .as_array()
        .expect("installed list")
        .iter()
        .filter_map(|entry| entry["iri"].as_str())
        .collect();
    assert_eq!(
        installed,
        vec!["urn:graph:default"],
        "rollback restores the store before the additive install: {manifest}"
    );
    let scoped = client
        .request(
            "tools/call",
            json!({"name": "query", "arguments": {
                "sparql": SATISFIES_QUERY,
                "graphs": [ctx],
            }}),
        )
        .expect("attach-scoped query");
    let scoped = scoped.result.expect("a result frame");
    assert_eq!(
        tool_envelope(&scoped)["status"],
        "no_results",
        "the added graph is gone after rollback"
    );
}
