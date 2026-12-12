# 26 — Persistence for a SPARQL-over-RDF service: the minimal contract and the options

> **Measurement note (added after #27 P0).** The 529,160 B (0.50 MiB) in-memory figure above is a store-only build. A memory-only binary that also parses N-Quads and evaluates SPARQL measures **3,910,000 B (3.91 MiB)** stripped, built by hand in P0 with `default-features = false`. Quote 3.91 MiB, not 0.50 MiB, as the achievable floor; the deltas against the 8.32 MiB RocksDB build and the 8 MiB budget should be read against that.

Research report for GitHub issue #26 (`Storage backend: is Oxigraph's RocksDB a removable dependency?`).
Written 12 December 2026.

**Framing.** The owner added a correction to #26 while this report was being written (issue comment,
12 December 2026): *the job is a persistence layer for the graph, not a port of a storage engine.*
This report therefore starts from the access patterns a SPARQL-over-RDF service actually has, derives
the minimal storage contract, and evaluates the options against that contract. A RocksDB port is one
row in the comparison; it is not the frame.

**Method.** I read Oxigraph 0.5.14 from the published crate and the current `main` tree, the
CHANGELOG and the upstream issues that decided its backend. I read the pure-Rust KV crates' source
and READMEs, the two existing Rust RDF stores that matter here (Oxiland and Oxilite), and RocksDB
11.0.4 as vendored by `oxrocksdb-sys` 0.5.13. I built three static-musl probes on this machine to
measure the artefact cost. Estimates are labelled as estimates; measurements were run on 12 December
2026.

This report does not re-argue [20-rdf-stack.md](20-rdf-stack.md). That report established that
Oxigraph 0.5.14 is the only maintained general-purpose Rust RDF store and that its default build is
RocksDB/C++ backed. This report answers the narrower question: **what must a persistence layer for
this service actually provide, which options meet it, and what does each cost?**

---

## 0. The short version

**The contract is small.** A SPARQL-over-RDF service needs ordered byte-key iteration with prefix
scans, atomic multi-key commits, a consistent snapshot per query, read-your-writes inside a write
transaction, crash recovery, and a durability mode. It does **not** need RocksDB's compaction
policies, column-family tuning, bloom filters, SST format, backup engine, multi-writer conflict
detection, or on-disk compatibility. Section 2 states this as a table.

**RocksDB is replaceable, and the cheapest replacement is not a RocksDB port.** In order of
increasing work:

1. **Memory-only + dump/load** — no new dependency, 0.50 MiB, O(n) startup, durability only at dump
   points. Adequate for a bounded corpus; no storage engine at all.
2. **Write-through KV over the in-memory `Store`** — Oxigraph's query engine stays in memory; every
   quad is also written to a redb/fjall keyspace and loaded back at open. This is the design Oxiland
   already ships on Fjall. A few hundred to a few thousand lines, days to weeks.
3. **Pure-Rust KV behind Oxigraph's private `Storage` enum** — fork Oxigraph and add a redb/fjall
   variant. Reuses the 9-index logic and the whole `Store` API. Days for a spike, weeks for
   production.
4. **Bespoke quad store with SPO/POS/OSP indexes over redb/fjall** — no fork, but you own the
   `Store`/update API and the index selection. 1,500–3,000 lines, weeks. Oxiland is a 10,400-line
   existence proof with five durable backends plus memory.
5. **Existing Rust RDF stores** — Oxiland 0.13.0 is pure Rust on Fjall and uses Oxigraph 0.5.9 for
   SPARQL; Oxilite 0.10.0 is Oxigraph-compatible on SQLite (C, not pure Rust). Both are young and
   both are real options to evaluate before writing anything.
6. **Port RocksDB** — meets every contract item, costs 199,252 compiled C++ LOC plus a C++ test
   suite, and is a multi-year project. It is not needed for this contract.

**Measured artefact cost.** A minimal Oxigraph 0.5.14 + RocksDB static-musl binary is **8,726,208 B
(8.32 MiB)**; the same code with the in-memory backend is **529,160 B (0.50 MiB)**. #16's entire guest
binary was 1,307,384 B against an 8 MiB budget. RocksDB alone exceeds that budget before the service,
TLS, or MCP code is added. A redb hello-world is 1,200,824 B (1.15 MiB); the component measurements
put a redb/Fjall-backed Oxigraph in the 1.5–2.5 MiB range, not the 8 MiB range.

**The owner's "days" hypothesis.** Days is plausible for options 1–3 (dump/load, a write-through
KV, a fork-and-backend); option 4 (a bespoke store) is weeks, not days. Days is not plausible for a
RocksDB port: 199k compiled C++ lines, a test suite the vendored crate deletes, and a
crash/compaction matrix that has taken other teams years. "Porting RocksDB is multi-year" is true;
"replacing the persistence layer is multi-year" is false.

**One important negative.** Oxigraph exposes **no public storage backend extension point**. Its
`storage` module is private, `Storage` wraps a closed two-variant enum, and `Store` has no backend
constructor. A third-party plugin is impossible. Options 2–4 avoid that by not using Oxigraph's
storage layer, or by forking it. The details are in §3.

---

## 1. Access patterns a SPARQL-over-RDF service actually has

The service is a single-process, single-writer store (20 §5.2, §6.5). The workload is not a generic
KV benchmark; it is the pattern mix below. Each row is a storage requirement, not a query-language
feature.

| # | Access pattern | What the service does | What storage must provide |
|---|---|---|---|
| 1 | **BGP matching** | A SPARQL basic graph pattern is a set of triple patterns; any subset of subject, predicate, object, and graph may be bound. `?s ?p ?o`, `?s <p> ?o`, `?s ?p <o>`, `<s> ?p ?o`, graph-scoped variants | A prefix/range scan in an index whose key order matches the bound prefix; not a full scan per pattern |
| 2 | **Property paths / traversal** | `rdfs:subClassOf*`, `:p+`, reachability; repeated BGP joins, often with the object of one pattern bound as the subject of the next | Ordered iteration and point lookups; no special "path index". Path enumeration may require many scans, so latency matters |
| 3 | **Named-graph scoping** | `GRAPH <g> { ... }`, `GRAPH ?g { ... }`, per-tenant/per-schema scoping, empty named graphs | The graph term in the key or a separate graph index; a set of graph names, including empty graphs |
| 4 | **RDFS closure at write time** | Materialise `rdfs:subClassOf`/`rdfs:subPropertyOf` consequences, or write a batch of inferred quads | High write amplification; atomic batch insert; bulk load; not query-time reasoning |
| 5 | **Bulk ingest** | Load Turtle/N-Quads/TriG files, often tens of thousands to millions of quads; the loader must be atomic per batch and memory-bounded | Batched writes, no per-quad fsync, atomic commit, a bulk-load path |
| 6 | **Ordered range scans** | Pagination, `ORDER BY` on encoded terms, prefix export, `LIMIT`/`OFFSET` | Lexicographic ordered iteration and a seek to a prefix/lower bound |
| 7 | **Restart recovery** | Process kill, VM restart, power loss; reopen and read the last acknowledged write | WAL or copy-on-write recovery; a defined durability mode (process-kill vs fsync) |
| 8 | **Snapshot reads** | One SPARQL query evaluates multiple patterns; it must not see a write between the first and last pattern | A consistent read view for the duration of a query/transaction |
| 9 | **Read-your-writes** | `DELETE/INSERT WHERE`, `INSERT DATA` followed by a read in the same transaction, `Store::extend` | A write transaction that can read its own uncommitted changes |
| 10 | **Point lookup / dictionary** | Term → id/string, `contains`, duplicate suppression | Point get/contains |
| 11 | **Graph management** | `CREATE`, `DROP`, `CLEAR`, `COPY`, empty-graph tracking | Atomic graph operations; range delete is convenient, not mandatory |
| 12 | **Backup / export** | N-Quads dump, checkpoint, restore | Optional; a logical dump is a valid backup |
| 13 | **Compression** | Reduce disk/IO for large literals and dictionaries | Optional; LZ4 is what Oxigraph uses |

The non-patterns matter too: there is **no multi-writer requirement** (Oxigraph allows one read-write
`Store`), **no cross-process writer**, **no server wire protocol**, and **no requirement to read a
RocksDB directory** for a greenfield service. Those are the requirements that make a generic
RocksDB-shaped engine look heavier than this service needs.

---

## 2. The minimal contract

The contract below is derived from §1. "Required" means a correct, durable service needs it;
"optional" means it can be emulated, deferred, or bought from the KV; "not required" means RocksDB
has it but this service does not need it.

| Contract item | Status | Why | Acceptable implementations |
|---|---|---|---|
| Ordered byte-key map with prefix/range iteration | **Required** | BGP matching, property paths, pagination | B-tree (redb, LMDB), LSM (fjall, sled), any ordered KV |
| Multiple logical key spaces (or a key prefix per index) | **Required** | 3–9 quad indexes + dictionary + graph set | redb tables, fjall keyspaces, LMDB named DBs, key prefixes |
| Atomic multi-key commit across all index tables | **Required** | A quad must not be half-inserted; an update must be all-or-nothing | KV write transaction / atomic batch |
| Consistent snapshot per query | **Required** | One SPARQL query scans several indexes | KV read transaction or snapshot |
| Read-your-writes inside a write transaction | **Required** | SPARQL Update `WHERE` must see earlier writes in the same request | KV write transaction with read overlay |
| Crash recovery at process-kill level | **Required** | Restart must not expose a torn write | WAL or copy-on-write |
| Power-cut durability mode | **Required, configurable** | The #16 microVM can lose power, not just the process | fsync/persist mode; "write to OS, fsync on demand" is a valid mode if documented |
| Single-writer exclusivity | **Required by the service** | Oxigraph allows one read-write `Store` | Any single-writer KV; no multi-writer needed |
| Bulk-load path | **Required, may be slower** | Ingest millions of quads; a per-quad fsync is not acceptable | Batched transactions; SST ingest is optional |
| Point get/contains | **Required** | Dictionary and duplicate checks | Any KV |
| Range delete | **Optional** | `CLEAR`/`DROP GRAPH` can iterate and delete | Native range tombstone or O(n) emulation |
| Compression | **Optional** | Size/IO only | LZ4 or none |
| Backup/checkpoint | **Optional** | N-Quads export is a valid backup | Logical dump |
| 9 quad index orders | **Not required** | 3 indexes (SPO/POS/OSP) plus the graph term satisfy correctness; 9 is a performance choice | 3–9 indexes |
| 12 column families | **Not required** | Logical isolation, not a physical requirement | Tables/keyspaces/prefixes |
| RocksDB compaction style, bloom/prefix filters, block format, SST ingest, statistics | **Not required** | Performance/maintenance choices | Whatever the KV provides |
| RocksDB `TransactionDB`, write-conflict detection, multi-writer | **Not required** | Oxigraph dropped `TransactionDB` in 0.4.11 and allows one writer | Single-writer KV |
| RocksDB on-disk format compatibility | **Not required** | Greenfield; Oxigraph's logical format is `oxversion = 2` and backend-independent | Any format; migrate by N-Quads dump/load |
| Wire protocol | **Not applicable** | RocksDB is an embedded library; there is no wire protocol | — |

**The contract does not include "be RocksDB".** It includes the six things a SPARQL store needs from
any ordered KV: ordered iteration, atomic batches, snapshots, read-your-writes, crash recovery, and a
durability mode. The rest of RocksDB is either a performance choice or a convenience.

---

## 3. What Oxigraph's existing persistence layer does

This section is evidence about the incumbent, not the frame.

### 3.1 The data layout

Oxigraph does not store RDF terms or quads in RocksDB values. It stores **keys only** in ordered index
tables, plus one dictionary table:

- `id2str` — 16-byte SipHash-128 of a term → the term's string. This is the only table with
  non-empty values in normal operation.
- `spog`, `posg`, `ospg` — the three named-graph index orders with the graph term last.
- `gspo`, `gpos`, `gosp` — the three named-graph index orders with the graph term first.
- `dspo`, `dpos`, `dosp` — the three default-graph index orders (`d` for default; no graph term).
- `graphs` — the set of named graphs, including empty ones.
- `default` — RocksDB's mandatory default column family; holds `oxversion` (currently 2).

That is **12 column families**, 11 of them used by the RDF layer. The code is in
`storage/rocksdb.rs` lines 38–48 and 104–188.

An encoded term is a one-byte type tag plus up to two 16-byte hashes. The common IRI or
literal-by-hash term is 17 bytes; a language-tagged literal with both a value hash and a language
hash is 33 bytes (`WRITTEN_TERM_MAX_SIZE = size_of::<u8>() + 2 * size_of::<StrHash>()`; `StrHash` is
16 bytes). Quad keys are therefore typically 51 bytes for a default-graph quad and 68 bytes for a
named-graph quad, and at most 132 bytes for four 33-byte terms. Values are empty. A default-graph
quad writes 3 index keys; a named-graph quad writes 6, plus dictionary and graph entries.

This is a **pure ordered key-value presence store**. There is no JSON, no serialization, no
RocksDB-specific value format. Any ordered KV table with prefix iteration can hold the same bytes.
That is why the 309-line BTreeMap `fallback.rs` in the 0.3/0.4-alpha tree could implement the same
interface for wasm.

### 3.2 The operations and the transaction model

The RocksDB C API surface used by `rocksdb_wrapper.rs` is small and ordinary: open/close with column
families, point get/put/delete, `WriteBatch`/`WriteBatchWithIndex`, snapshots, iterators with seek,
prefix scans, `delete_range`, flush/compact, checkpoint backup, and SST ingest. The "atomics" that
matter are batch atomicity and snapshot sequence numbers, not a user-facing atomic counter or CAS. No
merge operators, no compare-and-swap, no `TransactionDB`, no backup engine, no user-defined
timestamps, no BlobDB.

The transaction model changed in 0.4.11 (2025-05-21):

> "RocksDB transactions do not rely anymore on `TransactionDB` but on the new `WriteBatchWithIndex`
> API. It means that some write-write conflicts are not detected anymore... but significantly
> increases update speed and enables things like efficient `Store.clear` implementation."

In 0.5.14, `Store::start_transaction()` calls `Storage::start_readable_transaction()`. The RocksDB
implementation creates a snapshot and a `WriteBatchWithIndex`; reads inside the transaction see the
snapshot plus the uncommitted batch. `commit()` is one write of the batch. There is no conflict
detection, no multi-writer, no locking transaction. Oxigraph already enforces one read-write `Store`.

`Store::insert` starts a transaction, inserts one quad, and commits. `Store::extend` and the bulk
loader batch many quads into one commit, which is the path that matters for ingest.

### 3.3 The abstraction is private

Three facts prove there is no third-party backend seam:

1. `lib/oxigraph/src/lib.rs` declares `mod storage;`, not `pub mod storage;`.
2. `storage/mod.rs` defines `pub struct Storage { kind: StorageKind }` over a closed enum with
   exactly two variants, `RocksDb` and `Memory`; every operation matches on it. There is no
   `pub trait Storage` and no `Store::open_with_backend`.
3. `store.rs` has `pub struct Store { storage: Storage }` and `pub(super) fn storage()`. The only
   storage items re-exported publicly are the error types.

The only public seam is at the query layer: `spareval` 0.2.10's `QueryableDataset` trait, used by
`SparqlEvaluator::on_queryable_dataset` (0.5.14, `sparql/mod.rs:601`). It gives read-only SPARQL
evaluation over custom data; it does not give `Store`, updates, transactions, or persistence. A
direct `spareval` dependency must match Oxigraph's version (0.2.10 for 0.5.14).

### 3.4 The backend history, in one table

| Version/date | Backend | Status | Reason, if documented |
|---|---|---|---|
| 0.1.0 (Aug 2020) | Memory, Sled, RocksDB | Three stores | Initial release notes |
| 0.2.x (2021) | Memory, Sled, RocksDB | Sled optional; `SledStore` public | `SledStore` docs warned: "Sled is not stable yet and might break its storage format" |
| 0.3.0 (2022-03-19) | RocksDB only on native; wasm kept a BTreeMap fallback | `SledStore` and `MemoryStore` removed; `RocksDbStore` renamed `Store` | CHANGELOG; issue #143 says Sled 1.0 was postponed and development had slowed, and RocksDB was chosen for "stability and features" despite "very slow build time, requires a C++ compiler" |
| 0.4.0-alpha.7 (2024-05-18) | RocksDB + in-memory | Memory returns as the new `Store::new()` | New hash-set/linked-list MVCC implementation |
| 0.4.0-alpha.8 (2024-08-22) | RocksDB + in-memory | "secondary" storage mode removed | "quite buggy, especially with RocksDB 9" |
| 0.5.14 (2026-12-09) | RocksDB + in-memory | Two variants; wasm memory only | Confirmed in `storage/mod.rs` |

Issue #199 ("Make the backends selectable (and maybe add more)") has been open since 2022-04-19. The
maintainer's reply is the current policy: it is "definitely doable but challenging", not on the
roadmap, and the suggested escape hatch is to reuse `spargebra`/`sparesults` with a custom SPARQL
processor. That is exactly the "use Oxigraph as a query engine, not a store" option in §4.

---

## 4. The options, evaluated against the contract

### 4.1 Option A — keep Oxigraph + RocksDB

**Contract fit:** all of §2. RocksDB provides ordered keys, column families, atomic batches,
snapshots, read-your-writes, WAL/crash recovery, range delete, compression, bulk SST ingest, and
checkpoint backup. Oxigraph's code already uses them.

**Cost:** the C++ dependency and the artefact. Measured 8,726,208 B for a minimal static-musl
Oxigraph + RocksDB binary, versus 529,160 B for the same Oxigraph in memory. Build needs a C++20
musl cross-compiler, `libclang` for bindgen, and a full RocksDB compile (1m51s on 24 vCPU in my
probe). Licences are compatible (Apache-2.0 option for RocksDB; Oxigraph MIT/Apache-2.0).

**Verdict:** meets the contract, fails the project's pure-Rust/size goals. It stays as the reference
implementation for correctness and performance comparisons.

### 4.2 Option B — pure-Rust KV behind Oxigraph's private `Storage` enum (fork)

**What it is:** fork `oxigraph` 0.5.14, add a `redb` or `fjall` feature and a `StorageKind` variant,
and copy the existing 9-index key encoding and `quads_for_pattern` dispatch (roughly
`storage/rocksdb.rs:440–684`). The `Store` API, SPARQL engine, updates, and tests stay.

**The pure-Rust KV field.** Versions and dates from crates.io; API claims from each crate's
README/source at that version.

| KV | Version (date) | Engine | Ordered iteration | Transactions / snapshots | Crash safety | Licence | Fit |
|---|---|---|---|---|---|---|---|
| **redb** | 5.0.1 (2026-12-02) | Copy-on-write B+tree | Range | ACID; one writer at a time; MVCC readers; savepoints | Crash-safe; `Durability::Immediate` default; `None` is in-process only | MIT OR Apache-2.0 | **Strong**, if writes batch |
| **fjall** | 3.1.13 (2026-10-25) | LSM (`lsm-tree`) | Range, prefix | `SingleWriterTxDatabase` / `OptimisticTxDatabase`; MVCC snapshots | Journal; default flush to OS (RocksDB-like); `persist(SyncAll)` for fsync | MIT OR Apache-2.0 | **Strong**, closest to RocksDB |
| **persy** | 1.8.1 (2026-06-30) | COW + WAL | Index range | ACID; **read-committed** isolation | WAL, crash recovery | **MPL-2.0** | Weak: wrong isolation for snapshot reads |
| **sanakirja** | 2.0.0-beta.3 (2026-07-06) | COW B+tree | B+tree | Multi-version with fixed version count; writers exclusive | Commit flushes mmap; low-level, no WAL/database contract | MIT OR Apache-2.0 | Weak: a B+tree library, not a KV |
| **sled** | 0.34.7 (2021-09-12); 1.0.0-alpha.124 (2024-10-11) | LSM | Range | ACID; write batches | WAL; fsync every 500 ms | MIT OR Apache-2.0 | Reject: beta, format will change, 1.0 promised 2021 |
| **heed / LMDB** | 0.23.1 (2026-10-26) | LMDB B+tree (C) | Range | ACID; single writer; MVCC readers | Crash-safe; fsync on commit | heed MIT; LMDB OpenLDAP 2.8 | Not pure Rust; C fallback |

Only redb and fjall are serious first choices. Persy's read-committed isolation is the wrong shape
for a query that scans several indexes. Sanakirja is a B+tree library, not a database. Sled is beta,
its on-disk format still changes before 1.0, and its last stable release is from 2021. Heed is a good
LMDB wrapper but compiles C. For scale, redb is 61,390 lines and fjall + lsm-tree is 42,875 lines;
you are reusing those engines, not writing them.

**Contract fit:**

| Contract item | redb 5.0.1 | fjall 3.1.13 |
|---|---|---|
| Ordered prefix/range iteration | Yes (B+tree) | Yes (LSM) |
| Multiple key spaces | Tables | Keyspaces |
| Atomic multi-key commit | Write transaction | Batch / `SingleWriterTxDatabase` |
| Snapshot per query | Read transaction; `range_owned` holds the guard | `Snapshot` |
| Read-your-writes | Write transaction | `SingleWriterTxDatabase` transaction |
| Crash recovery (process kill) | Yes, with `Durability::Immediate` (the default) | Yes; journal writes to OS, like RocksDB |
| Power-cut durability | `Immediate` fsyncs | `persist(SyncAll)` |
| Single writer | Yes (one write txn at a time) | Yes (`SingleWriterTxDatabase`) |
| Bulk load | Batched write txn | Batched write txn |
| Range delete | Emulate by iteration | Emulate by iteration |
| Compression | None | LZ4 default |

**The redb catch:** `Durability::Immediate` fsyncs on every commit, and `Store::insert` commits per
call. `Durability::None` is **not** a substitute for RocksDB's default: redb documents it as not
persisted to disk until a later `Immediate` commit, so `kill -9` can lose the write. A redb backend
must either batch writes (SPARQL Update request, `extend`, bulk loader) or accept fsync per insert;
if the workload is quad-by-quad, fjall is the better backend.

**The fjall catch:** a database may not be opened by separate processes (README warning). Oxigraph's
`open_read_only` is already documented as undefined behaviour while a writer is active, so this is
not a new limitation, but it removes multi-process read-only inspection. Default durability matches
RocksDB's (flush to OS, not disk); `persist(SyncAll)` is the power-cut mode.

**Cost:** `fallback.rs` is a working KV-shaped backend in 309 lines; `rocksdb.rs` is 1,818 lines
including tests, bulk load, and backup. A first redb/fjall backend that returns errors for
backup/compact/read-only is plausibly 400–900 lines plus the copied index dispatch. Estimate: **2–5
agent-days for a spike that passes the store tests; 2–4 weeks for production quality** (durability
modes, bulk load, backup/export, performance). The fork has a maintenance tail: the storage module
changed between 0.4 and 0.5, so expect a rebase per Oxigraph release.

**Verdict:** the cheapest way to keep Oxigraph's `Store` API. It meets the contract with either redb
(batch writes) or fjall (closer to RocksDB). It is a fork, not a plugin.

### 4.3 Option C — write-through KV over the in-memory `Store`

**What it is:** do not touch Oxigraph's `Storage` at all. Keep `Store::new()` as the in-memory query
engine, and write every quad to a separate pure-Rust KV (fjall or redb) as the durable copy. At open,
iterate the KV and `insert` the quads into the in-memory `Store`. This is the design Oxiland 0.13.0
ships: "Oxigraph still provides the in-memory query engine; Fjall holds the durable copy of every
quad."

The durable interface is much smaller than Oxigraph's storage interface:

```
backend_id
ensure_format
migrate_legacy_to_v1
load_into(&Store)
sync
insert_quad(&Quad)
remove_rdf_equal(&Quad)
clear_quads
replace_all_from_store(&Store)
capabilities
```

That is ten methods, not the ~30 methods of `Storage`/`StorageReader`/`StorageTransaction`/
`BulkLoader`.

**Contract fit:** ordered KV, atomic single-quad writes, crash recovery, durability modes, and
compression come from the KV. Snapshot reads come from the in-memory `Store`. The gaps:

- **Startup is O(n):** every quad is loaded into memory at open. For a bounded ontology corpus this
  is fine; for a growing dataset it is a restart-time problem.
- **Memory is O(n):** the working set is in memory, plus the KV's cache. Two copies of the graph.
- **Transaction commit is not truly incremental in Oxiland's design:** after an Oxigraph transaction
  commits, `replace_all_from_store` reconciles the durable copy by iterating the in-memory store.
  Single inserts use `insert_quad`; a large transaction can be O(n) on disk. This is a design
  trade-off to measure, not a hidden free lunch.
- **Atomicity across memory and disk is a seam:** a crash between the in-memory commit and the KV
  write is handled by reloading from disk, but the window exists. Oxiland's code has fault-injection
  tests around it; a production service needs the same.
- **No bulk-load advantage:** loading a large file still inserts into the in-memory `Store` and the
  KV; the memory store's bulk loader is not used by this pattern unless you write one.

**Cost:** a one-backend write-through layer is a few hundred lines (Oxiland's full crate is 10,443
lines with five durable backends, format migration, C ABI, Python bindings, and tests; a one-backend
subset is much smaller). Estimate: **2–4 agent-days for a spike; 2–3 weeks for production** including crash
tests. No fork, no private API, no C++.

**Verdict:** the cheapest pure-Rust persistence path if the corpus fits in memory and O(n) startup is
acceptable. It is the option the owner's framing most directly invites: persistence for the graph,
not a storage-engine port.

### 4.4 Option D — bespoke quad store with SPO/POS/OSP over redb or fjall

**What it is:** own the store API. Use `oxrdf` terms (or Oxigraph's model), encode terms, maintain
three indexes (SPO, POS, OSP) with the graph term in the key or a fourth graph index, and evaluate
SPARQL through `spareval::QueryableDataset` or a higher-level store like Oxiland. This is the
"bespoke quad store" the owner asked to price against the contract.

**Contract fit:** ordered iteration, atomic batches, snapshots, read-your-writes, crash recovery, and
durability come from redb/fjall. The gaps are in the query layer and index selection:

- With 3 indexes, `?s ?p ?o` can scan SPO; `<s> ?p ?o` scans SPO; `?s <p> ?o` scans POS; `?s ?p <o>`
  scans OSP; graph-scoped patterns need the graph term as a prefix or a fourth index. Any subset is
  answerable, but the worst case (predicate and object both unbound) is a larger scan than a 9-index
  store would choose.
- Write amplification is lower: a named-graph quad writes 3 index keys instead of 6, so RDFS closure
  and bulk ingest are cheaper than Oxigraph's 9-index layout. That is a real advantage for the
  closure-at-write-time pattern.
- You own SPARQL Update semantics, empty-graph tracking, `CLEAR`/`DROP`, and the `Store` API. Using
  Oxigraph's `spareval` for query evaluation does not give you updates.

**Cost:** a one-backend, three-index store is plausibly 1,500–3,000 lines: term encoding, three index
tables, the 8-case bound-pattern dispatch, graph set, atomic update path, snapshot reads, bulk load,
and tests. Estimate: **1–3 weeks for a spike; 4–8 weeks for production**. Oxiland is a 10,443-line
existence proof with five durable backends and a C ABI; a one-backend subset is smaller. This is not a
RocksDB port and must not be priced against RocksDB parity: no compaction, WAL, SST format, or
compaction filters are required, because redb/fjall provide the durable KV.

**Verdict:** the option to price if the owner wants no fork and a smaller write amplification. It is
weeks, not years, but it is more code than Option B or C and its query performance is unproven.

### 4.5 Option E — existing Rust RDF stores

| Store | Version (date) | Storage | Pure Rust? | Contract fit | Maturity |
|---|---|---|---|---|---|
| **Oxigraph** | 0.5.14 (2026-12-09) | RocksDB + memory | No (RocksDB C++) | All | Maintained; pre-1.0; single-writer |
| **Oxiland** | 0.13.0 (2026-08-06) | Fjall default; redb, LMDB, RocksDB, SQLite optional | Yes for the primary crate (forbids unsafe); uses Oxigraph 0.5.9 for model/SPARQL | Ordered KV, named graphs, transactions, sync, read-only, N-Quads backup, SPARQL 1.1 | Young; 457 downloads; 10,443 LOC; 5 durable + memory |
| **Oxilite** | 0.10.0 (2026-11-03) | SQLite (bundled C, dylib, D1) | No (SQLite C) | Oxigraph-compatible API; Oxigraph store tests and W3C manifest runner pass; named graphs, SPARQL 1.1, updates, RDFS/OWL QL reasoning | Young; 516 downloads; same API as Oxigraph |
| **Sophia** | 0.10.0 (2026-05-19) | None | Yes | Not a store; RDF API/parsers | Maintained toolkit |
| **`rdf-store-*`** | 0.5.0 (2026-10-04) | SQLite, Turso, Postgres, Valkey, Neo4j, IDB, Virtuoso | Mixed; external DBs | Adapters, not an embedded pure-Rust store | Maintained |
| **rudof_rdf** | 0.3.48 (2026-12-12) | Backends | Mostly Rust | Validation/endpoints, not a general store | Active |

**Oxiland** is the most important find. It already implements the architecture this report would
otherwise propose: Oxigraph 0.5.9 for RDF/SPARQL, a pluggable durable store with Fjall as the default
and redb/LMDB/RocksDB/SQLite as alternatives, named graphs, transactions, explicit sync, read-only
open, and N-Quads backup. Its durable interface is the narrow ten-method write-through contract in
§4.3.
It is pure Rust for the primary crate and Apache-2.0/MIT. It is also young (0.13.0, 457 downloads,
10,443 LOC), its API is its own (`Model`, `Query`, `OpenOptions`), not Oxigraph's `Store`, and its
performance at scale is not independently demonstrated. For a generic ontology service, adopting
Oxiland is a service rewrite, not a backend swap; evaluating it is cheap and should happen before
writing a bespoke store.

**Oxilite** is the pragmatic C-not-C++ option: the same Rust API as Oxigraph, SQLite storage, and it
claims Oxigraph's own store tests and W3C manifest runner pass. It is not pure Rust, but it is a much
smaller C dependency than RocksDB and a drop-in for code that uses `oxigraph::store::Store`. If the
real constraint is "no C++/RocksDB", Oxilite and LMDB belong in the comparison; if "pure Rust" is
hard, they do not.

**Sophia** is a toolkit, not a store (20 §5.3). **`rdf-store-*`** are adapters over external
databases; they do not remove the database. **rudof** is validation-first. None of them changes the
conclusion: Oxigraph, Oxiland, and Oxilite are the only general-purpose embedded stores in this
comparison; Oxiland is the only pure-Rust durable one, and Oxilite is the C-not-C++ exception.

### 4.6 Option F — port RocksDB internals (comparison only)

This is the option the old framing put first. It meets every contract item and is the most expensive
way to do so.

- **Source size:** Oxigraph compiles 199,252 lines of C++ in 337 files; the vendored tree is 497,922
  lines including headers and utilities. LevelDB, the ancestor, is 28,587 lines; a compatible Rust
  port (`rusty-leveldb`) is 14,203 lines with 149 tests and still says "I do not endorse using this
  library for any data that you care about."
- **Test suite:** upstream `db/db_test.cc` is 366,886 bytes; the vendored crate deletes all
  `*_test.cc` via `trim_rocksdb.sh`. A port needs a differential harness or a from-scratch crash
  matrix. That matrix is the multi-year part.
- **Format:** RocksDB has no wire protocol; the compatibility surface is the on-disk format (WAL,
  MANIFEST, CURRENT, SST block format version 5) plus the C API. It is not required for greenfield;
  if it is required, it is the hardest version of the task. If it is not required, the result is a
  new engine, not a RocksDB port.
- **Prior art:** `rust-rocksdb` 0.25.0 is a wrapper around `librocksdb-sys`, not a port; `oxrocksdb-sys`
  is a fork of that binding layer. Pebble is a real from-scratch reimplementation in Go: 264,018
  lines including 90,026 tests, developed since 2018, and its README still lists column families and
  backups as features it does not implement. That is the yardstick.
- **Cost:** at an implausible 10,000 translated lines/day, 199k lines is ~20 days before debugging;
  at a realistic 1,000–2,000 lines/day it is 100–200 days, then the crash/compaction matrix. A
  multi-year estimate for a port is arithmetic, not rhetoric.

**Verdict:** one row in the comparison, not the frame. It is not needed for the contract in §2, and
it is the only option where "days" is clearly false.

### 4.7 Contract-fit matrix

✓ = meets; partial = meets with a documented seam or emulation; ✗ = fails. "A" is Oxigraph + RocksDB,
"B" is a fork + redb/fjall, "C" is write-through KV over the in-memory store, "D" is a bespoke
3-index store, "E" is an existing store (Oxiland/Oxilite), "F" is a RocksDB port.

| Contract item | A | B | C | D | E | F |
|---|---|---|---|---|---|---|
| Ordered prefix/range iteration | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Atomic multi-key commit | ✓ | ✓ | partial (memory/disk seam) | ✓ | ✓ | ✓ |
| Snapshot per query | ✓ | ✓ | ✓ (memory) | ✓ | ✓ | ✓ |
| Read-your-writes | ✓ | ✓ | ✓ (memory) | ✓ | ✓ | ✓ |
| Crash recovery (process kill) | ✓ | ✓ | ✓ (reload from KV) | ✓ | ✓ | ✓ |
| Power-cut durability mode | ✓ | ✓ | ✓ (KV sync) | ✓ | ✓ | ✓ |
| Single writer | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Bulk load | ✓ | ✓ | partial (O(n) memory) | ✓ | ✓ | ✓ |
| Range delete | ✓ | partial (emulate) | partial (emulate) | partial (emulate) | partial | ✓ |
| Compression | ✓ | ✓/✗ (fjall/redb) | ✓/✗ | ✓/✗ | ✓/✗ | ✓ |
| Pure Rust / size goal (project, not contract) | ✗ | ✓ | ✓ | ✓ | Oxiland ✓ / Oxilite ✗ | ✗ |

The matrix is the answer to "which contract items does each fail": A fails only the project's
pure-Rust/size goal; B fails nothing in the contract but has a fork maintenance tail and a redb
fsync caveat; C fails atomicity/startup at the edges but is the cheapest; D fails some query-plan
performance and costs the most code among the pure-Rust options; E fails on maturity (and Oxilite on
the pure-Rust constraint); F meets the contract at multi-year cost.

---

## 5. Pricing the bespoke option against the contract

The owner asked for the bespoke option to be priced against the contract, not against RocksDB parity.
Here is the work breakdown for a one-backend, three-index store in Rust.

| Work item | What it does | Estimate |
|---|---|---|
| Term encoding | Reuse `oxrdf` terms + a 128-bit hash; encode type tag + hash; dictionary table | 200–400 LOC |
| Three index tables | SPO, POS, OSP; graph term in the key or a fourth graph index; prefix key builders | 300–600 LOC |
| Bound-pattern dispatch | 8 cases of S/P/O/graph bound; choose index and prefix | 300–500 LOC |
| Graph set / empty graphs | `CREATE`, `DROP`, `CLEAR`, `GRAPH ?g` | 100–200 LOC |
| Update path | Atomic insert/remove, read-your-writes, `DELETE/INSERT WHERE` integration | 300–500 LOC |
| Bulk load / export | Batched N-Quads/Turtle load, N-Quads dump | 200–400 LOC |
| Snapshot/durability | KV read transaction, commit, sync/persist mode | 100–200 LOC |
| Tests | Index-pattern matrix, crash/reopen, bulk load, SPARQL subset | 500–1,000 LOC |
| **Total** | | **1,500–3,000 LOC; 1–3 weeks for a spike, 4–8 weeks production** |

The reference points:

- Oxigraph's storage + store is 10,039 lines including tests, with 9 indexes, 12 CFs, a bulk loader,
  backup, and two backends.
- Oxiland is 10,443 lines with five durable backends, a C ABI, Python bindings, format migration,
  and tests.
- `fallback.rs` is a 309-line KV-shaped backend with column families and transactions, but no
  consistent snapshot and no durability.

A one-backend, three-index store is not a 10k-line project if it reuses `oxrdf`/`spareval`; it is a
2–4k-line project. It is **not** a RocksDB port: it does not need compaction, WAL, SST, MANIFEST,
bloom filters, or RocksDB's test suite, because redb/fjall provide the durable KV.

**Performance risk.** Three indexes are not equivalent to nine. The pattern matrix is:

| Bound | Index used | Cost |
|---|---|---|
| S, P, O, G | exact key | point lookup |
| S, P, O | SPO | point lookup |
| S, P | SPO prefix | range |
| S, O | OSP prefix | range |
| P, O | POS prefix | range |
| S | SPO prefix | range |
| P | POS prefix | range |
| O | OSP prefix | range |
| G only | graph-prefixed index or filter | range + filter |
| none | full SPO scan | full scan |

A 9-index store chooses a tighter index for some of these; a 3-index store is correct but may read
more. For an ontology service with bounded patterns the difference may be acceptable; it must be
measured on the service's BGP mix, not on a generic KV benchmark.

**Write amplification.** A named-graph quad writes 3 index keys in a 3-index store and 6 in Oxigraph's
9-index store. RDFS closure at write time and bulk ingest are therefore cheaper. That is the main
reason a bespoke store can beat a fork on ingest even with fewer indexes.

---

## 6. Cross-cutting costs: artefact, dependencies, licences

### 6.1 Measured static-musl builds

Built 12 December 2026 with rustc/cargo 1.100.1, the musl-cross GCC 11.2.1 toolchain from #16, host
clang for bindgen, `--target x86_64-unknown-linux-musl`, `strip = "symbols"`, `lto = true`,
`codegen-units = 1`, `panic = "abort"`.

| Probe | What it contains | Size | Unique crates in `cargo tree` | Notes |
|---|---|---|---|---|
| `size-probe` | Oxigraph 0.5.14, `default-features = false, features = ["rocksdb"]`; open, insert one quad, flush | **8,726,208 B (8.32 MiB)** | 73 | static-pie; `ldd`: "statically linked"; clean build 1m51s on 24 vCPU |
| `mem-probe` | Same Oxigraph, `default-features = false`; in-memory | **529,160 B (0.50 MiB)** | 58 | No C/C++ compiler invoked |
| `redb-probe` | `redb = "5.0.1"`; one table, insert, read | **1,200,824 B (1.15 MiB)** | 2 | Pure Rust; build 13s |

For comparison, #16's complete guest binary (TLS, MCP, HTTP, PID 1, ext4 mount) was **1,307,384 B
(1.25 MiB)** against a self-imposed **8,388,608 B (8 MiB)** budget.

The 8.32 MiB figure is a lower bound for a RocksDB-backed service: it contains Oxigraph's parsers,
SPARQL engine, and RocksDB, but no TLS, MCP, HTTP, or service logic. A realistic service is likely
9–10 MiB. The in-memory Oxigraph probe is 0.50 MiB; adding the #16 service's ~1.25 MiB of
TLS/MCP/init code gives an order-of-magnitude 1.5–2.0 MiB. A redb/Fjall-backed fork or write-through
layer should land in the 1.5–2.5 MiB range (component measurements, not a built service; Oxiland and
Oxilite were not size-measured here).

RocksDB alone exceeds the 8 MiB budget by 337,600 bytes before service code. The build itself is not
the blocker on a host with clang and a C++ musl cross-compiler; the size is.

### 6.2 RocksDB's vendored surface

`oxrocksdb-sys` 0.5.13 vendors **RocksDB 11.0.4**. The crate is 23 MB of RocksDB source plus 2.2 MB
of LZ4, with 459 `.cc` and 565 `.h` files; the whole tree is 497,922 lines, and the files compiled by
`src.mk` are 199,252 lines across 337 files. The build is trimmed: C++20, only LZ4 compression, no
zstd/snappy/bzip2/jemalloc/TBB/liburing. Build dependencies are `cc` and `bindgen` (libclang at build
time); `pkg-config` is optional. Runtime is libc/pthreads plus the statically linked C++ runtime.
The crate declares `GPL-2.0-only OR Apache-2.0`; choose Apache-2.0.

### 6.3 Licences

| Component | Licence | Fork/distribute obligations |
|---|---|---|
| **Oxigraph** | MIT OR Apache-2.0 | Keep the MIT copyright/licence and Apache licence/NOTICE; state changes under Apache §4(b). No trademark rights. |
| **RocksDB** | Apache-2.0 OR GPL-2.0 (dual) | Choose Apache-2.0; keep the licence and any NOTICE, state changes, honour the patent grant. GPL-2.0 would force the derivative to GPL. |
| **`oxrocksdb-sys`** | GPL-2.0-only OR Apache-2.0 | Choose Apache-2.0. |
| **redb** | MIT OR Apache-2.0 | No obstacle. |
| **fjall** | MIT OR Apache-2.0 | No obstacle. |
| **Oxiland** | Apache-2.0 OR MIT | No obstacle. |
| **Oxilite** | MIT OR Apache-2.0 | No obstacle; its SQLite dependency is C and carries SQLite's public-domain licence. |
| **persy** | MPL-2.0 | File-level copyleft: linking is allowed; modifications to Persy files must be published under MPL-2.0. |
| **sanakirja** | MIT OR Apache-2.0 | No obstacle. |
| **sled** | MIT OR Apache-2.0 | No obstacle; the technical risk is the blocker. |
| **heed / LMDB** | heed MIT; LMDB OpenLDAP 2.8 | Keep notices; LMDB requires a verbatim copy of its licence in distributions. |

No licence blocks a redb/fjall back end, a write-through layer, Oxiland, Oxilite, or a fork of
Oxigraph. The only trap is choosing RocksDB's GPL-2.0 option; the Apache-2.0 option is compatible
with this project's MIT/Apache-2.0 stance.

---

## Sources

Read on 12 December 2026.

- Owner framing correction on #26, 12 December 2026:
  <https://github.com/mgschiebel/graph-rag/issues/26>
- Oxigraph 0.5.14 crate metadata, features, licence:
  <https://crates.io/api/v1/crates/oxigraph/0.5.14>
- Oxigraph 0.5.14 source: <https://github.com/oxigraph/oxigraph/tree/v0.5.14/lib/oxigraph/src>
  (`lib.rs`, `storage/mod.rs`, `storage/rocksdb.rs`, `storage/rocksdb_wrapper.rs`,
  `storage/memory.rs`, `store.rs`, `sparql/mod.rs`)
- Oxigraph CHANGELOG: <https://github.com/oxigraph/oxigraph/blob/main/CHANGELOG.md> (0.3.0,
  0.4.0-alpha.7, 0.4.0-alpha.8, 0.4.11 entries)
- Oxigraph issue #143: <https://github.com/oxigraph/oxigraph/issues/143>
- Oxigraph issue #199: <https://github.com/oxigraph/oxigraph/issues/199>
- Commit "Moves back from Sled to RocksDB":
  <https://github.com/oxigraph/oxigraph/commit/063683088d7b37dac0f607d6e92ee26dba8560ac>
- `spareval` 0.2.10 `QueryableDataset`:
  <https://docs.rs/spareval/0.2.10/src/spareval/dataset.rs.html>
- `oxrocksdb-sys` 0.5.13: crate source, `build.rs`, `trim_rocksdb.sh`,
  `rocksdb/include/rocksdb/version.h`, `rocksdb/src.mk`; <https://crates.io/crates/oxrocksdb-sys>
- RocksDB licence and README: `rocksdb/README.md` §License; `LICENSE.Apache`; `COPYING`
- redb 5.0.1: <https://crates.io/crates/redb>, README, `src/db.rs`, `src/transactions.rs`,
  `src/table.rs`
- fjall 3.1.13: <https://crates.io/crates/fjall>, README, `src/snapshot.rs`, `src/tx/`
- persy 1.8.1: <https://crates.io/crates/persy>, `src/lib.rs`, `src/transaction/locks.rs`
- sanakirja 2.0.0-beta.3: <https://crates.io/crates/sanakirja>, `src/lib.rs`,
  `src/environment/muttxn.rs`
- sled 0.34.7 / 1.0.0-alpha.124: <https://crates.io/crates/sled>, README
- heed 0.23.1: <https://crates.io/crates/heed>, README; LMDB licence:
  <https://raw.githubusercontent.com/LMDB/lmdb/mdb.master/libraries/liblmdb/LICENSE>
- Oxiland 0.13.0: <https://crates.io/crates/oxiland>, README, `Cargo.toml`, `src/storage/`
  (10,443 Rust lines; Oxigraph `=0.5.9`, Fjall 2.11 default, optional redb 2/heed 0.21/RocksDB
  0.22/rusqlite 0.32; Apache-2.0 OR MIT)
- Oxilite 0.10.0: <https://crates.io/crates/oxilite>, README (Oxigraph-compatible API on SQLite;
  Oxigraph store tests and W3C manifest runner pass; MIT OR Apache-2.0)
- Pebble: <https://github.com/cockroachdb/pebble>, README, current `master` tree (264,018 Go lines,
  90,026 test lines)
- `rusty-leveldb` 4.0.2: <https://crates.io/crates/rusty-leveldb>, README, 14,203 Rust lines,
  149 tests
- LevelDB: <https://github.com/google/leveldb>, current `main` tree (28,587 C++ lines)
- `rust-rocksdb` 0.25.0: <https://crates.io/crates/rust-rocksdb> (bindings, not a port)
- Measurements: local probes in `/tmp/opencode/oxi-inspect` (`size-probe`, `mem-probe`,
  `redb-probe`), built 12 Dec 2026 with rustc 1.100.1 and the #16 musl-cross GCC 11.2.1

---

## 7. Decision inputs for #27

### 7.1 What the ticket should test, in the new frame

#27's hypothesis should be restated as: **the service can persist the graph with no C++ dependency,
at acceptable correctness, durability, and latency, using a pure-Rust KV or an existing pure-Rust
store.** The options below test different answers to that question. They are ordered by cost, not by
preference.

**P0 — memory-only + N-Quads dump/load (zero-fork baseline, half-day).**

- Build with `--no-default-features`; load N-Quads at startup; after each write batch or graceful
  shutdown, serialise to a temp file and rename atomically.
- Measures the floor: 0.50 MiB, no C or C++, no new dependency.
- Fails `kill -9` between dumps, O(n) startup, no incremental persistence. It does not satisfy the
  hypothesis as stated, but it is the baseline any other option must beat on cost and durability.

**P1 — write-through KV over the in-memory `Store` (cheapest pure-Rust persistence, 2–3 days).**

- Keep `Store::new()`; add a fjall (or redb) keyspace; on insert/remove write the quad to the KV;
  on open, iterate the KV and insert into the `Store`.
- This requires the service to own the write path (a thin wrapper around `Store`); it cannot be
  added behind Oxigraph's API. That is the price of avoiding the private `Storage` enum.
- This is Oxiland's architecture without adopting Oxiland's API. It avoids the private `Storage`
  abstraction entirely.
- Measure: startup time for a 100k/1M-quad fixture, memory, `kill -9` recovery, transaction commit
  cost (`replace_all_from_store` if you copy Oxiland's transaction path), and p95 for the BGP mix.
- Fail fast if O(n) startup or 2x memory is unacceptable for the target corpus.

**P2 — fork Oxigraph 0.5.14 + redb or fjall behind `Storage` (preserves `Store`, 3–5 days).**

- Add a `redb`/`fjall` feature and a `StorageKind` variant; copy the 9-index encoding and
  `quads_for_pattern` dispatch; implement the ~30 storage methods.
- Use redb only if the ingest path batches writes; otherwise start with fjall
  (`SingleWriterTxDatabase` + keyspaces + snapshots).
- Measure the same gates as P1, plus the `tests/store.rs`/`update_load` suite and the fork diff.
- Fail fast if the adapter escapes `storage/`, if redb iterators cannot be backed without collecting
  (`range_owned` is the specific test), or if per-insert fsync is >10x slower.

**P3 — bespoke 3-index store over redb/fjall (no fork, 1–3 weeks).**

- Implement SPO/POS/OSP with the graph term in the key; use `oxrdf` terms and `spareval` for query
  evaluation; own the update path.
- Price against the §5 breakdown, not against RocksDB parity. Measure the BGP matrix and RDFS
  closure write amplification.
- Fail fast if the unbound-predicate/object case or graph-scoped queries are too slow, or if the
  update semantics need more than the budget.

**P4 — evaluate existing stores (1 day).**

- **Oxiland 0.13.0:** open a persistent model on Fjall, load a fixture, run the SPARQL subset, kill
  and reopen, measure startup/memory/latency. If its API fits the service, this is the least code.
  Record that it is 0.13.0 with 457 downloads and no independent scale evidence.
- **Oxilite 0.10.0:** the same fixture through its Oxigraph-compatible API. If the answer to "no
  C++" can tolerate SQLite C, it is a drop-in; if "pure Rust" is hard, record it as out of scope.
- Do not prototype a RocksDB port. The evidence in §4.6 is sufficient; a 3-day port would measure
  the agent's ability to write an LSM, not the persistence question.

### 7.2 Gates, fixed before running

| Gate | Test | Pass |
|---|---|---|
| Build | `cargo build --release --target x86_64-unknown-linux-musl` with `CXX`/`CXX_*` unset or a sentinel that fails if invoked | Builds; no C++ compiler invoked; record size |
| Correctness | `cargo test` for `tests/store.rs` (687 lines), `tests/update_load.rs` (83 lines), plus a named SPARQL subset; `testsuite/` W3C harness where it applies | Same results as the RocksDB build. For P1/P3, substitute the service's persistence tests; `tests/store.rs` applies to P2 (the fork). |
| Durability | Write a quad, `kill -9`, reopen, read; then `sync`/`persist` and simulate a power cut | Process-kill passes; power-cut mode is recorded, not assumed |
| Performance | Fixed fixture; p95 for the BGP/path mix and bulk load | State the multiple vs RocksDB; proposed pass ≤3x queries, ≤5x ingest, or the multiple recorded as a finding |
| Size | Stripped service binary | Record; target <4 MiB without service, <8 MiB with service |
| Memory/startup | RSS and open time for 100k/1M quads | Record; O(n) startup is acceptable only if the corpus bounds it |
| Fork cost | Diff LOC/files; rebase on 0.5.14 | Record; >1,500 LOC or >5 files is a warning |
| Time | Wall-clock agent time from first edit to green gates | Record; this is the owner's hypothesis |

The fixture and query set must be fixed before the backend is written. Do not use a microbenchmark
that does not exercise multi-index joins or graph-scoped patterns.

### 7.3 What makes each option fail fast

- **P0:** restart time or the dump window is unacceptable for the corpus. Record the corpus size and
  the tolerated data-loss window; then P0 is out.
- **P1:** O(n) startup or 2x memory is unacceptable; or the memory/disk crash window cannot be made
  safe without a transaction log. If the corpus is large, this option fails on startup, not on
  correctness.
- **P2:** the adapter needs changes outside `storage/`/`Cargo.toml`; redb cannot back the iterators
  without collecting; per-insert fsync is >10x slower; or the fork diff exceeds ~1,500 LOC. Try fjall
  before concluding.
- **P3:** the 3-index query plan is too slow for unbound-predicate/object or graph-scoped patterns;
  or the update/transaction work exceeds the 2–4k LOC budget.
- **P4:** Oxiland's API does not fit the service, or its maturity/scale evidence is insufficient;
  Oxilite's C dependency violates the hard constraint. Record which.
- **Port:** it cannot be validated in days; the C++ test suite is not in the crate, and a happy-path
  LSM is not a port. This is a fail by scope, not by benchmark.

### 7.4 What each outcome means

- **P0 passes the corpus.** The cheapest C++-free path is no storage engine at all: keep the memory
  store and persist by dump/load. Record the corpus bound and the data-loss window.
- **P1 passes.** The write-through KV is the cheapest real persistence layer; no fork, no private
  API. The artefact stays ~1.5–2.5 MiB. This is the most likely "days" outcome if the corpus is
  bounded.
- **P2 passes.** The fork is viable and preserves `Store`; the cost is a maintenance tail. The
  artefact stays ~1.5–2.5 MiB. This is the "days for a spike, weeks for production" outcome.
- **P3 passes.** A bespoke 3-index store is viable and cheaper on write amplification; it is the
  "weeks" option and the one that avoids both a fork and Oxigraph's private abstraction.
- **P4 passes with Oxiland.** The project can adopt an existing pure-Rust store; the cost is an API
  migration and a young dependency. This is the least code if the API fits.
- **All pure-Rust options fail.** Then RocksDB stays until a real storage layer is funded, which is
  the maintainer's position in #199. Record the failing contract item, not an adjective.

Two things I did not do: I did not implement any of the P0–P4 prototypes (that is #27's spike), and I
did not benchmark query latency for any option (the contract and size evidence fix the gates, but the
performance multiple is unknown until #27 runs it).

### 7.5 The one-sentence answer for the owner

**The persistence contract is small enough that a pure-Rust KV, a write-through layer, an existing
pure-Rust store, or a three-index store can meet it in days-to-weeks; porting RocksDB is a multi-year
project and is not required by the contract.**
