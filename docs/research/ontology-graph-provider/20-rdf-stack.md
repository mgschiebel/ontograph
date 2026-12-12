# The RDF implementation substrate: spec status, named graphs, IRIs, and Rust engines

Research report for GitHub issue #20 (`RDF stack as implementation substrate`).

Written 12 December 2026. Every source was read on that date. Spec versions are
quoted with the date W3C published them; crate versions are quoted with the date
crates.io last published them. Where a claim has no source, the text says so.

**Reading note.** This is the substrate report, not the ontology report.
[03-ontology-in-practice.md](03-ontology-in-practice.md) already argues what each
formalism buys and why practice stops at SHACL; [02-graphrag-landscape.md](02-graphrag-landscape.md)
already argues RDF versus property graph at the architecture level;
[04-mcp-agent-consumption.md](04-mcp-agent-consumption.md) already fixes the MCP
surface. None of that is re-argued here. This report answers one narrower
question: **if the service is built on the RDF family in Rust, exactly which
documents are stable, which are drafts, what does each one do, and what will the
implementation actually cost?**

---

## 0. The short version

1. **RDF 1.1 is the only stable data model.** It is a Recommendation from
   25 February 2014 and has not been revised. RDF 1.2 is a Candidate
   Recommendation **Draft** (16 November 2026), and its query language, SPARQL
   1.2, is still a **Working Draft** (11 December 2026). Build on 1.1; accept
   1.2 later.
2. **Turtle is the authoring format, N-Triples/N-Quads the wire format,
   JSON-LD the interop format, RDF/XML parse-only.** All are stable. RDF 1.2
   Turtle is still a Working Draft.
3. **RDFS and OWL are vocabularies to store and serve, not machinery to run.**
   They have been frozen since 2004/2012. A generic service must *accept* them;
   it does not have to *reason* over them. Nothing in the RDF family forces a
   reasoner into the critical path.
4. **SHACL is the only validation language with a Recommendation.** SHACL 1.1
   (20 July 2017) is stable. SHACL 1.2 is five Working Drafts published between
   16 November and 9 December 2026. Implement 1.1 Core; do not chase 1.2 yet.
5. **Named graphs are the multi-schema mechanism, but only as a container
   convention.** RDF deliberately assigns no semantics to a graph name: the
   spec says the name "is not required to denote the graph" and places "no
   formal restrictions" on it (RDF 1.1 §4). Tenant isolation, schema binding,
   and access control are the service's job.
6. **IRI policy is the real public API.** IRIs are absolute, compared by simple
   string comparison with no normalization, and "once minted, should never
   change its intended referent" (RDF 1.1 §1.6). Blank nodes are local and
   non-portable and must never reach an agent as identifiers.
7. **Rust has one maintained general-purpose SPARQL store: Oxigraph** (0.5.14, 9
   December 2026). It is honest about its own limit — "SPARQL query evaluation
   has not been optimized yet" — and it is single-writer. Sophia is a toolkit,
   not a store. Rio is officially unmaintained and has been folded into
   Oxigraph's crates. rudof supplies SHACL/ShEx validation and depends on the
   same `oxrdf` term model, so the two compose.
8. **RDF loses on engine scale, dataset semantics, and standards churn — not on
   the data model.** The best-documented failure is Wikidata's Blazegraph
   backend (10+ day load, 12.5 s mean query time), which was replaced by QLever
   in November 2026 while staying RDF. No public postmortem was found of a team
   abandoning RDF for a property graph at scale; most "RDF is slow" writing is
   vendor advocacy.

---

## 1. Spec status, December 2026

The table is the answer to "which are REC, which are drafts, which are
effectively dead". "Role" is what the document would do in this service; §2
turns that into implement/accept/defer.

| Document | Status on 12 Dec 2026 | Published | Role here |
|---|---|---|---|
| **RDF 1.1 Concepts and Abstract Syntax** | Recommendation | 25 Feb 2014 | the data model |
| RDF 1.1 Semantics | Recommendation | 25 Feb 2014 | model theory; not run at runtime |
| RDF 1.1 Turtle | Recommendation | 25 Feb 2014 | authoring syntax |
| RDF 1.1 TriG | Recommendation | 25 Feb 2014 | authoring datasets (named graphs) |
| RDF 1.1 N-Triples / N-Quads | Recommendation | 25 Feb 2014 | line-based wire/bulk syntax |
| RDF 1.1 XML Syntax | Recommendation | 25 Feb 2014 | legacy ingest only |
| JSON-LD 1.1 | Recommendation | 16 Jul 2020 | JSON interop for agents/tools |
| RDFa Core 1.1 (3rd ed.) | Recommendation | 17 Mar 2015 | HTML embedding; not used here |
| RDF Schema 1.1 | Recommendation | 25 Feb 2014 | vocabulary: classes, subClassOf, domain/range |
| OWL 2 (2nd ed.), incl. Profiles | Recommendation | 11 Dec 2012 | ontology vocabulary; no runtime reasoning |
| SKOS Reference | Recommendation | 18 Aug 2009 | labels, synonyms, informal hierarchy |
| SHACL | Recommendation | 20 Jul 2017 | ingest validation |
| SPARQL 1.1 Query / Update / Protocol / Federated Query / Service Description / Entailment Regimes / Results formats | Recommendation | 21 Mar 2013 | query, write, transport, results |
| SPARQL 1.1 Graph Store HTTP Protocol | **Working Draft** | 1 May 2012 | graph-level HTTP; never finished |
| RDF Dataset Canonicalization (RDFC-1.0) | Recommendation | 21 May 2024 | hashing/diffing/skolem stability |
| RDF 1.2 Concepts | **Candidate Recommendation Draft** | 16 Nov 2026 | future model; not stable |
| RDF 1.2 Semantics | **Candidate Recommendation Draft** | 10 Dec 2026 | future semantics; not stable |
| RDF 1.2 Turtle / Schema / XML Syntax | **Working Draft** | 11 Nov / 23 Nov / 10 Dec 2026 | future syntaxes |
| SPARQL 1.2 Query | **Working Draft** | 11 Dec 2026 | future query language |
| SPARQL 1.2 Update / Protocol / Federated Query / Results JSON / Graph Store Protocol | **Working Draft** | 25 Nov / 20 Nov / 23 Apr / 10 Dec / 19 Nov 2026 | future write/transport |
| SHACL 1.2 Core / Profiling | **Working Draft** | 4 Dec 2026 | future shapes |
| SHACL 1.2 SPARQL Features / Node Expressions / Inference Rules | **Working Draft** | 19 Nov / 16 Nov / 9 Dec 2026 | future shapes |
| RDF-star and SPARQL-star (CG final report) | Community Group Report, not a REC | 17 Dec 2021 | superseded in draft by RDF 1.2 triple terms |

Sources: each W3C TR page above, read 12 Dec 2026. The RDF 1.2 status line is
"W3C Candidate Recommendation Draft 16 November 2026"
(<https://www.w3.org/TR/rdf12-concepts/>); the SPARQL 1.2 Query status line is
"W3C Working Draft 11 December 2026" (<https://www.w3.org/TR/sparql12-query/>).
RDF-star's final Community Group Report is
<https://www.w3.org/2021/12/rdf-star.html>; the Working Group that turned it into
RDF 1.2 was chartered in August 2022
(<https://www.w3.org/2022/08/rdf-star-wg-charter/>).

### 1.1 The stable core

The RDF 1.1 family is twelve years old and unchanged. It defines:

- a triple of subject, predicate, object, where the subject is an IRI or blank
  node, the predicate is an IRI, and the object is an IRI, blank node or literal
  (RDF 1.1 Concepts §3);
- IRIs that are **absolute** in the abstract syntax and compared by **simple
  string comparison**, with "no normalization" on comparison (§3.2);
- literals with a datatype IRI or a language tag;
- blank nodes that are disjoint from IRIs and literals and have no internal
  structure (§3.5);
- **RDF datasets**: one default graph plus zero or more named graphs, each a
  pair of a graph name (IRI or blank node) and a graph (§4).

Turtle 1.1, TriG, N-Triples and N-Quads are all Recommendations on the same day.
Turtle is the human authoring syntax and supports relative IRIs resolved against
a base; TriG adds graph blocks so a whole dataset can be written in one file;
N-Triples/N-Quads are line-oriented and adequate for bulk load and wire
transfer. JSON-LD 1.1 became a Recommendation on 16 July 2020 and is the
pragmatic JSON surface for tools that will not emit Turtle.

### 1.2 RDF 1.2: a draft that changes the model

RDF 1.2 is the RDF-star work product, renamed and normalised. The changes that
matter to a substrate:

- **Triple terms and reifiers replace quoted triples.** A triple term is an
  RDF term that can appear as an object; `rdf:reifies` links a reifier to it.
  Triple terms are **transparent** — the terms inside denote the same resources
  as in an asserted triple — whereas RDF-star's quoted triples were
  **referentially opaque** (RDF 1.2 Concepts §1.5; RDF-star CG report §2.1 and
  §2.3). This is a semantic change, not a syntax rename; an implementation that
  shipped RDF-star quoting does not automatically satisfy RDF 1.2.
- **Directional language-tagged strings** (`rdf:dirLangString`, `LANGDIR`,
  `STRLANGDIR`).
- **A version announcement** in §1.10, so a document can declare which RDF
  version it uses.
- The dataset definition is unchanged, except that SPARQL 1.2 now also permits
  blank-node graph names (RDF 1.2 Concepts §4 note).

None of this is finished. RDF 1.2 Concepts and Semantics are Candidate
Recommendation Drafts (16 Nov and 10 Dec 2026), meaning features can still
change. RDF 1.2 Turtle and Schema are Working Drafts from November 2026, and
SPARQL 1.2 Query is a Working Draft from 11 December 2026. The gap is the
finding: **the data model is near-CR while the query language is still WD**, so
an implementation cannot be "RDF 1.2 conformant" end to end today.

### 1.3 RDFS, OWL 2, SKOS: frozen, and that is fine

RDFS 1.1 (25 Feb 2014) and OWL 2 (11 Dec 2012) are Recommendations that have not
been revised. There is no OWL 3, no RDFS 1.2, and no sign of one. The profiles
are fixed:

| Profile | What it permits | Reasoning cost (spec's own bound) |
|---|---|---|
| OWL 2 EL | existential/intersection, large class hierarchies; no negation, no cardinality | PTime-complete for subsumption/instance checking |
| OWL 2 QL | query rewriting onto relational data; DL-Lite core | conjunctive query answering in LOGSPACE (more precisely AC⁰) data complexity |
| OWL 2 RL | rule materialisation over triples; "RDFS on steroids" | PTime-complete |
| OWL 2 DL | full expressivity | N2EXPTIME-complete |

Source: OWL 2 Profiles (2nd ed.), 11 Dec 2012, §3 and Table 10
(<https://www.w3.org/TR/owl2-profiles/>). 03 §1.2 already explains why the
expressiveness is rarely worth the cost; what matters here is only that these
are **stable documents a parser can accept as data**, with no requirement to run
a reasoner. SKOS (18 Aug 2009) is in the same position and is the cheapest
useful vocabulary in the family.

### 1.4 SHACL: one Recommendation, five drafts

SHACL 1.1 is a Recommendation from 20 July 2017. It validates a data graph
against a shapes graph and returns a report (`sh:conforms` plus one
`sh:ValidationResult` per violation), with severity as data
(<https://www.w3.org/TR/shacl/>). The SHACL 1.2 suite is being written now:

- Core, Working Draft 4 Dec 2026;
- Profiling, Working Draft 4 Dec 2026;
- SPARQL-Related Features, Working Draft 19 Nov 2026;
- Node Expressions, Working Draft 16 Nov 2026;
- Inference Rules, Working Draft 9 Dec 2026.

03 §1.3 already describes what 1.2 adds (including `sh:agentInstruction`). The
substrate point is simpler: **nothing in SHACL 1.2 is stable**, and the 1.1
Recommendation is still what implementations target. A service that ships 1.1
Core is current, not behind.

### 1.5 SPARQL: stable 1.1, draft 1.2, and one anomaly

The SPARQL 1.1 family is dated 21 March 2013: Query, Update, Protocol, Federated
Query, Service Description, Entailment Regimes, and the XML/JSON/CSV/TSV result
formats are Recommendations. Two facts are easy to miss:

- **SPARQL 1.1 graph names must be IRIs**, although RDF 1.1 allows a blank node
  as a graph name; RDF 1.1 Concepts §4 explicitly warns that this "can cause
  interoperability problems" and suggests skolemising the graph name.
- **The Graph Store HTTP Protocol never became a Recommendation.** Its TR page
  is "W3C Working Draft 1 May 2012"
  (<https://www.w3.org/TR/sparql11-http-rdf-update/>), even though the SPARQL
  1.1 Overview lists it among the "eleven SPARQL 1.1 Recommendations"
  (<https://www.w3.org/TR/sparql11-overview/>, 21 Mar 2013). A 1.2 revision is
  now a Working Draft (19 Nov 2026), so the document is late rather than dead.

SPARQL 1.2 is entirely draft: Query (11 Dec 2026), Update (25 Nov 2026),
Protocol (20 Nov 2026), Federated Query (23 Apr 2026), Results JSON (10 Dec
2026), Graph Store Protocol (19 Nov 2026). The Query draft lists its own changes
in Appendix A — triple terms, `TRIPLE`/`isTRIPLE`/`SUBJECT`/`PREDICATE`/`OBJECT`,
literal base direction, a `VERSION` declaration, and a formal `EXISTS`
definition (<https://www.w3.org/TR/sparql12-query/>, Appendix A). These are
model-level changes; a 1.1 engine cannot implement them by adding a parser.

### 1.6 What is effectively dead

- **RDFa** (REC 17 Mar 2015) is stable but irrelevant to a graph service; it is
  an HTML annotation syntax.
- **RDF/XML** is a Recommendation that still must be *parsed* because corpora
  contain it, but it is not an authoring target.
- **RDF-star** was a Community Group Report (Dec 2021), never a Recommendation,
  and has been superseded in draft by RDF 1.2.
- **OWL 2 and RDFS are frozen**, which is not death: they are complete.
- **The 1.1 Graph Store Protocol** is the one genuinely unfinished Recommendation-track
  document in the family.

---

## 2. What each spec is for in a service

### 2.1 The jobs, separated

| Job | Spec | What the service does with it |
|---|---|---|
| Data model | RDF 1.1 Concepts | internal representation: terms, triples, quads |
| Authoring | Turtle / TriG | parse what installers write; serialise for export |
| Wire/bulk | N-Triples / N-Quads | streaming ingest/export; diffable text |
| JSON interop | JSON-LD 1.1 | parse JSON-shaped schemas/corpora; optional serialise |
| Vocabulary | RDFS 1.1 | store and serve class/property hierarchy; expand with property paths |
| Ontology | OWL 2 | store and serve as data; no entailment |
| Labels | SKOS | names, synonyms, definitions; query by label |
| Validation | SHACL 1.1 | check a data graph against a shapes graph at ingest |
| Query | SPARQL 1.1 Query | the engine's query language (internal, scoped) |
| Write | SPARQL 1.1 Update | graph management and data writes |
| Transport | SPARQL 1.1 Protocol | only if a SPARQL endpoint is exposed |
| Identity stability | RDFC-1.0 | canonicalise for hashing, diffing, signing |

### 2.2 Implement, accept, defer

| Capability | Decision for a generic service | Why |
|---|---|---|
| RDF 1.1 abstract syntax | **implement** | it is the storage model |
| Turtle + TriG parsing | **implement** | installers author in Turtle; datasets need TriG |
| N-Triples/N-Quads | **implement** | bulk load and deterministic export |
| RDF/XML | **accept (parse only)** | legacy corpora; no authoring |
| JSON-LD 1.1 | **accept** (parse; serialise optional) | agent/tool interop; 16 Jul 2020 REC |
| RDFS/OWL/SKOS triples | **accept as data; no reasoning** | cheap, and 03 §6.1 shows entailment is rarely load-bearing |
| SHACL 1.1 Core | **implement via library** | the one validation language with a REC |
| SHACL-SPARQL constraints | **defer** | code execution inside validation; larger attack surface |
| SHACL 1.2 | **defer** | all modules are Working Drafts in Nov–Dec 2026 |
| SPARQL 1.1 Query | **implement (subset), internal** | needed for retrieval and graph traversal |
| SPARQL 1.1 Update | **implement (subset)** | graph creation, load, replace, drop |
| SPARQL 1.1 Protocol | **only if exposing an endpoint** | agents should use tools, not raw SPARQL (04) |
| SPARQL federation (`SERVICE`) | **defer / disable** | SSRF and unbounded latency; no product need |
| Entailment regimes | **defer** | requires a reasoner; property paths cover hierarchy walks |
| RDF 1.2 / SPARQL 1.2 | **defer, accept later** | drafts; model still changing |
| RDFC-1.0 | **implement via crate** | needed the moment blank nodes or diffs cross a boundary |
| RDFa | **ignore** | not a graph API format |

### 2.3 The non-obvious calls

**RDFS/OWL as data, not as an engine.** A service can store
`ex:Cardiologist rdfs:subClassOf ex:Doctor` and answer "find all doctors" by
expanding the class path with a property path (`rdfs:subClassOf*`) instead of
materialising entailments. That is exactly what Wikidata's query service does —
it runs no reasoner, and users write `wdt:P279*` themselves (03 §5.1). The
substrate cost of "accept but do not reason" is zero; the cost of a reasoner is
a second engine with its own semantics. Rust now has one (rustdl, §5.6), but it
is young and it does not load imports, so the decision not to reason remains the
cheap default rather than a forced one.

**SPARQL internal, not public.** The engine needs SPARQL to implement retrieval.
The agent does not need to send it: 04 §4–§6 already establishes that graph
servers bound output and that raw query languages are a poor tool surface. A
public endpoint adds unbounded query cost, cross-graph enumeration, and
federation SSRF; all three are service-level problems the spec does not solve.

**SHACL validates one graph, not a dataset.** This is not a footnote. The SHACL
Recommendation is "for validating a single RDF graph", which "makes SHACL
inadequate for validating data across (named) graphs in an RDF dataset"
(arXiv:2505.09198, *From RDF Graph Validation to RDF Dataset Validation with
SHACL-DS*, 2025, abstract). If schemas, shapes and data live in separate named
graphs, the service must assemble the graph to validate (union or merge) or
adopt the non-standard SHACL-DS vocabulary. That is a design decision, not a
library setting.

### 2.4 The smallest conformant surface

For the reference use (features, requirements, stories, Gherkin, tests), the
minimum that is still standards-based is:

- RDF 1.1 terms and quads;
- Turtle/TriG in, N-Quads out (plus JSON-LD as a convenience);
- SPARQL 1.1 `SELECT`/`ASK`/`CONSTRUCT` with property paths and aggregates;
- SPARQL 1.1 Update limited to `INSERT DATA`, `DELETE DATA`, `DELETE/INSERT
  WHERE`, `CREATE`, `DROP`, `COPY`, `CLEAR`;
- SHACL 1.1 Core (`sh:targetClass`, `sh:targetNode`, `sh:property`,
  `sh:datatype`, `sh:class`, `sh:nodeKind`, `sh:minCount`, `sh:maxCount`,
  `sh:pattern`, `sh:in`, `sh:closed`, `sh:severity`);
- RDFC-1.0 for stable hashing of blank-node-bearing graphs.

Everything else is an extension, not a requirement.

---

## 3. Named graphs and datasets: the multi-schema mechanism

### 3.1 What the specs actually say

RDF 1.1 defines a dataset as exactly one default graph and zero or more named
graphs; each named graph is a pair of a graph name and a graph; graph names are
unique within the dataset. Then comes the sentence that decides the architecture:

> "Despite the use of the word 'name' in 'named graph', the graph name is not
> required to denote the graph. It is merely syntactically paired with the
> graph. RDF does not place any formal restrictions on what resource the graph
> name may denote, nor on the relationship between that resource and the graph."
> — RDF 1.1 Concepts §4 (25 Feb 2014)

The same section notes that blank nodes may be shared between graphs in a
dataset, and that some implementations do not track empty named graphs.

Because the core model assigns no meaning, the W3C published a separate Working
Group Note listing *several incompatible dataset semantics* — default graph as
union or merge, graph name denotes the graph, each graph as its own context —
and states plainly that "the RDF semantics does not itself specify a meaning for
these pairs" (RDF 1.1: On Semantics of RDF Datasets, W3C WG Note, 25 Feb 2014,
§2.1–§3, <https://www.w3.org/TR/rdf11-datasets/>). RDF 1.2 keeps the same
definition and the same silence.

**Consequence:** a named graph is a container. It is not a schema, a permission
boundary, a version, or a transaction. The service chooses one dataset semantics
and documents it; portability between stores depends on that choice.

### 3.2 How SPARQL uses datasets

SPARQL 1.1 is where datasets become operational:

- A query can select graphs with `FROM` (default graph = merge of the named
  graphs) and `FROM NAMED` (named graphs available to `GRAPH`), or the protocol
  can carry `default-graph-uri` and `named-graph-uri` parameters; the protocol
  description overrides the query's own `FROM` clauses
  (SPARQL 1.1 Query §13.2; Protocol §2.1.3–§2.1.4, 21 Mar 2013).
- `GRAPH <iri> { ... }` restricts a pattern to one graph; `GRAPH ?g` enumerates
  graph names.
- SPARQL 1.1 Update adds graph management: `CREATE`, `DROP`, `COPY`, `MOVE`,
  `ADD`, `CLEAR`, plus `LOAD` and `INSERT DATA` (Update §3.1, 21 Mar 2013). An
  insert into a non-existent graph SHOULD create it; `INSERT DATA { GRAPH
  <g> {} }` does **not** create an empty graph, so a registry that needs an empty
  graph must use `CREATE`.

This is enough to implement "supports multiple schemas" without inventing a
query language:

- schema A lives in graph `…/schema/a/1`;
- schema B lives in graph `…/schema/b/1`;
- shapes for A live in `…/shapes/a/1`;
- each data batch lives in `…/data/a/2026-12-12`;
- a metadata graph records which schema version a data graph was validated
  against.

A request for tenant T is served with a dataset scoped to T's graphs; the
service, not RDF, enforces the scope.

### 3.3 What named graphs buy

| Need | Named graphs give | What is still missing |
|---|---|---|
| Multiple schemas side by side | one graph per schema/version | no binding from data graph to schema graph |
| Per-tenant separation | one graph per tenant | no ACL in SPARQL; scope must be enforced by rewriting or per-request datasets |
| Versioning | immutable graph per version + metadata graph | no standard "current version" pointer; service must keep it |
| Provenance | one graph per source/batch | no standard PROV mapping; vocabulary is separate |
| Re-validation | keep the exact shapes graph used | no record of which graph was validated against what, unless you write it |
| Rollback | drop/replace a graph | no transactions across requests (§6.3) |

The important negative: **`GRAPH ?g` is a disclosure primitive.** If an agent can
send arbitrary SPARQL, it can enumerate every graph in the store. Dataset
scoping at the protocol level is therefore not optional; it is the isolation
mechanism. 04 already requires an authenticated, bounded tool surface; this is
the substrate reason for it.

### 3.4 Validation across graphs is not standard

SHACL 1.1 validates one data graph. A shapes graph can reference other graphs
only through SPARQL-based constraints, and even then the dataset under
validation is whatever the processor was given. The 2025 SHACL-DS paper states
the problem and proposes a vocabulary on top of SHACL:

> "SHACL is the W3C Recommendation for validating a single RDF graph. This makes
> SHACL inadequate for validating data across (named) graphs in an RDF dataset."
> — arXiv:2505.09198, 2025, abstract

So the multi-schema layout in §3.2 has a validation seam: either the service
materialises a union graph for validation (losing graph provenance during the
check), or it implements SHACL-DS (non-standard), or it validates each graph
separately with shapes that only reference that graph. The third is the only
option that is both standard and cheap; it constrains shape design.

### 3.5 A concrete layout

```
https://<host>/graph/{tenant}/schema/{name}/{version}
https://<host>/graph/{tenant}/shapes/{name}/{version}
https://<host>/graph/{tenant}/data/{source}/{batch}
https://<host>/graph/{tenant}/meta
```

Rules that follow from the specs:

- Use IRIs, never blank nodes, as graph names (RDF 1.1 §4 warns about blank-node
  graph names; SPARQL 1.1 forbids them).
- Keep the default graph empty or reserve it for a documented union view.
  Otherwise `FROM`-less queries silently see whatever is in it.
- Create empty graphs explicitly with `CREATE`; do not rely on empty-graph
  tracking.
- Put the schema version in the graph IRI, not in the term IRIs (§4).
- Record `(data graph, shapes graph, schema graph, validated-at)` in the meta
  graph; nothing in RDF does this for you.

### 3.6 Implementation notes

Oxigraph stores quads, so named graphs are native: `Store::insert_named_graph`,
`Store::named_graphs`, and `GraphName` on every quad
(<https://docs.rs/oxigraph/0.5.14/oxigraph/store/struct.Store.html>, accessed
12 Dec 2026). The limits are the store's, not RDF's:

- only one read-write `Store` may exist at a time; extra readers must use
  `open_read_only` (§5.2);
- transactions are repeatable-read and atomic, but "keep the complete set of
  changes into memory", so they are not a bulk-load mechanism;
- the default graph is a real graph, not a union; a `FROM`-less query sees only
  it.

---

## 4. IRI policy

### 4.1 What the specs fix

- **Absolute in the abstract syntax.** "IRIs in the RDF abstract syntax MUST be
  absolute, and MAY contain a fragment identifier" (RDF 1.1 §3.2).
- **Equality is simple string comparison.** "Two IRIs are equal if and only if
  they are equivalent under Simple String Comparison ... Further normalization
  MUST NOT be performed when comparing IRIs for equality" (RDF 1.1 §3.2). So
  `http://example.com/a` and `http://example.com/a/` are different terms, and
  two spellings that normalise to the same thing are still different until you
  mint them identically.
- **Mint normalised.** The same section lists what to avoid: uppercase scheme
  and host, unnecessary percent-encoding, explicit default ports, empty paths,
  `/./` and `/../`, lowercase hex in percent triplets, Punycode-encoded IDNs,
  and anything not in Unicode NFC.
- **Relative IRIs are a syntax convenience only.** They "must be resolved
  against a base IRI to make them absolute", and a graph is "well-defined only
  if a base IRI can be established" (RDF 1.1 §3.2). Turtle's `@base` is how the
  author supplies it.
- **Persistence is a norm, not a mechanism.** "An IRI, once minted, should never
  change its intended referent" (RDF 1.1 §1.6, pointing at Web Architecture's
  URI persistence). Nothing enforces it.
- **Blank node identifiers are local.** They are "always locally scoped to the
  file or RDF store" and "not persistent or portable identifiers" (RDF 1.2
  Concepts §3.5). SPARQL is equally blunt: blank node labels in results are
  "scoped to a result set", and "an application writer should not expect blank
  node labels in a query to refer to a particular blank node in the data"
  (SPARQL 1.1 Query §2.4).

### 4.2 Minting rules

These follow from the above plus ordinary namespace hygiene; where a rule is
engineering judgement rather than a spec requirement, it says so.

1. **Mint only under a namespace you control.** For a self-hosted service that
   is the installer's domain or a documented service namespace; never
   `rdf:`, `rdfs:`, `owl:`, `xsd:`, `skos:`, `sh:`, `schema.org`, or a tenant's
   namespace. (Judgement: the specs do not police namespaces, but minting in
   someone else's is a squatting risk and a collision risk.)
2. **One namespace for vocabulary, one for instances.** Vocabulary terms are
   public API and must be stable; instance IRIs are data and may be opaque.
3. **Never encode mutable facts in an IRI.** Status, version, owner, or "current"
   in the path turns every change into a new identifier and breaks the
   persistence norm. Put version in the *graph* IRI (§3.5).
4. **Prefer opaque identifiers for entities, readable slugs for vocabulary.**
   Slugs invite renames; renames break consumers. A UUID or a ULID in the path
   is ugly and correct.
5. **No personal data in IRIs.** IRIs are forever and are copied into logs,
   caches, and third-party graphs. Use an internal key.
6. **Mint in NFC, lowercase scheme/host, no default port, no `/./`.** This is
   the RDF 1.1 §3.2 list, applied at mint time rather than comparison time.
7. **Resolve relative IRIs at the parse boundary with an explicit base.** Reject
   a document whose relative IRIs have no base rather than guessing the file
   path.
8. **Never re-mint a tenant's IRIs.** The service stores them verbatim; it may
   map them internally but must not rewrite them on export. IRI equality has no
   normalization, so a rewrite is a data change.

### 4.3 Resolution policy

There are two standard patterns, both described in *Cool URIs for the Semantic
Web* (W3C Interest Group Note, 3 Dec 2008):

- **303 URIs**: `https://host/id/Widget` returns `303 See Other` with
  `Location: https://host/doc/Widget` and content negotiation for HTML/RDF.
- **Hash URIs**: `https://host/onto#Widget` returns the whole ontology document;
  the fragment identifies the term.

Hash URIs are cheap and require no redirect logic, but every term shares one
document and one cache entry. 303 URIs are the better fit for vocabulary that
will grow. For instance IRIs that are never meant to be fetched, resolution is
optional; for vocabulary IRIs it is expected. *Cool URIs* also records that the
303 pattern is based on the TAG's `httpRange-14` resolution
(<https://www.w3.org/TR/cooluris/>, §1 and §4.2).

### 4.4 Blank nodes

- **Internal only.** They are useful for parsing and for anonymous structure;
  they are not identifiers.
- **Skolemise at the boundary.** RDF 1.2 Appendix B says a system that must
  replace blank nodes SHOULD mint a globally unique Skolem IRI, and if the IRI
  must be recognisable outside the system it SHOULD use the registered
  `/.well-known/genid/` path (RFC 8615): for example
  `https://example.com/.well-known/genid/d26a2d0e...`
  (RDF 1.2 Concepts, Appendix B).
- **Canonicalise for comparison.** RDFC-1.0 (Recommendation, 21 May 2024) is the
  standard algorithm for hashing/diffing/signing graphs with blank nodes. Without
  it, two isomorphic graphs have different bytes.
- **Never return `_:b0` to an agent.** The label is scoped to the result set and
  means nothing on the next call (SPARQL 1.1 §2.4). Return a Skolem IRI or an
  opaque service-local handle.

### 4.5 Policy summary

| Question | Answer |
|---|---|
| What may the service mint? | IRIs under its own HTTPS namespace: graph IRIs, tenant IDs, vocabulary terms it owns, Skolem IRIs |
| What may it not mint? | IRIs in a tenant's, a standard's, or another vendor's namespace; IRIs containing PII; IRIs encoding mutable state |
| How are IRIs compared? | exactly, by simple string comparison; no normalisation at compare time |
| How are they normalised? | at mint time (NFC, lowercase scheme/host, no default port, no dot segments) |
| What about relative IRIs? | resolved at parse against an explicit base; rejected if no base |
| What about blank nodes? | internal; Skolemised at the boundary; canonicalised with RDFC-1.0 for hashing/diff |
| How do terms resolve? | 303 for growing vocabulary; hash for small stable vocabularies; instance IRIs need not resolve |

---

## 5. Rust implementations

### 5.1 The field, December 2026

| Crate / project | Version, last publish | Role | State |
|---|---|---|---|
| **Oxigraph** | 0.5.14, 2026-12-09 | SPARQL store + toolkit; RocksDB or in-memory | maintained; pre-1.0; single-writer |
| `oxrdf`, `oxrdfio`, `oxttl`, `oxrdfxml`, `oxjsonld`, `spargebra`, `spareval`, `sparesults`, `sparopt`, `oxsdatatypes` | 0.2–0.4, 2026-12-09 | the Oxigraph components, usable standalone | maintained |
| **Sophia** | 0.10.0, 2026-05-19 | RDF 1.2 API, parsers, in-memory graph, partial SPARQL 1.2 | maintained; not a store |
| **Rio** (`rio_api`, `rio_turtle`, `rio_xml`) | 0.8.6, 2026-04-11 | parsers/serialisers | **unmaintained** (crate description points at `oxrdfio`) |
| **rudof** / `rudof_lib` / `shacl` | 0.3.48, 2026-12-12 | SHACL/ShEx/PG-Schema validation, SPARQL, MCP server | maintained; active; some releases withdrawn |
| **Nemo** | 0.10.1, 2026-08-01 | in-memory Datalog rule engine over RDF-shaped data | research-grade; README says "unstable" |
| **rustdl** (`owl-dl-reasoner`, `owl-dl-*`) | 0.5.0, 2026-12-10 | OWL 2 DL (SROIQ) reasoner | new (first crate Jun 2026); sound, not provably complete beyond EL/Horn |
| **horned-owl** | 7.0.0, 2026-12-08 | OWL 2 parsing and data model (OFN/OWX/RDF-XML/Manchester) | maintained since 2018 |
| **whelk-el** | 0.1.1, 2026-10-11 | OWL 2 EL reasoner | new, narrow, portable |
| **Kolibrie** | no crates.io release; paper 2026 | SPARQL engine + stream reasoning + rules | research; self-reported benchmarks |
| `rdf-types`, `json-ld` | 1.0.0 (2026-07-07), 0.23.0 (2026-11-17) | data structures and JSON-LD | maintained |
| `rdf-canon` | 0.15.3, 2025-06-25 | RDFC-1.0 canonicalisation | maintained; Oxigraph now also ships `oxrdfcanon` |

Versions and dates from crates.io API and GitHub releases, read 12 Dec 2026.
Download counts (not a quality measure, but a bus-factor signal): `oxrdf` 2.47M,
`oxttl` 2.17M, `oxigraph` 1.14M, `sophia_api` 685k, `rdf-types` 911k, `shacl`
85k, `rudof_lib` 42k.

### 5.2 Oxigraph: the only maintained general-purpose store

**What it is.** A SPARQL database library plus a CLI/server, built on RocksDB
for persistence and usable in-memory. It implements "SPARQL Query, SPARQL
Update, and SPARQL Federated Query", Turtle/TriG/N-Triples/N-Quads/RDF-XML/JSON-LD,
the SPARQL result formats, and RDF Dataset Canonicalization (README, accessed
12 Dec 2026; <https://github.com/oxigraph/oxigraph>). RDF 1.2 and SPARQL 1.2 are
"available behind the `rdf-12` feature" (crate docs, 0.5.14).

**The honest limits, in its own words:**

- "Oxigraph is in heavy development and SPARQL query evaluation has not been
  optimized yet." (README)
- "Only one read-write Store can exist at the same time." Extra readers must
  open read-only, and "opening as read-only while having an other process
  writing the database is undefined behavior." (Store docs, 0.5.14)
- Transactions are repeatable-read and atomic, but "the transaction keeps the
  complete set of changes into memory, do not use them to load tens of millions
  of triples." (Store docs)
- `Store::query` was deprecated in 0.5.0 in favour of `SparqlEvaluator`; the API
  is still moving.
- The default feature set pulls `rocksdb` and `oxrocksdb-sys`, i.e. a C++
  dependency. For a static-musl microVM (the #16 shape), that is a build and
  size cost; the alternative is `--no-default-features`, which means in-memory
  only and the service must persist dumps itself. This is a real constraint, not
  a theoretical one.

**What it is good for.** Embedding in a single-process Rust service; local
installs; a bounded corpus; tests; WASM (the JS package); and anywhere the
alternative is "write a quad store". Its conformance claim is deliberately
hedged — "Most implementations are nearly fully conformant with the latest
recommendations (1.1 for RDF, SPARQL and JSON-LD) with preliminary support for
1.2 RDF and SPARQL drafts" (README). "Nearly" is the operative word; the 2025
Wikidata benchmark found deviations in every SPARQL engine it tested (§6.1).

**What it is not.** It is not a scale-out store, not multi-writer, not an OWL
reasoner, not a SHACL validator, and not benchmarked for high-QPS public
service. No independent at-scale Oxigraph numbers were found; the Comunica
benchmark harness uses Oxigraph 0.5.13 as a federation member alongside QLever
0.7.0 and Jena Fuseki 6.2.0 (<https://comunica.dev/performance/>, accessed
12 Dec 2026), but its published page reports the harness's conclusions, not a
standalone Oxigraph throughput table.

### 5.3 Sophia: a toolkit, not a store

Sophia 0.10.0 (19 May 2026) is a trait-based RDF API with parsers and in-memory
implementations. Its README lists RDF 1.2 APIs, Turtle-family and JSON-LD/RDF-XML
parsers, RDF canonicalisation, isomorphism, a "currently partial" SPARQL 1.2
Query implementation, a SPARQL 1.1 Protocol client, and reasoning over Simple,
RDF and RDF-Schema entailment regimes
(<https://github.com/pchampin/sophia_rs>, accessed 12 Dec 2026).

It is the most standards-current Rust RDF *model*, and the RDFS reasoner is a
useful reference. It is not a database: no persistence, no SPARQL endpoint, no
query optimiser. Choosing Sophia means writing the store.

### 5.4 Rio is over

`rio_api`, `rio_turtle`, `rio_xml` 0.8.6 were last published 11 April 2026 and
their crates.io descriptions now say "Unmaintained crate, use oxrdf" / "use
oxttl" / "use oxrdfxml". The Rio project was absorbed into Oxigraph's component
crates (`oxrdfio` unifies the parser/serialiser API). A 2026 design should not
start on Rio.

### 5.5 rudof and the `shacl` crate

rudof is a Rust toolkit for validation: SHACL, ShEx, PG-Schema, DCTAP,
schema comparison, synthetic data generation, and an MCP server
(<https://github.com/rudof-project/rudof>, accessed 12 Dec 2026). The
`shacl` crate is a standalone SHACL validator (0.3.48, 12 Dec 2026) and depends
on **`oxrdf` 0.3**, the same term model Oxigraph 0.5 uses — so SHACL validation
can run over Oxigraph's terms without an adapter.

Two cautions from the project's own README: versions 0.2.19–0.3.0 should not be
used ("problems in the release pipeline ... some of these versions do not work
as expected"), and the crates are versioned in lockstep, so they must be kept on
the same version. The project is validation-first, not a store; it is prior art
for the MCP surface (it ships `rudof_mcp`) but not a competing substrate.

### 5.6 OWL, rules, and the rest

- **Nemo** (0.10.1, 1 Aug 2026) is an in-memory Datalog engine from TU Dresden,
  with RDF/SPARQL-compatible data types and formats. It is the plausible Rust
  route to rule-based entailment if #6 ever needs OWL 2 RL-style materialisation.
  Its README says "current releases should still be considered unstable", so it
  is a research dependency, not a service component.
- **Kolibrie** is a Rust SPARQL + stream-reasoning engine from KU Leuven,
  MPL-2.0, with a 2026 paper (*Neuro-Symbolic Stream Reasoning with Kolibrie*,
  LNCS, doi:10.1007/978-3-032-25159-6_3). It has no crates.io release and its
  website claims "4.5x faster than Apache Jena" and "4.9x faster than Oxigraph on
  complex joins" — self-reported, not independently replicated. Treat it as a
  watch item.
- **`rdf-types` 1.0.0** and **`json-ld` 0.23.0** are maintained data-structure
  and JSON-LD crates by a different author; useful if a component needs a
  zero-copy RDF model without Oxigraph.
- **`rdf-canon` 0.15.3** implements RDFC-1.0; Oxigraph also now provides
  `oxrdfcanon`, so this is a fallback rather than a requirement.
- **`horned-owl` 7.0.0** (8 Dec 2026, maintained since 2018) is the mature Rust
  library for OWL 2 parsing and structure (OFN, OWX, RDF/XML, Manchester). It is
  a model/parser, not a reasoner.
- **`rustdl` 0.5.0** (10 Dec 2026) is the new Rust OWL 2 DL (SROIQ) reasoner:
  a Konclude-style saturation engine for the EL/Horn fragment plus a
  tableau/hypertableau wedge for the rest, built on `horned-owl`
  (<https://github.com/MaastrichtU-IDS/rustdl>, accessed 12 Dec 2026). Its
  README is unusually honest about limits: it is **sound**, complete on EL/Horn
  by construction, "empirically near-complete" beyond that but not provably so;
  it **never loads imports** (the caller must merge the import closure first);
  and axioms it cannot represent are dropped and reported, not rejected. First
  crates appeared in June 2026, so the reasoner crate is six months old and has
  ~1.2k downloads.
- **`whelk-el` 0.1.1** (11 Oct 2026) is a narrow, portable OWL 2 EL reasoner
  derived from Whelk/`whelk-rs`; useful only if EL is the whole requirement.

### 5.7 What is missing or immature in Rust

Searched crates.io and the projects above on 12 Dec 2026; absence claims are
"not found", not "proven impossible":

- **A young, not-yet-trusted OWL 2 DL reasoner.** `rustdl` 0.5.0 exists (10 Dec
  2026), which changes the earlier picture: Rust is no longer missing a DL
  reasoner. But it does not load imports, it is near-complete rather than
  provably complete outside EL/Horn, and it is months old. The mature DL
  reasoners (HermiT, Konclude, Pellet, ELK) remain Java/C++. Treat `rustdl` as
  an option for a named requirement, not as infrastructure.
- **No SHACL 1.2 implementation.** rudof implements SHACL 1.1; the 1.2 modules
  are Working Drafts from Nov–Dec 2026.
- **No SPARQL 1.2 Protocol implementation.** Oxigraph's `rdf-12` feature covers
  data/query, not the 1.2 protocol documents.
- **No multi-writer RDF store.** Oxigraph is explicitly single read-write.
- **No scale-tested Rust RDF store.** The scale evidence in §6.1 comes from
  C++/Java engines.

### 5.8 The stack that follows

If #7 answers "RDF", the smallest credible Rust stack is:

```
transport/tools  →  service logic  →  Oxigraph (quads + SPARQL)
                                   →  shacl crate (validation, oxrdf terms)
                                   →  oxttl/oxrdfio (parse/serialise)
                                   →  oxrdfcanon or rdf-canon (RDFC-1.0)
```

There is no second store to evaluate and no SHACL 1.2 decision to make. An OWL
reasoner (`rustdl`) is now available as an optional add-on but should not sit in
the default path (§5.6). The substrate risk is concentrated in one pre-1.0
dependency and in the single-writer model.

---

## 6. Where RDF loses

### 6.1 Engine scale is real, and it is an engine problem

The best-documented case is Wikidata. The Wikimedia migration page states the
reason directly: "Blazegraph no longer scales efficiently with Wikidata's
growth, so the backend is migrating to use QLever instead"
(<https://www.wikidata.org/wiki/Wikidata:SPARQL_query_service/WDQS_backend_update>,
last edited 23 Nov 2026). WDQS v2 (QLever) went live to all users on 23 November
2026; the legacy service runs until 30 June 2027; the new service rate-limits
anonymous clients at roughly 18 concurrent queries and 240 requests/minute
(same page).

The 2025 benchmark quantifies it. On four Wikidata query sets, loading the
October 2024 dump took "over 10 days" into Blazegraph (first attempt failed) vs
"about 4.5 hours" into QLever. On the WDQS benchmark, mean query time was
12,560 ms for Blazegraph vs 4,583 ms for QLever, with 31 errors/1 timeout vs
3 errors/0 timeouts (Patel-Schneider, *Benchmarking SPARQL Engines on Wikidata
Queries*, Wikidata Workshop at ISWC 2025, published 25 Nov 2025,
<https://wikidataworkshop.github.io/2025/papers/paper3.pdf>).

Two readings matter, and only one is anti-RDF:

- **Anti-engine:** a 2010s Java store with a known maintenance problem was the
  bottleneck. Replacing the engine, not the model, fixed it.
- **Pro-RDF:** QLever is a C++ RDF engine and it is fast. The model did not
  prevent scale; the implementation did.

The transferable lesson for this project is about *expectations*, not choice:
a Rust embedded store at 0.5.x, whose README says query evaluation is not
optimised, should not be sold as an at-scale query service. It is a local
service substrate.

### 6.2 Query-language limits

SPARQL 1.1 is expressive for pattern matching, weak for graph algorithms:

- **Property paths match connectivity, not paths.** `:p+` answers "is there a
  path", not "what is the path" and not "what is the shortest path"
  (SPARQL 1.1 Query §9, 21 Mar 2013). Path enumeration, weighted shortest path,
  and path-returning queries require application code or vendor extensions.
- **No transaction control in the protocol.** Each Update request SHOULD be
  atomic, but "any resulting concurrency issues will be a matter for each
  implementation" (SPARQL 1.1 Update §2.2). There is no `BEGIN`/`COMMIT` across
  requests; multi-step ingest must be made atomic by the service.
- **No standard access control.** Nothing in Query, Update, or Protocol defines
  who may see which graph; `GRAPH ?g` enumerates.
- **Engines disagree.** The 2025 benchmark's conclusion is blunt: "All of the
  engines have deviations from the SPARQL standard" (Patel-Schneider 2025,
  abstract). Portability is a conformance-test exercise, not a guarantee.

### 6.3 Dataset semantics and validation

- The core model gives named graphs no meaning (§3.1), and the W3C Note lists
  several incompatible semantics. Two stores can both "support named graphs" and
  disagree about what a query over them means.
- SHACL validates one graph, not a dataset (§3.4). Cross-graph constraints are a
  research extension (SHACL-DS, 2025).
- RDF 1.2 does not fix either; it keeps the dataset definition and the silence.

### 6.4 Tooling and standards churn

- **SHACL implementation coverage is uneven.** The W3C SHACL test suite and
  implementation report lists seven processors; only two report 121/121 (100%),
  one 99%, and the rest 68–83%
  (<https://w3c.github.io/data-shapes/data-shapes-test-suite/>, accessed
  12 Dec 2026). A validator that passes most tests is normal.
- **The 1.1→1.2 transition splits the ecosystem.** RDF-star's quoted triples
  were referentially opaque; RDF 1.2's triple terms are transparent (RDF-star CG
  report §2.1–§2.3 vs RDF 1.2 Concepts §1.5). Code written for one is not
  correct for the other, and both are in the wild during the draft period.
- **The draft period is long.** RDF-star's final CG report was December 2021; the
  Working Group was chartered in August 2022; in December 2026 the query language
  is still a Working Draft. A project that waits for stability waits years; a
  project that implements the draft owns migration.
- **The serialisation zoo is a tax.** Turtle, TriG, N-Triples, N-Quads, RDF/XML,
  JSON-LD, plus RDFa and N3. A service needs at least three; every extra parser
  is attack surface.

### 6.5 Operational limits

- **Single writer.** Oxigraph allows one read-write store; read-only readers are
  separate processes and must not overlap a writer. Horizontal scaling means
  sharding by tenant or adding an external engine.
- **RocksDB is a C++ dependency.** Static musl builds and "no base image"
  packaging (09, 16) get harder; in-memory mode trades durability for
  simplicity.
- **No standard multi-tenancy.** Tenancy is graph naming plus query scoping plus
  auth; none of it is in the RDF specs. 17 already records that MCP has no
  multi-tenancy primitive either.
- **No standard transactions across requests.** Ingest pipelines must design
  idempotency and rollback themselves.

### 6.6 The retreat evidence is thinner than the rhetoric

It is worth separating three claims that get merged:

1. **"Teams replaced RDF with property graphs at scale."** No public postmortem
   with numbers was found. The loudest material is vendor advocacy (for example
   Memgraph's "Why LPGs beat RDF"), which is not evidence. 02 §2 already
   documents that most RAG frameworks happen to be built on property graphs;
   that is ecosystem gravity, not a measured RDF failure.
2. **"Teams replaced an RDF engine because it did not scale."** This one is
   documented: Wikidata/Blazegraph (§6.1). The model stayed RDF.
3. **"Teams abandoned formal ontology, not RDF."** This is the well-documented
   retreat: Google's Knowledge Graph publishes schema.org, Wikidata runs no
   reasoner, Freebase was closed rather than evolved (03 §5). Those are
   arguments about OWL and about ontology maintenance, not about the triple
   model.

The honest summary for #7: RDF's documented losses are **operational and
tooling** losses, concentrated in engines and in the OWL layer. The data model
itself is not what failed in the public record.

### 6.7 What would falsify "RDF is the substrate"

Checkable conditions, so #7 is not a taste argument:

- The service needs multi-writer, high-QPS writes on one dataset, and cannot
  shard by tenant. Oxigraph cannot do this; an external engine would be
  required.
- The service needs a query class that requires OWL 2 DL entailment at runtime,
  not just hierarchy expansion. A Rust reasoner exists (`rustdl`) but does not
  load imports and is not provably complete outside EL/Horn.
- The service needs cross-graph validation as a first-class, standard feature.
  SHACL does not provide it.
- The service must expose arbitrary SPARQL to untrusted agents. The isolation
  and cost problems are then unsolved by the substrate.
- The installer's corpus is dominated by formats the RDF stack parses poorly
  (for example, heavily nested JSON that is not JSON-LD, or CSV with no stable
  identity). That is an ingest problem, but it decides the substrate.

---

## 7. Decision inputs

### 7.1 For #6 — which subset to implement

1. **Implement RDF 1.1, not RDF 1.2.** The 1.1 model is a 2014 Recommendation;
   1.2 is a Candidate Recommendation Draft (16 Nov 2026) whose query language
   is a Working Draft (11 Dec 2026). Accept 1.2 documents later behind a parser
   flag; do not make 1.2 terms part of the storage contract.
2. **Implement three syntaxes, accept two, ignore the rest.** Turtle/TriG in,
   N-Quads out, JSON-LD 1.1 as interop; RDF/XML parse-only; RDFa and N3 out.
   Every additional parser is attack surface for an agent-facing service.
3. **Implement SPARQL 1.1 Query with property paths and aggregates, and Update
   with graph management.** Do not implement federation (`SERVICE`), entailment
   regimes, or a public SPARQL endpoint. The engine needs SPARQL; the agent does
   not (04).
4. **Implement SHACL 1.1 Core only.** Use the `shacl` crate (oxrdf-compatible).
   Defer SHACL-SPARQL constraints and all of SHACL 1.2. Validate one graph at a
   time and design shapes accordingly; cross-graph validation is not standard
   (SHACL-DS, 2025).
5. **Store RDFS/OWL/SKOS as data; do not reason.** Expand hierarchies with
   `rdfs:subClassOf*` property paths. Add a reasoner only when a named query
   class cannot be answered without entailment (03 §6.1).
6. **Make named graphs the multi-schema mechanism, with a fixed layout.** One
   graph per (tenant, schema, version), one per shapes version, one per data
   batch, one metadata graph. IRIs only, no blank-node graph names; create empty
   graphs explicitly; keep the default graph empty or reserved.
7. **Scope every query to a dataset.** `GRAPH ?g` enumerates; isolation must be
   enforced by the service, not left to SPARQL.
8. **Adopt the IRI policy in §4.5 as a service contract.** In particular: never
   re-mint tenant IRIs, never put PII or mutable state in an IRI, mint in NFC,
   and Skolemise blank nodes at the boundary.
9. **Use RDFC-1.0 for any hash, diff, or signature.** Label-based blank node
   comparison is not stable across parses or stores.
10. **Defer:** RDF 1.2 triple terms, SPARQL 1.2, SHACL 1.2, RDF-star syntax,
    federation, entailment, RDFa, N3 rules, Graph Store Protocol.

### 7.2 For #7 — whether RDF is the substrate

1. **RDF is the only free, open, standard stack that supplies all five of:**
   global IRIs, named graphs as independent assertion containers, a standard
   query language, a standard validation language, and lossless interchange.
   GQL is distributed by ISO rather than as a freely readable W3C
   Recommendation, and its schema/DDL layer is not shipped; PG-Schema is a
   paper, not a standard. If the project's principle is "open standards only",
   this is the deciding fact.
2. **The Rust substrate is sufficient for a local, per-installer service and
   not for a public at-scale one.** One maintained store (Oxigraph 0.5.14),
   self-declared unoptimised query evaluation, single writer, C++ RocksDB
   dependency. That matches a local install with a bounded corpus; it does not
   match a multi-tenant high-QPS endpoint.
3. **The standards risk is bounded if the service implements 1.1 only.** The
   1.1 family is stable since 2014; the drafts (1.2/SPARQL 1.2/SHACL 1.2) can be
   ignored without weakening the service. The cost of ignoring them is no
   triple-term annotations and no directional literals, neither of which is
   load-bearing for the reference use.
4. **The OWL layer is optional and should stay optional.** Accepting OWL without
   a reasoner costs nothing and preserves interop; adding a reasoner costs a
   second engine and a profile-discipline burden. Rust now has one (`rustdl`,
   0.5.0, Dec 2026), but it is months old, does not load imports, and is not
   provably complete outside EL/Horn — not a default-path dependency.
5. **The operational seams are the real cost, and they are service code either
   way.** Tenancy, auth, query scoping, graph lifecycle, validation policy, and
   transactions are not provided by RDF (or by LPG). Choosing RDF does not add
   that work; choosing LPG does not remove it.
6. **If the answer is LPG, the loss is specific and should be stated:** no
   standard validation language (SHACL has no LPG equivalent in force), no
   standard query portability (GQL is sold by ISO and engine support is
   uneven), and no standard statement-level provenance vocabulary (PROV-O is
   RDF). The gain is cheaper traversal and a mature operational database
   ecosystem (02 §2). That trade is a product decision, not a substrate fact.
7. **A hybrid is coherent but not free.** RDF canonical plus an LPG projection
   (the OntoRAG pattern, 02 §1.8) keeps standards-based authoring and buys
   traversal performance, at the cost of a projection layer and an identity
   mapping that must be maintained. It is the fallback if #7 rejects pure RDF
   for serving but wants to keep the schema/validation story.

---

## Sources

All accessed 12 December 2026 unless a publication date is given.

**W3C Recommendations (stable)**

- *RDF 1.1 Concepts and Abstract Syntax*, REC 25 Feb 2014 — https://www.w3.org/TR/rdf11-concepts/
- *RDF 1.1 Semantics*, REC 25 Feb 2014 — https://www.w3.org/TR/rdf11-mt/
- *RDF 1.1 Turtle*, REC 25 Feb 2014 — https://www.w3.org/TR/turtle/
- *RDF 1.1 TriG*, REC 25 Feb 2014 — https://www.w3.org/TR/rdf11-trig/
- *RDF 1.1 N-Triples*, REC 25 Feb 2014 — https://www.w3.org/TR/rdf11-n-triples/
- *RDF 1.1 N-Quads*, REC 25 Feb 2014 — https://www.w3.org/TR/rdf11-n-quads/
- *RDF 1.1 XML Syntax*, REC 25 Feb 2014 — https://www.w3.org/TR/rdf-syntax-grammar/
- *RDF Schema 1.1*, REC 25 Feb 2014 — https://www.w3.org/TR/rdf-schema/
- *RDF 1.1: On Semantics of RDF Datasets*, W3C WG Note 25 Feb 2014 — https://www.w3.org/TR/rdf11-datasets/
- *OWL 2 Document Overview (2nd ed.)*, REC 11 Dec 2012 — https://www.w3.org/TR/owl2-overview/
- *OWL 2 Profiles (2nd ed.)*, REC 11 Dec 2012 — https://www.w3.org/TR/owl2-profiles/
- *SKOS Reference*, REC 18 Aug 2009 — https://www.w3.org/TR/skos-reference/
- *SHACL*, REC 20 Jul 2017 — https://www.w3.org/TR/shacl/
- *SPARQL 1.1 Overview*, REC 21 Mar 2013 — https://www.w3.org/TR/sparql11-overview/
- *SPARQL 1.1 Query Language*, REC 21 Mar 2013 — https://www.w3.org/TR/sparql11-query/
- *SPARQL 1.1 Update*, REC 21 Mar 2013 — https://www.w3.org/TR/sparql11-update/
- *SPARQL 1.1 Protocol*, REC 21 Mar 2013 — https://www.w3.org/TR/sparql11-protocol/
- *SPARQL 1.1 Federated Query*, REC 21 Mar 2013 — https://www.w3.org/TR/sparql11-federated-query/
- *SPARQL 1.1 Service Description*, REC 21 Mar 2013 — https://www.w3.org/TR/sparql11-service-description/
- *SPARQL 1.1 Entailment Regimes*, REC 21 Mar 2013 — https://www.w3.org/TR/sparql11-entailment/
- *SPARQL 1.1 Query Results JSON Format*, REC 21 Mar 2013 — https://www.w3.org/TR/sparql11-results-json/
- *JSON-LD 1.1*, REC 16 Jul 2020 — https://www.w3.org/TR/json-ld11/
- *RDFa Core 1.1 (3rd ed.)*, REC 17 Mar 2015 — https://www.w3.org/TR/rdfa-core/
- *RDF Dataset Canonicalization*, REC 21 May 2024 — https://www.w3.org/TR/rdf-canon/
- *Architecture of the World Wide Web, Volume One*, REC 15 Dec 2004 — https://www.w3.org/TR/webarch/
- *Cool URIs for the Semantic Web*, W3C IG Note 3 Dec 2008 — https://www.w3.org/TR/cooluris/

**W3C drafts (unstable)**

- *RDF 1.2 Concepts*, CRD 16 Nov 2026 — https://www.w3.org/TR/rdf12-concepts/
- *RDF 1.2 Semantics*, CRD 10 Dec 2026 — https://www.w3.org/TR/rdf12-semantics/
- *RDF 1.2 Turtle*, WD 11 Nov 2026 — https://www.w3.org/TR/rdf12-turtle/
- *RDF 1.2 Schema*, WD 23 Nov 2026 — https://www.w3.org/TR/rdf12-schema/
- *RDF 1.2 XML Syntax*, WD 10 Dec 2026 — https://www.w3.org/TR/rdf12-xml/
- *SPARQL 1.2 Query Language*, WD 11 Dec 2026 — https://www.w3.org/TR/sparql12-query/
- *SPARQL 1.2 Update*, WD 25 Nov 2026 — https://www.w3.org/TR/sparql12-update/
- *SPARQL 1.2 Protocol*, WD 20 Nov 2026 — https://www.w3.org/TR/sparql12-protocol/
- *SPARQL 1.2 Federated Query*, WD 23 Apr 2026 — https://www.w3.org/TR/sparql12-federated-query/
- *SPARQL 1.2 Graph Store Protocol*, WD 19 Nov 2026 — https://www.w3.org/TR/sparql12-graph-store-protocol/
- *SHACL 1.2 Core*, WD 4 Dec 2026 — https://www.w3.org/TR/shacl12-core/
- *SHACL 1.2 SPARQL-Related Features*, WD 19 Nov 2026 — https://www.w3.org/TR/shacl12-sparql/
- *SHACL 1.2 Node Expressions*, WD 16 Nov 2026 — https://www.w3.org/TR/shacl12-node-expr/
- *SHACL 1.2 Profiling*, WD 4 Dec 2026 — https://www.w3.org/TR/shacl12-profiling/
- *SHACL 1.2 Inference Rules*, WD 9 Dec 2026 — https://www.w3.org/TR/shacl12-inference-rules/
- *SPARQL 1.1 Graph Store HTTP Protocol*, WD 1 May 2012 — https://www.w3.org/TR/sparql11-http-rdf-update/
- *RDF-star and SPARQL-star*, Final CG Report, 17 Dec 2021 — https://www.w3.org/2021/12/rdf-star.html
- *RDF-star Working Group Charter*, Aug 2022 — https://www.w3.org/2022/08/rdf-star-wg-charter/

**Rust projects and crates**

- Oxigraph, README and crate docs 0.5.14, published 9 Dec 2026 — https://github.com/oxigraph/oxigraph ; https://docs.rs/oxigraph/0.5.14/oxigraph/
- Oxigraph `Store` API docs 0.5.14 — https://docs.rs/oxigraph/0.5.14/oxigraph/store/struct.Store.html
- Oxigraph feature flags 0.5.14 — https://docs.rs/crate/oxigraph/0.5.14/features
- Sophia, README and 0.10.0 (19 May 2026) — https://github.com/pchampin/sophia_rs
- Rio crates 0.8.6 (11 Apr 2026), "Unmaintained crate, use oxrdf" — https://crates.io/crates/rio_api
- rudof, README and 0.3.48 (12 Dec 2026) — https://github.com/rudof-project/rudof
- `shacl` crate 0.3.48 (12 Dec 2026) — https://crates.io/crates/shacl
- Nemo, README and v0.10.1 (1 Aug 2026) — https://github.com/knowsys/nemo
- Kolibrie — https://github.com/StreamIntelligenceLab/Kolibrie ; https://streamintelligencelab.github.io/Kolibrie-website/
- rustdl (OWL 2 DL reasoner) 0.5.0, 10 Dec 2026 — https://github.com/MaastrichtU-IDS/rustdl ; https://crates.io/crates/rustdl
- horned-owl 7.0.0, 8 Dec 2026 — https://github.com/phillord/horned-owl
- whelk-el 0.1.1, 11 Oct 2026 — https://crates.io/crates/whelk-el
- `rdf-canon` 0.15.3 (25 Jun 2025) — https://crates.io/crates/rdf-canon
- `rdf-types` 1.0.0 (7 Jul 2026) — https://crates.io/crates/rdf-types
- Comunica performance harness, engine versions Oxigraph 0.5.13 / QLever 0.7.0 / Jena Fuseki 6.2.0 — https://comunica.dev/performance/

**Papers and primary operational sources**

- Patel-Schneider, *Benchmarking SPARQL Engines on Wikidata Queries*, Wikidata Workshop at ISWC 2025, published 25 Nov 2025 — https://wikidataworkshop.github.io/2025/papers/paper3.pdf
- Wikimedia, *Wikidata:SPARQL query service/WDQS backend update*, last edited 23 Nov 2026 — https://www.wikidata.org/wiki/Wikidata:SPARQL_query_service/WDQS_backend_update
- *From RDF Graph Validation to RDF Dataset Validation with SHACL-DS*, arXiv:2505.09198, 2025 — https://arxiv.org/abs/2505.09198
- W3C SHACL Test Suite and Implementation Report, accessed 12 Dec 2026 — https://w3c.github.io/data-shapes/data-shapes-test-suite/
- Kadzhaia et al., *Neuro-Symbolic Stream Reasoning with Kolibrie*, LNCS 2026, doi:10.1007/978-3-032-25159-6_3
- ISO/IEC 39075:2024 (GQL), ISO catalogue — https://www.iso.org/standard/76120.html

**Repo reports referenced, not re-argued**

- [02-graphrag-landscape.md](02-graphrag-landscape.md) — RDF vs property graph at architecture level; RAG ecosystem gravity
- [03-ontology-in-practice.md](03-ontology-in-practice.md) — RDFS/OWL/SHACL/SKOS decision analysis; retreat evidence; why practice stops at SHACL
- [04-mcp-agent-consumption.md](04-mcp-agent-consumption.md) — MCP surface, payload bounds, auth model
- [09-microvm-no-base-image.md](09-microvm-no-base-image.md), [16-microvm-spike.md](16-microvm-spike.md) — static-musl packaging constraints
- [17-distribution-install.md](17-distribution-install.md) — install and multi-tenancy reality

**Gaps in the public record**

- No independent, at-scale benchmark of Oxigraph's query throughput; the only
  public harness found (Comunica) reports federation conclusions, and
  Oxigraph's own README disclaims optimisation.
- No public postmortem of an organisation replacing RDF with a property graph
  at scale; the available "RDF is slow" writing is vendor advocacy or
  engine-specific.
- Rust has an OWL 2 DL reasoner (`rustdl`, first released 2026) but no
  independent evaluation of its completeness or performance was found; no
  SHACL 1.2 implementation was found. Those are absence-of-evidence claims, not
  proofs of impossibility.
- The exact publication date of the SHACL test-suite report is not stated on the
  page; it is treated as a living document.
