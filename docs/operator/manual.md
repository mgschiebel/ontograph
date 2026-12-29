# Operating ontograph

For the person who installs, upgrades, rolls back and troubleshoots an installation. Audience is
the operator, not the pack author ([guides](../guides/pack-authoring.md)) or the client author
([reference](../reference/README.md)). Sources: `crates/ontograph/src/install.rs`,
`src/bin/ontograph.rs`, `src/discover.rs`, `src/http.rs`, `src/transport.rs`,
`src/response.rs`; spec §§2.2, 3.5, 4; ADR-0002. Commands and outputs quoted here are the recorded
run in [transcript.txt](transcript.txt).

## What an installation is

One store directory is one installation and **one tenant**. There is no multi-tenancy and no
sharing between store directories.

```text
store/                 the directory you pass to every command (0700)
  store.redb           the graph and provenance (redb)
  pack.json            install sidecar: pack id, version, digest, entries, refusals, validation, policy
  coordinator.runtime  transient: the socket of the store's live coordinator (0600); removed on exit
store.previous         previous snapshot, kept by the last replacement or --graph install
store.installing-<pid> staging directory, only while an install is running
store.rollback-<pid>   discarded directory, only while a rollback is running

$ONTOGRAPH_RUNTIME_DIR/ontograph-<uid>/<hash>/   (0700; $XDG_RUNTIME_DIR or /tmp if unset;
                                                 removed when nothing is bound, re-created on start)
  coordinator.lock     start lock for this store (0600), keyed by the store path
  coordinator.sock     the store's coordinator socket (0600)
  coordinator.pid      the running coordinator's pid (diagnostic; a stop targets the socket)
```

The coordinator's files live in the runtime directory, not in the store: an install renames the
store directory, and a lock inside it would move with the rename and let a racing start lock the
old copy.

The per-store directory is a **rendezvous, not state**: the coordinator removes its socket, its pid
and the directory itself when it exits, and an install or a failed start releases it as well, so
the runtime directory does not accumulate one directory per store ever served. A directory left
behind by a killed coordinator is reused by that store's next start. A start that waited on a
released lock notices the file was replaced and takes the new one, so the lock never splits in two.

The service never fetches anything at query time. Pack payloads were pinned, verified and loaded
offline at install; the graph is the artefact after that.

A second server on the same store does not fail for the stdio transport: `ontograph <store-dir>`
is a shim that joins the store's one coordinator, starting it lazily if needed. A direct
`--http` listener still fails on the redb lock while a coordinator owns the store:

```text
ontograph: store backend error: Database already open. Cannot acquire lock.
```

Install and rollback stop the coordinator before swapping the store directory, and hold the
store's start lock across that swap, so a later shim starts a fresh coordinator on the new
snapshot and a start that races the swap waits instead of opening the renamed directory. The
coordinator idles out after its last client and removes its socket.

## Install and verify

```sh
ontograph install <store-dir> <pack-dir> [--policy fail|warn|quarantine]
```

The optional `--policy` selects the installation's violation policy (default `fail`):
`fail` refuses a violating batch, `warn` installs it and records the violations, and
`quarantine` refuses the install (the rejected batch is not swapped into a live store). The
policy is persisted in `pack.json` and reported by `server/discover` as
`policies.violation_policy`. A policy change needs a fresh install: an idempotent reinstall with a
different `--policy` is refused, so a `fail` floor is never imposed silently on data a `warn`
install already accepted.

The install runs the loader against a **fresh** staging store: verify every payload pin, map
imports to entries or refusals, parse, then one commit. Only a successful load is swapped into
place; a failed load never touches the live graph. On success stdout is one JSON report line and
the exit code is 0. On failure stdout is empty, stderr names the reason and the exit code is 1.
A wrong command shape prints the usage and exits 2.

The swap takes the store's start lock in the runtime directory (see *What an installation is*), so
`install` and `rollback` need that directory writable as well as the store's own filesystem.

Report fields:

| Field | Meaning |
|---|---|
| `pack.id`, `pack.version` | From the manifest's `pack` and `packVersion`. |
| `pack.digest` | `sha256:` + SHA-256 of the manifest **bytes**. Each entry's `sha256` pins its payload, so this digest plus a verified load identifies the loaded bytes. |
| `counts.classes` | Distinct `rdf:type` objects in the store. |
| `counts.properties` | Distinct predicates. |
| `counts.nodes` | Distinct subjects and objects. |
| `counts.edges` | Stored data quads, including provenance and pack-binding quads; the shapes and quarantine service graphs are not counted. |
| `validation` | `unvalidated`, `validated` or `violations`. `validated` means shapes were checked and the batch had zero violations; `violations` means it was checked and a `warn` install committed it with violation records. `unvalidated` means no shapes were checked. A shape triple alone is not a result. |
| `refusals` | The pack's declared `{iri, reason}` import exclusions, echoed. These are expected skips, not install errors. |
| `manifest.verified` | Metadata fields every entry supplied and the loader could check: `origin`, `license`, `publisherVersion`, `role`. |
| `manifest.accepted_unverified` | Metadata accepted without verification, `[{entry, field, reason}]`: an absent field, an unknown licence id, or an undocumented role. Not an install failure. |

**Confirm the identity** the client will see. Start the server and compare `server/discover`'s
`_meta["ontograph/manifest"].pack` with the report: the digest must be equal. At runtime the
digest comes from the pack binding in the graph, and `id`/`version` from `pack.json`; a
disagreement publishes the reserved values `id: "mismatch"`, `version: "mismatch"`,
`digest: "sha256:mismatch"`. A store with no binding publishes `unconfigured`. Those are state
sentinels, not pack names — do not display them as a pack identity. Source:
[discover](../reference/discover.md#pack-identity).

**"Unvalidated" is not "invalid".** It means no shapes were supplied or checked. Shapes ride in
entries with manifest `role: shapes` and are enforced at install and on every transform under the
supported SHACL subset; see [validation](../guides/validation.md). A `warn` install of a violating
batch reports `validation: violations` and records the violations on the pack activity.

**Quarantine keeps rejected data, not a clean audit log.** A transform under `quarantine` writes
zero quads to target graphs and keeps the batch plus its violations in `urn:graph:quarantine`.
A quarantine transform cannot carry `retract` or `reinstate`: a change it did not apply would
otherwise be recorded as if it had, so such a request is refused with zero state. Default reads
never see the quarantine graph, and the bounded query subset has no `GRAPH` clause, so today
there is no query path to read it back. Retention and PII handling are the operator's
responsibility.

**Reinstalling the same pack is safe.** A store whose sidecar digest equals the pack's manifest
digest re-runs the loader against the live store; every pin is verified again and nothing is
committed. Counts and identity are unchanged.

## Upgrade and rollback

A successful install of a different pack keeps the old store as `<store-dir>.previous` and renames
the new staging directory into place. The old `.previous` is deleted first, so **only one step
back** is kept.

```sh
ontograph rollback <store-dir>
```

Rollback renames the live store aside, renames `.previous` into place, then deletes the newer
snapshot. It is **one-way**: the pack you rolled back from is gone, and a second rollback fails:

```text
ontograph: no previous snapshot at /tmp/ontograph-operator/store.previous
exit=1
```

A rollback succeeds silently (no stdout, exit 0). It restores the whole directory, including
`pack.json`, so `discover` reports the previous pack and citations carry its digest.

### Upgrade limits you must know

- **A different digest for the same entry set is refused**, never applied in place. This includes
  a publisher version bump or a re-pinned payload that keeps the same entry IRIs. The error names
  both digests and says migration is required; migration is not built (ADR-0002; #34). To install
  a changed pack today, its entry IRIs must differ (for example versioned document IRIs), which
  makes it a replacement snapshot.
- **A different pack with a different entry set replaces the snapshot.** The graph is rebuilt, not
  merged; no old data survives except in `.previous`.
- **Install and rollback stop the store's coordinator before swapping, and hold the store's start
  lock across the swap.** A stdio session sees a real EOF and exits non-zero; start a new shim for
  the new snapshot. A direct `--http` server is not a coordinator: it keeps its open handle and
  serves the old snapshot until restarted, and an idempotent reinstall fails on the redb lock while
  it runs. A shim that starts during the swap waits for the lock and then starts on the new
  snapshot; only a direct `--http` server started exactly in the window when the path is renamed
  creates a fresh empty store.
- **Concurrent installs on one path are serialised** on the store's start lock, held for the whole
  install: the second reads the store record after the first finishes, so it either replaces the
  first's snapshot or refuses (rebind). `.previous` is therefore the penultimate snapshot, never a
  mix. A shim that wants to start a coordinator waits while an install runs; a running coordinator
  is unaffected until the swap stops it. A **replacement** install stops the coordinator at the
  swap; a direct `--http` server is not stopped and must be restarted. An **idempotent reinstall**
  stops the coordinator, but a direct `--http` server still makes the live-store open fail on the
  lock.
- **Install/rollback find the coordinator through the store**, not only through the environment:
  the daemon writes its socket path to `store/coordinator.runtime`, so a different
  `ONTOGRAPH_RUNTIME_DIR` on the install side still stops the live owner.
- **A killed install leaves `<store-dir>.installing-<pid>`.** The live store is untouched. Delete
  the directory once no install is running; the pid in the name may have been reused.

Rollback has the same brief-absence window while it renames directories. Stop clients, or restart
them after it completes.

## Running from the image

The release OCI image carries this same static-musl binary with no base image or userland. Build
and run instructions, including the `/data/store` mount rule and the loopback-HTTP pattern, are in
[image.md](image.md).

## Configuration

```text
ontograph <store-dir>                          # stdio server, the harness case
ontograph <store-dir> --http 127.0.0.1:<port>  # Streamable HTTP on /mcp
ontograph install <store-dir> <pack-dir> [--policy fail|warn|quarantine] [--writes enabled] [--graph <iri>]
ontograph rollback <store-dir>
```

- **Store directory** is the installation unit. `ontograph <store-dir>` opens it and **creates it
  if missing**; a typo path silently yields an empty, unconfigured store rather than an error.
  Always install first, or check for `unconfigured` in `discover`.
- **One store, several graphs.** `install --graph <iri>` puts a pack's data into that named graph
  and adds it to an existing store without rebuilding the store: the commit holds the graph's
  quads and its pack binding, each graph keeps its own digest, and `discover` lists them under
  `graphs.installed`. The graph IRI must be absolute; service graphs (`urn:graph:shapes`,
  `urn:graph:provenance`, `urn:graph:quarantine`) are refused. Shapes remain store-scoped: a
  second pack may add shapes only while the shapes graph is empty (or when the same pack digest
  already seeded them). Without `--graph`, install targets `urn:graph:default` and keeps the
  legacy replacement behaviour: a genuinely different pack rebuilds the whole store (refused once
  named graphs exist, so their data is not dropped), and `rollback` restores the previous
  snapshot. An additive `--graph` install also snapshots the store to `.previous`, so `rollback`
  undoes it as a unit.
- **HTTP is loopback only.** `--http` rejects any non-loopback address
  (`--http address 0.0.0.0:18799 is not loopback`). Binding `127.0.0.1` is the only supported
  form. TLS is not implemented and there is no auth on the listener; the stdin/stdout transport has
  no auth either. Do not put a proxy in front of this release.
- **Policies are fixed; writes are a deployment choice.** Every installation this binary starts is
  `mode: strict`, `undeclared_terms: refused`. `install --writes enabled` serves `transform`;
  `disabled` is the default and is recorded in `pack.json` with the package's policy, reported by
  `discover` (`policies.writes`, `capabilities.transform`). A matching reinstall applies a change;
  it does not rebuild the graph. **Enabling writes does not relax the gate**: an undeclared
  predicate or class, or an object of the wrong kind against a declared `rdfs:range`, rejects the
  whole batch with zero state. See `docs/guides/validation.md`.
- **Write semantics, when enabled.** `expected_head` is an optional CAS base: a stale value refuses
  the transform and changes nothing; omit it to accept the current head. `policy: "fail"` rejects a
  violating batch, `"warn"` commits it and records the violation, `"quarantine"` writes the batch
  and its violations to `urn:graph:quarantine` and refuses a batch carrying `retract`/`reinstate`.
  `valid_from`/`valid_to` are the truth interval, so `as_of` reads see a fact only while it is
  valid; a `valid_to` in the past makes it historical immediately, not deleted. A batch applies
  entirely or not at all.
- **`discover` is the source of truth** for what is served: only served tools appear, and
  `capabilities.transform` is false because it does not work. See
  [discover](../reference/discover.md).
- **HTTP input limits.** `Content-Type` must be `application/json`; a present `Origin` must name
  this loopback listener (absent is allowed for non-browser clients); headers over 16 KiB, bodies
  over 1 MiB, or a read over 5 s are refused. The listener still handles **one connection at a
  time**, so slow requests queue. Keep it loopback-only (enforced) and behind a local client.
- **Compat `initialize` handshake, fallback only.** A `2026-07-28` client goes
  `server/discover` -> `tools/list` and sends no handshake. A client whose `discover` yields
  nothing usable falls back to `initialize`; it is answered with `2025-11-25` or `2025-06-18`,
  because such a client drops the connection when the result names the native revision. The
  handshake creates no session and `tools/list` follows unchanged.

## Packs

The installer supplies a pack directory: a `manifest.json` plus the payload files it pins. The
manifest names `pack`, `packVersion`, `entries` (each with `iri`, `path`, `sha256`, `size`,
`mediaType`) and optionally `refusals`. The loader type-checks `origin`, `license`,
`publisherVersion` and `role`: a wrong type is a `Manifest` refusal, while an absent field, an
unknown licence id or an undocumented role installs and is listed under
`manifest.accepted_unverified` (#83). The field contract is in
[pack authoring](../guides/pack-authoring.md#manifest-fields).

- **The digest is the manifest hash, and writes never move it.** It is not stored inside the
  manifest. The loader verifies every payload against its pin before parsing, so a manifest digest
  plus a successful install covers the payload bytes. Later transforms are deltas on top: each
  asserted quad gets an assertion IRI and a modification annotation (ADR-0003), and the `#66`
  binding still names the seed. So a store's state is the seed digest plus the head version plus
  the transform history, which is what makes a delta reproducible; reinstalling the same pack is
  idempotent and preserves the writes, and a different digest for the same graph is refused rather
  than merged.
- **Refusals are import exclusions, not fetches.** A refused `owl:imports` target is recorded,
  skipped and the load continues. Any other unpinned import is a hard failure naming the IRI.
  Nothing is ever fetched. An unused refusal, or one naming a pinned entry, refuses the install
  (#49).
- **Licensing is an installer responsibility.** Payloads must be open artefacts whose licence
  permits verbatim redistribution: CC0, CC BY, CC BY-SA. A Wikidata-style identifier pin is fine
  under CC0. Proprietary, ISO/CIS or otherwise redistribution-restricted material is out of scope.
- **A pack that does not match its pins fails the install.** The message names the file and both
  values, for example:
  `size mismatch for ontology.ttl (pinned reference <…ontology.ttl>): expected 864 bytes, actual 874 bytes`.
  The live store is unchanged.

## Guarantees and limits

| Limit | Value / behaviour |
|---|---|
| Page cap | 32,768 bytes on the result, with 4,096 bytes reserved for the envelope. A partial result is always marked (`complete: false`, `remaining > 0`, `handle`/`next_cursor`). |
| Query rows | At most 100. A larger `LIMIT` is refused; a bare query is bounded and paged. |
| Trace depth | 4 edges. Beyond the bound is a refusal, not a truncation. |
| Pagination handle | Expires 900 seconds after it was minted. An expired handle refuses with "repeat the original request"; an unknown handle refuses too. |
| Refusals | A normal result with `status: "refused"`, empty facts, and the corrective action in `completeness.note`. `isError` is not set. |
| Faults | Only genuine faults are JSON-RPC errors (`-32603` plus the parse/request/method/params codes). A bad frame never ends the stream. |
| Coordinator cap | 64 connections per store and 10,000 requests per connection. A breach is `-32001` and ends that connection; the shim never reconnects, so the next shim starts a fresh session. |
| Deletes | None. Assertions are retracted or reinstated through `transform`; the record is kept. |
| Lapsed rows | A row whose validity window has closed is still returned with `[stale: validity closed]` in its text; one whose window has not opened yet says `[stale: not yet valid]`. |
| Retracted rows | An assertion whose only support is retracted is not current evidence and does not appear in a query row. `trace` still reports the edge, marked `[retracted: prov:invalidated]`. |
| Store stability | Each commit is one redb transaction with `Durability::Immediate`; readers see a pinned version and never a half commit. |

Outcomes and hints are listed in [failures](../reference/failures.md); the envelope and tool
arguments in [tools](../reference/tools.md).

## Environment assumptions

- **Filesystem.** The store directory and its siblings (`.previous`, `.installing-*`,
  `.rollback-*`) must be on the same filesystem: the swap is `rename`, and a cross-device rename
  fails and restores the live store. The durability guarantee assumes POSIX `fsync`/`rename`
  semantics; network filesystems are not tested. Put the store on local disk, not `/tmp` tmpfs,
  if it must survive reboot.
- **Durability.** The redb backend opens with `Durability::Immediate`, so a committed transform
  waits for the platform flush. The install sidecar (`pack.json`) is derived identity, written
  without an explicit fsync; if it is lost, the binding still discloses the real digest and
  `id`/`version` become `unconfigured`. There is no data loss of graph content from a lost sidecar.
- **Clock.** The **server's wall clock** decides whether a validity window has lapsed and when a
  page handle expires. A client-supplied `at` on a transform is recorded as provenance, not used
  to decide staleness. Clock skew changes what the service calls stale/current; keep the host
  clock synchronised.
- **Signals and EOF.** There is no signal handler. SIGINT/SIGTERM terminate the process; commits
  are already flushed by then. On stdio, EOF on stdin ends the server with exit 0. HTTP serves
  until killed. There is no graceful drain or in-flight request guarantee.
- **Trust boundary.** Local and single-user. The store files are readable by the same uid; stdio
  has no authentication; HTTP is loopback-only with no TLS or auth. Same-uid access is **not**
  isolation. Hosting, multi-tenancy and remote access are out of scope for this release (#78).

## Troubleshooting

| Symptom | Cause | Action |
|---|---|---|
| `no previous snapshot at …store.previous` | Second rollback, or never installed a replacement. | Nothing to restore; install the pack you want. |
| `refused rebind of <urn:graph:default>` | Different digest with the same entry IRIs. | Migration is not built; ship versioned entry IRIs or a different pack. |
| `store path … is a symlink` | The store path's last component is a symlink (also for a symlinked `.previous` during rollback). Install and rollback rename the store directory, so their start lock would key a different path than the rename. | Point at the real directory, or install into a new real path. A symlinked parent directory is fine. |
| `size mismatch` / `sha256 mismatch` | Payload edited after pinning, or the wrong pack directory. | Fix the manifest pins or restore the bytes; the live store is untouched. |
| `Database already open. Cannot acquire lock.` | Another server process holds the store. | Stop the other process; one server per store. |
| `--http address … is not loopback` | Non-loopback bind. | Use `127.0.0.1:<port>`. |
| Exit 2 with usage text | Wrong verb or argument count. | Match the command shapes above. |
| `discover` shows `unconfigured` | No pack installed, or a typo path was created on start. | Run `install`, or point at the right directory. |
| `discover` shows `mismatch` | The sidecar disagrees with the graph binding. | Restore the correct `pack.json`; `install` itself refuses a different sidecar digest for the same entry set. Do not treat either value as identity. |
| `status: refused`, hint "load the graph through the pack loader" | Raw data with no pack binding **and** no current per-quad assertion, so it cannot be cited. | Install a pack into a fresh store; uncited data is not served. |
| `status: refused`, hint "declare the term …" | Strict mode saw an undeclared class or predicate. | Declare it in the pack, or query a declared term; there is no lenient switch. |
| Empty answer | `no_results` (nothing there) vs `no_path` (trace gap; note names the missing type). | Use `describe` before `trace`; these are answers, not faults. |
| Fewer rows than expected | The result was bounded and paged. | Follow `handle` + `next_cursor`, or add a narrower `FILTER`/smaller `LIMIT`. |
| Row text ends `[stale: validity closed]` | The assertion's validity window has closed. | The value is historical; do not treat it as current support. |
| A query row that used to exist is gone | Its assertion was retracted. | Current view excludes it; `trace` still marks the retracted edge. |
| `-32601` for an unknown method | Only `server/discover`, `initialize`, `tools/list` and `tools/call` are served. | Send `server/discover` first; for a client that insists on `initialize`, it is answered. |
| `initialize` answers `2025-11-25`, not `2026-07-28` | A pre-2026-07-28 harness rejects the native revision silently. | Expected: the handshake is compatibility only; the service still speaks `2026-07-28`. |
| `coordinator exited before the handshake` | The coordinator died as this shim joined it, for example a concurrent install stopped it. | Start a new shim; nothing is replayed. |
| `runtime directory … is not a directory` / `is not owned by uid` | A squatted, symlinked or foreign-owned runtime path, usually under `/tmp`. | Remove the path or set `ONTOGRAPH_RUNTIME_DIR` to a directory you own (`0700`). |
| `-32001` from the shim | The store's coordinator was at its connection or request cap. | Reopen the session; the cap sheds a connection, it does not lose data. |
| `.installing-<pid>` directory left behind | An install was killed. | Remove it once no install is running. |
| `transform` is listed but refuses | Writes are disabled in this build; `discover` reports `capabilities.transform: false`. | Do not plan writes on this release. |

## Verification

[transcript.txt](transcript.txt) is a recorded run of every command on this page from a fresh
temp store: install, idempotent reinstall, second pack, discover/query, rollback, second rollback,
unconfigured store, same-digest refusal, corrupt pack, loopback enforcement, HTTP 200/405, the
store lock, and usage exits. It is a scripted shell run, not a third-party harness run.

Behaviour beyond the transcript is pinned by tests: `crates/ontograph/tests/install.rs` (install,
idempotence, refusal, rollback, failure intactness), `discover.rs` and `disclosure.rs` (discover
fields and states), `http_transport.rs` (listener answers), `stdio_transport.rs` (EOF and framing),
`docs_contract.rs` (served tools, statuses and vocabulary), and `page_scope.rs` (caps and paging).
