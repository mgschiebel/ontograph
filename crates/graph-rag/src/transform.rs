//! Transform primitive (ticket #43): atomic, versioned, idempotent writes.
//!
//! One `commit_transform` carries the data quads and the provenance record. Assertion identity is
//! RDF 1.1 `rdf:Statement` reification in `urn:graph:provenance` (ADR-0003): a retraction or a
//! reverse is a dated `prov:invalidated` / `prov:generated` annotation on a new activity, and a
//! data quad is never deleted. `current_quads` folds those entries for a read time.

use crate::model::{GraphName, Literal, NamedNode, Quad, Term};
use crate::policy::{PolicyHook, PolicyOutcome, Violation};
use crate::store::{Store, StoreError, TransformRequest};
use oxrdf::NamedOrBlankNode;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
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

// #30's interim `urn:tg:` fields; #32 settles the final vocabulary.
const TG_CLIENT_ID: &str = "urn:tg:clientId";
const TG_BASE_VERSION: &str = "urn:tg:baseVersion";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";
const TG_POLICY: &str = "urn:tg:policy";
const TG_ASSERT_COUNT: &str = "urn:tg:assertCount";
const TG_RETRACT_COUNT: &str = "urn:tg:retractCount";
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";

const PROV_GRAPH: &str = "urn:graph:provenance";
const DEFAULT_GRAPH: &str = "urn:graph:default";

/// One transform: the new assertions, the assertions to retract, and those to reinstate.
pub struct Transform<'a> {
    pub actor: &'a str,
    pub client_id: &'a str,
    pub expected_head: Option<u64>,
    pub policy: &'a str,
    /// `prov:startedAtTime`; also the `since` of every generated/invalidated entry.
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
pub fn commit<S: Store>(
    store: &S,
    policy: &dyn PolicyHook,
    transform: &Transform<'_>,
) -> Result<Committed, TransformError> {
    let checked = TransformRequest {
        add: transform.assert,
        retract: &[],
        expected_head: transform.expected_head,
        transform_id: transform.client_id,
    };
    match policy.check(&checked) {
        PolicyOutcome::Reject(violations) => return Err(TransformError::Rejected(violations)),
        PolicyOutcome::Allow | PolicyOutcome::Warn(_) => {}
    }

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
        push_statement(&mut add, &assertion, quad, transform.actor, &activity);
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

    push_activity(
        &mut add,
        &activity,
        transform,
        base,
        version,
        transform.assert.len() as u64,
        transform.retract.len() as u64,
    );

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

/// The state at `at`: for each assertion, its latest applicable entry by `since`, ties by commit
/// order. `generated` entries are current, `invalidated` entries stale. A data quad is current if
/// at least one of its assertions is current; provenance quads are not returned.
pub fn current_quads<S: Store>(store: &S, at: &str) -> Result<Vec<Quad>, TransformError> {
    let snapshot = store.snapshot().map_err(TransformError::Store)?;
    let quads = snapshot.quads().map_err(TransformError::Store)?;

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
    for q in &quads {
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
    for q in &quads {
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

    struct Entry<'a> {
        since: &'a str,
        order: u64,
        generated: bool,
    }

    let mut entries: HashMap<&str, Vec<Entry<'_>>> = HashMap::new();
    for info in activity_info.values() {
        let since = info.started.unwrap_or("");
        for (target, generated) in &info.entries {
            entries.entry(target).or_default().push(Entry {
                since,
                order: info.order,
                generated: *generated,
            });
        }
    }

    let mut current = Vec::new();
    for (assertion, record) in &records {
        let (Some(subject), Some(predicate), Some(object), Some(graph)) = (
            record.subject.as_ref(),
            record.predicate.as_ref(),
            record.object.as_ref(),
            record.graph.as_ref(),
        ) else {
            continue;
        };
        let Some(entries) = entries.get(assertion) else {
            continue;
        };
        let Some(latest) = entries
            .iter()
            .filter(|entry| entry.since <= at)
            .max_by_key(|entry| (entry.since, entry.order))
        else {
            continue;
        };
        if !latest.generated {
            continue;
        }
        let Some(subject) = node_from_term(subject) else {
            continue;
        };
        let quad = Quad::new(subject, predicate.clone(), object.clone(), graph.clone());
        if !current.contains(&quad) {
            current.push(quad);
        }
    }
    Ok(current)
}

fn push_statement(add: &mut Vec<Quad>, assertion: &str, quad: &Quad, actor: &str, activity: &str) {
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
}

fn push_activity(
    add: &mut Vec<Quad>,
    activity: &str,
    transform: &Transform<'_>,
    base: u64,
    version: u64,
    assert_count: u64,
    retract_count: u64,
) {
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
}

fn prov_quad(subject: &str, predicate: &str, object: Term) -> Quad {
    Quad::new(
        nn(subject),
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
fn mint_ulid() -> String {
    const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let millis = (now.as_millis() as u128) & 0x0000_FFFF_FFFF_FFFF;
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let seed = (now.subsec_nanos() as u64)
        ^ (u64::from(std::process::id()) << 32)
        ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let random =
        (splitmix64(seed) as u128) | ((splitmix64(seed ^ 0xDEAD_BEEF_CAFE_F00D) as u128) << 64);
    let value = (millis << 80) | (random & ((1u128 << 80) - 1));

    let mut out = [0u8; 26];
    let mut bits = value;
    for byte in out.iter_mut().rev() {
        *byte = CROCKFORD[(bits & 0x1f) as usize];
        bits >>= 5;
    }
    String::from_utf8(out.to_vec()).expect("Crockford alphabet is ASCII")
}

fn splitmix64(state: u64) -> u64 {
    let mut z = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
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
