# Changelog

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
