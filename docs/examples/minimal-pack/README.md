# Minimal pack example

A working pack for the guides: one class, two properties and three instances, with the manifest's
SHA-256 and byte count computed from the payload actually in this directory. Use it as the
smallest thing that installs, discovers, describes and answers a strict-mode query.

The manifest digests on this page are real. If you edit `ontology.ttl`, recompute them with
[the by-hand walkthrough](../../guides/pack-authoring.md#building-a-manifest-by-hand) or the
install will refuse the pack.

## Files

```text
docs/examples/minimal-pack/
  manifest.json     pack id, version, one pinned Turtle entry, one refusal
  ontology.ttl      1 class (ex:Component), 2 properties (ex:hasLabel, ex:dependsOn),
                    3 instances (ex:alpha, ex:beta, ex:gamma)
```

`ontology.ttl` declares `owl:imports` to schema.org and the manifest lists that IRI in
`refusals`. The loader records the import edge, skips the target, and never fetches it. That is
the pack refusal path in miniature, not a live schema.org dependency.

## Install

```sh
cargo build --offline --bin graph-rag
rm -rf /tmp/graph-rag-minimal-store
./target/debug/graph-rag install /tmp/graph-rag-minimal-store docs/examples/minimal-pack
```

Expected stdout — one JSON report:

```json
{"counts":{"classes":6,"edges":27,"nodes":26,"properties":14},"manifest":{"accepted_unverified":[],"verified":["origin","license","publisherVersion","role"]},"pack":{"digest":"sha256:90a6aa73b11b2ccc889f752851ab4d2a5902a86638e6ef53a2b5a019e24a3df1","id":"graph-rag-minimal-pack","version":"1"},"refusals":[{"iri":"https://schema.org/version/30.1/schemaorg-current-https.ttl","reason":"living vocabulary not pinned by this example; the loader maps the owl:imports edge to this refusal instead of fetching it"}],"validation":"unvalidated"}
```

`pack.digest` is the SHA-256 of `manifest.json`'s bytes. `validation` is `unvalidated` because no
SHACL pass exists; see [validation.md](../../guides/validation.md).

## Discover

The server is stdio JSON-RPC with no sessions. Start it on the store and send three frames:

```sh
./target/debug/graph-rag /tmp/graph-rag-minimal-store <<'EOF'
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"describe","arguments":{"iri":"https://example.org/minimal-pack#Component"}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"query","arguments":{"sparql":"PREFIX ex: <https://example.org/minimal-pack#> SELECT ?label WHERE { ex:alpha ex:hasLabel ?label }"}}}
EOF
```

The discover reply's manifest (abbreviated to the fields this example pins):

```json
"pack":{"digest":"sha256:90a6aa73b11b2ccc889f752851ab4d2a5902a86638e6ef53a2b5a019e24a3df1","id":"graph-rag-minimal-pack","version":"1"},
"counts":{"classes":6,"edges":27,"nodes":26,"properties":14},
"policies":{"mode":"strict","undeclared_terms":"refused","writes":"disabled"},
"validation":"unvalidated"
```

It matches the install report's `pack.digest` and `counts`. The store is in **strict** mode, so
every term in the query below must be declared.

## Describe

Frame 2 returns one fact per instance of `ex:Component`, with the graph-level pack citation:

```json
{
  "status": "ok",
  "facts": [
    {"text": "<https://example.org/minimal-pack#alpha> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://example.org/minimal-pack#Component> ; <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#dependsOn> <https://example.org/minimal-pack#beta> ; <https://example.org/minimal-pack#alpha> <https://example.org/minimal-pack#hasLabel> \"alpha\"", "extractionTrust": "curated"},
    {"text": "<https://example.org/minimal-pack#beta> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://example.org/minimal-pack#Component> ; <https://example.org/minimal-pack#beta> <https://example.org/minimal-pack#dependsOn> <https://example.org/minimal-pack#gamma> ; <https://example.org/minimal-pack#beta> <https://example.org/minimal-pack#hasLabel> \"beta\"", "extractionTrust": "curated"},
    {"text": "<https://example.org/minimal-pack#gamma> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <https://example.org/minimal-pack#Component> ; <https://example.org/minimal-pack#gamma> <https://example.org/minimal-pack#hasLabel> \"gamma\"", "extractionTrust": "curated"}
  ],
  "citations": [
    {"graph": "urn:graph:default",
     "assertor": "urn:graph:pack:90a6aa73b11b2ccc889f752851ab4d2a5902a86638e6ef53a2b5a019e24a3df1",
     "validity": {"from": null, "to": null},
     "packDigest": "sha256:90a6aa73b11b2ccc889f752851ab4d2a5902a86638e6ef53a2b5a019e24a3df1",
     "extractionTrust": "curated"}
  ],
  "path": [],
  "ontology_terms": ["http://www.w3.org/1999/02/22-rdf-syntax-ns#type", "https://example.org/minimal-pack#dependsOn", "https://example.org/minimal-pack#hasLabel"],
  "completeness": {"returned": 3, "offset": 0, "total_matches": 3, "remaining": 0, "complete": true}
}
```

## Query

Frame 3 asks the competency question "what is `ex:alpha` called?" The expected fact:

```json
{
  "status": "ok",
  "facts": [{"text": "?label = \"alpha\"", "extractionTrust": "curated"}],
  "citations": [
    {"graph": "urn:graph:default",
     "assertor": "urn:graph:pack:90a6aa73b11b2ccc889f752851ab4d2a5902a86638e6ef53a2b5a019e24a3df1",
     "validity": {"from": null, "to": null},
     "packDigest": "sha256:90a6aa73b11b2ccc889f752851ab4d2a5902a86638e6ef53a2b5a019e24a3df1",
     "extractionTrust": "curated"}
  ],
  "path": [],
  "ontology_terms": [],
  "completeness": {"returned": 1, "offset": 0, "total_matches": 1, "remaining": 0, "complete": true}
}
```

Replace `ex:hasLabel` with an undeclared predicate and the strict store refuses the whole query
with `status: "refused"`, the hint `declare the term in the installed pack or use lenient mode`,
and the offending IRI in `ontology_terms`. That is the strict-mode contract, not a missing
result.

The example is pinned by `crates/graph-rag/tests/example_pack.rs`, which installs this directory
through the binary, asserts the report digest and the query answer, and checks the digest printed
here against the manifest bytes, so the README's printed digest cannot drift silently.
