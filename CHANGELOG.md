# Changelog

## Unreleased

- Serve `tools/list`. A server that declares the `tools` capability must answer it (MCP tools §
  "Capabilities"); the result is the discover manifest's served set, in the same order, with each
  tool's `inputSchema`, plus the required `ttlMs`/`cacheScope` hints.
- Every `tools/call` result now carries `resultType: "complete"`, which revision `2026-07-28`
  requires on all results. Harnesses that validate results (OpenCode 2.5.1) rejected the service
  without it.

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
