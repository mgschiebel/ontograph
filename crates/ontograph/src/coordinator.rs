// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Per-store coordinator and stdio shim (service spec §10.2, ADR-0006, ticket #85).
//!
//! `ontograph <store-dir>` is a shim: it connects to the store's coordinator, starting one under
//! `flock(<runtime-dir>/coordinator.lock)` when no daemon answers. The shim never reconnects: a
//! daemon that goes away is a real EOF and a non-zero exit. The socket and lock live in a `0700`
//! runtime directory keyed by the canonical store path; the store is `0700` and the socket `0600`.
//! That separates users, not harnesses.
//!
//! The lock is keyed by the store *path*, not by the directory inode, and install/rollback hold it
//! across their swap. A start that races the swap therefore waits, then starts on the new snapshot;
//! it can never spawn a daemon for the directory being renamed to `.previous` (#85).

use crate::discover::DiscoverConfig;
use crate::install;
use crate::page::{PageConfig, PageStore};
use crate::response::{PAGE_CAP_BYTES, STATE_HANDLE_TTL_SECONDS};
use crate::store::{RedbStore, Store};
use crate::transport;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SOCKET_FILE: &str = "coordinator.sock";
/// Start lock beside the socket, keyed by the canonical store path so it stays put when the store
/// directory is renamed by an install swap.
const LOCK_FILE: &str = "coordinator.lock";
const PID_FILE: &str = "coordinator.pid";
/// Transient pointer in the store: the socket this store's coordinator is serving on. It lets
/// install/rollback find the owner even when they were not started with the same runtime-dir
/// environment as the shim (#85 follow-up). Removed on clean exit.
const RUNTIME_FILE: &str = "coordinator.runtime";
/// Bumped when the shim/daemon framing changes; a mismatch is a hard error, never a fallback.
const HANDSHAKE: &str = "ontograph-coordinator 1";
const MAX_CONNECTIONS: usize = 64;
const MAX_REQUESTS_PER_CONNECTION: usize = 10_000;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(300);
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// `ontograph <store-dir>`: join or start the store's coordinator and proxy stdio.
///
/// # Errors
/// A missing/bind-failing socket, a handshake mismatch, or coordinator death while connected.
pub fn shim(store: &Path) -> Result<(), Box<dyn std::error::Error>> {
    // Resolve the store path *without* creating it: the path is temporarily absent while an
    // install swaps, and creating a fresh empty directory there would break that rename.
    let store = store_key(store)?;
    let socket = socket_path(&store)?;
    let stream = match UnixStream::connect(&socket) {
        Ok(stream) => stream,
        Err(_) => start_daemon(&store, &socket)?,
    };
    let mut reader = BufReader::new(stream.try_clone()?);
    stream.set_read_timeout(Some(CONNECTION_TIMEOUT))?;
    let mut line = String::new();
    reader.read_line(&mut line)?;
    stream.set_read_timeout(None)?;
    if line.is_empty() {
        // The peer died before saying anything: a death, not a version mismatch.
        return Err(
            "coordinator exited before the handshake; the session is over and will not be replayed"
                .into(),
        );
    }
    if line.trim_end() != HANDSHAKE {
        return Err(format!(
            "coordinator handshake mismatch: expected {HANDSHAKE:?}, got {:?}",
            line.trim_end()
        )
        .into());
    }
    proxy(stream, reader)
}

/// The internal daemon entry point. It binds before the shim releases the start lock.
///
/// # Errors
/// A store or socket path failure, or a store that cannot be opened.
pub fn daemon(store: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let store = canonical_store(store)?;
    let socket = socket_path(&store)?;
    if UnixStream::connect(&socket).is_ok() {
        // Another coordinator already owns the store; this start lost a race.
        return Ok(());
    }
    // Open the store before advertising the socket: a locked or corrupt store fails the start
    // here, instead of leaving a bound socket that never answers.
    let backend = Arc::new(RedbStore::open(&store)?);
    let config = Arc::new(install::runtime_config(backend.as_ref(), &store)?);
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
    let pid_path = socket.with_file_name(PID_FILE);
    fs::write(&pid_path, std::process::id().to_string())?;
    fs::set_permissions(&pid_path, fs::Permissions::from_mode(0o600))?;
    let runtime_pointer = store.join(RUNTIME_FILE);
    fs::write(&runtime_pointer, socket.to_string_lossy().as_bytes())?;
    fs::set_permissions(&runtime_pointer, fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    let pages = Arc::new(Mutex::new(PageStore::new(PageConfig {
        page_bytes: PAGE_CAP_BYTES,
        ttl_seconds: STATE_HANDLE_TTL_SECONDS,
    })));
    let active = Arc::new(AtomicUsize::new(0));
    let idle = idle_timeout();
    let mut last = Instant::now();

    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                if active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                    // Bounded impact: shed the excess connection with a typed limit error, not a
                    // bare close the shim would report as a death.
                    shed(stream);
                    continue;
                }
                active.fetch_add(1, Ordering::SeqCst);
                last = Instant::now();
                let store = Arc::clone(&backend);
                let config = Arc::clone(&config);
                let pages = Arc::clone(&pages);
                let active = Arc::clone(&active);
                std::thread::spawn(move || {
                    let _guard = ActiveGuard(active);
                    let _ = serve_connection(stream, store.as_ref(), config.as_ref(), &pages);
                });
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if active.load(Ordering::SeqCst) == 0 && last.elapsed() >= idle {
                    // Remove our files while the listener is still ours: a successor started after
                    // this point creates its own socket and must not lose it to this process.
                    let _ = fs::remove_file(&socket);
                    let _ = fs::remove_file(&pid_path);
                    let _ = fs::remove_file(&runtime_pointer);
                    // Release the directory too, but only under the start lock: a starter or an
                    // install that holds it keeps the directory for its own socket.
                    if let Ok(Some(_start)) = lock_file(&lock_path(&socket), false) {
                        release_dir(&socket);
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Stop the store's coordinator before the store directory is swapped (install/rollback).
///
/// The target is whoever owns the socket, not the pid file: a daemon that has bound the socket but
/// not yet written its pid file is still stopped, and a socket with no listener is a stale file we
/// remove. Same-uid same-filesystem boundary: this is a local operator action, not a sandbox.
pub fn stop(store: &Path) -> io::Result<()> {
    if !store.exists() {
        return Ok(());
    }
    let store = store.canonicalize()?;
    let socket = match recorded_socket(&store) {
        Some(socket) => socket,
        None => socket_path(&store).map_err(|error| io::Error::other(error.to_string()))?,
    };
    let pid_path = socket.with_file_name(PID_FILE);
    let runtime_pointer = store.join(RUNTIME_FILE);
    let Ok(stream) = UnixStream::connect(&socket) else {
        // Nothing answers: a stale socket and pid are ours to remove.
        cleanup(&pid_path, &socket);
        let _ = fs::remove_file(&runtime_pointer);
        return Ok(());
    };
    let Some(pid) = peer_pid(&stream) else {
        return Err(io::Error::other(
            "coordinator socket peer has no credentials; refusing to swap the store under it",
        ));
    };
    drop(stream);
    if process_gone(pid) {
        // The peer exited after we connected: nothing owns the store. Wait for it to be reaped
        // before we report the stop done — see `wait_reaped`.
        if !wait_reaped(pid, STOP_WAIT) {
            return Err(io::Error::other(
                "coordinator exited but was not reaped; refusing to reuse the store",
            ));
        }
        cleanup(&pid_path, &socket);
        let _ = fs::remove_file(&runtime_pointer);
        return Ok(());
    }
    if !process_is_coordinator(pid, &store) {
        // It may have exited between the liveness and identity checks: re-check before refusing.
        if process_gone(pid) {
            if !wait_reaped(pid, STOP_WAIT) {
                return Err(io::Error::other(
                    "coordinator exited but was not reaped; refusing to reuse the store",
                ));
            }
            cleanup(&pid_path, &socket);
            let _ = fs::remove_file(&runtime_pointer);
            return Ok(());
        }
        return Err(io::Error::other(
            "coordinator socket names a process that is not this store's coordinator",
        ));
    }
    // SAFETY: a plain signal number; ESRCH is handled by the liveness poll.
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    if !wait_reaped(pid, STOP_WAIT) {
        return Err(io::Error::other("coordinator did not stop after SIGTERM"));
    }
    // Only unlink after the process is confirmed gone.
    cleanup(&pid_path, &socket);
    let _ = fs::remove_file(&runtime_pointer);
    Ok(())
}

/// Bounded wait for the daemon's socket and pid files to be cleaned up after a stop.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// Wait until `pid` has left the process table entirely: reaped, not merely a zombie. A zombie's
/// open files can still be closing, and the store's lock with them, so reopening the store the
/// instant it becomes one races the kernel's teardown (#85 flake: "Database already open").
fn wait_reaped(pid: i32, bound: Duration) -> bool {
    let deadline = Instant::now() + bound;
    loop {
        if !process_exists(pid) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The socket the store's live coordinator records for itself, if any.
fn recorded_socket(store: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(store.join(RUNTIME_FILE)).ok()?;
    let path = PathBuf::from(text.trim());
    (path.is_absolute() && path.file_name().is_some()).then_some(path)
}

fn cleanup(pid_path: &Path, socket: &Path) {
    let _ = fs::remove_file(pid_path);
    let _ = fs::remove_file(socket);
}

fn process_exists(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence/permission.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn process_is_coordinator(pid: i32, store: &Path) -> bool {
    if process_gone(pid) {
        return false;
    }
    let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args: Vec<&[u8]> = cmdline.split(|byte| *byte == 0).collect();
    // Compare raw path bytes: a non-UTF-8 store path must still match its own argv.
    let store = store.as_os_str().as_encoded_bytes();
    args.iter().any(|arg| *arg == b"__coordinator") && args.contains(&store)
}

/// A pid that no longer owns anything: gone, or a zombie its parent has not reaped yet. A zombie
/// answers signal 0 but cannot be serving a store.
fn process_gone(pid: i32) -> bool {
    if !process_exists(pid) {
        return true;
    }
    // An unreadable /proc cannot prove the process idle, so treat it as live and let the caller
    // fail closed rather than swap a store under it.
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    // `pid (comm) state ...`: the comm may contain spaces and parentheses, so split at the last.
    let Some((_, rest)) = stat.rsplit_once(')') else {
        return false;
    };
    rest.trim_start().starts_with('Z')
}

struct ActiveGuard(Arc<AtomicUsize>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn serve_connection(
    stream: UnixStream,
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    pages: &Mutex<PageStore>,
) -> io::Result<()> {
    if !same_uid(&stream) {
        return Ok(());
    }
    stream.set_read_timeout(Some(CONNECTION_TIMEOUT))?;
    stream.set_write_timeout(Some(CONNECTION_TIMEOUT))?;
    let mut writer = stream.try_clone()?;
    writeln!(writer, "{HANDSHAKE}")?;
    writer.flush()?;
    let reader = BufReader::new(stream);
    transport::serve_with_pages(
        store,
        config,
        pages,
        MAX_REQUESTS_PER_CONNECTION,
        reader,
        writer,
    )
}

fn proxy(
    mut stream: UnixStream,
    mut reader: BufReader<UnixStream>,
) -> Result<(), Box<dyn std::error::Error>> {
    let client_closed = Arc::new(AtomicBool::new(false));
    let closed = Arc::clone(&client_closed);
    std::thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        let _ = io::copy(&mut stdin, &mut stream);
        let _ = stream.shutdown(std::net::Shutdown::Write);
        closed.store(true, Ordering::SeqCst);
    });
    let mut stdout = io::stdout().lock();
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                stdout.write_all(line.as_bytes())?;
                stdout.flush()?;
            }
            // The harness closed stdin: the daemon's reset is the expected consequence.
            Err(_) if client_closed.load(Ordering::SeqCst) => break,
            // A reset, not an EOF, is how a killed daemon usually looks to the shim (ADR-0006:
            // the shim exits non-zero with a diagnostic, never a raw io error).
            Err(error) => {
                return Err(format!(
                    "coordinator exited; the session is over and will not be replayed ({error})"
                )
                .into());
            }
        }
    }
    if client_closed.load(Ordering::SeqCst) {
        // The harness closed stdin; the daemon's EOF is the expected consequence.
        Ok(())
    } else {
        Err("coordinator exited; the session is over and will not be replayed".into())
    }
}

fn start_daemon(store: &Path, socket: &Path) -> Result<UnixStream, Box<dyn std::error::Error>> {
    let _start = StartLock {
        _file: lock_at(socket)?,
        socket: socket.to_path_buf(),
    };
    // Re-probe under the lock: a starter that lost the race finds the bound socket here. A start
    // that races an install swap waited for the lock, so the store it now opens is the new one.
    if let Ok(stream) = UnixStream::connect(socket) {
        return Ok(stream);
    }
    let exe = std::env::current_exe()?;
    let mut child = Command::new(exe)
        .arg("__coordinator")
        .arg(store)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        if let Ok(stream) = UnixStream::connect(socket) {
            return Ok(stream);
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("coordinator exited during start ({status})").into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err(format!(
        "coordinator for {} did not start within {START_TIMEOUT:?}",
        store.display()
    )
    .into())
}

fn canonical_store(path: &Path) -> io::Result<PathBuf> {
    if !path.exists() {
        fs::create_dir_all(path)?;
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    path.canonicalize()
}

fn socket_path(store: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    socket_path_in(store, &runtime_base())
}

fn runtime_base() -> PathBuf {
    std::env::var_os("ONTOGRAPH_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn socket_path_in(store: &Path, base: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let socket = runtime_dir(store, base)?.join(SOCKET_FILE);
    if socket.as_os_str().as_encoded_bytes().len() >= 107 {
        return Err(format!(
            "coordinator socket path is too long ({} bytes, sun_path limit 107): {}",
            socket.as_os_str().as_encoded_bytes().len(),
            socket.display()
        )
        .into());
    }
    Ok(socket)
}

fn runtime_dir(store: &Path, base: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let uid = euid();
    let mut digest = Sha256::new();
    digest.update(store.as_os_str().as_encoded_bytes());
    let mut hash = String::with_capacity(64);
    for byte in digest.finalize() {
        hash.push_str(&format!("{byte:02x}"));
    }
    let per_uid = base.join(format!("ontograph-{uid}"));
    // The root is operator-provided (an XDG runtime dir or the test's temp dir) and may be created;
    // only the directories this service creates beneath it are owner- and mode-checked.
    fs::create_dir_all(base)?;
    ensure_private_dir(&per_uid, uid)?;
    let dir = per_uid.join(&hash[..16]);
    ensure_private_dir(&dir, uid)?;
    Ok(dir)
}

fn euid() -> u32 {
    // SAFETY: `geteuid` has no preconditions.
    unsafe { libc::geteuid() }
}

/// Create the directory if absent and refuse anything that is not a `0700` directory owned by us:
/// a symlink or a squatted path fails closed instead of redirecting the socket. With the `/tmp`
/// fallback a squatter can still make a start fail, never redirect it.
fn ensure_private_dir(dir: &Path, uid: u32) -> io::Result<()> {
    match fs::create_dir(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(dir)?;
    if !metadata.is_dir() {
        return Err(io::Error::other(format!(
            "runtime directory {} is not a directory",
            dir.display()
        )));
    }
    if metadata.uid() != uid {
        return Err(io::Error::other(format!(
            "runtime directory {} is not owned by uid {uid}",
            dir.display()
        )));
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// The store's identity for the runtime lock and socket: its canonical path. A store that does not
/// exist yet (first install) resolves through its nearest existing ancestor without creating it.
fn store_key(path: &Path) -> io::Result<PathBuf> {
    if let Ok(canonical) = path.canonicalize() {
        return Ok(canonical);
    }
    let name = path.file_name().ok_or_else(|| {
        io::Error::other(format!("store path {} has no file name", path.display()))
    })?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(store_key(parent)?.join(name))
}

fn lock_at(socket: &Path) -> io::Result<File> {
    lock_file(&lock_path(socket), true)?.ok_or_else(|| io::Error::other("start lock unavailable"))
}

fn lock_path(socket: &Path) -> PathBuf {
    socket.with_file_name(LOCK_FILE)
}

/// Take (or wait for) the start lock, retrying when the file was unlinked or replaced under us: a
/// lock held on a stale inode excludes nobody, and a released directory takes its lock file with it.
fn lock_file(path: &Path, wait: bool) -> io::Result<Option<File>> {
    let uid = euid();
    for _ in 0..8 {
        // A released directory is gone, including the file we are about to open.
        if let Some(dir) = path.parent() {
            ensure_private_dir(dir, uid)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        let flags = if wait {
            libc::LOCK_EX
        } else {
            libc::LOCK_EX | libc::LOCK_NB
        };
        // SAFETY: the fd is owned by `file` for the duration of the call.
        if unsafe { libc::flock(file.as_raw_fd(), flags) } != 0 {
            let error = io::Error::last_os_error();
            return match error.kind() {
                io::ErrorKind::WouldBlock => Ok(None),
                _ => Err(error),
            };
        }
        if same_file(&file, path) {
            return Ok(Some(file));
        }
    }
    Err(io::Error::other(
        "the start lock was replaced repeatedly; refusing to start",
    ))
}

/// Whether the locked descriptor still names the file at `path`: same inode, same device. If it was
/// unlinked, the caller opens a fresh one and locks that instead.
fn same_file(file: &File, path: &Path) -> bool {
    match (file.metadata(), fs::symlink_metadata(path)) {
        (Ok(held), Ok(current)) => held.ino() == current.ino() && held.dev() == current.dev(),
        _ => false,
    }
}

/// Remove a locked and unbound runtime directory: its start lock, then the directory itself. The
/// directory is a rendezvous, not state, so an empty one is litter; a non-empty one (a stale pid)
/// is left for a later start to reuse.
fn release_dir(socket: &Path) {
    let _ = fs::remove_file(lock_path(socket));
    if let Some(dir) = socket.parent() {
        let _ = fs::remove_dir(dir);
    }
}

/// The store's start lock, held by install/rollback across `stop` and the directory swap: a shim
/// that starts in that window blocks here and then starts against the new snapshot (#85).
pub struct StartLock {
    socket: PathBuf,
    _file: File,
}

/// Release the directory with the lock when nothing is bound in it. Under the lock a bound socket
/// means a live owner (the daemon binds before the starter releases the lock), and `stop` removes
/// the socket before a swap, so this only fires for a failed start or a finished install.
impl Drop for StartLock {
    fn drop(&mut self) {
        if !self.socket.exists() {
            release_dir(&self.socket);
        }
    }
}

/// Take the start lock without starting anything.
///
/// # Errors
/// A store path without a file name, or a runtime directory/lock that cannot be created or locked.
pub fn lock_start(store: &Path) -> io::Result<StartLock> {
    lock_start_in(store, &runtime_base())
}

/// The start lock in an explicit runtime root, bypassing the environment lookup.
///
/// # Errors
/// Same as [`lock_start`].
pub fn lock_start_in(store: &Path, runtime_root: &Path) -> io::Result<StartLock> {
    let socket = socket_path_in(&store_key(store)?, runtime_root)
        .map_err(|error| io::Error::other(error.to_string()))?;
    Ok(StartLock {
        _file: lock_at(&socket)?,
        socket,
    })
}

/// Shed a connection beyond the cap, still speaking the handshake so the shim reports a typed
/// limit error rather than a protocol mismatch.
fn shed(mut stream: UnixStream) {
    let _ = writeln!(stream, "{HANDSHAKE}");
    let _ = writeln!(
        stream,
        "{}",
        transport::busy_reply(
            serde_json::Value::Null,
            "coordinator at connection capacity; no request was served",
        )
    );
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

fn idle_timeout() -> Duration {
    std::env::var("ONTOGRAPH_IDLE_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map(Duration::from_secs)
        .unwrap_or(Duration::from_secs(30))
}

#[cfg(target_os = "linux")]
fn peer_credentials(stream: &UnixStream) -> Option<libc::ucred> {
    // SAFETY: `ucred` is a plain C struct of integers; zero is a valid initial value.
    let mut credentials: libc::ucred = unsafe { std::mem::zeroed() };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: the fd is live and the size matches `ucred`.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut credentials as *mut libc::ucred as *mut libc::c_void,
            &mut length,
        )
    };
    (result == 0).then_some(credentials)
}

#[cfg(target_os = "linux")]
fn same_uid(stream: &UnixStream) -> bool {
    peer_credentials(stream)
        .is_some_and(|credentials| credentials.uid == unsafe { libc::geteuid() })
}

#[cfg(not(target_os = "linux"))]
fn same_uid(_stream: &UnixStream) -> bool {
    // The release targets Linux; other Unix builds keep the filesystem boundary only.
    true
}

/// The pid of the process on the other end of the socket (#85): what `stop` targets, so a daemon
/// that has bound but not yet written its pid file is still stopped.
#[cfg(target_os = "linux")]
fn peer_pid(stream: &UnixStream) -> Option<i32> {
    peer_credentials(stream).map(|credentials| credentials.pid)
}

#[cfg(not(target_os = "linux"))]
fn peer_pid(_stream: &UnixStream) -> Option<i32> {
    None
}
