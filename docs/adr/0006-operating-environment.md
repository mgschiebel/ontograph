# One coordinator per store; local-only trust boundary

Ticket #78. This ADR records the hard-to-reverse operating choices. The full operating model is
service spec §10; this page is the decision and its consequences.

## Decisions

1. **One coordinator owns a store.** `graph-rag <store-dir>` becomes a stdio shim that lazily
   starts or joins a per-store coordinator. The coordinator is started race-free under
   `flock(<runtime-dir>/coordinator.lock)`, re-probes under the lock, and binds+listens before
   releasing it. The socket and the start lock live in a short, `0700` runtime directory keyed by
   the canonical store path, not inside the store directory (the 107-byte `sun_path` limit fails
   closed for many real paths). The lock is keyed by the store **path**, not the directory inode,
   and install/rollback hold it for the whole install/rollback (installs therefore serialise), so a
   start racing a swap cannot spawn a daemon for the directory being renamed to `.previous`. The
   daemon records its socket path in a transient `coordinator.runtime` file in the store so
   install/rollback find the live owner regardless of the runtime-dir environment they inherited.
2. **The shim never silently recovers.** A protocol-version handshake runs on connect. Daemon
   death or an idle exit is a real EOF: the shim exits non-zero with a diagnostic and does not
   reconnect or replay an in-flight write. The daemon never inherits the starter's stdio.
3. **Filesystem permissions are the access boundary, not harness isolation.** Store dir `0700`,
   socket `0600`, same uid. Same-uid processes can connect, replace the socket, or kill the
   daemon. The documentation must say that; `SO_PEERCRED` can only re-check the uid.
4. **v1 is local-only.** stdio and loopback HTTP are the served transports. No non-loopback bind,
   no TLS, no auth, no remote claim. When remote is decided: microVM profiles terminate TLS
   in-guest; container profiles may terminate in-process or behind a local proxy; the provider
   tier (`ring` last-tier or pure-Rust) must be recorded in `docs/purity.md` before remote ships.

## Considered options

- **One process per harness, no coordinator** — simplest, but a second harness on the same store
  fails on the redb lock and there is no shared page/TTL state.
- **Coordinator socket inside the store directory** — one object for permissions, but the path
  length limit makes it fail closed on realistic directories.
- **Start lock inside the store directory** — one object for permissions, but an install renames
  the directory and moves the lock inode with it, so a start racing the swap can lock the old copy
  and serve the renamed snapshot. The lock lives beside the socket instead, keyed by the store
  path.
- **Reconnect/replay after daemon death** — hides an uncertain write boundary; rejected.
- **Remote in v1** — would require TLS, auth, `Origin`/`Content-Type` validation, a read timeout
  and real remote readiness; none exists today.

## Consequences

- Prototype evidence: race-free start 16/16, stale-socket replacement, 41-frame round-trip,
  0.0005 s fast-client latency beside a 600 ms slow request, no orphan on stdin EOF.
- The coordinator is the only writer; the shim is stateless. A store is single-owner by
  construction.
- Local-only is a claim about this release, not a permanent product limit.
- Build tickets: coordinator + shim, attach configuration, provenance read scoping, collision
  tests, remote readiness (TLS + HTTP hardening). See #78's closing comment.

## Amendment (2026-12-16): the runtime directory is a rendezvous, not state

The per-store runtime directory is released when nothing is bound in it: the coordinator re-takes
the start lock non-blockingly as it exits, and a start lock guard (`StartLock`, held by
install/rollback and by the starter) releases it when it finds no socket. Without this, every
store path ever served left an empty `graph-rag-<uid>/<hash>/` behind — 12,854 of them in one
developer runtime dir, 12,546 holding only an empty lock.

Releasing a directory unlinks the start lock, so a process already waiting on that inode would
otherwise hold a lock that excludes nobody. Every acquisition therefore re-checks that its
descriptor still names the file at the lock path (same inode, same device) and retries on the
fresh file when it does not. The lock home, the whole-operation hold and the store runtime pointer
are unchanged.
