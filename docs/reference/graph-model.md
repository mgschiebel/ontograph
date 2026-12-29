# Graph model

An assertion is the unit of content. Nothing the service manages is deleted: time, trust and
provenance are recorded beside the statement, and a read folds them at the read time. Sources are
`docs/spec/service-spec.md` §§2.2–2.4, `docs/adr/0003-assertion-identity.md`,
`docs/adr/0004-pack-data-citations.md`, `docs/adr/0005-service-vocabulary.md`, and `GLOSSARY.md`.

## Assertion

A stored RDF statement together with its graph, provenance and validity interval. It is never
deleted; a correction is another assertion or a modification annotation. Source: `GLOSSARY.md`
*Assertion*; spec §2.3; ADR-0003.

## Assertion IRI

The stable identity of an assertion: `urn:assertion:<ULID>`, minted once and independent of the
statement's subject, predicate, object and graph. Citations and `trace` name it. Source:
`GLOSSARY.md` *Assertion IRI*; ADR-0003.

## Modification annotation

A dated Transform activity in `urn:graph:provenance` that asserts, retracts or reverses an
assertion. Its entries are immutable. A retraction adds `prov:invalidated`; a reverse adds
`prov:generated`; a data quad is never deleted. The state at a read time is the latest applicable
entry by `since`, ties broken by commit order. Source: `GLOSSARY.md` *Modification annotation*;
ADR-0003; spec §4.1.

## Current

An assertion whose latest applicable modification annotation at the read time is an assert or a
reverse, not a retraction. `query` and `describe` read only current assertions; `trace` still
reports a retracted edge and marks it. Source: `GLOSSARY.md` *Current*; ADR-0003; spec §3.3.

## Stale

Closing an assertion's validity interval does not retract it. A lapsed assertion (`validTo` passed,
not retracted) is still current, so it **stays in `query`'s view**, and its fact text is marked
`[stale: validity closed]`; a fact whose `validFrom` is still in the future is marked
`[stale: not yet valid]` (`query_response` in `src/tools.rs`). `trace` likewise keeps a stale
edge in the path and marks it, and marks a retracted edge separately. Source: `src/tools.rs`,
`src/trace.rs`; ADR-0005 decision 2; spec §3.3.

`current` and `not stale` are different predicates. *Current* is the modification-annotation fold
(assert/reverse versus retraction); *stale* is the truth interval (`urn:tg:validFrom`/`validTo`).
An assertion can be current and stale at once, which is exactly the lapsed case `query` reports.

## Validity interval

The interval during which an assertion is claimed true, carried on the **assertion statement** as
`urn:tg:validFrom` and optionally `urn:tg:validTo`, both `xsd:dateTime`. An absent `validTo` means
open-ended. This is the truth interval, distinct from record lifetime, which the activity keeps.
Source: `GLOSSARY.md` *Validity interval*; ADR-0005 decisions 2 and 4; spec §2.3.

## Extraction trust

Whether an assertion's content is `curated` or `machine-extracted`, carried as one
`urn:tg:extractionTrust` literal on the assertion statement. Bulk pack data has no per-quad
assertion (ADR-0004), so its trust rides on the graph binding and defaults to `curated`. A fact
aggregated from several statements is `machine-extracted` if any constituent is. There is no
confidence score. Source: `GLOSSARY.md` *Extraction trust*; ADR-0005 decisions 4 and 5; spec
§2.3, §3.3.

## Approval

A dated assertion that something is accepted. It is written as a `urn:tg:approves` data quad in
the graph it asserts into, with its reified `rdf:Statement` in `urn:graph:provenance` like every
other assertion. Its object is the approved assertion IRI; the asserting actor is
`prov:wasAttributedTo`; its validity interval is dated on its own statement. It is separable from
the approved record and independently retractable, and it is never a field on a Transform.
Source: `GLOSSARY.md` *Approval*; ADR-0005 decision 3; spec §2.3.

> The spec §2.3 table's shorthand "its own assertion in `urn:graph:provenance`" names the reified
> statement; ADR-0005 decision 3 places the data quad in the graph it asserts into. This page
> follows the ADR.

## Provenance

Who asserted or derived an assertion, from what, and when. PROV-O shapes it: activities in
`urn:graph:provenance` carry `prov:wasAssociatedWith` (actor), `prov:startedAtTime`,
`prov:generated` / `prov:invalidated`, and each statement carries `prov:wasAttributedTo` and
`prov:wasGeneratedBy`. Source: `GLOSSARY.md` *Provenance*; ADR-0003; spec §2.3.

## Pack binding

The metadata statement recording which pack digest an ingested graph was loaded under. The graph
name is linked by `prov:wasDerivedFrom` to a content-addressed pack entity
`urn:graph:pack:<sha256 hex>` whose `prov:value` is `sha256:<hex>`. It is written in the same
commit as the data. The RDF default graph is named `urn:graph:default` in bindings and citations.
The binding is **per graph** (#101 W8): `install --graph <iri>` writes the same
`prov:wasDerivedFrom` / `prov:value` metadata about that graph IRI instead of
`urn:graph:default`, so a store carries one binding per seeded graph (reported by `discover` under
`graphs.installed`). The binding is the **seed** identity of the graph and is never rewritten by a
write. A later
transform is a delta: each asserted quad gains an assertion IRI and a modification annotation, and
the head version advances. So a store is the seed digest plus the head plus the transform history;
reinstalling the same pack is idempotent and preserves the deltas, and a different digest for the
same graph is refused rather than merged.

Source: `GLOSSARY.md` *Graph binding*, *Pack digest*, *Default graph*; ADR-0002; ADR-0003; ADR-0004.

## Citations

Every returned fact or path entry carries a citation:

```
{ graph, assertor, validity: { from, to }, packDigest, extractionTrust }
```

A current per-quad assertion is preferred; otherwise the citation comes from the graph's pack
binding, where the assertor is the pack entity and validity is open (ADR-0004). A graph with no
binding but a current per-quad assertion cites that assertion with `packDigest: null`: there is no
pack digest to claim. A citation that
would cover statements with different extraction trusts is split per distinct trust; a curated
citation never stands in for extracted data. Source: `GLOSSARY.md` *Assertor*, *Pack citation*;
ADR-0004; ADR-0005 decision 5; spec §3.3.
