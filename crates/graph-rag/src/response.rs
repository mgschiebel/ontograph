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
    #[serde(rename = "packDigest")]
    pub pack_digest: String,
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
}

impl Completeness {
    /// True when anything was left out; a partial result is never presented as complete.
    pub fn is_partial(&self) -> bool {
        !self.complete
            || self.remaining > 0
            || self.returned.saturating_add(self.offset) < self.total_matches
    }
}

/// `complete` is rendered from the counts, so a lying flag cannot hide a truncated page.
impl Serialize for Completeness {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("Completeness", 5)?;
        state.serialize_field("returned", &self.returned)?;
        state.serialize_field("offset", &self.offset)?;
        state.serialize_field("total_matches", &self.total_matches)?;
        state.serialize_field("remaining", &self.remaining)?;
        state.serialize_field("complete", &!self.is_partial())?;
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
}

/// Server-side page cap, in bytes (service spec §3.3/§3.4).
pub const PAGE_CAP_BYTES: usize = 32_768;
/// Bytes held back for the JSON-RPC envelope under any page cap (service spec §3.3).
pub const ENVELOPE_RESERVE_BYTES: usize = 4_096;
/// Lifetime of a server-minted pagination state handle, in seconds (service spec §3.4).
pub const STATE_HANDLE_TTL_SECONDS: u64 = 900;
