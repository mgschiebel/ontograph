// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Documentation-as-contract tests (ticket #80).
//!
//! The reference pages in `docs/reference/` are part of the product contract. These tests read
//! the pages' machine-readable blocks and compare them with values the service actually emits at
//! runtime: the discover manifest, a serialized `ToolResponse`, `Status` serialization, and the
//! quads a Transform writes. No test reads the source to decide what to expect.
//!
//! Every failure names the page, the section marker and the observed code value, so a drifted
//! page or a drifted service says which one moved.

use ontograph::discover::{
    DiscoverConfig, MANIFEST_KEY, PackIdentity, PolicyMode, Validation, ViolationPolicy,
    WritePolicy,
};
use ontograph::model::{GraphName, NamedNode, Quad, Term};
use ontograph::policy::PolicyChecks;
use ontograph::response::{
    Citation, Completeness, ExtractionTrust, Fact, Status, ToolResponse, Validity,
};
use ontograph::store::{MemoryStore, Store};
use ontograph::transform::{Transform, TransformError, commit_with_trust};
use ontograph::transport;
use oxrdf::NamedOrBlankNode;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Reading the pages
// ---------------------------------------------------------------------------

fn reference_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference")
}

fn doc(name: &str) -> String {
    let path = reference_dir().join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read docs/reference/{name}: {error}"))
}

/// The lines between `<!-- docs-contract:MARKER -->` and `<!-- /docs-contract:MARKER -->`.
/// Backticks and a leading list dash are stripped so the page can render as normal Markdown.
fn contract_block(name: &str, marker: &str) -> Vec<String> {
    let text = doc(name);
    let open = format!("<!-- docs-contract:{marker} -->");
    let close = format!("<!-- /docs-contract:{marker} -->");
    let start = text
        .find(&open)
        .unwrap_or_else(|| panic!("docs/reference/{name} has no {open} marker"));
    let rest = &text[start + open.len()..];
    let end = rest
        .find(&close)
        .unwrap_or_else(|| panic!("docs/reference/{name} has no {close} marker"));
    rest[..end]
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.trim_start_matches("- ")
                .trim_matches('`')
                .trim()
                .to_owned()
        })
        .collect()
}

fn sorted(values: Vec<String>) -> Vec<String> {
    let mut values = values;
    values.sort();
    values.dedup();
    values
}

// ---------------------------------------------------------------------------
// Driving the served surface
// ---------------------------------------------------------------------------

fn sample_config(writes: WritePolicy) -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "urn:example:docs-contract-pack".to_owned(),
            version: "1".to_owned(),
            digest: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
                .to_owned(),
        },
        writes,
        mode: PolicyMode::Lenient,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    }
}

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn tools_call(id: u64, name: &str, arguments: Value) -> Value {
    request(
        id,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    )
}

fn serve_frames(store: &MemoryStore, config: &DiscoverConfig, frames: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for frame in frames {
        input.push_str(&frame.to_string());
        input.push('\n');
    }
    let mut output = Vec::new();
    transport::serve(store, config, input.as_bytes(), &mut output)
        .expect("the transport answers every frame it is given");
    String::from_utf8(output)
        .expect("replies are UTF-8 JSON-RPC frames")
        .lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("reply is not one JSON frame: {line:?}: {error}"))
        })
        .collect()
}

fn result_of(reply: &Value) -> &Value {
    reply.get("result").unwrap_or_else(|| {
        panic!(
            "expected a result frame, got error {}",
            reply.get("error").unwrap_or(&Value::Null)
        )
    })
}

fn discover_result(store: &MemoryStore, config: &DiscoverConfig) -> Value {
    let replies = serve_frames(store, config, &[request(1, "server/discover", json!({}))]);
    result_of(&replies[0]).clone()
}

fn advertised_tool_names(result: &Value) -> Vec<String> {
    result["_meta"][MANIFEST_KEY]["tools"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("discover result has no tools array: {result}");
        })
        .iter()
        .map(|tool| {
            tool["name"]
                .as_str()
                .unwrap_or_else(|| panic!("a tool descriptor has no name: {tool}"))
                .to_owned()
        })
        .collect()
}

/// `tools/call` with empty arguments. The served handlers reject the arguments (a `-32603`
/// `ToolError`) or answer normally; only the dispatch table's unknown-tool branch is `-32602`
/// with the exact `unknown tool:` prefix.
fn tool_is_served(store: &MemoryStore, config: &DiscoverConfig, name: &str) -> bool {
    let replies = serve_frames(store, config, &[tools_call(1, name, json!({}))]);
    let reply = &replies[0];
    !(reply.get("result").is_none()
        && reply["error"]["code"] == json!(-32602)
        && reply["error"]["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("unknown tool:")))
}

fn dispatch_error(value: &Value) -> String {
    value["error"].to_string()
}

// ---------------------------------------------------------------------------
// Contract checks
// ---------------------------------------------------------------------------

/// The ticket's literal criterion: documented tool names == the discover manifest's advertised
/// set. This is red while the product advertises an unserved tool; the message says so.
#[test]
fn documented_tools_match_the_discover_manifest() {
    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");
    let config = sample_config(WritePolicy::Enabled);
    let advertised = sorted(advertised_tool_names(&discover_result(&store, &config)));
    let documented = sorted(contract_block("tools.md", "served-tools"));

    assert_eq!(
        documented, advertised,
        "docs/reference/tools.md [served tools]: the page documents {documented:?}, but the \
         server/discover manifest advertises {advertised:?}. The served-set rule says the \
         manifest lists only tools the dispatch table serves; this is a service deviation."
    );
}

/// The rule the page actually states: document only what is served. A name is served when a
/// `tools/call` reaches a handler instead of the unknown-tool branch.
#[test]
fn documented_tools_are_the_dispatchable_served_set() {
    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");
    let config = sample_config(WritePolicy::Enabled);
    let advertised = advertised_tool_names(&discover_result(&store, &config));
    let served = sorted(
        advertised
            .into_iter()
            .filter(|name| tool_is_served(&store, &config, name))
            .collect(),
    );
    let documented = sorted(contract_block("tools.md", "served-tools"));

    assert_eq!(
        documented, served,
        "docs/reference/tools.md [served tools]: the page documents {documented:?}, but the \
         dispatch table serves {served:?} (observed via tools/call against the advertised names)."
    );
}

/// A manifest capability flag is true only when its tool is served.
#[test]
fn every_true_capability_flag_is_served() {
    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");
    let config = sample_config(WritePolicy::Enabled);
    let result = discover_result(&store, &config);
    let capabilities = result["_meta"][MANIFEST_KEY]["capabilities"]
        .as_object()
        .unwrap_or_else(|| panic!("discover manifest has no capabilities object: {result}"));

    for (flag, value) in capabilities {
        if value.as_bool() != Some(true) {
            continue;
        }
        let replies = serve_frames(&store, &config, &[tools_call(1, flag, json!({}))]);
        assert!(
            tool_is_served(&store, &config, flag),
            "docs/reference/discover.md [capability flags]: the manifest sets \
             capabilities.{flag} = true, but tools/call {flag} is not served; observed {}.",
            dispatch_error(&replies[0])
        );
    }
}

/// Documented envelope keys == the keys a complete, paged `ToolResponse` serializes.
#[test]
fn documented_envelope_keys_match_an_emitted_envelope() {
    let documented = sorted(contract_block("tools.md", "envelope-keys"));
    let emitted = serde_json::to_value(paged_response()).expect("the envelope serializes");
    let mut observed = Vec::new();
    flatten_keys(&emitted, "", &mut observed);
    let observed = sorted(observed);

    assert_eq!(
        documented, observed,
        "docs/reference/tools.md [envelope keys]: the page documents {documented:?}, but a \
         serialized ToolResponse emits {observed:?}."
    );
}

fn paged_response() -> ToolResponse {
    ToolResponse {
        meta: None,
        status: Status::Ok,
        facts: vec![Fact {
            text: "one fact".to_owned(),
            extraction_trust: ExtractionTrust::Curated,
        }],
        citations: vec![Citation {
            graph: "urn:graph:default".to_owned(),
            assertor: "urn:graph:pack:00".to_owned(),
            validity: Validity {
                from: Some("2026-01-01T00:00:00Z".to_owned()),
                to: None,
            },
            pack_digest: Some("sha256:00".to_owned()),
            extraction_trust: ExtractionTrust::MachineExtracted,
        }],
        path: vec!["urn:example:edge".to_owned()],
        ontology_terms: vec!["urn:example:predicate".to_owned()],
        completeness: Completeness {
            returned: 1,
            offset: 0,
            total_matches: 2,
            remaining: 1,
            complete: false,
            handle: Some("0123456789abcdef0123456789abcdef".to_owned()),
            next_cursor: Some("0123456789abcdef0123456789abcdef.000000000001".to_owned()),
            full_result_bytes: Some("512".to_owned()),
            note: Some("partial result".to_owned()),
        },
    }
}

fn flatten_keys(value: &Value, prefix: &str, out: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                out.push(path.clone());
                flatten_keys(child, &path, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                flatten_keys(item, &format!("{prefix}[]"), out);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// Documented status vocabulary == every `Status` variant's serialization. The exhaustive match
/// makes a newly added variant a compile error, not a silent docs drift.
#[test]
fn documented_statuses_match_status_serialization() {
    let documented = sorted(contract_block("tools.md", "statuses"));

    let all = [
        Status::Ok,
        Status::NoResults,
        Status::NoPath,
        Status::Refused,
        Status::Error,
    ];
    let mut tokens = Vec::new();
    for status in all {
        let token = match status {
            Status::Ok => "ok",
            Status::NoResults => "no_results",
            Status::NoPath => "no_path",
            Status::Refused => "refused",
            Status::Error => "error",
        };
        assert_eq!(
            serde_json::to_value(status).expect("Status serializes"),
            json!(token),
            "docs/reference/tools.md [statuses]: response::Status serializes {status:?} as \
             {token:?}."
        );
        tokens.push(token.to_owned());
    }
    let observed = sorted(tokens);

    assert_eq!(
        documented, observed,
        "docs/reference/tools.md [statuses]: the page documents {documented:?}, but \
         response::Status serializes {observed:?}."
    );
}

/// Documented `urn:tg:` terms == the terms observable in a transform-written store. The store
/// is written through the Transform primitive with a `warn` violation (so the violation record
/// terms appear) and an explicitly asserted `urn:tg:approves` approval.
#[test]
fn documented_urn_tg_terms_match_transform_written_quads() {
    let documented = sorted(contract_block("vocabulary.md", "urn-tg-terms"));
    let observed = sorted(transform_written_urn_terms());

    assert_eq!(
        documented, observed,
        "docs/reference/vocabulary.md [urn:tg: terms]: the page documents {documented:?}, but a \
         transform-written store contains {observed:?}."
    );
}

fn transform_written_urn_terms() -> Vec<String> {
    const AT: &str = "2026-12-13T10:00:00.000Z";
    const UNTIL: &str = "2026-12-14T10:00:00.000Z";
    const ACTOR: &str = "urn:actor:docs-contract";

    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");

    // One undeclared predicate under `warn` records a violation, so urn:tg:violation/shape/
    // detail and urn:tg:Violation appear on the activity.
    let asserted = [Quad::new(
        named("urn:example:subject"),
        named("urn:example:undeclaredPredicate"),
        Term::NamedNode(named("urn:example:object")),
        GraphName::DefaultGraph,
    )];
    let first = Transform {
        actor: ACTOR,
        client_id: "docs-contract-1",
        expected_head: None,
        policy: "warn",
        at: AT,
        valid_from: AT,
        valid_to: Some(UNTIL),
        assert: &asserted,
        retract: &[],
        reinstate: &[],
    };
    let hook = PolicyChecks::new(
        &store,
        PolicyMode::Lenient,
        ViolationPolicy::Warn,
        ViolationPolicy::Warn,
        Validation::Unvalidated,
    );
    let committed = commit_with_trust(&store, &hook, &first, ExtractionTrust::Curated)
        .expect("the warn transform commits and records its violation");
    let assertion_iri = committed
        .assertions
        .first()
        .expect("one assertion identity per asserted quad")
        .clone();

    // Approval is its own dated assertion; the object is the approved assertion IRI.
    let approval = [Quad::new(
        named(ACTOR),
        named("urn:tg:approves"),
        Term::NamedNode(named(&assertion_iri)),
        GraphName::DefaultGraph,
    )];
    let second = Transform {
        actor: ACTOR,
        client_id: "docs-contract-2",
        expected_head: Some(committed.version),
        policy: "warn",
        at: AT,
        valid_from: AT,
        valid_to: Some(UNTIL),
        assert: &approval,
        retract: &[],
        reinstate: &[],
    };
    let hook = PolicyChecks::new(
        &store,
        PolicyMode::Lenient,
        ViolationPolicy::Warn,
        ViolationPolicy::Warn,
        Validation::Unvalidated,
    );
    commit_with_trust(&store, &hook, &second, ExtractionTrust::MachineExtracted)
        .expect("the approval assertion commits");

    let snapshot = store.snapshot().expect("snapshot");
    let quads = snapshot.quads().expect("quads");
    let mut terms = BTreeSet::new();
    for quad in &quads {
        if let Term::NamedNode(node) = Term::from(quad.subject.clone()) {
            if node.as_str().starts_with("urn:tg:") {
                terms.insert(node.as_str().to_owned());
            }
        }
        if quad.predicate.as_str().starts_with("urn:tg:") {
            terms.insert(quad.predicate.as_str().to_owned());
        }
        if let Term::NamedNode(node) = &quad.object {
            if node.as_str().starts_with("urn:tg:") {
                terms.insert(node.as_str().to_owned());
            }
        }
    }
    terms.into_iter().collect()
}

fn named(iri: &str) -> NamedNode {
    NamedNode::new(iri).unwrap_or_else(|error| panic!("valid IRI {iri:?}: {error}"))
}

/// `vocabulary.md` says the service treats its `urn:tg:` terms as declared in every policy mode,
/// so a strict install can still write approval, validity and trust. A strict/`fail` transform
/// asserting the approval triple must therefore commit, and the quads it writes are the ones
/// `graph-model.md` and `vocabulary.md` describe. A strict/`fail` transform using a predicate the
/// pack does not declare must still be rejected, proving strict is enforced rather than only set.
#[test]
fn strict_mode_declares_service_terms_for_the_approval_transform() {
    const AT: &str = "2026-12-13T10:00:00.000Z";
    const UNTIL: &str = "2026-12-14T10:00:00.000Z";
    const ACTOR: &str = "urn:actor:docs-contract-strict";
    const APPROVED: &str = "urn:assertion:00000000000000000000000001";
    const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
    const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
    const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";

    let store = MemoryStore::open(Path::new("memory")).expect("memory store opens");
    let approval = [Quad::new(
        named(ACTOR),
        named("urn:tg:approves"),
        Term::NamedNode(named(APPROVED)),
        GraphName::DefaultGraph,
    )];
    let transform = Transform {
        actor: ACTOR,
        client_id: "docs-contract-strict-approval",
        expected_head: None,
        policy: "fail",
        at: AT,
        valid_from: AT,
        valid_to: Some(UNTIL),
        assert: &approval,
        retract: &[],
        reinstate: &[],
    };
    let hook = PolicyChecks::new(
        &store,
        PolicyMode::Strict,
        ViolationPolicy::Fail,
        ViolationPolicy::Fail,
        Validation::Unvalidated,
    );
    let committed = commit_with_trust(&store, &hook, &transform, ExtractionTrust::Curated)
        .expect("urn:tg:approves is a declared service term under strict");
    let approval_assertion = committed
        .assertions
        .first()
        .expect("one assertion identity for the approval quad")
        .clone();

    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    assert!(
        quads.contains(&Quad::new(
            named(ACTOR),
            named("urn:tg:approves"),
            Term::NamedNode(named(APPROVED)),
            GraphName::DefaultGraph,
        )),
        "the strict approval writes the urn:tg:approves data quad: {quads:?}"
    );
    assert_eq!(
        object_of(&quads, &approval_assertion, RDF_PREDICATE),
        Some(&Term::NamedNode(named("urn:tg:approves"))),
        "graph-model.md: the approval assertion's predicate is urn:tg:approves: {quads:?}"
    );
    assert_eq!(
        object_of(&quads, &approval_assertion, RDF_OBJECT),
        Some(&Term::NamedNode(named(APPROVED))),
        "graph-model.md: the approval assertion's object is the approved assertion IRI: {quads:?}"
    );
    assert_eq!(
        object_of(&quads, &approval_assertion, PROV_ATTRIBUTED_TO),
        Some(&Term::NamedNode(named(ACTOR))),
        "graph-model.md: the approving actor is prov:wasAttributedTo: {quads:?}"
    );
    assert_eq!(
        literal_value(&quads, &approval_assertion, "urn:tg:validFrom"),
        Some(AT),
        "vocabulary.md: the strict transform writes urn:tg:validFrom on the approval statement"
    );
    assert_eq!(
        literal_value(&quads, &approval_assertion, "urn:tg:validTo"),
        Some(UNTIL),
        "vocabulary.md: the strict transform writes urn:tg:validTo on the approval statement"
    );
    assert_eq!(
        literal_value(&quads, &approval_assertion, "urn:tg:extractionTrust"),
        Some("curated"),
        "vocabulary.md: the strict transform writes urn:tg:extractionTrust on the approval statement"
    );

    // Negative control: strict/`fail` is real, so an undeclared predicate is still refused.
    let undeclared = [Quad::new(
        named("urn:example:strict-subject"),
        named("urn:example:strict-undeclaredPredicate"),
        Term::NamedNode(named("urn:example:strict-object")),
        GraphName::DefaultGraph,
    )];
    let refused = Transform {
        actor: ACTOR,
        client_id: "docs-contract-strict-undeclared",
        expected_head: None,
        policy: "fail",
        at: AT,
        valid_from: AT,
        valid_to: None,
        assert: &undeclared,
        retract: &[],
        reinstate: &[],
    };
    let hook = PolicyChecks::new(
        &store,
        PolicyMode::Strict,
        ViolationPolicy::Fail,
        ViolationPolicy::Fail,
        Validation::Unvalidated,
    );
    assert!(
        matches!(
            commit_with_trust(&store, &hook, &refused, ExtractionTrust::Curated),
            Err(TransformError::Rejected(_))
        ),
        "strict mode rejects an undeclared predicate, so the approval commit is not vacuous"
    );
}

fn object_of<'a>(quads: &'a [Quad], subject: &str, predicate: &str) -> Option<&'a Term> {
    quads.iter().find_map(|quad| {
        (subject_of(quad) == Some(subject) && quad.predicate.as_str() == predicate)
            .then_some(&quad.object)
    })
}

fn literal_value<'a>(quads: &'a [Quad], subject: &str, predicate: &str) -> Option<&'a str> {
    match object_of(quads, subject, predicate) {
        Some(Term::Literal(literal)) => Some(literal.value()),
        _ => None,
    }
}

fn subject_of(quad: &Quad) -> Option<&str> {
    match &quad.subject {
        NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        NamedOrBlankNode::BlankNode(_) => None,
    }
}
