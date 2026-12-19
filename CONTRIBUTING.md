# Contributing

Ontograph is a local RDF graph service served over MCP. Issues and specs live in this repository's
GitHub issues; open one before a substantial change.

## Build and test

Requires the pinned toolchain in `rust-toolchain.toml` (rustup installs it automatically).

```sh
cargo build --locked --bin ontograph
cargo test --locked
cargo test --locked --manifest-path eval/Cargo.toml
cargo test --locked --manifest-path testpack/Cargo.toml
```

The static-musl gate is a script, not a test: `scripts/check-static-musl.sh` builds the release
binary, asserts static/stripped/T1 ≤ 8 MiB and refuses a C/C++-compiling build crate. The container
path needs a local engine: `scripts/build-image.sh` then `scripts/smoke-image.sh`.

The network-masking test needs `unshare -r -n -m`; it skips loudly where the host forbids
unprivileged user namespaces.

## Contracts

- `docs/reference/` pages are part of the product contract; `crates/ontograph/tests/docs_contract.rs`
  compares their machine-readable blocks with what the service emits. Changing behaviour means
  changing page and code together.
- Tests are the contract: a behaviour change lands with the test that pins it, and the suite must
  stay runnable offline.
- One commit should say why; the slice's issue carries the decisions.

## Pull requests

CI must pass (`test`, `static-musl`, `audit`, `secrets`). `main` requires a pull request; the
maintainer keeps an admin bypass for release mechanics.

## Licence

Contributions are accepted under AGPL-3.0-only (see `LICENSE`). First-party source files carry an
SPDX header; keep it.
