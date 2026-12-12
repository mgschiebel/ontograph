# P1b — Oxilite 0.10.0 on its `turso` backend (SQLite rewritten in Rust)

Spike for issue #27, P1b. Written 2026-12-12T21:39Z. Criterion frozen 2026-12-12T21:28Z in
`HYPOTHESIS.md`, before the first build in this directory. Nothing in the repo was modified; no git
command was run.

**Bottom line: FAIL on the ticket's decisive gate. Oxilite+turso compiles C, and the binary is
15.85 MiB — nearly 2× the 8 MiB ceiling and 2.4× the rusqlite Oxilite build. It passes
compatibility, durability and — surprisingly — R6 (`Versioning::Log` + `as_of`). So it is
*convenient*, not *low-risk*: it does not satisfy "pure Rust" and cannot fit the size budget.**

Elapsed wall time: 10 minutes to the gate verdicts (21:28:15Z → 21:38:51Z), plus report writing;
build itself 3m02s.

## Candidate as built

```
oxilite = { version = "=0.10.0", default-features = false, features = ["turso"] }
-> oxilite-turso 0.10.0 -> turso 0.8.0-pre.14 (default-features = false)
profile: lto="fat", codegen-units=1, panic="abort", strip=true, target x86_64-unknown-linux-musl
```

Runner: `src/main.rs`, a copy of the P1 Oxilite runner with `Store::open_turso` / `open_turso_with_options`
instead of `Store::open`. Same fixture (`/tmp/opencode/spike-27-p0/fixture.nq`, 12,499 quads) and query
set. Built with the same poison-CXX environment as P1 (`poison-bin/`, `fail-cxx.sh`).

## Gate table

| Gate | Result | Evidence |
|---|---|---|
| G1 pure Rust | **FAIL** | `cc` is in the build graph (`cargo tree -i cc`: build-dep of `simsimd` and `aegis`; `bindgen` is a build-dep of `turso_sdk_kit`). C really compiled: `target/.../build/simsimd/*/out/722728aa2236e4a5-lib.o` from `c/lib.c`, `libsimsimd.a`, and `flag_check.c` → `flag_check` object. This is not the linker: the musl gcc compiled C. |
| G2 compatibility | **PASS** | 12,499; g1/g2 7,499/5,000; CRUD survives reopen; BGP 5,000, path 2,499, graph 2,500; dump byte-identical to the fixture (md5 `295b5b24…` on both); reload 12,499 with identical results. |
| G3 durability (`kill -9` ×3) | **PASS** | 2,500 / 5,000 / 7,500; nothing of the 200,000-quad in-flight batch survived; reopen + `validate()` (quick_check) clean; no repair step. |
| G4 size ≤ 8 MiB | **FAIL** | 16,616,688 B = **15.85 MiB** (2.39× the 6.63 MiB rusqlite Oxilite, 4.05× the 3.91 MiB P0). Over by 7.85 MiB. Measured on the **release, stripped, static-musl** binary: `file` reports static-pie/stripped, `readelf -S` has zero `.debug` sections. |
| G5 performance vs P0 | **FAIL** | load 7.7×; path p95 **318×**; BGP and graph-scoped pass. RSS 4.5×. Table below. |
| G6 R6 on Turso | **PASS** | `Versioning::Log` + `as_of` work: 2,499 live, 2,000 as of the earlier tick, `history()` 5 records, `changes()` 2,501, `diff()` 499. `as_of` query 1.29 ms. Write cost ~13.6× the unversioned batch. |
| G7 API/contract | see below | R6 native; R11 service code; atomic per request; no `Store::start_transaction`. |

**Fail-fast:** G1 and G4 are decisive and were reached in the first 5 minutes. The remaining cheap
gates were run anyway because the report needs the durability and R6 facts for the ADR; no redb fork
was started.

### Numbers (P0 re-run baseline: 22.3 ms load, 9.18 MiB RSS, BGP p95 4.57 ms, path p95 1.23 ms)

| Metric | P0 in-memory | P1 Oxilite+rusqlite | P1b Oxilite+turso | vs P0 |
|---|---|---|---|---|
| binary, stripped static | 3.91 MiB | 6.63 MiB | **15.85 MiB** | 4.05× |
| load 12,499 quads | 22.3 ms | 72.6–80.6 ms | **167.5–187.3 ms** (median 172.4) | **7.7×** |
| open existing store | 22 ms (reload) | 1.15–1.26 ms | **5.1–6.0 ms** | — |
| RSS right after open | — | 4.5 MiB | 12.5 MiB | — |
| peak RSS load+queries | 9.18 MiB | 24.0–24.3 MiB | **41.6–41.8 MiB** | 4.5× |
| BGP p50 / p95 | 3.12 / 4.57 ms | 1.07 / 1.26–1.78 ms | **2.31–2.35 / 2.47–2.84 ms** | 0.74× / 0.54–0.62× |
| path `:next+` p50 / p95 | 1.15 / 1.23 ms | 2.01 / 2.19–2.23 ms | **387–391 / 391–398 ms** | **337× / 318×** |
| graph-scoped p50 / p95 | 0.39 / 0.41 ms | 0.147 / 0.157–0.169 ms | **0.230–0.235 / 0.261–0.283 ms** | 0.59× / 0.64–0.69× |
| N-Quads dump | 10.1 ms | 20.1–21.2 ms | **27.0–28.2 ms** | 2.7× |
| dump → reload | 22 ms | 68.8 ms | **167.5 ms** | 7.6× |
| per-quad auto-commit vs batch of 200 | — | 50 vs 7.8 µs/quad (6.4×) | **223 vs 16.7 µs/quad (13.4×)** | — |

3 process runs, 20 iterations per query. `bench.txt` holds raw stdout.

**Why path is 388 ms:** Oxilite does compile it — `explain` says "fully compiled to SQL" and emits a
`WITH RECURSIVE` CTE (`explain.txt`). The cost is Turso 0.8's recursive-CTE execution, not a
spareval fallback. This is the single largest regression and it is an engine property, not an
Oxilite one. BGP and graph-scoped queries are genuinely faster than P0.

## G1 — the pure-Rust proof, in full

1. `cargo tree -i cc --target x86_64-unknown-linux-musl` →
   `cc` as a build-dependency of `simsimd 6.5.16` and `aegis 0.9.22`, both under
   `turso_core 0.8.4 → turso 0.8.0-pre.14 → oxilite-turso` (`build-tree.log`, `full-tree.log`).
2. `cargo tree -i bindgen` → build-dependency of `turso_sdk_kit 0.8.4`. Its `build.rs` returns
   immediately on non-Windows, so libclang never ran; it is still in the graph.
3. The C compiler did run. `target/x86_64-unknown-linux-musl/release/build/simsimd/f1895bd6d85a8628/out/`
   contains `722728aa2236e4a5-lib.o` (ELF relocatable compiled from SimSIMD's `c/lib.c`),
   `flag_check.c` → `flag_check`, and `libsimsimd.a`.
4. No C++: `cxx-invoked.log` was never created; the four poison wrappers plus `CXX`/`CXXFLAGS`
   pointed at a fail-and-log script and the build succeeded.
5. `cargo build -v` has no `cc1`/`.c` line because the `cc` crate runs the compiler silently;
   absence in the log is not proof. The objects are.

**Why the C is not optional in 0.8:** `turso_sdk_kit 0.8.4` depends on `turso_core` *with default
features*, and `turso_core`'s default set includes `simd = ["dep:simsimd"]`. The `turso` 0.8 crate
exposes no `simd` feature, so a consumer cannot turn it off. `aegis` is already pure Rust here
(`pure-rust` feature is on by default through `turso_sdk_kit`), so crypto is not the problem —
SimSIMD is. `turso 0.9.0-pre.9` (installed locally) does expose `simd` as a removable default
feature, but `oxilite-turso 0.10.0` pins `=0.8.0-pre.14`.

## Durability transcripts

`durability-turso.sh` / `durability-turso.txt` (same injection points as P1):

```
stage 1: kill during one atomic 200,000-quad insert
  files: db 4,096 B + turso-stage1.db-wal 856,992 B
  reopen: len=2500 g1_type=1250 g1_label=1250 g2_type=0 g2_label=0 path=0
  validate() ok
stage 2: kill after the second committed batch, no flush
  files: db 4,096 B + wal 2,158,912 B ; reopen len=5000, validate ok
stage 3: kill after flush() (documented no-op)
  files: db 4,096 B + wal 3,691,552 B ; reopen len=7500, validate ok
```

No partial batch at any point; a fresh process recovers from the WAL with no repair.

**Durability semantics — Turso's, not SQLite's.** Turso's pager has a `SyncMode` and issues
`libc::fsync` on the WAL (`turso_core/storage/wal.rs`, `io/unix.rs`); unlike the rusqlite backend's
`journal_mode=WAL, synchronous=NORMAL`, the mode is **not** exposed through `turso::Builder` in
0.8.0-pre.14, so a service cannot choose FULL/NORMAL/OFF. `Store::flush()` is a documented no-op.
Process-kill safety is proved above; **power-loss behaviour was not measured and cannot be
configured**. The main db file stays at 4 KiB and the WAL grows (3.7 MB after 7,500 quads);
nothing in Oxilite's surface requests a WAL checkpoint, so disk growth is unbounded until the
engine does it itself — not measured at scale.

## R1–R11 fit

| # | Contract | Verdict |
|---|---|---|
| R1 | ordered SPO/POS/OSP iteration | Indexes exist (`quads` indexes, graph index); no documented index-order iterator, same as P1. |
| R2 | atomic batch across quads and indexes | **Yes**: one `SAVEPOINT oxilite_request` per atomic request; proved by stage 1 rollback. |
| R3 | crash recovery to last committed batch | Yes, proved. |
| R4 | fsync-per-commit + periodic sync modes | **No mode API**; Turso fsyncs internally but the mode is internal. `flush()` no-op. |
| R5 | point reads and prefix scans | `contains`, `quads_for_pattern`, SQL indexes. |
| R6 | snapshot reads pinned to a commit version | **Yes, natively** — see the transcript below. |
| R7 | bulk ingest without per-quad fsync | `extend`, `load_from_reader`, `bulk_loader`; 13.4× faster than per-quad. |
| R8 | named-graph scoping | Yes (`git`-free probe: g1/g2 counts, `GRAPH` queries). |
| R9 | offline rewrite, no online compaction | Satisfied; dump/reload byte-identical. |
| R10 | no RocksDB compat/CF/tuning | Satisfied. |
| R11 | validity ranges, retraction, version-pinned queries | Version-pinned queries yes; per-commit change log exists; validity ranges/retraction still service code. |

`interactive_transactions` is reported `true` by `Capabilities::native()`, and `begin()/commit()/rollback()`
map to savepoints, but the service contract is one atomic request per tool call; `Store::start_transaction`
does not exist. `Store::open_turso_with_options` is the option-carrying entry point.

### R6 transcript (`versioning.txt`)

```
versioning: head_tick=3 commits_in_history=5 changes_since_prev=2501
  diff_head1_head=499 live_quads=2499 as_of_tick_3_quads=2000
  load_2000_us=454181 as_of_query_us=1289
```

`Versioning::Log` DDL (including the three triggers and the `WITHOUT ROWID, STRICT` change log
adapted to `STRICT`) executes on Turso 0.8. `as_of` returns the earlier state. Cost: versioned
ingest is 227 µs/quad vs 16.7 µs/quad batched (13.6×; P1 rusqlite measured ~2×). No versioning
feature is missing on this backend.

## What Turso 0.8 does and does not support (as observed, not assumed)

- Works: schema creation, `STRICT` tables, named graphs, SPARQL BGP/path/graph compilation,
  savepoints with rollback, triggers (versioning), `PRAGMA quick_check` via `validate()`, dump/reload.
- Slow: recursive CTEs (the `:next+` path), ~318× the P0 baseline.
- Unavailable/undisclosed: any sync/durability mode, WAL checkpoint control, FTS5 (rejected by
  `oxilite_turso::adapt`), `WITHOUT ROWID` clustering (adapted to rowid + unique index).
- Pre-release: `turso = "=0.8.0-pre.14"`, a hard pin; 0.9 is a different feature surface.

## Verdict and decision input for the ADR

| Gate | Pass/fail |
|---|---|
| G1 pure Rust | **FAIL** — SimSIMD C compiled via `cc`; `bindgen` in the build graph |
| G2 compatibility | PASS |
| G3 durability | PASS (process-kill; power-loss unverified) |
| G4 size ≤ 8 MiB | **FAIL** — 15.85 MiB |
| G5 performance | **FAIL** — load 7.7×, path p95 318× |
| G6 R6 on Turso | PASS |
| G7 API/contract | recorded; R4 has no mode API |

**Does Oxilite+turso beat the redb fork on risk? No — on convenience only.** It keeps Oxilite's
API, SPARQL surface, atomic per-request semantics and, unexpectedly, R6. But it fails the two
gates that define the candidate: the shipped binary contains compiled C (SimSIMD), and it is
15.85 MiB against an 8 MiB hard ceiling with no feature to drop. The redb fork stays pure Rust and
has a plausible path inside the size budget (P0 3.91 MiB; Oxiland+Fjall 4.68 MiB), at the cost of
the fork diff. If the owner ever relaxes both the pure-Rust rule and the size ceiling, this backend
is the cheapest R6 story in the comparison — but then the engine's recursive-CTE regression and
unconfigurable durability become the new objections.

Recorded limits: `/tmp` is tmpfs, so all latency is optimistic; 12.5k quads only; one host;
power-loss durability not tested; the WAL-growth question is unanswered at scale; the
15.85 MiB figure is for this runner, and a size audit of what the Rust SQLite engine contributes
was not done. Semgrep (local CLI, `--config=auto`) on `src/main.rs`: **0 findings, 0 errors**.

## Reproduce

```
# build (poison CXX on PATH; musl gcc as C compiler)
PATH=$PWD/poison-bin:/tmp/opencode/oxi-inspect/musl/bin:$PATH \
CC_x86_64_unknown_linux_musl=x86_64-linux-musl-gcc \
CXX=$PWD/fail-cxx.sh CXXFLAGS=-nostdinc++ \
cargo build --release --target x86_64-unknown-linux-musl -v
# gates
<binary> bench <db>; <binary> openbench <db>; <binary> reload <dump> <db>
<binary> crud <db>; <binary> quadcost <db>; <binary> versioning <db>; <binary> explain <db>
./durability-turso.sh
```

Artifacts here: `HYPOTHESIS.md`, `REPORT.md`, `bench.txt`, `versioning.txt`, `explain.txt`,
`durability-turso.{sh,txt}`, `build-verbose.log`, `build-tree.log`, `full-tree.log`,
`semgrep.json`, `src/main.rs`, `Cargo.{toml,lock}`.
