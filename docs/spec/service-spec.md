# Service specification — generic ontology MCP service

Ticket: #11. Status: synthesis of resolved decisions; this document makes no new decisions.
Citations are ticket numbers (`#n`) and reports under `docs/research/ontology-graph-provider/`.
`UNRESOLVED` marks a fact the resolved record does not contain; it is not a decision.

A build effort can start from §§2–6. §8 is the list it must not silently decide for itself.
§9 names contradictions instead of choosing between them.

---

## 1. Problem statement and jobs

### 1.1 Product

The product is a **generic ontology MCP service**: a server that owns an RDF graph, serves it to
agents over MCP, and accepts agent writes only through an accountable Transform primitive (#1, #8,
#25). It is not a consumer agent, a hosted product, or a document system (#1, #25).

The **reference implementation** is an **agentic software factory** whose requirements, decisions,
stories, examples, scenarios and tests live as one traceable graph. It is the only concrete thing to
test against, and deliberately not the only schema the product must carry (#1, #19, #25). Its proving
sentence:

> "For any line of code, why does it exist?" is answered as a citable graph path —
> idea → requirement → story → example → scenario → test → code → commit — with an assertor and
> validity on every edge; "what breaks if this idea changes?" is the same path backwards. (#19)

The BDD/DDD spine is a **deployment input and fixture**, never the service's fixed schema (#1, #19,
#25). BDD-specific decisions are labelled as such.

### 1.2 Consumers and deployment inputs

Consumers are unknown until runtime (#13). The deliverable is the server itself, installed by third
parties locally or remotely (#1, #17). The installer supplies the ontology, shapes, corpus and pack;
nothing about them ships (#1, #13, #18). The service must therefore **describe itself at runtime**
(tools, ontology, capabilities, limits, policies) to an agent that has never seen the installation
(#2, #8, #13).

### 1.3 Jobs hired

| Job | In / out | Source |
|---|---|---|
| Identity and type lookup ("what is X?") | in | #2 |
| Multi-hop traversal ("how does X reach Y?") | in | #2 |
| Comparison across sources | in | #2 |
| Provenance-seeking ("why does this exist / what supports it?") | in | #2 |
| Conformance checking against supplied shapes/policy | in | #2 |
| As-of and staleness ("was this true then / is this still current?") | in | #2 |
| Capability and schema discovery | in | #2 |
| General chat; domain judgement ("is this requirement good?"); uncited summarisation | out — refused or routed elsewhere | #2 |
| Arbitrary web fetch/dereference outside the pinned pack | out | #2, #6, #28 |
| File, document, rendering or projection management | out — client code | #2, #25 |
| Writes without an actor | out | #2, #8, #25 |
| Multi-tenant hosting | out | #2, #17 |

### 1.4 Generic invariant and call budget

> An agent that has never seen this corpus reaches a citable answer using only `server/discover` and
> the ontology, and can say why the answer holds. (#2)

The budget is a tiered cost axis, not part of the invariant (#2):

| Question class | T1 | T2 | T3 |
|---|---:|---:|---:|
| Lookup | ≤2 calls | ≤4 | ≤6 |
| Multi-hop / trace | ≤5 | ≤8 | ≤12 |

Beyond T3 is an interaction failure even if the answer is citable (#2). A T3 call failure on a gold
path is a **failure** of the evaluation, not a diagnostic (#9). The deterministic scripted client is
the measurer; #9 finalises the tiers against the #8 surface (#2).

**Fixed:** tool grammar and provenance contract. **Configurable:** ontology, shapes/policy, tool-surface
selection and write policy (#2, #8). The BDD ontology remains a deployment input (#2).

---

## 2. Settled meaning of ontology and ontograph

### 2.1 Substrate

`ontograph` here means **ontology-first RDF retrieval** — the TrustGraph/OntoRAG lineage — not
Microsoft GraphRAG, emergent extraction or a vendor-hosted graph (#3, #7). The retrieval mechanism is
typed traversal over an RDF graph; vector RAG is the evaluation baseline, not the product (#9, #14).

| Decision | Settled position | Source |
|---|---|---|
| RDF version | **RDF 1.1** (2014 RECs); RDF 1.2 and SPARQL 1.2 are drafts and not the substrate | #7, #20 |
| Ingest syntax | Turtle and SHACL accepted | #7 |
| Inference | RDFS closure only; no OWL reasoner | #4, #7 |
| Named graphs | The multi-schema mechanism, but carry no semantics by design; isolation, schema binding and cross-graph validation are service code | #20 |
| Query | Bounded **read-only** SPARQL subset; **no SPARQL Update for agents** | #7, #8 |
| Writes | Typed Transform carrying an actor; no generic triple mutation | #7, #8 |
| Blank nodes | Skolemised before agents see them | #20 |
| IRIs | Absolute, string-compared, no normalisation, permanent once minted; `sameAs` is not a merge tool | #20, #22 |
| Caller identity | OAuth `client_id`; neither MCP nor A2A reads DIDs or WebIDs | #22 |

### 2.2 Vocabulary, pack and trust

The rule is **ship the frozen, pin the living, mint only the gap** (#6, #28).

| Class | Handling | Source |
|---|---|---|
| Frozen vocabulary — RDFS, OWL 2, SKOS, SHACL, PROV-O, DCMI | Embedded as a label table of roughly 60 IRIs and labels; unchanged since 2009–2017 | #6, #28 |
| Living vocabulary — e.g. schema.org | Pinned reference with digest, size, origin, licence and publisher version; never fetched at query time | #6, #28 |
| Service-minted terms | Exactly three: **approval** (who approved what, when), **validity** (truth interval, distinct from record lifetime), **extraction trust** (machine-extracted vs curated) | #6, #28 |
| Provenance base | PROV-O supplies actor, derivation and time; it has no approval and no business validity (`prov:invalidatedAtTime` is record lifetime) | #28 |

**Pack** — a manifest of pinned references plus byte-verbatim payloads, not a directory of Turtle
(#6, #28, #29). Entry fields as validated in #29: `iri`, `path`, `sha256`, `size`, `origin`,
`license {id,url}`, `publisherVersion`, `mediaType`, `role`; plus a top-level `refusals` list naming
entries the service must refuse, with the reason (#6, #29). Payload licences must permit verbatim
redistribution; open artefacts only; no ISO/CIS material (#1, #19, #28). The loader type-checks
`origin`, `publisherVersion` and `role` as strings and `license` as `{id, url?}` with `url` an
absolute IRI; a type error is a manifest refusal. A missing metadata field, an unknown licence id or
an undocumented role is accepted but reported as `accepted_unverified` in the install report, never
silently as verified (#83).

**Loader** — OWL 2 §3.4 sanctions import redirection, but Oxigraph 0.5.14 does not follow
`owl:imports` even to `file:///…`; import resolution is therefore **service loader code**, not parser
behaviour (#29). The validated pipeline is: manifest → path safety → size/SHA-256 verify of every
payload before any parse → parse verified bytes → collect imports → map each to an entry or refusal
(else fail naming the IRI) → topological order with cycle detection → **one commit** → post-store
import check (#29). No network path exists in the loader; `SERVICE`, remote `@context` and unpinned
`owl:imports` are refused (#6, #28, #29). Every ingested graph records the pack digest (#28); the
discover manifest reports pack identity, version and digest (#8, #15).

**First pin is trust-on-first-use.** Digests catch later tampering and moving targets, not a malicious
first fetch; origin and digest are stored so later pins can be diffed (#6, #29).

### 2.3 Assertion model

An **assertion** is a stored RDF statement together with its graph, provenance and validity interval
— the graph's unit of content (#GLOSSARY, #6, #18). Required semantics:

| Concept | Meaning | Source |
|---|---|---|
| Validity interval | `valid_from` / `valid_to` claimed true; distinct from record lifetime | #6, #18 |
| Retraction | Ends validity without deleting the record | #6, #18 |
| Commit version | Immutable snapshot id; a read pins one and cannot observe half a commit | #18, #27 |
| Approval | A dated assertion by an actor that something is accepted; distinct from a test passing | #6, #8, #24 |
| Assertor | The actor responsible for an assertion; required on every edge claiming validation | #24, GLOSSARY |
| Extraction trust | Machine-extracted vs curated; uncertainty is carried by this and validity, not a confidence score | #6, #8 |
| Stale edge | An edge whose support lapsed or was retracted; reported as stale, never current | #8, #23 |
| Provenance | Who asserted or derived it, from what, and when (PROV-O shapes this) | #6, #28 |

The spine is idea → requirement → story → example → scenario → test → code → commit → verified, with
an assertor and validity on every edge; **executable ≠ requirement-bearing**, so a test validates a
requirement only when an assertor says so (#1, #19, #24). No interchange format carries link
staleness, so staleness is structural in this service, not a file convention (#23, #24).

**Service vocabulary (settled, #32, ADR-0005).** One namespace, `urn:tg:`, unversioned; a breaking
change adds `urn:tg:v2:` terms alongside rather than retracting these. Exactly the three minted
terms of §2.2, and no more; #30's Transform fields (`urn:tg:policy`, `urn:tg:clientId`,
`urn:tg:baseVersion`, `urn:tg:headVersion`) sit in the same namespace but are record fields, not
semantic terms.

| Term | IRI(s) | Shape |
|---|---|---|
| Validity | `urn:tg:validFrom`, `urn:tg:validTo` | `xsd:dateTime` literals **on the assertion statement** (`urn:assertion:<ULID>`); the Transform activity keeps record lifetime only. An absent `validTo` means open-ended |
| Approval | `urn:tg:approves` | Its own assertion in `urn:graph:provenance` whose object is the approved **assertion IRI**, carrying the asserting actor (`prov:wasAttributedTo`) and a dated validity interval; separable from the approved record and independently retractable |
| Extraction trust | `urn:tg:extractionTrust` | One literal on the assertion, closed vocabulary `"curated"` / `"machine-extracted"`. Bulk pack data has no assertion node (ADR-0004), so its trust rides on the **graph binding** and defaults to `curated`. Every citation carries `extractionTrust` beside validity, so `query`, `describe` and `trace` expose it per cited item |

Validation criterion: every managed assertion carries exactly one `urn:tg:validFrom`
(`xsd:dateTime`), at most one `urn:tg:validTo` not earlier than `validFrom`, and exactly one
`urn:tg:extractionTrust` from the closed pair; every `urn:tg:approves` object resolves to an existing
assertion IRI. Violations are policy violations (#54) and, where shapes are supplied, validation
failures (#44).

### 2.4 The graph is the artefact

The graph is authoritative **for the service**; flat PRDs, ADRs, specs, story files and `.feature`
files are client-rendered projections, not sources of truth (#1, #25). The product boundary is the
MCP interface: files, editors, renderers, review surfaces and document stores belong to clients (#1,
#25). The graph is the harness backbone for contextual reasoning about work in progress, not a human
interface (#1, #25). A decision that quietly re-establishes a file as canonical is wrong unless #25
says so (#1).

`UNRESOLVED`: whether the service performs **extraction** from supplied documents, and in what input
format. #18 says extraction is the untrusted path and every extracted fact is marked machine-extracted;
#14 isolates retrieval and does not implement extraction; no ticket specifies an extractor. The
service must at minimum accept caller-supplied assertions marked curated or extracted; whether a v1
extractor exists is a build decision.

---

## 3. Consumption contract

### 3.1 Discovery

MCP spec `2026-07-28`: no sessions, no `initialize` handshake; `server/discover` is mandatory and is
the first call (#5, #8, #15). One compatibility exception since 0.1.2: a client whose `discover`
yields nothing usable is answered on `initialize` with a `2025-11-25` or `2025-06-18` revision, never
the native one, and the handshake creates no session (#101). The discover result carries:

| Field | Content | Source |
|---|---|---|
| `supportedVersions` | `["2026-07-28"]` | #15 |
| `capabilities` | tools | #15 |
| `ttlMs`, `cacheScope`, `resultType` | Sent explicitly; the SDK defaults missing MUST-fields, so the server cannot rely on client validation | #15 |
| `_meta["ontograph/manifest"]` | pack id/version/digest, class/property/node/edge counts, the served-tool list with semantics (the §3.2 eight are the target taxonomy; the manifest lists what the server serves), limits (max page bytes, state-handle TTL), policies (strict/lenient, writes on/off, undeclared-term behaviour), capabilities (`as_of`, `trace`, `transform`) | #8, #15 |
| `instructions` | Two-step schema guidance, completeness marker, no Update, no sessions | #15 |

The manifest is compact, not a full ontology dump (#8). `describe` returns a class or predicate's
details on demand, including property counts and usage (#8, #15).

### 3.2 Tools

Eight tools (#8). The spike in #15 exercised `ask`, `query`, `describe`, `trace` and the refusal paths;
`explain`, `as_of` and `validate` were present but shallow (#15).

| Tool | Semantics |
|---|---|
| `ask` | Natural-language question → ranked facts, citations, path/explanation. English→plan is `UNRESOLVED` (#14). |
| `query` | Bounded, read-only SPARQL subset; no Update. Undeclared terms refused under strict, answered-and-flagged under lenient, naming the term (#8). |
| `describe` | Class/predicate details, counts, properties, usage on demand (#8, #15), optionally at a pinned commit (#92). |
| `trace` | Path from/to an entity; reports stale edges explicitly rather than leaving validity to the consumer (#8). Presentation shape is §8 fog. |
| `explain` | Provenance/derivation for a node, assertion or path (#8). |
| `as_of` | State at a pinned commit version or validity time (#8, #18). |
| `validate` | Conformance against supplied shapes/policy; reports violations under the configured policy (#8, #18). |
| `transform` | Opt-in write: assertions + retractions + actor + validity + policy; approval is a separate dated assertion (#8). |

`as_of` is served: it is the bounded `query` evaluated against a pinned commit snapshot, and takes
`sparql`, the §10.3 attach set, and exactly one of `version` or `at` (an RFC3339 **UTC** instant; instants are compared in a
canonical fixed-width form, and an offset or any non-UTC spelling is refused). The resolved pin is reported as
`_meta["ontograph/as_of"]`. Validity is evaluated at the pin's own instant, never at now; a version
the store does not have is refused and a time before the first commit is `no_results` (#55).
`ask` and `validate` are not served.

The same pin is available on `describe`, `trace` and `explain` (#92): exactly one of `version` or
`at`, omitted for the current state, resolved and reported identically. Every read evaluates one
view, so a pin means the same thing to all four, and an assertion whose first commit is later than
the pin does not exist at it — not as data, not as a retracted row, and not as an explainable
record.

No general assistant, no domain judgement, no Update, no crawl, no file/rendering (#2, #8). The exact
SPARQL grammar (which operators and property paths are exposed) is `UNRESOLVED`; the settled
constraints are read-only, bounded, no `SERVICE`, no Update, and refusal of unpinned/federated access
(#7, #8, #28).

### 3.3 Response contract

Every tool result carries the following (#8, #15):

```
status: ok | no_results | no_path | refused | error
facts/rows: [...]
citations: [{ graph, assertor, validity:{from,to}, packDigest, extractionTrust }]
  # packDigest is the bound digest, or null when only a per-quad assertion can cite the row
path/explanation: [...]
ontology_terms: [...]
completeness: { returned, offset, total_matches, remaining, complete,
                handle?, next_cursor?, full_result_bytes?, note? }
extractionTrust: per fact (curated | machine-extracted)
```

Rules:

- **Ranked deterministically** by validity, then recency, then specificity. No invented confidence
  score; extraction trust and validity carry the uncertainty (#8).
- **Lapsed rows are marked; retracted rows leave the view.** A fact whose validity interval has
  closed is still returned by `query`, carrying the `[stale: …]` marker vocabulary `trace` uses.
  An assertion whose only support is retracted is not current evidence and yields no row (#46);
  `trace` still reports such an edge, marked (#71, glossary *stale edge*).
- **Trust aggregation is conservative.** A fact aggregated from several statements is
  `machine-extracted` if any of them is; a citation covering mixed trusts is split per distinct trust,
  so a curated citation never stands in for extracted data (#32, ADR-0005).
- **No path vs no results** are distinct answers. "No path from the installed ontology" names the
  missing type or predicate and points at `describe`; "no results" means the graph has nothing on a
  sanctioned path (#8, #15).
- **Partial results are always marked.** Never silently truncate (#8, #15).
- **Envelope headroom.** A declared page cap must reserve bytes for the JSON-RPC envelope; #15's
  first implementation exceeded its declared 32 KiB cap because it counted rows only. Reserve ≥4 KiB
  under any page cap (#15).
- The SDK accepted `structuredContent` with no `outputSchema`; the envelope, not a tool output schema,
  carries the contract (#15).

### 3.4 Size discipline, pagination, refusal

Output is bounded server-side; MCP has no protocol result-size limit, so this is the server's job
(#5, #8). A request over the cap returns a **refusal with a narrowing hint**, not a partial answer
(#8). Large legal results page through an explicit server-minted state handle plus opaque cursor; no
session and no implicit state (#8, #15).

#15's validated baseline values (evidence, not a product decision): 32,768-byte page cap with 4 KiB
envelope reserve, `ask` 20 rows, `query` `LIMIT ≤ 100`, traversal depth ≤ 4, state-handle TTL 900 s.
A 779,431-byte result paged in 28 frames, max 29,461 bytes per page, every frame parsed, no truncated
JSON (#15).

### 3.5 Read/write split and transport

Read-only by default. Writes only through `transform`, opt-in per installation, carrying an actor,
validated against shapes/policy before commit; approval is a separate dated assertion (#8). Write
mode is reported in `server/discover` (#8, #17).

Transports and auth follow #17: local `stdio` with no MCP auth; remote Streamable HTTP with OAuth 2.1
+ static bearer. mTLS is outside the MCP auth model (#5, #17). Details in §6.

---

## 4. Write model and store

### 4.1 Transform semantics

A **Transform** is one write request carrying its assertions and retractions together with
provenance and validity, applied as one commit and recorded in the graph (#GLOSSARY, #8).

| Property | Requirement | Source |
|---|---|---|
| Atomicity | Transform record and effects both present or both absent; `kill -9` before/during/after leaves no partial state | #30 |
| One commit | One redb write transaction allocates `head+1`, CAS-checks `expected_head`, rejects a duplicate transform id, writes N quads + record, commits | #27, #30 |
| Commit version | Monotonic; every commit bumps `head_version`; a pinned reader at an old version cannot see a later commit | #27, #30 |
| CAS | Two transforms on the same base: one conflicts cleanly, nothing lost; retry at the new head | #30 |
| Idempotency | Client-supplied transform id is the idempotency key; the unique check is in the same transaction; replay rejects without duplicate effects or activity | #30 |
| Provenance | A PROV-O Activity in `urn:graph:provenance`: actor, start time, client id, base/head version, policy, assert/retract counts, validity, generated/invalidated links | #30 |
| Validation | Shapes/policy checked before commit; `fail` rejects the whole transform (zero state); `warn` commits and records a violation; `quarantine` is policy fog | #8, #18, #30 |
| Approval | Separate dated assertion by an actor; not part of the Transform record in #30 | #8, #6 |
| Store-agnostic | Service uses only `open`, `commit_version`, `commit_transform`, `snapshot`; no store-specific transform logic | #30 |

Validated record shape (#30):

```
<t>  a prov:Activity ;
     prov:wasAssociatedWith <actor> ;
     prov:startedAtTime "2026-12-12T22:08:58.515Z"^^xsd:dateTime ;
     urn:tg:clientId "req-1" ; urn:tg:baseVersion 0 ; urn:tg:headVersion 1 ;
     urn:tg:policy "fail" ; urn:tg:assertCount 4 ; urn:tg:retractCount 0 ;
     urn:tg:validFrom "…"^^xsd:dateTime ;
     urn:tg:validTo "…"^^xsd:dateTime ;
     prov:generated << <s> <p> <o> >>      # one per asserted quad
     prov:invalidated << <s> <p> <o> >>    # one per retracted quad
```

The activity IRI is a 26-character ULID minted before the commit. `oxrdf 0.3.6` allows a triple term
only in object position, so the link is written as `prov:generated <<s p o>>`, the inverse of
`prov:wasGeneratedBy` (#30).

**Caveat, not a settled shape.** The record above encodes assertion identity as **RDF 1.2 triple
terms**, while #7 chose RDF 1.1. `trace` reads use the indexed quad API, not SPARQL, because a constant
triple term in SPARQL object position returns zero rows on this build (#30). The encoding is an open
decision (§8, §9); the Transform must not be frozen until it closes.

Overhead measured in #30 (no threshold): one extra quad per assertion plus nine fixed record quads
(+2 validity, +1 per violation). A one-quad transform is 5× a plain write and 11× the quads; 12,500
quads is one transform at 120.3 ms, 3.84× plain latency, 2.00× quads (#30).

### 4.2 Store contract and ADR-0001

**Store: a fork of Oxigraph 0.5.14 with redb 5.0.1**, confined to `storage/` plus feature wiring
(ADR-0001, #27). The fork is 1,584 added / 10 removed source lines for the full P2 adapter; the
Transform primitive is a further +135/−10 in `storage/` + `store.rs` (#27, #30).

| Measurement | Value | Tier / source |
|---|---|---|
| Binary, stripped static-musl | 4.86 MiB | T1 (≤8 MiB); 3.14 MiB headroom | #27, ADR-0001 |
| Install-time load | 6.7–7.0× in-memory P0 (150–157 ms) | T2 | #27, ADR-0001 |
| Query p95 | BGP 1.4×, property path 2.4×, graph ~1× | T1 | #27 |
| RSS | 31.0 MiB, 3.4× P0 | recorded | #27 |
| On-disk | 8.6 MiB per 12.5k quads | recorded, not gated | #27 |
| Durability | `Durability::Immediate`; 7 kill-9 points; `validate()` clean | invariant | #27, #30 |

`/tmp` is tmpfs, so fsync timings are optimistic and `kill -9` cannot distinguish `Immediate` from
`None`; only power loss would (#27, #30).

**R6 vs R11.** R6 (commit-version pinning) lives in the adapter: every commit increments
`head_version` in the same transaction and a read transaction sees a pinned version (#27). R11
(validity ranges, retraction) stays **service code**: the adapter stores no per-commit change log and
no validity columns (#27). redb retains MVCC history only while a read transaction holds the old
pages, so "as of an arbitrary old version" after restart is answered by a replay over the durable
provenance graph (#34, #56), not by redb MVCC and not by a separate history table. The adapter methods were private in #27; #30 adds `Store::commit_version`,
`Store::commit_transform` and `Store::snapshot()` (#27, #30).

**Named-graph identity (ticket #34).** An assertion is identified by its opaque
`urn:assertion:<ULID>`, never by statement content or graph. Its graph is an immutable attribute,
`dcterms:isPartOf <graph>`; asserting the same triple in another graph is a **new** assertion, and a
retract/reinstate keeps the original identity. Moving a claim is retract in one graph plus assert in
another, never an edit of the record. `urn:graph:default` is a graph name like any other; a graph is
a scope, not a property of an actor or workspace. This keeps identity content-free and append-only;
ADR-0003's "one named graph per assertion" remains the rejected fallback.

**Durable whole-dataset `as_of` (ticket #34).** A commit version is a **dataset snapshot**: it pins
every graph together, so an attach-set read at version N sees each attached graph at N. Validity
time filters *within* that snapshot; it is not a second pin. The provenance graph is the durable
history — no separate log table: every activity already records `prov:startedAtTime` and
`urn:tg:headVersion`, and every assertion is an append-only record with its graph and
generated/invalidated entries. The pack-load activity records the version of its commit (#56), so
the install is a pinnable commit. To read version N, fold entries with `headVersion ≤ N`; a quad
physically absent now is reconstructed from its assertion record, and one quad is one row (RDF set
semantics, §10.3). To read a validity time, resolve the greatest commit **version** whose
`committed_at ≤ t` — not the activity with the latest timestamp, so a backdated transform cannot
hide a later commit — then fold with validity at the requested instant. A time before the first
commit is `no_results`. History is retained indefinitely for v1: no pruning, no deletes, growth
documented. `as_of` covers this store's transform history; an install replacement is a new store
directory, not an older version. The load activity records its commit version, so the install is a
pinnable commit and the history survives a restart. A store installed by a build before #56 has no
load-version record: its install is time-unpinnable (an `at` pin at the install stays `no_results`),
and no migration is promised; a version pin still reads it. Measured in #56 on the development host: one pinned
read replays a 100-commit store in about 20 ms and a 400-commit store in about 130 ms; provenance is
about 95% of stored quads at ~20 quads per assertion. History reads are linear passes over the
provenance entries — activities and statements are grouped in one pass, and nothing rescans the
store per assertion — so cost grows with those entries, not with a log table.

One edge semantic is named rather than hidden: a transform assertion of a quad that was already
present as install-era data **adopts** it into the transform history (same triple in the same graph,
§4.2), so a pinned read before that commit no longer sees the install copy — the assertion record is
the authority, and an install triple without any assertion stays visible at every version. The fold
at N also omits an assertion whose first entry is a later commit: it holds versions from 1, so an
order of 0 is "not yet asserted", never a commit, and `describe`/`trace`/`explain` answer from the
state at N rather than from a record written later (#92).

Cost: no storage beyond the provenance the service already keeps; replay is linear in the
provenance entries, measured by #56, with checkpoints as the fallback if it is slow.

The service-facing contract is:

```text
Store::open(path)
Store::commit_version() -> u64
Store::commit_transform(add_quads, retract_quads, expected_head, transform_id)
    -> Commit { version, ... }        # CAS + unique id in one transaction
Store::snapshot() -> Snapshot         # version, len, contains(quad), quads()
```

Memory and RocksDB backends refuse `commit_transform`; the Transform path requires a versioned store
(#30). The store error is currently classified by message text (`StorageError::Other`); a typed error
is a build improvement, not a decision (#30).

### 4.3 Data model

- **Quads**, with named graphs (#20, #30). A named graph is the sharing scope; an assertion's graph
  is immutable (`dcterms:isPartOf`, #34) and every read is scoped to explicit graphs.
- **Provenance graph** `urn:graph:provenance` holds Transform activities and is the durable history
  for `as_of` (#34); it is not an access-control boundary (§10.4).
- **Service-minted terms**: approval, validity, extraction trust (#6); IRIs and shapes settled by
  #32 (§2.3, ADR-0005). An approval's `urn:tg:approves` data quad lives in the graph it asserts
  into (default unless named); its reified `rdf:Statement` lives in `urn:graph:provenance` like every
  other assertion, and its citation comes from the data graph's binding.
- **Pack digest** recorded on every ingested graph (#28).
- **Skolemised blank nodes** (#82, #20, #22): every blank node in an ingested **data** entry
  becomes `urn:skolem:<entry sha256>:<n>`, with `n` its first occurrence in the parser's quad
  stream for that pinned entry (a nested property list emits its children first, so the inner
  node is `:0`). It is deterministic for the same bytes — the same pack mints the same IRIs on
  reload and restart into any store; two packs cannot collide unless they share an entry digest,
  which is the same bytes and therefore the same identity — and it is string-compared like any
  IRI. Re-serialising a pack changes its entry digest and therefore its Skolem IRIs. The transform
  tool cannot introduce blank nodes (its terms are IRIs or literals), so ingest is the only
  agent-visible source; shapes entries keep their blanks (the validator needs them to recognise
  unsupported constructs, and the shapes graph is not attachable), and provenance violation
  records may hold blank nodes that no tool exposes. A store installed by a build before #82 keeps
  its blank data — reload is a no-op — so it must be re-installed to acquire Skolem IRIs; no
  migration is promised.

### 4.4 SHACL, validation and ingestion

Ticket #33. SHACL is an **optional** deployment input; an installer with a plain graph must still
run. With no shapes, the service runs **unvalidated and says so** in the install report and
`server/discover`.

**Engine and subset.** SHACL **1.1 Core**, via the maintained `shacl` crate from the rudof
project (pure Rust, same `oxrdf` term model), is the chosen engine. Supported constraints:
`sh:targetClass`, `sh:targetNode`, `sh:property`, `sh:path` (predicate paths),
`sh:datatype`, `sh:class`, `sh:nodeKind`, `sh:minCount`, `sh:maxCount`, `sh:pattern`, `sh:in`,
`sh:closed`, `sh:ignoredProperties`, `sh:severity`. **SHACL-SPARQL constraints are deferred** (no
code execution inside validation) and **SHACL 1.2 / SHACL-DS are deferred** (Working Drafts; 1.2
still validates one data graph against one shapes graph). If the crate breaches the poisoned-build
or T1 purity gate, the fallback is the same documented subset implemented in service code — not a
larger engine. The implemented subset uses Rust `regex` for `sh:pattern` (no backreferences or XSD
character classes) and predicate paths only; v1 validates the single default data graph, and graph
boundaries arrive with attach sets (#86).

**Dataset scope.** Validation is per graph: each data graph is validated against the pack's shapes
graph, with targets resolved inside that data graph. Shapes entries (`role: shapes`) are committed
to `urn:graph:shapes`, a service graph that default reads never expose. There is no dataset merge
and no non-standard SHACL-DS vocabulary; a rule that needs another graph is unsupported. An
unsupported construct in
a supplied shapes graph **refuses the install**, naming the shape and constraint; unsupported
shapes never load as inert triples and never pass silently.

**Validation states.** `validation` is one of three values, in the install report and
`server/discover`:

| Value | Meaning |
|---|---|
| `unvalidated` | No shapes were supplied. Never a pass. |
| `validated` | Shapes were supplied and the batch produced zero violations under the supported subset. |
| `violations` | Shapes were supplied, violations were found, and the selected policy committed them with records (`warn`/`quarantine`). |

**Pass/fail criterion.** A batch validates iff every supported constraint produces zero violations.
A batch with no shapes is `unvalidated`, not passing. Violations name the shape, path, focus node,
value and constraint component.

**Violation policy.** The installation selects `fail`, `warn` or `quarantine` at install time
(`--policy`), persists it in the install sidecar, and reports it in `discover` as
`policies.violation_policy`; the default is `fail`. A transform carries a requested `policy`
bounded by the installation: a `fail` installation cannot be relaxed, `warn` permits `fail` or
`warn`, and `quarantine` permits any. The **effective** policy is recorded on the transform
activity; `discover` reports the installation policy, not the last request's. Changing the policy
on an existing install is refused: a policy change needs a fresh install, so a `fail` floor is
never imposed silently on data a `warn` install already accepted.

| Policy | Transform behaviour | Install behaviour |
|---|---|---|
| `fail` | Reject the whole transform; zero state, violation records included. | Refuse the install; the live store is untouched. |
| `warn` | Commit the batch and record the violations in `urn:graph:provenance`; `validation: violations`. | Install and record violations; `validation: violations`. |
| `quarantine` | Commit **zero quads to the target graphs**; write the rejected batch and its violations to `urn:graph:quarantine`. | Refuse the install and report the violations; no store is swapped. |

A `quarantine` transform cannot carry a retraction or reinstatement: the batch would otherwise be
recorded as having applied a change it never applied, so such a request is refused with zero
state.

Quarantine holds rejected data, so the retention and PII implications are documented; it is not a
data-loss-free audit log by default. `urn:graph:quarantine` is a service graph name, not a minted
semantic term (ADR-0005's three terms are unchanged). No default read exposes it, and it is service structure: an attach set cannot name it (§10.3), so there is no client read path in v1.

**Pack refusals.** A listed refusal is a **loadable caveat**: the refused `owl:imports` target is
recorded, skipped, and the install succeeds; the report and `server/discover` list it. An
**unused** refusal is a manifest inconsistency and refuses the install, as does a refusal that
names an already-pinned entry. Duplicate entry IRIs and unknown media types fail closed. Nothing
is fetched at load or query time.

**Malformed input.** Malformed RDF is always refused; malformed shapes are refused at load.
Undeclared predicates are accepted-and-flagged in lenient mode and refused in strict mode.

---

## 5. Success criteria and evaluation

### 5.1 Fixture

The corpus is the #19 reference fixture, not a broad external corpus (#9):

- 60–100 paired questions with mechanical gold graph paths (#9, #19). 25 questions is a smoke test,
  not a gate (#19, #14).
- Seeded traces: stale, executable-but-not-requirement-bearing, and retracted (#9, #19).
- A second, non-BDD domain: the Matt Pocock skills project as candidate (a small open schema for
  skills, triggers, capabilities and dependencies), or a hand-built skills ontology if its licence or
  content does not fit. It proves genericity, not a second product (#2, #19).
- Authored and curated by the owner; agents propose; open artefacts only; no ISO/CIS material (#9).
- The source format is agent-native; `.feature` and industry formats are human **projections**
  generated from the graph (#19, #25). The exact format is fog (§8).
- The deterministic scripted MCP client is the evaluator; the sister factory is a later end-to-end
  integration, out of the gate while mid-build (#19).

### 5.2 Baseline

Primary baseline: the **markdown-scan + model** workflow on the same corpus and questions, with
install/ingest amortised over the query set (#9). Diagnostics only: vector-only RAG on the same
corpus, and a human-expert spot check for calibration (#9). No named graph-RAG product is a gate
(#9). The comparison is relative, not an absolute time budget (#18).

### 5.3 Metric and threshold

- **Primary metric:** gold-path and citation accuracy per question. Strict means all gold answer nodes
  are returned **and** all gold path triples are cited; an answer without the intermediate citation is
  a loss (#9, #14).
- **Diagnostics:** call count against the #2 tiers, latency, ingest cost, ontology conformance, and an
  LLM judge. These inform; they do not pass the gate (#9).
- **T3 rule:** a T3 call failure on a gold path is a failure, not a diagnostic (#9).
- **Shippable:** at least **5 discordant wins, p < 0.05**, over the baseline on the primary metric;
  **no T3 call failures** on gold paths; the reference factory passes the two-direction trace test
  (#9).
- **Small delta is inconclusive**, never rounded up (#9, #14).
- Report the discordant wins, not only an aggregate (#9, #19).

### 5.4 Regression discipline

Version the fixture, questions and gold paths. Re-run on any ontology/pack/schema change and any
tool-contract change. Drift is a lost or wrong path/citation, not changed wording. Accept a changed
answer only with a recorded schema version and a re-baselined gold set (#9).

### 5.5 What #14 and #15 establish — and do not

#14 is a **diagnostic only** (#9, #14):

- 25 supplied-plan questions over a 60-document synthetic stand-in corpus, vector-only top-5.
- Strict 1.000 vs 0.640, +0.360; 9 wins / 0 losses / 16 ties (p = 0.002 by construction).
- Budget-inflated: four multi-answer questions exceed top-5; on the 21 that fit, +0.238 with 5 wins /
  0 losses (p = 0.031).
- Effect is depth-driven: vector is competitive at 1–2 hops and fails 6 of 7 at 3+.
- The typed plan was supplied, so **English→plan is unsolved**; there is no T3 model call, no
  stale/retracted trace, no second domain.
- It does **not** satisfy #9's gate (#9, #14).

#15 is a **protocol-layer** pass (#15):

- Official MCP SDK 2.3.0, discover-first, spec `2026-07-28`; all eight tools listed; writes and Update
  refused.
- A 779 KB result paged in 28 bounded frames; every frame parsed; no truncated JSON; the SDK defaults
  missing discover MUST-fields and surfaces a truncated frame as an opaque timeout.
- It is a protocol client, **not an LLM host**; model behaviour and host context caps (e.g. Claude
  Code's 25k-token output cap) are untested (#15).

---

## 6. Constraint assessment and verdict

### 6.1 Method

Invariants are binary: atomic commit, crash recovery, RDF semantics, no silent fetch, no data loss.
Other axes are tiered and ordered **purity → performance → size → maturity → maintenance** (#1).

Purity tiers: **pure Rust** (no C/C++ source compiled; the musl link through the C driver is not a
compile) → **implement the missing capability in Rust** (fork, adapter or bespoke) → **accept an
impure C dependency only to avoid blocking the project** (#1). SQLite, RocksDB and `ring` are
last-tier, not forbidden; size, atomicity, durability and transform remain hard gates (#1). A
pure-Rust TLS provider is preferred; `ring` is the last-tier fallback (#1).

Size tiers: **T1 ≤8 MiB, T2 ≤16 MiB, T3 ≤32 MiB**, with waivers recorded against the axis (#1, ADR-0001).

### 6.2 Verdict table

| Constraint | Settled position | Verdict | Residual risk |
|---|---|---|---|
| **Pure Rust** | Fork + redb compiles with no `cc`/`bindgen`/`-sys`/C object; only the musl linker | **PASS at T1** for the store (#27, ADR-0001) | TLS `rustls`/`ring` needs a musl-targeted C cross-compiler at build time; this is T3 purity and must be recorded, not hidden (#16) |
| **Size** | Store artifact 4.86 MiB; assembled service binary 4.24 MiB, 3.76 MiB inside T1 (`docs/purity.md`); 8 MiB is now a tier boundary, not an absolute ceiling (ADR-0001) | **PASS / T1** for store and assembled binary | RocksDB 8.32 MiB is T2, not a hard fail under the tier method (#26, #27); TLS and pack growth must stay inside the measured headroom |
| **Performance** | Query p95 T1 (BGP 1.4×, path 2.4×, graph ~1×); install load 6.7–7.0× is T2 (ADR-0001) | **PASS: query T1, load T2** | Load is 150–157 ms vs 22.3 ms P0; revisit if bulk ingest stops being an install-time cost (#27, ADR-0001) |
| **Store / maintenance** | Oxigraph 0.5.14 fork + redb 5.0.1; 1,584-line diff; Transform +135/−10; R6 adapter, R11 service | **PASS, maintenance T3 accepted by ADR-0001** | Fork tracks upstream with no public backend seam; tier-3 Oxilite+rusqlite is the known unblocker (#26, #27, ADR-0001) |
| **Transform** | One redb transaction; version, CAS, unique id, quads + PROV-O activity; 8/8 gates (#30) | **PASS** | Record uses RDF 1.2 triple terms against #7; SHACL was a stand-in; named-graph identity and durable whole-dataset as-of open (#30) |
| **Pack** | Digest-pinned manifest + payloads; offline, fail-closed; loader code, not parser | **PASS 6/6** (#29) | Refusal semantics, duplicate entry IRIs, media types and parser RSS are open (#29) |
| **Base-image-less microVM** | Static-pie Rust binary as sole PID 1; 1.25 MiB; 256 MiB/2 vCPU; ext4 virtio-blk survives restart; TLS 1.3 via in-guest `rustls`; serial only; boot ~734 ms (#16) | **PASS for the shape** | The app is not only a request server: PID 1 must mount `devtmpfs` and mount the volume (#16); kernel is a prebuilt Kata `vmlinux`, not reproducible from this repo (#16); transport tested was newline JSON-RPC, not Streamable HTTP (#16) |
| **Distribution** | One runtime artefact: the static-musl binary is the release asset; the OCI image (bare binary, `FROM scratch`) is built locally from it with the shipped `Containerfile`; registry publication is deferred to 1.0.0; bare binary and Firecracker/microVM targets; build-from-source; no npm-first (#17) | **PASS posture** | The image builds and smoke-tests from the released binary, but there is no registry-hosted image until 1.0.0; the microVM profile is not prototyped; container is the stated trust boundary (#17, #18) |
| **Auth** | Local `stdio` no MCP auth; remote Streamable HTTP OAuth 2.1 resource server with protected-resource metadata (DCR/CIMD where advertised) + static bearer fallback (#17) | **PASS posture** | Token validation, DCR/CIMD, WIF and agentic auth proxies are fog; mTLS is outside the MCP model (#5, #17) |
| **Install** | One command + env/volume; state outside install; build-validate-swap; previous snapshot; never in place; non-interactive/idempotent/machine-readable (#17) | **PASS posture** | Install-profile matrix and migration/upgrade prototype are open (§8); one tenant per installation (#17) |

### 6.3 Constraint verdicts, plainly

- The **Rust purity** constraint is satisfied by the chosen store, but not by the validated TLS path;
  the service must ship with an explicit purity record for TLS (default `ring` accepted at last tier
  until a pure-Rust provider is chosen) (#1, #16).
- The **size** constraint is satisfied with 3.14 MiB headroom in the store binary, and the assembled
  binary measures 4.24 MiB, 3.76 MiB inside T1 (`docs/purity.md`); TLS and later pack growth must
  stay inside that headroom (ADR-0001, #27).
- The **performance** constraint is satisfied for queries; install-time load is T2 and accepted by
  ADR-0001 (#27).
- The **microVM/base-image-less** constraint is satisfied in shape, with PID 1 kernel-facing duties
  and non-reproducible kernel provenance as named build costs (#16).
- **Auth** and **install profiles** are postures, not validated implementations; treat them as
  unblocked but unfinished (#17, §8).
- The **store** and **pack** constraints are validated; the **Transform** constraint is validated with
  two material caveats (RDF 1.1 vs 1.2, SHACL stand-in) that must close before the record shape is
  frozen (#30).

---

## 7. Non-goals

These are exclusions, not preferences to revisit in the build (#1, #2, #17, #25):

- No hosted SaaS and no multi-tenancy; one tenant per installation.
- No registry-hosted code; the public repo offers build-from-source.
- No npm-first distribution channel.
- No general assistant: no chat, domain judgement, uncited summarisation or arbitrary web crawl.
- No file, document, projection, rendering or editor service; those are client code.
- No write without an actor; no generic triple mutation or SPARQL Update for agents. Approval is an
  optional dated assertion, not a gate: the local profile has no identity to enforce one, so where
  an installation wants sign-off, the approver asserts `urn:tg:approves` and `explain` shows it
  (2026-12-23).
- No paywalled standards as a normative basis: ISO/IEC, CIS and equivalents are excluded on
  principle, even where realistic.
- No single fixed ontology and no tuning to one consumer's model; the BDD ontology is the reference
  use, not the schema.
- No building a consumer agent as a deliverable.
- No LLM-assisted ontology bootstrapping; a sister project fronts this service for that.
- No proprietary BDD/requirements tool dialects, copied implementation, schema or text.

A literal "no base image" is also not a hard goal; the useful reading is "no distro userland in the
production artefact" (#1, #10, #16).

---

## 8. Open build decisions

Every item is a build decision, not a settled requirement. The trigger column is the event that
forces it; none blocks §§1–3.

| # | Open decision | Source | Trigger to settle |
|---|---|---|---|
| 1 | **Assertion-identity encoding:** RDF 1.1 reification (stable, extra triples) vs RDF 1.2 triple terms (draft, compact, quad-API only) | #30 caveat; map fog; #7 vs #30 | Before implementing the Transform record or `trace`. Must support the trace query shape and, if SPARQL is exposed, not depend on the quoted-triple gap. |
| 2 | **SPARQL quoted-triple gap:** constant triple term returns zero rows in SPARQL object position on this build; resolve it or make `trace` bypass SPARQL | #30 | If `query` exposes SPARQL over provenance, or `trace` is built on SPARQL. |
| 3 | ~~**Service vocabulary IRIs/shapes**~~ **Decided (#32, ADR-0005):** `urn:tg:` unversioned; validity `urn:tg:validFrom`/`validTo` on the assertion statement; approval is its own `urn:tg:approves` assertion; extraction trust is a literal on the assertion, `"curated"`/`"machine-extracted"` | #6, #30 | Settled 2026-12-13 |
| 4 | ~~**Named-graph assertion identity and whole-dataset as-of**~~ **Decided (#34):** identity is the opaque assertion IRI with an immutable `dcterms:isPartOf` graph; a commit version is a dataset snapshot; the provenance graph is the durable history (fold by `headVersion`/time), with no separate log and indefinite retention. | #30 limits; #27 R6 limits | Settled 2026-12-14 |
| 5 | ~~**Full SHACL / quarantine semantics**~~ **Decided (#33):** SHACL 1.1 Core via the `shacl`/rudof crate with a documented fallback subset; per-graph validation; `fail`/`warn`/`quarantine` as §4.4; installation policy bounded per transform. | #18, #30 | Settled 2026-12-14 |
| 6 | ~~**Pack refusal semantics**~~ **Decided (#33):** a listed refusal is a loadable caveat reported by install and discover; an unused refusal, or one naming a pinned entry, refuses the install; duplicate entry IRIs and unknown media types fail closed. | #29 surprise; #6 | Settled 2026-12-14 |
| 7 | **Pack loader productionisation:** streaming two-pass to recover RSS; reject duplicate entry IRIs; supported media types; behaviour on unknown media type | #29 limits/surprise | When guest memory binds, or before a multi-document third-party pack ships. |
| 8 | **Fixture source format and projections:** the agent-native representation, which human projections (`.feature` or other industry formats) are generated, and the second skills schema | #19, #9, #14 | At fixture authoring, before the #9 gate. |
| 9 | **English→plan resolution:** `ask` must turn a question into a typed traversal plan; #14 supplied the plan | #14, #9 | Before `ask` is scored; belongs to the #19 fixture/resolver. |
| 10 | **T3 call behaviour and stale/retracted traces:** how the scripted client behaves beyond T3, and how `trace` marks a stale edge explicitly | #2, #8, #9, #14 | At the evaluation harness; stale-edge presentation is a `trace` implementation detail. |
| 11 | **LLM-host context caps and model behaviour:** #15 used a protocol SDK; Claude Code's 25k-token output cap and host behaviour are untested | #15, #5 | At the first real LLM-host integration. |
| 12 | **Ranking quality:** #15's synthetic store returned deterministic traversal order; validity/recency/specificity ranking was not exercised | #15 limit | On the #19 fixture, before claiming answer quality. |
| 13 | **Failure sentence:** what makes the service not worth shipping beyond an inconclusive result | #19, #9 | After #14/#15; before declaring shippable or inconclusive. |
| 14 | **Pure-Rust TLS provider and whether the guest terminates TLS:** `rustls`/`ring` is the last-tier fallback; a pure-Rust provider is preferred; the microVM spike terminated TLS in-guest | #1, #16, #17 | At packaging; if the build must remain pure Rust end-to-end. |
| 15 | **Size audit / tier-3 fallback:** Oxilite+rusqlite is 6.63 MiB + #16's 1.25 MiB = 7.88 MiB, leaving little headroom; audit before switching | #27, ADR-0001 | If the fork's maintenance surface is rejected or the assembled binary breaches T1. |
| 16 | **Install-profile matrix:** supported isolation levels (container / bare / microVM), storage backends (redb / memory / other), defaults, and how switching migrates or rolls back | #17 | Before release packaging; redb and container are the defaults. |
| 17 | **Migration/upgrade prototype:** build-to-temp, validate, swap; previous snapshot for rollback; schema/store version bump procedure | #17 | At the first schema or store-version bump. |
| 18 | **OAuth resource-server details:** token validation, DCR/CIMD where the IdP advertises it, static-bearer fallback, WIF and agentic-auth-proxy future-proofing | #17, #8 | At the first remote deployment with an IdP; WIF is future-proofing, not v1. |
| 19 | **Remote Streamable HTTP validation:** #16 tested newline JSON-RPC over TLS, #15 tested stdio; MCP Streamable HTTP framing/sessions/streaming are untested | #15, #16, #17 | Before remote transport ships. |
| 20 | ~~**Store façade exposing R6:**~~ **Decided (#34):** `as_of` plumbing uses the provenance fold (no history table); the store contract already exposes `commit_version` and `snapshot`. Implementation is #55/#56. | #27, #30 | Settled 2026-12-14 |
| 21 | **Base-image-less operations:** in-guest init/supervision beyond serving, upgrades, rollback, telemetry, incident response, and reproducible kernel provenance (the spike used a prebuilt Kata `vmlinux`) | #16, #17 | Before a production microVM target. |
| 22 | **Installation support and diagnostics:** telemetry, diagnostics and failure reports when the operator's data is invisible to the project | #17, map fog | At the first external install. |
| 23 | **Build sequencing and repository layout:** once the spec exists, the order of store, pack loader, tools, auth, packaging, evaluation | #1, map fog | Immediately after this spec; it is build planning, not a product decision. |
| 24 | **Testability escape clause:** which decisions are prototype-testable and which are preferences no test can settle (#12's rule otherwise stalls every HITL ticket) | #1, #12, map fog | At the next HITL ticket with no AFK test. |
| 25 | **Multiple MCP surfaces:** whether more than one MCP interface is a plausible product shape; deferred to fog | #25 | If a second consumer needs a different surface. |
| 26 | **Sister-project integration:** the agentic factory is mid-build; end-to-end use is out of the #19 gate until stable | #19 | When the factory is stable enough to run the two-direction trace. |
| 27 | **Extraction:** whether/how the service extracts assertions from supplied documents, and the input format | #18 says extraction is the untrusted path; #14 excludes it; no ticket specifies it | Before any installer supplies prose rather than curated statements. `UNRESOLVED`. |

---

## 9. Contradictions

These are not resolved here. Where a later correction or ADR supersedes an earlier line, that is
stated; otherwise the decision is left open.

1. **RDF 1.1 vs RDF 1.2 triple terms.** #7 selects RDF 1.1 as the only stable substrate. #30's
   Transform record encodes assertion identity as RDF 1.2 triple terms (`prov:generated <<s p o>>`)
   and calls the dependency a CR draft. The map records it as fog. **Open.** The record shape is not
   frozen; see §8 items 1–2.
2. **#7's store default vs ADR-0001's fork.** #7's original answer said Oxigraph "behind a trait of
   our own", assuming a seam; its own correction after #26 says no seam exists and replaceability
   means **forking**. ADR-0001 selects the Oxigraph 0.5.14 fork + redb. The correction and ADR agree;
   the map's "Oxigraph is the default unless #27 finds a cheaper C++-free path" is the stale line.
   **Resolved by #7's correction + ADR-0001; cite the ADR, not the map line.**
3. **0.50 MiB vs 3.91 MiB in-memory.** #26 measures in-memory Oxigraph at 0.50 MiB and compares it to
   RocksDB's 8.32 MiB. #27's P0 measures 3.91 MiB once N-Quads and SPARQL are actually linked.
   These are different builds, not the same measurement. **Open which figure a size claim uses**;
   the ADR uses 3.91 MiB. A spec or tier claim must name the build.
4. **8 MiB absolute budget vs 8/16/32 tiers.** #16 fixed an 8 MiB guest binary budget; #26 treats
   RocksDB's 8.32 MiB as over budget; the decision method and ADR-0001 restate 8 MiB as the T1 tier
   boundary, with T2 at 16 MiB and T3 at 32 MiB. **Open interpretation**: under the tier method 8.32
   is T2, not a hard fail; under #16's frozen criterion it fails. The spec must say which reading a
   size verdict uses.
5. **Call-budget authority.** #2 gives the lookup/multi-hop tier edges and says #9 finalises the
   tiers against #8's tool surface. #9 lists call count as a diagnostic and does not restate the tier
   edges; it does make a T3 failure on a gold path a gate. **Open**: #2's numbers are the only concrete
   edges, but #9 did not formally adopt them. Do not claim #9 finalised them.
6. **Service vocabulary size.** #28's decision inputs describe the service shipping its "own ~12–20
   terms" plus the frozen label table. #6 resolves to exactly three minted terms (approval, validity,
   extraction trust) and no more. **#6 supersedes**; the discrepancy is recorded so a build does not
   re-expand the vocabulary from #28.
7. **MicroVM protocol coverage.** #16's guest returned an MCP `initialize` result for protocol
   `2025-06-18` over newline JSON-RPC. #5/#8/#15 settle `2026-07-28` with mandatory
   `server/discover`. #16 is an explicit transport simplification, not a contradiction of the
   contract, but its PASS **does not validate** the current MCP transport or discover handshake.
   **Coverage gap**, see §8 item 19.
8. **Trust boundary per profile.** #18 says the container is the natural trust boundary; #17 repeats
   it; #16's microVM guest is also a boundary, with the host and network outside. **Open** which
   boundary the spec names when the microVM profile is selected: guest, container, or both per
   profile.
9. **Approval in the Transform record.** #8 requires approval to be a separate dated assertion; #30's
   Transform record has no approval field and its gates do not test approval. **Resolved
   2026-12-23:** that is the decision, not a gap — approval is an optional assertion `explain` can
   cite, and no write gate is built on it (§7).
10. **Containerised artefact vs static-musl binary.** #18 says the release artefact is a containerised
    MCP server and flags the collision with #16's static-musl microVM. #17 resolves it: one static-musl
    binary, shipped in an OCI image by default, with bare/microVM as targets. **Resolved by #17.**

---

## 10. Operating environment

Ticket #78, with ADR-0006. This section states the operating model for the first release; it does
not claim controls the code does not enforce.

### 10.1 Profiles

| Profile | Artefact | Transport | Tenancy |
|---|---|---|---|
| Bare | static-musl binary | stdio or loopback HTTP | one tenant per installation |
| OCI (default) | `FROM scratch` image of the same binary | stdio or loopback HTTP | one tenant per image/store |
| microVM (target) | kernel + the same binary | in-guest loopback, TLS when remote lands | one tenant per VM |

There is no multi-tenant hosting and no hosted SaaS. A store directory is the installation and
the tenant boundary.

### 10.2 Local coordination

A store has one **owner**: a per-store coordinator. `ontograph <store-dir>` is a stdio shim that
lazily starts or joins it. Start is serialised by `flock(<runtime-dir>/coordinator.lock)` followed
by a re-probe under the lock; the socket is bound and listening before the lock is released. The
socket and the lock live in a short, `0700` runtime directory keyed by the canonical store path
(runtime dir `0700`, lock `0600`); `sun_path` is 107 bytes and a failed bind is a failure, never a
silent fallback. The lock is keyed by the store **path**, not by the directory inode, and install
and rollback hold it for the whole operation — installs are serialised on it and the second reads
the first's store record — so a start that races a swap waits and then starts on the new snapshot
instead of on the directory being renamed to `.previous`. The daemon writes its socket path to a
transient `coordinator.runtime` in the store (removed on clean exit), so install and rollback find
the live owner even when they were started with a different runtime-directory environment than the
shim.

A version handshake runs on every connect. Daemon death and idle exit are real EOFs: the shim
exits non-zero with a diagnostic and never silently reconnects or replays an in-flight write. The
daemon never inherits the starter's stdio. Install and rollback stop the store's coordinator before
swapping the directory, so no session observes a swapped store through a stale handle. Access
control is filesystem permissions — store `0700`, socket `0600`, same uid — which separates
**users**, not **harnesses**; same-uid processes can connect, replace the socket or kill the daemon.
The coordinator caps concurrent connections and requests and bounds slow-client impact;
thread-per-connection alone is not store-concurrency safety. A connection shed at the connection
cap still receives the handshake and a typed JSON-RPC error (`-32001`), and the frame that trips a
connection's request cap gets the same typed error, so a cap is a limit a client can read, not a
death it has to diagnose.

### 10.3 Graph scope and attach

A **bounded graph** is the sharing unit. A **workspace** is a client-side attach set, never a
service concept: it may create its own graph, or live inside a larger shared graph, many-to-many.
Attach is read-only by default; writes target `urn:graph:default` unless the client names a graph.
The service sees graph names, not workspaces.

The attach set is **per call**: every read tool (`query`, `describe`, `trace`, `explain`) accepts
`graphs: [<graph IRI>, …]`. Omitting it means `urn:graph:default` only. A read is scoped to the
union of its attached graphs, results keep one citation per graph, and nothing ranks, joins or
dedupes across the attached graphs. An empty set and a service graph (`urn:graph:shapes`,
`urn:graph:quarantine`, `urn:graph:provenance`) are refused. `server/discover` reports the
mechanism (`graphs.scope: "per-call"` and the default), never a set. The `as_of` interaction is
#55; provenance scoping is #87.

Declaration checking (strict/lenient) stays installation-wide: a term declared in any installed
**data** graph is declared even when that graph is not attached — the attach set scopes data, not
the vocabulary. A declaration carried only by a service graph (shapes, quarantine, provenance)
does not count.

There is **no graph registry**: a graph exists iff it has quads. Attaching an unpopulated graph is
not an error and creates nothing (`no_results`), and a `transform` write naming `graph: <iri>`
creates the graph implicitly; there is no create verb. An attached graph that carries data but can
be cited neither by a pack binding nor by a current per-quad assertion refuses the whole request,
naming the graph, instead of answering from the graphs that remain. The default graph keeps its
established row-level uncited refusal.

Cross-graph relations are **explicit mapping claims**, not disagreements and not joins:
`skos:exactMatch` and `owl:sameAs` are ordinary asserted quads, usable only when already installed
in a pack snapshot (see `docs/reference/vocabulary.md`). The service never resolves them against
the network, never auto-joins, and never ranks across an attach set. Without an explicit mapping,
rows stay per-graph and each keeps its graph citation.

At fact level, an identical quad is one row **within one graph** (RDF set semantics) with all its
supporting citations; the same triple in a different graph is a different row. Contradictory
current assertions are returned together, each cited; that visible disagreement is the v1 marker.
`total_matches` counts returned rows. Dedupe never crosses a graph boundary. An explicit conflict
marker is deferred to the SHACL/retraction work (#33/#46), not an envelope change now.

### 10.4 Provenance scoping

All activity metadata lives in `urn:graph:provenance`; assertion records carry
`dcterms:isPartOf <data-graph>`. An attach-scoped read returns provenance only for statements whose
`dcterms:isPartOf` graph is attached: a node's explanation shows the activity, assertor and validity
of the attached graphs' assertions, never of an unattached graph's. A direct assertion IRI read
(`explain` by IRI) is a provenance read by identity and is not scoped; the provenance graph itself
cannot be attached (§10.3). Storing provenance in one graph is therefore **not** an access-control
boundary: provenance for a graph is not hidden from a same-uid caller who knows the assertion IRI.
#34 settled named-graph identity without a storage split; a per-graph provenance store remains a
rejected fallback, not an open option.

### 10.5 Trust boundary and remote

v1 is **local-only**: stdio with no MCP auth and HTTP bound to loopback with no TLS and no auth.
The listener validates `Content-Type: application/json`, rejects a present non-loopback `Origin`,
caps headers at 16 KiB and bodies at 1 MiB, and reads time out after 5 s; it still serves one
connection at a time. The same-uid filesystem boundary from §10.2 is not process isolation. A
non-loopback bind is refused today.

Remote is unclaimed. Before it can be claimed, TLS termination is chosen per profile — microVM
in-guest; container in-process or behind a local proxy — and the provider tier is recorded in
`docs/purity.md`; the HTTP listener gains bounded concurrency; and authentication moves off the
current seam (#52). Until then, a local
proxy in front of this release must not be documented as remote support.

### 10.6 Environmental assumptions

- **Clock.** The server's wall clock decides staleness and pagination-handle expiry. A client
  `at` on a transform is asserted provenance; it does not decide lapsed/current.
- **Filesystem.** redb commits with `Durability::Immediate`. The store directory and its
  `.previous`/`.installing-*`/`.rollback-*` siblings must be on one filesystem; the install swap
  is `rename`. Network filesystems are not a supported durability story. A store path that is a
  mount point cannot be installed over (rename over a mount point is `EBUSY`). A store path that
  is a symlink is refused by `install` and `rollback`: the start lock is keyed by the canonical
  path while the rename acts on the literal one, so the two identities would split during the
  swap. A symlinked parent directory is fine; `rollback` also refuses a `.previous` that is a
  symlink, since the rename would put that link at the store path.
- **Signals and EOF.** There are no signal handlers. SIGINT/SIGTERM terminate; stdio EOF exits 0;
  a coordinator's death fails the shim fast. There is no graceful drain guarantee.
- **Diagnostics.** Protocol bytes go to stdout and nothing else; diagnostics go to stderr.
- **Resources.** One server/coordinator per store; a second one fails on the redb lock. The
  coordinator caps concurrent connections (64) and requests per connection (10,000); a cap breach
  is a typed JSON-RPC error (`-32001`) and ends that connection. There is no built-in log rotation
  in v1.
- **Runtime directory.** The coordinator's socket, its pid file and the start lock live in
  `$ONTOGRAPH_RUNTIME_DIR` (else `$XDG_RUNTIME_DIR`, else `/tmp`), in a `0700` directory per uid and
  per store path. `install` and `rollback` take that lock too, so they need the directory writable,
  not only the shim. A path that is not a `0700` directory owned by the service uid — a symlink or
  a squatted path — fails closed, never redirects the socket. With the `/tmp` fallback another
  user can make a start fail, not take it over; set the variable explicitly when `/tmp` is not
  appropriate.
- **Harness conformance.** Newline-delimited JSON-RPC on stdio, one JSON object per line, no
  `initialize` handshake; `server/discover` is the first call. `tools/call` carries the §3.3
  envelope plus MCP's `content` and `structuredContent`. The HTTP transport is one self-contained
  `POST /mcp` with no session.

---

## Appendix — source map

| Topic | Primary sources |
|---|---|
| Destination, method, fog, non-goals | #1 |
| Jobs, invariant, call tiers | #2 |
| Lineage, RDF substrate | #3, #7, #20 |
| Ontology form, frozen/living/mint | #4, #6, #28 |
| MCP contract, discover, size discipline | #5, #8, #15 |
| Pack and loader | #6, #28, #29 |
| Assertions, validity, retraction, approval | #6, #8, #18, #24, #30 |
| Graph as artefact, projections | #1, #25 |
| Store, R6/R11, ADR | #26, #27, ADR-0001 |
| Transform write model | #30 |
| Distribution, auth, install | #17 |
| Evaluation, fixture, baseline, threshold | #9, #14, #19 |
| MicroVM and base-image-less | #10, #16 |
| Open decisions, contradictions | #1 (fog/surprises), #7, #26, #27, #30, #29 |
