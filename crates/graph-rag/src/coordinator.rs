//! Per-store coordinator and stdio shim (service spec §10.2, ADR-0006, ticket #85).
//!
//! `graph-rag <store-dir>` is a shim: it connects to the store's coordinator, starting one under
//! `flock(<store>/coordinator.lock)` when no daemon answers. The shim never reconnects: a daemon
//! that goes away is a real EOF and a non-zero exit. The socket lives in a `0700` runtime
//! directory; the store is `0700` and the socket `0600`. That separates users, not harnesses.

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
const LOCK_FILE: &str = "coordinator.lock";
/// Bumped when the shim/daemon framing changes; a mismatch is a hard error, never a fallback.
const HANDSHAKE: &str = "graph-rag-coordinator 1";
const MAX_CONNECTIONS: usize = 64;
const MAX_REQUESTS_PER_CONNECTION: usize = 10_000;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(300);
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// `graph-rag <store-dir>`: join or start the store's coordinator and proxy stdio.
///
/// # Errors
/// A missing/bind-failing socket, a handshake mismatch, or coordinator death while connected.
pub fn shim(store: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let store = canonical_store(store)?;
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
    let pid_path = socket.with_file_name("coordinator.pid");
    fs::write(&pid_path, std::process::id().to_string())?;
    fs::set_permissions(&pid_path, fs::Permissions::from_mode(0o600))?;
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
                    // Bounded impact: shed the excess connection, do not queue it forever.
                    drop(stream);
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
/// Same-uid same-filesystem boundary: this is a local operator action, not a sandbox.
pub fn stop(store: &Path) -> io::Result<()> {
    if !store.exists() {
        return Ok(());
    }
    let store = store.canonicalize()?;
    let socket = socket_path(&store).map_err(|error| io::Error::other(error.to_string()))?;
    let pid_path = socket.with_file_name("coordinator.pid");
    if let Ok(text) = fs::read_to_string(&pid_path)
        && let Ok(pid) = text.trim().parse::<i32>()
    {
        if process_exists(pid) {
            if !process_is_coordinator(pid, &store) {
                return Err(io::Error::other(
                    "coordinator pid file names a process that is not this store's coordinator",
                ));
            }
            // SAFETY: a plain signal number; ESRCH is handled by the liveness poll.
            unsafe {
                libc::kill(pid, libc::SIGTERM);
            }
            for _ in 0..100 {
                if !process_exists(pid) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            if process_exists(pid) {
                return Err(io::Error::other("coordinator did not stop after SIGTERM"));
            }
        }
        // Only unlink after the process is confirmed gone.
        let _ = fs::remove_file(&pid_path);
        let _ = fs::remove_file(&socket);
    }
    Ok(())
}

fn process_exists(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence/permission.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn process_is_coordinator(pid: i32, store: &Path) -> bool {
    if !process_exists(pid) {
        return false;
    }
    let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args: Vec<&[u8]> = cmdline.split(|byte| *byte == 0).collect();
    let store = store.to_string_lossy();
    args.iter().any(|arg| *arg == b"__coordinator")
        && args.iter().any(|arg| *arg == store.as_bytes())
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
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        stdout.write_all(line.as_bytes())?;
        stdout.flush()?;
    }
    if client_closed.load(Ordering::SeqCst) {
        // The harness closed stdin; the daemon's EOF is the expected consequence.
        Ok(())
    } else {
        Err("coordinator exited; the session is over and will not be replayed".into())
    }
}

fn start_daemon(store: &Path, socket: &Path) -> Result<UnixStream, Box<dyn std::error::Error>> {
    let lock_path = store.join(LOCK_FILE);
    let lock = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)?;
    fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o600))?;
    flock(&lock)?;
    // Re-probe under the lock: a starter that lost the race finds the bound socket here.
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

fn flock(file: &File) -> io::Result<()> {
    // SAFETY: the fd is owned by `file` for the duration of the call.
    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn canonical_store(path: &Path) -> io::Result<PathBuf> {
    if !path.exists() {
        fs::create_dir_all(path)?;
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    path.canonicalize()
}

fn socket_path(store: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let base = std::env::var_os("GRAPH_RAG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let uid = unsafe { libc::geteuid() };
    let mut digest = Sha256::new();
    digest.update(store.as_os_str().as_encoded_bytes());
    let mut hash = String::with_capacity(64);
    for byte in digest.finalize() {
        hash.push_str(&format!("{byte:02x}"));
    }
    let dir = base.join(format!("graph-rag-{uid}")).join(&hash[..16]);
    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let metadata = fs::metadata(&dir)?;
    if metadata.uid() != uid {
        return Err(format!(
            "runtime directory {} is not owned by uid {uid}",
            dir.display()
        )
        .into());
    }
    let socket = dir.join(SOCKET_FILE);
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

fn idle_timeout() -> Duration {
    std::env::var("GRAPH_RAG_IDLE_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map(Duration::from_secs)
        .unwrap_or(Duration::from_secs(30))
}

#[cfg(target_os = "linux")]
fn same_uid(stream: &UnixStream) -> bool {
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
    if result != 0 {
        return false;
    }
    credentials.uid == unsafe { libc::geteuid() }
}

#[cfg(not(target_os = "linux"))]
fn same_uid(_stream: &UnixStream) -> bool {
    // The release targets Linux; other Unix builds keep the filesystem boundary only.
    true
}
