# Reference

Normative reference for the graph-rag service. These pages describe what the service does today;
they are checked by `crates/graph-rag/tests/docs_contract.rs` so they cannot drift from the code
without a failing test.

- [Graph model](graph-model.md) — assertion, assertion IRI, modification annotation, current,
  validity interval, extraction trust, approval, provenance, pack binding, citations.
- [Vocabulary](vocabulary.md) — the `urn:tg:` service terms, the frozen/living/minted split, and
  cross-graph mapping anchors.
- [Tools](tools.md) — the served tools, their arguments, the §3.3 envelope, statuses and
  pagination.
- [Discover](discover.md) — the `server/discover` result and manifest fields.
- [Failures](failures.md) — refusal, protocol fault, `no_results` and `no_path`, with the
  corrective hint each carries.

Sources: `docs/spec/service-spec.md`, `docs/adr/0001..0005`, `GLOSSARY.md`, and the served code.
Where this page and an ADR disagree, the ADR wins and the disagreement is reported against #80
rather than hidden here.
