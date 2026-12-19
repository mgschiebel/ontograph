// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Contract tests for the response, tool-handler and policy-hook seams
//! (ticket #36, acceptance criterion 4; rules from service spec §3.3 and §4.1).

use ontograph::model::{GraphName, NamedNode, Quad};
use ontograph::policy::{PolicyHook, PolicyOutcome, Violation};
use ontograph::response::{
    Citation, Completeness, ENVELOPE_RESERVE_BYTES, ExtractionTrust, Fact, PAGE_CAP_BYTES, Status,
    ToolResponse, Validity,
};
use ontograph::store::TransformRequest;
use ontograph::tools::{ToolError, ToolHandler, ToolRequest};

fn empty_completeness() -> Completeness {
    Completeness {
        returned: 0,
        offset: 0,
        total_matches: 0,
        remaining: 0,
        complete: true,
        handle: None,
        next_cursor: None,
        full_result_bytes: None,
        note: None,
    }
}

struct NoopHandler;

impl ToolHandler for NoopHandler {
    fn name(&self) -> &'static str {
        "noop"
    }

    fn handle(&self, _request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        Ok(ToolResponse {
            meta: None,
            status: Status::NoResults,
            facts: vec![],
            citations: vec![],
            path: vec![],
            ontology_terms: vec![],
            completeness: empty_completeness(),
        })
    }
}

struct AllowAll;

impl PolicyHook for AllowAll {
    fn check(&self, _request: &TransformRequest<'_>) -> PolicyOutcome {
        PolicyOutcome::Allow
    }
}

#[test]
fn no_results_and_no_path_are_distinct_statuses() {
    assert_ne!(Status::NoResults, Status::NoPath);
    assert_ne!(Status::Ok, Status::Refused);
    assert_ne!(Status::Refused, Status::Error);
}

#[test]
fn tool_handler_is_usable_as_a_trait_object() {
    let handler: Box<dyn ToolHandler> = Box::new(NoopHandler);
    let request = ToolRequest {
        tool: "ask".into(),
        input: "what is X?".into(),
    };
    let response = handler.handle(&request).expect("noop handler answers");
    assert_eq!(response.status, Status::NoResults);
    assert!(response.completeness.is_partial() == false);
}

#[test]
fn every_fact_carries_extraction_trust() {
    let response = ToolResponse {
        meta: None,
        status: Status::Ok,
        facts: vec![
            Fact {
                text: "curated".into(),
                extraction_trust: ExtractionTrust::Curated,
            },
            Fact {
                text: "extracted".into(),
                extraction_trust: ExtractionTrust::MachineExtracted,
            },
        ],
        citations: vec![Citation {
            graph: "urn:graph:view".into(),
            assertor: "https://example.org/actor".into(),
            validity: Validity {
                from: Some("2026-01-01T00:00:00Z".into()),
                to: None,
            },
            pack_digest: Some("sha256:00".into()),
            extraction_trust: ExtractionTrust::Curated,
        }],
        path: vec![],
        ontology_terms: vec!["urn:ex:Thing".into()],
        completeness: empty_completeness(),
    };
    assert_eq!(
        response.facts[1].extraction_trust,
        ExtractionTrust::MachineExtracted
    );
    assert_eq!(
        response.citations[0].validity.from.as_deref(),
        Some("2026-01-01T00:00:00Z")
    );
}

#[test]
fn partial_results_are_marked() {
    let partial = Completeness {
        returned: 20,
        offset: 0,
        total_matches: 30,
        remaining: 10,
        complete: false,
        handle: None,
        next_cursor: None,
        full_result_bytes: None,
        note: None,
    };
    assert!(partial.is_partial(), "truncated results are marked partial");

    let complete = Completeness {
        returned: 3,
        ..empty_completeness()
    };
    assert!(!complete.is_partial());
}

#[test]
fn page_cap_reserves_envelope_headroom() {
    assert!(PAGE_CAP_BYTES > ENVELOPE_RESERVE_BYTES);
    assert!(
        ENVELOPE_RESERVE_BYTES >= 4_096,
        "service spec §3.3 requires >= 4 KiB envelope reserve"
    );
}

#[test]
fn policy_outcome_decides_whether_the_transform_commits() {
    assert!(PolicyOutcome::Allow.may_commit());
    assert!(
        PolicyOutcome::Warn(vec![Violation {
            shape: "urn:ex:NameRequired".into(),
            detail: "missing ex:name".into(),
        }])
        .may_commit(),
        "warn commits and records the violation"
    );
    assert!(
        !PolicyOutcome::Reject(vec![Violation {
            shape: "urn:ex:NameRequired".into(),
            detail: "missing ex:name".into(),
        }])
        .may_commit(),
        "fail rejects the whole transform"
    );
}

#[test]
fn policy_hook_is_usable_as_a_trait_object() {
    let hook: Box<dyn PolicyHook> = Box::new(AllowAll);
    let request = TransformRequest {
        add: &[Quad::new(
            NamedNode::new("urn:ex:s").unwrap(),
            NamedNode::new("urn:ex:p").unwrap(),
            NamedNode::new("urn:ex:o").unwrap(),
            GraphName::DefaultGraph,
        )],
        retract: &[],
        expected_head: Some(0),
        transform_id: "t1",
    };
    assert_eq!(hook.check(&request), PolicyOutcome::Allow);
}
