// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Smoke-binary test (ticket #36, acceptance criterion 5): the binary must open a temp redb,
//! commit one quad, reopen and read it back, and exit 0 only when that read-back succeeds.

use std::path::Path;
use std::process::Command;

#[test]
fn smoke_binary_commits_and_reads_back_across_reopen() {
    let dir = std::env::temp_dir().join(format!("ontograph-t36-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");

    let output = Command::new(env!("CARGO_BIN_EXE_smoke"))
        .arg(&dir)
        .output()
        .expect("smoke binary runs");

    assert!(
        output.status.success(),
        "smoke exited {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(
        dir_has_store_file(&dir),
        "smoke must create a durable redb store in {}",
        dir.display()
    );

    // A second run reopens the existing store; the committed quad must still be readable.
    let reopen = Command::new(env!("CARGO_BIN_EXE_smoke"))
        .arg(&dir)
        .output()
        .expect("smoke binary reruns");
    assert!(
        reopen.status.success(),
        "reopen failed: {}",
        String::from_utf8_lossy(&reopen.stderr)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn dir_has_store_file(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().any(|entry| entry.path().is_file()))
        .unwrap_or(false)
}
