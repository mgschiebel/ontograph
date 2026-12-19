// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Transform primitive (ticket #43): atomic, versioned, idempotent writes.
//!
//! These tests pin the seam. The implementation is expected at `ontograph::transform`:
//!
//! ```text
//! Transform<'a> {
//!     actor: &'a str, client_id: &'a str, expected_head: Option<u64>, policy: &'a str,
//!     at: &'a str,                 // prov:startedAtTime; date of an assertion-creating entry
//!     valid_from: &'a str, valid_to: Option<&'a str>,  // urn:tg: interval (interim)
//!     assert: &'a [Quad],          // one new assertion identity per quad
//!     retract: &'a [&'a str],      // assertion IRIs; adds prov:invalidated, never deletes
//!     reinstate: &'a [&'a str],    // assertion IRIs; adds prov:generated (a reverse)
//! }
//! Committed { version: u64, activity: String, assertions: Vec<String> }  // assertions in `assert` order
//! TransformError { Store(StoreError), Rejected(Vec<Violation>) }
//! commit(store: &S, policy: &dyn PolicyHook, transform: &Transform) -> Result<Committed, TransformError>
//! current_quads(store: &S, at: &str) -> Result<Vec<Quad>, TransformError>  // #35 as-of rule
//! ```
//!
//! **Per-entry record time.** The settled #35 reversibility extension makes each modification an
//! immutable entry dated by its record time, the activity's `at` (`prov:startedAtTime`). A
//! transform that retracts or reinstates an existing assertion is that modification's entry: it is
//! applicable from `at` onward, and any `valid_from`/`valid_to` copied onto the activity is record
//! metadata, never its applicability. The latest applicable entry by `(at, commit order)` decides:
//! `generated` is current, `invalidated` stale. An entry never lapses on its own, so undoing a
//! retraction requires the reverse transform.
//! On an assertion-creating transform `valid_from`/`valid_to` are the assertion's **truth**
//! interval; they are recorded on the creating activity and never date the creation entry (that is
//! `at`). The two intervals stay separate: a retraction never rewrites the assertion's validity
//! and the assertion's validity never dates the modification.
//!
//! **Provenance trust.** `current_quads` reads statement records and activities only from
//! `urn:graph:provenance`. A user quad in a data graph typed `rdf:Statement` or `prov:Activity`,
//! with fabricated `rdf:subject` / `prov:generated` links, cannot enter the current view.
//!
//! **Warn.** A `warn` outcome commits and records every violation: the activity has one
//! `urn:tg:violation` link per violation to a record carrying `urn:tg:shape` and `urn:tg:detail`
//! (service vocabulary; ADR-0005 item 6, which closes #32).
//!
//! The adapter is generic over [`Store`]; nothing here names redb or its internals.
//!
//! **Explicit delegation.** `kill -9` durability and no-partial-state are owned by the store
//! substrate (#27 `Durability::Immediate`, `validate()` clean; #30's seven crash points and
//! atomicity gate), not by this service seam. What this suite pins is the seam precondition:
//! exactly one `commit_transform` call per transform, nothing reaching the store before policy
//! allows it, no use of the store's retract parameter, and a failed CAS/duplicate leaving the head
//! and quad set unchanged. The process-kill evidence belongs to the substrate's gate.

use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::policy::{PolicyHook, PolicyOutcome, Violation};
use ontograph::store::{
    Commit, MemoryStore, RedbStore, Snapshot, Store, StoreError, TransformRequest,
};
use ontograph::transform::{Committed, Transform, TransformError, commit, current_quads};
use oxrdf::NamedOrBlankNode;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// ---------------------------------------------------------------- vocabulary

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";

const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";

const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_ASSOCIATED_WITH: &str = "http://www.w3.org/ns/prov#wasAssociatedWith";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_GENERATED: &str = "http://www.w3.org/ns/prov#generated";
const PROV_INVALIDATED: &str = "http://www.w3.org/ns/prov#invalidated";
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";

const XSD_DATETIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";

// #30's interim `urn:tg:` fields; #32 settles the final validity predicates.
const TG_CLIENT_ID: &str = "urn:tg:clientId";
const TG_BASE_VERSION: &str = "urn:tg:baseVersion";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";
const TG_POLICY: &str = "urn:tg:policy";
const TG_ASSERT_COUNT: &str = "urn:tg:assertCount";
const TG_RETRACT_COUNT: &str = "urn:tg:retractCount";
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";
// Interim violation record shape; #32 settles the final vocabulary.
const TG_VIOLATION: &str = "urn:tg:violation";
const TG_VIOLATION_TYPE: &str = "urn:tg:Violation";
const TG_SHAPE: &str = "urn:tg:shape";
const TG_DETAIL: &str = "urn:tg:detail";

const PROV_GRAPH: &str = "urn:graph:provenance";
const DEFAULT_GRAPH: &str = "urn:graph:default";

const ALICE: &str = "urn:actor:alice";
const BOB: &str = "urn:actor:bob";

const T0: &str = "2026-12-12T10:00:00.000Z";
const T0_30: &str = "2026-12-12T10:00:30.000Z";
const T1: &str = "2026-12-12T10:01:00.000Z";
const T1_30: &str = "2026-12-12T10:01:30.000Z";
const T2: &str = "2026-12-12T10:02:00.000Z";
const T2_30: &str = "2026-12-12T10:02:30.000Z";
const T3: &str = "2026-12-12T10:03:00.000Z";
const T3_30: &str = "2026-12-12T10:03:30.000Z";
const BEFORE_T0: &str = "2026-12-12T09:59:00.000Z";

// ---------------------------------------------------------------- helpers

fn nn(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI")
}

fn quad(s: &str, p: &str, o: &str) -> Quad {
    Quad::new(
        nn(s),
        nn(p),
        Term::NamedNode(nn(o)),
        GraphName::DefaultGraph,
    )
}

/// A quad in a named graph with an arbitrary object term.
fn quad_term(s: &str, p: &str, o: Term, graph: &str) -> Quad {
    Quad::new(nn(s), nn(p), o, GraphName::NamedNode(nn(graph)))
}

/// A two-hop fixture edge; every scenario writes this one.
fn data() -> Quad {
    quad("urn:ex:alice", "urn:ex:knows", "urn:ex:bob")
}

fn lit(value: &str) -> Term {
    Term::Literal(Literal::new_simple_literal(value))
}

fn dt(value: &str) -> Term {
    Term::Literal(Literal::new_typed_literal(value, nn(XSD_DATETIME)))
}

fn int(value: u64) -> Term {
    Term::Literal(Literal::new_typed_literal(
        value.to_string(),
        nn(XSD_INTEGER),
    ))
}

fn prov_graph() -> GraphName {
    GraphName::NamedNode(nn(PROV_GRAPH))
}

fn in_prov(q: &Quad) -> bool {
    q.graph_name == prov_graph()
}

fn subject_iri(q: &Quad) -> Option<&str> {
    match &q.subject {
        NamedOrBlankNode::NamedNode(n) => Some(n.as_str()),
        NamedOrBlankNode::BlankNode(_) => None,
    }
}

fn text(term: &Term) -> String {
    match term {
        Term::NamedNode(n) => n.as_str().to_string(),
        Term::Literal(l) => l.value().to_string(),
        Term::BlankNode(b) => b.as_str().to_string(),
    }
}

/// First provenance-graph object for `subject predicate`.
fn value(quads: &[Quad], subject: &str, predicate: &str) -> Option<Term> {
    quads
        .iter()
        .find(|q| {
            in_prov(q) && subject_iri(q) == Some(subject) && q.predicate.as_str() == predicate
        })
        .map(|q| q.object.clone())
}

/// Every provenance-graph object for `subject predicate`.
fn values(quads: &[Quad], subject: &str, predicate: &str) -> Vec<Term> {
    quads
        .iter()
        .filter(|q| {
            in_prov(q) && subject_iri(q) == Some(subject) && q.predicate.as_str() == predicate
        })
        .map(|q| q.object.clone())
        .collect()
}

fn activities(quads: &[Quad]) -> Vec<String> {
    quads
        .iter()
        .filter(|q| {
            in_prov(q)
                && q.predicate.as_str() == RDF_TYPE
                && matches!(&q.object, Term::NamedNode(n) if n.as_str() == PROV_ACTIVITY)
        })
        .filter_map(|q| subject_iri(q).map(str::to_string))
        .collect()
}

fn snapshot_quads(store: &impl Store) -> Vec<Quad> {
    store
        .snapshot()
        .expect("snapshot opens")
        .quads()
        .expect("snapshot quads")
}

fn store_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ontograph-t43-transform-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// `urn:assertion:` + a 26-character Crockford-base32 ULID (I, L, O and U are excluded).
fn is_assertion_iri(iri: &str) -> bool {
    const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    iri.strip_prefix("urn:assertion:")
        .is_some_and(|id| id.len() == 26 && id.bytes().all(|b| CROCKFORD.contains(&b)))
}

fn assertion_transform<'a>(
    actor: &'a str,
    client_id: &'a str,
    expected_head: Option<u64>,
    at: &'a str,
    quads: &'a [Quad],
) -> Transform<'a> {
    Transform {
        actor,
        client_id,
        expected_head,
        policy: "fail",
        at,
        valid_from: at,
        valid_to: None,
        assert: quads,
        retract: &[],
        reinstate: &[],
    }
}

/// Hook outcomes are fixed per test; behaviour of the hook contract is #8's.
struct Allow;

impl PolicyHook for Allow {
    fn check(&self, _: &TransformRequest<'_>) -> PolicyOutcome {
        PolicyOutcome::Allow
    }
}

struct Warn;

impl PolicyHook for Warn {
    fn check(&self, _: &TransformRequest<'_>) -> PolicyOutcome {
        PolicyOutcome::Warn(vec![Violation {
            shape: "urn:shape:Person".into(),
            detail: "missing ex:name".into(),
        }])
    }
}

struct Reject(Vec<Violation>);

impl PolicyHook for Reject {
    fn check(&self, _: &TransformRequest<'_>) -> PolicyOutcome {
        PolicyOutcome::Reject(self.0.clone())
    }
}

// The store wrapper records the calls the adapter makes, so "one transform, one commit" and
// "never use the store's retract parameter" are observable at the seam.
struct SpyStore {
    inner: MemoryStore,
    calls: Mutex<Vec<SpyCall>>,
}

#[derive(Clone, Debug)]
struct SpyCall {
    add: Vec<Quad>,
    retract: Vec<Quad>,
}

impl SpyStore {
    fn calls(&self) -> Vec<SpyCall> {
        self.calls.lock().expect("spy lock").clone()
    }
}

impl Store for SpyStore {
    fn open(path: &Path) -> Result<Self, StoreError> {
        Ok(Self {
            inner: MemoryStore::open(path)?,
            calls: Mutex::new(Vec::new()),
        })
    }

    fn commit_version(&self) -> Result<u64, StoreError> {
        self.inner.commit_version()
    }

    fn commit_transform(&self, request: &TransformRequest<'_>) -> Result<Commit, StoreError> {
        self.calls.lock().expect("spy lock").push(SpyCall {
            add: request.add.to_vec(),
            retract: request.retract.to_vec(),
        });
        self.inner.commit_transform(request)
    }

    fn snapshot(&self) -> Result<Snapshot, StoreError> {
        self.inner.snapshot()
    }
}

// ---------------------------------------------------------------- gates

#[test]
fn one_commit_allocates_the_next_version_and_an_old_reader_cannot_see_a_later_commit() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let first = data();
    let second = quad("urn:ex:carol", "urn:ex:knows", "urn:ex:dave");
    let first_quads = [first.clone()];
    let second_quads = [second.clone()];

    let committed: Committed = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &first_quads),
    )
    .expect("the first transform commits");
    assert_eq!(committed.version, 1, "the first commit allocates head+1");
    assert_eq!(store.commit_version().expect("head"), 1);

    let pinned = store.snapshot().expect("a reader pins version 1");
    assert_eq!(pinned.version().expect("pinned version"), 1);

    let later = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-2", Some(1), T1, &second_quads),
    )
    .expect("the second transform commits");
    assert_eq!(later.version, 2, "each commit allocates the next version");

    assert_eq!(
        pinned.version().expect("pinned version"),
        1,
        "a pinned reader keeps its version"
    );
    assert!(pinned.contains(&first).expect("pinned contains"));
    assert!(
        !pinned.contains(&second).expect("pinned contains"),
        "the pinned reader cannot see the later commit's data quad"
    );
    let pinned_quads = pinned.quads().expect("pinned quads");
    assert!(
        !pinned_quads
            .iter()
            .any(|q| subject_iri(q) == Some(later.activity.as_str())),
        "the pinned reader cannot see the later commit's activity"
    );
    assert!(
        !pinned_quads
            .iter()
            .any(|q| subject_iri(q) == Some(later.assertions[0].as_str())),
        "the pinned reader cannot see the later commit's assertion record"
    );
}

#[test]
fn cas_on_expected_head_rejects_a_stale_transform_with_no_effects_and_the_retry_succeeds() {
    let store = SpyStore::open(Path::new(".")).expect("spy store opens");
    let a = [data()];
    let b = [quad("urn:ex:carol", "urn:ex:knows", "urn:ex:dave")];

    commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &a),
    )
    .expect("the first transform wins the base");

    let error = commit(
        &store,
        &Allow,
        &assertion_transform(BOB, "req-2", Some(0), T1, &b),
    )
    .err()
    .expect("a transform on the old base must lose CAS");
    assert!(
        matches!(
            error,
            TransformError::Store(StoreError::Stale {
                expected: 0,
                actual: 1
            })
        ),
        "expected a typed stale-CAS error, got {error:?}"
    );

    assert_eq!(
        store.commit_version().expect("head"),
        1,
        "the head did not move"
    );
    let quads = snapshot_quads(&store);
    assert!(
        !quads.iter().any(|q| q == &b[0]),
        "the stale transform wrote no data"
    );
    assert_eq!(
        activities(&quads).len(),
        1,
        "the stale transform wrote no activity"
    );

    let retried = commit(
        &store,
        &Allow,
        &assertion_transform(BOB, "req-2", Some(1), T1, &b),
    )
    .expect("the retry at the new head commits");
    assert_eq!(retried.version, 2);
    let quads = snapshot_quads(&store);
    assert!(
        quads.iter().any(|q| q == &b[0]),
        "the retry writes its data"
    );
    assert_eq!(activities(&quads).len(), 2, "the retry writes its activity");
}

#[test]
fn a_duplicate_transform_id_is_rejected_with_no_effects() {
    let store = SpyStore::open(Path::new(".")).expect("spy store opens");
    let a = [data()];
    let b = [quad("urn:ex:carol", "urn:ex:knows", "urn:ex:dave")];

    commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &a),
    )
    .expect("the first transform commits");

    let error = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(1), T1, &b),
    )
    .err()
    .expect("a replayed transform id must be rejected");
    assert!(
        matches!(error, TransformError::Store(StoreError::DuplicateTransform(ref id)) if id == "req-1"),
        "expected a typed duplicate-transform error, got {error:?}"
    );

    assert_eq!(
        store.commit_version().expect("head"),
        1,
        "the head did not move"
    );
    let quads = snapshot_quads(&store);
    assert!(
        !quads.iter().any(|q| q == &b[0]),
        "the replay added no data quad"
    );
    assert_eq!(activities(&quads).len(), 1, "the replay added no activity");

    let different_id = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-2", Some(1), T1, &b),
    )
    .expect("a different transform id applies");
    assert_eq!(different_id.version, 2, "a different id is a new commit");
}

#[test]
fn one_store_commit_carries_the_data_quads_and_the_activity() {
    let store = SpyStore::open(Path::new(".")).expect("spy store opens");
    let quads = [data()];

    let committed = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the transform commits");

    let calls = store.calls();
    assert_eq!(
        calls.len(),
        1,
        "one transform is one store transaction, not a data commit plus a provenance commit"
    );
    let call = &calls[0];
    assert!(
        call.retract.is_empty(),
        "the adapter must not use the store's retract parameter"
    );
    assert!(
        call.add.contains(&quads[0]),
        "the data quad is in the committed add-set"
    );
    assert!(
        call.add.iter().any(in_prov),
        "the provenance activity is in the same committed add-set"
    );
    assert_eq!(store.commit_version().expect("head"), 1);
    assert_eq!(committed.version, 1);
}

#[test]
fn the_assertion_record_follows_the_settled_rdf_statement_identity() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let committed = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the transform commits");

    assert_eq!(
        committed.assertions.len(),
        1,
        "one assertion per asserted quad"
    );
    let statement = &committed.assertions[0];
    assert!(
        is_assertion_iri(statement),
        "the assertion IRI is urn:assertion:<26-char ULID>, got {statement}"
    );

    let view = snapshot_quads(&store);
    assert!(
        view.iter().any(|q| q == &quads[0]),
        "the data quad itself is stored"
    );
    assert_eq!(
        value(&view, statement, RDF_TYPE),
        Some(Term::NamedNode(nn(RDF_STATEMENT))),
        "the assertion is an rdf:Statement"
    );
    assert_eq!(
        text(&value(&view, statement, RDF_SUBJECT).expect("rdf:subject")),
        "urn:ex:alice"
    );
    assert_eq!(
        text(&value(&view, statement, RDF_PREDICATE).expect("rdf:predicate")),
        "urn:ex:knows"
    );
    assert_eq!(
        text(&value(&view, statement, RDF_OBJECT).expect("rdf:object")),
        "urn:ex:bob"
    );
    assert_eq!(
        value(&view, statement, DCTERMS_IS_PART_OF),
        Some(Term::NamedNode(nn(DEFAULT_GRAPH))),
        "the statement is part of the data graph"
    );
    assert_eq!(
        value(&view, statement, PROV_ATTRIBUTED_TO),
        Some(Term::NamedNode(nn(ALICE))),
        "the statement carries its actor"
    );
    assert_eq!(
        value(&view, statement, PROV_GENERATED_BY),
        Some(Term::NamedNode(nn(&committed.activity))),
        "the statement records the activity that generated it"
    );
}

#[test]
fn the_activity_record_carries_actor_time_client_base_head_policy_counts_and_validity() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let committed = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the transform commits");

    let view = snapshot_quads(&store);
    let activity = committed.activity.as_str();
    assert!(
        view.iter()
            .any(|q| in_prov(q) && subject_iri(q) == Some(activity)),
        "the activity lives in urn:graph:provenance"
    );
    assert_eq!(
        value(&view, activity, RDF_TYPE),
        Some(Term::NamedNode(nn(PROV_ACTIVITY)))
    );
    assert_eq!(
        value(&view, activity, PROV_ASSOCIATED_WITH),
        Some(Term::NamedNode(nn(ALICE))),
        "the activity carries its actor"
    );
    assert_eq!(
        value(&view, activity, PROV_STARTED),
        Some(dt(T0)),
        "the activity carries its start time"
    );
    assert_eq!(
        value(&view, activity, TG_CLIENT_ID),
        Some(lit("req-1")),
        "the activity carries the client id (the idempotency key)"
    );
    assert_eq!(
        value(&view, activity, TG_BASE_VERSION),
        Some(int(0)),
        "the activity carries the base version"
    );
    assert_eq!(
        value(&view, activity, TG_HEAD_VERSION),
        Some(int(1)),
        "the activity carries the head version it produced"
    );
    assert_eq!(
        value(&view, activity, TG_POLICY),
        Some(lit("fail")),
        "the activity records the configured policy"
    );
    assert_eq!(
        value(&view, activity, TG_ASSERT_COUNT),
        Some(int(1)),
        "the activity counts the assertions"
    );
    assert_eq!(
        value(&view, activity, TG_RETRACT_COUNT),
        Some(int(0)),
        "the activity counts the retractions"
    );
    assert_eq!(
        value(&view, activity, TG_VALID_FROM),
        Some(dt(T0)),
        "the activity carries the validity start"
    );
    assert_eq!(
        value(&view, activity, TG_VALID_TO),
        None,
        "an open validity interval records no validTo"
    );
}

#[test]
fn no_rdf_12_triple_terms_are_written() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let asserted = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the assertion commits");
    let statement = asserted.assertions[0].clone();
    let retract = [statement.as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-2",
            expected_head: Some(1),
            policy: "fail",
            at: T1,
            valid_from: T1,
            valid_to: None,
            assert: &[],
            retract: &retract,
            reinstate: &[],
        },
    )
    .expect("the retraction commits");

    for quad in snapshot_quads(&store) {
        assert!(
            !quad.to_string().contains("<<"),
            "RDF 1.2 triple terms are rejected: {quad}"
        );
    }
}

#[test]
fn a_policy_rejection_writes_no_activity_no_quads_and_no_version_bump() {
    let store = SpyStore::open(Path::new(".")).expect("spy store opens");
    let quads = [data()];
    let violations = vec![Violation {
        shape: "urn:shape:Person".into(),
        detail: "missing ex:name".into(),
    }];
    let hook = Reject(violations.clone());

    let error = commit(
        &store,
        &hook,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .err()
    .expect("a rejecting policy refuses the transform");
    match error {
        TransformError::Rejected(reported) => assert_eq!(reported, violations),
        other => panic!("expected TransformError::Rejected, got {other:?}"),
    }

    assert!(
        store.calls().is_empty(),
        "a policy rejection never reaches the store"
    );
    assert_eq!(store.commit_version().expect("head"), 0, "no version bump");
    assert!(
        snapshot_quads(&store).is_empty(),
        "no data quad, no activity, no idempotency record"
    );

    // The rejected request burned nothing: the same transform id commits once it is allowed.
    let committed = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the same id commits after the rejection");
    assert_eq!(committed.version, 1);
}

#[test]
fn a_warn_policy_commits_and_records_the_policy_label() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let mut transform = assertion_transform(ALICE, "req-1", Some(0), T0, &quads);
    transform.policy = "warn";

    let committed = commit(&store, &Warn, &transform).expect("a warn policy commits");
    assert_eq!(committed.version, 1);
    let view = snapshot_quads(&store);
    assert!(view.iter().any(|q| q == &quads[0]));
    assert_eq!(
        value(&view, &committed.activity, TG_POLICY),
        Some(lit("warn")),
        "the record still carries the policy label"
    );
}

#[test]
fn retraction_is_a_dated_invalidated_annotation_and_never_deletes_the_data_quad() {
    let store = SpyStore::open(Path::new(".")).expect("spy store opens");
    let quads = [data()];
    let asserted = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the assertion commits");
    let statement = asserted.assertions[0].clone();
    let retract = [statement.as_str()];

    let retracted = commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-2",
            expected_head: Some(1),
            policy: "fail",
            at: T1,
            valid_from: T1,
            valid_to: None,
            assert: &[],
            retract: &retract,
            reinstate: &[],
        },
    )
    .expect("the retraction commits");
    assert_eq!(retracted.version, 2);

    let view = snapshot_quads(&store);
    assert!(
        view.iter().any(|q| q == &quads[0]),
        "retraction never deletes the data quad"
    );
    assert!(
        store.calls().iter().all(|call| call.retract.is_empty()),
        "the adapter must not ask the store to remove a quad"
    );
    assert_eq!(
        values(&view, &retracted.activity, PROV_INVALIDATED),
        vec![Term::NamedNode(nn(&statement))],
        "the activity invalidates the assertion by IRI"
    );
    assert!(
        !view.iter().any(|q| in_prov(q)
            && subject_iri(q) == Some(asserted.activity.as_str())
            && q.predicate.as_str() == PROV_INVALIDATED),
        "the original assertion activity is not rewritten"
    );

    assert!(
        current_quads(&store, T0_30)
            .expect("current view at T0")
            .contains(&quads[0]),
        "the assertion is current before its retraction"
    );
    assert!(
        current_quads(&store, T1_30)
            .expect("current view at T1")
            .is_empty(),
        "the retraction ends the assertion's currency without deleting it"
    );
}

#[test]
fn reverse_is_a_dated_generated_annotation_and_makes_the_assertion_current_again() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let asserted = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the assertion commits");
    let statement = asserted.assertions[0].clone();
    let retract = [statement.as_str()];
    let retracted = commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-2",
            expected_head: Some(1),
            policy: "fail",
            at: T1,
            valid_from: T1,
            valid_to: None,
            assert: &[],
            retract: &retract,
            reinstate: &[],
        },
    )
    .expect("the retraction commits");

    let reinstate = [statement.as_str()];
    let reversed = commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-3",
            expected_head: Some(2),
            policy: "fail",
            at: T2,
            valid_from: T2,
            valid_to: None,
            assert: &[],
            retract: &[],
            reinstate: &reinstate,
        },
    )
    .expect("the reverse commits");
    assert_eq!(reversed.version, 3);

    let view = snapshot_quads(&store);
    assert!(
        view.iter().any(|q| q == &quads[0]),
        "the data quad is still stored"
    );
    assert_eq!(
        values(&view, &reversed.activity, PROV_GENERATED),
        vec![Term::NamedNode(nn(&statement))],
        "a reverse is a new prov:generated entry for the same assertion"
    );
    assert_eq!(
        activities(&view).len(),
        3,
        "assert, retract and reverse remain as immutable history"
    );
    assert!(
        current_quads(&store, T1_30)
            .expect("current view between retraction and reverse")
            .is_empty(),
        "the assertion is stale between the retraction and the reverse"
    );
    assert!(
        current_quads(&store, T2_30)
            .expect("current view after the reverse")
            .contains(&quads[0]),
        "the reverse makes the assertion current again"
    );
    assert!(
        !current_quads(&store, T2_30)
            .expect("current view excludes provenance")
            .iter()
            .any(|q| in_prov(q)),
        "the current view contains data quads only"
    );
}

#[test]
fn current_state_at_a_read_time_is_the_latest_applicable_entry() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let asserted = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the assertion commits");
    let statement = asserted.assertions[0].clone();
    let retract = [statement.as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-2",
            expected_head: Some(1),
            policy: "fail",
            at: T1,
            valid_from: T1,
            valid_to: None,
            assert: &[],
            retract: &retract,
            reinstate: &[],
        },
    )
    .expect("the retraction commits");
    let reinstate = [statement.as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-3",
            expected_head: Some(2),
            policy: "fail",
            at: T2,
            valid_from: T2,
            valid_to: None,
            assert: &[],
            retract: &[],
            reinstate: &reinstate,
        },
    )
    .expect("the reverse commits");

    let assert_current = |at: &str| {
        current_quads(&store, at)
            .expect("current view")
            .contains(&quads[0])
    };
    assert!(
        !assert_current(BEFORE_T0),
        "before the assertion's entry, the assertion is not yet current"
    );
    assert!(
        assert_current(T0_30),
        "after the assertion entry, the assertion is current"
    );
    assert!(
        !assert_current(T1_30),
        "the latest applicable entry is the retraction: not current"
    );
    assert!(
        assert_current(T2_30),
        "the latest applicable entry is the reverse: current again"
    );
}

#[test]
fn entries_with_the_same_since_resolve_by_commit_order_and_all_entries_are_kept() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let asserted = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the assertion commits");
    let statement = asserted.assertions[0].clone();

    // All three annotations share one `since`; only the commit order can decide.
    let retract = [statement.as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-2",
            expected_head: Some(1),
            policy: "fail",
            at: T1,
            valid_from: T1,
            valid_to: None,
            assert: &[],
            retract: &retract,
            reinstate: &[],
        },
    )
    .expect("alice retracts");
    let reinstate = [statement.as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: BOB,
            client_id: "req-3",
            expected_head: Some(2),
            policy: "fail",
            at: T1,
            valid_from: T1,
            valid_to: None,
            assert: &[],
            retract: &[],
            reinstate: &reinstate,
        },
    )
    .expect("bob reverses");
    assert!(
        current_quads(&store, T1_30)
            .expect("current view")
            .contains(&quads[0]),
        "the later commit's generated entry wins the tie: current"
    );

    let retract_again = [statement.as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-4",
            expected_head: Some(3),
            policy: "fail",
            at: T1,
            valid_from: T1,
            valid_to: None,
            assert: &[],
            retract: &retract_again,
            reinstate: &[],
        },
    )
    .expect("alice retracts again");
    assert!(
        current_quads(&store, T1_30)
            .expect("current view")
            .is_empty(),
        "the later commit's invalidated entry wins the tie: stale"
    );

    let view = snapshot_quads(&store);
    assert_eq!(
        activities(&view).len(),
        4,
        "every entry remains: assert, retract, reverse, retract"
    );
    assert!(
        view.iter().any(|q| q == &quads[0]),
        "the loser entries never delete the data quad"
    );
}

#[test]
fn one_data_quad_with_two_assertion_identities_stays_current_while_one_assertion_holds() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let alice = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-a", Some(0), T0, &quads),
    )
    .expect("alice asserts");
    let bob = commit(
        &store,
        &Allow,
        &assertion_transform(BOB, "req-b", Some(1), T1, &quads),
    )
    .expect("bob asserts the same quad");
    assert_ne!(
        alice.assertions[0], bob.assertions[0],
        "the same triple asserted by two actors gets two assertion identities"
    );
    assert_eq!(
        snapshot_quads(&store)
            .iter()
            .filter(|q| *q == &quads[0])
            .count(),
        1,
        "the data quad is stored once"
    );

    let retract_alice = [alice.assertions[0].as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-r1",
            expected_head: Some(2),
            policy: "fail",
            at: T2,
            valid_from: T2,
            valid_to: None,
            assert: &[],
            retract: &retract_alice,
            reinstate: &[],
        },
    )
    .expect("alice retracts her assertion");

    assert!(
        current_quads(&store, T2_30)
            .expect("current view")
            .contains(&quads[0]),
        "retracting one assertion does not remove another's support"
    );

    let retract_bob = [bob.assertions[0].as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: BOB,
            client_id: "req-r2",
            expected_head: Some(3),
            policy: "fail",
            at: T3,
            valid_from: T3,
            valid_to: None,
            assert: &[],
            retract: &retract_bob,
            reinstate: &[],
        },
    )
    .expect("bob retracts his assertion");

    assert!(
        current_quads(&store, T3_30)
            .expect("current view")
            .is_empty(),
        "with every supporting assertion retracted the quad is not current"
    );
    assert!(
        snapshot_quads(&store).iter().any(|q| q == &quads[0]),
        "the shared data quad is still physically stored"
    );
}

#[test]
fn the_record_chain_and_the_current_state_survive_reopen_on_redb() {
    let dir = store_dir("redb-reopen");
    let quads = [data()];

    let (statement, retraction_version) = {
        let store = RedbStore::open(&dir).expect("redb store opens");
        let asserted = commit(
            &store,
            &Allow,
            &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
        )
        .expect("the assertion commits");
        let statement = asserted.assertions[0].clone();
        let retract = [statement.as_str()];
        let retracted = commit(
            &store,
            &Allow,
            &Transform {
                actor: ALICE,
                client_id: "req-2",
                expected_head: Some(1),
                policy: "fail",
                at: T1,
                valid_from: T1,
                valid_to: None,
                assert: &[],
                retract: &retract,
                reinstate: &[],
            },
        )
        .expect("the retraction commits");
        let reinstate = [statement.as_str()];
        let reversed = commit(
            &store,
            &Allow,
            &Transform {
                actor: ALICE,
                client_id: "req-3",
                expected_head: Some(2),
                policy: "fail",
                at: T2,
                valid_from: T2,
                valid_to: None,
                assert: &[],
                retract: &[],
                reinstate: &reinstate,
            },
        )
        .expect("the reverse commits");
        assert_eq!(reversed.version, 3);
        (statement, retracted.version)
    };

    let store = RedbStore::open(&dir).expect("the store reopens");
    assert_eq!(store.commit_version().expect("head"), 3);
    let view = snapshot_quads(&store);
    assert!(
        view.iter().any(|q| q == &quads[0]),
        "the data quad survives the restart"
    );
    assert!(
        view.iter()
            .any(|q| in_prov(q) && subject_iri(q) == Some(statement.as_str())),
        "the assertion identity survives the restart"
    );
    assert_eq!(
        activities(&view).len(),
        3,
        "the immutable entry chain survives the restart"
    );
    assert_eq!(retraction_version, 2);
    assert!(
        !current_quads(&store, T1_30)
            .expect("current view after reopen")
            .contains(&quads[0]),
        "the retracted state is reproduced after the restart"
    );
    assert!(
        current_quads(&store, T2_30)
            .expect("current view after reopen")
            .contains(&quads[0]),
        "the reversed state is reproduced after the restart"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------- #43 review: per-entry record time

#[test]
fn a_modification_entry_is_dated_by_record_time_not_the_activitys_validity_copy() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let asserted = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the assertion commits");
    let statement = asserted.assertions[0].clone();
    let retract = [statement.as_str()];

    let retracted = commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-2",
            expected_head: Some(1),
            policy: "fail",
            at: T1,
            valid_from: T0_30,
            valid_to: Some(T2),
            assert: &[],
            retract: &retract,
            reinstate: &[],
        },
    )
    .expect("the retraction entry commits");

    let view = snapshot_quads(&store);
    assert_eq!(
        value(&view, &retracted.activity, TG_VALID_FROM),
        Some(dt(T0_30)),
        "the activity records the validFrom copy as metadata; applicability still comes from at"
    );
    assert_eq!(
        value(&view, &retracted.activity, TG_VALID_TO),
        Some(dt(T2)),
        "the activity records the validTo copy as metadata, not an entry end"
    );
    assert_eq!(
        value(&view, &asserted.activity, TG_VALID_TO),
        None,
        "the assertion's truth interval is separate and untouched"
    );
    assert_eq!(
        value(&view, &statement, TG_VALID_TO),
        None,
        "the activity's truth-interval copy is not written on the assertion"
    );

    let current = |at: &str| {
        current_quads(&store, at)
            .expect("current view")
            .contains(&quads[0])
    };
    assert!(
        current(T0),
        "before the retraction's record time, the assertion is current"
    );
    assert!(
        current(T0_30),
        "a validFrom copy earlier than the record time does not apply the retraction"
    );
    assert!(
        !current(T1_30),
        "the retraction applies from its record time (at = T1)"
    );
    assert!(
        !current(T2),
        "the activity's validTo copy does not end the entry's applicability"
    );
    assert!(
        !current(T2_30),
        "past the validTo copy the retraction still applies: no reverse transform was written"
    );

    assert_eq!(
        activities(&view).len(),
        2,
        "no reverse activity was written, so the retraction remains in effect"
    );
    assert!(
        view.iter().any(|q| q == &quads[0]),
        "the still-applicable retraction never deletes the data quad"
    );
}

#[test]
fn the_assertion_truth_interval_does_not_set_the_creation_entry_date() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];

    // The assertion claims truth from T0 but its entry is written at T1.
    let asserted = commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-1",
            expected_head: Some(0),
            policy: "fail",
            at: T1,
            valid_from: T0,
            valid_to: None,
            assert: &quads,
            retract: &[],
            reinstate: &[],
        },
    )
    .expect("the assertion commits");

    let view = snapshot_quads(&store);
    assert_eq!(
        value(&view, &asserted.activity, TG_VALID_FROM),
        Some(dt(T0)),
        "the creating activity still records the assertion's truth start"
    );
    assert!(
        !current_quads(&store, T0_30)
            .expect("current view before the commit")
            .contains(&quads[0]),
        "the entry begins when it is written, not at the claimed truth start"
    );
    assert!(
        current_quads(&store, T1_30)
            .expect("current view after the commit")
            .contains(&quads[0]),
        "the assertion is current from its entry date"
    );
}

#[test]
fn entries_resolve_as_of_by_record_time_not_the_activitys_validity_copy() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let asserted = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the assertion commits");
    let statement = asserted.assertions[0].clone();

    let retract = [statement.as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-2",
            expected_head: Some(1),
            policy: "fail",
            at: T1,
            valid_from: T1,
            valid_to: Some(T3),
            assert: &[],
            retract: &retract,
            reinstate: &[],
        },
    )
    .expect("the retraction entry commits");

    let reinstate = [statement.as_str()];
    commit(
        &store,
        &Allow,
        &Transform {
            actor: BOB,
            client_id: "req-3",
            expected_head: Some(2),
            policy: "fail",
            at: T2,
            valid_from: T2,
            valid_to: Some(T2_30),
            assert: &[],
            retract: &[],
            reinstate: &reinstate,
        },
    )
    .expect("the reverse entry commits");

    let current = |at: &str| {
        current_quads(&store, at)
            .expect("current view")
            .contains(&quads[0])
    };
    assert!(current(T0_30), "only the creation entry applies");
    assert!(
        !current(T1_30),
        "the retraction applies from its record time T1; its validTo copy T3 does not end it"
    );
    assert!(
        current(T2),
        "the reverse entry's record time T2 is later, so it applies from T2"
    );
    assert!(
        current(T2_30),
        "the reverse entry's validTo copy does not end it: still current at T2_30"
    );
    assert!(
        current(T3_30),
        "the reverse entry remains applicable past the retraction's validTo: current at T3_30"
    );

    let view = snapshot_quads(&store);
    assert_eq!(
        activities(&view).len(),
        3,
        "each entry stays immutable, dated by its own record time"
    );
}

// ---------------------------------------------------------------- #43 review: provenance trust

#[test]
fn a_user_quad_typed_as_provenance_in_a_data_graph_cannot_fabricate_a_current_quad() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &quads),
    )
    .expect("the genuine assertion commits");

    const DATA_GRAPH: &str = "urn:graph:data";
    let fake_statement = "urn:ex:malloryStatement";
    let fake_activity = "urn:ex:malloryActivity";
    let leaked = quad_term(
        "urn:ex:mallory",
        "urn:ex:knows",
        Term::NamedNode(nn("urn:ex:trent")),
        DATA_GRAPH,
    );
    let forged = [
        quad_term(
            fake_statement,
            RDF_TYPE,
            Term::NamedNode(nn(RDF_STATEMENT)),
            DATA_GRAPH,
        ),
        quad_term(
            fake_statement,
            RDF_SUBJECT,
            Term::NamedNode(nn("urn:ex:mallory")),
            DATA_GRAPH,
        ),
        quad_term(
            fake_statement,
            RDF_PREDICATE,
            Term::NamedNode(nn("urn:ex:knows")),
            DATA_GRAPH,
        ),
        quad_term(
            fake_statement,
            RDF_OBJECT,
            Term::NamedNode(nn("urn:ex:trent")),
            DATA_GRAPH,
        ),
        quad_term(
            fake_statement,
            DCTERMS_IS_PART_OF,
            Term::NamedNode(nn(DATA_GRAPH)),
            DATA_GRAPH,
        ),
        quad_term(
            fake_activity,
            RDF_TYPE,
            Term::NamedNode(nn(PROV_ACTIVITY)),
            DATA_GRAPH,
        ),
        quad_term(fake_activity, PROV_STARTED, dt(T0), DATA_GRAPH),
        quad_term(fake_activity, TG_HEAD_VERSION, int(99), DATA_GRAPH),
        quad_term(
            fake_activity,
            PROV_GENERATED,
            Term::NamedNode(nn(fake_statement)),
            DATA_GRAPH,
        ),
    ];

    // The fabricated record is ordinary user data in a data graph, written through the store
    // contract rather than the transform builder.
    store
        .commit_transform(&TransformRequest {
            add: &forged,
            retract: &[],
            expected_head: Some(1),
            transform_id: "forged-data",
        })
        .expect("the forged quads are stored as data");

    let view = snapshot_quads(&store);
    assert!(
        forged.iter().all(|q| view.contains(q)),
        "the forged statement and activity are physically present"
    );

    let current = current_quads(&store, T1_30).expect("current view");
    assert!(
        current.contains(&quads[0]),
        "the genuine assertion is still current"
    );
    assert!(
        !current.contains(&leaked),
        "a user quad typed rdf:Statement/prov:Activity cannot fabricate a current quad"
    );
    assert_eq!(
        current,
        vec![quads[0].clone()],
        "current_quads reads only urn:graph:provenance"
    );
}

// ---------------------------------------------------------------- #43 review: warn record

#[test]
fn a_warn_outcome_commits_and_records_every_violation() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let quads = [data()];
    let mut transform = assertion_transform(ALICE, "req-1", Some(0), T0, &quads);
    transform.policy = "warn";

    let committed = commit(&store, &Warn, &transform).expect("a warn policy commits");
    let view = snapshot_quads(&store);
    assert!(view.iter().any(|q| q == &quads[0]), "warn commits the data");

    let violations = values(&view, &committed.activity, TG_VIOLATION);
    assert_eq!(
        violations.len(),
        1,
        "the activity records one urn:tg:violation per violation"
    );
    let Term::BlankNode(record) = &violations[0] else {
        panic!("expected a violation record node, got {:?}", violations[0]);
    };
    let subject = NamedOrBlankNode::BlankNode(record.clone());
    let field = |predicate: &str| {
        view.iter()
            .find(|q| in_prov(q) && q.subject == subject && q.predicate.as_str() == predicate)
            .map(|q| q.object.clone())
    };
    assert_eq!(
        field(RDF_TYPE),
        Some(Term::NamedNode(nn(TG_VIOLATION_TYPE))),
        "the violation is typed"
    );
    assert_eq!(
        field(TG_SHAPE),
        Some(lit("urn:shape:Person")),
        "the violation records the shape"
    );
    assert_eq!(
        field(TG_DETAIL),
        Some(lit("missing ex:name")),
        "the violation records the detail"
    );
}

// ---------------------------------------------------------------- #43 review: counts and IRIs

#[test]
fn multi_entry_transforms_record_assert_and_retract_counts_and_every_link() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let first = [
        data(),
        quad("urn:ex:alice", "urn:ex:worksWith", "urn:ex:bob"),
    ];
    let asserted_a = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-1", Some(0), T0, &first),
    )
    .expect("two assertions commit");
    let second = [
        quad("urn:ex:carol", "urn:ex:knows", "urn:ex:dave"),
        quad("urn:ex:carol", "urn:ex:worksWith", "urn:ex:dave"),
    ];
    let asserted_b = commit(
        &store,
        &Allow,
        &assertion_transform(BOB, "req-2", Some(1), T1, &second),
    )
    .expect("two more assertions commit");

    let third = [
        quad("urn:ex:erin", "urn:ex:knows", "urn:ex:frank"),
        quad("urn:ex:erin", "urn:ex:worksWith", "urn:ex:frank"),
    ];
    let retract = [
        asserted_a.assertions[0].as_str(),
        asserted_a.assertions[1].as_str(),
    ];
    let reinstate = [asserted_b.assertions[0].as_str()];
    let mixed = commit(
        &store,
        &Allow,
        &Transform {
            actor: ALICE,
            client_id: "req-3",
            expected_head: Some(2),
            policy: "fail",
            at: T2,
            valid_from: T2,
            valid_to: None,
            assert: &third,
            retract: &retract,
            reinstate: &reinstate,
        },
    )
    .expect("a two-assert two-retract one-reinstate transform commits");

    assert_eq!(
        mixed.assertions.len(),
        2,
        "one new assertion identity per asserted quad"
    );
    let view = snapshot_quads(&store);
    assert_eq!(
        value(&view, &mixed.activity, TG_ASSERT_COUNT),
        Some(int(2)),
        "assertCount counts every assertion, not just the first"
    );
    assert_eq!(
        value(&view, &mixed.activity, TG_RETRACT_COUNT),
        Some(int(2)),
        "retractCount counts every retraction, not just the first"
    );
    assert_eq!(
        values(&view, &mixed.activity, PROV_INVALIDATED),
        retract
            .iter()
            .map(|iri| Term::NamedNode(nn(iri)))
            .collect::<Vec<_>>(),
        "every retraction is an invalidated link"
    );
    let generated = values(&view, &mixed.activity, PROV_GENERATED);
    assert_eq!(
        generated.len(),
        3,
        "two new assertions plus one reinstatement are generated links"
    );
    for iri in &mixed.assertions {
        assert!(
            generated.contains(&Term::NamedNode(nn(iri))),
            "the generated link for {iri} is recorded"
        );
    }
    assert!(
        generated.contains(&Term::NamedNode(nn(&asserted_b.assertions[0]))),
        "the reinstatement is a generated link for an existing assertion"
    );
}

#[test]
fn a_batch_of_assertions_gets_unique_26_char_ulid_identities() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let batch = [
        data(),
        quad("urn:ex:carol", "urn:ex:knows", "urn:ex:dave"),
        quad("urn:ex:erin", "urn:ex:knows", "urn:ex:frank"),
        quad("urn:ex:gina", "urn:ex:knows", "urn:ex:hank"),
        quad("urn:ex:iris", "urn:ex:knows", "urn:ex:jane"),
    ];
    let committed = commit(
        &store,
        &Allow,
        &assertion_transform(ALICE, "req-batch", Some(0), T0, &batch),
    )
    .expect("the batch commits");

    assert_eq!(committed.assertions.len(), batch.len());
    for iri in &committed.assertions {
        assert!(
            is_assertion_iri(iri),
            "every assertion IRI is urn:assertion:<26-char ULID>, got {iri}"
        );
    }
    let unique: HashSet<&String> = committed.assertions.iter().collect();
    assert_eq!(
        unique.len(),
        batch.len(),
        "every assertion in one batch gets a unique identity"
    );

    let view = snapshot_quads(&store);
    for iri in &committed.assertions {
        assert_eq!(
            value(&view, iri, RDF_TYPE),
            Some(Term::NamedNode(nn(RDF_STATEMENT))),
            "the batch writes one statement record per assertion"
        );
    }
}
