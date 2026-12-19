// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Deterministic row ranking (service spec §3.3): validity, then recency, then specificity.
//!
//! Specificity is the owner's settled definition: a fact whose class or predicate sits deeper in
//! the graph's declared `rdfs:subClassOf` / `rdfs:subPropertyOf` chain ranks first. There is no
//! confidence score anywhere; the final tiebreak is the rendered row itself, not an invented
//! weight.

use crate::model::{Quad, Term};
use crate::response::Validity;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS_SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const RDFS_SUBPROPERTY: &str = "http://www.w3.org/2000/01/rdf-schema#subPropertyOf";

/// The ranking inputs carried by one row.
pub(crate) struct RankKey {
    /// The cited validity still has not lapsed at the read time.
    pub current: bool,
    /// The selected assertion's `prov:startedAtTime`; absent for a graph-level pack citation.
    pub asserted_at: Option<String>,
    /// Deepest declared ontology depth among the row's supporting quads.
    pub specificity: usize,
}

/// The declared class/property hierarchy, read from the data the query evaluated over.
#[derive(Default)]
pub(crate) struct Hierarchy {
    classes: HashMap<String, Vec<String>>,
    properties: HashMap<String, Vec<String>>,
}

impl Hierarchy {
    pub(crate) fn from_quads(quads: &[Quad]) -> Self {
        let mut hierarchy = Self::default();
        for quad in quads {
            let Term::NamedNode(parent) = &quad.object else {
                continue;
            };
            let Some(subject) = named_subject(&quad.subject) else {
                continue;
            };
            match quad.predicate.as_str() {
                RDFS_SUBCLASS => hierarchy
                    .classes
                    .entry(subject.to_owned())
                    .or_default()
                    .push(parent.as_str().to_owned()),
                RDFS_SUBPROPERTY => hierarchy
                    .properties
                    .entry(subject.to_owned())
                    .or_default()
                    .push(parent.as_str().to_owned()),
                _ => {}
            }
        }
        hierarchy
    }

    fn class_depth(&self, class: &str) -> usize {
        depth(class, &self.classes)
    }

    fn property_depth(&self, property: &str) -> usize {
        depth(property, &self.properties)
    }
}

/// The row's specificity: the deepest declared class (for `rdf:type`) or predicate in its support.
pub(crate) fn specificity(quads: &[Quad], hierarchy: &Hierarchy) -> usize {
    quads
        .iter()
        .map(|quad| {
            if quad.predicate.as_str() == RDF_TYPE {
                match &quad.object {
                    Term::NamedNode(class) => hierarchy.class_depth(class.as_str()),
                    _ => 0,
                }
            } else {
                hierarchy.property_depth(quad.predicate.as_str())
            }
        })
        .max()
        .unwrap_or(0)
}

/// A cited interval is current until its `to` bound is reached; an absent `to` never lapses.
/// A citation is current at `at` when `at` is inside its truth interval: not before `from`
/// (not yet valid) and not at/after `to` (lapsed). #55: a pinned read at a commit before a fact's
/// `validFrom` must not present it as current evidence.
pub(crate) fn is_current(validity: &Validity, at: &str) -> bool {
    let at = crate::model::canonical_instant(at);
    validity
        .from
        .as_deref()
        .is_none_or(|from| crate::model::canonical_instant(from) <= at)
        && validity
            .to
            .as_deref()
            .is_none_or(|to| at < crate::model::canonical_instant(to))
}

/// Validity first, then recency, then specificity. Callers append their own row tiebreak.
pub(crate) fn compare(left: &RankKey, right: &RankKey) -> Ordering {
    right
        .current
        .cmp(&left.current)
        .then_with(|| recency(&left.asserted_at, &right.asserted_at))
        .then_with(|| right.specificity.cmp(&left.specificity))
}

fn recency(left: &Option<String>, right: &Option<String>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => {
            crate::model::canonical_instant(right).cmp(&crate::model::canonical_instant(left))
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Longest declared chain above `term`; a cycle contributes no extra depth.
fn depth(term: &str, edges: &HashMap<String, Vec<String>>) -> usize {
    fn walk(term: &str, edges: &HashMap<String, Vec<String>>, seen: &mut HashSet<String>) -> usize {
        if !seen.insert(term.to_owned()) {
            return 0;
        }
        let best = edges
            .get(term)
            .into_iter()
            .flatten()
            .map(|parent| 1 + walk(parent, edges, seen))
            .max()
            .unwrap_or(0);
        seen.remove(term);
        best
    }
    walk(term, edges, &mut HashSet::new())
}

fn named_subject(subject: &oxrdf::NamedOrBlankNode) -> Option<&str> {
    match subject {
        oxrdf::NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        oxrdf::NamedOrBlankNode::BlankNode(_) => None,
    }
}
