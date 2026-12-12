//! Store contract tests (ticket #36, acceptance criterion 3): open → commit → snapshot
//! round-trip on the in-memory backend, plus the pinned-snapshot rule from service spec §4.2.

use graph_rag::model::{GraphName, NamedNode, Quad};
use graph_rag::store::{MemoryStore, Store, TransformRequest};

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

fn temp_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("graph-rag-t36-store-{}", std::process::id()))
}

#[test]
fn memory_backend_round_trips_open_commit_snapshot() {
    let dir = temp_dir();
    let store = MemoryStore::open(&dir).expect("memory store opens");
    assert_eq!(store.commit_version().expect("fresh head version"), 0);

    let commit = store
        .commit_transform(&TransformRequest {
            add: &[quad()],
            retract: &[],
            expected_head: Some(0),
            transform_id: "t1",
        })
        .expect("commit one quad");
    assert_eq!(commit.version, 1);

    let snapshot = store.snapshot().expect("snapshot opens");
    assert_eq!(snapshot.version().expect("pinned version"), 1);
    assert_eq!(snapshot.len().expect("snapshot length"), 1);
    assert!(
        snapshot.contains(&quad()).expect("snapshot contains"),
        "the committed quad is visible in the snapshot"
    );
    assert_eq!(snapshot.quads().expect("snapshot quads"), vec![quad()]);
}

#[test]
fn committed_versions_are_monotonic() {
    let store = MemoryStore::open(&temp_dir()).expect("memory store opens");

    for (expected_head, transform_id, expected_version) in
        [(Some(0), "t1", 1), (Some(1), "t2", 2), (Some(2), "t3", 3)]
    {
        let commit = store
            .commit_transform(&TransformRequest {
                add: &[quad()],
                retract: &[],
                expected_head,
                transform_id,
            })
            .expect("each transform commits");
        assert_eq!(commit.version, expected_version);
        assert_eq!(store.commit_version().expect("head"), expected_version);
    }
}

#[test]
fn snapshot_is_pinned_at_its_commit_version() {
    let store = MemoryStore::open(&temp_dir()).expect("memory store opens");
    store
        .commit_transform(&TransformRequest {
            add: &[quad()],
            retract: &[],
            expected_head: Some(0),
            transform_id: "t1",
        })
        .expect("first commit");

    let pinned = store.snapshot().expect("snapshot opens");
    assert_eq!(pinned.version().expect("pinned version"), 1);

    store
        .commit_transform(&TransformRequest {
            add: &[other_quad()],
            retract: &[],
            expected_head: Some(1),
            transform_id: "t2",
        })
        .expect("second commit");

    assert_eq!(pinned.version().expect("pinned version"), 1);
    assert_eq!(pinned.len().expect("pinned length"), 1);
    assert_eq!(
        store
            .snapshot()
            .expect("fresh snapshot")
            .len()
            .expect("head length"),
        2
    );
}
