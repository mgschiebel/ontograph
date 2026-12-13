# Cite bulk-loaded pack data at graph level

The loader writes curated pack payloads and their #66 graph binding, but no `rdf:Statement`
nodes. The query path requires a current assertion node for every cited row and otherwise
refuses `Uncited`, so a normally loaded pack cannot be queried. The citation unit for pack data
is therefore the **ingested graph**: a row in a graph bound to a pack cites the graph binding,
the pack entity as assertor, open validity, and the bound digest. `Transform` writes keep their
per-quad assertions (#35), and a current per-quad assertion takes precedence over the graph-level
fallback.

## Considered Options

- **Per-quad `rdf:Statement` nodes at load** — uniform with `Transform` and individually
  retractable, but writes seven structural quads per statement (8× data; 14.8× P0, 69.6 MiB at
  12.5k) for a trusted, digest-bound bulk import. That cost belongs to agent writes, whose
  retraction and validity justify it.
- **Graph-level citation for everything, `Transform` included** — contradicts #35's per-assertion
  identity and loses the assertor, validity and retraction on agent writes.
- **No citation until a later reification pass** — leaves loaded pack data `Uncited`, which is
  the defect this decision removes.

## Consequences

- Pack statements are immutable within their digest. A correction ships as a new pack digest (and,
  under #34, a new graph); a `Transform` cannot retract an individual pack statement because no
  assertion IRI exists for it. A `Transform` may assert the same statement, and that assertion
  cites its own per-quad assertor while current. If it is retracted, the row also leaves the
  current view: the store records no per-quad pack membership, so the query cannot tell the
  retracted assertion from the pack's claim. Rebuilding the graph from the pack restores it;
  per-quad membership belongs with #34's named-graph work.
- The loader writes four additional provenance quads for a single ingested graph, in the same
  commit as the data: `<graph> prov:wasAttributedTo <urn:graph:pack:<hex>>`,
  `<graph> prov:wasGeneratedBy <activity>`, `<activity> a prov:Activity`, and
  `<activity> prov:startedAtTime "<load time>"^^xsd:dateTime`. The two activity quads are per
  load, the two graph quads are per graph. There is no per-statement amplification; pack load
  stays outside the T3 write-path waiver, which remains scoped to `Transform` writes.
- Validity is open (`from: null, to: null`). Pack payloads carry no business truth interval, and
  load time is record lifetime, not validity; the load activity records the lifetime.
- The read path is: a current per-quad assertion if one exists; otherwise the graph binding, with
  the pack entity as assertor and open validity; otherwise `Uncited`. A binding-only graph
  (loaded before this decision) still cites, so existing stores and fixtures are not invalidated.
- The pack entity is the assertor because it is the only stable identity the manifest can defend.
  An installer actor awaits #64's install identity and belongs on the load activity, not on the
  statement.
