# Project licence: AGPL-3.0-only

Owner decision, 2026-12-19. Replaces the unshipped `MIT OR Apache-2.0` claim in `Cargo.toml` and
the image label.

## Decision

1. **The deliverable is AGPL-3.0-only.** `LICENSE` carries the verbatim GNU Affero General Public
   License v3; `Cargo.toml` declares the SPDX id `AGPL-3.0-only`; the OCI label says the same.
   Version 3 only, not "or later" — the SPDX id is a one-word edit if that changes. Every
   first-party Rust and shell file and the `Containerfile` carry a
   `SPDX-License-Identifier: AGPL-3.0-only` header with the copyright line; vendored code keeps
   its upstream notices instead.
2. **Vendored and dependency code keeps its own licence.** `vendor/oxigraph/` is a modified
   Oxigraph 0.5.14 fork under MIT OR Apache-2.0 and is redistributed under those terms with its
   attribution in `NOTICE`; the AGPL does not relicense it. Every other crate keeps the licence in
   `Cargo.lock` and its published metadata.
3. **Network use is the point of the licence.** Serving a modified ontograph over a network
   requires offering that modified source under AGPL-3.0 (§13). The binary and image are the
   distribution, so `LICENSE` and `NOTICE` ship with both.

## Consequences

- The service is now copyleft over a network; a downstream integrator embedding it in a closed
  hosted product cannot rely on that product staying closed.
- The change needs no code: no dependency is GPL-only, and the AGPL is compatible with every
  licence in the tree (MIT/Apache-2.0 for Oxigraph and redb, per docs/research 26 §6.3).
- The earlier MIT/Apache-2.0 statements in `docs/research/ontology-graph-provider/26-*.md` are
  records of the evidence at that time and are not rewritten; this ADR supersedes them for the
  project's own licence.
