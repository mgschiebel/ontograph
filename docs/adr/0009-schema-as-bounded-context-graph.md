# The schema is a bounded-context graph; strict reads do not straddle a schema epoch

Owner decision, 2026-12-23, settling the schema-mutation discussion that followed 0.1.2. The graph
is the authoritative artefact and agents are its only authors, so the evolving schema — not a
fossilised ontology — is the load-bearing object. This ADR fixes the unit of that schema and what a
strict read may span. Implementation is 0.2.0 and later; the ordering is in the PR that lands this
page.

## Decisions

1. **The bounded context is the unit of ontology, not the project.** One context is one ubiquitous
   language: one schema graph (`<context>/schema`) plus the data graphs aligned to it. A project is
   a client-side attach set of contexts, never a service concept (GLOSSARY, **attach set**). Two
   contexts may both define `Customer` as different IRIs without a collision; merging them is a
   modelling error, not a graph operation.
2. **The schema graph is agent-owned, mutable and validity-bounded.** Classes and properties are
   ordinary assertions in that graph, written through `transform` across many batches. Their
   validity intervals make the authoritative schema at an instant reconstructible, which is what
   `as_of` reads and what `diff` reports. The pack digest is the seed identity of the schema graph
   (ADR-0002), not of the store; later writes are deltas with their own assertion identities
   (ADR-0003). A write never rewrites a digest, so "seed + history" remains reproducible.
3. **Cross-context relationships are explicit and never identity.** A context map is its own graph
   of translation assertions between two contexts: shared kernel is one schema graph attached by
   both; customer/supplier or conformist attaches the upstream schema directly; an anticorruption
   layer owns downstream terms plus a mapping graph; separate ways means no mapping, so `trace`
   across the two correctly reports `no_path` rather than a fabricated edge. `owl:sameAs` stays a
   statement; it is not a merge, and the service never unions two contexts' terms automatically.
4. **Strict declarations resolve from the attached schema graphs.** A read is checked against the
   vocabularies it named, not against every quad in the store. This replaces the store-global rule
   in `query.rs::declarations`, under which a stray data-graph triple could declare a term and a
   schema edit in one context could authorise a write in another. A write is checked against the
   schema graphs of the graphs it targets.
5. **Strict reads do not straddle a schema epoch.** A schema epoch is the interval between two
   mutations of one schema graph. An unpinned read sees the head epoch and is always legal; a
   pinned read resolves to exactly one epoch. A read whose requested window contains a mutation of
   an attached schema graph is refused, naming the context, the mutation activity IRI and its
   instant — instead of silently interpreting one window under two vocabularies. Epochs are per
   schema graph, so a mutation in context A does not refuse a read of context B. `diff` and schema
   history are the operations allowed to span epochs; they report per epoch.
6. **Contradictory current schema statements are violations, not last-writer-wins.** Two current
   `rdfs:subClassOf` assertions for one class are reported under the installation's violation
   policy (`warn` records them, `quarantine` diverts the batch), using the existing machinery.
   Validity does not resolve them silently.
7. **Meta-shapes are the substitute for human review.** The shapes graph stays install-owned and is
   not a transform target (`tools.rs`), which is the deliberate asymmetry: agents own the
   vocabulary, humans and CI own the validation contract. SHACL in it may target the schema graph's
   own terms (`owl:Class`, `owl:ObjectProperty`, `rdfs:domain`, `rdfs:range`), so an agent's schema
   edit is validated on the same write path that validates data. The transform validator already
   checks shapes against `current + batch`, so this needs authored shapes before it needs code.

## Graph roles

```
<context>/schema        agent-owned vocabulary; validity-bounded; validated by meta-shapes
<context>/data          agent-owned data aligned by rdf:type to that schema
<contextA>:<contextB>   context map: explicit translation assertions
urn:graph:shapes        install-owned guard rails (data shapes + meta-shapes)
urn:graph:provenance    service-owned history
urn:graph:quarantine    service-owned violations
```

## Considered options

- **One ontology per project** — the rejected alternative. It puts a client convention in the
  service, collapses distinct ubiquitous languages into one schema (or forces prefix conventions to
  fake the boundary), duplicates a shared kernel into every project, and grows the introspectable
  schema past a page.
- **One global vocabulary for the store** — simplest reads, but makes every harness on a machine
  share one meaning for every term; the collision you cannot see is the one that corrupts a spec.
- **`owl:sameAs` as the cross-context mechanism** — implies identity and merging; ADR-level
  rejected in #22/#23, restated here so it is not re-proposed.
- **Last-writer-wins on contradictory schema** — leaves a silent, time-dependent interpretation of
  one class.
- **Refusing all historical reads once a schema mutates** — would make history unqueryable and
  punish unrelated contexts; rejected in favour of per-context epochs and a refusal only when a
  window actually straddles a mutation.

## Consequences

- Install must target a graph and add to a store without rebuilding it; the schema graph is born
  from a pack seed, not from a transform. This is the additive per-graph install previously planned
  as isolation work, and it is a prerequisite rather than a courtesy.
- `server/discover` must report graphs with their role and digest, and the manifest's single pack
  identity becomes a seed identity per schema graph.
- Term introspection is per context and paged; it cannot be a single unpaged discover payload.
- A schema change and the data migration it implies belong in one transform batch: strict mode
  refuses reads naming a retracted term, so a rename without migration leaves history and no
  current view. Documented practice; nothing enforces it yet.
- Cross-context joins on a shared local name remain possible and cannot be detected by the engine.
  The mitigation is visibility (`describe`/`schema` say which context declares a term) and the
  mapping graph; it is a documented limitation, not a guarantee.

## Not settled here

- **Read-window shape.** The epoch rule (5) needs an argument that expresses a window — a
  `from`/`to` pair on `query`/`as_of`, or a validity filter admitted in strict mode. That is a wire
  decision and the rule stays an intention until it lands.
- **Per-graph CAS.** `expected_head` is dataset-wide, so two agents editing different contexts
  contend. A per-graph head, or a per-graph CAS token, is the honest primitive; not decided.
- **Aggregate-row citations.** `COUNT`/`GROUP BY` still need a citation shape before R2 can ship.
