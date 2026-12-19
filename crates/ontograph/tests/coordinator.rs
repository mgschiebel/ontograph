#![cfg(target_os = "linux")]
// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only

//! #85: per-store coordinator and stdio shim (service spec §10.2, ADR-0006).
//!
//! These tests drive the shipped binary: `ontograph <store>` is the shim, and the daemon is
//! found through /proc. They pin one owner per store, the join path, slow-client isolation,
//! fail-fast daemon death, the permission boundary, and stdout/stderr discipline.

use ontograph::transport::StdioClient;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ontograph-t85-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_ontograph")
}

fn fixture_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn install(store: &Path) {
    install_with_runtime(store, None);
}

fn install_with_runtime(store: &Path, runtime: Option<&Path>) {
    install_pack(store, &fixture_pack(), runtime);
}

fn install_pack(store: &Path, pack: &Path, runtime: Option<&Path>) {
    let mut command = Command::new(binary());
    command.arg("install").arg(store).arg(pack);
    if let Some(runtime) = runtime {
        command.env("ONTOGRAPH_RUNTIME_DIR", runtime);
    }
    let output = command.output().expect("ontograph install runs");
    assert!(
        output.status.success(),
        "install failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

const SECOND_PACK_ID: &str = "ontograph-t64-second";
const THIRD_PACK_ID: &str = "ontograph-t64-third";

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("copy dir");
    for entry in fs::read_dir(from).expect("read fixture pack") {
        let entry = entry.expect("dir entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

/// A replacement snapshot: the fixture with a different entry set, so install swaps the graph
/// instead of refusing a same-entries rebind (ADR-0002).
fn second_pack(base: &Path) -> PathBuf {
    variant_pack(base, "second")
}

fn variant_pack(base: &Path, tag: &str) -> PathBuf {
    let dir = base.join(format!("pack-{tag}"));
    copy_tree(&fixture_pack(), &dir);

    let facts_path = dir.join("payloads/facts.ttl");
    let facts = fs::read_to_string(&facts_path)
        .expect("fixture facts")
        .replace(
            "fx:satisfies fx:requirement-1",
            "fx:satisfies fx:requirement-2",
        );
    fs::write(&facts_path, &facts).expect("rewrite facts");

    let manifest_path = dir.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("fixture manifest"))
            .expect("manifest JSON");
    manifest["pack"] = serde_json::json!(format!("ontograph-t64-{tag}"));
    manifest["packVersion"] = serde_json::json!("2");
    for entry in manifest["entries"]
        .as_array_mut()
        .expect("manifest entries")
    {
        let iri = entry["iri"]
            .as_str()
            .expect("entry IRI")
            .replace("t37", &format!("t64-{tag}"));
        entry["iri"] = serde_json::json!(iri);
        if entry["path"] == "payloads/facts.ttl" {
            entry["sha256"] = serde_json::json!(sha256_hex(facts.as_bytes()));
            entry["size"] = serde_json::json!(facts.len());
        }
    }
    let bytes = serde_json::to_vec_pretty(&manifest).expect("manifest bytes");
    fs::write(&manifest_path, &bytes).expect("write manifest");
    dir
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn shim_command(store: &Path, runtime: &Path) -> Command {
    let mut command = Command::new(binary());
    command
        .arg(store)
        .env("ONTOGRAPH_RUNTIME_DIR", runtime)
        .env("ONTOGRAPH_IDLE_SECONDS", "30");
    command
}

fn shim(store: &Path, runtime: &Path) -> StdioClient {
    let mut command = shim_command(store, runtime);
    StdioClient::spawn(&mut command).expect("the shim starts")
}

fn discover(client: &mut StdioClient) -> serde_json::Value {
    let result = client.discover().expect("server/discover over the shim");
    result["_meta"]["ontograph/manifest"].clone()
}

fn daemon_pids(store: &Path) -> Vec<u32> {
    let store = store.canonicalize().expect("store canonical");
    let needle = store.to_string_lossy();
    let mut pids = Vec::new();
    for entry in fs::read_dir("/proc").expect("proc") {
        let Ok(entry) = entry else { continue };
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(cmdline) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let cmdline = String::from_utf8_lossy(&cmdline);
        if cmdline.contains("__coordinator") && cmdline.contains(&*needle) {
            pids.push(pid);
        }
    }
    pids
}

fn find_socket(root: &Path) -> PathBuf {
    fn walk(dir: &Path) -> Option<PathBuf> {
        for entry in fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = walk(&path) {
                    return Some(found);
                }
            } else if entry.file_name() == "coordinator.sock" {
                return Some(path);
            }
        }
        None
    }
    walk(root).expect("coordinator socket exists")
}

#[test]
fn sixteen_concurrent_starters_reach_exactly_one_daemon() {
    let temp = TempDir::new("race");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");

    let mut threads = Vec::new();
    for _ in 0..16 {
        let store = store.clone();
        let runtime = runtime.clone();
        threads.push(std::thread::spawn(move || {
            let mut client = shim(&store, &runtime);
            let manifest = discover(&mut client);
            manifest["pack"]["id"].as_str().map(str::to_owned)
        }));
    }
    for thread in threads {
        let id = thread.join().expect("starter thread joins");
        assert_eq!(id.as_deref(), Some("graph-rag-t37"));
    }
    let pids = daemon_pids(&store);
    assert_eq!(
        pids.len(),
        1,
        "exactly one coordinator owns the store: {pids:?}"
    );
}

#[test]
fn a_slow_client_does_not_serialise_a_fast_client() {
    let temp = TempDir::new("slow");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");

    let mut first = shim(&store, &runtime);
    discover(&mut first);

    // Hold one connection open with a partial request and no newline.
    let socket = find_socket(&runtime);
    let mut slow = UnixStream::connect(&socket).expect("connect to the coordinator");
    let mut handshake = String::new();
    BufReader::new(slow.try_clone().expect("clone"))
        .read_line(&mut handshake)
        .expect("handshake");
    assert!(handshake.starts_with("ontograph-coordinator"));
    slow.write_all(b"{\"jsonrpc\":\"2.0\"")
        .expect("partial frame");

    let started = Instant::now();
    let mut second = shim(&store, &runtime);
    discover(&mut second);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "a fast client is not queued behind a slow one: {:?}",
        started.elapsed()
    );
}

#[test]
fn daemon_death_is_a_non_zero_shim_exit_with_a_diagnostic() {
    let temp = TempDir::new("kill");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");

    let mut command = shim_command(&store, &runtime);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("shim spawns");
    let stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut client = StdioClient::new(BufReader::new(stdout), stdin);
    discover(&mut client);

    let pids = daemon_pids(&store);
    assert_eq!(pids.len(), 1);
    // SAFETY: a plain signal to a process this test started via the shim.
    unsafe {
        libc::kill(pids[0] as i32, libc::SIGKILL);
    }
    for _ in 0..100 {
        if daemon_pids(&store).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let reply = client.request("server/discover", serde_json::json!({}));
    assert!(
        reply.is_err(),
        "the shim does not answer after daemon death"
    );
    drop(client);
    let output = child.wait_with_output().expect("shim exits");
    assert!(
        !output.status.success(),
        "daemon death is a non-zero shim exit"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("coordinator exited"),
        "the diagnostic names the coordinator death: {stderr}"
    );
    assert!(
        output.stdout.is_empty(),
        "the shim never writes a protocol reply it does not have"
    );
}

#[test]
fn the_store_and_socket_are_permission_boundaries() {
    let temp = TempDir::new("perms");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    let mut client = shim(&store, &runtime);
    discover(&mut client);

    let mode = fs::metadata(&store)
        .expect("store metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o700, "the store directory is 0700");
    let socket = find_socket(&runtime);
    let mode = fs::metadata(&socket)
        .expect("socket metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "the coordinator socket is 0600");
    let mode = fs::metadata(socket.parent().expect("socket has a directory"))
        .expect("runtime directory metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o700, "the runtime directory is 0700");
}

#[test]
fn an_idle_coordinator_exits_and_leaves_no_socket() {
    let temp = TempDir::new("idle");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    {
        let mut command = shim_command(&store, &runtime);
        command.env("ONTOGRAPH_IDLE_SECONDS", "1");
        let mut client = StdioClient::spawn(&mut command).expect("the shim starts");
        discover(&mut client);
        assert_eq!(daemon_pids(&store).len(), 1, "a coordinator is running");
        assert!(
            find_socket_optional(&runtime).exists(),
            "the coordinator socket exists while it runs"
        );
    }
    for _ in 0..200 {
        if daemon_pids(&store).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        daemon_pids(&store).is_empty(),
        "the coordinator idles out after its last client"
    );
    assert!(
        !find_socket_optional(&runtime).exists(),
        "an idle exit removes its socket"
    );
    assert_eq!(
        runtime_dirs(&runtime).len(),
        1,
        "an idle exit releases the per-store runtime directory, leaving only the per-uid one"
    );
}

#[test]
fn a_failed_start_releases_its_runtime_directory() {
    let temp = TempDir::new("failed-start");
    let runtime = temp.path().join("run");
    // Not a store: a regular file where the store directory belongs, so the daemon exits during
    // start and the shim never connects.
    let store = temp.path().join("store");
    fs::write(&store, b"not a store").expect("write the file");
    let output = shim_command(&store, &runtime)
        .output()
        .expect("the shim runs");
    assert!(!output.status.success(), "a start that never binds fails");
    assert_eq!(
        runtime_dirs(&runtime).len(),
        1,
        "a failed start leaves no per-store runtime directory behind"
    );
}

#[test]
fn an_install_without_a_coordinator_releases_its_runtime_directory() {
    let temp = TempDir::new("install-dir");
    let store = temp.path().join("store");
    let runtime = temp.path().join("run");
    install_with_runtime(&store, Some(&runtime));
    assert_eq!(
        runtime_dirs(&runtime).len(),
        1,
        "an install that stops no coordinator leaves only the per-uid directory"
    );
}

fn runtime_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    fn walk(dir: &Path, dirs: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path.clone());
                walk(&path, dirs);
            }
        }
    }
    walk(root, &mut dirs);
    dirs
}

fn find_socket_optional(root: &Path) -> PathBuf {
    // A missing socket is the expected case here; report a non-existent path.
    let mut found = root.join("absent");
    fn walk(dir: &Path, found: &mut PathBuf) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, found);
            } else if entry.file_name() == "coordinator.sock" {
                *found = path;
            }
        }
    }
    walk(root, &mut found);
    found
}

#[test]
fn install_stops_a_live_coordinator_before_the_swap() {
    let temp = TempDir::new("install-live");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    let mut command = shim_command(&store, &runtime);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("shim spawns");
    let stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut client = StdioClient::new(BufReader::new(stdout), stdin);
    discover(&mut client);

    // Idempotent reinstall of the same pack: it must stop the old owner before rewriting state.
    install_with_runtime(&store, Some(&runtime));
    let reply = client.request("server/discover", serde_json::json!({}));
    assert!(reply.is_err(), "the old session does not survive the swap");
    drop(client);
    let _ = child.wait();

    let mut fresh = shim(&store, &runtime);
    let manifest = discover(&mut fresh);
    assert_eq!(manifest["pack"]["id"], "graph-rag-t37");
}

/// #85 residual 1: the start lock is keyed by the store path and lives beside the socket, so the
/// install swap neither moves it nor interrupts it. Install holds it across stop+swap; a shim that
/// starts in that window waits, then starts on the new snapshot.
#[test]
fn an_install_waits_for_the_start_lock_and_the_lock_never_moves_with_the_store() {
    let temp = TempDir::new("swap-lock");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");

    let held = ontograph::coordinator::lock_start_in(&store, &runtime).expect("the start lock");
    let store_for_install = store.clone();
    let runtime_for_install = runtime.clone();
    let installer = std::thread::spawn(move || {
        install_with_runtime(&store_for_install, Some(&runtime_for_install));
    });
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        !installer.is_finished(),
        "the install waits while the start lock is held"
    );

    drop(held);
    installer.join().expect("the install thread joins");
    assert!(
        !store.join("coordinator.lock").exists(),
        "no lock file is left inside the store snapshot"
    );

    let mut client = shim(&store, &runtime);
    let manifest = discover(&mut client);
    assert_eq!(manifest["pack"]["id"], "graph-rag-t37");
    let lock = find_socket(&runtime).with_file_name("coordinator.lock");
    assert!(lock.exists(), "the start lock lives beside the socket");
}

/// #85 residual 1: a shim start behind the held lock starts no owner, so it cannot bind the socket
/// to the directory that is being swapped out from under it.
#[test]
fn a_start_behind_the_held_lock_spawns_no_owner() {
    let temp = TempDir::new("start-lock");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");

    let held = ontograph::coordinator::lock_start_in(&store, &runtime).expect("the start lock");
    let store_for_shim = store.clone();
    let runtime_for_shim = runtime.clone();
    let starter = std::thread::spawn(move || shim(&store_for_shim, &runtime_for_shim));
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        daemon_pids(&store).is_empty(),
        "no coordinator starts while the start lock is held"
    );

    drop(held);
    let mut client = starter.join().expect("the starter thread joins");
    let manifest = discover(&mut client);
    assert_eq!(manifest["pack"]["id"], "graph-rag-t37");
}

/// #85 residual 1, replacement path: the swap itself holds the start lock, stops the live owner and
/// serves the new snapshot. An install that only idempotently reinstalled would not reach this code.
#[test]
fn a_replacement_install_waits_for_the_start_lock_and_swaps_under_it() {
    let temp = TempDir::new("replacement");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    let mut command = shim_command(&store, &runtime);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("shim spawns");
    let stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut client = StdioClient::new(BufReader::new(stdout), stdin);
    let manifest = discover(&mut client);
    assert_eq!(manifest["pack"]["id"], "graph-rag-t37");

    let second = second_pack(temp.path());
    let held = ontograph::coordinator::lock_start_in(&store, &runtime).expect("the start lock");
    let store_for_install = store.clone();
    let runtime_for_install = runtime.clone();
    let installer = std::thread::spawn(move || {
        install_pack(&store_for_install, &second, Some(&runtime_for_install));
    });
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        !installer.is_finished(),
        "a replacement install waits for the start lock before it stops the owner"
    );
    assert!(
        client
            .request("server/discover", serde_json::json!({}))
            .is_ok(),
        "the live owner still serves while the install waits: stop happens under the lock"
    );

    drop(held);
    installer.join().expect("install thread joins");

    let reply = client.request("server/discover", serde_json::json!({}));
    assert!(reply.is_err(), "the old session does not survive the swap");
    drop(client);
    let _ = child.wait();

    let mut fresh = shim(&store, &runtime);
    let manifest = discover(&mut fresh);
    assert_eq!(
        manifest["pack"]["id"], SECOND_PACK_ID,
        "a shim started after the swap serves the new snapshot"
    );
    assert!(
        store.with_file_name("store.previous").exists(),
        "the replacement keeps the previous snapshot"
    );
}

/// #85 residual 1, rollback path: it holds the same lock across its renames.
#[test]
fn a_rollback_waits_for_the_start_lock_and_restores_the_previous_snapshot() {
    let temp = TempDir::new("rollback");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    install_pack(&store, &second_pack(temp.path()), Some(&runtime));

    let mut command = shim_command(&store, &runtime);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("shim spawns");
    let stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut client = StdioClient::new(BufReader::new(stdout), stdin);
    let manifest = discover(&mut client);
    assert_eq!(manifest["pack"]["id"], SECOND_PACK_ID);

    let held = ontograph::coordinator::lock_start_in(&store, &runtime).expect("the start lock");
    let mut rollback = Command::new(binary());
    rollback
        .arg("rollback")
        .arg(&store)
        .env("ONTOGRAPH_RUNTIME_DIR", &runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut rollback = rollback.spawn().expect("rollback spawns");
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        rollback.try_wait().expect("poll rollback").is_none(),
        "a rollback waits for the start lock before it renames the store"
    );

    drop(held);
    let output = rollback.wait_with_output().expect("rollback exits");
    assert!(
        output.status.success(),
        "rollback failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let reply = client.request("server/discover", serde_json::json!({}));
    assert!(
        reply.is_err(),
        "the old session does not survive the rollback"
    );
    drop(client);
    let _ = child.wait();

    let mut fresh = shim(&store, &runtime);
    let manifest = discover(&mut fresh);
    assert_eq!(
        manifest["pack"]["id"], "graph-rag-t37",
        "the rollback restored the previous snapshot"
    );
}

/// #85 residual 1, stop path: the daemon binds its socket before it writes `coordinator.pid`, so a
/// pid-file lookup can miss a live owner. `stop` targets the socket's peer instead.
#[test]
fn install_stops_a_live_coordinator_whose_pid_file_is_missing() {
    let temp = TempDir::new("stop-no-pid");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    let mut client = shim(&store, &runtime);
    discover(&mut client);
    assert_eq!(daemon_pids(&store).len(), 1, "a coordinator is running");

    // Reproduce the bind→write-pid window, or an owner whose pid file was removed.
    let pid_path = find_socket(&runtime).with_file_name("coordinator.pid");
    fs::remove_file(&pid_path).expect("remove the pid file");

    // An idempotent reinstall still has to stop the owner; with a pid-file lookup it would fail on
    // the live redb handle instead.
    install_with_runtime(&store, Some(&runtime));
    let reply = client.request("server/discover", serde_json::json!({}));
    assert!(reply.is_err(), "the owner was stopped without a pid file");
    for _ in 0..100 {
        if daemon_pids(&store).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        daemon_pids(&store).is_empty(),
        "no owner survives the install"
    );
}

/// #85 review round 2/3: the lock is keyed by the canonical path, the rename acts on the literal
/// one, so a symlinked store would split those identities across the swap window. Install and
/// rollback refuse it — including the trailing-slash spelling, which path resolution follows.
#[test]
fn a_symlinked_store_path_is_refused_by_install_and_rollback() {
    let temp = TempDir::new("symlink-store");
    let real = temp.path().join("real-store");
    install(&real);
    let link = temp.path().join("store");
    std::os::unix::fs::symlink(&real, &link).expect("store symlink");
    let spelled = PathBuf::from(format!("{}/", link.display()));

    for verb in ["install", "rollback"] {
        for path in [&link, &spelled] {
            let mut command = Command::new(binary());
            command.arg(verb).arg(path);
            if verb == "install" {
                command.arg(fixture_pack());
            }
            let output = command.output().expect("ontograph runs");
            assert!(
                !output.status.success(),
                "{verb} on {} is refused",
                path.display()
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("is a symlink"),
                "{verb} names the reason: {stderr}"
            );
        }
    }

    // The real store was not displaced and still answers; the link still points at it.
    assert_eq!(fs::read_link(&link).expect("link target"), real);
    let runtime = temp.path().join("run");
    let mut client = shim(&real, &runtime);
    assert_eq!(discover(&mut client)["pack"]["id"], "graph-rag-t37");
    let mut through_link = shim(&link, &runtime);
    assert_eq!(
        discover(&mut through_link)["pack"]["id"],
        "graph-rag-t37",
        "a shim through the symlink serves the real store"
    );

    // A symlinked `.previous` would be renamed into the store path: rollback refuses it first.
    let precious = temp.path().join("precious");
    fs::create_dir_all(&precious).expect("precious directory");
    fs::write(precious.join("keep.txt"), b"keep").expect("precious file");
    let previous_link = temp.path().join("real-store.previous");
    std::os::unix::fs::symlink(&precious, &previous_link).expect("previous symlink");
    let output = Command::new(binary())
        .arg("rollback")
        .arg(&real)
        .output()
        .expect("rollback runs");
    assert!(!output.status.success(), "a symlinked .previous is refused");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("is a symlink"), "{stderr}");
    assert!(
        precious.join("keep.txt").exists(),
        "the refusal happens before any rename: the symlink target is untouched"
    );
}

/// #85 review round 3: `stop` identifies the coordinator by the raw bytes of its argv path, so a
/// non-UTF-8 store path must still match its own coordinator.
#[test]
fn a_non_utf8_store_path_stops_and_reinstalls() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let temp = TempDir::new("non-utf8");
    let store = temp.path().join(OsStr::from_bytes(b"store-\xff\xfe"));
    install(&store);
    let runtime = temp.path().join("run");
    let mut command = shim_command(&store, &runtime);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("shim spawns");
    let stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut client = StdioClient::new(BufReader::new(stdout), stdin);
    assert_eq!(discover(&mut client)["pack"]["id"], "graph-rag-t37");

    // The idempotent reinstall stops the live owner, which needs the argv comparison to succeed.
    install_with_runtime(&store, Some(&runtime));
    let reply = client.request("server/discover", serde_json::json!({}));
    assert!(
        reply.is_err(),
        "the coordinator on the raw-byte path was stopped"
    );
    drop(client);
    let _ = child.wait();
    let mut fresh = shim(&store, &runtime);
    assert_eq!(discover(&mut fresh)["pack"]["id"], "graph-rag-t37");
}

/// #85 residual 2: a symlink where the runtime directory belongs is refused, never followed.
#[test]
fn a_symlinked_runtime_directory_fails_closed() {
    let temp = TempDir::new("squat");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    fs::create_dir_all(&runtime).expect("runtime root");
    let uid = unsafe { libc::geteuid() };
    let squatted = runtime.join(format!("ontograph-{uid}"));
    std::os::unix::fs::symlink(temp.path(), &squatted).expect("squatted symlink");

    let mut command = shim_command(&store, &runtime);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = command.output().expect("the shim runs");
    assert!(
        !output.status.success(),
        "a squatted runtime directory is a start failure"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("not a directory"),
        "the diagnostic names the squat: {stderr}"
    );
    assert!(daemon_pids(&store).is_empty(), "no owner starts");
}

/// #85 residual 3: a connection shed at the cap gets the handshake and a typed limit error, not a
/// bare close the shim would report as a death.
#[test]
fn a_connection_over_the_cap_gets_a_typed_limit_error() {
    let temp = TempDir::new("cap");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    let mut first = shim(&store, &runtime);
    discover(&mut first);
    let socket = find_socket(&runtime);

    // The shim holds one of the 64 connections; fill the rest and let the daemon count them.
    let mut held = Vec::new();
    for _ in 0..63 {
        let stream = UnixStream::connect(&socket).expect("connect to the coordinator");
        let mut handshake = String::new();
        BufReader::new(stream.try_clone().expect("clone"))
            .read_line(&mut handshake)
            .expect("handshake");
        assert!(handshake.starts_with("ontograph-coordinator"));
        held.push(stream);
    }
    std::thread::sleep(Duration::from_millis(200));

    let shed = UnixStream::connect(&socket).expect("connect past the cap");
    let mut reader = BufReader::new(shed);
    let mut handshake = String::new();
    reader.read_line(&mut handshake).expect("handshake");
    assert!(handshake.starts_with("ontograph-coordinator"));
    let mut reply = String::new();
    reader.read_line(&mut reply).expect("limit reply");
    assert!(
        reply.contains("-32001"),
        "the shed connection gets a typed limit error: {reply:?}"
    );
}

fn pack_id_of(store_dir: &Path) -> String {
    let bytes = fs::read(store_dir.join("pack.json")).expect("pack.json");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("pack.json JSON");
    value["id"].as_str().expect("pack id").to_owned()
}

/// #85 follow-up: install finds the coordinator through the pointer the daemon leaves in the
/// store, so a different runtime-dir environment than the shim's still stops the owner.
#[test]
fn install_stops_a_coordinator_started_under_another_runtime_dir() {
    let temp = TempDir::new("other-runtime");
    let store = temp.path().join("store");
    install(&store);
    let runtime_a = temp.path().join("run-a");
    let runtime_b = temp.path().join("run-b");
    let mut command = shim_command(&store, &runtime_a);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("shim spawns");
    let stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut client = StdioClient::new(BufReader::new(stdout), stdin);
    assert_eq!(discover(&mut client)["pack"]["id"], "graph-rag-t37");

    // Same pack (idempotent reinstall) under a different runtime dir: it must still stop the owner.
    install_with_runtime(&store, Some(&runtime_b));
    let reply = client.request("server/discover", serde_json::json!({}));
    assert!(
        reply.is_err(),
        "the daemon under run-a was stopped although install ran with run-b"
    );
    drop(client);
    let _ = child.wait();

    let mut fresh = shim(&store, &runtime_a);
    assert_eq!(discover(&mut fresh)["pack"]["id"], "graph-rag-t37");
}

/// #85 follow-up: two installs racing each other serialise on the start lock; the second sees the
/// first's result and the snapshots line up (store and `.previous` are the two packs, never mixed).
#[test]
fn concurrent_installs_serialise_on_the_start_lock() {
    let temp = TempDir::new("install-race");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    let pack_two = variant_pack(temp.path(), "second");
    let pack_three = variant_pack(temp.path(), "third");

    let handles: Vec<_> = [pack_two, pack_three]
        .into_iter()
        .map(|pack| {
            let store = store.clone();
            let runtime = runtime.clone();
            std::thread::spawn(move || install_pack(&store, &pack, Some(&runtime)))
        })
        .collect();
    for handle in handles {
        handle.join().expect("install thread joins");
    }

    let store_id = pack_id_of(&store);
    let previous_id = pack_id_of(&store.with_file_name("store.previous"));
    assert_ne!(
        store_id, previous_id,
        "the two installs are distinct snapshots"
    );
    for id in [&store_id, &previous_id] {
        assert!(
            id == SECOND_PACK_ID || id == THIRD_PACK_ID,
            "store and .previous are the two racing packs: {store_id} / {previous_id}"
        );
    }
    let mut fresh = shim(&store, &runtime);
    assert_eq!(discover(&mut fresh)["pack"]["id"], store_id);
}
