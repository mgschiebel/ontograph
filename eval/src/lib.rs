//! Contract for the #45 deterministic evaluation harness.
//!
//! The harness is a scripted MCP client: it sends `server/discover` once, then
//! replays the calls the versioned fixture scripts for each question, and scores
//! every returned envelope against mechanical gold paths and citations (#9,
//! #14, #15, spec §5.1–5.3).
//!
//! `McpServer` is the client/server seam. The real stdio protocol client (#39)
//! and the fixture-backed fake server in `tests/support` both implement it, so
//! the harness never depends on the production server or its pack loader.
//!
//! The function bodies below are the builder's work; these declarations pin the
//! seam, the fixture format and the report shape the tests require.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The only MCP spec version this client accepts (#15).
pub const MCP_VERSION: &str = "2026-07-28";

/// The question classes the call budget is defined for (spec §1.4, #2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum JobClass {
    Lookup,
    MultiHop,
}

impl JobClass {
    /// The #2 call budget: `[T1, T2, T3]`, excluding `server/discover`.
    /// Beyond T3 is an interaction failure even if the answer is citable.
    pub fn call_tiers(self) -> [usize; 3] {
        match self {
            JobClass::Lookup => [2, 4, 6],
            JobClass::MultiHop => [5, 8, 12],
        }
    }
}

/// The highest tier a question reached; `BeyondT3` is a failure (spec §1.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tier {
    T1,
    T2,
    T3,
    BeyondT3,
}

/// Why a question failed strict scoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailureKind {
    /// More tool calls than the job class's T3 budget on a gold path.
    T3CallBudget,
    /// A transport/protocol failure while following a gold path.
    CallError,
    /// A gold answer node was not returned by any row or path endpoint.
    MissingAnswer,
    /// A gold path triple was not returned by any row or path entry, or no
    /// citation carried all of graph, assertor, validity and packDigest.
    MissingCitation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub kind: FailureKind,
    pub reason: String,
}

/// A transport/protocol failure from the server seam, not a tool `status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpError {
    pub code: i64,
    pub message: String,
}

/// A triple as returned in `rows` or `path` and as written in the gold path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Triple {
    pub subject: String,
    pub predicate: String,
    pub object: String,
}
/// One scripted call: what the client sends, and what the fake test server
/// replays. The real test server ignores `response`/`error` and answers live.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptedCall {
    pub tool: String,
    pub arguments: Value,
    #[serde(default)]
    pub response: Option<Value>,
    #[serde(default)]
    pub error: Option<McpError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gold {
    pub answer_nodes: Vec<String>,
    pub triples: Vec<Triple>,
}

/// The #9 baseline outcome recorded with the question, so paired discordance is
/// deterministic and the report can publish wins one by one (#14, #19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    pub strict: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub job: JobClass,
    pub question: String,
    pub calls: Vec<ScriptedCall>,
    pub gold: Gold,
    pub baseline: Baseline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackPin {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphPin {
    pub version: String,
    pub sha256: String,
}

/// The versioned evaluation fixture (`fixtures/eval/smoke.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fixture {
    pub fixture: String,
    pub fixture_version: String,
    pub created: String,
    pub pack: PackPin,
    pub graph: GraphPin,
    pub questions: Vec<Question>,
}

/// The client/server seam. `server/discover` is mandatory and first (#5, #15);
/// `call_tool` is one tool invocation returning the §3.3 envelope as JSON.
pub trait McpServer {
    fn discover(&mut self) -> Result<Value, McpError>;
    fn call_tool(&mut self, tool: &str, arguments: &Value) -> Result<Value, McpError>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionResult {
    pub id: String,
    pub job: JobClass,
    pub strict: bool,
    pub failures: Vec<Failure>,
    pub calls: usize,
    pub tier: Tier,
    pub baseline_strict: bool,
}

/// Deterministic part of the report: identical across repeated runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scorecard {
    pub fixture_version: String,
    pub questions: Vec<QuestionResult>,
    pub aggregate: Aggregate,
    pub discordant_wins: Vec<Discordant>,
    pub discordant_losses: Vec<Discordant>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Aggregate {
    pub total: usize,
    pub passed: usize,
    pub strict_accuracy: f64,
    pub t3_budget_failures: usize,
    pub call_errors: usize,
}

/// One paired outcome the report must publish individually, not only as a mean.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discordant {
    pub question: String,
    pub candidate_strict: bool,
    pub baseline_strict: bool,
}

/// Call counts and latency: measured here, reported, but not part of the
/// deterministic scorecard (wall-clock values differ between runs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Diagnostics {
    pub calls: usize,
    pub latency_ms: Vec<f64>,
    pub p50_ms: f64,
    pub p95_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub scorecard: Scorecard,
    pub diagnostics: Diagnostics,
}

/// `<repo>/fixtures/eval`; the crate lives at `<repo>/eval`.
pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("eval crate must live inside the repository")
        .join("fixtures")
        .join("eval")
}

/// Reads and validates the versioned fixture file.
pub fn load_fixture(path: &Path) -> Result<Fixture, String> {
    let _ = path;
    unimplemented!("#45: load and validate the versioned evaluation fixture")
}

/// Replays the fixture against the server seam and scores it.
///
/// Strict per question: every gold answer node is returned, every gold path
/// triple is returned in a row or path entry, and a well-formed citation is
/// present. A call error or a call count beyond the job's T3 budget fails the
/// question; both stay in the denominator and are never demoted to diagnostics.
pub fn evaluate(server: &mut dyn McpServer, fixture: &Fixture) -> Result<Report, McpError> {
    let _ = (server, fixture);
    unimplemented!("#45: scripted MCP client and gold-path/citation scorer")
}
