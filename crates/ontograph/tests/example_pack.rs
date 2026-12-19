// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! The documented minimal pack is a contract: it must install through the shipped binary, report
//! the digest of its own manifest bytes, and answer a strict-mode query over `tools/call`.
//!
//! No product code is exercised by direct module calls here: install and the server are the same
//! process-level surface a reader of `docs/examples/minimal-pack/README.md` uses.

use ontograph::transport::StdioClient;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const PACK_ID: &str = "graph-rag-minimal-pack";
const QUERY: &str = "PREFIX ex: <https://example.org/minimal-pack#> \
                     SELECT ?label WHERE { ex:alpha ex:hasLabel ?label }";

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ontograph-t81-example-{}-{n}",
            std::process::id()
        ));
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

fn example_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/minimal-pack")
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_ontograph")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn install(store: &Path, pack: &Path) -> Output {
    Command::new(binary())
        .arg("install")
        .arg(store)
        .arg(pack)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("ontograph install runs")
}

fn report(output: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(stdout.trim()).unwrap_or_else(|error| {
        panic!(
            "install must print one JSON report: {error}\nstdout: {stdout}\nstderr: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

/// The §3.3 envelope, whether the result carries it directly, as `structuredContent`, or as the
/// serialized text block the transport actually uses.
fn envelope(result: &Value) -> Value {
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

#[test]
fn the_documented_minimal_pack_installs_and_answers_a_strict_query() {
    let pack = example_pack();
    let manifest = fs::read(pack.join("manifest.json")).expect("example manifest");
    let expected_digest = format!("sha256:{}", sha256_hex(&manifest));

    let readme = fs::read_to_string(pack.join("README.md")).expect("example README");
    let documented_digests: Vec<&str> = readme
        .match_indices("sha256:")
        .filter_map(|(start, _)| {
            let rest = &readme[start + "sha256:".len()..];
            let end = rest
                .find(|c: char| !c.is_ascii_hexdigit())
                .unwrap_or(rest.len());
            (end > 0).then(|| &readme[start..start + "sha256:".len() + end])
        })
        .collect();
    assert!(
        !documented_digests.is_empty(),
        "the example README must print the manifest digest"
    );
    for digest in documented_digests {
        assert_eq!(
            digest,
            expected_digest.as_str(),
            "the digest printed in the example README must be the manifest's SHA-256"
        );
    }

    let temp = TempDir::new();
    let store = temp.path().join("store");
    let output = install(&store, &pack);
    assert!(
        output.status.success(),
        "the documented pack must install: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let report = report(&output);

    assert_eq!(
        report["pack"]["digest"], expected_digest,
        "the install report names the SHA-256 of the manifest bytes in the example: {report}"
    );
    assert_eq!(
        report["pack"]["id"].as_str(),
        Some(PACK_ID),
        "the report names the pack: {report}"
    );
    assert_eq!(
        report["validation"], "unvalidated",
        "the example carries no validation pass and must say so: {report}"
    );

    let mut command = Command::new(binary());
    command.arg(&store);
    let mut client = StdioClient::spawn(&mut command)
        .expect("the installed store starts a stdio server");
    let discovered = client
        .discover()
        .unwrap_or_else(|error| panic!("server/discover: {error:?}"));
    assert_eq!(
        discovered["_meta"]["ontograph/manifest"]["pack"]["digest"],
        expected_digest,
        "discover and the install report cannot disagree about the pack: {discovered}"
    );

    let reply = client
        .request(
            "tools/call",
            json!({"name": "query", "arguments": {"sparql": QUERY}}),
        )
        .unwrap_or_else(|error| panic!("tools/call query: {error}"));
    let answer = envelope(reply.result.as_ref().expect("query result"));
    assert_eq!(answer["status"], "ok", "the example answers in strict mode: {answer}");
    assert_eq!(
        answer["facts"],
        json!([{"text": "?label = \"alpha\"", "extractionTrust": "curated"}]),
        "the example's declared property returns the expected fact: {answer}"
    );
    assert!(
        answer["citations"]
            .as_array()
            .is_some_and(|citations| citations.iter().any(
                |citation| citation["packDigest"] == expected_digest
            )),
        "the answer cites the example pack digest: {answer}"
    );
}
