//! Store contract (service spec §4.2): open, commit_version, commit_transform, snapshot.
//!
//! `MemoryStore` is the in-memory backend slices test against without redb. The durable backend
//! (vendored Oxigraph fork + redb, ADR-0001) implements the same trait.

use crate::model::Quad;
use std::path::Path;

#[derive(Debug)]
pub enum StoreError {
    /// The backend cannot provide the requested capability (e.g. commit versions).
    Unsupported(&'static str),
    /// CAS lost: `expected_head` was not the current head.
    Stale {
        expected: u64,
        actual: u64,
    },
    /// A transform id was already committed.
    DuplicateTransform(String),
    Backend(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "unsupported by this backend: {what}"),
            Self::Stale { expected, actual } => {
                write!(f, "stale CAS: expected {expected}, actual {actual}")
            }
            Self::DuplicateTransform(id) => write!(f, "duplicate transform id: {id}"),
            Self::Backend(message) => write!(f, "store backend error: {message}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Result of a committed transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Commit {
    pub version: u64,
}

/// One write request; effects plus the base version and idempotency key.
pub struct TransformRequest<'a> {
    pub add: &'a [Quad],
    pub retract: &'a [Quad],
    pub expected_head: Option<u64>,
    pub transform_id: &'a str,
}

/// Pinned read view: later commits are not visible to it.
pub struct Snapshot;

impl Snapshot {
    pub fn version(&self) -> Result<u64, StoreError> {
        unimplemented!("Store contract: Snapshot::version")
    }

    pub fn len(&self) -> Result<usize, StoreError> {
        unimplemented!("Store contract: Snapshot::len")
    }

    pub fn contains(&self, _quad: &Quad) -> Result<bool, StoreError> {
        unimplemented!("Store contract: Snapshot::contains")
    }

    pub fn quads(&self) -> Result<Vec<Quad>, StoreError> {
        unimplemented!("Store contract: Snapshot::quads")
    }
}

pub trait Store {
    fn open(path: &Path) -> Result<Self, StoreError>
    where
        Self: Sized;

    /// Current committed head version; the base a new transform CASes on.
    fn commit_version(&self) -> Result<u64, StoreError>;

    fn commit_transform(&self, request: &TransformRequest<'_>) -> Result<Commit, StoreError>;

    fn snapshot(&self) -> Result<Snapshot, StoreError>;
}

/// In-memory backend for slice tests; no durability, no redb.
pub struct MemoryStore;

impl Store for MemoryStore {
    fn open(_path: &Path) -> Result<Self, StoreError> {
        Ok(Self)
    }

    fn commit_version(&self) -> Result<u64, StoreError> {
        unimplemented!("MemoryStore: commit_version")
    }

    fn commit_transform(&self, _request: &TransformRequest<'_>) -> Result<Commit, StoreError> {
        unimplemented!("MemoryStore: commit_transform")
    }

    fn snapshot(&self) -> Result<Snapshot, StoreError> {
        unimplemented!("MemoryStore: snapshot")
    }
}
