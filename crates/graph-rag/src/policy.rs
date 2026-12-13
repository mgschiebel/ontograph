//! Policy-hook contract (service spec §4.1/§4.4): shapes/policy are checked before a transform
//! commits. `fail` rejects the whole transform; `warn` commits and records the violation.

use crate::discover::PolicyMode;
use crate::model::Term;
use crate::query;
use crate::store::{Store, TransformRequest};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub shape: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyOutcome {
    Allow,
    Warn(Vec<Violation>),
    Reject(Vec<Violation>),
    /// The hook could not read its validation input; the transform must not commit.
    Fault(String),
}

impl PolicyOutcome {
    /// Whether the transform may commit: `warn` commits with a recorded violation, `reject` does not.
    pub fn may_commit(&self) -> bool {
        matches!(self, Self::Allow | Self::Warn(_))
    }
}

pub trait PolicyHook: Send + Sync {
    fn check(&self, request: &TransformRequest<'_>) -> PolicyOutcome;
}

/// The §4.4 undeclared-term policy over the installed pack's declarations: a strict install with
/// a `fail` transform policy rejects the whole transform; otherwise the violation is recorded.
pub struct DeclaredTerms<'a> {
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
    policy: &'a str,
}

impl<'a> DeclaredTerms<'a> {
    pub fn new(
        store: &'a (dyn Store + Send + Sync),
        mode: PolicyMode,
        policy: &'a str,
    ) -> Self {
        Self {
            store,
            mode,
            policy,
        }
    }
}

impl PolicyHook for DeclaredTerms<'_> {
    fn check(&self, request: &TransformRequest<'_>) -> PolicyOutcome {
        // The trust boundary fails closed: an unreadable validation input is never an allow.
        let quads = match self.store.snapshot().and_then(|snapshot| snapshot.quads()) {
            Ok(quads) => quads,
            Err(error) => return PolicyOutcome::Fault(error.to_string()),
        };
        let declared = query::declarations(&quads);
        let mut violations = Vec::new();
        for quad in request.add {
            let predicate = quad.predicate.as_str();
            if !query::is_builtin(predicate) && !declared.properties.contains(predicate) {
                violations.push(Violation {
                    shape: "undeclared-predicate".into(),
                    detail: format!("transform uses undeclared predicate <{predicate}>"),
                });
            }
            if predicate == RDF_TYPE
                && let Term::NamedNode(class) = &quad.object
                && !query::is_builtin(class.as_str())
                && !declared.classes.contains(class.as_str())
            {
                violations.push(Violation {
                    shape: "undeclared-class".into(),
                    detail: format!("transform uses undeclared class <{}>", class.as_str()),
                });
            }
        }
        if violations.is_empty() {
            PolicyOutcome::Allow
        } else if self.mode == PolicyMode::Strict && self.policy == "fail" {
            PolicyOutcome::Reject(violations)
        } else {
            PolicyOutcome::Warn(violations)
        }
    }
}
