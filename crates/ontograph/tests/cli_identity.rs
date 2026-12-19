// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! The binary's identity surface: `--version`, `--help` and unknown flags.
//!
//! Before 0.1.0 any argument was a store path, so `ontograph --version` created a directory
//! named `--version` and exited 0. These tests pin the public behaviour: identity flags print and
//! exit without touching the filesystem, and an unknown flag is a usage error.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ontograph-cli-identity-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ontograph"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn ontograph")
}

fn assert_no_store_created(dir: &Path, name: &str) {
    assert!(
        !dir.join(name).exists(),
        "{name} must not be created when it is an identity flag"
    );
    assert_eq!(
        std::fs::read_dir(dir).expect("temp dir").count(),
        0,
        "an identity flag must not write into the working directory"
    );
}

#[test]
fn version_prints_the_package_version_and_exits_zero() {
    let dir = TempDir::new();
    for flag in ["--version", "-V"] {
        let output = run(dir.path(), &[flag]);
        assert!(output.status.success(), "{flag} must exit 0");
        let stdout = String::from_utf8(output.stdout).expect("utf8");
        assert_eq!(
            stdout.trim(),
            format!("ontograph {}", env!("CARGO_PKG_VERSION")),
            "{flag} prints the binary name and the package version"
        );
        assert_no_store_created(dir.path(), flag);
    }
}

#[test]
fn help_prints_usage_and_exits_zero() {
    let dir = TempDir::new();
    for flag in ["--help", "-h"] {
        let output = run(dir.path(), &[flag]);
        assert!(output.status.success(), "{flag} must exit 0");
        let stdout = String::from_utf8(output.stdout).expect("utf8");
        assert!(
            stdout.contains("usage: ontograph <store-dir>"),
            "{flag} prints the command shapes: {stdout}"
        );
        assert_no_store_created(dir.path(), flag);
    }
}

#[test]
fn an_unknown_flag_is_a_usage_error() {
    let dir = TempDir::new();
    let output = run(dir.path(), &["--nope"]);
    assert_eq!(output.status.code(), Some(2), "unknown flags exit 2");
    let stderr = String::from_utf8(output.stderr).expect("utf8");
    assert!(stderr.contains("usage: ontograph"), "{stderr}");
    assert_no_store_created(dir.path(), "--nope");
}
