# Record the pack digest as graph-scoped provenance metadata

An answer must be able to name the immutable snapshot of the vocabulary it came from, not only the graph
and the assertor: a pinned ontology can move, and re-validation must compare the same bytes. Each ingested
graph therefore records the digest of the pack it was loaded under, as RDF metadata in the service's
provenance graph. The graph name is linked by `prov:wasDerivedFrom` to a content-addressed pack entity
(`urn:graph:pack:<sha256 hex>`), whose `prov:value` is `sha256:<hex>`; the RDF default graph is named
`urn:graph:default`. The binding is written in the same commit as the data, so a failed load leaves
neither and a successful one cannot lose its digest. Reloading the same digest is a no-op; a different
digest for the same graph is refused. Store-level metadata was rejected because it is invisible to
SPARQL and to agents; a discover-only manifest is service-scoped and cannot say which pack produced a
particular graph.

## Considered Options

- **Store metadata keyed by graph** — survives restart, but is invisible to SPARQL and outside the graph.
- **Discover manifest only** — service-scoped; fails when more than one pack is loaded.
- **A literal triple on the graph name, without a pack entity** — compact, but the snapshot has no stable identity independent of its bytes.
- **Inline in each data graph** — the graph is implicit, but reification and metadata appear in ordinary data queries.

## Consequences

- `trace`, `describe`, `explain` and the response envelope can cite the pack digest after reopen; data graphs stay pure.
- No store-contract extension: the binding is ordinary RDF.
- One entity and two triples per load, not per assertion.
- A pack update cannot reuse the same graph; migration is the named-graph identity work, which this ADR does not settle.
- `urn:graph:default` is a service convention, not an RDF name; RDF 1.1 leaves the default graph unnamed.
