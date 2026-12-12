# Spike #30 — atomic, traceable Transform write model

Store: Oxigraph 0.5.14 fork + redb 5.0.1 (`Durability::Immediate`), the #27 P2 winner.
Criterion frozen at 2026-12-12T22:03Z in `HYPOTHESIS.md`, before any code. Nothing inside
`/home/mike/Projects/graph-rag` was modified; no git command was run. Spike dir:
`/tmp/opencode/spike-30-transform/`.

**Verdict: PASS on all eight gates. The transform lives as ordinary RDF 1.2 in the same
commit; the store needs exactly one atomic multi-quad commit with a commit version and a
CAS/unique check, and no transform-specific store code.**
Elapsed: 22:02:45Z → 22:12Z (~10 min of work after reading).

## Frozen criterion (verbatim from issue #30)

- **Atomicity.** `kill -9` before, during and after commit: no partial effects; the transform record
  and its effects are both present or both absent.
- **Traceability.** From an assertion, a bounded query returns the transform, actor, time, inputs and
  retractions; from a transform, its effects. An as-of query returns the prior state.
- **Concurrency.** Two transforms based on the same commit version: with CAS one conflicts and nothing
  is lost; with serialization both apply in order. A reader pinned to the old version cannot see the
  new commit.
- **Idempotency.** Replaying the same client-supplied transform id creates no duplicate effects or
  duplicate activity; a different id applies again. Say whether the unique check is in the same commit.
- **Validation.** A SHACL violation under the configured fail policy rejects the whole transform;
  under quarantine/warn the documented state matches the policy. Decide the expected state before running.
- **Bulk.** A 12,500-quad import is one transform, not 12,500; record overhead measured.
- **Cost.** Commit latency, RSS and extra quads per transform versus plain writes.
- **Store-agnostic.** Only atomic commit, a commit version and (if used) a CAS/unique check are
  required; no store-specific transform code beyond that.

## Fork change

Diff against `oxigraph-pristine`: **3 files, +135 / −10**, all in the allowed places
(`transcripts/fork.diff`). No `Cargo.toml` edit: the consumer crate enables the existing
`rdf-12` feature.

| File | Change |
|---|---|
| `src/storage/redb.rs` | `commit_transform(add, retract, expected_head, transform_id)`: deletes then puts in the one redb write txn; CAS + unique id in the same txn; unit test extended with a retraction and a pinned reader |
| `src/storage/mod.rs` | `Storage::commit_transform` / `commit_version`, `StorageReader::commit_version`; non-versioned backends reject the call |
| `src/store.rs` | `Store::commit_transform`, `Store::commit_version`, `Store::snapshot()` (pinned `StoreSnapshot`: version/len/contains/quads) |

## Transform record shape (graph `urn:graph:provenance`)

```
<t>  a prov:Activity ;
     prov:wasAssociatedWith <actor> ;
     prov:startedAtTime "2026-12-12T22:08:58.515Z"^^xsd:dateTime ;
     urn:tg:clientId "req-1" ; urn:tg:baseVersion 0 ; urn:tg:headVersion 1 ;
     urn:tg:policy "fail" ; urn:tg:assertCount 4 ; urn:tg:retractCount 0 ;
     urn:tg:validFrom "…"^^xsd:dateTime ; urn:tg:validTo "…"^^xsd:dateTime ;
     prov:generated << <s> <p> <o> >>      # one per asserted quad
     prov:invalidated << <s> <p> <o> >>    # one per retracted quad
```

The activity IRI is a 26-char ULID minted before the commit. `oxrdf 0.3.6` only allows a triple term
in **object** position, so the per-assertion link is `activity prov:generated <<s p o>>` — the inverse
of `prov:wasGeneratedBy`, still one quad per assertion. Assertion validity is read through
assertion → activity (`validFrom`/`validTo`). The client id (idempotency key) is a separate field, so a
retry mints a new ULID but is rejected before commit and the original activity stays the only one.

## Gate table

| Gate | Result | Evidence |
|---|---|---|
| 1 Atomicity | **PASS** | `transcripts/crash.txt`: kill -9 after READY (pre-commit), at 10/40/70/100 ms *inside* `commit_transform` (marker printed immediately before the call) → `view=0 activities=0 head=0`; at 130 ms (commit just landed) and after COMMITTED → `view=12500 activities=1 generated_records=12500`. Never partial; `validate()` ok every reopen. |
| 2 Traceability | **PASS** | `transcripts/trace-concurrency-idem-validation.txt`: assertion → 2 activities (asserted + retracted) with actor/time/base; transform → its invalidated triple; record has 11 fields; as-of v1 `asserted`, v2 `retracted`; pinned snapshot at v2 sees the prior view. |
| 3 Concurrency | **PASS** | Two transforms at base 0: A commits v1, B gets `stale CAS: expected 0, actual 1`, `contains_b=false`, pinned reader at v0 `len=0`; B retried at base 1. Two threads with CAS+retry serialize (head 2, retries 0/1). |
| 4 Idempotency | **PASS** | Replay of `retry-key-1`: `duplicate transform id`, head stays 1, no q2, `activities_for_key=1`, effects=1. Different id `retry-key-2` applies (v2). Unique check is **in the same redb transaction** (meta `transform:<id>`), before commit; a rejection discards the whole txn. |
| 5 Validation | **PASS (stand-in)** | Declared first: fail → head 0, 0 quads, no activity; warn → committed with `urn:tg:violation` on the record. Minimal SHACL stand-in, not a SHACL engine: every `ex:Person` in the request must have ≥1 `ex:name`. Both observed exactly as declared. |
| 6 Bulk | **PASS** | 12,500 quads = one transform, one commit: 120.3 ms (record build ~8 ms, redb commit ~109 ms), record 12,509 quads, total 25,009. |
| 7 Cost | **PASS (measured, no threshold)** | 1-quad transform p50 **205 µs** vs 41 µs plain extend (5×); bulk 120 ms vs 31.4 ms plain (3.84×); disk 2× (17.4 vs 8.7 MiB bulk; 1,092 vs 140 KiB for 100 small); RSS 6.2 MiB (small), 69.8 MiB (bulk holding 25k quads). Extra quads: **1 per assertion** + 9 fixed record quads (+2 validity, +1 per violation). |
| 8 Store-agnostic | **PASS** | Service uses only `Store::{open, commit_version, commit_transform, snapshot}`; no redb/Storage type in the transform code; fork diff is one commit primitive + version + pinned snapshot. Memory/RocksDB refuse the call. |

## Trace query shapes

Quoted-triple lookup uses the indexed quad pattern (a constant triple term in a SPARQL object pattern
returns 0 rows on this fork, while the same index probe returns 1 — see `transcripts/star-sparql.txt`):

```
quads_for_pattern(None, Some(prov:generated),   Some(<<s p o>>), Some(urn:graph:provenance))
quads_for_pattern(None, Some(prov:invalidated), Some(<<s p o>>), Some(urn:graph:provenance))
```

Records are ordinary triples, so SPARQL reads them:

```sparql
SELECT ?p ?o WHERE { GRAPH <urn:graph:provenance> {
  <urn:transform:…> ?p ?o . FILTER(?p != prov:generated && ?p != prov:invalidated) } }
```

As-of (`asserted` = present at V): take both event sets for the assertion, read each activity's
`urn:tg:headVersion`, keep the newest ≤ V.

## Per-transform overhead

| Transform | View quads | Record quads | Total | Ratio |
|---|---|---|---|---|
| 1 quad | 1 | 10 | 11 | 11× quads, 5× latency |
| 12,500 quads | 12,500 | 12,509 | 25,009 | 2.00× quads, 3.84× latency |

Fixed record = 9 quads (type, actor, startedAtTime, clientId, baseVersion, headVersion, policy,
assertCount, retractCount); validity adds 2; each violation adds 1.

## Prior art (design check, not separate tickets)

- **RDF Patch / RDF Delta**: the request is a patch (add/retract sets) plus the base version it was
  written against; CAS on that base is RDF Delta's version semantics, minus a patch log.
- **PROV-O Activity**: the record is an Activity with association, start time and generated/invalidated
  entities; no vendor schema copied.
- **SPARQL Update**: the transform is declarative read-modify-write; the base-version CAS replaces an
  interactive transaction.
- **MCP retries**: the client transform id is the idempotency key, and the unique check is committed
  with the effects, so a retry is safe without a read-before-write.

## Surprises

1. **SPARQL cannot match a constant triple term** in object position on this build (0 rows), while
   `quads_for_pattern` on the same index returns the row. The storage/encoding is correct; the
   SPARQL plan is not. Trace reads therefore go through the indexed quad API — still bounded.
2. **No fork `Cargo.toml` change was needed**: `rdf-12` is an existing Oxigraph feature the consumer
   enables, so the fork diff stayed +135/−10 in `storage/` + `store.rs`.
3. `oxrdf 0.3.6` allows a triple term only as an object, so the documented `wasGeneratedBy` link is
   written as its inverse, `prov:generated`.
4. **Overhead is the record, not the mechanism**: a 1-quad transform is 5× a plain write because the
   10 record quads go into a named graph (6 index puts each); bulk is 3.84×.
5. `kill -9` at 100 ms and 130 ms bracket the commit: both states exist and nothing in between.

## Limits stated plainly

- Validation is **one `sh:minCount`-style check**, not a SHACL engine; quarantine policy was not
  implemented (fail and warn only).
- Assertion identity is the triple term, which cannot carry a graph name; the spike's view is the
  default graph. A named-graph view needs one graph term per assertion in the record (not implemented).
- Durable as-of is per assertion (event replay from the record). Whole-dataset as-of after a restart
  needs a replay/history table; in-process it is the pinned snapshot. redb keeps old pages only while
  a reader holds them, as #27 already noted.
- The store error is classified by message text (the adapter's `StorageError::Other`); a typed error
  would be cleaner.
- `/tmp` is tmpfs, so fsync costs are optimistic (same caveat as #27).

## Files

`HYPOTHESIS.md`, `REPORT.md`, `oxigraph-pristine/`, `oxigraph-fork/`, `service/` (path dep,
`features = ["redb", "rdf-12"]`), `crash-test.sh`, `transcripts/` (`crash.txt`,
`trace-concurrency-idem-validation.txt`, `bulk-cost.txt`, `star-sparql.txt`, `tests-and-purity.txt`,
`fork.diff`, `tree.txt`, `build-poison.log`, `semgrep.json`), `probe/` (the RDF-star matcher probe).
