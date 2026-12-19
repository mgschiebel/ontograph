# Authoring an ontology

An **ontology** — a *schema* in colloquial use — is the classes, properties and optional shape
documents that describe a domain, written as RDF declarations in Turtle and supplied per
installation. Shapes in a `role: shapes` entry are enforced at install under the supported SHACL
subset (see [validation.md](validation.md)); shapes outside that subset, or in an ordinary data
entry, are not. Nothing about an ontology ships with the service. It is not a JSON-LD document, a
database schema or a metamodel; it is vocabulary plus the statements that use it. Sources:
`GLOSSARY.md` *Ontology*, *Vocabulary*; spec §§2.1–2.2.

Read [the vocabulary reference](../reference/vocabulary.md) for the frozen/living/minted split
and [the graph model](../reference/graph-model.md) for assertions and citations. This guide does
not repeat them.

## Start from competency questions

Write the questions an agent must answer before you mint a single term. Each question fixes the
classes and predicates it needs, and therefore the declarations strict mode will require:

| Competency question | Terms it forces |
|---|---|
| "What is this widget?" | a class, `rdf:type` |
| "What is this widget called?" | one property whose object is a literal |
| "What depends on what?" | one property whose object is another widget |

If a question needs no term in the graph, it is not an ontology question. If two questions can be
answered by the same term, mint one. Terms nothing asks for are not part of the ontology.

## What strict mode counts as a declaration

Under strict policy, `query` refuses a query that uses a class or predicate the store does not
declare. `query::declarations` reads the store's data graphs (never `urn:graph:provenance`) and
recognises exactly these `rdf:type` declarations, where the subject is an IRI:

| Term kind | Declaration that satisfies strict |
|---|---|
| Class | `?c rdf:type rdfs:Class` or `?c rdf:type owl:Class` |
| Property | `?p rdf:type rdf:Property` |
| Property | `?p rdf:type owl:ObjectProperty` |
| Property | `?p rdf:type owl:DatatypeProperty` |
| Property | `?p rdf:type owl:AnnotationProperty` |
| Property | `?p rdf:type owl:FunctionalProperty` |
| Property | `?p rdf:type owl:InverseFunctionalProperty` |
| Property | `?p rdf:type owl:TransitiveProperty` |
| Property | `?p rdf:type owl:SymmetricProperty` |

The object of that `rdf:type` must be one of those IRIs. Declaring `owl:Ontology`,
`skos:Concept`, `sh:NodeShape` or `owl:DeprecatedProperty` does **not** declare a class or
property for this check; add one of the declarations above alongside it.

Two automatic exemptions exist:

- Every IRI under `rdf:`, `rdfs:`, `owl:` and `xsd:` is built in and needs no declaration.
  SKOS, SHACL, PROV-O and DCMI are frozen vocabulary, but their IRIs are **not** built in: declare
  `skos:prefLabel rdf:type rdf:Property`, `skos:Concept rdf:type owl:Class` (or `rdfs:Class`),
  and so on for every term your queries name.
- The service's own `urn:tg:` terms (see [vocabulary.md](../reference/vocabulary.md)) and
  `urn:tg:Violation` are declared in every policy mode. A strict install can write and trace its own approval, validity and trust even when the
  pack declares none of them.

Only predicates in triple patterns and property paths, and classes in the object position of a
constant `rdf:type` pattern, are checked. A named node used only as a subject or object is not a
declaration of anything. Source: `query.rs` (`declarations`, `collect_terms`,
`is_builtin`); ADR-0005 decision 6.

## A minimal ontology that passes strict

This is the ontology in [the minimal pack example](../examples/minimal-pack/ontology.ttl). It
declares one class, two properties and three instances, and every term a strict query needs is
declared:

```turtle
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
@prefix ex: <https://example.org/minimal-pack#> .

ex:Component a owl:Class .

ex:hasLabel a owl:DatatypeProperty ;
    rdfs:domain ex:Component ;
    rdfs:range xsd:string .

ex:dependsOn a owl:ObjectProperty ;
    rdfs:domain ex:Component ;
    rdfs:range ex:Component .

ex:alpha a ex:Component ; ex:hasLabel "alpha" ; ex:dependsOn ex:beta .
ex:beta  a ex:Component ; ex:hasLabel "beta"  ; ex:dependsOn ex:gamma .
ex:gamma a ex:Component ; ex:hasLabel "gamma" .
```

`SELECT ?label WHERE { ex:alpha ex:hasLabel ?label }` and `SELECT ?w WHERE { ?w a ex:Component }`
both pass strict because `ex:hasLabel`, `ex:dependsOn` and `ex:Component` are declared. A query
using `ex:notDeclared` is refused under strict with
`declare the term in the installed pack or use lenient mode` and names the term in
`ontology_terms`.

## Strict and lenient, and the flags

Strict and lenient change whether an undeclared term is an error or a disclosure. They do not
change the data.

| Situation | Strict | Lenient |
|---|---|---|
| `query` uses an undeclared class or predicate | whole query refused before evaluation; `status: "refused"`, hint in `completeness.note`, term in `ontology_terms` | query answers; the term is listed in `ontology_terms` |
| `transform` asserts an undeclared class or predicate, policy `fail` | whole transform rejected, zero state committed | commits and records a violation |
| `transform` asserts an undeclared class or predicate, policy `warn` | commits and records a violation | commits and records a violation |

The policy mode is installation configuration and is published in the discover manifest as
`policies.mode`, with `policies.undeclared_terms` reading `refused` or `flagged`. The shipped
`graph-rag install` path currently runs a fresh store in strict mode with writes disabled.
Source: `policy.rs`, `query.rs`, `discover.rs`; spec §4.4.

Validity flags are separate from policy. A row whose supporting validity has closed is still
returned and its fact text carries ` [stale: validity closed]`; `trace` marks the same edge.
A retracted managed edge is not current evidence for `query`, while `trace` still reports it with
` [retracted: prov:invalidated]`. There is no confidence score to read. Source: `tools.rs`,
`trace.rs`; spec §3.3.

`describe` is not governed by the policy mode: it looks a term up and answers `no_results` when
the graph knows nothing about it. Strictness applies to `query` terms and to the Transform policy
hook.

## Naming and identity

- Use absolute IRIs. IRIs are string-compared by codepoint, with no normalisation: `http://` and
  `https://`, a trailing slash, or different case are different terms. Mint permanent IRIs;
  changing one breaks every citation and mapping that names it. Source: spec §2.1.
- Give every entity an agent must cite an IRI. Do not rely on blank nodes for identity: the loader
  skolemises every blank node to `urn:skolem:<entry sha256>:<n>` (its first occurrence in the
  parser's quad stream for the pinned entry bytes), which is citable and stable for those bytes —
  but re-serialising the pack changes the digest and therefore every such IRI, and an IRI you
  minted yourself is simpler to reason about. Source: spec §4.3 (the §2.1 row is the one-liner);
  #82.
- Ingest is Turtle only. A pack entry with `mediaType` other than `text/turtle` is refused as
  `UnsupportedMediaType`. JSON-LD (`application/ld+json`), remote `@context` resolution and any
  runtime fetch are outside the loader: there is no JSON-LD parser and no network path.
- `owl:imports` is resolved only against the pack manifest's entries and `refusals` list. An
  import naming anything else is refused by IRI with no fetch attempted. A `file:` import is
  refused as a remote reference. Source: `pack.rs`; spec §2.2; ADR-0002.

## Reuse frozen vocabulary; mint only the gap

The rule is **ship the frozen, pin the living, mint only the gap**. Use RDFS, OWL, SKOS, SHACL,
PROV-O and DCMI IRIs for what they already mean instead of inventing lookalikes. A living
vocabulary such as schema.org is a pinned pack entry with digest, size, origin, licence and
publisher version; never a live dereference. Source: [vocabulary.md](../reference/vocabulary.md);
spec §2.2.

### Do not redefine the three service terms

The service mints exactly three semantic terms in the unversioned `urn:tg:` namespace — approval,
validity and extraction trust — listed in
[the vocabulary reference](../reference/vocabulary.md). An ontology must not assign them a domain
meaning, and must not mint more `urn:tg:` semantic terms. Adding a fourth requires reopening
ADR-0005, not an ontology change.

Because the service declares these exact IRIs in every mode, using one of them for a domain
meaning is not caught as an undeclared term under strict. A different `urn:tg:` IRI is not
declared unless it is one of the fixed service terms or Transform record fields in
[vocabulary.md](../reference/vocabulary.md); do not mint one. Source: ADR-0005 decisions 1–4;
spec §2.3.

## Links across ontologies and global anchors

A global anchor — a Wikidata QID, a VIAF ID, a standard's identifier — is a **claim** about your
entity, not a lookup. Pin the claim in the pack and never dereference it at query time. Which
mapping predicate to use between ontologies is in
[the vocabulary reference](../reference/vocabulary.md#cross-graph-mapping-anchors).

The digest pins the snapshot. `origin` and `publisherVersion` are curation metadata that the loader
type-checks but does not verify; the install report lists them as verified or accepted-unverified
(#83), and an accepted-unverified field must not be presented as verified. Citations name the pack
entity as assertor with open validity (ADR-0004).

That last point is a limit, not an invitation: a bare pack quad has no per-statement actor or
validity. If an anchor claim needs a named actor and a truth interval, assert it through
`transform`, which writes a per-assertion IRI, actor and validity; or record those fields as
ordinary statements in your own vocabulary, understanding that the service's citation still
reports the pack-level assertor and open validity. A pack-level claim is not a live dereference
and must not be presented as one. Source: ADR-0004; spec §§2.2–2.3.

## Anti-patterns

| Anti-pattern | What happens |
|---|---|
| Using a term in a strict query without the declaration above | whole query refused; the term is named and nothing is evaluated |
| Inventing a confidence score | the service has no confidence field and never ranks by one; carry uncertainty as extraction trust and validity |
| Deleting or editing a pack statement | pack data is immutable within its digest; a correction is a new pack digest (and, for the same graph, a migration, not an install) |
| Assuming a SHACL feature beyond the subset | SHACL triples in a `role: shapes` entry are enforced at install (subset in [validation](validation.md)); SHACL-SPARQL and non-predicate paths refuse the install. A shapes file without that role is ordinary data. | #44 |
| Fetching a vocabulary at query time | refused or impossible: imports resolve only to pack entries/refusals and there is no loader network path |
| Minting lookalike RDFS/OWL/SKOS terms | they are not the frozen terms, and strict mode will treat each as undeclared until you declare it |
