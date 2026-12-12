# P2 — Oxigraph 0.5.14 fork + redb 5.0.1

Spike for issue #27, stage P2. Criterion frozen at 2026-12-12T21:43Z in `HYPOTHESIS.md`; this report
does not soften it. Resumed after a quota failure with the adapter and the 17 `cargo check` errors
already on disk.

**Verdict: the fork clears purity, size, compatibility, durability, R6 substrate and the transform
axes, and fails only the frozen G5 load ratio (6.7–7.0× vs the 5× limit). Query p95 passes.
Elapsed since freeze: 13 min** (21:43Z → 21:56Z); the resumed portion was ~8 min. Nothing inside
`/home/mike/Projects/graph-rag` was modified; no git command was run.

## Fork shape and diff

The working fork and its transcripts are at `.scratch/spike-27-p2-redb/` (gitignored); the diff in
this repo is the durable record.

`oxigraph-fork/` = oxigraph 0.5.14 plus:

| File | Change | +/− |
|---|---|---|
| `src/storage/redb.rs` | new adapter (1,341 lines) + 64-line G7/R6 test | +1,405 |
| `src/storage/mod.rs` | `StorageKind::Redb` arms, table/re-export cfg, `Path`/`StorageOptions`/`flush`/`compact`/`backup` cfgs | +165 / −7 |
| `src/store.rs` | `Store::open` + `Store::flush` cfg widened to `any(rocksdb, redb)` | +8 / −2 |
| `src/storage/binary_encoder.rs` | module cfg widened | +1 / −1 |
| `Cargo.toml` | `redb` feature + optional `redb = "5.0.1"` | +5 |
| `Cargo.lock` | redb tree added (lockfile noise) | +22 / −32 |

Diff: `27-p2-redb-fork.diff` (2191 lines), recorded with
`diff -ruN -x target -x .git oxigraph-pristine oxigraph-fork`. Excluding the lockfile that is
**1,584 added / 10 removed** lines; every source change is in `storage/` plus the allowed wiring in
`store.rs` and `Cargo.toml`. Fail-fast "adapter escapes `storage/`" is not triggered.

Adapter design: nine quad indexes (3 default graph, 6 named graph) using the same binary encoding as
the RocksDB adapter, `id2str`, `graphs`, and a `meta` table holding `head_version`. Writes are
buffered as `Op`s and applied in one redb write transaction per Oxigraph transaction/commit;
`Durability::Immediate`. Snapshots use redb read transactions; the write-transaction reader
re-seeks with owned range bounds (no range collection into memory).

## Gate table (P0 frozen numbers: 3.91 MiB, 22.3 ms load, BGP p95 4.57 ms, path p95 1.23 ms,
## graph p95 0.41 ms, dump 10.1 ms, 9.18 MiB RSS)

| Gate | Criterion | Result | Evidence |
|---|---|---|---|
| G1 pure Rust | no `cc`/`bindgen`/`rocksdb`/C `-sys`, no C object, gcc only links | **PASS** | `tree.txt`: 130 lines, no matches for `cc`, `bindgen`, `rocksdb`, `-sys`; `find target -name '*.o'` = 0; build under poison `CXX` logged zero invocations; rustc invoked `-C linker=x86_64-linux-musl-gcc` only |
| G2 compatibility | 12,499 load; g1/g2 scoping; CRUD across reopen; BGP/path/graph; dump = fixture; reload identical | **PASS** | `verify`: len=12,499, g1 type/label 2,500/2,500 (+ path 2,499 = 7,499), g2 2,500/2,500 = 5,000, `validate()` ok; `crud` insert/update/delete/reopen ok; queries 5,000/2,499/2,500; dump md5 `bb3d2fd5…` = fixture line-set; reload 12,499 with same counts |
| G3 durability | kill -9 at the three P1 points | **PASS** | `durability.txt`: 2,500 / 5,000 / 7,500 after SIGKILL, `validate()` ok each time, no partial batch |
| G4 size | stripped static-musl ≤ 8 MiB | **PASS** | **5,100,360 B = 4.86 MiB**, 3.14 MiB headroom; `static-pie linked, stripped` |
| G5 load | ≤5× P0 = 111.5 ms | **FAIL** | 150,101–156,801 µs = **6.73–7.03×**; `extend` alone (parse excluded) 135–149 ms, so the cost is redb inserts, not N-Quads parsing |
| G5 query p95 | ≤3× P0 | **PASS** | BGP 6.24–6.84 ms (1.37–1.50×), path 2.95–3.02 ms (2.40–2.45×), graph 0.39–0.40 ms (0.95–0.97×) |
| G6 R6 | monotonic commit version; read can pin it | **PASS (adapter substrate)** | `head_version` bumped in every commit (normal, readable, bulk, transform); test pins a reader at version 1 and observes len 1 while head commits version 2; not exposed through `Store`/SPARQL |
| G7 transform axes | one transaction: allocate version, CAS on head, unique transform id, N quads + metadata | **PASS (design + test)** | `commit_transform`; `transform.txt` proves success, stale-CAS rejection, duplicate-id rejection, and atomic visibility of quads + version |
| G8 diff | confined to `storage/` + wiring; line count | **PASS** | see table above; 1,584/10 source lines |

Reference metrics (not gated): open existing store 424–429 µs; dump 27.7–29.2 ms (2.7–2.9×);
peak RSS 31.0–31.0 MiB (3.4× P0); on-disk store 8.6 MiB per 12.5k quads.

Raw transcripts: `bench-final.txt`, `extend-final.txt`, `durability.txt`, `transform.txt`,
`build.log`, `check.log` (0 errors), `tree.txt`, `semgrep.json`.

## Pure-Rust proof

Build command (poison CXX, musl C compiler allowed only as linker):

```
PATH=/tmp/opencode/spike-27-p0/poison-bin:$PATH:/tmp/opencode/oxi-inspect/musl/bin \
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=x86_64-linux-musl-gcc \
CC_x86_64_unknown_linux_musl=x86_64-linux-musl-gcc \
CXX=/tmp/opencode/spike-27-p0/fail-cxx.sh CXXFLAGS=-nostdinc++ \
cargo build --release --target x86_64-unknown-linux-musl -v
```

Result: exit 0, 31.5 s cold; `cxx-invoked.log` absent/empty; 0 C/C++ objects in `target/`; the only
non-rustc tools are the musl assembler/archiver invoked by rustc and `x86_64-linux-musl-gcc` as the
linker. `cargo tree -e normal,build --target x86_64-unknown-linux-musl` has `redb v5.0.1` and
`libc v0.2.191` (pure Rust FFI declarations, no build script) and no `cc`, `bindgen`, `rocksdb` or
`*-sys`. `Store::open` selects redb: the only enabled backend feature is `redb`, and the runner
creates `db-bench-*/store.redb` (not a RocksDB directory).

## Durability

`Durability::Immediate` (redb 5.0.1 has only `Immediate` and `None`; `Eventual` no longer exists).
Stage 1 kills inside one atomic `extend` of 200,000 quads: the transaction never commits → 2,500.
Stage 2 kills after a returned `extend` with no explicit flush → 5,000. Stage 3 kills after
`flush()` (no-op: commits are already durable) → 7,500. Every reopen ran `validate()` clean.

```
stage1: READY → SIGKILL → len=2500 g1_type=1250 g1_label=1250 validate ok
stage2: READY → SIGKILL → len=5000 g1_type=2500 g1_label=2500 validate ok
stage3: READY → SIGKILL → len=7500 g1_type=2500 g1_label=2500 g2_type=1250 validate ok
```

Caveat: `/tmp` is tmpfs, so fsync costs are optimistic. A `kill -9` cannot distinguish `Immediate`
from `None` because the OS page cache survives process death; only power loss would. `None` was not
measured.

## R6 / R11 answers

- **R6 (commit-version pinning): the substrate is native.** Every commit increments
  `head_version` in the same redb transaction as the quads. A read transaction (snapshot) reads that
  table as of its start, so it is pinned: the test holds a reader at version 1 while version 2
  commits and still sees 1 quad / `commit_version() == 1`. Not reachable from `Store` yet: the
  adapter methods are private to `storage/`, so service code (or a small `Store::open`/query option
  extension) must plumb an `as_of` version. redb retains MVCC history only while a read transaction
  holds the old pages; there is no durable time-travel index, so "as of an arbitrary old version"
  needs an explicit history table in service code.
- **R11 (validity ranges/retraction): service code, unchanged.** The adapter stores no per-commit
  quad change log and no valid-from/valid-to columns. `commit_transform` gives the transaction
  shape needed to write such metadata atomically, but the schema and query semantics remain service
  code. redb does not make R11 cheaper than Oxilite did.

## Transform axes (G7)

`RedbStorage::commit_transform(quads, expected_head, transform_id)` in one redb write transaction:
allocates `head + 1`, rejects `expected_head != head`, rejects a transform id already in `meta`,
applies N quad puts, writes `head_version` and `transform:<id>`, sets durability, commits. Test
proves all four axes and that a failed CAS/id leaves the version unchanged. Cost is one redb commit
(one fsync with `Immediate`) per transform; not separately benchmarked beyond the 0.01 s test.
Exposure: adapter-private today; a service layer needs a public façade method to call it.

## ADR input

1. **Purity is solved.** This is the first candidate with a genuinely C-free build and a 4.86 MiB
   binary, leaving 3.14 MiB of headroom.
2. **The blocking number is the load ratio, not correctness.** 150–157 ms is 6.7–7.0× the in-memory
   P0 (22.3 ms), because redb has no SST bulk-load equivalent: 12.5k quads × 6 named-graph index
   puts + ~12.5k deduplicated `id2str` puts ≈ 87k B-tree inserts at ~1.7 µs each. Queries, CRUD,
   dump/reload, durability and size all pass. If the ADR keeps "load ≤5× P0" literally, P2 fails and
   the bespoke store stays the fallback; if the gate is restated (e.g. ≤8×, or disk-vs-disk), this
   fork clears everything else.
3. **R6 is nearly free, R11 is not.** Keep the commit-version/transform primitives; expect service
   code for `as_of` plumbing and validity/retraction.
4. **Fork maintenance is small but real:** ~1.3k adapter lines plus 179 wiring lines against
   0.5.14; the adapter mirrors the RocksDB adapter closely enough to port future upstream changes.
5. **On-disk size is a new fact:** 8.6 MiB for 12.5k quads (~700 B/quad) due to 9 indexes and redb
   page allocation. Not gated, but relevant for dataset sizing.

Semgrep 1.189.0 local CLI, `--config auto`, on the four changed Rust sources: **0 findings**
(`semgrep.json`).

## Surprises found while finishing

- redb does not create tables on database open; the adapter's first functional run failed with
  `Table 'dspo' does not exist` until `open` created all 12 tables. `cargo check` cannot catch this.
- Deduplicating repeated `id2str` puts within a commit cut load from 162–164 ms to 150–157 ms;
  the remaining cost is index inserts.
- Opening an existing store is 0.43 ms, and BGP is 1.4× P0 — the slow path is bulk insert only.

## Files

`HYPOTHESIS.md`, `REPORT.md`, `oxigraph-pristine/`, `oxigraph-fork/`, `runner/` (path dependency,
`default-features = false, features = ["redb"]`, fat LTO, codegen-units=1, panic=abort, strip, musl),
`27-p2-redb-fork.diff`, `check.log`, `build.log`, `tree.txt`, `bench-final.txt`, `extend-final.txt`,
`durability.sh`/`durability.txt`, `transform.txt`, `semgrep.json`/`semgrep.err`, `cxx-invoked.log`
(absent = no CXX).
