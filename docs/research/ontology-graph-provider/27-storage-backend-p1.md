# P1 — no-fork persistent stores: Oxiland 0.13.0 and Oxilite 0.10.0

Spike for issue #27, stage P1. Written 2026-12-12T21:04Z. Criterion frozen at 2026-12-12T20:52Z
in `HYPOTHESIS.md`, before the first build.

**Bottom line: Oxilite 0.10.0 passes the P1 gates → stop, no fork.** Oxiland 0.13.0 is rejected on
its write path (R7) and on snapshots (R6), not on size or latency. Oxilite's SQLite backend also
exposes version-pinned reads natively (R6) and a per-commit change log that is a substrate for
R11 — neither was expected.

**Elapsed wall time: 14 minutes** (20:51:48Z → 21:05:30Z), both candidates built and measured,
three crash tests each. Nothing inside `/home/mike/Projects/graph-rag` was read-modify-written; no
git command was run.

## What was built

Two throwaway crates outside the repo, one binary each, same release profile as P0
(`lto="fat"`, `codegen-units=1`, `panic="abort"`, `strip=true`,
`--target x86_64-unknown-linux-musl`):

- `/tmp/opencode/spike-27-p1-oxiland` — `oxiland = "0.13.0"` (default feature `storage-fjall`).
- `/tmp/opencode/spike-27-p1-oxilite` — `oxilite = "0.10.0"` (default feature `rusqlite`,
  bundled SQLite 3.53.2).
- Fixture and query set reused unchanged from P0 (`/tmp/opencode/spike-27-p0/fixture.nq`:
  12,499 quads, `g1` 7,499 with the 2,500-entity `:next` chain, `g2` 5,000). Query expectations
  re-derived by re-running the P0 binary: BGP 5,000, path 2,499, graph-scoped 2,500.
- 20 iterations per query, 3 process runs per candidate.

Commands (identical shape for both):

```
PATH=/tmp/opencode/spike-27-p1/poison-bin:/tmp/opencode/oxi-inspect/musl/bin:$PATH \
CC_x86_64_unknown_linux_musl=x86_64-linux-musl-gcc \
CXX=/tmp/opencode/spike-27-p1/fail-cxx.sh CXXFLAGS=-nostdinc++ \
cargo build --release --target x86_64-unknown-linux-musl -v
```

`poison-bin/` holds failing `g++`, `c++`, `clang++`, `gcc-c++` wrappers that log and exit 1;
`CXX`/`CXXFLAGS` point at the same failing script. The musl-cross GCC 11.2.1 already on this
machine (`/tmp/opencode/oxi-inspect/musl/bin`) is used only as the C compiler for SQLite.

## Gate verdicts

| Gate | Criterion | Oxiland 0.13.0 | Oxilite 0.10.0 |
|---|---|---|---|
| G1 no C++ | build with poison CXX; 0 hits | **PASS** — clean build 37.9 s, wrapper log empty, 0 hits for `cc1plus\|\.cpp\|\.cxx\|g++\|clang++` | **PASS** — clean build 58.9 s, wrapper log empty, 0 hits; only C ran: `libsqlite3-sys 0.38.2` bundled `sqlite3.c` → `sqlite3.o` |
| G2 compatibility | load, scoping, CRUD, BGP/path/graph, dump/reload | **PASS** — 12,499; g1/g2 7,499/5,000; insert/update/delete survive reopen; 5,000/2,499/2,500; dump line-set identical to fixture (md5 `bb3d2fd5…`); reload 12,499 with same results | **PASS** — same counts; CRUD survives reopen; dump line-set identical (same md5); reload 12,499 with same results |
| G3 kill -9 at 3 points | last batch present, no partial, clean open | **PASS** — 2,500 / 5,000 / 7,500 | **PASS** — 2,500 / 5,000 / 7,500, plus `validate()` (PRAGMA quick_check) ok |
| G4 size ≤ 8 MiB | stripped static-musl | **PASS** — 4,912,040 B (4.68 MiB) | **PASS** — 6,949,840 B (6.63 MiB), 1.38 MiB headroom |
| G5 performance vs P0 | queries ≤3× p95, load ≤5× | **PASS** — see table | **PASS** — load 3.3× (worst run 3.6×), path p95 1.78×, BGP and graph faster |
| G6 deviation recorded | RocksDB build unavailable here | **recorded** — no RocksDB multiple is claimed; §"Gate deviation" below | same |
| G7 API maturity | R1–R11 vs the contract | **rejected on R7/R6** | **passes with R11 in service code** |

### Numbers

P0 baseline is given twice: as published in the P0 comment, and as re-measured on this host minutes
before these runs (same binary, same fixture) — ratios use the re-run because it is same-host,
same-minute.

| Metric | P0 (published) | P0 (re-run 21:00Z) | Oxiland 0.13.0 | Oxilite 0.10.0 |
|---|---|---|---|---|
| binary, stripped static | 3.91 MiB | — | **4.68 MiB** (1.20×) | **6.63 MiB** (1.70×) |
| load 12,499 quads | 15–23 ms | 22.3 ms | 47.4–62.1 ms (**2.1–2.8×** of the re-run) | 72.6–80.6 ms (**3.3×**) |
| open existing store | 22 ms (reload) | — | 52.2–55.0 ms (loads all quads into memory) | **1.15–1.26 ms** (O(1)) |
| peak RSS, load+queries | 8.9–9.5 MiB | 9.18 MiB | 16.6–16.8 MiB (1.83×) | 24.0–24.3 MiB (2.6×); 4.5 MiB right after open |
| BGP p50 / p95 | 2.79–2.90 / 2.84–4.80 ms | 3.12 / 4.57 ms | 3.49–4.00 / 4.19–5.46 ms (1.15× / 0.97×) | **1.07–1.08 / 1.26–1.78 ms** (0.35× / 0.31×) |
| path `:next+` p50 / p95 | 1.10–1.14 / 1.13–1.19 ms | 1.15 / 1.23 ms | 1.22–1.26 / 1.38–1.63 ms (1.08× / 1.12×) | 2.01–2.04 / 2.19–2.23 ms (1.77× / 1.78×) |
| graph-scoped p50 / p95 | 0.39–0.42 / 0.40–0.43 ms | 0.39 / 0.41 ms | 0.37–0.39 / 0.40–0.55 ms | **0.147–0.153 / 0.157–0.169 ms** (0.38×) |
| N-Quads dump | 8.6–10.2 ms | 10.1 ms | 8.8–13.6 ms | 20.1–21.2 ms (2.1×) |
| dump → reload | 22 ms | — | 56.3 ms | 68.8 ms |
| per-quad auto-commit vs batched 200 | — | — | 4.8 vs 7.2 µs/quad (auto-commit *faster*; batch pays an O(n) rewrite) | 50 vs 7.8 µs/quad (**6.4×**, tmpfs) |
| on-disk store size | n/a | n/a | n/a | 2.6 MB per 12.5k quads (~208 B/quad) |

All runs: `db-bench-{1,2,3}`, `oxl-bench-{1,2,3}.db`; raw stdout is in the transcripts below.
The load figure is the only one wide enough to argue about: 3.3× of the P0 re-run, 4.8–5.4× of
P0's fastest published run (15 ms). The gate is "≤5×"; it passes on medians and fails by 8% if you
compare the worst Oxilite run with the best P0 run. Reported as pass with that caveat.

**BGP being ~3× faster than the in-memory baseline is real, not a bug:** Oxilite compiles the
count to one indexed SQL statement; the in-memory store materialises 10,000 `(s,l)` solutions and
counts them.

## Crash / recovery transcripts

Both scripts are in this directory: `durability.sh` (Oxiland) and `durability-oxilite.sh`.
They spawn the stage binary, wait for the `READY` marker on stderr, `kill -9`, then reopen the
store in a fresh process.

### Oxiland (`durability.sh`, full output `durability-oxiland.txt`)

```
=== stage 1: ... stage /tmp/opencode/spike-27-p1/db-stage1 1
runner pid=170479 ready: READY stage1 in-transaction
runner exit status after SIGKILL: 137
verify: open_us=14636 len=2500 g1_type=1250 g1_label=1250 g2_type=0 g2_label=0 path=0
=== stage 2: ... stage /tmp/opencode/spike-27-p1/db-stage2 2
runner pid=170503 ready: READY stage2
runner exit status after SIGKILL: 137
verify: open_us=25078 len=5000 g1_type=2500 g1_label=2500 g2_type=0 g2_label=0 path=0
=== stage 3: ... stage /tmp/opencode/spike-27-p1/db-stage3 3
runner pid=170528 ready: READY stage3
runner exit status after SIGKILL: 137
verify: open_us=29818 len=7500 g1_type=2500 g1_label=2500 g2_type=1250 g2_label=1250 path=0
```

Stage 1 kills inside `Model::transaction` after 2,500 uncommitted quads were added: the commit
never ran, nothing of the second batch is visible. Stage 2 kills after `commit()` returned and
before any `sync()`: batch 2 is present. Stage 3 kills after `sync()`. All three stores reopened with
no repair step.

**Boundary note:** Oxiland separates *nothing*. `Model::transaction` calls
`disk.replace_all_from_store(&store)` which ends in Fjall `persist(PersistMode::SyncAll)`; a single
auto-commit `insert_quad` also does `persist(SyncAll)`. So "commit" and "sync" are one boundary, and
injection point 2 is the only boundary the API has. `Model::sync()` is an extra no-op-ish call for
memory models and a redundant `SyncAll` for Fjall.

### Oxilite (`durability-oxilite.sh`, full output `durability-oxilite.txt`)

```
=== stage 1: ... stage /tmp/opencode/spike-27-p1/oxl-stage1.db 1
runner pid=174090 marker: READY stage1 before atomic insert of 200000 quads
runner exit status after SIGKILL: 137
--- files: ...-wal 688072 bytes (uncommitted transaction pages)
verify: open_us=1302 len=2500 g1_type=1250 g1_label=1250 g2_type=0 g2_label=0 path=0
verify: validate() ok (PRAGMA quick_check + id checks)
=== stage 2: ... stage .../oxl-stage2.db 2
runner pid=174120 marker: READY stage2
runner exit status after SIGKILL: 137
verify: open_us=1334 len=5000 g1_type=2500 g1_label=2500 g2_type=0 g2_label=0 path=0
verify: validate() ok ...
=== stage 3: ... stage .../oxl-stage3.db 3
runner pid=174137 marker: READY stage3
runner exit status after SIGKILL: 137
verify: open_us=1712 len=7500 g1_type=2500 g1_label=2500 g2_type=1250 g2_label=1250 path=0
verify: validate() ok ...
```

Stage 1 starts a 200,000-quad atomic insert 30 ms before the kill: the store rolls the whole
request back to the previous committed prefix (2,500), leaving a 688 KB WAL that recovery
discards. No partial batch, no repair prompt, `PRAGMA quick_check` clean.

**Boundary note:** Oxilite has no commit/sync split either. Every atomic request is a SAVEPOINT and
commit; `Store::flush()` is documented as a no-op ("SQLite commits are durable") and measured as
one. The connection uses `journal_mode=WAL`, `synchronous=NORMAL`: process-kill safe (proved here),
but SQLite documents that the last commits may be lost on power loss. `RusqliteBackend::
from_connection` is public, so a service can open its own connection with `synchronous=FULL` for a
true fsync mode; there is no periodic-sync mode.

## API maturity vs R1–R11

| # | Contract | Oxiland 0.13.0 | Oxilite 0.10.0 |
|---|---|---|---|
| R1 | ordered SPO/POS/OSP iteration | Query surface yes (in-memory Oxigraph 0.5.9). Durable copy is one quad-key set, no disk indexes; ordering is a memory property. | SQLite `quads` table + indexes behind `quads_for_pattern`/`iter`; no documented index-order API, but BGP is index-backed. |
| R2 | atomic batch across quads and indexes | Yes: one Oxigraph transaction, then one compensated rewrite of the durable key set. | Yes: one SAVEPOINT per atomic request; indexes live in the same DB. |
| R3 | crash recovery to last committed batch | Yes, proved. | Yes, proved + `quick_check` clean. |
| R4 | fsync-per-commit + periodic sync modes | Forced `SyncAll` on every auto-commit insert and every transaction; `sync()` extra. **No periodic mode.** | Commit per atomic request; WAL+NORMAL (process-kill safe, power-cut may lose last commit); `flush()` no-op. No mode API, but a caller-owned connection (`from_connection`) can set `synchronous=FULL`. **Partial.** |
| R5 | point reads and prefix scans | `contains`, in-memory iterators. | `contains`, `quads_for_pattern`, SQL indexes. |
| R6 | snapshot reads pinned to a commit version | **No.** A query holds the model read lock, so it sees one consistent in-memory state, but there is no version to pin and no history. | **Yes, natively.** `Versioning::{Stamped,Log}` + `QueryOptions::as_of` (`#tick`, `HEAD~n`, `@timestamp`), `history()`, `changes()`, `diff()`, `purge()`. Measured: 2,499 live quads, 2,000 as of the earlier tick. Cost: ~2× write (11 vs 5.8 µs/quad), extra table/index; `as_of` query 0.73 ms. |
| R7 | bulk ingest without per-quad fsync | **No.** Auto-commit fsyncs each quad; `import_nquads_from_path` collects every quad in memory then runs one transaction; every transaction rewrites the full durable key set (`replace_all_from_store` builds two HashSets then diffs) — O(n) disk work per batch, O(n) memory. | **Yes.** `extend`, `load_from_reader` (one atomic request), `bulk_loader().with_chunk_size(n)`. 50 vs 7.8 µs/quad auto-commit vs batched (6.4× on tmpfs). |
| R8 | named-graph scoping | Yes (Oxigraph `Store`). | Yes (`named_graphs`, `insert_named_graph`, `clear_graph`, `graph_index`). |
| R9 | offline rewrite ok, no online compaction | Satisfied (nothing to compact). | Satisfied (SQLite; `VACUUM INTO` backup). |
| R10 | no RocksDB compat/CF/tuning | Satisfied. | Satisfied. |
| R11 | validity ranges, retraction instead of deletion, version-pinned queries | **Absent.** | **Partial.** Version-pinned queries yes (R6); per-commit change log records added/removed and `diff` reconstructs any past state, so the history substrate exists. No per-statement validity interval and no "retracted but still queryable as superseded" semantics. |

**R6/R11, plainly.** R11 must live in service code for both stores: no store models statement
validity ranges or retraction. R6 must live in service code only for Oxiland; **Oxilite gives it
natively** with versioning switched on, which changes the P1 conclusion: the service would not need
to build a commit-version layer for read snapshots, only the validity-range/retraction model on top
of the change log.

## Rejected candidate: Oxiland 0.13.0 — why

Not size (4.68 MiB, the best of the durable options) and not query latency (equal to P0). It fails
where the service writes:

1. **R7, the decisive one.** The durable path is a write-through copy of the whole in-memory store.
   A single insert does a `SyncAll`; a transaction rewrites every durable key with a full diff of
   two in-memory HashSets. `bulk_insert_quads` and `import_nquads_from_path` are one transaction
   each, so ingest cost is O(n) per batch, not per quad. At 12.5k quads this is invisible; at 1M it
   is a full-store rewrite per batch.
2. **R6.** No commit versions, no history, no pinned reads.
3. **O(n) memory and O(n) startup.** It keeps an Oxigraph `Store` in memory *plus* Fjall on disk:
   16.8 MiB RSS for 12.5k quads and 52 ms to reopen an existing store. Both grow linearly. That is
   the same wall P0 hit (≈780 B/quad), so Oxiland removes the durability gap but not the memory
   ceiling.
4. **Maturity.** 0.13.0, one maintainer, ~10k LOC, no independent scale evidence; the API is its own
   (`Model`/`Query`), so adopting it is a service rewrite, not a backend swap.

It is still a good reference design for the read path: it is the only candidate whose query latency
matches the in-memory baseline exactly at this size.

## Gate deviation

The RocksDB build (8.32 MiB, #26) cannot be built in this session without invoking a C++ compiler,
which the gate forbids. **No multiple against RocksDB is claimed.** Latency and load are expressed
as multiples of the P0 in-memory baseline (the build that needs no C++ either), and a same-minute
re-run of the P0 binary on this host is used for the ratios. Oxilite may therefore only be compared
to P0 here; whether it is 1×, 2× or 10× RocksDB's p95 is unknown.

Other measurement limits, stated rather than hidden:

- **`/tmp` is tmpfs**, so every fsync in this session is near-free. The load figures (one commit)
  are barely affected; the 50 µs/quad auto-commit figure and the 6.4× per-quad/batched ratio are
  optimistic and will be far worse on real storage. The durability results are unaffected (that is
  crash semantics, not latency).
- 12.5k quads only. Nothing here measures 100k/1M behaviour, WAL growth, or `optimize()` cost.
- One host, shared, 24 vCPU; BGP p95 for P0 was noisy in its own runs too.
- The two crates sit at `/tmp/opencode/spike-27-p1-oxiland` and `/tmp/opencode/spike-27-p1-oxilite`
  (siblings of this directory, not inside it) so the deliverable directory stays small; all
  scripts and logs here reference those absolute paths.
- Semgrep: the MCP `semgrep_scan` rejects paths outside the workspace, so the local `semgrep
  --config=auto` CLI was run on both `main.rs` files → 0 findings, 0 errors.

## What this reopens

1. **Oxilite's size headroom is 1.38 MiB.** #16's complete guest service was 1.25 MiB. 6.63 + 1.25
   = 7.88 MiB, inside 8 MiB but with 0.12 MiB slack, and that is before any code the service adds
   for R11. If the 8 MiB budget is hard, the next cheapest measurement is a size audit of the
   Oxilite build (the measured split is ~1.77 MiB of SQLite `sqlite3.o` text in a 6.95 MiB binary; the
   engine, reasoning and shapes code are compiled in with no feature flags to drop) before committing to it. Oxiland would leave 3.3 MiB of slack.
2. **R11 may be cheaper than assumed.** Oxilite's `Versioning::Log` already stores every effective
   change with added/removed per commit and can query any past version. The service still owns
   validity ranges and retraction semantics, but it does not need to build a change journal.
3. **R6 is not a service-code item if Oxilite is chosen.** This is the one finding that contradicts
   the P1 premise ("no current store is expected to satisfy R6").
4. **Oxilite is not an Oxigraph drop-in at the transaction seam.** `Store::start_transaction` does
   not exist; the API is `extend`/`update`/`bulk_loader`, and atomicity is per request. Any service
   code that assumed `Store::transaction` needs a small rewrite. `query`, `update`, `load_*`,
   `dump_*`, named-graph calls do match.

## Reproduce

```
/tmp/opencode/spike-27-p1/durability.sh            # Oxiland crash points
/tmp/opencode/spike-27-p1/durability-oxilite.sh    # Oxilite crash points
# benches: <binary> bench <db-path> ; <binary> openbench <db-path>
#          <binary> reload <dump> <db> ; <binary> crud <db> ; <binary> quadcost <db>
#          <binary> versioning <db>  (oxilite only)
```

Logs in this directory: `oxiland-build-verbose.log`, `oxilite-build-clean.log`,
`oxilite-build-verbose.log`, `cxx-invoked.log` (empty), `stage{1,2,3}.log`, `oxl-stage{1,2,3}.log`,
`durability-*.txt`, `semgrep.json`.

**Elapsed: 14 minutes**, against a 20–25 min-per-candidate fail-fast budget that was never needed.
