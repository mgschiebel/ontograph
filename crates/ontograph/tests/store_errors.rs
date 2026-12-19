// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Typed store errors on the durable backend (ticket #38, service spec §4.2): callers match
//! `StoreError` variants, never error text. Covers stale CAS, duplicate transform id and a real
//! backend failure — each rejected request must leave the head and the quads untouched.

use ontograph::model::{GraphName, NamedNode, Quad};
use ontograph::store::{RedbStore, Store, StoreError, TransformRequest};
use std::path::PathBuf;

fn quad(node: &str) -> Quad {
    Quad::new(
        NamedNode::new(node).unwrap(),
        NamedNode::new("urn:ex:p").unwrap(),
        NamedNode::new("urn:ex:o").unwrap(),
        GraphName::DefaultGraph,
    )
}

fn store_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ontograph-t38-errors-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn redb_stale_cas_is_the_stale_variant_and_has_no_effects() {
    let dir = store_dir("stale");
    let store = RedbStore::open(&dir).expect("redb store opens");
    let a = quad("urn:ex:a");
    let b = quad("urn:ex:b");
    store
        .commit_transform(&TransformRequest {
            add: std::slice::from_ref(&a),
            retract: &[],
            expected_head: Some(0),
            transform_id: "t1",
        })
        .expect("first commit");

    let error = store
        .commit_transform(&TransformRequest {
            add: std::slice::from_ref(&b),
            retract: &[],
            expected_head: Some(0),
            transform_id: "t2",
        })
        .err()
        .expect("a transform on a stale head must be rejected");
    assert!(
        matches!(
            error,
            StoreError::Stale {
                expected: 0,
                actual: 1
            }
        ),
        "expected StoreError::Stale {{ expected: 0, actual: 1 }}, got {error:?}"
    );

    assert_eq!(
        store.commit_version().expect("head"),
        1,
        "the head did not move"
    );
    let snapshot = store.snapshot().expect("snapshot opens");
    assert_eq!(snapshot.quads().expect("quads"), vec![a]);
    assert!(
        !snapshot.contains(&b).expect("contains"),
        "the stale transform wrote nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn redb_duplicate_transform_id_is_the_duplicate_variant_and_has_no_effects() {
    let dir = store_dir("duplicate");
    let store = RedbStore::open(&dir).expect("redb store opens");
    let a = quad("urn:ex:a");
    let b = quad("urn:ex:b");
    store
        .commit_transform(&TransformRequest {
            add: std::slice::from_ref(&a),
            retract: &[],
            expected_head: Some(0),
            transform_id: "t1",
        })
        .expect("first commit");

    let error = store
        .commit_transform(&TransformRequest {
            add: std::slice::from_ref(&b),
            retract: &[],
            expected_head: Some(1),
            transform_id: "t1",
        })
        .err()
        .expect("a replayed transform id must be rejected");
    assert!(
        matches!(error, StoreError::DuplicateTransform(ref id) if id == "t1"),
        "expected StoreError::DuplicateTransform(\"t1\"), got {error:?}"
    );

    assert_eq!(
        store.commit_version().expect("head"),
        1,
        "the head did not move"
    );
    assert_eq!(
        store
            .snapshot()
            .expect("snapshot opens")
            .quads()
            .expect("quads"),
        vec![a],
        "the replayed transform left no duplicate effects"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn redb_backend_failure_is_the_backend_variant() {
    let dir = store_dir("open-failure");
    // A regular file where the store directory should be: the adapter cannot create the store in it.
    std::fs::write(&dir, b"not a store directory").expect("write blocking file");

    let error = RedbStore::open(&dir)
        .err()
        .expect("opening a regular file as a store directory must fail");
    assert!(
        matches!(error, StoreError::Backend(_)),
        "expected StoreError::Backend, got {error:?}"
    );
    let _ = std::fs::remove_file(&dir);
}
