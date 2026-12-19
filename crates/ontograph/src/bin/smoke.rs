// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Smoke binary (ticket #36, acceptance criterion 5).
//!
//! Contract: `smoke <dir>` opens (or creates) a redb store in `<dir>`, commits one quad, reopens
//! the store and reads the quad back. Exit code 0 only when the read-back succeeds; nonzero
//! otherwise.

use ontograph::model::{GraphName, NamedNode, Quad};
use ontograph::store::{RedbStore, Store, TransformRequest};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(dir) = std::env::args().nth(1) else {
        eprintln!("usage: smoke <store-dir>");
        return ExitCode::from(2);
    };
    match run(Path::new(&dir)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("smoke: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let quad = Quad::new(
        NamedNode::new("urn:ex:smoke-subject")?,
        NamedNode::new("urn:ex:smoke-predicate")?,
        NamedNode::new("urn:ex:smoke-object")?,
        GraphName::DefaultGraph,
    );

    let store = RedbStore::open(dir)?;
    let head = store.commit_version()?;
    // A fresh id per run keeps reruns idempotent without tripping the transform-id check.
    let transform_id = format!("smoke-{head}");
    store.commit_transform(&TransformRequest {
        add: std::slice::from_ref(&quad),
        retract: &[],
        expected_head: Some(head),
        transform_id: &transform_id,
    })?;
    drop(store);

    let reopened = RedbStore::open(dir)?;
    if !reopened.snapshot()?.contains(&quad)? {
        return Err("the committed quad did not survive reopen".into());
    }
    println!("smoke: committed and read back {quad}");
    Ok(())
}
