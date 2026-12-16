//! Transform primitive (ticket #43): atomic, versioned, idempotent writes.
//!
//! One `commit_transform` carries the data quads and the provenance record. Assertion identity is
//! RDF 1.1 `rdf:Statement` reification in `urn:graph:provenance` (ADR-0003): a retraction or a
//! reverse is a dated `prov:invalidated` / `prov:generated` annotation on a new activity, and a
//! data quad is never deleted. `current_quads` folds those entries for a read time.

use crate::model::{GraphName, Literal, NamedNode, Quad, Term};
use crate::policy::{PolicyHook, PolicyOutcome, Violation};
use crate::response::ExtractionTrust;
use crate::store::{Store, StoreError, TransformRequest};
use oxrdf::{BlankNode, NamedOrBlankNode};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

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

// #30's `urn:tg:` record fields; ADR-0005 closes #32 and sanctions the namespace.
const TG_CLIENT_ID: &str = "urn:tg:clientId";
const TG_BASE_VERSION: &str = "urn:tg:baseVersion";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";
const TG_POLICY: &str = "urn:tg:policy";
const TG_ASSERT_COUNT: &str = "urn:tg:assertCount";
const TG_RETRACT_COUNT: &str = "urn:tg:retractCount";
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";
const TG_EXTRACTION_TRUST: &str = "urn:tg:extractionTrust";
const TG_VIOLATION: &str = "urn:tg:violation";
const TG_VIOLATION_TYPE: &str = "urn:tg:Violation";
const TG_SHAPE: &str = "urn:tg:shape";
const TG_DETAIL: &str = "urn:tg:detail";

const PROV_GRAPH: &str = "urn:graph:provenance";
const QUARANTINE_GRAPH: &str = "urn:graph:quarantine";
const DEFAULT_GRAPH: &str = "urn:graph:default";

/// One transform: the new assertions, the assertions to retract, and those to reinstate.
pub struct Transform<'a> {
    pub actor: &'a str,
    pub client_id: &'a str,
    pub expected_head: Option<u64>,
    pub policy: &'a str,
    /// `prov:startedAtTime`: the record lifetime every entry's applicability dates from.
    /// `valid_from`/`valid_to` are the assertion's truth interval; the activity copies them.
    pub at: &'a str,
    pub valid_from: &'a str,
    pub valid_to: Option<&'a str>,
    /// One new assertion identity per quad.
    pub assert: &'a [Quad],
    /// Assertion IRIs; adds `prov:invalidated`, never deletes.
    pub retract: &'a [&'a str],
    /// Assertion IRIs; adds `prov:generated` (a reverse).
    pub reinstate: &'a [&'a str],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Committed {
    pub version: u64,
    pub activity: String,
    /// Assertion IRIs in `assert` order.
    pub assertions: Vec<String>,
}

#[derive(Debug)]
pub enum TransformError {
    Store(StoreError),
    Rejected(Vec<Violation>),
}

impl std::fmt::Display for TransformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Rejected(violations) => write!(f, "rejected by policy: {violations:?}"),
        }
    }
}

impl std::error::Error for TransformError {}

/// Commits one transform: policy, CAS, duplicate-id check, data quads and provenance in a single
/// store transaction. Returns `Rejected` before touching the store when the policy refuses.
pub fn commit<S: Store + ?Sized>(
    store: &S,
    policy: &dyn PolicyHook,
    transform: &Transform<'_>,
) -> Result<Committed, TransformError> {
    commit_with_trust(store, policy, transform, ExtractionTrust::Curated)
}

/// `commit` with an explicit extraction trust, written on every assertion statement.
pub fn commit_with_trust<S: Store + ?Sized>(
    store: &S,
    policy: &dyn PolicyHook,
    transform: &Transform<'_>,
    trust: ExtractionTrust,
) -> Result<Committed, TransformError> {
    let checked = TransformRequest {
        add: transform.assert,
        retract: &[],
        expected_head: transform.expected_head,
        transform_id: transform.client_id,
    };
    let violations = match policy.check(&checked) {
        PolicyOutcome::Reject(violations) => return Err(TransformError::Rejected(violations)),
        PolicyOutcome::Fault(detail) => {
            return Err(TransformError::Store(StoreError::Backend(detail)));
        }
        PolicyOutcome::Allow => Vec::new(),
        PolicyOutcome::Warn(violations) => violations,
        PolicyOutcome::Quarantine(violations) => {
            if !transform.retract.is_empty() || !transform.reinstate.is_empty() {
                return Err(TransformError::Rejected(vec![Violation {
                    shape: "quarantine-retraction".into(),
                    detail: "a retraction or reinstatement cannot be quarantined: the batch \
                             would claim a change it did not apply; request fail or warn"
                        .into(),
                }]));
            }
            return quarantine(store, transform, violations);
        }
    };

    // Resolve `None` to the current head so the produced version is known when the activity is
    // built; the store still CASes either way.
    let head = store.commit_version().map_err(TransformError::Store)?;
    let base = transform.expected_head.unwrap_or(head);
    let version = base.saturating_add(1);
    let activity = format!("urn:activity:{}", mint_ulid());

    let mut add = Vec::with_capacity(1 + transform.assert.len() * 8);
    add.extend_from_slice(transform.assert);

    let mut assertions = Vec::with_capacity(transform.assert.len());
    for quad in transform.assert {
        let assertion = format!("urn:assertion:{}", mint_ulid());
        push_statement(
            &mut add,
            &assertion,
            quad,
            transform.actor,
            &activity,
            transform.valid_from,
            transform.valid_to,
            trust,
        );
        add.push(prov_quad(
            &activity,
            PROV_GENERATED,
            Term::NamedNode(nn(&assertion)),
        ));
        assertions.push(assertion);
    }

    for iri in transform.retract {
        add.push(prov_quad(
            &activity,
            PROV_INVALIDATED,
            Term::NamedNode(nn(iri)),
        ));
    }
    for iri in transform.reinstate {
        add.push(prov_quad(
            &activity,
            PROV_GENERATED,
            Term::NamedNode(nn(iri)),
        ));
    }

    push_activity(&mut add, &activity, transform, base, version, &violations);

    let request = TransformRequest {
        add: &add,
        retract: &[],
        expected_head: Some(base),
        transform_id: transform.client_id,
    };
    let written = store
        .commit_transform(&request)
        .map_err(TransformError::Store)?;

    Ok(Committed {
        version: written.version,
        activity,
        assertions,
    })
}

/// #54 quarantine: keep the batch out of target graphs, write it to `urn:graph:quarantine`
/// with the violations on the transform activity in provenance.
fn quarantine<S: Store + ?Sized>(
    store: &S,
    transform: &Transform<'_>,
    violations: Vec<Violation>,
) -> Result<Committed, TransformError> {
    let head = store.commit_version().map_err(TransformError::Store)?;
    let base = transform.expected_head.unwrap_or(head);
    let version = base.saturating_add(1);
    let activity = format!("urn:activity:{}", mint_ulid());

    let quarantine = GraphName::NamedNode(nn(QUARANTINE_GRAPH));
    let mut add: Vec<Quad> = transform
        .assert
        .iter()
        .cloned()
        .map(|mut quad| {
            quad.graph_name = quarantine.clone();
            quad
        })
        .collect();
    push_activity(&mut add, &activity, transform, base, version, &violations);

    let request = TransformRequest {
        add: &add,
        retract: &[],
        expected_head: Some(base),
        transform_id: transform.client_id,
    };
    let written = store
        .commit_transform(&request)
        .map_err(TransformError::Store)?;
    Ok(Committed {
        version: written.version,
        activity,
        assertions: Vec::new(),
    })
}

/// The state at `at`: for each assertion, its latest applicable entry by `(since, commit order)`,
/// where `since` is the activity's record lifetime (`prov:startedAtTime`). An entry applies when
/// `since <= at` and never lapses on its own: the `urn:tg:validFrom`/`validTo` copy is the
/// assertion's truth interval, not the entry's applicability (ADR-0005 item 2). `generated` entries
/// are current, `invalidated` entries stale. A data quad is current if at least one of its
/// assertions is current; provenance quads are not returned.
pub fn current_quads<S: Store>(store: &S, at: &str) -> Result<Vec<Quad>, TransformError> {
    let snapshot = store.snapshot().map_err(TransformError::Store)?;
    let quads = snapshot.quads().map_err(TransformError::Store)?;
    // Trust boundary: only quads in the provenance graph may shape the current view.
    let quads: Vec<&Quad> = quads.iter().filter(|q| in_prov_graph(q)).collect();

    let mut current = Vec::new();
    for folded in fold_assertions(&quads, at) {
        if folded.current
            && let Some(quad) = folded.quad
            && !current.contains(&quad)
        {
            current.push(quad);
        }
    }
    Ok(current)
}

/// Every assertion that has at least one dated entry, with its state at `at`. An assertion with
/// no entry is outside the fold (a hand-written record) and is handled by the caller.
#[derive(Debug, Clone)]
pub(crate) struct FoldedAssertion {
    pub iri: String,
    pub current: bool,
    /// The latest applicable entry's commit order; 0 when no entry applies.
    pub order: u64,
    pub quad: Option<Quad>,
}

/// The #35 fold shared by `current_quads` and the query citation selector (#46).
pub(crate) fn folded_assertions(
    store: &dyn Store,
    at: &str,
) -> Result<Vec<FoldedAssertion>, TransformError> {
    let snapshot = store.snapshot().map_err(TransformError::Store)?;
    let quads = snapshot.quads().map_err(TransformError::Store)?;
    let quads: Vec<&Quad> = quads.iter().filter(|q| in_prov_graph(q)).collect();
    Ok(fold_assertions(&quads, at))
}

/// #55: the same fold pinned by commit version instead of time. An entry applies when its
/// activity's `urn:tg:headVersion` is at or below `version`, so commit N+1 is invisible. The
/// returned string is that version's commit time (the activity that recorded it), which a pinned
/// read uses for validity, so nothing folds at "now".
pub(crate) fn folded_assertions_at_version(
    store: &dyn Store,
    version: u64,
) -> Result<(Vec<FoldedAssertion>, Option<String>), TransformError> {
    let snapshot = store.snapshot().map_err(TransformError::Store)?;
    let quads = snapshot.quads().map_err(TransformError::Store)?;
    let quads: Vec<&Quad> = quads.iter().filter(|q| in_prov_graph(q)).collect();
    let committed_at = commit_time(&quads, version);
    Ok((
        fold_assertions_by(&quads, |entry| entry.order <= version),
        committed_at,
    ))
}

/// The commit time of `version`: the `prov:startedAtTime` of the activity that recorded it, or the
/// latest activity at or below it (a version with no activity of its own — an install-era commit —
/// reads at the nearest recorded time).
fn commit_time(quads: &[&Quad], version: u64) -> Option<String> {
    let activities: HashSet<&str> = quads
        .iter()
        .filter(|q| {
            q.predicate.as_str() == RDF_TYPE
                && matches!(&q.object, Term::NamedNode(n) if n.as_str() == PROV_ACTIVITY)
        })
        .filter_map(|q| subject_iri(&q.subject))
        .collect();
    let mut best: Option<(u64, String)> = None;
    for q in quads {
        let Some(subject) = subject_iri(&q.subject) else {
            continue;
        };
        if !activities.contains(subject) {
            continue;
        }
        let order = quads
            .iter()
            .filter(|candidate| subject_iri(&candidate.subject) == Some(subject))
            .filter(|candidate| candidate.predicate.as_str() == TG_HEAD_VERSION)
            .find_map(|candidate| match &candidate.object {
                Term::Literal(literal) => literal.value().parse::<u64>().ok(),
                _ => None,
            })
            .unwrap_or(0);
        if order > version {
            continue;
        }
        if q.predicate.as_str() == PROV_STARTED
            && let Term::Literal(literal) = &q.object
        {
            let started = literal.value().to_owned();
            if best.as_ref().is_none_or(|(known, _)| order > *known) {
                best = Some((order, started));
            }
        }
    }
    best.map(|(_, started)| started)
}

/// #55: the greatest committed version at or before an RFC3339 instant.
pub(crate) fn version_at(store: &dyn Store, at: &str) -> Result<Option<u64>, TransformError> {
    let snapshot = store.snapshot().map_err(TransformError::Store)?;
    let quads = snapshot.quads().map_err(TransformError::Store)?;
    let quads: Vec<&Quad> = quads.iter().filter(|q| in_prov_graph(q)).collect();
    let activities: HashSet<&str> = quads
        .iter()
        .filter(|q| {
            q.predicate.as_str() == RDF_TYPE
                && matches!(&q.object, Term::NamedNode(n) if n.as_str() == PROV_ACTIVITY)
        })
        .filter_map(|q| subject_iri(&q.subject))
        .collect();
    // The greatest *version* whose commit time is at or before the instant — not the activity
    // with the latest timestamp: a backdated transform must not hide a later commit.
    let canonical_at = crate::model::canonical_instant(at);
    let mut best: Option<(u64, String)> = None;
    for q in &quads {
        let Some(subject) = subject_iri(&q.subject) else {
            continue;
        };
        if !activities.contains(subject) {
            continue;
        }
        if q.predicate.as_str() == PROV_STARTED
            && let Term::Literal(literal) = &q.object
        {
            let started = literal.value().to_owned();
            let version = quads
                .iter()
                .filter(|candidate| subject_iri(&candidate.subject) == Some(subject))
                .filter(|candidate| candidate.predicate.as_str() == TG_HEAD_VERSION)
                .find_map(|candidate| match &candidate.object {
                    Term::Literal(literal) => literal.value().parse::<u64>().ok(),
                    _ => None,
                });
            if let Some(version) = version
                && crate::model::canonical_instant(&started) <= canonical_at
                && best.as_ref().is_none_or(|(known, _)| version > *known)
            {
                best = Some((version, started));
            }
        }
    }
    Ok(best.map(|(version, _)| version))
}

/// One activity entry in the fold: when it applies, its commit order, and whether it asserts.
struct FoldEntry<'a> {
    since: &'a str,
    order: u64,
    generated: bool,
}

fn fold_assertions(quads: &[&Quad], at: &str) -> Vec<FoldedAssertion> {
    let at = crate::model::canonical_instant(at);
    fold_assertions_by(quads, |entry| {
        crate::model::canonical_instant(entry.since) <= at
    })
}

/// The shared fold: an entry applies when `applies` says so; the latest applicable entry decides
/// current/order. Time reads filter on the record lifetime, version reads on the commit order.
fn fold_assertions_by(
    quads: &[&Quad],
    applies: impl Fn(&FoldEntry<'_>) -> bool,
) -> Vec<FoldedAssertion> {
    let activities: HashSet<&str> = quads
        .iter()
        .filter(|q| {
            q.predicate.as_str() == RDF_TYPE
                && matches!(&q.object, Term::NamedNode(n) if n.as_str() == PROV_ACTIVITY)
        })
        .filter_map(|q| subject_iri(&q.subject))
        .collect();

    #[derive(Default)]
    struct Activity<'a> {
        started: Option<&'a str>,
        order: u64,
        entries: Vec<(&'a str, bool)>,
    }

    let mut activity_info: HashMap<&str, Activity<'_>> = HashMap::new();
    for q in quads {
        let Some(subject) = subject_iri(&q.subject) else {
            continue;
        };
        if !activities.contains(subject) {
            continue;
        }
        let info = activity_info.entry(subject).or_default();
        match q.predicate.as_str() {
            PROV_STARTED => {
                if let Term::Literal(literal) = &q.object {
                    info.started = Some(literal.value());
                }
            }
            TG_HEAD_VERSION => {
                if let Term::Literal(literal) = &q.object {
                    info.order = literal.value().parse().unwrap_or(0);
                }
            }
            PROV_GENERATED | PROV_INVALIDATED => {
                if let Term::NamedNode(target) = &q.object {
                    info.entries
                        .push((target.as_str(), q.predicate.as_str() == PROV_GENERATED));
                }
            }
            _ => {}
        }
    }

    let statements: HashSet<&str> = quads
        .iter()
        .filter(|q| {
            q.predicate.as_str() == RDF_TYPE
                && matches!(&q.object, Term::NamedNode(n) if n.as_str() == RDF_STATEMENT)
        })
        .filter_map(|q| subject_iri(&q.subject))
        .collect();

    #[derive(Default)]
    struct Statement {
        subject: Option<Term>,
        predicate: Option<NamedNode>,
        object: Option<Term>,
        graph: Option<GraphName>,
    }

    let mut records: HashMap<&str, Statement> = statements
        .iter()
        .map(|iri| (*iri, Statement::default()))
        .collect();
    for q in quads {
        let Some(subject) = subject_iri(&q.subject) else {
            continue;
        };
        let Some(record) = records.get_mut(subject) else {
            continue;
        };
        match q.predicate.as_str() {
            RDF_SUBJECT => record.subject = Some(q.object.clone()),
            RDF_PREDICATE => {
                if let Term::NamedNode(predicate) = &q.object {
                    record.predicate = Some(predicate.clone());
                }
            }
            RDF_OBJECT => record.object = Some(q.object.clone()),
            DCTERMS_IS_PART_OF => record.graph = graph_from_term(&q.object),
            _ => {}
        }
    }

    // Every entry, creation or modification, applies from the activity's record lifetime
    // (`prov:startedAtTime`). The activity's `urn:tg:validFrom`/`validTo` copy is the
    // assertion's truth interval, never the entry's applicability (ADR-0005 item 2).
    let mut entries: HashMap<&str, Vec<FoldEntry<'_>>> = HashMap::new();
    for info in activity_info.values() {
        for (target, generated) in &info.entries {
            let Some(since) = info.started else {
                continue;
            };
            entries.entry(target).or_default().push(FoldEntry {
                since,
                order: info.order,
                generated: *generated,
            });
        }
    }

    let mut folded = Vec::new();
    for (assertion, record) in &records {
        let Some(entries) = entries.get(assertion) else {
            continue;
        };
        let latest = entries
            .iter()
            .filter(|entry| applies(entry))
            .max_by_key(|entry| (crate::model::canonical_instant(entry.since), entry.order));
        let (current, order) = latest.map_or((false, 0), |entry| (entry.generated, entry.order));
        let quad = match (
            record.subject.as_ref(),
            record.predicate.as_ref(),
            record.object.as_ref(),
            record.graph.as_ref(),
        ) {
            (Some(subject), Some(predicate), Some(object), Some(graph)) => node_from_term(subject)
                .map(|subject| {
                    Quad::new(subject, predicate.clone(), object.clone(), graph.clone())
                }),
            _ => None,
        };
        folded.push(FoldedAssertion {
            iri: (*assertion).to_owned(),
            current,
            order,
            quad,
        });
    }
    folded
}

fn in_prov_graph(q: &Quad) -> bool {
    q.graph_name == GraphName::NamedNode(nn(PROV_GRAPH))
}

fn push_statement(
    add: &mut Vec<Quad>,
    assertion: &str,
    quad: &Quad,
    actor: &str,
    activity: &str,
    valid_from: &str,
    valid_to: Option<&str>,
    trust: ExtractionTrust,
) {
    // ADR-0005: the truth interval lives on the assertion statement; the activity keeps a copy as
    // record metadata. Extraction trust is one literal per assertion.
    add.push(prov_quad(
        assertion,
        TG_VALID_FROM,
        typed(valid_from, XSD_DATETIME),
    ));
    if let Some(valid_to) = valid_to {
        add.push(prov_quad(
            assertion,
            TG_VALID_TO,
            typed(valid_to, XSD_DATETIME),
        ));
    }
    add.push(prov_quad(
        assertion,
        RDF_TYPE,
        Term::NamedNode(nn(RDF_STATEMENT)),
    ));
    add.push(prov_quad(
        assertion,
        RDF_SUBJECT,
        term_from_node(&quad.subject),
    ));
    add.push(prov_quad(
        assertion,
        RDF_PREDICATE,
        Term::NamedNode(quad.predicate.clone()),
    ));
    add.push(prov_quad(assertion, RDF_OBJECT, quad.object.clone()));
    add.push(prov_quad(
        assertion,
        DCTERMS_IS_PART_OF,
        graph_as_term(&quad.graph_name),
    ));
    add.push(prov_quad(
        assertion,
        PROV_ATTRIBUTED_TO,
        Term::NamedNode(nn(actor)),
    ));
    add.push(prov_quad(
        assertion,
        PROV_GENERATED_BY,
        Term::NamedNode(nn(activity)),
    ));
    add.push(prov_quad(
        assertion,
        TG_EXTRACTION_TRUST,
        simple(trust.as_str()),
    ));
}

fn push_activity(
    add: &mut Vec<Quad>,
    activity: &str,
    transform: &Transform<'_>,
    base: u64,
    version: u64,
    violations: &[Violation],
) {
    let assert_count = transform.assert.len() as u64;
    let retract_count = transform.retract.len() as u64;
    add.push(prov_quad(
        activity,
        RDF_TYPE,
        Term::NamedNode(nn(PROV_ACTIVITY)),
    ));
    add.push(prov_quad(
        activity,
        PROV_ASSOCIATED_WITH,
        Term::NamedNode(nn(transform.actor)),
    ));
    add.push(prov_quad(
        activity,
        PROV_STARTED,
        typed(transform.at, XSD_DATETIME),
    ));
    add.push(prov_quad(
        activity,
        TG_CLIENT_ID,
        simple(transform.client_id),
    ));
    add.push(prov_quad(activity, TG_BASE_VERSION, integer(base)));
    add.push(prov_quad(activity, TG_HEAD_VERSION, integer(version)));
    add.push(prov_quad(activity, TG_POLICY, simple(transform.policy)));
    add.push(prov_quad(activity, TG_ASSERT_COUNT, integer(assert_count)));
    add.push(prov_quad(
        activity,
        TG_RETRACT_COUNT,
        integer(retract_count),
    ));
    add.push(prov_quad(
        activity,
        TG_VALID_FROM,
        typed(transform.valid_from, XSD_DATETIME),
    ));
    if let Some(valid_to) = transform.valid_to {
        add.push(prov_quad(
            activity,
            TG_VALID_TO,
            typed(valid_to, XSD_DATETIME),
        ));
    }
    for violation in violations {
        let record = BlankNode::default();
        add.push(prov_quad(
            activity,
            TG_VIOLATION,
            Term::BlankNode(record.clone()),
        ));
        let subject = NamedOrBlankNode::BlankNode(record);
        add.push(prov_node_quad(
            subject.clone(),
            RDF_TYPE,
            Term::NamedNode(nn(TG_VIOLATION_TYPE)),
        ));
        add.push(prov_node_quad(
            subject.clone(),
            TG_SHAPE,
            simple(&violation.shape),
        ));
        add.push(prov_node_quad(
            subject,
            TG_DETAIL,
            simple(&violation.detail),
        ));
    }
}

fn prov_quad(subject: &str, predicate: &str, object: Term) -> Quad {
    Quad::new(
        nn(subject),
        nn(predicate),
        object,
        GraphName::NamedNode(nn(PROV_GRAPH)),
    )
}

fn prov_node_quad(subject: NamedOrBlankNode, predicate: &str, object: Term) -> Quad {
    Quad::new(
        subject,
        nn(predicate),
        object,
        GraphName::NamedNode(nn(PROV_GRAPH)),
    )
}

fn nn(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("transform vocabulary IRIs are valid")
}

fn simple(value: &str) -> Term {
    Term::Literal(Literal::new_simple_literal(value))
}

fn typed(value: &str, datatype: &str) -> Term {
    Term::Literal(Literal::new_typed_literal(value, nn(datatype)))
}

fn integer(value: u64) -> Term {
    typed(&value.to_string(), XSD_INTEGER)
}

fn term_from_node(subject: &NamedOrBlankNode) -> Term {
    match subject {
        NamedOrBlankNode::NamedNode(node) => Term::NamedNode(node.clone()),
        NamedOrBlankNode::BlankNode(node) => Term::BlankNode(node.clone()),
    }
}

fn node_from_term(term: &Term) -> Option<NamedOrBlankNode> {
    match term {
        Term::NamedNode(node) => Some(NamedOrBlankNode::NamedNode(node.clone())),
        Term::BlankNode(node) => Some(NamedOrBlankNode::BlankNode(node.clone())),
        Term::Literal(_) => None,
    }
}

fn graph_as_term(graph: &GraphName) -> Term {
    match graph {
        GraphName::NamedNode(node) => Term::NamedNode(node.clone()),
        GraphName::BlankNode(node) => Term::BlankNode(node.clone()),
        GraphName::DefaultGraph => Term::NamedNode(nn(DEFAULT_GRAPH)),
    }
}

fn graph_from_term(term: &Term) -> Option<GraphName> {
    match term {
        Term::NamedNode(node) if node.as_str() == DEFAULT_GRAPH => Some(GraphName::DefaultGraph),
        Term::NamedNode(node) => Some(GraphName::NamedNode(node.clone())),
        Term::BlankNode(node) => Some(GraphName::BlankNode(node.clone())),
        Term::Literal(_) => None,
    }
}

fn subject_iri(subject: &NamedOrBlankNode) -> Option<&str> {
    match subject {
        NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        NamedOrBlankNode::BlankNode(_) => None,
    }
}

/// `urn:assertion:` / `urn:activity:` identities use a 26-character Crockford-base32 ULID.
/// The 80 random bits come from the OS CSPRNG, so identities are collision-safe across processes.
fn mint_ulid() -> String {
    const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let millis = now.as_millis() & 0x0000_FFFF_FFFF_FFFF;
    let mut random = [0u8; 10];
    getrandom::fill(&mut random).expect("the OS CSPRNG is available");
    let tail = random
        .iter()
        .fold(0u128, |value, byte| (value << 8) | u128::from(*byte));
    let value = (millis << 80) | tail;

    let mut out = [0u8; 26];
    let mut bits = value;
    for byte in out.iter_mut().rev() {
        *byte = CROCKFORD[(bits & 0x1f) as usize];
        bits >>= 5;
    }
    String::from_utf8(out.to_vec()).expect("Crockford alphabet is ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minted_ulids_are_crockford_base32_and_unique() {
        let first = mint_ulid();
        let second = mint_ulid();
        assert_eq!(first.len(), 26);
        assert!(
            first
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'A'..=b'Z').contains(&b))
        );
        assert_ne!(first, second);
    }
}
