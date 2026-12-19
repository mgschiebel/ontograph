// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Contract for the #37 test pack: a digest-pinned pack manifest plus a
//! synthetic graph, loadable into an in-memory store without the production
//! loader and without a network.
//!
//! The `fx:` terms below are fixture-domain vocabulary. They are NOT the
//! service vocabulary: the service namespace and the approval/validity/
//! extraction-trust shapes are open in #32, and assertion identity is open in
//! #35. The fixture records the seeded cases as plain entities so those
//! decisions are not pre-empted.

use oxigraph::io::{RdfFormat, RdfParser};
use oxigraph::store::Store;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const FX_NS: &str = "https://graph-rag.example/t37#";
pub const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

pub const FX_CASE: &str = "https://graph-rag.example/t37#Case";
pub const FX_CASE_KIND: &str = "https://graph-rag.example/t37#caseKind";
pub const FX_NODE_PREFIX: &str = "https://graph-rag.example/t37#node";
pub const FX_SUBJECT: &str = "https://graph-rag.example/t37#subject";
pub const FX_PREDICATE: &str = "https://graph-rag.example/t37#predicate";
pub const FX_OBJECT: &str = "https://graph-rag.example/t37#object";
pub const FX_ASSERTED_AT: &str = "https://graph-rag.example/t37#assertedAt";
pub const FX_VALID_TO: &str = "https://graph-rag.example/t37#validTo";
pub const FX_RETRACTED_AT: &str = "https://graph-rag.example/t37#retractedAt";
pub const FX_ASSERTED_BY: &str = "https://graph-rag.example/t37#assertedBy";
pub const FX_EXTRACTED_FROM: &str = "https://graph-rag.example/t37#extractedFrom";
pub const FX_EXTRACTED_BY: &str = "https://graph-rag.example/t37#extractedBy";
pub const FX_EXECUTED: &str = "https://graph-rag.example/t37#executed";
pub const FX_RESULT: &str = "https://graph-rag.example/t37#result";
pub const FX_VERIFIES: &str = "https://graph-rag.example/t37#verifies";
pub const FX_SATISFIES: &str = "https://graph-rag.example/t37#satisfies";

pub const CASE_THREE_HOP_PATH: &str = "three-hop-path";
pub const CASE_STALE_EDGE: &str = "stale-edge";
pub const CASE_RETRACTED_EDGE: &str = "retracted-edge";
pub const CASE_CURATED_FACT: &str = "curated-fact";
pub const CASE_MACHINE_EXTRACTED_FACT: &str = "machine-extracted-fact";
pub const CASE_EXECUTABLE_NOT_REQUIREMENT_BEARING: &str = "executable-not-requirement-bearing";

/// `<repo>/fixtures`; the crate lives at `<repo>/testpack`.
pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("testpack crate must live inside the repository")
        .join("fixtures")
}

pub fn pack_dir() -> PathBuf {
    fixture_dir().join("test-pack")
}

pub fn graph_path() -> PathBuf {
    fixture_dir().join("synthetic-graph").join("synthetic.ttl")
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub pack: String,
    pub pack_version: String,
    pub created: String,
    pub entries: Vec<Entry>,
    pub refusals: Vec<Refusal>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub iri: String,
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub origin: String,
    pub license: License,
    pub publisher_version: String,
    pub media_type: String,
    pub role: String,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct License {
    pub id: String,
    pub url: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Refusal {
    pub iri: String,
    pub reason: String,
}

pub struct LoadedPack {
    pub store: Store,
    pub manifest: Manifest,
    /// SHA-256 of the manifest bytes: the fixture's change record.
    pub pack_digest: String,
}

/// Reads and deserialises the manifest against the #29 loader schema.
pub fn read_manifest(dir: &Path) -> Result<(Manifest, String), String> {
    let bytes = fs::read(dir.join("manifest.json")).map_err(|e| {
        format!(
            "missing pack manifest {}: {e}",
            dir.join("manifest.json").display()
        )
    })?;
    let digest = sha256_hex(&bytes);
    let manifest = serde_json::from_slice::<Manifest>(&bytes)
        .map_err(|e| format!("manifest does not match the #29 loader schema: {e}"))?;
    Ok((manifest, digest))
}

/// Verifies every payload (path safety, size, SHA-256) before parsing any of
/// them, then parses the verified bytes into an in-memory store.
pub fn load_pack(dir: &Path) -> Result<LoadedPack, String> {
    let (manifest, pack_digest) = read_manifest(dir)?;
    let root = dir
        .canonicalize()
        .map_err(|e| format!("pack directory {}: {e}", dir.display()))?;

    let mut verified = Vec::with_capacity(manifest.entries.len());
    for entry in &manifest.entries {
        let relative = Path::new(&entry.path);
        if relative.is_absolute()
            || relative.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(format!(
                "entry {} has an unsafe path {:?}",
                entry.iri, entry.path
            ));
        }
        let full = root.join(relative);
        let canonical = full
            .canonicalize()
            .map_err(|e| format!("entry {} ({}): {e}", entry.iri, full.display()))?;
        if !canonical.starts_with(&root) {
            return Err(format!(
                "entry {} escapes the pack directory: {:?}",
                entry.iri, entry.path
            ));
        }
        let bytes = fs::read(&canonical)
            .map_err(|e| format!("entry {} ({}): {e}", entry.iri, canonical.display()))?;
        if bytes.len() as u64 != entry.size {
            return Err(format!(
                "entry {} size mismatch: manifest says {} bytes, file has {}",
                entry.iri,
                entry.size,
                bytes.len()
            ));
        }
        let actual = sha256_hex(&bytes);
        if actual != entry.sha256.to_ascii_lowercase() {
            return Err(format!(
                "entry {} digest mismatch: manifest says {}, file has {actual}",
                entry.iri, entry.sha256
            ));
        }
        verified.push((entry, bytes));
    }

    let store = Store::new().map_err(|e| format!("in-memory store: {e}"))?;
    for (entry, bytes) in verified {
        if entry.media_type != "text/turtle" {
            return Err(format!(
                "entry {} has mediaType {:?}; this test pack supports text/turtle",
                entry.iri, entry.media_type
            ));
        }
        let parser = RdfParser::from_format(RdfFormat::Turtle)
            .with_base_iri(&entry.iri)
            .map_err(|e| format!("entry {} base IRI: {e}", entry.iri))?;
        store
            .load_from_reader(parser, bytes.as_slice())
            .map_err(|e| format!("entry {} does not parse as Turtle: {e}", entry.iri))?;
    }

    Ok(LoadedPack {
        store,
        manifest,
        pack_digest,
    })
}

/// Loads the synthetic graph into an existing in-memory store.
pub fn load_graph_into(store: &Store, path: &Path) -> Result<(), String> {
    let bytes =
        fs::read(path).map_err(|e| format!("missing synthetic graph {}: {e}", path.display()))?;
    store
        .load_from_reader(RdfParser::from_format(RdfFormat::Turtle), bytes.as_slice())
        .map_err(|e| {
            format!(
                "synthetic graph {} does not parse as Turtle: {e}",
                path.display()
            )
        })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
