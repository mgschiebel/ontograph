# Vocabulary

The rule is **ship the frozen, pin the living, mint only the gap** (`GLOSSARY.md`; spec §2.2).
The service's own namespace is `urn:tg:`, unversioned. Source: ADR-0005.

## Frozen vocabulary

RDFS, OWL 2, SKOS, SHACL, PROV-O and DCMI are embedded as a label table. They are unchanged since
2009–2017 and safe to ship; nothing is fetched. Source: `GLOSSARY.md` *Frozen vocabulary*; spec
§2.2.

## Living vocabulary

A vocabulary that still changes (schema.org is the case in point) is referenced only as a pinned
reference: digest, size, origin, licence and publisher version. It is loaded from the pack and
never fetched at query time. Source: `GLOSSARY.md` *Living vocabulary*, *Pinned reference*; spec
§2.2.

## Minted service terms

The namespace is `urn:tg:`, unversioned, and these are identifiers, not dereferenceable documents:
there is no host, no SSRF surface and no fetch at query time. A breaking change adds `urn:tg:v2:`
terms alongside; it never retracts `urn:tg:` ones. Exactly three semantic terms are minted —
approval, validity, extraction trust — and no more (spec §2.3). The Transform record fields and
the violation record below sit in the same namespace but are record fields, not additional
semantic terms. Source: ADR-0005 decisions 1–4; `GLOSSARY.md` *Validity interval*, *Approval*,
*Extraction trust*.

<!-- docs-contract:urn-tg-terms -->
urn:tg:approves
urn:tg:validFrom
urn:tg:validTo
urn:tg:extractionTrust
urn:tg:clientId
urn:tg:baseVersion
urn:tg:headVersion
urn:tg:policy
urn:tg:assertCount
urn:tg:retractCount
urn:tg:violation
urn:tg:shape
urn:tg:detail
urn:tg:Violation
<!-- /docs-contract:urn-tg-terms -->

| IRI | Kind | What it does |
|---|---|---|
| `urn:tg:approves` | semantic | Approval predicate; object is the approved assertion IRI, carried by its own dated assertion. |
| `urn:tg:validFrom` | semantic | Truth interval start, `xsd:dateTime`, on the assertion statement. |
| `urn:tg:validTo` | semantic | Truth interval end, `xsd:dateTime`, optional; absent means open-ended. |
| `urn:tg:extractionTrust` | semantic | One literal per assertion: `"curated"` or `"machine-extracted"`. |
| `urn:tg:clientId` | record | Client-supplied idempotency key on the Transform activity. |
| `urn:tg:baseVersion` | record | Commit version the Transform was based on, on the activity. |
| `urn:skolem:<entry sha256>:<n>` | minted | A blank node's identity at ingest (#82): `n` is its first occurrence in the pinned entry bytes. Deterministic for those bytes; not a semantic term. |
| `urn:tg:headVersion` | record | Commit version this activity's commit produced, on a Transform activity and on the pack-load activity (#56). |
| `urn:tg:policy` | record | Effective transform violation policy, `"fail"`, `"warn"` or `"quarantine"`, after the installation floor is applied. |
| `urn:tg:assertCount` | record | Number of asserted quads in the Transform. |
| `urn:tg:retractCount` | record | Number of retracted assertions in the Transform. |
| `urn:tg:violation` | record | Link from the activity to a recorded policy violation. |
| `urn:tg:shape` | record | Shape/rule name on a recorded violation. |
| `urn:tg:detail` | record | Human-readable detail on a recorded violation. |
| `urn:tg:Violation` | record | Class of a recorded policy violation. |

The service treats all of these as declared in every policy mode, so a strict install can still
write and trace its own approval, validity and trust (ADR-0005 decision 6).

## Cross-graph mapping anchors

`skos:exactMatch` and `owl:sameAs` are **claims**, not joins. They are ordinary asserted quads:
they carry the same provenance, validity interval and extraction trust as any other assertion,
and they are only as trustworthy as the digest-pinned graph that asserts them. The service never
fetches either IRI at query time and never resolves a mapping against the network; a mapping is
usable only when it is already in an installed pack snapshot. `owl:sameAs` is not a merge tool
(spec §2.1): both IRIs remain, and the link is evidence, not replacement. Source: spec §§2.1–2.2;
`GLOSSARY.md` *Pinned reference*, *Pack*; research #22 `owl:sameAs` discipline.
