# Validation: what is enforced today

This page states the service's validation surface as it exists in code, and the parts that are
**not built**. It is deliberately plain: an installer must not infer a SHACL engine, a quarantine
state or a violation policy the service does not have. Sources: `docs/spec/service-spec.md` §4.4,
`GLOSSARY.md`, and the code named per row. The served tools are listed in
[tools.md](../reference/tools.md); the `urn:tg:` record and violation terms are in
[vocabulary.md](../reference/vocabulary.md).

## Enforced today

| Check | Behaviour | Source |
|---|---|---|
| **Declarations feed strict mode** | `query::declarations` collects classes and properties from `rdf:type` declarations in data graphs; strict `query` refuses a class or predicate not declared, names the term and evaluates nothing. | `query.rs`; spec §§3.2, 4.4 |
| **Undeclared terms in lenient mode** | The query answers and lists the undeclared term in `ontology_terms`; it is a disclosure, not a refusal. | `query.rs`, `tools.rs` |
| **Undeclared terms in a transform** | `DeclaredTerms` checks added quads. Strict + policy `fail` rejects the whole transform with zero state; `warn` commits and records a violation; lenient commits and records a violation. | `policy.rs`; spec §4.1 |
| **Malformed RDF is refused** | Pack payloads are parsed as Turtle after every size/digest is verified. A parse error is a `Verify` refusal naming the file and entry IRI; nothing is committed. | `pack.rs`; spec §4.4 |
| **Malformed shapes are refused as malformed Turtle** | A shapes payload is just a Turtle entry. Invalid Turtle in it is refused at load. A syntactically valid SHACL document is **not** checked for SHACL well-formedness or conformance, because no SHACL engine is linked. | `pack.rs`; #44 |
| **Non-Turtle media is refused** | `mediaType` must be `text/turtle`; anything else is `UnsupportedMediaType` and the bytes are never parsed. | `pack.rs` |
| **Pack integrity is verified before parse** | Path safety, size and SHA-256 for every entry, imports mapped only to entries or refusals, cycle detection, one commit, post-store check. | `pack.rs`; spec §2.2 |
| **A shape triple does not make an install validated** | `Validation::Unvalidated` is emitted by discover and the install report whether or not the pack contains `sh:NodeShape`; the validated state is unreachable until a validation pass exists. | `discover.rs`, `install.rs`, `disclosure.rs`; spec §4.4; #44 |
| **Uncited data is refused, not invented** | A query or describe fact that cannot resolve a citation (no pack binding and no current per-quad assertion) is `Refused`, never an `ok` with a fabricated graph or digest. | `query.rs`, `describe.rs`; ADR-0004 |

The install report and `server/discover` both report `validation: "unvalidated"` for a pack with
shapes and for a pack without them. This is intentional disclosure, not a defect in the report.

## Not built

| Not built | What that means | Ticket |
|---|---|---|
| **Full SHACL** | No SHACL parser or validation engine is present. `sh:NodeShape`, `sh:minCount` and the rest load as ordinary triples. The `validate` tool named in the spec's eight-tool list is **not served**. | #44 |
| **Quarantine** | There is no quarantine state and no policy that writes one. `transform` accepts only `"fail"` and `"warn"`; any other policy value, including `"quarantine"`, is refused as unsupported. | #44/#54 |
| **Violation policy beyond fail/warn** | `fail` rejects the whole transform; `warn` commits and records a violation. There is no soft-fail, per-statement quarantine, approval gate or automatic remediation. | #54 |
| **A validation pass for the ADR-0005 criterion** | The Transform writes one `urn:tg:validFrom`, at most one `urn:tg:validTo` and one `urn:tg:extractionTrust` per assertion, and does not check that `validTo >= validFrom`, that an approval object resolves, or that a client-supplied assertion follows the rule. The criterion is a future validation hook (#54 policy, #44 shapes), not an enforced gate today. | #44/#54 |
| **Refusal semantics for an unused entry** | The loader skips a listed refusal when an import names it, and accepts an unused refusal. Whether an unused refusal should be an error is open. | #33/#49 |
| **Pack-build tooling** | There is no `pack build`, manifest generator or licence checker. Digests and sizes are computed by hand or by your own script. | — |

None of the missing items may be documented as available. An installer that needs conformance
checking today needs a separate tool; the service will load the shapes and still disclose
`unvalidated`.

## What an author should do instead

- Declare every class and property your strict queries use; see
  [schema-authoring.md](schema-authoring.md#what-strict-mode-counts-as-a-declaration).
- Pin every byte and keep the manifest's digest, size and path correct; see
  [pack-authoring.md](pack-authoring.md).
- Treat extraction trust and validity as the uncertainty carriers. There is no confidence score,
  and no policy mode reads one.
- If you need a violation policy the service does not have, keep it outside the service and do not
  describe it as a service guarantee.
