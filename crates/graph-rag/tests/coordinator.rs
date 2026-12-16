#![cfg(target_os = "linux")]

//! #85: per-store coordinator and stdio shim (service spec §10.2, ADR-0006).
//!
//! These tests drive the shipped binary: `graph-rag <store>` is the shim, and the daemon is
//! found through /proc. They pin one owner per store, the join path, slow-client isolation,
//! fail-fast daemon death, the permission boundary, and stdout/stderr discipline.

use graph_rag::transport::StdioClient;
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
            std::env::temp_dir().join(format!("graph-rag-t85-{name}-{}-{n}", std::process::id()));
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
    env!("CARGO_BIN_EXE_graph-rag")
}

fn fixture_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn install(store: &Path) {
    install_with_runtime(store, None);
}

fn install_with_runtime(store: &Path, runtime: Option<&Path>) {
    let mut command = Command::new(binary());
    command.arg("install").arg(store).arg(fixture_pack());
    if let Some(runtime) = runtime {
        command.env("GRAPH_RAG_RUNTIME_DIR", runtime);
    }
    let output = command.output().expect("graph-rag install runs");
    assert!(
        output.status.success(),
        "install failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn shim_command(store: &Path, runtime: &Path) -> Command {
    let mut command = Command::new(binary());
    command
        .arg(store)
        .env("GRAPH_RAG_RUNTIME_DIR", runtime)
        .env("GRAPH_RAG_IDLE_SECONDS", "30");
    command
}

fn shim(store: &Path, runtime: &Path) -> StdioClient {
    let mut command = shim_command(store, runtime);
    StdioClient::spawn(&mut command).expect("the shim starts")
}

fn discover(client: &mut StdioClient) -> serde_json::Value {
    let result = client.discover().expect("server/discover over the shim");
    result["_meta"]["graph-rag/manifest"].clone()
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
    assert!(handshake.starts_with("graph-rag-coordinator"));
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
        command.env("GRAPH_RAG_IDLE_SECONDS", "1");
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

    let held = graph_rag::coordinator::lock_start_in(&store, &runtime).expect("the start lock");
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

    let held = graph_rag::coordinator::lock_start_in(&store, &runtime).expect("the start lock");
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

/// #85 residual 2: a symlink where the runtime directory belongs is refused, never followed.
#[test]
fn a_symlinked_runtime_directory_fails_closed() {
    let temp = TempDir::new("squat");
    let store = temp.path().join("store");
    install(&store);
    let runtime = temp.path().join("run");
    fs::create_dir_all(&runtime).expect("runtime root");
    let uid = unsafe { libc::geteuid() };
    let squatted = runtime.join(format!("graph-rag-{uid}"));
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
        assert!(handshake.starts_with("graph-rag-coordinator"));
        held.push(stream);
    }
    std::thread::sleep(Duration::from_millis(200));

    let shed = UnixStream::connect(&socket).expect("connect past the cap");
    let mut reader = BufReader::new(shed);
    let mut handshake = String::new();
    reader.read_line(&mut handshake).expect("handshake");
    assert!(handshake.starts_with("graph-rag-coordinator"));
    let mut reply = String::new();
    reader.read_line(&mut reply).expect("limit reply");
    assert!(
        reply.contains("-32001"),
        "the shed connection gets a typed limit error: {reply:?}"
    );
}
