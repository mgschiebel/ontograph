# Validation: what is enforced today

This page states the service's validation surface as it exists in code, and the parts that are
**not built**. It is deliberately plain: an installer must not infer a SHACL feature or a policy the
service does not have. Sources: `docs/spec/service-spec.md` §4.4,
`GLOSSARY.md`, and the code named per row. The served tools are listed in
[tools.md](../reference/tools.md); the `urn:tg:` record and violation terms are in
[vocabulary.md](../reference/vocabulary.md).

## Enforced today

| Check | Behaviour | Source |
|---|---|---|
| **Declarations feed strict mode** | `query::declarations` collects classes and properties from `rdf:type` declarations in data graphs; strict `query` refuses a class or predicate not declared, names the term and evaluates nothing. | `query.rs`; spec §§3.2, 4.4 |
| **Undeclared terms in lenient mode** | The query answers and lists the undeclared term in `ontology_terms`; it is a disclosure, not a refusal. | `query.rs`, `tools.rs` |
| **Undeclared terms in a transform** | `PolicyChecks` checks added quads. Strict + effective `fail` rejects the whole transform with zero state; `warn` commits and records a violation; lenient commits and records a violation. | `policy.rs`; spec §4.1 |
| **A declared range is enforced at write time** | If the pack declares `rdfs:range` for a predicate, an asserted object of the wrong kind is rejected under `fail` in every mode: a literal where the range is a class, or a resource where it is a datatype. Mixed class/datatype ranges are an OWL intersection and are not checked, and `rdfs:domain` is not checked because RDF subjects are never literals — the only meaningful domain check is class membership, which is inference. The refusal names the predicate, and the batch leaves zero state. | `policy.rs`, `query.rs`; #101 W2 |
| **Malformed RDF is refused** | Pack payloads are parsed as Turtle after every size/digest is verified. A parse error is a `Verify` refusal naming the file and entry IRI; nothing is committed. | `pack.rs`; spec §4.4 |
| **Shapes are checked before the commit** | Entries with manifest `role: shapes` form the shapes graph. Valid Turtle using an unsupported SHACL construct (SHACL-SPARQL, `sh:or`, non-predicate paths, annotations outside the subset) is a `Shapes` refusal naming the shape and construct; invalid Turtle is a `Verify` refusal. Nothing is committed. | `validation.rs`, `pack.rs`; spec §4.4; #44 |
| **The batch is validated under the subset** | The supported constraints are `sh:targetClass`, `sh:targetNode`, `sh:property`, `sh:path` (predicate paths), `sh:datatype`, `sh:class`, `sh:nodeKind`, `sh:minCount`, `sh:maxCount`, `sh:pattern`, `sh:in`, `sh:closed`, `sh:ignoredProperties`, `sh:severity`. A violation is an install refusal under `fail` and names the shape, path, focus node, value and component. | `validation.rs`, `pack.rs`; #44 |
| **The violation policy is per installation** | `install --policy fail|warn|quarantine` (default `fail`). `fail` refuses a violating install; `warn` installs it, records each violation on the pack activity and reports `validation: violations`; `quarantine` refuses the install. A transform request is bounded by that floor (`fail` cannot be relaxed; `warn` permits `fail`/`warn`; `quarantine` permits any). The effective policy is recorded on the activity and the installation policy is reported in discover. | `install.rs`, `policy.rs`, `tools.rs`; #54 |
| **Transforms validate the batch and its graph** | Before commit, the batch is validated against `urn:graph:shapes` together with the current data. `fail` rejects with zero state, `warn` commits and records, `quarantine` commits zero target-graph quads and writes the batch and violations to `urn:graph:quarantine`, which no default read sees. | `policy.rs`, `transform.rs`; #54 |
| **Validation state is disclosed, not assumed** | No `role: shapes` entry means `validation: "unvalidated"`; shapes with zero violations means `"validated"`. The state is written to `pack.json` and reported by the install report and `server/discover`. A bare `sh:NodeShape` triple is not a result. | `discover.rs`, `install.rs`, `pack.rs`; spec §4.4; #44 |
| **Non-Turtle media is refused** | `mediaType` must be `text/turtle`; anything else is `UnsupportedMediaType` and the bytes are never parsed. | `pack.rs` |
| **Pack integrity is verified before parse** | Path safety, size and SHA-256 for every entry, imports mapped only to entries or refusals, cycle detection, one commit, post-store check. | `pack.rs`; spec §2.2 |
| **Uncited data is refused, not invented** | A query or describe fact that cannot resolve a citation (no pack binding and no current per-quad assertion) is `Refused`, never an `ok` with a fabricated graph or digest. | `query.rs`, `describe.rs`; ADR-0004 |

The install report and `server/discover` report the same state. With no shapes entry, the state
is `validation: "unvalidated"` even when the graph is non-empty; with shapes, a zero-violation
batch is `"validated"`, and a `warn` install of a violating batch is `"violations"`. A violating
batch under `fail` or `quarantine` is refused, so no store is swapped in.

Validation runs over the single default data graph; shapes live in `urn:graph:shapes`, and
`urn:graph:quarantine` (transform quarantine) and `urn:graph:provenance` are service graphs no
default read sees. Graph boundaries arrive with attach sets (#86): a read names its graphs and sees only their union.

## Not built

| Not built | What that means | Ticket |
|---|---|---|
| **SHACL beyond the subset** | SHACL-SPARQL, SHACL 1.2, non-predicate paths (inverse, sequence, alternative, zero-or-more) and constraints outside §4.4's list are refused at load, not ignored. The `validate` tool named in the spec's eight-tool list is **not served**: validation runs at install and inside `transform`. | #44 |
| **Reading quarantine** | `urn:graph:quarantine` is written but the bounded query subset has no `GRAPH` clause, so there is no query path to read it back; default reads never see it. | #86 |
| **Per-graph validation** | Validation is install-time over the batch against `urn:graph:shapes`; reads are graph-scoped (#86), but validation is not yet run per attached graph. | #86, #33 |
| **A validation pass for the ADR-0005 criterion** | The Transform writes one `urn:tg:validFrom`, at most one `urn:tg:validTo` and one `urn:tg:extractionTrust` per assertion, and does not check that `validTo >= validFrom`, that an approval object resolves, or that a client-supplied assertion follows the rule. The criterion is a future validation hook (#54 policy, #44 shapes), not an enforced gate today. | #44/#54 |
| **Pack-build tooling** | There is no `pack build`, manifest generator or licence checker. Digests and sizes are computed by hand or by your own script; the loader only type-checks the licence field and flags unknown ids as accepted-unverified (#83). | — |

None of the missing items may be documented as available. An installer that needs a constraint
outside the subset, or a per-batch policy, needs a separate tool; the service refuses shapes it
cannot check rather than loading them inert.

## What an author should do instead

- Declare every class and property your strict queries use; see
  [schema-authoring.md](schema-authoring.md#what-strict-mode-counts-as-a-declaration).
- Pin every byte and keep the manifest's digest, size and path correct; see
  [pack-authoring.md](pack-authoring.md).
- Treat extraction trust and validity as the uncertainty carriers. There is no confidence score,
  and no policy mode reads one.
- If you need a violation policy the service does not have, keep it outside the service and do not
  describe it as a service guarantee.
