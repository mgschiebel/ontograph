// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Shared tool-result envelope tests (ticket #42, service spec §3.3).
//!
//! Extends the T1 shape assertions in `contracts.rs` rather than repeating them: this file
//! pins the **wire** envelope — statuses, citations, completeness marking, per-fact trust,
//! golden serialization — and the absence of an `outputSchema` or store dependency.
//!
//! Deliberately minimal implementation seams these tests demand:
//! - `Serialize` + `Deserialize` on every type in `response.rs`, with the field names the
//!   §3.3 block writes: `packDigest`, `extractionTrust`, `total_matches`.
//! - `ExtractionTrust::MachineExtracted` on the wire as `machine-extracted` (§3.3, GLOSSARY).
//! - `Completeness::is_partial()` decides truncation from the counts, not the `complete` flag,
//!   and the serialized `complete` agrees with it.
//! `handle`/`next_cursor`/`full_result_bytes`/`note` belong to the pagination slice (#48) and
//! are intentionally not required here.

use ontograph::response::{
    Citation, Completeness, ExtractionTrust, Fact, Status, ToolResponse, Validity,
};
use serde_json::{Value, json};

const ALL_STATUSES: [Status; 5] = [
    Status::Ok,
    Status::NoResults,
    Status::NoPath,
    Status::Refused,
    Status::Error,
];

const PACK_DIGEST: &str = "sha256:b46f5adf54e0a14054d38ba1f46f8029aa695af1cb9868cb6a4759d55f6a97bf";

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

fn empty_response(status: Status) -> ToolResponse {
    ToolResponse {
        meta: None,
        status,
        facts: vec![],
        citations: vec![],
        path: vec![],
        ontology_terms: vec![],
        completeness: empty_completeness(),
    }
}

/// The richest envelope: partial, cited, two facts with different extraction trust.
fn rich_response() -> ToolResponse {
    ToolResponse {
        meta: None,
        status: Status::Ok,
        facts: vec![
            Fact {
                text: "Invoice 7 was posted to Account 42.".into(),
                extraction_trust: ExtractionTrust::Curated,
            },
            Fact {
                text: "Account 42 is held by Example Ltd.".into(),
                extraction_trust: ExtractionTrust::MachineExtracted,
            },
        ],
        citations: vec![Citation {
            graph: "https://example.org/payments".into(),
            assertor: "https://example.org/actors/pack-authority".into(),
            validity: Validity {
                from: Some("2026-01-01T00:00:00Z".into()),
                to: None,
            },
            pack_digest: Some(PACK_DIGEST.into()),
            extraction_trust: ExtractionTrust::Curated,
        }],
        path: vec![
            "pack:Invoice".into(),
            "urn:ex:postedTo".into(),
            "pack:Account42".into(),
        ],
        ontology_terms: vec!["urn:ex:postedTo".into(), "urn:ex:heldBy".into()],
        completeness: Completeness {
            returned: 2,
            offset: 0,
            total_matches: 30,
            remaining: 28,
            complete: false,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: None,
        },
    }
}

fn golden() -> Value {
    serde_json::from_str(include_str!("golden/envelope-ok-partial.json"))
        .expect("golden envelope is valid JSON")
}

fn sorted_keys(object: &serde_json::Map<String, Value>) -> Vec<&str> {
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

/// Every key anywhere in the document; used to prove absent keys, not just top-level ones.
fn collect_keys(value: &Value, keys: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                keys.push(key.clone());
                collect_keys(child, keys);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_keys(item, keys);
            }
        }
        _ => {}
    }
}

#[test]
fn statuses_are_distinct_typed_wire_tokens() {
    let mut tokens = Vec::new();
    for status in ALL_STATUSES {
        // Exhaustive match: the five answers are the whole grammar, not a stringly-typed field.
        let token = match status {
            Status::Ok => "ok",
            Status::NoResults => "no_results",
            Status::NoPath => "no_path",
            Status::Refused => "refused",
            Status::Error => "error",
        };
        assert_eq!(serde_json::to_value(status).unwrap(), json!(token));
        assert_eq!(
            serde_json::from_value::<Status>(json!(token)).unwrap(),
            status,
            "{token} round-trips to its typed status"
        );
        tokens.push(token);
    }
    tokens.sort_unstable();
    tokens.dedup();
    assert_eq!(
        tokens.len(),
        ALL_STATUSES.len(),
        "no two statuses may share a wire token"
    );
}

#[test]
fn every_status_serializes_all_six_envelope_fields() {
    for status in ALL_STATUSES {
        let value = serde_json::to_value(empty_response(status)).unwrap();
        let object = value.as_object().expect("the envelope is a JSON object");
        assert_eq!(
            sorted_keys(object),
            [
                "citations",
                "completeness",
                "facts",
                "ontology_terms",
                "path",
                "status",
            ],
            "{status:?}: every result carries the same envelope, even when empty"
        );
        for field in ["facts", "citations", "path", "ontology_terms"] {
            assert!(
                object[field].is_array(),
                "{status:?}: {field} serializes as an array, never null"
            );
        }
    }
}

#[test]
fn truncated_result_is_marked_partial_on_the_wire() {
    // 20 of 30 rows returned, yet `complete` claims true: the counts must win.
    let lying = Completeness {
        returned: 20,
        offset: 0,
        total_matches: 30,
        remaining: 0,
        complete: true,
        handle: None,
        next_cursor: None,
        full_result_bytes: None,
        note: None,
    };
    assert!(
        lying.is_partial(),
        "counts, not the flag, decide whether a result was truncated"
    );

    let value = serde_json::to_value(&lying).unwrap();
    assert_eq!(
        value["complete"],
        json!(false),
        "serialized `complete` must agree with is_partial, never silently truncate"
    );
    assert_eq!(value["returned"], json!(20));
    assert_eq!(value["offset"], json!(0));
    assert_eq!(value["total_matches"], json!(30));
    assert_eq!(value["remaining"], json!(0));

    let honest = Completeness {
        returned: 3,
        offset: 0,
        total_matches: 3,
        remaining: 0,
        complete: true,
        handle: None,
        next_cursor: None,
        full_result_bytes: None,
        note: None,
    };
    assert!(!honest.is_partial());
    assert_eq!(
        serde_json::to_value(&honest).unwrap()["complete"],
        json!(true)
    );
}

#[test]
fn citations_carry_graph_assertor_validity_and_pack_digest() {
    let citation = Citation {
        graph: "https://example.org/payments".into(),
        assertor: "https://example.org/actors/pack-authority".into(),
        validity: Validity {
            from: Some("2026-01-01T00:00:00Z".into()),
            to: None,
        },
        pack_digest: Some(PACK_DIGEST.into()),
        extraction_trust: ExtractionTrust::Curated,
    };

    let value = serde_json::to_value(&citation).unwrap();
    let object = value.as_object().expect("citation is a JSON object");
    assert_eq!(
        sorted_keys(object),
        [
            "assertor",
            "extractionTrust",
            "graph",
            "packDigest",
            "validity"
        ],
        "all five citation fields are on the wire"
    );
    assert_eq!(
        object["extractionTrust"],
        json!("curated"),
        "the citation carries its assertion's extraction trust"
    );

    let validity = object["validity"]
        .as_object()
        .expect("validity is an explicit interval object");
    assert_eq!(
        sorted_keys(validity),
        ["from", "to"],
        "an open interval is `to: null`, never an omitted key"
    );
    assert_eq!(validity["from"], json!("2026-01-01T00:00:00Z"));
    assert!(validity["to"].is_null());

    for field in ["graph", "assertor", "packDigest"] {
        assert!(
            object[field].as_str().is_some_and(|text| !text.is_empty()),
            "{field} is a non-empty string"
        );
    }
    assert_eq!(serde_json::from_value::<Citation>(value).unwrap(), citation);
}

#[test]
fn extraction_trust_is_per_fact_on_the_wire() {
    let response = ToolResponse {
        meta: None,
        facts: vec![
            Fact {
                text: "curated fact".into(),
                extraction_trust: ExtractionTrust::Curated,
            },
            Fact {
                text: "extracted fact".into(),
                extraction_trust: ExtractionTrust::MachineExtracted,
            },
        ],
        ..empty_response(Status::Ok)
    };

    let value = serde_json::to_value(&response).unwrap();
    let facts = value["facts"].as_array().expect("facts is an array");
    assert_eq!(facts.len(), 2);
    for fact in facts {
        let object = fact.as_object().expect("fact is a JSON object");
        assert_eq!(
            sorted_keys(object),
            ["extractionTrust", "text"],
            "trust travels on the fact, not the envelope"
        );
    }
    assert_eq!(facts[0]["extractionTrust"], json!("curated"));
    assert_eq!(facts[1]["extractionTrust"], json!("machine-extracted"));
    assert!(
        !value.as_object().unwrap().contains_key("extractionTrust"),
        "there is no envelope-wide trust to override per-fact trust"
    );
    assert_eq!(
        serde_json::from_value::<ToolResponse>(value).unwrap(),
        response
    );
}

#[test]
fn envelope_serialization_matches_golden() {
    assert_eq!(
        serde_json::to_value(rich_response()).unwrap(),
        golden(),
        "the wire envelope is the contract; update the golden only with the spec"
    );
}

#[test]
fn envelope_round_trips_from_golden_without_an_output_schema() {
    assert_eq!(
        serde_json::from_value::<ToolResponse>(golden()).unwrap(),
        rich_response(),
        "the envelope is self-describing: no tool outputSchema is needed to read it"
    );

    let mut keys = Vec::new();
    collect_keys(&golden(), &mut keys);
    for forbidden in [
        "outputSchema",
        "output_schema",
        "structuredContent",
        "confidence",
        "confidenceScore",
        "score",
        "probability",
    ] {
        assert!(
            !keys.iter().any(|key| key == forbidden),
            "{forbidden} must not appear in the envelope (§3.3: no invented confidence, no outputSchema dependence)"
        );
    }
}

#[test]
fn envelope_does_not_depend_on_the_memory_store_double() {
    // #36 review note: MemoryStore is a test double, not a production backend. The envelope
    // is a plain data contract and must not reach for a store to render itself.
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/response.rs"))
        .expect("response module is at src/response.rs");
    assert!(
        !source.contains("MemoryStore"),
        "the response contract must not name the MemoryStore test double"
    );
    assert!(
        !source.contains("crate::store"),
        "the response contract must not depend on the store module"
    );
}
