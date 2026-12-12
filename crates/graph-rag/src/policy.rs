//! Policy-hook contract (service spec §4.1/§4.4): shapes/policy are checked before a transform
//! commits. `fail` rejects the whole transform; `warn` commits and records the violation.

use crate::store::TransformRequest;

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
}

impl PolicyOutcome {
    /// Whether the transform may commit: `warn` commits with a recorded violation, `reject` does not.
    pub fn may_commit(&self) -> bool {
        unimplemented!("Policy contract: PolicyOutcome::may_commit")
    }
}

pub trait PolicyHook: Send + Sync {
    fn check(&self, request: &TransformRequest<'_>) -> PolicyOutcome;
}
