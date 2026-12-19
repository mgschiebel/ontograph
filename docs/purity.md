# Purity and size record — foundation slice (#36)

This record covers the store artifact built by this ticket: the vendored Oxigraph 0.5.14 fork
with its redb 5.0.1 backend (ADR-0001), linked into the deliverable `ontograph` binary. It is the
record required by acceptance criterion 2 of #36 and by the purity axis in service spec §6.1.

## Result

| Check | Result | Evidence |
|---|---|---|
| Purity tier | **pure Rust (tier 1)**: no C/C++ source compiled, no `cc`/`bindgen`/`cmake`/`-sys` build crate | `Cargo.lock` and `cargo tree -e normal,build` have no such package; poisoned-toolchain build below |
| T1 size boundary | **≤ 8 MiB (T1)** | 4,445,096 bytes = **4.24 MiB**; 3,943,512 bytes = 3.76 MiB headroom |
| Binary shape | static, stripped | `file`: `ELF 64-bit LSB pie executable … static-pie linked … stripped` |
| Binary digest | `sha256:19f68042070b1eeac89a741369248c5cf55b5bcc71f20a986cf471515ec28436` | `sha256sum` on the current artefact (0.1.0 tree, 2026-12-19) |
| TLS provider | **none linked** | `Cargo.lock` has no `rustls`, `ring` or OpenSSL package. HTTP is plaintext and loopback-only. When TLS lands it must record `ring` (last tier) or a pure-Rust provider here. |
| OCI image | built and smoke-tested from this binary on the 0.1.0 tree (`FROM scratch`) | `scripts/build-image.sh`, `scripts/smoke-image.sh`; see [operator/image.md](operator/image.md) |

**Measurement method.** `scripts/check-static-musl.sh` runs
`cargo build --release --bins --target x86_64-unknown-linux-musl --locked`, then `file -b` on
`target/x86_64-unknown-linux-musl/release/ontograph` and `stat -c %s` on the same file. The size
above is the `stat` byte count. The profile is `lto = "fat"`, `codegen-units = 1`, `strip = true`,
`panic = "abort"`.

**Scope caveat.** This is the assembled first-release artefact: store, bounded query/describe/
trace/explain, pack loader, stdio and loopback HTTP. It still has no TLS or auth, so it is
smaller than the spike's full-library 4.86 MiB figure in ADR-0001. The 8 MiB boundary (T1) is
unchanged, and the remaining 3.76 MiB is the budget later slices must spend on TLS/pack growth.
TLS purity is recorded in the table above: no provider is linked today.

## No C/C++ compiler is invoked

A clean build with the C and C++ compiler variables poisoned:

```text
CXX=/bin/false CC=/bin/false CARGO_TARGET_DIR=/tmp/opencode/t36-purity-target \
  cargo build --release --bins --target x86_64-unknown-linux-musl --locked -v
```

- exit 0; the same 2,704,280-byte `static-pie linked, stripped` artifact was produced at `da153aa`
  (re-run for #63; the byte-identical size is the purity evidence).
- 0 C/C++ object files under the target dir (`find … -name '*.o' | wc -l` = 0).
- Every `Running …` line is `rustc` or a Rust `build_script_build`; no `cc`, `gcc`, `g++`,
  `clang`, `cmake`, `bindgen` or `pkg-config` invocation.
- `Cargo.lock` contains no `cc`, `bindgen`, `cmake` or `-sys` package.
- `cargo tree -e normal,build --target x86_64-unknown-linux-musl --locked` shows `redb v5.0.1`
  and `libc v0.2.191` (FFI declarations only, no C compilation), with no `cc`/`bindgen`/`cmake`/
  `-sys` entry.

The `cc` link driver used by `rustc` for the musl target is allowed and is **only the linker**: it
consumes the Rust-generated objects plus the bundled musl CRT and does not compile any project or
dependency source. Service spec §6.1 draws this line explicitly.

## ADR

This record implements ADR-0001: the store is the Oxigraph 0.5.14 fork with redb 5.0.1, chosen
because it is the only candidate at the first purity tier that also clears the invariants and the
Transform axes. The fork source is vendored at `vendor/oxigraph/` and consumed as a path
dependency; no network is needed at build or test time beyond the local Cargo registry.
