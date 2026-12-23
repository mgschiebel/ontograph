# Ontograph

Ontograph is a local MCP service that owns an RDF graph and answers agent queries from it with
citations. It loads a digest-pinned ontology pack, serves six tools over newline-delimited
JSON-RPC on stdio, and discloses the pack, counts and policies in `server/discover`.

A prebuilt static-musl binary and a self-contained tarball (binary, licence, `Containerfile`,
example pack) are attached to each GitHub Release; the instructions below build from source.

## Status and limits (0.2.0)

- **Local and single-user.** stdio, or Streamable HTTP bound to loopback only. There is no TLS,
  no authentication and no remote claim; same-uid access is the trust boundary.
- **No sessions; `initialize` is fallback compatibility.** `server/discover` then `tools/list` is
  the path a `2026-07-28` client takes (OpenCode 2.6.6 does, with no handshake). A client whose
  `discover` yields nothing usable falls back to `initialize`; it is answered with `2025-11-25` or
  `2025-06-18`, never the native revision, which such a client silently rejects. No session
  either way.
- **Writes are opt-in.** `transform` refuses until the installation enables it (`install --writes
  enabled`, recorded and advertised). Every installation is `strict`: undeclared terms and a
  wrong-kind object against a declared `rdfs:range` reject the whole batch with zero state.
- **No logs.** Failures go to stderr; there is nothing to rotate yet.
- **Unbounded history.** Commit history and provenance are retained indefinitely; a pinned read is
  a linear pass over the provenance graph (about 20 ms per 100 commits on the development host).
- **One coordinator per store.** A second process joins the owner over the runtime socket.
- **Licensed AGPL-3.0-only.** Running a modified copy as a network service requires offering its
  source under the same licence.
- The example pack is published as `graph-rag-minimal-pack` (a pre-rename artefact name).

## First ten minutes

Run everything from the repository root. The store is a directory; `/tmp` is disposable.

```sh
cargo build --locked --bin ontograph
```

### 1. Install the example pack

```sh
rm -rf /tmp/ontograph-quickstart
./target/debug/ontograph install /tmp/ontograph-quickstart docs/examples/minimal-pack
```

Expected stdout — one JSON report (one line on the wire, wrapped here):

```json
{"counts":{"classes":6,"edges":27,"nodes":26,"properties":14},"manifest":{"accepted_unverified":[],"verified":["origin","license","publisherVersion","role"]},"pack":{"digest":"sha256:90a6aa73b11b2ccc889f752851ab4d2a5902a86638e6ef53a2b5a019e24a3df1","id":"graph-rag-minimal-pack","version":"1"},"refusals":[{"iri":"https://schema.org/version/30.1/schemaorg-current-https.ttl","reason":"living vocabulary not pinned by this example; the loader maps the owl:imports edge to this refusal instead of fetching it"}],"validation":"unvalidated"}
```

`pack.digest` is the SHA-256 of `manifest.json`; `counts` is the installed graph;
`validation` is `unvalidated` because this pack has no `role: shapes` entry. Add one and the
install validates the batch against the supported SHACL subset before the single commit; a passing
batch is `validated`, a violating batch is refused.

### 2. Discover, then ask

There is no session and no `initialize` handshake on this path. Start the service on the store and
send one JSON object per line; it replies one line per request, in order. This block is the whole
walkthrough after install:

```sh
./target/debug/ontograph /tmp/ontograph-quickstart <<'EOF'
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"query","arguments":{"sparql":"SELECT ?class ?kind WHERE { ?class a ?kind . FILTER (?kind = <http://www.w3.org/2002/07/owl#Class> || ?kind = <http://www.w3.org/2000/01/rdf-schema#Class>) } LIMIT 100"}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"describe","arguments":{"iri":"https://example.org/minimal-pack#Component"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"query","arguments":{"sparql":"SELECT ?label WHERE { <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> ?label }"}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"explain","arguments":{"from":"https://example.org/minimal-pack#alpha"}}}
EOF
```

The replies below are abridged for width as noted; [the transcript](docs/quickstart/transcript.txt)
holds the exact wire frames.

**id 1 — `server/discover`.** The mandatory first call. Excerpt: `instructions`, `limits` and the
`tools` array are omitted.

```json
{
  "supportedVersions": ["2026-07-28"],
  "capabilities": {"tools": {}},
  "ttlMs": 60000,
  "cacheScope": "public",
  "resultType": "complete",
  "_meta": {"ontograph/manifest": {
    "pack": {"id": "graph-rag-minimal-pack", "version": "1", "digest": "sha256:90a6aa73b11b2ccc889f752851ab4d2a5902a86638e6ef53a2b5a019e24a3df1"},
    "counts": {"classes": 6, "properties": 14, "nodes": 26, "edges": 27},
    "policies": {"mode": "strict", "writes": "disabled", "undeclared_terms": "refused"},
    "capabilities": {"as_of": true, "trace": true, "transform": false},
    "validation": "unvalidated"
  }}
}
```

The pack is **strict**: a query naming a term the pack does not declare is refused before
evaluation, and the offending term is named.

**id 2 — explore the vocabulary.** `discover` tells a client to `describe` a class but gives only
counts, not the class IRIs. This bounded query lists the declared classes without a new tool. It
is strict-safe because `rdf:type`, `rdfs:Class` and `owl:Class` are builtin; the only data term is
the variable.

```sparql
SELECT ?class ?kind WHERE {
  ?class a ?kind .
  FILTER (?kind = <http://www.w3.org/2002/07/owl#Class>
       || ?kind = <http://www.w3.org/2000/01/rdf-schema#Class>)
} LIMIT 100
```

Expected reply (`status` and fact exact; the `citations`, `path` and `ontology_terms` keys are
omitted here — one graph-level citation, empty `path`, empty `ontology_terms` on the wire):

```json
{
  "status": "ok",
  "facts": [{"text": "?class = <https://example.org/minimal-pack#Component> ; ?kind = <http://www.w3.org/2002/07/owl#Class>", "extractionTrust": "curated"}],
  "completeness": {"returned": 1, "offset": 0, "total_matches": 1, "remaining": 0, "complete": true}
}
```

To list properties instead, replace the two class kinds in the `FILTER` with
`<http://www.w3.org/2002/07/owl#ObjectProperty>` and
`<http://www.w3.org/2002/07/owl#DatatypeProperty>`; the example pack answers with `dependsOn`
(ObjectProperty) and `hasLabel` (DatatypeProperty). Do not reach for `DISTINCT` or `COUNT`: they
are outside the bounded subset.

**id 3 — `describe` one class.** One fact per instance, plus the graph-level pack citation.
Abridged: the first of three facts is shown (`beta` and `gamma` are the other two); the one
citation and empty `path` are omitted.

```json
{
  "status": "ok",
  "facts": [{"text": "<https://example.org/minimal-pack#alpha> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://example.org/minimal-pack#Component> ; <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn> <https://example.org/minimal-pack#beta> ; <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> \"alpha\"", "extractionTrust": "curated"}],
  "ontology_terms": ["http://www.w3.org/1999/02/22-rdf-syntax-ns#type", "https://example.org/minimal-pack#dependsOn", "https://example.org/minimal-pack#hasLabel"],
  "completeness": {"returned": 3, "offset": 0, "total_matches": 3, "remaining": 0, "complete": true}
}
```

**id 4 — `query` a competency question.** "What is `alpha` called?" The term is declared, so
strict mode answers; an undeclared term would be `refused` with the offending IRI in
`ontology_terms`. Abridged: the one graph-level citation, empty `path` and empty `ontology_terms`
are omitted.

```json
{
  "status": "ok",
  "facts": [{"text": "?label = \"alpha\"", "extractionTrust": "curated"}],
  "completeness": {"returned": 1, "offset": 0, "total_matches": 1, "remaining": 0, "complete": true}
}
```

**id 5 — `explain` a path.** `explain` takes exactly one of `iri` or `from`. With `from`, it
returns the same walk as `trace`, each path entry carrying its own citation. Expected reply
(status and path exact; two citations, one per entry, and empty `ontology_terms` omitted):

```json
{
  "status": "ok",
  "facts": [],
  "path": [
    "<https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn> <https://example.org/minimal-pack#beta>",
    "<https://example.org/minimal-pack#beta> <https://example.org/minimal-pack#dependsOn> <https://example.org/minimal-pack#gamma>"
  ],
  "completeness": {"returned": 2, "offset": 0, "total_matches": 2, "remaining": 0, "complete": true}
}
```

`explain` with `iri` explains managed per-quad assertions. This pack's bulk data has no assertion
nodes: its provenance is the graph binding (ADR-0004), so `{"iri": "...alpha"}` is `no_results`
here. The path form above is the explanation this pack supports today.

## Connect a harness

See [docs/quickstart/harness-config.md](docs/quickstart/harness-config.md) for a stdio MCP
config block. `tools/call` results carry MCP's carrier alongside the envelope, not instead of it:
the six envelope fields (`status`, `facts`, `citations`, `path`, `ontology_terms`,
`completeness`) stay at the top level of `result`, `content` is one
`{"type": "text", "text": "<envelope JSON>"}` block, and `structuredContent` is the same envelope
object. A plain client reads the top level; a harness that expects the standard carrier reads
`content`/`structuredContent`. A refusal is still a result (`status: "refused"`, no `isError`); a
genuine fault stays a JSON-RPC error frame. Tools are listed through `tools/list`, which is all a
`2026-07-28` client needs (OpenCode 2.6.6 lists the six tools and never handshakes). `initialize`
is answered only as the legacy fallback, with `2025-11-25` or `2025-06-18`, so a client whose
`discover` returns nothing usable still attaches instead of dying.

## Tests

```sh
cargo test --locked                                          # workspace suite
cargo test --locked --manifest-path eval/Cargo.toml          # evaluation harness
cargo test --locked --manifest-path testpack/Cargo.toml      # pack/fixture generator
scripts/check-static-musl.sh                                 # T1 size + purity gate
scripts/build-image.sh && scripts/smoke-image.sh             # needs podman or docker
```

The suite is offline-capable; the network-masking test needs `unshare -r -n -m` and skips with a
message where the host forbids unprivileged user namespaces. CI runs the four jobs in
`.github/workflows/ci.yml`. See [CONTRIBUTING.md](CONTRIBUTING.md) before changing behaviour: the
reference pages in `docs/reference/` are contracts, pinned by `crates/ontograph/tests/docs_contract.rs`.

## Reference

- [Reference index](docs/reference/README.md): [discover](docs/reference/discover.md),
  [tools](docs/reference/tools.md), [SPARQL subset](docs/reference/sparql-subset.md),
  [vocabulary](docs/reference/vocabulary.md), [graph model](docs/reference/graph-model.md),
  [failures](docs/reference/failures.md).
- [Pack authoring](docs/guides/pack-authoring.md),
  [schema authoring](docs/guides/schema-authoring.md),
  [validation](docs/guides/validation.md).
- [Operator manual](docs/operator/manual.md): install, upgrade, rollback, configuration, limits,
  environment assumptions and troubleshooting, with a
  [recorded transcript](docs/operator/transcript.txt).
- [Release image](docs/operator/image.md): build, run, size/TLS record and container limits.
- Internals: [service spec](docs/spec/service-spec.md),
  [ADR-0004 (bulk pack citations)](docs/adr/0004-pack-data-citations.md),
  [ADR-0009 (schema as a bounded-context graph)](docs/adr/0009-schema-as-bounded-context-graph.md),
  [GLOSSARY](GLOSSARY.md).

## Licence

ontograph is licensed under the **GNU Affero General Public License v3.0 only** (`AGPL-3.0-only`);
the full text is [`LICENSE`](LICENSE). Anyone who runs a modified copy as a network service must
offer that copy's source under the same licence.

Vendored code keeps its own licence: `vendor/oxigraph/` is a modified Oxigraph 0.5.14 fork under
MIT OR Apache-2.0. See [`NOTICE`](NOTICE) for the attribution and the changes.
