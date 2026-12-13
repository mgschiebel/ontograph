# RDF 1.1 reification for assertion identity, with a T3 write-path waiver

The service needs an assertion identity that survives restart, carries its graph, and can be queried and
traced. RDF 1.2 triple terms would make the assertion a first-class term with one extra quad, but the
model is a Candidate Recommendation draft, a triple term cannot carry a graph name, and SPARQL 1.2 is a
Working Draft whose constant-triple-term pattern returns zero rows on the current build. An assertion is
therefore an `rdf:Statement` in `urn:graph:provenance`: `rdf:subject/predicate/object`,
`dcterms:isPartOf <graph>`, `prov:wasAttributedTo <actor>`, and `prov:wasGeneratedBy <activity>`; its IRI
is `urn:assertion:<ULID>`. Every modification is a dated Transform activity; a reverse is a new
`generated` entry, never a deletion; the state at a read time is the latest applicable entry by `since`,
ties by commit order. The data quad is never deleted.

## Considered Options

- **RDF 1.2 triple terms** — one extra quad, but a draft, graph-less, and with the SPARQL gap.
- **One named graph per assertion** — compact (the quad is the assertion), but the data moves into
  per-assertion graphs, forcing the read path through `GRAPH` or a union view and settling the
  named-graph identity here.
- **Slimmed reification** — remove the type and move the actor to the activity; the floor is still ~5×
  quads and ~9–11× latency, marginal against the T2 gate.

## Consequences

- The query path stays simple and T1 (BGP 1.4×, property path 2.4×, graph ~1×); the data graph is not
  polluted.
- The write path costs 7 structural quads per assertion (8× data); the 12.5k bulk transform measures
  **14.8× P0**. This is accepted at **T3** under a recorded performance waiver: the write/install cost is
  amortised, the query path is T1, and the end-to-end baseline is the T3 deciding test. If it does not
  win, the fallback is one named graph per assertion.
- On-disk for 12.5k assertions is **69.6 MiB**, recorded but not gated.
- The assertion chain is append-only; every reverse is an addition; `explain` returns the dated chain;
  `trace` reports stale/retracted at the read's time.
- The validity, trust and approval predicates remain the service vocabulary decision; the spike's
  `urn:tg:` fields are the interim stand-ins.
