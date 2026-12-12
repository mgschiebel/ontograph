# Spike #29 — pack load, offline imports, tamper refusal

**Verdict: PASS, 6/6.** The pack model decided in #6 loads offline from a verified
manifest, refuses tampered and missing payloads before parsing, and refuses an
unpinned import by IRI. One material finding changes where the logic lives:
**Oxigraph 0.5.14 does not honour `owl:imports` at all, not even `file:///`
targets, so import redirection must be implemented in the loader.**

- Frozen criterion: `HYPOTHESIS.md` (frozen 2026-12-12T20:59:55Z, before build/run).
- Work directory: `/tmp/opencode/spike-29-pack`. Repo untouched; no git commands run.
- This restart: first command 21:04:37Z, report 21:10Z (~6 min). Total from freeze
  to report: ~10 min (the previous child had generated the fixture skeleton
  before it died; no prior build or run transcript existed).
- Host: 24 cores, load average 1.3–1.6 during runs (another Rust benchmark).
  Timings are indicative, correctness results are deterministic.

---

## 1. The import-redirection question, answered plainly

**Question.** Is OWL 2 §3.4 import redirection honoured by a Rust RDF parser driven
only by a document rewrite, or does it need loader support?

**Answer: it needs loader support. Neither Oxigraph nor its parser follows
`owl:imports`, so rewriting an import IRI to `file:///…` is inert.**

Evidence, all in `transcripts/`:

1. `05-import-probe.txt` — `pack-load probe` loads `order.ttl` twice, once with
   `<card>` untouched and once with the import object rewritten to
   `file:///…/card.ttl`. Both stores contain the same 8 quads and **zero**
   `acme:Card` triples. Loading `card.ttl` with its schema.org import rewritten
   likewise yields 6 quads and zero `schema:Person` triples. The imported
   documents' content never appears unless the loader loads them itself.
2. `12-import-source.txt` — `grep -rn 'owl:imports|owl#imports|load_imports|import closure'`
   over the vendored sources of `oxigraph-0.5.14`, `oxrdfio-0.2.8` and
   `oxttl-0.2.6` returns **0 matches** in each. The dependency tree contains no
   HTTP/TLS crate (`reqwest|hyper|tokio|ureq|curl|rustls|native-tls` → none).
3. There is no import hook to plug into: `RdfParser`/`Store::load_from_reader`
   take bytes and return/insert triples. `owl:imports` is just another predicate.

**Consequence for #6/#28.** Pack logic lives in the application loader, above the
store. The pack's `importMap` is a mapping the **loader** consults after parsing
each document, not a document rewrite and not a config flag. A "rewrite the IRI to
`file:///` and let the parser follow it" design cannot be implemented with this
library. The OWL mechanism is still the right model — redirection of the IRI is
exactly what the loader does — but the redirection is executed by loader code.
This does not undermine #28's conclusion; it sharpens it: §3.2's sanction is a
specification permission, not a parser feature.

---

## 2. What was built

Minimal Rust crate, four direct dependencies:

```text
oxigraph = "=0.5.14" (default-features = false)
serde, serde_json, sha2
```

```text
gnu  target/release/pack-load                     1,383,536 B  (1.32 MiB)
musl target/x86_64-unknown-linux-musl/release/... 1,479,512 B  (1.41 MiB, static-pie)
```

Loader phases in `src/main.rs`:

1. **Path safety** — absolute paths and `..` components are rejected before any
   file is read.
2. **Verify, no parse** — read every payload, compare byte length and SHA-256 to
   the manifest, and keep the verified bytes. Instrumented: `PARSE ENTERED` is
   printed on stderr only by the parser wrapper; `parse_calls` and `commit_calls`
   counters are printed on failure.
3. **Parse verified bytes only** — the parser sees exactly the bytes that were
   hashed. Collect every `owl:imports` edge.
4. **Map/refuse** — every import target must be an entry IRI or listed in
   `refusals`; otherwise fail naming the IRI. Imports are topologically ordered
   (dependencies first) with cycle detection.
5. **Commit once** — insert in import order in a single in-memory transaction,
   then assert from the store that each mapped `owl:imports` triple and the first
   quad of each imported document are present. No commit call happens on any
   failure path.

### Manifest as implemented

`pack/manifest.json`, digests and sizes generated from the actual bytes by
`build_fixture.py`:

```json
{
  "pack": "acme-ssdlc",
  "packVersion": "1",
  "created": "2026-12-12T21:09:36Z",
  "entries": [
    {
      "iri": "https://schema.org/version/30.1/schemaorg-current-https.ttl",
      "path": "payloads/schemaorg-30.1.ttl",
      "sha256": "7f15ca89398c4f235f478a4b3b8d1f975d63c5a860b77c8a8fce01f791b7ae2f",
      "size": 1088235,
      "origin": "supplied extract /tmp/opencode/s30.ttl (schema.org terms as labelled v30.1; not re-fetched in this run)",
      "license": { "id": "CC-BY-SA-3.0", "url": "https://schema.org/docs/terms.html" },
      "publisherVersion": "30.1",
      "mediaType": "text/turtle",
      "role": "schema"
    },
    {
      "iri": "https://acme.example/onto/order.ttl",
      "path": "payloads/order.ttl",
      "sha256": "afad4eae672f86bbddcba0678a9f2d04d76834edd31d78f52c3b50966544b988",
      "size": 443,
      "origin": "local fixture (generated 2026-12-12)",
      "license": { "id": "proprietary-local" },
      "publisherVersion": "1",
      "mediaType": "text/turtle",
      "role": "ontology"
    },
    {
      "iri": "https://acme.example/onto/card.ttl",
      "path": "payloads/card.ttl",
      "sha256": "975e995c137c09a6531a76957fef74182e0d72bb0d9c6a1ca9a2d9a59325081b",
      "size": 446,
      "origin": "local fixture (generated 2026-12-12)",
      "license": { "id": "proprietary-local" },
      "publisherVersion": "1",
      "mediaType": "text/turtle",
      "role": "ontology"
    },
    {
      "iri": "https://acme.example/shapes/order-shapes.ttl",
      "path": "payloads/shapes.ttl",
      "sha256": "f9241dbf28f1e58b4e8766306ecc05e7751116e34c0a7e513f602a98adb543d5",
      "size": 267,
      "origin": "local fixture (generated 2026-12-12)",
      "license": { "id": "proprietary-local" },
      "publisherVersion": "1",
      "mediaType": "text/turtle",
      "role": "shapes"
    }
  ],
  "refusals": [
    {
      "iri": "http://vocab.deri.ie/void",
      "reason": "unreachable at pin time (2026-12-12); no bytes fetched"
    }
  ]
}
```

Fixture shape:

- `order.ttl` `owl:imports <card.ttl>` **and** `<http://vocab.deri.ie/void>`
  (the refusal, exercised rather than merely listed).
- `card.ttl` `owl:imports <schema.org v30.1 …ttl>` (third-party extract).
- `shapes.ttl` one `sh:NodeShape` (no imports).
- schema.org extract: 1,088,235 B, parses to 17,515 quads (not a small slice).

No `namespace` field is implemented. The spike pins the document IRI, which is
what the loader keys on; the #28 sketch's separate `namespace` key is unnecessary
for these checks and is deliberately not added (see §6).

---

## 3. Check results

| # | Criterion | Result | Evidence |
|---|---|---|---|
| 1 | ≥2 ontologies, shapes, third-party extract; imports resolve offline; no DNS/socket call | **PASS** | `01-baseline-load.txt`, `06c-namespace.txt`, `08-netwatch-load.txt` |
| 2 | Networking removed entirely; load completes | **PASS** | `06-offline-load.txt`, `06b-offline-no-dns.txt`, `06c-namespace.txt` |
| 3 | One payload byte tampered: fail naming file + expected/actual digest, before parse | **PASS** | `02-tamper.txt` |
| 4 | One pinned payload removed: fail naming missing reference, no partial load | **PASS** | `03-missing.txt` |
| 5 | Unpinned import with live resolution off: refused with IRI | **PASS** | `04-unpinned.txt` |
| 6 | Startup time and peak RSS vs P0 | **PASS (recorded)** | `10-timings.txt` |

### 3.1 Baseline load (`01-baseline-load.txt`)

```text
verification complete: 4/4 entries match in 1.16 ms; parser not yet entered
parsed <schema.org…> quads=17515
IMPORT <order.ttl> owl:imports <card.ttl>
IMPORT <order.ttl> owl:imports <http://vocab.deri.ie/void>
IMPORT <card.ttl> owl:imports <schema.org…>
REFUSED (recorded) <http://vocab.deri.ie/void>: unreachable at pin time…
COMMIT ENTERED
committed 17535 parsed quads in import order: schema.org… -> card.ttl -> order.ttl -> shapes.ttl
IMPORT TRIPLE OK <order.ttl> owl:imports <card.ttl>
IMPORTED CONTENT OK <card.ttl>: first parsed quad present in store
IMPORT TRIPLE OK <card.ttl> owl:imports <schema.org…>
IMPORTED CONTENT OK <schema.org…>: first parsed quad present in store
LOAD OK
```

### 3.2 Tamper (`02-tamper.txt`)

One byte flipped at the midpoint of the schema.org payload; manifest untouched.

```text
FAIL: digest mismatch for payloads/schemaorg-30.1.ttl (pinned reference <https://schema.org/version/30.1/schemaorg-current-https.ttl>):
  expected sha256:7f15ca89…ae2f, actual sha256:9b95cb02…4f53
parse_calls=0
commit_calls=0
store_quads=0
exit=1
```

Names the file, the pinned IRI, both digests; the parser was never entered.

### 3.3 Missing payload (`03-missing.txt`)

Schema.org payload deleted; manifest untouched.

```text
FAIL: missing pinned reference <https://schema.org/version/30.1/schemaorg-current-https.ttl>
  (payloads/schemaorg-30.1.ttl): No such file or directory (os error 2)
parse_calls=0
commit_calls=0
store_quads=0
exit=1
```

No partial load; the failure occurs during verification, before parse.

### 3.4 Unpinned import (`04-unpinned.txt`)

`card.ttl` imports `https://example.org/onto/unpinned.ttl`, absent from entries
and refusals.

```text
FAIL: refused unpinned import IRI <https://example.org/onto/unpinned.ttl> in <https://acme.example/onto/card.ttl>
  (live resolution is off; no fetch attempted)
parse_calls=4
commit_calls=0
store_quads=0
exit=1
```

The IRI is in the message and nothing is committed. The documents are parsed
before this check because import edges are only knowable after parsing; no
network path exists in the binary, so "no fetch attempted" is structural.

### 3.5 Offline load

Three layers of evidence:

1. **Fresh user+network namespace** (`06-offline-load.txt`, `06c-namespace.txt`):
   only `lo` exists, state `DOWN`; `ip route` is empty; a TCP connect to
   `1.1.1.1:443` fails with `ENETUNREACH`; `pack-load load pack` exits 0.
2. **Stricter run** (`06b-offline-no-dns.txt`): because a plain net namespace
   still lets glibc reach the host's systemd-resolved over its **unix socket**
   (DNS resolved inside `unshare -rn` — see §6), the same run also enters a mount
   namespace and bind-mounts `/dev/null` over
   `/run/systemd/resolve/io.systemd.Resolve`. DNS then genuinely fails
   (`Temporary failure in name resolution`) and the load still exits 0.
3. **No syscall attempt** (`07-netwatch-control.txt`, `08-netwatch-load.txt`):
   `strace` and `perf` are not installed on this host, so a small `LD_PRELOAD`
   shim (`probe/netwatch.c`) logs `socket`, `connect`, `getaddrinfo`,
   `gethostbyname`, `sendto`. The control (Python resolver) produces 4
   `NETWATCH` lines; the loader produces **0** (`netwatch_lines=0`). Combined
   with the source/dependency search in `12-import-source.txt`, this is the
   "no DNS or socket call attempted" evidence.

Method used: `unshare -rn` (works), `unshare -n` (not permitted on this host),
`strace` unavailable; `LD_PRELOAD` shim substituted for syscall tracing.

### 3.6 Timings and peak RSS (`10-timings.txt`)

Five whole-process runs; wall measured externally, `total_ms` and `VmHWM` from
the loader. Fixture = 17,535 quads (1.40× the P0 fixture).

| run | wall ms | load ms | peak RSS kB |
|---|---|---|---|
| 1 | 34 | 28.24 | 17,856 |
| 2 | 36 | 30.62 | 18,288 |
| 3 | 31 | 25.71 | 18,052 |
| 4 | 43 | 37.58 | 18,136 |
| 5 | 34 | 29.19 | 18,056 |

P0 baseline (#27): 3.91 MiB static binary, 15–23 ms for 12,499 quads,
8.9–9.5 MiB peak RSS.

| | P0 | this pack |
|---|---|---|
| quads | 12,499 | 17,535 |
| load | 15–23 ms | 25.7–37.6 ms |
| per quad | 1.20–1.84 µs | 1.47–2.14 µs |
| peak RSS | 8.9–9.5 MiB | 17.4–17.9 MiB |
| per quad | ~0.73–0.78 KiB | ~1.02–1.05 KiB |
| binary (musl static) | 3.91 MiB | 1.41 MiB |

Within the same order of magnitude and inside the 8 MiB binary budget. The RSS
is roughly twice P0 because the loader holds every parsed `Quad` in a `Vec`
until the commit, on top of the store copy; see §6.

---

## 4. Pass/fail against the frozen criterion

All six pass as written:

1. Four entries (two ontologies, shapes, third-party extract); both mapped
   imports resolve offline; no socket/DNS call by the loader. **PASS**
2. Fresh network namespace with no interface or route, plus a DNS-blocked run;
   load completes. **PASS**
3. Tampered byte → file + expected/actual SHA-256, `parse_calls=0`. **PASS**
4. Missing payload → missing reference named, `parse_calls=0`, `commit_calls=0`,
   store empty. **PASS**
5. Unpinned import → refused with the IRI. **PASS**
6. Startup/load and peak RSS recorded against P0. **PASS**

---

## 5. Surprises that would reopen #6/#28

1. **No import support in Oxigraph at all.** #28 §3.2's "redirect the IRI to
   `file:///…`" is a loader obligation, not a parser capability. #6 should name
   the pack loader as a component and stop treating document rewriting as a
   possible implementation. (The OWL spec is not wrong; the library is simply
   below that layer.)
2. **A network namespace is not an offline test.** DNS still resolved inside
   `unshare -rn` via the host resolver's unix socket, and a loopback stub is
   still reachable if `lo` is up. A CI check that only drops the network
   namespace can false-pass a loader that resolves names. Mask the resolver
   socket (as in `06b`) or trace syscalls.
3. **Parse-then-insert doubles RSS.** The design needs all imports verified
   before any parse, but it does not need every parsed quad retained: after
   verification, documents could be re-parsed in topological order and streamed
   into one transaction (transaction dropped on failure). That would remove the
   `Vec<Quad>` copy at the cost of a second parse (~12 ms here). Worth a decision
   if the guest memory limit binds before 1M quads.
4. **Refusal semantics need an explicit rule in #6.** This loader treats a
   listed refusal as an acknowledged absence: it logs `REFUSED (recorded)` and
   loads the rest. That is the useful default, but #6 should say whether a pack
   containing a refused import is "loadable with a caveat" or "incomplete", and
   whether an unused refusal entry is itself an error.
5. **The first pin remains TOFU.** Digests catch post-pin tampering and moving
   targets, not a malicious first fetch. Nothing in this spike changes that
   caveat from #6.

---

## 6. Limits of this spike

- The schema.org extract was supplied at `/tmp/opencode/s30.ttl`; it was not
  re-fetched, and the manifest `origin` says so. `publisherVersion: 30.1` is the
  label under which it was supplied, not a verified upstream re-download.
- The store is in-memory (`default-features = false` excludes RocksDB). "Commit
  nothing on failure" is proven by `commit_calls=0` and an empty store; proving
  rollback on a persistent store would need a different build.
- Only `text/turtle` is mapped; an unknown media type fails before parse.
- Duplicate entry IRIs are not rejected. With one document per IRI in a pack this
  is harmless, but a real loader should reject duplicates.
- The `LD_PRELOAD` shim sees calls from the binary and its shared libraries, not
  calls made internally inside libc; it would still see the entry to
  `getaddrinfo`/`socket`. This is corroborated by the zero-hit source search and
  the absence of any network crate.
- No SHACL validation was run. The shapes file is loaded as a payload; whether
  shapes execute is #6 policy, not this spike.
- The spike briefly ran twice concurrently after a restart; the second process
  wrote to the same directory and changed the schema entry's `origin` metadata
  only. Payload bytes were unchanged and the four payload digests re-verify
  against the manifest; the checks and transcripts above come from both runs.
- Semgrep: the MCP `semgrep_scan` rejects paths outside the workspace, so the
  local CLI was used: `semgrep scan --config p/default` over all four sources —
  **0 findings** (`11-semgrep.txt`).

---

## 7. Reproduction

```sh
cd /tmp/opencode/spike-29-pack
python3 build_fixture.py                 # writes pack/ and fixtures/ from actual bytes
cargo build --release --offline
cargo build --release --offline --target x86_64-unknown-linux-musl
./run_checks.sh                          # writes transcripts/01…10
semgrep scan --config p/default --no-git-ignore \
  src/main.rs build_fixture.py run_checks.sh probe/netwatch.c > transcripts/11-semgrep.txt
```

Files:

```text
src/main.rs          loader + probe
build_fixture.py     manifest/payload generator and failure variants
run_checks.sh        reproduces every transcript
probe/netwatch.c     LD_PRELOAD socket/DNS logger
pack/                verified pack (manifest + 4 payloads)
fixtures/            tampered, missing, unpinned copies
transcripts/         evidence (01–12)
HYPOTHESIS.md        frozen criterion
```

---

## 8. Overall

The pack model holds: a manifest of digest-pinned, byte-verbatim payloads plus an
`importMap` and `refusals` loads a multi-document ontology with a shapes file and
a third-party extract with no network, fails closed on tampering and missing
bytes before the parser, and refuses unpinned imports by IRI. The enabling
mechanism is OWL 2 §3.4 redirection, but it is executed by loader code — the
Rust parser does not do it. That is the answer #29 was asked to produce.
