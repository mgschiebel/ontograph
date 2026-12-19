// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Store contract tests (service spec §4.2; tickets #36, #38): one foundation suite, run unchanged
//! against the in-memory test double and the durable redb backend, plus the pinned-snapshot rule
//! ("a reader pinned at version N cannot observe commit N+1").

use ontograph::model::{GraphName, NamedNode, Quad};
use ontograph::store::{Commit, MemoryStore, RedbStore, Store, TransformRequest};
use std::path::{Path, PathBuf};

fn quad() -> Quad {
    Quad::new(
        NamedNode::new("urn:ex:s").unwrap(),
        NamedNode::new("urn:ex:p").unwrap(),
        NamedNode::new("urn:ex:o").unwrap(),
        GraphName::DefaultGraph,
    )
}

fn other_quad() -> Quad {
    Quad::new(
        NamedNode::new("urn:ex:s").unwrap(),
        NamedNode::new("urn:ex:p").unwrap(),
        NamedNode::new("urn:ex:o2").unwrap(),
        GraphName::DefaultGraph,
    )
}

/// A clean per-test directory. Only the durable backend writes to it; `MemoryStore` ignores the path.
fn store_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ontograph-t38-contract-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn commit(
    store: &impl Store,
    add: &[Quad],
    retract: &[Quad],
    expected_head: u64,
    transform_id: &str,
) -> Commit {
    store
        .commit_transform(&TransformRequest {
            add,
            retract,
            expected_head: Some(expected_head),
            transform_id,
        })
        .expect("each transform commits")
}

/// Open → commit → snapshot, including a retraction that must land in the same version step.
fn round_trips<S: Store>(dir: &Path) {
    let store = S::open(dir).expect("store opens");
    assert_eq!(store.commit_version().expect("fresh head version"), 0);

    let first = commit(&store, &[quad()], &[], 0, "t1");
    assert_eq!(first.version, 1, "the first commit is version 1");

    let snapshot = store.snapshot().expect("snapshot opens");
    assert_eq!(snapshot.version().expect("pinned version"), 1);
    assert_eq!(snapshot.len().expect("snapshot length"), 1);
    assert!(
        snapshot.contains(&quad()).expect("snapshot contains"),
        "the committed quad is visible in the snapshot"
    );
    assert_eq!(
        snapshot.quads().expect("snapshot quads"),
        vec![quad()],
        "the snapshot returns exactly what was committed"
    );

    let second = commit(&store, &[other_quad()], &[quad()], 1, "t2");
    assert_eq!(second.version, 2);
    let fresh = store.snapshot().expect("snapshot opens");
    assert_eq!(fresh.version().expect("version"), 2);
    assert_eq!(
        fresh.quads().expect("quads"),
        vec![other_quad()],
        "retraction and addition land in one commit"
    );
}

fn versions_are_monotonic<S: Store>(dir: &Path) {
    let store = S::open(dir).expect("store opens");

    for (expected_head, transform_id, expected_version) in
        [(0, "t1", 1), (1, "t2", 2), (2, "t3", 3)]
    {
        let commit = commit(&store, &[quad()], &[], expected_head, transform_id);
        assert_eq!(commit.version, expected_version);
        assert_eq!(store.commit_version().expect("head"), expected_version);
    }
}

fn snapshot_stays_pinned<S: Store>(dir: &Path) {
    let store = S::open(dir).expect("store opens");
    commit(&store, &[quad()], &[], 0, "t1");

    let pinned = store.snapshot().expect("snapshot opens");
    assert_eq!(pinned.version().expect("pinned version"), 1);

    commit(&store, &[other_quad()], &[], 1, "t2");

    assert_eq!(
        pinned.version().expect("pinned version"),
        1,
        "a pinned reader keeps the version it was taken at"
    );
    assert_eq!(
        pinned.len().expect("pinned length"),
        1,
        "commit 2 is invisible to the pinned reader"
    );
    assert_eq!(pinned.quads().expect("pinned quads"), vec![quad()]);
    assert!(
        !pinned.contains(&other_quad()).expect("pinned contains"),
        "a reader pinned at version 1 cannot observe commit 2"
    );

    assert_eq!(store.commit_version().expect("head"), 2);
    assert_eq!(
        store
            .snapshot()
            .expect("fresh snapshot")
            .len()
            .expect("head length"),
        2
    );
}

#[test]
fn memory_backend_round_trips_open_commit_snapshot() {
    round_trips::<MemoryStore>(&store_dir("memory-round-trip"));
}

#[test]
fn redb_backend_round_trips_open_commit_snapshot() {
    let dir = store_dir("redb-round-trip");
    round_trips::<RedbStore>(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn committed_versions_are_monotonic() {
    versions_are_monotonic::<MemoryStore>(&store_dir("memory-monotonic"));
}

#[test]
fn redb_committed_versions_are_monotonic() {
    let dir = store_dir("redb-monotonic");
    versions_are_monotonic::<RedbStore>(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snapshot_is_pinned_at_its_commit_version() {
    snapshot_stays_pinned::<MemoryStore>(&store_dir("memory-pinned"));
}

#[test]
fn redb_snapshot_is_pinned_at_its_commit_version() {
    let dir = store_dir("redb-pinned");
    snapshot_stays_pinned::<RedbStore>(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}
