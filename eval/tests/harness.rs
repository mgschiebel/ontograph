// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #45 red tests: the scripted MCP client, the gold-path/citation scorer, the
//! T3 call-failure rule, call counts/latency, and discordant-win reporting.
//!
//! The harness does not exist yet; the builder implements it to satisfy this
//! contract. Every question runs against the fixture-backed fake server, never
//! the production server or pack loader.

mod support;

use eval_harness::{Discordant, FailureKind, Fixture, Report, Tier, evaluate};
use serde_json::json;
use support::{
    REQ_1, SATISFIES, STORY_1, TEST_1, VERIFIES, call, calls, citation, citation_without_digest,
    complete_response, failing_call, fixture_with, ok, question, question_with_gold, triple,
};

fn run(fixture: &Fixture) -> (Report, support::FakeServer) {
    let mut server = support::FakeServer::new(fixture);
    let report = evaluate(&mut server, fixture).expect("scripted evaluation");
    (report, server)
}

// ---------------------------------------------------------------------------
// AC 1: deterministic scoring.
// ---------------------------------------------------------------------------

#[test]
fn repeated_runs_over_the_same_fixture_produce_an_identical_scorecard() {
    let fixture = fixture_with(vec![
        question("q-pass", "multi-hop", calls(1, complete_response()), false),
        question(
            "q-fail",
            "multi-hop",
            calls(1, ok(vec![], vec![], vec![citation()])),
            true,
        ),
    ]);

    let (first, first_server) = run(&fixture);
    let (second, second_server) = run(&fixture);

    assert_eq!(
        first.scorecard, second.scorecard,
        "the scorecard must be identical across repeated runs"
    );
    assert_eq!(
        serde_json::to_string(&first.scorecard).unwrap(),
        serde_json::to_string(&second.scorecard).unwrap(),
        "the serialized scorecard must be byte-identical across repeated runs"
    );
    assert_eq!(
        first_server.observed, second_server.observed,
        "the scripted client must issue the same calls in the same order"
    );
}

// ---------------------------------------------------------------------------
// AC 2: the T3 rule — a failure on a gold path is a failure, not a diagnostic.
// ---------------------------------------------------------------------------

#[test]
fn more_than_t3_calls_on_a_gold_path_is_a_failure_even_when_the_answer_is_citable() {
    let fixture = fixture_with(vec![question(
        "q-over-budget",
        "multi-hop",
        calls(13, complete_response()),
        false,
    )]);

    let (report, _) = run(&fixture);
    let question = &report.scorecard.questions[0];

    assert!(
        !question.strict,
        "13 calls exceeds the multi-hop T3 budget of 12; a citable answer is still a failure"
    );
    assert!(
        question
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::T3CallBudget),
        "the failure must be recorded as T3CallBudget, got {:?}",
        question.failures
    );
    assert_eq!(question.calls, 13);
    assert_eq!(question.tier, Tier::BeyondT3);
    assert_eq!(report.scorecard.aggregate.total, 1);
    assert_eq!(report.scorecard.aggregate.passed, 0);
    assert_eq!(report.scorecard.aggregate.t3_budget_failures, 1);
}

#[test]
fn the_tier_boundaries_match_the_call_budget_table() {
    let fixture = fixture_with(vec![
        question(
            "q-lookup-t3",
            "lookup",
            calls(6, complete_response()),
            false,
        ),
        question(
            "q-lookup-over",
            "lookup",
            calls(7, complete_response()),
            false,
        ),
        question(
            "q-multi-hop-t3",
            "multi-hop",
            calls(12, complete_response()),
            false,
        ),
        question(
            "q-multi-hop-over",
            "multi-hop",
            calls(13, complete_response()),
            false,
        ),
    ]);

    let (report, _) = run(&fixture);
    let outcomes: Vec<(bool, Tier)> = report
        .scorecard
        .questions
        .iter()
        .map(|question| (question.strict, question.tier))
        .collect();

    assert_eq!(
        outcomes,
        vec![
            (true, Tier::T3),
            (false, Tier::BeyondT3),
            (true, Tier::T3),
            (false, Tier::BeyondT3),
        ],
        "lookup T3 is 6 calls and multi-hop T3 is 12 (spec §1.4)"
    );
    assert_eq!(report.scorecard.aggregate.t3_budget_failures, 2);
}

#[test]
fn a_transport_error_on_a_gold_path_is_a_failure_not_a_diagnostic() {
    let fixture = fixture_with(vec![question(
        "q-call-error",
        "multi-hop",
        vec![call("trace", complete_response()), failing_call("trace")],
        false,
    )]);

    let (report, _) = run(&fixture);
    let question = &report.scorecard.questions[0];

    assert!(
        !question.strict,
        "a call failure on a gold path must fail the question"
    );
    assert!(
        question
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::CallError),
        "the failure must be recorded as CallError, got {:?}",
        question.failures
    );
    assert_eq!(report.scorecard.aggregate.total, 1);
    assert_eq!(report.scorecard.aggregate.passed, 0);
    assert_eq!(report.scorecard.aggregate.call_errors, 1);
}

// ---------------------------------------------------------------------------
// AC 3: the report publishes discordant wins individually.
// ---------------------------------------------------------------------------

#[test]
fn the_report_publishes_discordant_wins_and_losses_by_question() {
    let failing_response = ok(vec![], vec![], vec![citation()]);
    let fixture = fixture_with(vec![
        question("q-win-1", "multi-hop", calls(1, complete_response()), false),
        question("q-win-2", "multi-hop", calls(1, complete_response()), false),
        question(
            "q-tie-pass",
            "multi-hop",
            calls(1, complete_response()),
            true,
        ),
        question(
            "q-tie-fail",
            "multi-hop",
            calls(1, failing_response.clone()),
            false,
        ),
        question("q-loss-1", "multi-hop", calls(1, failing_response), true),
    ]);

    let (report, _) = run(&fixture);
    let scorecard = &report.scorecard;

    assert_eq!(
        scorecard.discordant_wins,
        vec![
            Discordant {
                question: "q-win-1".to_owned(),
                candidate_strict: true,
                baseline_strict: false,
            },
            Discordant {
                question: "q-win-2".to_owned(),
                candidate_strict: true,
                baseline_strict: false,
            },
        ],
        "wins must be published one by one, not only as an aggregate"
    );
    assert_eq!(
        scorecard.discordant_losses,
        vec![Discordant {
            question: "q-loss-1".to_owned(),
            candidate_strict: false,
            baseline_strict: true,
        }]
    );
    assert_eq!(scorecard.aggregate.total, 5);
    assert_eq!(scorecard.aggregate.passed, 3);
    assert!(
        (scorecard.aggregate.strict_accuracy - 0.6).abs() < 1e-9,
        "the aggregate must still be published, got {}",
        scorecard.aggregate.strict_accuracy
    );

    let published = serde_json::to_string(&report).unwrap();
    assert!(
        published.contains("q-win-1"),
        "the serialized report must name every discordant win:\n{published}"
    );
}

// ---------------------------------------------------------------------------
// Gold-path and citation scoring (spec §5.3, #9, #14).
// ---------------------------------------------------------------------------

#[test]
fn strict_scoring_requires_every_gold_answer_node_and_path_triple() {
    let fixture = fixture_with(vec![
        question(
            "q-complete",
            "multi-hop",
            calls(1, complete_response()),
            false,
        ),
        question_with_gold(
            "q-missing-triple",
            "multi-hop",
            vec![REQ_1.to_owned()],
            vec![
                triple(TEST_1, VERIFIES, STORY_1),
                triple(STORY_1, SATISFIES, REQ_1),
            ],
            vec![call(
                "trace",
                ok(
                    vec![triple(STORY_1, SATISFIES, REQ_1)],
                    vec![triple(STORY_1, SATISFIES, REQ_1)],
                    vec![citation()],
                ),
            )],
            false,
        ),
    ]);

    let (report, _) = run(&fixture);

    assert!(
        report.scorecard.questions[0].strict,
        "the complete answer must pass strict scoring"
    );
    let incomplete = &report.scorecard.questions[1];
    assert!(
        !incomplete.strict,
        "the right answer node with a missing intermediate citation is a loss (#14 q20)"
    );
    assert!(
        incomplete
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::MissingCitation),
        "the missing gold triple must be recorded as MissingCitation, got {:?}",
        incomplete.failures
    );
}

// ---------------------------------------------------------------------------
// Gold answers and citations (spec §5.3, §3.3, #9).
// ---------------------------------------------------------------------------

#[test]
fn a_missing_gold_answer_node_is_a_loss() {
    let fixture = fixture_with(vec![question_with_gold(
        "q-missing-answer",
        "multi-hop",
        vec![STORY_1.to_owned(), REQ_1.to_owned(), TEST_1.to_owned()],
        vec![triple(STORY_1, SATISFIES, REQ_1)],
        vec![call("trace", complete_response())],
        false,
    )]);

    let (report, _) = run(&fixture);
    let question = &report.scorecard.questions[0];

    assert!(
        !question.strict,
        "all gold answer nodes must be returned, not just the final one"
    );
    assert!(
        question
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::MissingAnswer),
        "the missing answer node must be recorded as MissingAnswer, got {:?}",
        question.failures
    );
    assert!(
        !question
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::MissingCitation),
        "the cited gold triple is present; only the answer node is missing"
    );
}

#[test]
fn a_gold_triple_without_a_well_formed_citation_is_a_loss() {
    let fixture = fixture_with(vec![question(
        "q-unpinned-citation",
        "multi-hop",
        calls(
            1,
            ok(
                vec![triple(STORY_1, SATISFIES, REQ_1)],
                vec![triple(STORY_1, SATISFIES, REQ_1)],
                vec![citation_without_digest()],
            ),
        ),
        false,
    )]);

    let (report, _) = run(&fixture);
    let question = &report.scorecard.questions[0];

    assert!(
        !question.strict,
        "a citation missing packDigest does not cite the gold triple (§3.3)"
    );
    assert!(
        question
            .failures
            .iter()
            .any(|failure| failure.kind == FailureKind::MissingCitation)
    );
}

// ---------------------------------------------------------------------------
// The scripted client and the diagnostics.
// ---------------------------------------------------------------------------

#[test]
fn the_client_discovers_once_then_replays_the_fixture_in_order() {
    let fixture = fixture_with(vec![
        question(
            "q-one",
            "lookup",
            vec![call("ask", complete_response())],
            false,
        ),
        question(
            "q-two",
            "lookup",
            vec![call("trace", complete_response())],
            false,
        ),
    ]);

    let (report, server) = run(&fixture);

    assert_eq!(
        server.discover_calls, 1,
        "server/discover is mandatory and happens once, before the tools (#5, #15)"
    );
    assert_eq!(
        server.observed,
        vec![
            ("ask".to_owned(), json!({ "question": "scripted" })),
            ("trace".to_owned(), json!({ "question": "scripted" })),
        ],
        "the scripted client must replay the fixture's calls in order"
    );
    assert_eq!(
        report.diagnostics.calls,
        server.scripted_len(),
        "discover is not a tool call; every scripted call is counted"
    );
}

#[test]
fn call_counts_and_latency_are_reported_per_question_and_aggregated() {
    let fixture = fixture_with(vec![question(
        "q-lookup",
        "lookup",
        calls(1, complete_response()),
        false,
    )]);

    let (report, server) = run(&fixture);
    let question = &report.scorecard.questions[0];
    let diagnostics = &report.diagnostics;

    assert_eq!(question.calls, 1);
    assert_eq!(question.tier, Tier::T1, "lookup T1 is 2 calls");
    assert_eq!(diagnostics.calls, 1);
    assert_eq!(
        diagnostics.latency_ms.len(),
        1,
        "one latency sample per tool call"
    );
    let sample = diagnostics.latency_ms[0];
    assert!(
        sample.is_finite() && sample >= 0.0,
        "latency must be a measured, non-negative duration, got {sample}"
    );
    assert!(
        diagnostics.p50_ms <= diagnostics.p95_ms,
        "p50 ({}) cannot exceed p95 ({})",
        diagnostics.p50_ms,
        diagnostics.p95_ms
    );
    assert_eq!(
        server.observed.len(),
        diagnostics.calls,
        "the measured calls are the calls the server saw"
    );
}
