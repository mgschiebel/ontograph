# Changelog

## 0.2.0 — unreleased

Writes stop being advertised-but-refused, with the gate that must hold before they can land. The
default is unchanged: a fresh install still refuses every transform.

- `ontograph install --writes enabled` serves writes; `disabled` stays the default. The choice is
  recorded in `pack.json`, applied by a matching reinstall without rebuilding the graph, and
  advertised through `discover` (`policies.writes`, `capabilities.transform`). Approval remains an
  optional dated assertion, not a gate (spec §7).
- A declared `rdfs:range` is enforced on the write path: a literal where the pack declares a class,
  or a resource where it declares a datatype, is refused under `fail` in every mode, names the
  predicate and leaves zero state.
- A batch is all-or-nothing: one bad triple in a delta of many applies zero times. Already true of
  the single commit; now pinned by a mixed-batch test.
- `schema` serves the declared vocabulary of the attach set: one paged fact per declared class or
  property with its kind and `rdfs:domain`/`rdfs:range`, pinnable like `describe`. A skill learns
  the terms without being refused by strict mode first; `capabilities.schema` is true and the
  tool is in `tools/list`.
- `MINUS` is evaluated as an anti-join with SPARQL's compatibility rule (a disjoint pattern
  removes nothing); `FILTER NOT EXISTS` is refused with a hint to write `MINUS`.
- `STRSTARTS`, `STRENDS` and `CONTAINS` are evaluated in `FILTER` over string literals, so the
  prose corpora that live in this graph can be searched; a non-string argument is a SPARQL type
  error (filter false), not a refusal. `REGEX` stays refused.
- `install --graph <iri>` adds a pack to a named graph of an existing store without rebuilding it:
  the loader binds the digest per graph (`prov:wasDerivedFrom` on the graph IRI), one commit writes
  the graph's quads and its binding, a different digest for a bound graph is refused, shapes stay
  store-scoped, and `rollback` restores the snapshot taken before the additive install.
  `server/discover` lists every bound graph under `graphs.installed` with its role and pack
  (`id`, `version`, `digest`); the top-level `pack` remains the default graph's identity. Each
  named install records its own pack identity, validation, policy and write flag in `pack.json`
  under `graphs` (older sidecars stay valid as default-graph-only).
- The digest stays the seed: writes are deltas with their own assertion identities, so the pack
  binding is never rewritten. Documented in the operator manual and the graph model.

## 0.1.2 — 2026-12-20

The first release a `2026-07-28` harness can attach to without a local shim: the blocker was
`tools/list`, not the handshake.

- Serve `tools/list`. A server that declares the `tools` capability must answer it (MCP tools §
  "Capabilities"); the result is the discover manifest's served set, in the same order, with each
  tool's `inputSchema`, plus the required `ttlMs`/`cacheScope` hints.
- Every `tools/call` result now carries `resultType: "complete"`, which revision `2026-07-28`
  requires on all results. Harnesses that validate results (OpenCode) rejected the service
  without it.
- Answer `initialize` as fallback compatibility (#101). It is **not** on the path a real client
  takes: OpenCode 2.6.6 goes `server/discover` -> `tools/list` with no handshake. A client whose
  `discover` yields nothing usable falls back to `initialize`, and such a client drops the
  connection when the result names the native `2026-07-28` revision. The result therefore carries
  `protocolVersion` `2025-11-25` (or `2025-06-18` when asked), `capabilities` and `serverInfo`,
  and creates no session. Insurance, not the fix: `tools/list` above is what a 2026-07-28 client
  needed.

## 0.1.1 — 2026-12-19

Packaging release; no behaviour change from 0.1.0.

- The release now includes a self-contained tarball: the static-musl binary (executable bit
  preserved), `LICENSE`, `NOTICE`, `Containerfile`, the example pack under
  `docs/examples/minimal-pack/`, `README.md` and this changelog. Installing from the tarball needs
  nothing else; the bare binary and its checksum remain for scripted installs.
- Includes the 0.1.0 post-release fixes: the shim reports a killed coordinator with the ADR-0006
  diagnostic instead of a raw `ECONNRESET`, and the HTTP transport test retries a stolen ephemeral
  port (both were CI-only flakes); `sha2` bumped in `eval/` and `testpack/`.

## 0.1.0 — 2026-12-19

First public release. The service is licensed AGPL-3.0-only and is local-only by design.

- Install a digest-pinned ontology pack into a store directory; malformed manifests, payloads that
  fail SHA-256 or size verification, and unpinned imports are refused before any commit.
- Six tools over newline-delimited JSON-RPC on stdio (and Streamable HTTP on loopback):
  `query`, `as_of`, `describe`, `trace`, `explain`, `transform`. Every row, edge and fact carries a
  citation; lapsed rows are marked, retracted rows leave the current view.
- Commit pinning: `describe`, `trace` and `explain` take exactly one of `version`/`at`;
  `as_of` is the pinned bounded query. Pins resolve through the durable provenance history.
- Per-call graph attach sets (`graphs`), SHACL 1.1 Core validation over a documented subset, and
  install policies `fail`/`warn`/`quarantine`.
- One coordinator per store; installs and rollbacks serialise on a start lock and swap directories.
- Deliverable: a 4.24 MiB stripped static-musl binary (T1 ≤ 8 MiB, pure Rust, no C/C++ build
  crate); the OCI image is built locally from that binary with the shipped `Containerfile`.
- Limits: loopback-only HTTP, no TLS or auth, no `initialize` handshake, writes disabled, unbounded
  history, no logs. See the README and `docs/operator/manual.md`.

Earlier history is the repository's build history; issues #1–#96 record each decision.
