# ADR-0005 — Service vocabulary: one unversioned `urn:tg:` namespace, three minted terms

Status: accepted (2026-12-13), closes #32.

## Context

§2.2 allows **exactly three** service-minted terms — approval, validity, extraction trust (#6
supersedes #28's "12–20 terms") — and §4.3 left their IRIs and shapes `UNRESOLVED`. #30 had already
fixed the `urn:tg:` Transform record fields, so the namespace existed in code and in tests before the
three semantic terms had a shape. Meanwhile the build surfaced a concrete defect: `transform::commit`
wrote the truth interval on the **activity**, while `citation_for` read it from the **assertion
statement**, so every service-written fact looked open-ended and stale-by-validity was unreachable on
the service's own data. The choice is hard to reverse once external graphs carry these terms.

## Decision

1. **Namespace: `urn:tg:`, unversioned.** These are identifiers, not documents; nothing dereferences
   them, so there is no host to run, no SSRF surface and no fetch at query time (§2.2's whole posture).
   A breaking change adds `urn:tg:v2:` terms alongside; it never retracts `urn:tg:` ones.
2. **Validity lives on the assertion statement.** `urn:tg:validFrom` and `urn:tg:validTo`, `xsd:dateTime`,
   on `urn:assertion:<ULID>` — the same node ADR-0003 already reifies and citations already read. The
   activity keeps record lifetime only. Absent `validTo` = open-ended.
3. **Approval is its own assertion.** `urn:tg:approves` data quad in the graph it asserts into (the
   default graph unless a named one is given), with its reified `rdf:Statement` in
   `urn:graph:provenance` like every other assertion (ADR-0003); object = the approved assertion IRI,
   with `prov:wasAttributedTo` actor and a dated interval on that statement. Its citation comes from
   the data graph's binding, never borrowed from the approved assertion. It reuses the assertion model
   literally (#8: "a dated assertion by an actor that something is accepted"), stays separable from the
   approved record, and is independently retractable. PROV-O has no approval predicate (#28), which is
   why this term is minted.
4. **Extraction trust is one literal per assertion, and rides on the graph binding for bulk pack data.**
   `urn:tg:extractionTrust`, closed vocabulary `"curated"` / `"machine-extracted"`. ADR-0004 gives pack
   data a graph binding and no per-quad assertion, so a pack fact's trust is recorded on that binding and
   defaults to `curated`; a transform-written assertion carries its own literal. Every citation carries
   `extractionTrust` beside `graph`/`assertor`/`validity`/`packDigest`, so `trace` — which returns paths and
   citations, not facts — exposes trust per cited edge without a new payload. No confidence score exists (§3.3, #8).

5. **Aggregation is conservative, and citations split on trust.** When one result fact is
   aggregated from statements with different trusts (`describe` builds a fact per instance), the fact
   carries `machine-extracted` if **any** constituent statement is — never under-reporting extraction.
   A citation that would cover statements with different trusts is split into one citation per
   distinct trust rather than inheriting the first statement's. Decided 2026-12-13 during #62 review.

6. **Service terms are sanctioned in every policy mode.** `query::declarations()` treats the
   `urn:tg:` service predicates and `urn:tg:Violation` as declared regardless of policy mode — a
   strict install must still be able to write and trace its own approval, validity and trust. The
   residual risk is client data asserting a service predicate with a bogus object; ADR-0005's
   validation criterion below is where that is caught (#54 policy, #44 SHACL), not policy mode.
   Decided 2026-12-13 during the batch-2 review.

Validation criterion (fixed here, enforced later): exactly one `urn:tg:validFrom`, at most one
`urn:tg:validTo` ≥ `validFrom`, exactly one `urn:tg:extractionTrust` from the closed pair, and every
`urn:tg:approves` object resolves to an existing assertion IRI. Violations are policy violations (#54)
and, with shapes supplied, SHACL validation failures (#44).

## Consequences

- `transform::commit` must also write `validFrom`/`validTo` on the statement, fixing the write/read
  divergence; #61 (validity intervals) and #60 (approval assertion) build on this shape.
- `query`'s citation path already reads the statement, so it needs no change; `trace`'s staleness key
  becomes reachable on service-written data.
- `extractionTrust` stops being a constant: pack rows are `curated`, and #62 (extraction trust) is the
  ticket that makes a transform declare otherwise.
- The three terms are now the whole service vocabulary; adding a fourth requires reopening this ADR,
  not a code change.

## Alternatives rejected

- **Versioned `urn:tg:v1:` now.** Rewrites constants, transform records and tests already in the tree
  for no interoperability gain; versioning exists to survive a change, which can be added when one comes.
- **A resolvable `https://` namespace.** Buys documentation at the cost of a fetchable host and an SSRF
  surface the spec spends §2.2 avoiding.
- **Validity on the activity (the current write path).** Citations read the statement; two carriers can
  disagree, and today they already do.
- **Approval as a predicate on the approved assertion.** Mutates the approved record and makes approval
  inseparable and un-retractable on its own.
- **IRI-valued trust.** Two more vocabulary terms for a value the envelope serialises as a string anyway.
