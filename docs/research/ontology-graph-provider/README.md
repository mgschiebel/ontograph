# Research index — ontology graph provider

Read this page first. Every claim I put in a grilling question is traceable to one of these files; the "decision → evidence" table at the bottom says which.

Everything here is dated 12 December 2026. Links and publication dates are in each report.

## The reports

| File | Ticket | Lines | Answers | Read before deciding |
|---|---|---|---|---|
| [02-graphrag-landscape.md](02-graphrag-landscape.md) | #3 (closed) | 369 | What the named graph-RAG systems are; whether a real provider seam exists; documented failure modes and costs; ontology-first vs emergent graphs | **#7** lineage |
| [03-ontology-in-practice.md](03-ontology-in-practice.md) | #4 (closed) | 705 | OWL/RDFS/SHACL/SKOS/schema.org/property-graph schemas and what each buys; schema-constrained extraction; versioning; validation and trust; who retreated from ontology-first and why | **#6** ontology form, **#18** deploy-time authoring |
| [04-mcp-agent-consumption.md](04-mcp-agent-consumption.md) | #5 (closed) | 368 | MCP spec `2026-07-28`; transports; tools/resources/prompts; the authorization model; result-size hygiene; comparable graph servers; how clients choose tools | **#8** consumption contract, **#17** auth |
| [09-microvm-no-base-image.md](09-microvm-no-base-image.md) | #10 (closed) | 202 | What "no base image" can mean; TCP/TLS per shape; toolchain and storage; build/forensics costs; prior art | **#17** packaging |
| [16-microvm-spike.md](16-microvm-spike.md) | #16 (closed) | 214 | The AFK spike that validated #10: Firecracker boot, TLS 1.3, volume durability across restart; the failures before the pass | **#17** install story, spec |
| [17-distribution-install.md](17-distribution-install.md) | #17 (open) | 417 | How MCP servers are distributed and installed in practice; the registry; install failure modes; auth as shipped; versioning; stated non-goals | **#17**, **#8** transport |
| [19-ssdlc-corpus.md](19-ssdlc-corpus.md) | #19 (open) | 928 | What an SSDLC consumer reasons over; candidate corpora; machine-readability; licensing; prior art; what a defensible evaluation set is | **#19**, **#14**, **#9** |
| [23-ddd-bdd-ontology.md](23-ddd-bdd-ontology.md) | #23 (closed) | 1027 | Gherkin's normative artefacts and licences; requirements traceability formats; DDD constructs that survive modelling; open vocabularies for requirements and tests; the edges people need; what stays human | **#19** fixture, **#6** metamodel |
| [22-agentic-web-iri.md](22-agentic-web-iri.md) | #22 (closed) | 731 | What "agentic web" actually is; caller identity in MCP/A2A; IRI practice for entities; minting IRIs for third-party data; SSRF, squatting and poisoning; discovery documents | **#8** identity, **#18** IRI minting |
| [24a-stories-acceptance-criteria.md](24a-stories-acceptance-criteria.md) | #24 (closed) | 7 videos | Stories as conversation, acceptance criteria as examples; what-vs-how; machine-readable vs human agreement | **#19** fixture |
| [24b-bdd-executable-specs.md](24b-bdd-executable-specs.md) | #24 (closed) | 8 videos | BDD as concept not tool; the translation ladder; executable ≠ requirement-bearing; Gherkin's `Example` homonym | **#19**, **#6** |
| [24c-intent-based-development.md](24c-intent-based-development.md) | #24 (closed) | 1 video | Why specs must be executable for agents; prose spec as long prompt; four-layer test stack; keep the spec out of the agent's reach | **#8** read/write split, **#6** |
| [20-rdf-stack.md](20-rdf-stack.md) | #20 (closed) | 1038 | Spec status (RDF 1.1/1.2, SHACL 1.1/1.2, SPARQL 1.1/1.2); named graphs as the multi-schema mechanism; IRI and blank-node rules; Rust stores and their limits; where RDF loses | **#6** subset, **#7** substrate |
| [21-ontology-product-category.md](21-ontology-product-category.md) | #21 (closed) | 408 | Palantir, Fabric, Databricks, Snowflake, SAP: what their ontologies are and how they reach agents; open-source comparables and their missing layer; the checkable gap; vendor vocabulary mapped to data models | **#7** what we are not building |
| [26-storage-backend.md](26-storage-backend.md) | #26 (closed) | 748 | Whether Oxigraph's storage backend can be replaced without a fork; RocksDB's load-bearing use; artefact sizes; pure-Rust options (redb, fjall, Oxiland, Oxilite); the bespoke-store cost | **#27** backend |
| [28-vocabulary-sourcing.md](28-vocabulary-sourcing.md) | #28 (closed) | 798 | What vocabularies exist and under what licences; frozen versus living; runtime resolution mechanics and failures; OWL 2 import redirection; the pack/manifest shape; what agentic-web resources supply | **#6**, **#29** |
| [27-storage-backend-p1.md](27-storage-backend-p1.md) | #27 (P1, reopened) | 245 | P1 measurement of Oxiland 0.13.0 and Oxilite 0.10.0 against the #27 gates; kill -9 durability; the no-fork verdict (invalidated by the pure-Rust rule) | **#27** backend |
| [27-storage-backend-p1b-turso.md](27-storage-backend-p1b-turso.md) | #27 (P1b, open) | 198 | Oxilite on its Turso backend: compatibility, durability and R6 pass; pure Rust, size and property-path performance fail | **#27** backend |
| [29-pack-validation.md](29-pack-validation.md) | #29 (closed) | 401 | Pack model validated offline: pre-parse digest/size checks, tamper/missing-payload/unpinned-import refusal, and the finding that Oxigraph does not follow `owl:imports` | **#11** pack loader |

## The load-bearing findings

**02 — lineage.** No cross-language "ontology graph provider" interface exists; inside each Python framework the provider seam is real, but a Rust service cannot plug into it. Closest prior art is ontology-first RDF retrieval (TrustGraph/`ontorag`, Cognee OWL grounding, OG-RAG), not Microsoft GraphRAG (maintenance mode, buggy incremental update). Comparative quality evidence is weak: headline numbers are system-authored and LLM-judged.

**03 — ontology.** The cost ladder is steep: level 1 (typed vocabulary, SKOS-shaped) and level 2 (closed-world ingest shapes, SHACL) are where every system that could afford level 4 actually stopped. SHACL, not OWL, is the standard being extended for agents now. Authorship is a staffed role with three distinct people (domain owner, vocabulary maintainer, curators); LLMs may propose, humans accept.

**04 — MCP.** Spec `2026-07-28` removed sessions and the `initialize` handshake, added mandatory `server/discover`. No protocol result-size limit: bounding output is the server's job. mTLS is outside the auth model. 3–8 tools is the mature range; 42 is the sprawl case. No standard schema-discovery pattern exists.

**09 — microVM.** "No base image" taken literally is unsatisfiable; the useful reading is "no distro userland in the artifact". Static-musl Rust as sole Firecracker guest process is the cheap shape; a unikernel costs a Tier-3 target and a weaker filesystem for benefits this effort has not established.

**16 — spike.** PASS, with the failures preserved: three attempts failed before the fourth passed. PID 1 owes kernel-facing setup (`devtmpfs`), and `rustls` on musl needs a C cross-compiler.

**17 — distribution.** The official registry exists but is preview-grade and metadata-only. Install failures are environmental (NVM/GUI `npx` spawn, Windows shims, cache clears). No migration primitive: state must live outside the install directory. Multi-tenancy has no protocol primitive, and vendors advise against exposing a shared server to your customers.

**19 — corpus.** An SSDLC consumer reasons over **two layers**: the normative (standards) and the evidence (what a product actually did — policies, SBOMs, attestations, findings). Corpus that matters is the evidence layer; standards alone risk testing recall of public text. Licensing splits sharply: NIST/SLSA/ASVS/CWE committable, **ISO 27001/27002 and CIS not**. And: 25 questions is a smoke test, not a gate — a gate needs 60–100.

**23 — DDD/BDD.** Gherkin has no specification document: its normative definition is a 1.7 KB grammar file, a keyword JSON, a conformance corpus and a user guide, all MIT. There is no story and no requirement construct — the grammar is `Feature → Rule → Scenario`, and the scenario→code edge exists only at runtime in Cucumber Messages. The **edges** are standardised (OSLC RM/QM + EARL in RDF, Apache-2.0/CC BY), the **nodes** largely are not. The DDD paywall resolves: the 2015 DDD Reference is CC BY 4.0, so the pattern definitions are citable and committable. Aggregate is a transactional consistency boundary and does not map to an ontology construct; Bounded Context maps only as a naming convention and is contradicted by RDF's global IRIs. Most load-bearing of all: no interchange format carries link *staleness*, so a bare `A validates B` reports stale coverage as current.

**22 — agentic web and IRI.** "Agentic web" is marketing and policy language with one thin standards toehold (a W3C CG mission statement); the real substrate is MCP `2026-07-28`, A2A `1.0.0`, VC 2.0 Rec and DID 1.1 CR, with ANP and Solid as community documents. **Caller identity is OAuth `client_id`** — neither MCP nor A2A reads DIDs or WebIDs; the clearest statement of what an agent identifier should be is the IETF WIMSE AIMS draft, which is Informational. Entity identity is unchanged RDF practice (verbatim IRIs, no normalisation, owner-controlled namespaces, `sameAs` is not a merge tool). The new risk is server-side: SSRF via dereference, namespace squatting, and graph poisoning (2026: 269/270 trials across nine models). No MCP well-known URI exists; `agent-card.json` is A2A-only.

**24 — BDD in practice.** Across fifteen videos the set is unanimous that **BDD is not a tool category**; the sharpest statement is North's, that the plain-text feature-file direction was a mistake. That leaves #23's grammar facts intact and contradicts its *priority*: `.feature` is one serialisation, not the artefact. The chain is a **translation ladder** (wish → story → examples → scenarios → executable) that joins at the example, not a containment tree — and the acceptance criterion's concrete form is an example table on the back of a story card that gained a context column and became Given/When/Then. **Executable ≠ requirement-bearing**: a click-through scenario runs and validates nothing, so `validatesRequirement` must carry an assertor. Watch the homonym — Gherkin's `Example` means `Scenario`, while BDD's "example" is the criterion instance above it.

**20 — RDF substrate.** RDF 1.1 (2014 RECs) is the only stable substrate; RDF 1.2 is a CR draft and SPARQL 1.2 Query still a Working Draft. SHACL 1.1 is stable, all five SHACL 1.2 modules are drafts. Named graphs are the multi-schema mechanism but carry **no semantics by design** — isolation, schema binding and cross-graph validation are service code, not spec. IRIs are absolute, compared by string with no normalisation, permanent once minted; blank nodes must be Skolemised before agents see them. In Rust, **Oxigraph 0.5.14 is the only maintained general-purpose store** — self-declared unoptimised, single-writer, RocksDB/C++ backed; Rio is unmaintained; `rustdl` (OWL 2 DL) is young and cannot load imports. Where RDF loses is documented as engine scale and tooling, not the data model.

**21 — the product category.** Palantir's ontology is dataset-backed objects/links/actions, not RDF, with a proprietary JSON export and two MCP servers (builder vs consumer, SQL over object types, user-scoped OAuth). Fabric's ontologies are Fabric IQ items bound to OneLake, explicitly "not a query engine", with lossy RDF/OWL import (OWL restrictions dropped) and two MCP tools. Databricks/Snowflake/SAP sit closer to governed glossaries than knowledge graphs; SAP is the only RDF-at-rest incumbent, with no public MCP. The falsifiable gap: **no OSI-licensed single artefact serves a user-supplied RDFS/OWL/SHACL bundle over authenticated remote MCP with ontology-aware tools.**

**26 — storage backend.** Oxigraph 0.5.14 exposes no backend seam: `Storage` is private over a closed `StorageKind{RocksDb, Memory}`, so replaceability means **forking**. RocksDB's load-bearing use is narrow (12 ordered column families as index tables, snapshots, atomic write batches) but it costs **8.32 MiB** static-musl against #16's 8 MiB guest budget; in-memory measures 0.50 MiB in #26, and 3.91 MiB once N-Quads and SPARQL are actually linked (#27 P0). Two no-fork stores exist: **Oxiland 0.13.0** (Oxigraph 0.5.9 over Fjall write-through) and **Oxilite 0.10.0** (Oxigraph-compatible on SQLite, so C). redb/fjall is the cheapest fork; a bespoke store is weeks for a spike, months for production.

**28 — vocabulary sourcing.** The distinction that matters is frozen versus living. The frozen W3C family — RDFS, OWL, SKOS, SHACL, PROV-O, DCMI — is unchanged since 2009–2017 and can be embedded as a ~60-term label table; the living half (schema.org) must be pinned. PROV-O supplies actor and derivation but has **no approval or business validity** (`prov:invalidatedAtTime` is record lifetime), so the service mints exactly approval, validity and extraction trust. Runtime resolution is mostly unusable (schema.org ignores RDF negotiation and reuses ETags across releases; `purl.org/dc/terms/` ends at HTML; OBO redirects to GitHub as `text/plain`), while OWL 2 §3.4 explicitly sanctions redirecting an import IRI to `file:///…` without changing the document. That is the pack: an OCI-shaped manifest of digest, size, origin, licence and version plus verbatim payloads, first pin on trust-on-first-use.

**27 — storage.** P1 selected Oxilite on its SQLite backend (6.63 MiB; R6 native; load 3.3× P0), but the owner's pure-Rust rule invalidated that, and P1b shows the Turso backend fails too: `simsimd` C is mandatory in turso 0.8, the binary is 15.85 MiB, and property-path p95 is 318× P0. Compatibility, kill -9 and R6 all pass, so the failure is the constraint, not correctness. The pure-Rust path is now the Oxigraph fork + redb (P2), with the bespoke store as the control and the fallback.

**29 — pack validation.** All six checks pass: four payloads (two ontologies, SHACL shapes, schema.org 30.1), 17,534 quads, loaded inside `unshare -rn` with only `lo` down and the host resolver socket masked; an `LD_PRELOAD` shim logged zero socket/DNS calls. A one-byte tamper fails with the file and both SHA-256 values at `parse_calls=0`; a missing payload leaves the store empty; an unpinned import is refused by IRI. The material finding: **Oxigraph 0.5.14 does not follow `owl:imports`** — even a `file:///` rewrite is stored as a plain triple — so import redirection is service loader code (manifest → IRI map → verify → parse in topological order → one transaction). That is where pack logic lives, and it removes parse-time SSRF. RSS is ~1.0 KiB/quad vs P0's ~0.78 because parsed quads are held before commit; a streaming two-pass loader recovers it.

## Decision → evidence

| Open question | Evidence to read first |
|---|---|
| #19 Q1 harness scope | #13's answer; [19 §7.2](19-ssdlc-corpus.md) (who assembles the fixture) |
| #19 Q2 test corpus | [19 §0](19-ssdlc-corpus.md) (two layers), §2 (candidates), §4 (licensing), §7.1 (concrete fixture) |
| #19 Q3 scoring | [19 §0](19-ssdlc-corpus.md) (the sign-test arithmetic), §6 (what a defensible set looks like); [02 §7](02-graphrag-landscape.md) (why LLM-judged headline numbers are weak) |
| #19 Q4 failure sentence | nothing yet — solution-time fog, recorded on #19 |
| #17 install shape | [04 §8](04-mcp-agent-consumption.md), [17 §2–§6](17-distribution-install.md), [16](16-microvm-spike.md) |
| #7 lineage | [02 §7](02-graphrag-landscape.md) |
| #6 ontology form | [03 §6](03-ontology-in-practice.md), #18 once decided |
| #27 backend choice | [26 §4](26-storage-backend.md) (options; Oxiland/Oxilite), §6 (sizes), §7 (decision inputs); the P0 measurement on #27 |
| #29 pack load | [28 §7](28-vocabulary-sourcing.md) (pack format), §3 (resolution mechanics), §4 (security), and the #6 answer |
| #11 backend choice | [27 P1 report](27-storage-backend-p1.md), [P1b](27-storage-backend-p1b-turso.md); [26 §4](26-storage-backend.md) (rejected options) |
| #11 pack loader | [29](29-pack-validation.md), [28 §7](28-vocabulary-sourcing.md) |

## Where my earlier recommendations were wrong

- **"25 gold paths, half a day."** #19's research says 25 paired questions cannot resolve the effect #14 is looking for — five discordant wins is the minimum for p < 0.05. The gate needs 60–100 questions, or #14 must be declared inconclusive when the delta is small.
- **Fold structural corpora into the SSDLC corpus.** #19 argues standards-only ingestion mostly tests what the model already memorised, and that the evidence layer is what the consumer actually joins against.
- **"Feature → requirement → story → scenario" as the model.** #23 shows one link too long: Gherkin has `Feature → Rule → Scenario`, no story and no requirement construct, and the scenario→code edge exists only at runtime.
- **DDD/BDD as unquotable paywalled methodology.** The DDD Reference is CC BY 4.0, so the concepts are citable and committable; the open-standards rule bites on ISO/CIS, not on DDD's definitions.
