# Running the release image

The release ships a self-contained tarball (the stripped static-musl binary, `LICENSE`, `NOTICE`,
the `Containerfile` and the example pack) plus the bare binary; the container is one layer built
around that same binary with no base image or userland. It serves the same stdio and loopback
HTTP transports as the bare binary. The image is **not published to a registry for 0.1.1** — build
it locally from the released binary; registry publication is revisited at 1.0.0.
Sources: `Containerfile`, `scripts/build-image.sh`, `scripts/smoke-image.sh`, `docs/purity.md`;
ticket #63.

## Build

From the released binary, with no Rust toolchain:

```sh
mkdir -p ctx && cp ontograph ctx/
podman build -t ontograph:0.1.0 -f Containerfile ctx
```

From a checkout (builds the binary first and runs the T1 gate):

```sh
scripts/build-image.sh
```

It builds `target/x86_64-unknown-linux-musl/release/ontograph` with
`scripts/check-static-musl.sh` (static, stripped, T1 ≤ 8 MiB, no C/C++ build crate), stages only
that file as the build context, and tags `ontograph:local` by default (`IMAGE=`, `VERSION=`,
`CONTAINER_ENGINE=` override).

Measured 2026-12-19 on the 0.1.1 tree (built and smoke-tested on this host; the image lives only in
the local container runtime):

| Artefact | Size | Notes |
|---|---|---|
| Binary | 4,445,096 bytes (4.24 MiB) | static-pie, stripped; 3.76 MiB under T1 |
| Image | 4,449,769 bytes (4.24 MiB) | one layer, `FROM scratch` |
| Binary digest | `sha256:2c36a46a710d463f8f86acb65e30d637252d6b5833f1c58d68cdb17cd97cf345` | `sha256sum` |
| TLS provider | **none linked** | no `rustls`, `ring` or OpenSSL in `Cargo.lock`; HTTP is plaintext and loopback-only. When TLS lands, record `ring` (last tier) or a pure-Rust provider here. |

## Run

The image's `CMD` is `/data/store`. **Mount a directory at `/data`, not at the store path
itself**: `install` swaps the store directory with `rename(2)`, and renaming over a mount point
fails with `EBUSY`. A store at `/data/store` works because its siblings stay inside the mount.

```sh
# install an example pack into a named volume
docker volume create ontograph-store
docker run --rm -v ontograph-store:/data \
  -v "$PWD/docs/examples/minimal-pack:/pack:ro" \
  ontograph:local install /data/store /pack
```

stdio (the harness case):

```sh
docker run --rm -i -v ontograph-store:/data ontograph:local
```

If `args` are omitted, `/data/store` is used. The harness config is the same as
[harness-config.md](../quickstart/harness-config.md), with `docker run --rm -i -v
ontograph-store:/data ontograph:local` as `command`/`args`.

Loopback HTTP: the binary keeps its loopback-only guard, so publish nothing. Run the container on
the host network and reach the host's loopback:

```sh
docker run --rm --network host -v ontograph-store:/data \
  ontograph:local /data/store --http 127.0.0.1:8787
curl -s ... http://127.0.0.1:8787/mcp
```

True remote (non-loopback, TLS, auth) is not available in this release; see the operator manual
and #78.

## Limits of this artefact

- **AGPL-3.0-only, and the image carries only the binary.** Distributing this image means conveying
  the licence and the corresponding source too: publish `LICENSE`, `NOTICE` and the source tree at
  the same tagged version from the repository alongside it (AGPL-3.0 §13).
- **No base image, no shell, no package manager.** `FROM scratch`; the only file is
  `/ontograph`. Do not expect `sh`, `ls`, or a debugger inside the container.
- **Root by default.** The container runs the binary as the container's root. Mount the data
  directory writable by that uid, or pass `--user <uid>:<gid>` with a directory that uid owns.
- **Store must be a subdirectory of the mount** (the `EBUSY` rule above).
- **No TLS and no auth** on HTTP; loopback-only is enforced by the binary. The same-uid trust
  boundary from the operator manual still applies.
- **One coordinator per store.** A second container joins it over the runtime socket; a direct
  `--http` server on the same store fails with the redb lock error.
- **Give the service a writable runtime directory.** Set `ONTOGRAPH_RUNTIME_DIR` to a directory on
  the mounted data volume (for example `/data/run`); otherwise it falls back to
  `$XDG_RUNTIME_DIR` or `/tmp`, which a read-only rootfs does not provide. `install`, `rollback`
  and stdio all take the store's start lock there, so all three need the directory writable. The
  service creates a `0700` directory per uid and store path and refuses a symlinked or
  foreign-owned path; with the `/tmp` fallback another user can make a start fail, so set the
  variable whenever `/tmp` is shared.
- **Read-only or immutable rootfs is fine with that variable set**; only the mounted data
  directory and the runtime directory are written.

## Verification

`scripts/smoke-image.sh` runs the shipped image end to end: install the example pack into a
mounted store, stdio `server/discover` reports the pack, a loopback HTTP `POST /mcp` returns 200,
and `/bin/sh` is absent. It requires an OCI engine (`podman` or `docker`) and network-free local
images.

```console
$ scripts/smoke-image.sh
1. install the example pack into a mounted store
{"counts":{"classes":6,"edges":27,"nodes":26,"properties":14},"manifest":{…},"pack":{"digest":"sha256:90a6…","id":"graph-rag-minimal-pack","version":"1"},…}
2. stdio discover
   discover reports the installed pack
3. loopback HTTP (host network: the binary keeps its loopback-only guard)
   POST /mcp -> 200
4. no distro userland in the runtime artefact
   /bin/sh absent
ok: ontograph:local
```
