// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #55: `as_of` — the bounded query over a pinned commit snapshot (service spec §4.2).
//!
//! A version pins the whole dataset (all graphs at N), so commit N+1 is invisible; validity is
//! evaluated at the pin's own instant, never at now. An RFC3339 instant resolves to the greatest
//! commit at or before it; a time before the first commit is `no_results`; a version the store
//! does not have is refused. The resolved pin is reported as `_meta["ontograph/as_of"]`.

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::model::Term;
use ontograph::pack::load_pack;
use ontograph::store::{MemoryStore, RedbStore, Store};
use ontograph::transport;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const STORY: &str = "https://graph-rag.example/t37/pack#Story";
const EARLY: &str = "urn:ex:early";
const LATE: &str = "urn:ex:late";
const FUTURE: &str = "urn:ex:future";
const T1: &str = "2026-12-14T09:00:00.000Z";
const T2: &str = "2026-12-14T11:00:00.000Z";
const T3: &str = "2026-12-14T13:00:00.000Z";
const T4: &str = "2026-12-14T14:00:00.000Z";

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn loaded_memory() -> (MemoryStore, String) {
    let store = MemoryStore::open(Path::new("memory")).expect("in-memory store");
    let loaded = load_pack(&fixture_pack_dir(), &store).expect("the fixture pack loads");
    (store, loaded.pack_digest)
}

fn config(digest: &str) -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{digest}"),
        },
        writes: WritePolicy::Enabled,
        mode: PolicyMode::Lenient,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    }
}

fn tools_call(id: u64, name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    })
}

fn serve(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    frames: &[Value],
) -> Vec<Value> {
    let mut input = String::new();
    for frame in frames {
        input.push_str(&frame.to_string());
        input.push('\n');
    }
    let mut output = Vec::new();
    transport::serve(store, config, input.as_bytes(), &mut output)
        .expect("the transport answers every frame it is given");
    String::from_utf8(output)
        .expect("replies are UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON frame per line"))
        .collect()
}

fn envelope(reply: &Value) -> Value {
    reply["result"]["structuredContent"].clone()
}

/// One assertion through the served transform tool, at `at` with `valid_from`.
fn assert_story(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    subject: &str,
    id: u64,
    at: &str,
    valid_from: &str,
) {
    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        id,
        "transform",
        json!({
            "actor": "urn:actor:alice",
            "client_id": format!("asof-{id}"),
            "expected_head": head,
            "policy": "fail",
            "at": at,
            "valid_from": valid_from,
            "assert": [{"subject": subject, "predicate": RDF_TYPE, "object": STORY}],
        }),
    )];
    let transformed = envelope(&serve(store, config, &frames)[0]);
    assert_eq!(transformed["status"], "ok", "{transformed}");
}

fn as_of(store: &(dyn Store + Send + Sync), config: &DiscoverConfig, arguments: Value) -> Value {
    let mut arguments = arguments;
    arguments["sparql"] = json!(format!(
        "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}"
    ));
    let frames = [tools_call(1, "as_of", arguments)];
    envelope(&serve(store, config, &frames)[0])
}

fn facts(envelope: &Value) -> Vec<String> {
    envelope["facts"]
        .as_array()
        .expect("facts")
        .iter()
        .map(|fact| fact["text"].as_str().expect("fact text").to_owned())
        .collect()
}

fn contains(envelope: &Value, needle: &str) -> bool {
    facts(envelope).iter().any(|fact| fact.contains(needle))
}

/// The assertion IRI whose record names `subject`.
fn assertion_for(store: &dyn Store, subject: &str) -> String {
    let quads = store.snapshot().expect("snapshot").quads().expect("quads");
    quads
        .iter()
        .filter(|quad| quad.predicate.as_str() == RDF_SUBJECT)
        .find(|quad| {
            quad.object == Term::NamedNode(ontograph::model::NamedNode::new(subject).unwrap())
        })
        .map(|quad| match Term::from(quad.subject.clone()) {
            Term::NamedNode(node) => node.as_str().to_owned(),
            other => panic!("an assertion subject is an IRI: {other:?}"),
        })
        .expect("the transform wrote a provenance record")
}

#[test]
fn a_version_pin_sees_exactly_that_snapshot() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let install = store.commit_version().expect("head after install");
    assert_story(&store, &config, EARLY, 1, T1, T1);
    assert_story(&store, &config, LATE, 2, T2, T2);
    let head = store.commit_version().expect("head after two commits");
    assert_eq!(head, install + 2);

    let pinned = as_of(&store, &config, json!({"version": install + 1}));
    assert_eq!(pinned["status"], "ok", "{pinned}");
    assert!(contains(&pinned, "early"), "commit N is visible: {pinned}");
    assert!(
        !contains(&pinned, "late"),
        "commit N+1 is invisible: {pinned}"
    );
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["version"],
        json!(install + 1),
        "the resolved pin rides in the meta: {pinned}"
    );
    assert_eq!(pinned["_meta"]["ontograph/as_of"]["committed_at"], T1);

    let at_install = as_of(&store, &config, json!({"version": install}));
    assert!(!contains(&at_install, "early"), "{at_install}");
    assert!(!contains(&at_install, "late"), "{at_install}");
    assert!(
        contains(&at_install, "story-1"),
        "install-era data is present at every version of this store: {at_install}"
    );

    let at_head = as_of(&store, &config, json!({"version": head}));
    assert!(contains(&at_head, "late"), "{at_head}");
}

#[test]
fn a_time_pin_resolves_to_the_greatest_commit_at_or_before_it() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    assert_story(&store, &config, EARLY, 1, T1, T1);
    assert_story(&store, &config, LATE, 2, T2, T2);

    let between = as_of(&store, &config, json!({"at": "2026-12-14T10:00:00Z"}));
    assert_eq!(between["status"], "ok", "{between}");
    assert!(contains(&between, "early"), "{between}");
    assert!(!contains(&between, "late"), "{between}");

    let at_t2 = as_of(&store, &config, json!({"at": T2}));
    assert!(
        contains(&at_t2, "late"),
        "an instant equal to a commit time includes that commit: {at_t2}"
    );

    let before = as_of(&store, &config, json!({"at": "2026-12-13T00:00:00Z"}));
    assert_eq!(
        before["status"], "no_results",
        "a time before the first commit is an answer: {before}"
    );
}

#[test]
fn a_pinned_read_filters_not_yet_valid_and_retracted_facts() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    // Asserted at T1, valid only from T3.
    assert_story(&store, &config, FUTURE, 1, T1, T3);
    // A retraction commits at T2.
    let head = store.commit_version().expect("head");
    let assertion = assertion_for(&store, FUTURE);
    let frames = [tools_call(
        2,
        "transform",
        json!({
            "actor": "urn:actor:alice",
            "client_id": "asof-retract",
            "expected_head": head,
            "policy": "fail",
            "at": T2,
            "valid_from": T2,
            "retract": [assertion],
        }),
    )];
    let retracted = envelope(&serve(&store, &config, &frames)[0]);
    assert_eq!(retracted["status"], "ok", "{retracted}");

    // install = 1, the assertion = 2, the retraction = 3.
    let at_retraction = as_of(&store, &config, json!({"version": 3}));
    assert!(
        !contains(&at_retraction, "future"),
        "a retracted assertion is not current evidence at a later commit: {at_retraction}"
    );

    // The assertion's own commit: the fact exists but is not yet valid, so it is marked, not
    // presented as current evidence.
    let at_assertion = as_of(&store, &config, json!({"version": 2}));
    assert!(contains(&at_assertion, "future"), "{at_assertion}");
    assert!(
        facts(&at_assertion)
            .iter()
            .any(|fact| fact.contains("future") && fact.contains("[stale: not yet valid]")),
        "a not-yet-valid fact is marked stale at the pin: {at_assertion}"
    );
}

#[test]
fn redb_and_memory_answer_the_same_pinned_snapshot() {
    let temp = std::env::temp_dir().join(format!("ontograph-asof-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("store dir");
    let redb = RedbStore::open(&temp).expect("redb store");
    let loaded = load_pack(&fixture_pack_dir(), &redb).expect("the fixture pack loads");
    let redb_config = config(&loaded.pack_digest);
    let (memory, memory_digest) = loaded_memory();
    let memory_config = config(&memory_digest);
    let stores: [&(dyn Store + Send + Sync); 2] = [&redb, &memory];
    for (index, store) in stores.into_iter().enumerate() {
        assert_story(store, &redb_config, EARLY, 10 + index as u64, T1, T1);
        assert_story(store, &redb_config, LATE, 20 + index as u64, T2, T2);
    }

    let pinned_redb = as_of(&redb, &redb_config, json!({"version": 2}));
    let pinned_memory = as_of(&memory, &memory_config, json!({"version": 2}));
    assert_eq!(pinned_redb["status"], "ok", "{pinned_redb}");
    assert_eq!(
        facts(&pinned_redb),
        facts(&pinned_memory),
        "the backends answer the same pinned snapshot"
    );
    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn a_time_pin_reads_validity_at_the_requested_instant() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    // Asserted (and committed) at T1, but only valid from T3.
    assert_story(&store, &config, FUTURE, 1, T1, T3);

    // A time pin after the commit but before the validity window: not current yet.
    let before_valid = as_of(&store, &config, json!({"at": "2026-12-14T12:00:00Z"}));
    assert!(
        facts(&before_valid)
            .iter()
            .any(|fact| fact.contains("future") && fact.contains("[stale: not yet valid]")),
        "at 12:00 the fact is not yet valid: {before_valid}"
    );

    // A time pin inside the validity window: current. The pin's instant decides, not the commit's.
    let after_valid = as_of(&store, &config, json!({"at": T4}));
    assert!(
        facts(&after_valid)
            .iter()
            .any(|fact| fact.contains("future") && !fact.contains("[stale")),
        "at 14:00 the fact is current: {after_valid}"
    );
}

#[test]
fn equal_instants_compare_across_spellings() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    // Committed at a whole second: the pin spells the same instant with a fraction.
    assert_story(&store, &config, EARLY, 1, T1, T1);

    let spelled = as_of(&store, &config, json!({"at": "2026-12-14T09:00:00.000Z"}));
    assert_eq!(
        spelled["status"], "ok",
        "the same instant in another spelling includes the commit: {spelled}"
    );
    assert!(contains(&spelled, "early"), "{spelled}");

    // Committed 515 ms into a second: a pin at the whole second must not see it.
    assert_story(
        &store,
        &config,
        LATE,
        2,
        "2026-12-14T11:00:00.515Z",
        "2026-12-14T11:00:00.515Z",
    );
    let before = as_of(&store, &config, json!({"at": "2026-12-14T11:00:00Z"}));
    assert!(
        !contains(&before, "late"),
        "a commit 515 ms later is not at or before the pin: {before}"
    );
}

#[test]
fn a_time_pin_reports_the_commit_time_and_the_read_instant_separately() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    assert_story(&store, &config, EARLY, 1, T1, T1);

    let pinned = as_of(&store, &config, json!({"at": "2026-12-14T10:00:00Z"}));
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["committed_at"], T1,
        "committed_at is the commit's own record time: {pinned}"
    );
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["validity_at"], "2026-12-14T10:00:00Z",
        "validity_at is the instant the read folded at: {pinned}"
    );
}

#[test]
fn as_of_takes_the_attach_set() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let head = store.commit_version().expect("head");
    let frames = [tools_call(
        1,
        "transform",
        json!({
            "actor": "urn:actor:alice",
            "client_id": "asof-team",
            "expected_head": head,
            "policy": "fail",
            "at": T1,
            "valid_from": T1,
            "assert": [{
                "subject": "urn:ex:team-story",
                "predicate": RDF_TYPE,
                "object": STORY,
                "graph": "urn:graph:team",
            }],
        }),
    )];
    let transformed = envelope(&serve(&store, &config, &frames)[0]);
    assert_eq!(transformed["status"], "ok", "{transformed}");
    let version = store.commit_version().expect("head");

    let default = as_of(&store, &config, json!({"version": version}));
    assert!(
        !contains(&default, "team-story"),
        "a pinned read is scoped like any other: {default}"
    );

    let team = as_of(
        &store,
        &config,
        json!({"version": version, "graphs": ["urn:graph:team"]}),
    );
    assert_eq!(team["status"], "ok", "{team}");
    assert!(contains(&team, "team-story"), "{team}");

    let service = as_of(
        &store,
        &config,
        json!({"version": version, "graphs": ["urn:graph:provenance"]}),
    );
    assert_eq!(service["status"], "refused", "{service}");
}

#[test]
fn a_time_pin_picks_the_greatest_version_not_the_latest_timestamp() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    assert_story(&store, &config, EARLY, 1, T2, T2);
    // A backdated commit: version 3 is committed with a record time *before* version 2's.
    assert_story(&store, &config, LATE, 2, T1, T1);

    let pinned = as_of(&store, &config, json!({"at": T3}));
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["version"],
        json!(3),
        "the greatest commit version whose time is at or before the instant: {pinned}"
    );
    assert!(
        contains(&pinned, "late"),
        "a backdated later commit is not hidden: {pinned}"
    );
}

#[test]
fn two_assertions_of_one_quad_are_one_row_in_a_pinned_read() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    // The same triple asserted twice, in two commits: one quad, two assertion records.
    assert_story(&store, &config, "urn:ex:twice", 1, T1, T1);
    assert_story(&store, &config, "urn:ex:twice", 2, T2, T2);

    let pinned = as_of(&store, &config, json!({"version": 3}));
    assert_eq!(pinned["status"], "ok", "{pinned}");
    let rows = facts(&pinned)
        .into_iter()
        .filter(|fact| fact.contains("twice"))
        .count();
    assert_eq!(
        rows, 1,
        "RDF set semantics within a graph: one quad is one row: {pinned}"
    );

    // The unpinned read agrees.
    let current = {
        let frames = [tools_call(
            3,
            "query",
            json!({"sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}")}),
        )];
        envelope(&serve(&store, &config, &frames)[0])
    };
    assert_eq!(
        facts(&current)
            .iter()
            .filter(|fact| fact.contains("twice"))
            .count(),
        1,
        "pinned and current reads agree on set semantics: {current}"
    );
}

/// One transform frame with an explicit truth interval.
#[allow(clippy::too_many_arguments)]
fn transform_with_window(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    subject: &str,
    predicate: &str,
    object: &str,
    id: u64,
    at: &str,
    valid_from: &str,
    valid_to: Option<&str>,
) -> Value {
    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        id,
        "transform",
        json!({
            "actor": "urn:actor:alice",
            "client_id": format!("asof-window-{id}"),
            "expected_head": head,
            "policy": "fail",
            "at": at,
            "valid_from": valid_from,
            "valid_to": valid_to,
            "assert": [{"subject": subject, "predicate": predicate, "object": object}],
        }),
    )];
    envelope(&serve(store, config, &frames)[0])
}

#[test]
fn a_retraction_with_a_finer_fraction_still_retracts() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    // Assert at .5Z, retract at .55Z: later in time, but a plain string sort says `.5Z` > `.55Z`.
    assert_story(
        &store,
        &config,
        FUTURE,
        1,
        "2026-12-14T09:00:00.5Z",
        "2026-12-14T09:00:00.5Z",
    );
    let assertion = assertion_for(&store, FUTURE);
    let head = store.commit_version().expect("head");
    let frames = [tools_call(
        2,
        "transform",
        json!({
            "actor": "urn:actor:alice",
            "client_id": "asof-fine-retract",
            "expected_head": head,
            "policy": "fail",
            "at": "2026-12-14T09:00:00.55Z",
            "valid_from": "2026-12-14T09:00:00.55Z",
            "retract": [assertion],
        }),
    )];
    let retracted = envelope(&serve(&store, &config, &frames)[0]);
    assert_eq!(retracted["status"], "ok", "{retracted}");

    let pinned = as_of(&store, &config, json!({"version": 3}));
    assert!(
        !contains(&pinned, "future"),
        "the later retraction wins whatever the fraction width: {pinned}"
    );
}

#[test]
fn a_mixed_lapsed_and_future_row_reports_the_lapse() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let satisfies = format!("{FX}satisfies");
    let requirement = format!("{FX}requirement-1");
    // One support is still future, another has already lapsed.
    let future = transform_with_window(
        &store,
        &config,
        "urn:ex:mix",
        RDF_TYPE,
        STORY,
        1,
        T1,
        "2099-01-01T00:00:00Z",
        None,
    );
    assert_eq!(future["status"], "ok", "{future}");
    let lapsed = transform_with_window(
        &store,
        &config,
        "urn:ex:mix",
        &satisfies,
        &requirement,
        2,
        T1,
        T1,
        Some("2026-12-14T12:00:00Z"),
    );
    assert_eq!(lapsed["status"], "ok", "{lapsed}");

    let frames = [tools_call(
        3,
        "query",
        json!({
            "sparql": format!(
                "PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story . ?s fx:satisfies fx:requirement-1 }}"
            )
        }),
    )];
    let row = envelope(&serve(&store, &config, &frames)[0]);
    let text = facts(&row).join("\n");
    assert!(text.contains("mix"), "{row}");
    assert!(
        text.contains("[stale: validity closed]") && !text.contains("not yet valid"),
        "a lapsed support decides the label, even beside a future one: {row}"
    );
}

#[test]
fn an_unpinned_read_marks_a_not_yet_valid_fact() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let asserted = transform_with_window(
        &store,
        &config,
        "urn:ex:pending",
        RDF_TYPE,
        STORY,
        1,
        T1,
        "2099-01-01T00:00:00Z",
        None,
    );
    assert_eq!(asserted["status"], "ok", "{asserted}");

    let frames = [tools_call(
        2,
        "query",
        json!({"sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}")}),
    )];
    let read = envelope(&serve(&store, &config, &frames)[0]);
    assert!(
        facts(&read)
            .iter()
            .any(|fact| fact.contains("pending") && fact.contains("[stale: not yet valid]")),
        "the unpinned read marks a future-dated fact: {read}"
    );
}

#[test]
fn the_pin_is_validated_and_unreadable_pins_are_answered() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    assert_story(&store, &config, EARLY, 1, T1, T1);

    let beyond = as_of(&store, &config, json!({"version": 99}));
    assert_eq!(beyond["status"], "refused", "{beyond}");
    assert!(
        beyond["completeness"]["note"]
            .as_str()
            .is_some_and(|note| note.contains("version"))
    );

    let both = as_of(&store, &config, json!({"version": 1, "at": T1}));
    assert_eq!(both["status"], "refused", "{both}");
    let neither = as_of(&store, &config, json!({}));
    assert_eq!(neither["status"], "refused", "{neither}");
    let offset = as_of(&store, &config, json!({"at": "2026-12-14T10:00:00+01:00"}));
    assert_eq!(offset["status"], "refused", "{offset}");
}

#[test]
fn transform_refuses_a_non_utc_instant() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let head = store.commit_version().expect("head");
    let frames = [tools_call(
        1,
        "transform",
        json!({
            "actor": "urn:actor:alice",
            "client_id": "asof-offset-transform",
            "expected_head": head,
            "policy": "fail",
            "at": "2026-12-14T10:00:00+01:00",
            "valid_from": "2026-12-14T10:00:00+01:00",
            "assert": [{"subject": EARLY, "predicate": RDF_TYPE, "object": STORY}],
        }),
    )];
    let refused = envelope(&serve(&store, &config, &frames)[0]);
    assert_eq!(
        refused["status"], "refused",
        "a stored instant must be UTC or it would sort wrongly: {refused}"
    );
    assert_eq!(
        store.commit_version().expect("head"),
        head,
        "the refused transform commits nothing"
    );
}

// ---------------------------------------------------------------------------------------------
// #92: the same pin on `describe`, `trace` and `explain`. Every read evaluates one view, so a pin
// means the same thing whether the read is SPARQL, a class summary, a path or provenance.
// ---------------------------------------------------------------------------------------------

const VERIFIES: &str = "https://graph-rag.example/t37/pack#verifies";

fn read(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    tool: &str,
    arguments: Value,
) -> Value {
    envelope(&serve(store, config, &[tools_call(1, tool, arguments)])[0])
}

/// One arbitrary triple through the served transform tool.
fn assert_triple(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    subject: &str,
    predicate: &str,
    object: &str,
    id: u64,
    at: &str,
) {
    let head = store.commit_version().expect("head version");
    let frames = [tools_call(
        id,
        "transform",
        json!({
            "actor": "urn:actor:alice",
            "client_id": format!("asof-trace-{id}"),
            "expected_head": head,
            "policy": "fail",
            "at": at,
            "valid_from": at,
            "assert": [{"subject": subject, "predicate": predicate, "object": object}],
        }),
    )];
    let transformed = envelope(&serve(store, config, &frames)[0]);
    assert_eq!(transformed["status"], "ok", "{transformed}");
}

#[test]
fn a_pinned_describe_sees_the_pinned_snapshot() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let install = store.commit_version().expect("head after install");
    assert_story(&store, &config, EARLY, 1, T1, T1);
    assert_story(&store, &config, LATE, 2, T2, T2);

    let at_head = read(&store, &config, "describe", json!({"iri": STORY}));
    assert_eq!(at_head["status"], "ok", "{at_head}");
    assert!(
        contains(&at_head, "early") && contains(&at_head, "late"),
        "{at_head}"
    );

    let pinned = read(
        &store,
        &config,
        "describe",
        json!({"iri": STORY, "version": install + 1}),
    );
    assert_eq!(pinned["status"], "ok", "{pinned}");
    assert!(
        contains(&pinned, "early"),
        "the pinned commit's instance is visible: {pinned}"
    );
    assert!(
        !contains(&pinned, "late"),
        "a later instance is invisible at the pin: {pinned}"
    );
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["version"],
        json!(install + 1),
        "a pinned describe reports its pin like `as_of`: {pinned}"
    );
}

#[test]
fn a_pinned_trace_sees_the_pinned_snapshot_and_no_later_assertion() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let install = store.commit_version().expect("head after install");
    // `verifies` is a sanctioned edge in the fixture's ontology; `urn:ex:story-2` has no
    // install-era row, so it exists only from this commit on.
    assert_triple(
        &store,
        &config,
        "https://graph-rag.example/t37/pack#test-1",
        VERIFIES,
        "urn:ex:story-2",
        1,
        T1,
    );

    let at_head = read(
        &store,
        &config,
        "trace",
        json!({"from": "https://graph-rag.example/t37/pack#test-1"}),
    );
    assert_eq!(at_head["status"], "ok", "{at_head}");
    assert!(
        at_head["path"]
            .as_array()
            .expect("path")
            .iter()
            .any(|entry| entry.as_str().expect("entry").contains("story-2")),
        "the later edge is on the current path: {at_head}"
    );

    let pinned = read(
        &store,
        &config,
        "trace",
        json!({"from": "https://graph-rag.example/t37/pack#test-1", "version": install}),
    );
    assert_eq!(pinned["status"], "ok", "{pinned}");
    assert!(
        !pinned.to_string().contains("story-2"),
        "an assertion of a later commit is not a retracted edge at the pin: {pinned}"
    );
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["version"],
        json!(install)
    );
}

#[test]
fn a_pinned_explain_refuses_an_assertion_of_a_later_commit() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    assert_story(&store, &config, EARLY, 1, T1, T1);
    let commit = store.commit_version().expect("head after the assertion");
    let assertion = assertion_for(&store, EARLY);

    let at_pin = read(
        &store,
        &config,
        "explain",
        json!({"iri": assertion, "version": commit - 1}),
    );
    assert_eq!(
        at_pin["status"], "no_results",
        "a record written by a later commit does not exist at the pin: {at_pin}"
    );
    assert_eq!(
        at_pin["_meta"]["ontograph/as_of"]["version"],
        json!(commit - 1),
        "the pin resolved, so it is still reported: {at_pin}"
    );

    let at_commit = read(
        &store,
        &config,
        "explain",
        json!({"iri": assertion, "version": commit}),
    );
    assert_eq!(at_commit["status"], "ok", "{at_commit}");
    assert!(
        !facts(&at_commit).is_empty(),
        "the assertion is explainable at its own commit: {at_commit}"
    );
    assert_eq!(
        at_commit["_meta"]["ontograph/as_of"]["version"],
        json!(commit)
    );
}

#[test]
fn pinned_reads_refuse_an_ambiguous_or_unknown_pin() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    for tool in ["describe", "trace", "explain"] {
        let arguments = match tool {
            "describe" => json!({"iri": STORY}),
            "trace" => json!({"from": "https://graph-rag.example/t37/pack#test-1"}),
            _ => json!({"iri": "https://graph-rag.example/t37/pack#story-1"}),
        };
        for (pin, why) in [
            (
                json!({"version": 1, "at": T1}),
                "both a version and an instant",
            ),
            (json!({"version": 999}), "a version the store does not have"),
            (
                json!({"at": "2026-12-13T00:00:00Z"}),
                "a time before the first commit",
            ),
        ] {
            let mut pinned = arguments.clone();
            for (key, value) in pin.as_object().expect("pin object") {
                pinned[key] = value.clone();
            }
            let response = read(&store, &config, tool, pinned.clone());
            if pin.get("at").and_then(Value::as_str) == Some("2026-12-13T00:00:00Z") {
                assert_eq!(
                    response["status"], "no_results",
                    "{tool}: a time before the first commit is an answer, not a fault: {response}"
                );
                assert!(
                    response.get("_meta").is_none(),
                    "{tool}: no commit resolved, so no pin is reported: {response}"
                );
            } else {
                assert_eq!(
                    response["status"], "refused",
                    "{tool} with {why} is refused: {response}"
                );
            }
        }
    }
}

#[test]
fn a_pinned_citation_does_not_use_a_later_assertion() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let install = store.commit_version().expect("head after install");
    assert_story(&store, &config, EARLY, 1, T1, T1);
    // The same triple, asserted again in the next commit: one row (§10.3), two records.
    assert_story(&store, &config, EARLY, 2, T2, T2);

    let pinned = as_of(&store, &config, json!({"version": install + 1}));
    assert!(contains(&pinned, "early"), "{pinned}");
    let froms: Vec<Option<&str>> = pinned["citations"]
        .as_array()
        .expect("citations")
        .iter()
        .map(|citation| citation["validity"]["from"].as_str())
        .collect();
    assert!(
        froms.contains(&Some(T1)),
        "the row is cited by the assertion that exists at the pin: {pinned}"
    );
    assert!(
        !froms.contains(&Some(T2)),
        "a record written by a later commit is not eligible to cite: {pinned}"
    );
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["version"],
        json!(install + 1)
    );
}

#[test]
fn a_time_pin_on_a_read_reports_the_requested_instant() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    assert_story(&store, &config, EARLY, 1, T1, T1);
    assert_story(&store, &config, LATE, 2, T2, T2);
    let between = "2026-12-14T10:30:00Z";

    let pinned = read(
        &store,
        &config,
        "describe",
        json!({"iri": STORY, "at": between}),
    );
    assert_eq!(pinned["status"], "ok", "{pinned}");
    assert!(contains(&pinned, "early"), "{pinned}");
    assert!(
        !contains(&pinned, "late"),
        "an `at` pin resolves to the commit at or before it: {pinned}"
    );
    assert_eq!(
        pinned["_meta"]["ontograph/as_of"]["validity_at"], between,
        "validity is read at the requested instant, not at the commit's: {pinned}"
    );
    assert_eq!(pinned["_meta"]["ontograph/as_of"]["committed_at"], T1);

    let at_t2 = read(&store, &config, "describe", json!({"iri": STORY, "at": T2}));
    assert!(contains(&at_t2, "late"), "{at_t2}");
}

#[test]
fn a_page_continuation_frame_takes_no_pin() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    // A continuation frame is routed by its handle before any pin is resolved: an impossible pin
    // must not turn a page follow into a pin refusal.
    let response = read(
        &store,
        &config,
        "trace",
        json!({"handle": "no-such-handle", "cursor": "no-such-cursor", "version": 999}),
    );
    assert_eq!(response["status"], "refused", "{response}");
    let note = response["completeness"]["note"]
        .as_str()
        .expect("the refusal names the handle");
    assert!(
        note.contains("fresh result") && !note.contains("version"),
        "the frame is answered as a page follow, not as a pin: {response}"
    );
}

#[test]
fn a_pinned_explain_does_not_report_a_later_approval() {
    let (store, digest) = loaded_memory();
    let config = config(&digest);
    let install = store.commit_version().expect("head after install");
    assert_story(&store, &config, EARLY, 1, T1, T1);
    let approved = assertion_for(&store, EARLY);
    // Approval is its own dated assertion (ADR-0005), written one commit later.
    assert_triple(
        &store,
        &config,
        "urn:actor:alice",
        "urn:tg:approves",
        &approved,
        2,
        T2,
    );

    let current = read(&store, &config, "explain", json!({"iri": approved}));
    assert_eq!(current["status"], "ok", "{current}");
    assert!(
        current.to_string().contains("approval"),
        "the approval is reported at the current state: {current}"
    );

    let pinned = read(
        &store,
        &config,
        "explain",
        json!({"iri": approved, "version": install + 1}),
    );
    assert_eq!(pinned["status"], "ok", "{pinned}");
    assert!(
        !pinned.to_string().contains("approval"),
        "an approval recorded by a later commit is not part of the pinned answer: {pinned}"
    );
}
