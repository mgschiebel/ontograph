// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Helpers for the pack-loader tests (#41): build throwaway packs with real
//! digests and sizes so the loader sees the same manifest shape as #29.
//!
//! Adversarial packs are built here, not added to `fixtures/test-pack`: that
//! fixture is the #37 contract and must stay a clean, loadable pack.

#![allow(dead_code)]

use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct Entry<'a> {
    pub iri: &'a str,
    pub path: &'a str,
    pub media_type: &'a str,
    pub content: &'a str,
    /// The manifest role: `shapes` entries validate, everything else is data (#44).
    pub role: &'a str,
}

impl<'a> Entry<'a> {
    /// A `text/turtle` entry: the only media type the #29 loader maps.
    pub fn turtle(iri: &'a str, path: &'a str, content: &'a str) -> Self {
        Self {
            iri,
            path,
            media_type: "text/turtle",
            content,
            role: "ontology",
        }
    }

    /// A `text/turtle` shapes entry: `load_pack` validates the other entries against it (#44).
    pub fn shapes(iri: &'a str, path: &'a str, content: &'a str) -> Self {
        Self {
            role: "shapes",
            ..Self::turtle(iri, path, content)
        }
    }
}

/// A pack directory that removes itself when dropped.
pub struct TempPack {
    /// Parent of `dir`, so a `../` escape fixture is cleaned up with the pack.
    base: PathBuf,
    dir: PathBuf,
}

impl TempPack {
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn payload(&self, path: &str) -> PathBuf {
        self.dir.join(path)
    }

    /// SHA-256 of the manifest bytes: the pack identity every ingested graph must carry.
    pub fn manifest_digest(&self) -> String {
        sha256_hex(&fs::read(self.payload("manifest.json")).expect("pack manifest"))
    }
}

impl Drop for TempPack {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn fresh_dir() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .subsec_nanos();
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("ontograph-pack-{}-{nanos}-{n}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp pack directory");
    dir
}

/// Writes `manifest.json` and every payload, with digests computed from the bytes.
pub fn build_pack(entries: &[Entry<'_>], refusals: &[(&str, &str)]) -> TempPack {
    let base = fresh_dir();
    let dir = base.join("pack");
    fs::create_dir_all(&dir).expect("pack directory");
    let pack = TempPack { base, dir };
    let mut manifest_entries = Vec::with_capacity(entries.len());
    for entry in entries {
        let full = pack.payload(entry.path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("payload directory");
        }
        let bytes = entry.content.as_bytes();
        fs::write(&full, bytes).expect("payload");
        manifest_entries.push(format!(
            concat!(
                "{{\"iri\":\"{}\",\"path\":\"{}\",\"sha256\":\"{}\",",
                "\"size\":{},\"origin\":\"test fixture (#41)\",",
                "\"license\":{{\"id\":\"CC0-1.0\"}},",
                "\"publisherVersion\":\"1\",\"mediaType\":\"{}\",\"role\":\"{}\"}}"
            ),
            entry.iri,
            entry.path,
            sha256_hex(bytes),
            bytes.len(),
            entry.media_type,
            entry.role,
        ));
    }
    let manifest_refusals = refusals
        .iter()
        .map(|(iri, reason)| format!("{{\"iri\":\"{iri}\",\"reason\":\"{reason}\"}}"))
        .collect::<Vec<_>>()
        .join(",");
    let manifest = format!(
        concat!(
            "{{\"pack\":\"ontograph-test\",\"packVersion\":\"1\",",
            "\"created\":\"2026-12-12T00:00:00Z\",",
            "\"entries\":[{}],\"refusals\":[{}]}}"
        ),
        manifest_entries.join(","),
        manifest_refusals,
    );
    fs::write(pack.dir.join("manifest.json"), manifest).expect("manifest");
    pack
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}
