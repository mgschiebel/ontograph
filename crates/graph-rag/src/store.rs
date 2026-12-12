//! Store contract (service spec §4.2): open, commit_version, commit_transform, snapshot.
//!
//! `MemoryStore` is our service-level, versioned test double: slices test against it without
//! redb. It implements the whole contract, including `commit_transform`, because it is the
//! service's own backend, not Oxigraph's. Service spec §4.2 saying "memory refuses
//! `commit_transform`" refers to **upstream Oxigraph's** Memory/RocksDB backends; their
//! `commit_transform` cannot allocate versions. `MemoryStore` can, so it is usable for tests.
//!
//! `RedbStore` is the durable backend: the vendored Oxigraph 0.5.14 fork's redb adapter
//! (ADR-0001). Both implement the same trait, so callers never depend on the backend.

use crate::model::Quad;
use oxigraph::storage::StorageError;
use oxigraph::storage::numeric_encoder::Decoder;
use oxigraph::storage::redb::RedbStorage;
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug)]
pub enum StoreError {
    /// The backend cannot provide the requested capability (e.g. commit versions).
    Unsupported(&'static str),
    /// CAS lost: `expected_head` was not the current head.
    Stale { expected: u64, actual: u64 },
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
///
/// The view is materialised when the snapshot is taken, so later commits cannot leak into it.
pub struct Snapshot {
    version: u64,
    quads: Vec<Quad>,
}

impl Snapshot {
    fn new(version: u64, quads: Vec<Quad>) -> Self {
        Self { version, quads }
    }

    pub fn version(&self) -> Result<u64, StoreError> {
        Ok(self.version)
    }

    pub fn len(&self) -> Result<usize, StoreError> {
        Ok(self.quads.len())
    }

    pub fn contains(&self, quad: &Quad) -> Result<bool, StoreError> {
        Ok(self.quads.contains(quad))
    }

    pub fn quads(&self) -> Result<Vec<Quad>, StoreError> {
        Ok(self.quads.clone())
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

struct MemoryState {
    head: u64,
    quads: Vec<Quad>,
    transforms: std::collections::HashSet<String>,
}

/// In-memory backend for slice tests; no durability, no redb.
///
/// It is versioned and honours CAS and transform-id uniqueness, so the contract can be tested
/// without a disk store. See the module docs on why it differs from upstream Oxigraph Memory.
pub struct MemoryStore {
    state: Mutex<MemoryState>,
}

impl Store for MemoryStore {
    fn open(_path: &Path) -> Result<Self, StoreError> {
        Ok(Self {
            state: Mutex::new(MemoryState {
                head: 0,
                quads: Vec::new(),
                transforms: std::collections::HashSet::new(),
            }),
        })
    }

    fn commit_version(&self) -> Result<u64, StoreError> {
        Ok(self.lock()?.head)
    }

    fn commit_transform(&self, request: &TransformRequest<'_>) -> Result<Commit, StoreError> {
        let mut state = self.lock()?;
        if let Some(expected) = request.expected_head
            && expected != state.head
        {
            return Err(StoreError::Stale {
                expected,
                actual: state.head,
            });
        }
        if state.transforms.contains(request.transform_id) {
            return Err(StoreError::DuplicateTransform(request.transform_id.to_owned()));
        }
        // Retract before add, matching the durable adapter: a quad in both lists ends up present.
        for quad in request.retract {
            state.quads.retain(|existing| existing != quad);
        }
        for quad in request.add {
            if !state.quads.contains(quad) {
                state.quads.push(quad.clone());
            }
        }
        state.transforms.insert(request.transform_id.to_owned());
        state.head += 1;
        Ok(Commit { version: state.head })
    }

    fn snapshot(&self) -> Result<Snapshot, StoreError> {
        let state = self.lock()?;
        Ok(Snapshot::new(state.head, state.quads.clone()))
    }
}

impl MemoryStore {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, MemoryState>, StoreError> {
        self.state
            .lock()
            .map_err(|_| StoreError::Backend("memory store lock poisoned".into()))
    }
}

/// Durable backend: the vendored Oxigraph 0.5.14 redb adapter (ADR-0001).
pub struct RedbStore {
    inner: RedbStorage,
}

impl Store for RedbStore {
    fn open(path: &Path) -> Result<Self, StoreError> {
        Ok(Self {
            inner: RedbStorage::open(path).map_err(map_storage_error)?,
        })
    }

    fn commit_version(&self) -> Result<u64, StoreError> {
        self.inner.commit_version().map_err(map_storage_error)
    }

    fn commit_transform(&self, request: &TransformRequest<'_>) -> Result<Commit, StoreError> {
        let add: Vec<oxrdf::Quad> = request.add.iter().cloned().map(Into::into).collect();
        let retract: Vec<oxrdf::Quad> = request.retract.iter().cloned().map(Into::into).collect();
        self.inner
            .commit_transform(&add, &retract, request.expected_head, request.transform_id)
            .map(|version| Commit { version })
            .map_err(map_storage_error)
    }

    fn snapshot(&self) -> Result<Snapshot, StoreError> {
        let reader = self.inner.snapshot();
        let version = reader.commit_version().map_err(map_storage_error)?;
        let mut quads = Vec::new();
        for encoded in reader.quads() {
            let encoded = encoded.map_err(map_storage_error)?;
            quads.push(
                reader
                    .decode_quad(&encoded)
                    .map_err(map_storage_error)?
                    .into(),
            );
        }
        Ok(Snapshot::new(version, quads))
    }
}

/// The vendored adapter reports CAS/duplicate failures as text inside `StorageError::Other`
/// (service spec §4.2: typed errors are a build improvement, not a decision). Match its messages.
fn map_storage_error(error: StorageError) -> StoreError {
    let message = error.to_string();
    let message = message.strip_prefix("redb: ").unwrap_or(&message);
    if let Some(rest) = message.strip_prefix("commit version mismatch: expected ")
        && let Some((expected, actual)) = rest.split_once(", head is ")
        && let (Ok(expected), Ok(actual)) = (expected.parse(), actual.parse())
    {
        return StoreError::Stale { expected, actual };
    }
    if let Some(id) = message
        .strip_prefix("transform ")
        .and_then(|message| message.strip_suffix(" already applied"))
    {
        return StoreError::DuplicateTransform(id.to_owned());
    }
    StoreError::Backend(message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{GraphName, NamedNode};

    fn quad(s: &str) -> Quad {
        Quad::new(
            NamedNode::new(s).unwrap(),
            NamedNode::new("urn:ex:p").unwrap(),
            NamedNode::new("urn:ex:o").unwrap(),
            GraphName::DefaultGraph,
        )
    }

    fn request<'a>(
        add: &'a [Quad],
        retract: &'a [Quad],
        expected_head: Option<u64>,
        transform_id: &'a str,
    ) -> TransformRequest<'a> {
        TransformRequest {
            add,
            retract,
            expected_head,
            transform_id,
        }
    }

    #[test]
    fn memory_rejects_stale_cas_without_changing_head_or_quads() {
        let store = MemoryStore::open(Path::new(".")).unwrap();
        store
            .commit_transform(&request(&[quad("urn:ex:a")], &[], Some(0), "t1"))
            .unwrap();
        let stale = store
            .commit_transform(&request(&[quad("urn:ex:b")], &[], Some(0), "t2"))
            .unwrap_err();
        assert!(matches!(
            stale,
            StoreError::Stale {
                expected: 0,
                actual: 1
            }
        ));
        assert_eq!(store.commit_version().unwrap(), 1);
        assert_eq!(store.snapshot().unwrap().len().unwrap(), 1);
    }

    #[test]
    fn memory_rejects_duplicate_transform_id_without_duplicate_effects() {
        let store = MemoryStore::open(Path::new(".")).unwrap();
        store
            .commit_transform(&request(&[quad("urn:ex:a")], &[], Some(0), "t1"))
            .unwrap();
        let duplicate = store
            .commit_transform(&request(&[quad("urn:ex:b")], &[], Some(1), "t1"))
            .unwrap_err();
        assert!(matches!(duplicate, StoreError::DuplicateTransform(id) if id == "t1"));
        assert_eq!(store.commit_version().unwrap(), 1);
        assert_eq!(store.snapshot().unwrap().quads().unwrap(), vec![quad("urn:ex:a")]);
    }

    #[test]
    fn memory_retracts_and_adds_in_one_commit() {
        let store = MemoryStore::open(Path::new(".")).unwrap();
        let a = quad("urn:ex:a");
        let b = quad("urn:ex:b");
        store
            .commit_transform(&request(&[a.clone(), b.clone()], &[], Some(0), "t1"))
            .unwrap();
        store
            .commit_transform(&request(&[b.clone()], &[a], Some(1), "t2"))
            .unwrap();
        let snapshot = store.snapshot().unwrap();
        assert_eq!(snapshot.version().unwrap(), 2);
        assert_eq!(snapshot.quads().unwrap(), vec![b]);
    }

    #[test]
    fn redb_round_trips_and_enforces_cas_and_idempotency() {
        let dir = std::env::temp_dir().join(format!(
            "graph-rag-t36-store-unit-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = RedbStore::open(&dir).unwrap();
        let a = quad("urn:ex:a");
        let b = quad("urn:ex:b");
        let commit = store
            .commit_transform(&request(&[a.clone()], &[], Some(0), "t1"))
            .unwrap();
        assert_eq!(commit.version, 1);
        assert_eq!(
            store
                .commit_transform(&request(&[b.clone()], &[], Some(0), "t2"))
                .unwrap_err()
                .to_string(),
            "stale CAS: expected 0, actual 1"
        );
        assert!(matches!(
            store.commit_transform(&request(&[b.clone()], &[], Some(1), "t1")),
            Err(StoreError::DuplicateTransform(id)) if id == "t1"
        ));
        store
            .commit_transform(&request(&[b.clone()], &[a], Some(1), "t2"))
            .unwrap();
        drop(store);

        let reopened = RedbStore::open(&dir).unwrap();
        let snapshot = reopened.snapshot().unwrap();
        assert_eq!(snapshot.version().unwrap(), 2);
        assert_eq!(snapshot.quads().unwrap(), vec![b]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
