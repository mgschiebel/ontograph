// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Fixture-backed fake MCP server and inline fixture builders for the #45 tests.

#![allow(dead_code)]

use eval_harness::{Fixture, MCP_VERSION, McpError, McpServer, ScriptedCall};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

// Gold facts from the #37 test pack: story-1 satisfies requirement-1.
pub const PACK: &str = "https://graph-rag.example/t37/pack";
pub const STORY_1: &str = "https://graph-rag.example/t37/pack#story-1";
pub const TEST_1: &str = "https://graph-rag.example/t37/pack#test-1";
pub const REQ_1: &str = "https://graph-rag.example/t37/pack#requirement-1";
pub const SATISFIES: &str = "https://graph-rag.example/t37/pack#satisfies";
pub const VERIFIES: &str = "https://graph-rag.example/t37/pack#verifies";
pub const ACTOR: &str = "https://graph-rag.example/t37#actor-owner";
pub const PACK_DIGEST: &str =
    "sha256:5092cce49353c82414be296547c342cd1d2e7bf9dabb7c6e0ecb65c07f249a31";

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn triple(subject: &str, predicate: &str, object: &str) -> Value {
    json!({ "subject": subject, "predicate": predicate, "object": object })
}

pub fn citation() -> Value {
    json!({
        "graph": PACK,
        "assertor": ACTOR,
        "validity": { "from": "2026-03-01T00:00:00Z", "to": null },
        "packDigest": PACK_DIGEST
    })
}

/// A citation that is missing the pack digest: not a well-formed §3.3 citation.
pub fn citation_without_digest() -> Value {
    json!({
        "graph": PACK,
        "assertor": ACTOR,
        "validity": { "from": "2026-03-01T00:00:00Z", "to": null }
    })
}

pub fn ok(rows: Vec<Value>, path: Vec<Value>, citations: Vec<Value>) -> Value {
    json!({
        "status": "ok",
        "rows": rows,
        "path": path,
        "citations": citations,
        "completeness": { "returned": rows.len(), "complete": true }
    })
}

/// One-call answer that returns the whole gold fact with a well-formed citation.
pub fn complete_response() -> Value {
    ok(
        vec![triple(STORY_1, SATISFIES, REQ_1)],
        vec![triple(STORY_1, SATISFIES, REQ_1)],
        vec![citation()],
    )
}

pub fn call(tool: &str, response: Value) -> Value {
    json!({
        "tool": tool,
        "arguments": { "question": "scripted" },
        "response": response
    })
}

pub fn failing_call(tool: &str) -> Value {
    json!({
        "tool": tool,
        "arguments": { "question": "scripted" },
        "error": { "code": -32000, "message": "scripted transport failure" }
    })
}

/// `n` scripted calls that all replay `response`.
pub fn calls(n: usize, response: Value) -> Vec<Value> {
    (0..n).map(|_| call("trace", response.clone())).collect()
}

pub fn question(id: &str, job: &str, script: Vec<Value>, baseline_strict: bool) -> Value {
    question_with_gold(
        id,
        job,
        vec![REQ_1.to_owned()],
        vec![triple(STORY_1, SATISFIES, REQ_1)],
        script,
        baseline_strict,
    )
}

pub fn question_with_gold(
    id: &str,
    job: &str,
    answer_nodes: Vec<String>,
    triples: Vec<Value>,
    script: Vec<Value>,
    baseline_strict: bool,
) -> Value {
    json!({
        "id": id,
        "job": job,
        "question": format!("scripted question {id}"),
        "calls": script,
        "gold": { "answerNodes": answer_nodes, "triples": triples },
        "baseline": { "strict": baseline_strict }
    })
}

/// Builds a valid fixture wrapper around inline questions.
pub fn fixture_with(questions: Vec<Value>) -> Fixture {
    serde_json::from_value(json!({
        "fixture": "inline-eval",
        "fixtureVersion": "test",
        "created": "2026-12-12T00:00:00Z",
        "pack": { "id": "graph-rag-t37", "version": "2" },
        "graph": {
            "version": "1",
            "sha256": "b46f5adf54e0a14054d38ba1f46f8029aa695af1cb9868cb6a4759d55f6a97bf"
        },
        "questions": questions
    }))
    .expect("inline fixture must match the #45 fixture contract")
}

/// A fake MCP server backed by the fixture's scripted calls. It fails loudly if
/// the scripted client discovers more than once, skips a call, or alters the
/// scripted arguments.
pub struct FakeServer {
    scripted: Vec<ScriptedCall>,
    cursor: usize,
    pub discover_calls: usize,
    pub observed: Vec<(String, Value)>,
}

impl FakeServer {
    pub fn new(fixture: &Fixture) -> Self {
        Self {
            scripted: fixture
                .questions
                .iter()
                .flat_map(|question| question.calls.iter().cloned())
                .collect(),
            cursor: 0,
            discover_calls: 0,
            observed: Vec::new(),
        }
    }

    pub fn scripted_len(&self) -> usize {
        self.scripted.len()
    }
}

impl McpServer for FakeServer {
    fn discover(&mut self) -> Result<Value, McpError> {
        self.discover_calls += 1;
        Ok(json!({
            "supportedVersions": [MCP_VERSION],
            "capabilities": { "tools": {} },
            "ttlMs": 60000,
            "cacheScope": "public",
            "resultType": "complete",
            "instructions": "fixture-backed test server"
        }))
    }

    fn call_tool(&mut self, tool: &str, arguments: &Value) -> Result<Value, McpError> {
        let scripted = self
            .scripted
            .get(self.cursor)
            .unwrap_or_else(|| {
                panic!("the scripted client made more calls than the fixture scripts")
            })
            .clone();
        assert_eq!(
            scripted.tool, tool,
            "the scripted client must call the fixture's tools in order"
        );
        assert_eq!(
            scripted.arguments, *arguments,
            "the scripted client must send the fixture's arguments verbatim"
        );
        self.cursor += 1;
        self.observed.push((tool.to_owned(), arguments.clone()));

        match (scripted.response, scripted.error) {
            (Some(response), None) => Ok(response),
            (None, Some(error)) => Err(error),
            _ => panic!("a fixture call must script exactly one of response/error"),
        }
    }
}
