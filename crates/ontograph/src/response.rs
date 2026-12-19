// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Response contract (service spec §3.3). Every tool result carries status, facts, citations,
//! path/explanation, ontology terms and completeness; partial results are always marked.

use serde::{Deserialize, Serialize, Serializer, ser::SerializeStruct};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    NoResults,
    NoPath,
    Refused,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExtractionTrust {
    Curated,
    MachineExtracted,
}

impl ExtractionTrust {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Curated => "curated",
            Self::MachineExtracted => "machine-extracted",
        }
    }
}

impl Default for ExtractionTrust {
    fn default() -> Self {
        Self::Curated
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Validity {
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Citation {
    pub graph: String,
    pub assertor: String,
    pub validity: Validity,
    /// The digest bound to the row's graph; `None` when a current per-quad assertion cites a
    /// graph that has no pack binding (ADR-0004's assertion-first order).
    #[serde(rename = "packDigest", default)]
    pub pack_digest: Option<String>,
    #[serde(rename = "extractionTrust", default)]
    pub extraction_trust: ExtractionTrust,
}

/// One returned fact, carrying its extraction trust.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub text: String,
    #[serde(rename = "extractionTrust")]
    pub extraction_trust: ExtractionTrust,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Completeness {
    pub returned: usize,
    pub offset: usize,
    pub total_matches: usize,
    pub remaining: usize,
    pub complete: bool,
    /// Minted state handle; set only when the result spans more than one page (§3.4).
    pub handle: Option<String>,
    /// Opaque continuation cursor, valid only together with `handle`.
    pub next_cursor: Option<String>,
    /// The whole, unpaged result's serialized size, so the client can verify receipt.
    pub full_result_bytes: Option<String>,
    /// Human-readable partial-result marker.
    pub note: Option<String>,
}

impl Completeness {
    /// True when anything was left out; a partial result is never presented as complete.
    pub fn is_partial(&self) -> bool {
        !self.complete
            || self.remaining > 0
            || self.returned.saturating_add(self.offset) < self.total_matches
    }
}

/// `complete` is rendered from the counts, so a lying flag cannot hide a truncated page. The
/// pagination fields are omitted when absent, so an unpaged result stays byte-identical.
impl Serialize for Completeness {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("Completeness", 9)?;
        state.serialize_field("returned", &self.returned)?;
        state.serialize_field("offset", &self.offset)?;
        state.serialize_field("total_matches", &self.total_matches)?;
        state.serialize_field("remaining", &self.remaining)?;
        state.serialize_field("complete", &!self.is_partial())?;
        if let Some(handle) = &self.handle {
            state.serialize_field("handle", handle)?;
        }
        if let Some(next_cursor) = &self.next_cursor {
            state.serialize_field("next_cursor", next_cursor)?;
        }
        if let Some(full_result_bytes) = &self.full_result_bytes {
            state.serialize_field("full_result_bytes", full_result_bytes)?;
        }
        if let Some(note) = &self.note {
            state.serialize_field("note", note)?;
        }
        state.end()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResponse {
    pub status: Status,
    pub facts: Vec<Fact>,
    pub citations: Vec<Citation>,
    pub path: Vec<String>,
    pub ontology_terms: Vec<String>,
    pub completeness: Completeness,
    /// #55: a pinned read reports the pin it resolved as `_meta["ontograph/as_of"]`; no other
    /// response carries `_meta`.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "_meta")]
    pub meta: Option<ResponseMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseMeta {
    #[serde(rename = "ontograph/as_of")]
    pub as_of: crate::asof::Pin,
}

/// Server-side page cap, in bytes (service spec §3.3/§3.4).
pub const PAGE_CAP_BYTES: usize = 32_768;
/// Bytes held back for the JSON-RPC envelope under any page cap (service spec §3.3).
pub const ENVELOPE_RESERVE_BYTES: usize = 4_096;
/// Lifetime of a server-minted pagination state handle, in seconds (service spec §3.4).
pub const STATE_HANDLE_TTL_SECONDS: u64 = 900;
