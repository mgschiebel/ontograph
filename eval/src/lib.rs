// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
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
use std::time::Instant;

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
    let bytes = std::fs::read(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let fixture: Fixture = serde_json::from_slice(&bytes)
        .map_err(|error| format!("{} is not a valid evaluation fixture: {error}", path.display()))?;
    validate_fixture(&fixture)
        .map_err(|error| format!("{} is invalid: {error}", path.display()))?;
    Ok(fixture)
}

/// Reads and replays the scripted calls against the server seam, then scores
/// every question. Call counts and latency are measured here; only the
/// scorecard is deterministic.
pub fn evaluate(server: &mut dyn McpServer, fixture: &Fixture) -> Result<Report, McpError> {
    server.discover()?;

    let mut results = Vec::with_capacity(fixture.questions.len());
    let mut latencies = Vec::new();
    let mut total_calls = 0;

    for question in &fixture.questions {
        let mut evidence = Vec::new();
        let mut failures = Vec::new();
        let mut calls = 0;

        for scripted in &question.calls {
            calls += 1;
            let started = Instant::now();
            let outcome = server.call_tool(&scripted.tool, &scripted.arguments);
            latencies.push(started.elapsed().as_secs_f64() * 1_000.0);
            match outcome {
                Ok(response) => evidence.push(response),
                Err(error) => failures.push(Failure {
                    kind: FailureKind::CallError,
                    reason: format!(
                        "{} call failed on the gold path: {} (code {})",
                        scripted.tool, error.message, error.code
                    ),
                }),
            }
        }

        total_calls += calls;
        let tiers = question.job.call_tiers();
        let tier = if calls <= tiers[0] {
            Tier::T1
        } else if calls <= tiers[1] {
            Tier::T2
        } else if calls <= tiers[2] {
            Tier::T3
        } else {
            Tier::BeyondT3
        };
        if tier == Tier::BeyondT3 {
            failures.push(Failure {
                kind: FailureKind::T3CallBudget,
                reason: format!(
                    "{calls} calls exceed the {} T3 budget of {}",
                    job_name(question.job),
                    tiers[2]
                ),
            });
        }

        let triples: Vec<Triple> = evidence.iter().flat_map(extract_triples).collect();
        let cited_triples: Vec<Triple> = evidence
            .iter()
            .filter(|response| has_well_formed_citation(response))
            .flat_map(extract_triples)
            .collect();

        for node in &question.gold.answer_nodes {
            if !triples
                .iter()
                .any(|triple| &triple.subject == node || &triple.object == node)
            {
                failures.push(Failure {
                    kind: FailureKind::MissingAnswer,
                    reason: format!("gold answer node {node} was not returned"),
                });
            }
        }

        for gold in &question.gold.triples {
            if cited_triples.contains(gold) {
                continue;
            }
            let reason = if triples.contains(gold) {
                format!(
                    "gold path triple {} {} {} was returned without a well-formed citation",
                    gold.subject, gold.predicate, gold.object
                )
            } else {
                format!(
                    "gold path triple {} {} {} was not returned",
                    gold.subject, gold.predicate, gold.object
                )
            };
            failures.push(Failure {
                kind: FailureKind::MissingCitation,
                reason,
            });
        }

        results.push(QuestionResult {
            id: question.id.clone(),
            job: question.job,
            strict: failures.is_empty(),
            failures,
            calls,
            tier,
            baseline_strict: question.baseline.strict,
        });
    }

    let total = results.len();
    let passed = results.iter().filter(|result| result.strict).count();
    let scorecard = Scorecard {
        fixture_version: fixture.fixture_version.clone(),
        aggregate: Aggregate {
            total,
            passed,
            strict_accuracy: if total == 0 {
                0.0
            } else {
                passed as f64 / total as f64
            },
            t3_budget_failures: results
                .iter()
                .filter(|result| {
                    result
                        .failures
                        .iter()
                        .any(|failure| failure.kind == FailureKind::T3CallBudget)
                })
                .count(),
            call_errors: results
                .iter()
                .filter(|result| {
                    result
                        .failures
                        .iter()
                        .any(|failure| failure.kind == FailureKind::CallError)
                })
                .count(),
        },
        discordant_wins: results
            .iter()
            .filter(|result| result.strict && !result.baseline_strict)
            .map(|result| Discordant {
                question: result.id.clone(),
                candidate_strict: result.strict,
                baseline_strict: result.baseline_strict,
            })
            .collect(),
        discordant_losses: results
            .iter()
            .filter(|result| !result.strict && result.baseline_strict)
            .map(|result| Discordant {
                question: result.id.clone(),
                candidate_strict: result.strict,
                baseline_strict: result.baseline_strict,
            })
            .collect(),
        questions: results,
    };

    let mut sorted = latencies.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let diagnostics = Diagnostics {
        calls: total_calls,
        latency_ms: latencies,
        p50_ms: percentile(&sorted, 0.50),
        p95_ms: percentile(&sorted, 0.95),
    };

    Ok(Report {
        scorecard,
        diagnostics,
    })
}

fn job_name(job: JobClass) -> &'static str {
    match job {
        JobClass::Lookup => "lookup",
        JobClass::MultiHop => "multi-hop",
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted[rank - 1]
}

fn extract_triples(response: &Value) -> Vec<Triple> {
    let mut triples = Vec::new();
    for key in ["rows", "path"] {
        let Some(entries) = response.get(key).and_then(Value::as_array) else {
            continue;
        };
        for entry in entries {
            let (Some(subject), Some(predicate), Some(object)) = (
                entry.get("subject").and_then(Value::as_str),
                entry.get("predicate").and_then(Value::as_str),
                entry.get("object").and_then(Value::as_str),
            ) else {
                continue;
            };
            triples.push(Triple {
                subject: subject.to_owned(),
                predicate: predicate.to_owned(),
                object: object.to_owned(),
            });
        }
    }
    triples
}

/// §3.3: a citation is well-formed only with graph, assertor, validity and pack
/// digest; anything less is not a citation.
fn has_well_formed_citation(response: &Value) -> bool {
    response
        .get("citations")
        .and_then(Value::as_array)
        .is_some_and(|citations| citations.iter().any(is_well_formed_citation))
}

fn is_well_formed_citation(citation: &Value) -> bool {
    let Some(citation) = citation.as_object() else {
        return false;
    };
    let non_empty = |key: &str| {
        citation
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty())
    };
    if !(non_empty("graph") && non_empty("assertor") && non_empty("packDigest")) {
        return false;
    }
    let Some(validity) = citation.get("validity").and_then(Value::as_object) else {
        return false;
    };
    validity
        .get("from")
        .and_then(Value::as_str)
        .is_some_and(|value| !value.is_empty())
        && validity
            .get("to")
            .is_some_and(|value| value.is_null() || value.as_str().is_some_and(|s| !s.is_empty()))
}

fn is_iri(value: &str) -> bool {
    value.starts_with("urn:") || value.contains("://")
}

fn validate_fixture(fixture: &Fixture) -> Result<(), String> {
    if fixture.fixture.is_empty() {
        return Err("the fixture must name itself".into());
    }
    if fixture.fixture_version.is_empty() {
        return Err("the fixture must carry a version".into());
    }
    if !is_utc_timestamp(&fixture.created) {
        return Err(format!("created {:?} is not a UTC timestamp", fixture.created));
    }
    if fixture.pack.id.is_empty() || fixture.pack.version.is_empty() {
        return Err("the fixture must pin the pack id and version".into());
    }
    if fixture.graph.version.is_empty() {
        return Err("the fixture must pin the graph version".into());
    }
    if fixture.graph.sha256.len() != 64
        || !fixture.graph.sha256.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(format!("graph sha256 {:?} is not a digest", fixture.graph.sha256));
    }
    if fixture.questions.is_empty() {
        return Err("the fixture must carry at least one question".into());
    }

    let mut ids = std::collections::HashSet::new();
    for question in &fixture.questions {
        if !ids.insert(&question.id) {
            return Err(format!("duplicate question id {}", question.id));
        }
        if question.question.is_empty() {
            return Err(format!("{}: the question text is required", question.id));
        }
        if question.calls.is_empty() {
            return Err(format!("{}: at least one scripted call is required", question.id));
        }
        for call in &question.calls {
            if call.tool.is_empty() {
                return Err(format!("{}: every scripted call names its tool", question.id));
            }
            if !call.arguments.is_object() {
                return Err(format!("{}: scripted arguments must be a JSON object", question.id));
            }
            if call.response.is_some() == call.error.is_some() {
                return Err(format!(
                    "{}: every scripted call needs exactly one of response/error",
                    question.id
                ));
            }
            if let Some(response) = &call.response {
                if response.get("status").and_then(Value::as_str).is_none() {
                    return Err(format!("{}: a scripted response needs a status", question.id));
                }
                if !response.get("rows").is_some_and(Value::is_array)
                    || !response.get("citations").is_some_and(Value::is_array)
                {
                    return Err(format!(
                        "{}: a scripted response needs rows and citations arrays",
                        question.id
                    ));
                }
            }
        }
        if question.gold.answer_nodes.is_empty() {
            return Err(format!("{}: the gold answer needs at least one node", question.id));
        }
        for node in &question.gold.answer_nodes {
            if !is_iri(node) {
                return Err(format!("{}: {node:?} is not an absolute IRI", question.id));
            }
        }
        if question.gold.triples.is_empty() {
            return Err(format!("{}: the gold path needs at least one triple", question.id));
        }
        for triple in &question.gold.triples {
            if !is_iri(&triple.subject) || !is_iri(&triple.predicate) || !is_iri(&triple.object) {
                return Err(format!("{}: gold triple is not made of absolute IRIs", question.id));
            }
        }
    }
    Ok(())
}

fn is_utc_timestamp(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 20
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'Z'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7 | 10 | 13 | 16 | 19) || byte.is_ascii_digit())
}
