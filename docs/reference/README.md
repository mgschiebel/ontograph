# Reference

Normative reference for the ontograph service. These pages describe what the service does today.
`crates/ontograph/tests/docs_contract.rs` pins the parts a client would break on: the served tool
set, the response envelope keys, the status tokens, and the `urn:tg:` terms a transform writes;
`crates/ontograph/tests/subset_contract.rs` runs one probe per row of the SPARQL subset page. Those
drift only when a test fails. The rest of the prose — the manifest field table, the tool
argument tables, the hint strings and the narrative — is descriptive and reviewed by hand, not
machine-checked.

- [Graph model](graph-model.md) — assertion, assertion IRI, modification annotation, current,
  validity interval, extraction trust, approval, provenance, pack binding, citations.
- [Vocabulary](vocabulary.md) — the `urn:tg:` service terms, the frozen/living/minted split, and
  cross-graph mapping anchors.
- [Tools](tools.md) — the served tools, their arguments, the §3.3 envelope, statuses and
  pagination.
- [SPARQL subset](sparql-subset.md) — every query construct that is supported or refused by name,
  with the hint a refusal carries.
- [Discover](discover.md) — the `server/discover` result and manifest fields.
- [Failures](failures.md) — refusal, protocol fault, `no_results` and `no_path`, with the
  corrective hint each carries.

Sources: `docs/spec/service-spec.md`, `docs/adr/0001..0005`, `GLOSSARY.md`, and the served code.
Where this page and an ADR disagree, the ADR wins and the disagreement is reported against #80
rather than hidden here.
