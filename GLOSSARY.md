# ontograph

An ontology MCP service through which agents query a traceable RDF graph. This glossary fixes the
vocabulary the decisions use. Terms enter it only when a ticket settles them.

## The product

**Service**:
The MCP server this repo specifies; it owns the graph and its tools.
_Avoid_: provider, database, knowledge base

**Graph**:
The RDF dataset the **service** owns; authoritative for the service, and an artefact in its own right.
_Avoid_: index, store, knowledge graph

**Bounded graph**:
A named RDF graph inside the store; the unit a client attaches and shares. It exists iff it has
quads — there is no graph registry — so an attached empty graph is `no_results` and a write creates
it.
_Avoid_: dataset, partition, namespace

**Attach set**:
The graphs one read is scoped to, named per call in `graphs`; omitted means `urn:graph:default`. A
**workspace** is a client-side attach set, never a service concept.
_Avoid_: workspace (as a service object), dataset, view

**MCP interface**:
The product boundary. Everything beyond it — files, projections, editors, renderers — is client code.
_Avoid_: API surface, protocol layer

**Client**:
Software that talks to the **service** over the **MCP interface** and owns whatever files or views it
produces.
_Avoid_: consumer, frontend

**Agent**:
A runtime caller of the **service** over MCP, identified by its OAuth `client_id`.
_Avoid_: app, bot

**Projection**:
A client-rendered document (PRD, ADR, spec, story file) derived from the **graph**.
_Avoid_: document, view, source of truth

**Deployment input**:
An **ontology**, shapes, **corpus** or **pack** supplied by an installer; nothing about them ships
with the service.
_Avoid_: config, seed data

**Corpus**:
The third-party statements a deployment ingests.
_Avoid_: dataset, content

**Extraction**:
Statements the **service** derives from supplied data rather than receiving curated; always marked as
such.
_Avoid_: enrichment, inference

**Trust boundary**:
The container or guest. Deployment inputs and **extraction** are inside it; the network is outside.
_Avoid_: perimeter, sandbox

## Ontology and vocabulary

**Ontology**:
The classes, properties and shapes that describe a domain, expressed in RDFS/OWL/SHACL and supplied
per installation.
_Avoid_: schema, model, metamodel

**Vocabulary**:
The term set — IRIs and labels — an **ontology** is written from.
_Avoid_: terminology, dictionary

**Schema graph**:
The bounded graph holding one **bounded context**'s classes and properties; agent-owned and mutable,
its validity-bounded assertions are the vocabulary a strict read is checked against (ADR-0009).
_Avoid_: ontology graph, tbox, schema store

**Bounded context graph**:
One ubiquitous language: a **schema graph** plus the data graphs aligned to it. The unit of
ontology, never the project, which is only a client-side **attach set** (ADR-0009).
_Avoid_: project, namespace, dataset

**Context map**:
A graph of explicit translation assertions between two **bounded contexts**; it trades meaning
across a boundary and never asserts identity (ADR-0009).
_Avoid_: merge, sameAs mapping, crosswalk

**Schema epoch**:
The interval between two mutations of one **schema graph**. An unpinned read sees the head epoch and
a pinned read resolves to one; no read carries a range, so no read mixes two vocabularies. The
**changes** operation is the only one that spans epochs, reporting each (ADR-0009).
_Avoid_: version, generation, revision

**Meta-shapes**:
Install-owned SHACL in `urn:graph:shapes` that validates a **schema graph**'s own terms, so an
agent's schema edit is checked on the same write path as its data (ADR-0009).
_Avoid_: schema validation, linting rules

**Frozen vocabulary**:
A **vocabulary** unchanged since 2009–2017 (RDFS, OWL, SKOS, SHACL, PROV-O, DCMI), safe to embed as a
label table.
_Avoid_: standard, core ontology

**Living vocabulary**:
A **vocabulary** that still changes (schema.org is the case in point); referenced only as a **pinned
reference**.
_Avoid_: external schema, remote ontology

**Pack**:
A manifest of **pinned references** plus byte-verbatim payloads, loaded offline; resolution is by OWL 2
§3.4 `file:///…` import redirection, not by fetching.
_Avoid_: bundle, package, directory of Turtle

**Pinned reference**:
A **pack** entry fixing digest, size, origin, licence and publisher version. The first pin is
trust-on-first-use; later pins are diffed against it.
_Avoid_: lockfile, snapshot

**Refusals list**:
The **pack** field naming entries the **service** must refuse, with the reason.
_Avoid_: blocklist, denylist

**Pack digest**:
The `sha256:<lowercase hex>` identity of a loaded **pack**, naming the snapshot an ingested graph was
loaded under.
_Avoid_: checksum, hash, version

**Graph binding**:
The metadata statement recording which **pack digest** an ingested graph was loaded under.
_Avoid_: association, mapping, source link

**Default graph**:
The RDF dataset's unnamed graph; the service names it `urn:graph:default` in **graph bindings** and
citations.
_Avoid_: main graph, base graph

## Assertions, time and trust

**Assertion**:
A stored RDF statement together with its graph, provenance and **validity interval**; the graph's unit
of content, identified by an **assertion IRI** and never deleted.
_Avoid_: fact, triple, claim

**Assertion IRI**:
The stable identity of an **assertion**, minted once as `urn:assertion:<ULID>` and independent of its
data; citations and `trace` name it.
_Avoid_: statement id, fact id

**Transform**:
A single write request carrying its assertions and retractions together with their provenance and
validity, applied as one commit and recorded in the graph.
_Avoid_: transaction, batch, mutation, patch

**Validity interval**:
The interval during which an **assertion** is claimed true, carried on the **assertion statement** as
`urn:tg:validFrom` / `urn:tg:validTo` (`xsd:dateTime`); distinct from record lifetime, which the
**modification annotation** carries. No `validTo` means open-ended.
_Avoid_: TTL, expiry, timestamp

**Approval**:
A dated **assertion** by an actor that something is accepted (`urn:tg:approves`, object = the
approved **assertion IRI**), never a field on a **Transform** record; distinct from a test passing,
and never a write gate: the local profile has no identity to enforce one (2026-12-23).
_Avoid_: sign-off flag, status approval

**Extraction trust**:
Whether an **assertion**'s content is `curated` or `machine-extracted`, carried as one
`urn:tg:extractionTrust` literal per assertion; with validity it carries uncertainty, and no
confidence score exists.
_Avoid_: confidence, score, quality

**Retraction**:
Ending an **assertion**'s validity by adding a retraction **modification annotation**; the assertion and
its data quad remain.
_Avoid_: deletion, mutation

**Modification annotation**:
A dated **Transform** activity that asserts, retracts or reverses an **assertion**; entries are
immutable, and the current state is the latest applicable entry at the read time.
_Avoid_: edit, patch, undo record

**Reverse**:
A **modification annotation** that re-asserts a retracted **assertion**; an addition, never a deletion.
_Avoid_: undo, revert

**Current**:
An **assertion** whose latest applicable **modification annotation** at the read time is an assert or
reverse, not a retraction.
_Avoid_: live, active

**Commit version**:
An immutable snapshot identifier; a read may pin one, so it cannot observe half a commit.
_Avoid_: revision, savepoint

**Provenance**:
Who asserted or derived an **assertion**, from what, and when (PROV-O shapes this).
_Avoid_: metadata, audit log

**Assertor**:
The actor responsible for an **assertion**; required on every edge that claims validation. In a
**pack citation** the assertor is the **pack** entity, standing for the digest-bound snapshot
rather than an agent.
_Avoid_: author, source

**Stale edge**:
An edge whose supporting **assertion** has lapsed or been retracted; reported as stale, never as
current.
_Avoid_: dead link, broken reference

**Pack citation**:
A graph-level **citation** for data loaded from a **pack**, derived from the **graph binding**
rather than a per-statement **assertion**: the assertor is the pack entity and the validity is
open. A current per-statement **assertion** takes precedence where one exists.
_Avoid_: bulk assertion, synthetic assertion

## Reference-use artefacts (BDD)

**Requirement**:
A statement of what the work must satisfy. Gherkin has no such construct, so it exists only as an
**assertion** with an **assertor**.
_Avoid_: acceptance criterion

**Story**:
A conversation placeholder for a user need; not a Gherkin construct.
_Avoid_: requirement, ticket

**Example**:
A concrete instance of acceptance on the back of a **story** — the point where the translation ladder
joins. Distinct from Gherkin's `Example`, which means **scenario**.
_Avoid_: test case, criterion

**Scenario**:
A Gherkin `Feature → Rule → Scenario` narrative that can be run.
_Avoid_: test, spec

**Test**:
Executable code that asserts. It validates a **requirement** only when an **assertor** says so;
running is not evidence of requirement-bearing.
_Avoid_: scenario, verification
