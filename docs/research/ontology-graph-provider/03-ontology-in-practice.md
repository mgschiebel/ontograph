# Ontology in practice: what it buys a retrieval system, and what it costs

Research report for ticket
[`03-research-ontology-in-practice`](../issues/03-research-ontology-in-practice.md).

Written 12 December 2026. Sources are primary where possible (W3C specs, project
docs, papers, standards-community material) and each claim carries the source's
publication or revision date. Where the only available evidence is a vendor blog,
an essay, or an unsourced statistic, that is stated in the text rather than
smoothed over. Sources were read on 12 December 2026.

**Reading note.** "Ontology" in this report always means *a machine-readable
schema for a graph: types, relations, and whatever rules attach to them*. The
interesting question is not whether to have one, but **which of three jobs** it
is doing — inference, validation, or naming — because the formal options below
are not substitutes for each other. They solve different jobs and are routinely
confused (most of the retreat evidence in §5 is teams discovering the
difference after committing).

---

## 1. The formal options, and what each actually buys

### 1.1 RDFS — a vocabulary, not a constraint language

RDF Schema 1.1 (W3C Recommendation, 25 February 2014, technical content
unchanged from 2004) gives you `rdfs:Class`, `rdfs:subClassOf`,
`rdf:Property`, `rdfs:subPropertyOf`, `rdfs:domain`, `rdfs:range`,
`rdfs:label`, `rdfs:comment`. It is enough to type entities and relate types
hierarchically.

What it does **not** give you is validation. The spec says so directly:

> "RDF Schema provides a mechanism for describing this information, but does
> not say whether or how an application should use it."
> — [RDF Schema 1.1, §4](https://www.w3.org/TR/rdf-schema/#ch_domainrange)
> (25 Feb 2014)

`rdfs:domain` and `rdfs:range` are *inference* licences: if you assert
`ex:alice ex:worksFor ex:acme`, a reasoner may conclude `ex:alice a
ex:Person` and `ex:acme a ex:Company`. It will not report an error when
`ex:worksFor` points at a string. In practice a lot of "ontology" in industry
is RDFS-shaped and is read by nobody's reasoner: it is a naming and hierarchy
convention with labels attached.

**Buys for retrieval:** a stable type/predicate vocabulary, hierarchy for
path expansion, human-readable labels. **Costs:** near zero tooling; near zero
enforcement.

### 1.2 OWL 2 — inference with a real price tag

OWL 2 (W3C Recommendation, 11 December 2012, second edition) adds class
expressions, property characteristics (transitive, inverse, functional),
cardinalities, disjointness, equivalences, and keys
([OWL 2 Document Overview](https://www.w3.org/TR/owl2-overview/), 11 Dec 2012).

The cost is in the complexity table. OWL 2 DL's standard reasoning problems are
N2EXPTIME-complete in combined complexity. W3C defines three profiles that
trade expressiveness for tractability
([OWL 2 Profiles, 2nd ed.](https://www.w3.org/TR/owl2-profiles/), 11 Dec 2012):

| Profile | Buys | Complexity |
|---|---|---|
| OWL 2 EL | large class hierarchies, existential/intersection, no negation or cardinality | PTime reasoning; built for hundreds of thousands of classes (SNOMED CT is the canonical user) |
| OWL 2 QL | query rewriting onto relational data, no materialisation | conjunctive query answering in AC0 data complexity |
| OWL 2 RL | rule materialisation over triples; "RDFS on steroids" | PTime; what most triple stores mean by "OWL reasoning" |

Two practical traps, both documented by people who hit them:

1. **Domain/range in OWL are axioms, not constraints.** A missing association
   is not an inconsistency under the open-world assumption; an asserted value
   that violates a range produces *inferences*, not errors
   ([Henriette Harmse, "Why does the OWL Reasoner ignore my Constraint?",
   9 Mar 2018](https://henrietteharmse.com/2018/03/09/why-does-the-reasoner-ignore-my-constraint/)).
   The open-world assumption is spelled out normatively in
   [SKOS Reference §1.5](https://www.w3.org/TR/skos-reference/#L881) (18 Aug
   2009), which is itself an OWL Full ontology.
2. **Mixed constructs silently leave the profile.** Combining transitive
   properties with cardinality restrictions pushes an ontology out of OWL DL,
   and reasoners refuse or produce unsound answers rather than warning
   ([Monkeying around with OWL, "Avoid mixing parthood with cardinality
   constraints", n.d.](https://douroucouli.wordpress.com/category/tools)).

**Buys for retrieval:** derived types (e.g. "every `Cardiologist` is a
`Doctor`" without tagging), transitive closure, disjointness/consistency
checking during modelling. **Costs:** a reasoner, profile discipline, and
someone who can tell whether a modelling choice stayed inside the profile.

### 1.3 SHACL — the validation language, and the one that keeps evolving

SHACL (W3C Recommendation, 20 July 2017) is the standard answer to "constrain
the graph", and it is a different job from OWL:

- It validates a *data graph* against a *shapes graph* and emits a
  `sh:ValidationReport` with per-result focus node, path, value, severity and
  message ([SHACL §1.4, §3.6](https://www.w3.org/TR/shacl/), 20 Jul 2017).
- Full RDFS inferencing is explicitly *not required* (§1.5). A validator sees
  the triples you give it.
- `sh:closed true` treats any property not declared in the shape (or listed in
  `sh:ignoredProperties`) as a violation — the mechanism that makes
  schema-"fitting" enforceable at all (§1.4 example; `sh:ClosedConstraintComponent`).
- Severity is data (`sh:Info` / `sh:Warning` / `sh:Violation`), so "reject" is
  a policy choice, not a property of the language.

Note that this is closed-world *behaviour* built on open-world RDF, and the
Working Group has argued about that mismatch explicitly, including in the
SHACL 1.2 design discussions
([w3c/data-shapes issue #811, "Kleene Trivalent Logic, SHACL 1.2, and the NULL
Problem"](https://github.com/w3c/data-shapes/issues/811), discussion current at
the time of writing).

SHACL is also where the standard is actively moving, and the direction matters
for this project: [SHACL 1.2 Core, W3C Working Draft, 4 December
2026](https://www.w3.org/TR/shacl12-core/) adds, among other things,
`sh:agentInstruction` (non-validating guidance intended for an agent),
`sh:intent`, `sh:conformanceDisallows`, `sh:reifierShape` (constraints on RDF
1.2 reifiers), and a `sh:targetWhere` mechanism. Its abstract now lists
"generating ontologies to inform other agents" as a purpose. Nine years after
the 2017 Recommendation, the shape language is being extended specifically
toward machine consumers — a strong signal that "schema as data for agents" is
where the practice is heading, not "schema as axioms for a reasoner".

### 1.4 SKOS — labels and informal hierarchy, explicitly not logic

SKOS (W3C Recommendation, 18 August 2009) models thesauri and classification
schemes as `skos:Concept` individuals with `prefLabel`/`altLabel`/`hiddenLabel`,
`broader`/`narrower`/`related`, `definition`, `notation`, `exactMatch`/
`closeMatch`, and concept schemes. It is the cheapest thing in this list that
is still standardised, and it is deliberately weak:

> "SKOS is **not** a formal knowledge representation language … a thesaurus or
> classification scheme … does not assert any axioms or facts."
> — [SKOS Reference §1.3](https://www.w3.org/TR/skos-reference/#L1045) (18 Aug
> 2009)

The same section gives the cost of upgrading later: turning a thesaurus into a
formal ontology "requires that the thesaurus … be *re-engineered* … This work
of transformation is both intellectually demanding and time consuming, and
therefore costly."

**Buys for retrieval:** the single highest-value thing in a retrieval system —
authoritative names, synonyms, and a browsing hierarchy, in every language, for
entities and predicates. **Costs:** almost nothing to adopt; it does not
constrain facts, resolve duplicates, or make anything true.

### 1.5 schema.org — the most-adopted vocabulary, deliberately not an ontology

schema.org is RDFS-based and published in dated releases: V30.1 on 2026-09-16,
V30.0 on 2026-03-19, V29.4 on 2025-12-08, and several releases a year since
2011 ([schema.org releases page](https://schema.org/docs/releases.html),
accessed 12 Dec 2026). Its own FAQ is blunt about status and completeness:

> "Schema.org is not a formal standards body. Schema.org is simply a site where
> we document the schemas that several major search engines will support."
> — [schema.org FAQ](https://schema.org/docs/faq.html), accessed 12 Dec 2026

For a type that does not exist, the sanctioned answers are "use a less-specific
markup type" or "use the extension system" — i.e. coerce or extend, not reason
([same FAQ](https://schema.org/docs/faq.html)). An academic study of the
project records the site's own disclaimer that the hierarchy "is not intended
as a universal ontology"
([Iliadis, "One schema to rule them all: How Schema.org models the world of
search", JASIST, 2025, doi:10.1002/asi.24744](https://asistdl.onlinelibrary.wiley.com/doi/10.1002/asi.24744)).

**Buys for retrieval:** a shared, boring, widely understood set of names for
people/places/organisations/products/creative works, plus `<sameAs>`-style
identity hints. **Costs:** low; but it does not cover a specialised domain and
its terms are optimised for search-result display, not for your queries.

Worth recording: Google's public Knowledge Graph API is documented as using
"standard schema.org types", i.e. the largest knowledge graph in the world
publishes against a vocabulary its own maintainers describe as not an ontology
([Google Knowledge Graph Search API docs](https://developers.google.com/knowledge-graph),
accessed 12 Dec 2026).

### 1.6 Property graphs — schema arrived late, and is optional by design

Labeled property graphs historically had no schema at all. That is changing,
slowly and unevenly, which is itself informative:

- The academic proposal **PG-Schema** (SIGMOD 2023; arXiv v4, 8 July 2023)
  exists precisely because "schema support is limited both in existing systems
  and in the first version of the GQL Standard", with a rich DDL anticipated
  only in GQL v2 ([arXiv:2211.10962](https://arxiv.org/abs/2211.10962)).
- GQL itself, ISO/IEC 39075:2024, was published 12 April 2024 — the first new
  ISO database language since SQL
  ([ISO catalogue](https://www.iso.org/standard/76120.html); project history in
  [LDBC's standards briefing, 30 Aug 2024](https://datasets.ldbcouncil.org/event/eighteenth-tuc-meeting/day1/4.%20GQL%20standard%20is%20published%202024-08-30.pdf)).
- Vendor reality in December 2026: Neo4j's *graph types* are
  "generally available starting in Neo4j 2026.06", were previewed in 2026.02,
  and are **open** — "a graph type only constrains the data included by the
  graph type. It does not impose any constraints on nodes, relationships, and
  properties not included by the graph type"
  ([Neo4j Cypher Manual, graph types](https://neo4j.com/docs/cypher-manual/current/schema/graph-types/),
  accessed 12 Dec 2026). Beyond that, Neo4j offers uniqueness, existence, type
  and key constraints ([constraints](https://neo4j.com/docs/cypher-manual/current/constraints/)).

No inference, no class expressions, no standard shapes language. What you get
is cheap traversal and properties on edges — which is exactly what RDF has
historically made expensive (reification). RDF 1.2 will close part of that gap
with triple terms and `rdf:reifies`, but as of 16 November 2026 it is a
Candidate Recommendation *Draft*, not a Recommendation
([RDF 1.2 Concepts](https://www.w3.org/TR/rdf12-concepts/), 16 Nov 2026).

### 1.7 Summary: what each buys a retrieval system

| Option | Formal job | Closed-world? | Tooling/expertise | Retrieval value |
|---|---|---|---|---|
| RDFS | naming + hierarchy + inference licences | no | minimal | types, path expansion, labels |
| OWL 2 EL/QL/RL | tractable inference in a restricted profile | no | reasoner + profile discipline | derived types, closure |
| OWL 2 DL | expressive consistency checking | no | DL reasoner + expert modeller | modelling-time QA; rarely runtime retrieval |
| SHACL | validation against shapes | validation is closed over the given graph | validator + shape authoring | blocks/repairs bad facts at ingest |
| SKOS | labels, synonyms, informal hierarchy | n/a | minimal | naming, aliasing, browse — biggest cheap win |
| schema.org | shared names | no | minimal | generic entities, interop |
| PG schema (GQL/PG-Schema/Neo4j) | structural constraints | yes, where declared | DDL + migrations | cheap; no logic |

The decision this table implies is **not "which language" but "which job"**:
SKOS + a typed predicate list for naming; SHACL-style shapes for ingest
validation; OWL only if a named query class needs entailment.

---

## 2. Ontology-driven extraction vs unconstrained triple extraction

### 2.1 The two families, as the recent literature describes them

The 2025 survey [*LLM-empowered knowledge graph construction* (arXiv:2510.20345,
23 October 2025)](https://arxiv.org/abs/2510.20345) organises the field into
schema-based and schema-free extraction and states the trade-off consistently:

- **Schema-based**: "emphasizes normalization, structural consistency, and
  semantic alignment"; static schemas achieve high consistency but "dependence
  on rigid ontological templates restricts scalability and cross-domain
  generalization".
- **Schema-free**: "prioritizes coverage and discovery over structural
  regularity"; the cost is redundancy, ambiguity, and multiple surface forms for
  the same relation.

That is the shape of every result below: **the schema buys precision and
consistency, and costs recall and context budget.** The exact numbers do not
transfer between datasets.

### 2.2 Schema-constrained extraction, with numbers

SPIRES/OntoGPT is the best-documented schema-constrained pipeline in the
biomedical domain ([Caufield et al., *Bioinformatics* 40(3):btae104, published
21 February 2024](https://pmc.ncbi.nlm.nih.gov/articles/PMC10924283/)). It walks
a LinkML schema class-by-class, prompts the model for one class at a time (so
the whole schema need not fit the context window), then **grounds** every name
against a real ontology and validates the identifier against allowed prefixes
and value sets.

Reported effects:

- Grounding 100 random Gene Ontology terms: **98/100 correct identifiers with
  SPIRES (GPT-3.5) vs 3/100 when the model was simply asked for identifiers**;
  with GPT-4-turbo the unaided model mostly refused. EMAPA: 100/100 vs 0.
  MONDO: 97/100 with GPT-3.5 but only 18/100 with GPT-4-turbo — the pipeline
  inherits the model's parsing mistakes (§4.3).
- Relation extraction on BC5CDR: **F1 41.16** (chunked, GPT-3.5); the
  no-chunking variant traded recall for precision: precision 0.69 / recall
  0.32, F1 43.80. The best trained team in the original challenge scored 0.57
  F1.
- The authors' own framing: "Current SPIRES accuracy is comparable to the
  mid-range of existing Relation Extraction methods, but greatly surpasses an
  LLM's native capability of grounding entities with unique identifiers."
- They also note the failure mode that matters for this project: a model "may
  still improperly associate real or fictional ontology identifiers with
  extracted entities" and that outputs "should be carefully validated before
  being entered into KBs."

The OntoGPT project documents the same discipline at the tool level: ask for
names, never identifiers; ground against the ontology; validate; and when a name
cannot be grounded, **mark it `AUTO:` rather than guess**
([monarch-initiative/ontogpt README](https://github.com/monarch-initiative/ontogpt),
accessed 12 Dec 2026). That `AUTO:` prefix is the single most useful
implementation pattern in this whole report: it is a concrete answer to "what
happens to a fact that doesn't fit" — keep it, visibly flagged.

### 2.3 Unconstrained extraction, and what it costs

The alternative is to extract first and canonicalise afterwards. EDC
(Extract–Define–Canonicalise) is the reference implementation: open information
extraction produces a raw graph, then LLM-generated definitions and
similarity-based canonicalisation merge equivalent entities and relations. It is
"flexible in that it can be applied in settings where a pre-defined target
schema is available and when it is not", and it "scales to a previously
impossible size of schema"
([Zhang & Soh, EMNLP 2024, pp. 9820–9836](https://aclanthology.org/2024.emnlp-main.548/);
[arXiv:2404.03868](https://arxiv.org/abs/2404.03868), Nov 2024).

The costs are explicit in the same literature: LLM-based construction without
schema constraints suffers "redundancy, ambiguity, or schema inconsistency", and
including a large schema in the prompt is limited by context windows
([LLM-empowered KG construction survey, 23 Oct 2025](https://arxiv.org/html/2510.20345v1);
[LECITE, *Future Internet* 18(1):32, 2026](https://www.mdpi.com/1999-5903/18/1/32)).
The survey also records the counter-move, which is the interesting one: systems
that are schema-free at extraction time reconstruct a schema afterwards
(AutoSchemaKG, AdaKGC, LKD-KGC), i.e. the field is converging on **schema as a
post-hoc product of extraction, not a precondition**.

### 2.4 What happens to facts that don't fit

There are exactly four dispositions in the documented systems, and a design has
to pick one per case:

1. **Drop.** The schema is closed and the fact is not storable. `sh:closed`
   produces a violation for an undeclared property
   ([SHACL §1.4](https://www.w3.org/TR/shacl/), 20 Jul 2017); if ingest rejects
   violations, the fact never lands. SPIRES discards subject/object qualifiers
   during evaluation because the benchmark did not measure them — a deliberate
   information loss for comparability ([SPIRES §2.2, 2024](https://pmc.ncbi.nlm.nih.gov/articles/PMC10924283/)).
2. **Coerce into the nearest allowed slot.** schema.org sanctions this
   explicitly: no `Professor` type, so mark up as `Person`, or use the extension
   system ([schema.org FAQ](https://schema.org/docs/faq.html)). Wikidata's
   property-constraint culture does the same thing by suggesting a legal value
   ([Wikidata property constraints portal](https://www.wikidata.org/wiki/Help:Property_constraints_portal)).
3. **Keep, flagged as unverified.** `AUTO:` in OntoGPT
   ([README, accessed 12 Dec 2026](https://github.com/monarch-initiative/ontogpt));
   low confidence in Knowledge Vault, where only 324M of 1.6B stored triples
   reach 0.7 confidence ([Dong et al., KDD 2014](https://dl.acm.org/doi/pdf/10.1145/2623330.2623623)).
4. **Park in an escape hatch with structure.** Wikidata's answer is the
   qualifier: a statement carries arbitrary extra key-value claims, plus
   references, plus a rank, so "large and small coronary vessels", "chronic",
   "as of 2012" all survive without changing the property's schema
   ([Help:Qualifiers](https://www.wikidata.org/wiki/Help:Qualifiers)); SPIRES
   itself extracts subject/object qualifiers when the schema allows
   ([SPIRES Table 2, 2024](https://pmc.ncbi.nlm.nih.gov/articles/PMC10924283/)).
   RDF's version of that escape hatch is reification, which is exactly what RDF
   1.2 is trying to make usable (`rdf:reifies`, triple terms — CRD 16 Nov 2026,
   [RDF 1.2 Concepts](https://www.w3.org/TR/rdf12-concepts/)).

**The evidence is thin on one point and it should be said plainly:** there is no
public, matched-budget head-to-head showing that ontology-constrained extraction
produces better *retrieval answers* than unconstrained extraction followed by
canonicalisation. The measurable gains are on grounding and consistency (SPIRES,
EDC), not on downstream RAG quality. Any claim that "the schema makes GraphRAG
answer better" is currently an inference, not a measured result.

---

## 3. Evolution: versioning, migration, and what actually breaks

### 3.1 The normative machinery is thinner than people assume

- OWL has `owl:versionIRI` and `owl:incompatibleWith`; RDF 1.1 has no versioning
  at all, and RDF 1.2 only adds a *version announcement* mechanism for parsers
  (2026-11-16, [RDF 1.2 Concepts §1.10](https://www.w3.org/TR/rdf12-concepts/)).
- SHACL 1.2 turns `owl:versionIRI`/`owl:incompatibleWith` into a well-formedness
  check on imported shapes graphs — two different versions of the same shapes
  graph in one import closure is ill-formed
  ([SHACL 1.2 Core §1.3, 4 Dec 2026](https://www.w3.org/TR/shacl12-core/)).
  That is the state of the art: *detect* the collision, not migrate through it.
- The research literature is consistent that the rest is manual.
  Versioning "require[s] human input, or user-provided metadata" in most
  surveyed approaches
  ([*Ontology evolution: a process-centric survey*, Knowledge Engineering
  Review, 2013](https://oro.open.ac.uk/39267/1/S0269888913000349a.pdf)); and
  traditional methodologies "offered precision and formal soundness but lacked
  flexibility and efficiency for large-scale or continuously evolving knowledge
  domains"
  ([Kotis et al., KER 2020, as summarised in arXiv:2510.20345](https://arxiv.org/html/2510.20345v1)).
  A 2026 master's project statement puts it in engineering terms: ontology
  updates are "still handled manually, with limited impact analysis and little
  automation for downstream consumers", and teams therefore "either postpone
  ontology evolution or absorb high migration overhead"
  ([KNoWS/UGent thesis proposal, 2026](https://knows.idlab.ugent.be/education/master-thesis/2026/automating-ontology-evolution-versioning-release-management-and-migration-support-for-data-systems)).

### 3.2 Who has done it at scale, and what broke

**schema.org (Google, Microsoft, Yahoo, Yandex).** The strategy is additive
first, deprecate later, never rewrite history:

- 2.2 (2015-11-05) deprecated `ProfessionalService` but kept the types that
  used it.
- 29.0 (2025-03-24) deprecated `DeliveryTimeSettings` and "supersede[d] by new
  `ShippingConditions`" — a rename done as new-term-plus-old-term, not as a
  graph rewrite.
- 30.0 (2026-03-19) changed `Quantity`'s supertype from `Intangible` to
  `DataType` — a genuine breaking structural change, shipped in a numbered
  release with an `owl:equivalentClass`/equivalence-annotation push.
  ([schema.org releases](https://schema.org/docs/releases.html), accessed
  12 Dec 2026)

What "broke" is consumption, not storage: the release notes for 29.1 and 29.2
are almost entirely fixes for a bad 29.0 ("patch release to fix issues in 29.0",
2025-04-25 and 2025-05-13). Versioned snapshots exist and are recommended only
when precision matters; ordinary publishers are told to use unversioned URLs
([How we work](https://schema.org/docs/howwework.html)).

**Wikidata.** Evolution happens by adding properties and constraints, not by
retyping the graph: property creation goes through a public proposal process,
integrity is enforced by per-property constraints, and structural expectations
are written as ShEx EntitySchemas and used by editors and bots. The maintenance
problem is now a research topic in its own right — the 2026 Wikidata Workshop has
a paper titled *"Supporting the Evolution of Wikidata EntitySchemas through
Empirical Usage Analysis"*
([paper PDF](https://wikidataworkshop.github.io/2026/papers/paper7.pdf)), and
the integration of ShEx with Wikidata's quality control is still being
automated ([CEUR-WS Vol-3640, paper 2](https://ceur-ws.org/Vol-3640/paper2.pdf)).
What breaks when a shape or constraint changes is the *editing population*: bots
and semi-automated tools that encode the old model.

**Freebase.** The most honest data point: rather than migrate a heavily used
schema, Google announced closure on 16 December 2014, made it read-only in
March 2015, and shut the API on 2 May 2016, migrating content to Wikidata
([arXiv:1805.03885, 2018, §2](https://arxiv.org/html/1805.03885v2)). Note what
that implies about cost: for a firm with effectively unlimited engineering
budget, the cheaper path was *replace the knowledge base*, not evolve its
ontology.

**Palantir Foundry.** Not a public postmortem, but the product documentation is
evidence of what a working ontology layer has to ship: ontology *branching*,
review of ontology *proposals*, `owl:imports`-style shared ontologies,
"Migrating between ontologies", "Manage schema changes", value-type
*versioning*, and a dedicated "Ontology design: Validation" section
([Palantir Ontology docs, sidebar](https://www.palantir.com/docs/foundry/ontology/overview/),
accessed 12 Dec 2026). Someone built and maintains all of that. An ontology
without a migration story is a prototype.

### 3.3 The practical rules the evidence supports

- **Identifiers are the real API.** Minting is cheap; changing a minted IRI
  breaks every consumer (RDF 1.2 states the norm: "An IRI, once minted, should
  never change its intended referent", §1.6). Treat vocabulary IRIs as public
  API from day one.
- **Additive change is cheap, renames are expensive, re-typing is a project.**
  schema.org's release history is a decade of choosing additive.
- **Every assertion needs a schema version stamp** if you ever intend to
  re-validate. Nothing in RDF/OWL/LPG gives you this for free.
- **Graph data drifts even if the ontology doesn't** — the "operational" failure
  mode is that the ontology and the pipeline that populates it evolve on
  different clocks, which vendor write-ups describe as the dominant enterprise
  failure ([Timbr, "The Operational Design Problem Killing Traditional
  Ontologies", n.d., vendor](https://timbr.ai/blog/why-enterprise-ontologies-diverge)).
  Treat that as a hypothesis, not a measured finding.

---

## 4. Validation and trust

### 4.1 Conformance checking at ingest

SHACL is designed for exactly this, and its output is a *report*, not a
mutation: `sh:conforms`, plus one `sh:ValidationResult` per problem with focus
node, path, offending value, shape, constraint component and severity
([SHACL §3.6](https://www.w3.org/TR/shacl/), 20 Jul 2017). That means the same
engine supports three different policies — reject, quarantine, or annotate —
and the choice is yours, expressed as `sh:severity` handling.

Three costs are worth naming:

- **A closed shape is a commitment.** Every new fact shape needs a schema
  change, and until then the fact is a violation. That is fine for a stable
  domain and hostile to an exploratory one.
- **Shapes are a second artefact with its own lifetime.** Wikidata's experience
  is that shape maintenance becomes its own workload (see §3.2), and the 2026
  SHACL revision is largely about making shapes more expressive, which does not
  make them cheaper.
- **Validation is not verification.** A graph can conform perfectly and be
  false. Conformance says the shape held, nothing about the world.

### 4.2 Conflict resolution: three documented patterns, all of which keep the loser

- **Rank (Wikidata).** Three ranks — preferred, normal, deprecated. Preferred
  is "the most current statement or statements that best represent consensus";
  deprecated marks known errors and "never" appears in query results unless
  requested. Deprecation instead of deletion exists because it stops re-adding,
  preserves the evolution of knowledge, and keeps the base a *secondary* source
  that reports what sources say
  ([Help:Ranking, last edited 26 Oct 2026](https://www.wikidata.org/wiki/Help:Ranking)).
  Crucially, rank is not a truth claim: "Ranks should not be confused with
  references", and a separate qualifier (`statement disputed by`) records
  disagreement.
- **Calibrated probability (Knowledge Vault).** Every candidate fact carries a
  probability computed by supervised fusion of extractors and graph priors;
  1.6B triples stored, 324M at ≥0.7 confidence, 271M at ≥0.9
  ([Dong et al., KDD 2014, pp. 601–610](https://dl.acm.org/doi/pdf/10.1145/2623330.2623623)).
  The interesting design choice for an agent service: consumers query a
  confidence threshold, so "facts that don't fit" is replaced by "facts that
  aren't trusted enough yet".
- **Bi-temporal invalidation (Zep/Graphiti).** Every edge carries validity time
  (`t_valid`, `t_invalid`) and transaction time (`t'created`, `t'expired`); a
  contradicting fact invalidates the old edge by setting `t_invalid`, never
  deleting it, so "what was true in March" and "what did we know in June" are
  both answerable
  ([Zep, arXiv:2501.13956, January 2025](https://arxiv.org/abs/2501.13956)).
  This is the pattern that matches an agent-memory service most directly: the
  graph is append-only, contradiction is a timestamp, not an overwrite.

### 4.3 Machine-extracted vs human-asserted facts

The most useful calibration is Wikidata, because it is a mixed graph at scale
and its rules are public:

- Bots author the majority of revisions — above 50% overall, and more than 90%
  in the project's early years; around 60% of *human* edits go through
  semi-automated tools used by under 5% of editors
  ([*Wikidata: A New Paradigm of Human-Bot Collaboration?*, arXiv:1810.00931,
  October 2018](https://arxiv.org/html/1810.00931v1)).
- Despite that, the model is not "bots write, humans read". Bots operate under
  community permission and codified norms, human editors patrol, and every
  statement is expected to carry a reference; rank encodes *consensus*, not
  confidence.
- The same paper records the threat this creates: bots "import large numbers of
  statements from a small number of sources, leading to a lack of diversity",
  and a "very small core of human editors" does most of the work.

So a machine-written graph needs three separate mechanisms, and they are not
interchangeable: **provenance** (which source, which extractor, which version),
**trust** (a score or rank the consumer can filter on), and **arbitration** (a
human or policy that can overrule, with a record of the overrule). Knowledge
Vault supplies trust without provenance-as-truth; Wikidata supplies all three,
expensively.

---

## 5. Evidence of teams retreating from ontology-first

The honest summary: the *hard* evidence is architectural, not testimonial. The
organisations with the resources to do formal ontology did not, and the ones who
tried hardest spent decades. The essay literature is loud but mostly unfalsifiable.

### 5.1 The systems that chose light

- **Google Knowledge Graph** publishes schema.org types, not a formal ontology
  ([KG Search API docs](https://developers.google.com/knowledge-graph),
  accessed 12 Dec 2026); schema.org's maintainers say it is not a standards body
  and not a universal ontology (FAQ; Iliadis 2025).
- **Google's Knowledge Vault** — the research system behind much of it — is a
  probabilistic store with calibrated confidences, not a logic program
  (KDD 2014).
- **Wikidata** does not run a reasoner over its graph. Its query service does
  not do RDFS/OWL entailment; users must use property paths (`wdt:P279*`) to walk
  subclass hierarchies
  ([Open Data StackExchange answer, 20 Oct 2019](https://opendata.stackexchange.com/questions/15780/does-wikidata-offer-inferencing-reasoning);
  [Bob DuCharme, "SPARQL full-text … and Wikidata subclass inferencing", n.d.](https://www.bobdc.com/blog/sparql-full-text-wikipedia-sea)).
  The reason given by Wikidata's own architects is representational as much as
  performance: a Wikidata statement does not map one-to-one to RDF triples, so
  OWL vocabulary cannot simply be given OWL semantics over it
  ([Wikidata talk:WikiProject Reasoning, Markus Krötzsch, 3 Sep 2015](https://wikidata.org/wiki/Wikidata_talk:WikiProject_Reasoning)).
- **Palantir Foundry's "Ontology"** is objects, properties, links, action types
  and functions — an operational layer, explicitly not RDF/OWL
  ([Palantir docs](https://www.palantir.com/docs/foundry/ontology/overview/),
  accessed 12 Dec 2026). Its own docs describe permissions and writeback as
  first-class, and its schema surface has no class expressions.

### 5.2 The extreme end, as a cost estimate

- **Cyc** ran from 1984. Lenat's own figure, in a 2001 email quoted by Stephen
  Wolfram: "the 1000 person-years we've spent building Cyc's ontology, knowledge
  base, and inference engines, over the last 25 years"
  ([Wolfram Writings, September 2023](https://writings.stephenwolfram.com/2023/09/remembering-doug-lenat-1950-2023-and-his-quest-to-capture-the-world-with-logic)).
- **OpenCyc**, the public fragment, ended: last release 4.0 in June 2012, and
  distribution discontinued around March 2017 because "fragmenting … led to
  divergence, and led to confusion amongst its users" (Cycorp's shutdown
  message, as recorded on [Wikipedia: Cyc](https://en.wikipedia.org/wiki/Cyc),
  a secondary source; corroborated by
  [Yuxi, "The saga of Cyc"](https://yuxi.ml/essays/posts/cyc)).
- **Freebase** was closed rather than evolved (2014-12-16 announcement;
  2016-05-02 shutdown — [arXiv:1805.03885](https://arxiv.org/html/1805.03885v2)).

### 5.3 The essay literature, and why to discount it

Clay Shirky's *"Ontology is Overrated"* (April 2005,
[shirky.com](http://shirky.com/writings/ontology_overrated.html)) is the canonical
statement: "even the ontological ideal is a mistake", because classification
"cannot collapse … without some signal loss" and because ontologies work badly
for "a large, ill-defined corpus", naive users, and non-expert cataloguers. It
was written about library classification before the Semantic Web, and it is an
argument, not a measurement. Its contemporary rebuttal (Peter Merholz, 7 August
2005, ["Clay Shirky's Viewpoints are
Overrated"](https://www.peterme.com/archives/000558.html)) makes the fair point
that the essay sets up a false binary between hierarchy and tags.

The 2024–2026 version of the argument is vendor-shaped: "ontology
over-engineering … 'boil the ocean'" is listed as a failure pattern, with an
unsourced "67% of abandoned projects" figure attached
([Improvado, Enterprise Knowledge Graph, 2026](https://improvado.io/blog/enterprise-knowledge-graph)).
Treat the pattern as plausible and the number as marketing.

What the retreats actually were, when you read them closely, is **not "no
schema"**. Every one of the systems in §5.1 has a typed vocabulary, a naming
discipline, and some validation. What they dropped is (a) formal axioms and
runtime entailment, (b) closed-world completeness claims, and (c) the idea that
one ontology can serve every consumer. The thing that survived is the thing
retrieval needs: **shared names, types, and a place to put facts that don't fit.**

---

## 6. What this leaves for the decision

Two questions, answered separately.

### 6.1 How heavyweight?

The evidence supports a ladder, and the cost curve is very steep at the top:

| Level | Content | Marginal cost | What it buys |
|---|---|---|---|
| 0 | no schema, free-form triples/edges | 0 | nothing; entity resolution impossible |
| 1 | typed vocabulary: classes, relation types, labels/synonyms (SKOS-shaped) | low, ongoing curation | consistent extraction targets, merge rules, agent-legible names |
| 2 | + closed-world shapes at ingest (SHACL/ShEx/PG-schema), severity + quarantine | medium, second artefact to maintain | facts that are consistent enough to query; blocked garbage |
| 3 | + hierarchy/entailment (RDFS or OWL 2 RL/EL) | medium-high: reasoner, profile discipline | derived types, transitive closure — often obtainable with property paths instead |
| 4 | + OWL 2 DL axioms, consistency checking, disjointness | high: expert modeller + DL reasoner; loses closed-world validation | modelling-time guarantees; almost never a retrieval need |

The strongest single argument for stopping at level 1–2: **the systems that
could afford level 4 chose level 1–2** (§5.1), and **SHACL — the level-2
standard — is the one being extended for agents right now** (§1.3), not OWL.

The strongest argument for going past level 2 is narrow and checkable: name a
concrete query class that cannot be answered without entailment. "Expand a
subclass hierarchy" does not qualify (property paths). "Reject facts that are
logically inconsistent across sources" does not qualify either (that is
validation plus arbitration, and OWL under the open-world assumption will not
reject them).

### 6.2 Who authors and maintains it?

The evidence says this is a **staffed role, not a modelling exercise that ends**:

- Cyc: 1000 person-years, and the public fragment was withdrawn rather than
  maintained (§5.2).
- Wikidata: property creation via public proposal, per-property constraints,
  ShEx schemas, and a bot/human editing population that must be kept in sync
  when models change (§3.2, §4.3).
- schema.org: a steering group, several releases a year since 2011, and
  dedicated deprecation mechanics (§1.5, §3.2).
- Palantir: branching, proposal review, migration, and validation are product
  features with UI (§3.2).
- LLMs are now credible *drafting* assistants — the 2025 literature reports
  ontology-generation quality "comparable to that of junior human modelers"
  ([Lippolis et al., 2025b, as summarised in arXiv:2510.20345](https://arxiv.org/html/2510.20345v1))
  — but every source that uses them keeps a human acceptance step, and OntoGPT's
  design exists specifically because unverified model output injects invented
  identifiers (§2.2).

Concretely, the roles that show up in every scaled system are three, and they
are not the same person: a **domain owner** who can arbitrate meaning ("what is
a customer"), a **vocabulary maintainer** who owns the IRIs, shapes, and
release process, and **curators/reviewers** who accept or reject extracted
facts. Agents can propose; nothing in the evidence supports letting them accept.

---

## Sources

All accessed 12 December 2026.

**Standards**

- W3C, *RDF Schema 1.1*, Recommendation, 25 Feb 2014 — https://www.w3.org/TR/rdf-schema/
- W3C, *OWL 2 Document Overview (2nd ed.)*, Recommendation, 11 Dec 2012 — https://www.w3.org/TR/owl2-overview/
- W3C, *OWL 2 Profiles (2nd ed.)*, Recommendation, 11 Dec 2012 — https://www.w3.org/TR/owl2-profiles/
- W3C, *SKOS Reference*, Recommendation, 18 Aug 2009 — https://www.w3.org/TR/skos-reference/
- W3C, *SHACL*, Recommendation, 20 Jul 2017 — https://www.w3.org/TR/shacl/
- W3C, *SHACL 1.2 Core*, Working Draft, 4 Dec 2026 — https://www.w3.org/TR/shacl12-core/
- W3C, *RDF 1.2 Concepts and Abstract Data Model*, Candidate Recommendation Draft, 16 Nov 2026 — https://www.w3.org/TR/rdf12-concepts/
- ISO/IEC 39075:2024 (GQL), published 12 Apr 2024 — https://www.iso.org/standard/76120.html

**Projects and vendors**

- schema.org, *Releases*, latest V30.1 2026-09-16 — https://schema.org/docs/releases.html
- schema.org, *How we work* — https://schema.org/docs/howwework.html
- schema.org, *FAQ* — https://schema.org/docs/faq.html
- Google, *Knowledge Graph Search API* docs — https://developers.google.com/knowledge-graph
- Neo4j, *Constraints* and *Graph types* (GA 2026.06) — https://neo4j.com/docs/cypher-manual/current/constraints/ ; https://neo4j.com/docs/cypher-manual/current/schema/graph-types/
- Palantir, *Ontology building* — https://www.palantir.com/docs/foundry/ontology/overview/
- monarch-initiative/ontogpt, README — https://github.com/monarch-initiative/ontogpt
- Wikidata, *Help:Ranking*, last edited 26 Oct 2026 — https://www.wikidata.org/wiki/Help:Ranking
- Wikidata, *Help:Qualifiers* — https://www.wikidata.org/wiki/Help:Qualifiers
- Wikidata, *Property constraints portal* — https://www.wikidata.org/wiki/Help:Property_constraints_portal
- Wikidata talk, *WikiProject Reasoning*, 3 Sep 2015 — https://wikidata.org/wiki/Wikidata_talk:WikiProject_Reasoning

**Papers**

- Caufield et al., *SPIRES*, Bioinformatics 40(3):btae104, 21 Feb 2024 — https://pmc.ncbi.nlm.nih.gov/articles/PMC10924283/
- Dong et al., *Knowledge Vault*, KDD 2014, pp. 601–610 — https://dl.acm.org/doi/pdf/10.1145/2623330.2623623
- Zhang & Soh, *Extract, Define, Canonicalize*, EMNLP 2024 — https://aclanthology.org/2024.emnlp-main.548/
- Bian, *LLM-empowered knowledge graph construction: A survey*, arXiv:2510.20345, 23 Oct 2025 — https://arxiv.org/abs/2510.20345
- Angles et al., *PG-Schema*, SIGMOD 2023 / arXiv v4 8 Jul 2023 — https://arxiv.org/abs/2211.10962
- Rasmussen et al., *Zep: A Temporal Knowledge Graph Architecture for Agent Memory*, arXiv:2501.13956, Jan 2025 — https://arxiv.org/abs/2501.13956
- Halfaker et al., *Wikidata: A New Paradigm of Human-Bot Collaboration?*, arXiv:1810.00931, Oct 2018 — https://arxiv.org/html/1810.00931v1
- *OK Google, What Is Your Ontology?*, arXiv:1805.03885, 2018 (Freebase dates) — https://arxiv.org/html/1805.03885v2
- Iliadis, *One schema to rule them all*, JASIST, 2025 — https://asistdl.onlinelibrary.wiley.com/doi/10.1002/asi.24744
- *Ontology evolution: a process-centric survey*, Knowledge Engineering Review, 2013 — https://oro.open.ac.uk/39267/1/S0269888913000349a.pdf
- Wikidata Workshop 2026, *Supporting the Evolution of Wikidata EntitySchemas* — https://wikidataworkshop.github.io/2026/papers/paper7.pdf
- CEUR-WS Vol-3640 paper 2, *Automating the use of Shape Expressions … Wikidata* — https://ceur-ws.org/Vol-3640/paper2.pdf

**Essays / secondary (flagged in text)**

- Shirky, *Ontology is Overrated*, Apr 2005 — http://shirky.com/writings/ontology_overrated.html
- Merholz, *Clay Shirky's Viewpoints are Overrated*, 7 Aug 2005 — https://www.peterme.com/archives/000558.html
- Wolfram, *Remembering Doug Lenat*, Sep 2023 — https://writings.stephenwolfram.com/2023/09/remembering-doug-lenat-1950-2023-and-his-quest-to-capture-the-world-with-logic
- Harmse, *Why does the OWL Reasoner ignore my Constraint?*, 9 Mar 2018 — https://henrietteharmse.com/2018/03/09/why-does-the-reasoner-ignore-my-constraint/
- Wikipedia, *Cyc* (OpenCyc shutdown), secondary — https://en.wikipedia.org/wiki/Cyc

**Gaps in the public record**

- No matched-budget benchmark of ontology-constrained vs unconstrained
  extraction on downstream retrieval quality (§2.4).
- No public postmortem with numbers from a firm that ran OWL at scale and
  retreated; the architectural choices in §5.1 are the best available evidence.
- No published cost model for maintaining a SHACL/ShEx shape set over time; the
  Wikidata and schema.org release histories are the closest proxies.
