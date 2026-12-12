# MicroVM with no base image: what it costs, and whether it is worth it

Researched 12 December 2026. Primary sources are preferred: project documentation, release notes, source files, and first-party incident reports. Undated documentation pages are marked **accessed 2026-12-12**. Where the evidence is thin or the sources disagree, that is stated rather than smoothed over.

## Bottom line

"No base image" is not one constraint; it is four different claims that are partly incompatible. Taken literally it is unsatisfiable — every microVM boots a kernel image, and every unikernel *is* a kernel image. The useful reading is **"no general-purpose distribution userland in the production artifact"**: no shell, no package manager, no libc-plus-etc tree, just the application and the minimum runtime needed to run it.

Under that reading the constraint is cheap to satisfy and worth keeping, via a static-musl Rust binary run as the only process in a Firecracker guest (kernel + initramfs, or a one-binary ext4 rootfs). It does **not** require a unikernel. A unikernel buys millisecond boot and a smaller trusted computing base, at the cost of a Tier-3 Rust target, a different TCP/IP stack, a weaker filesystem and locking story, and a small-vendor dependency. Those costs are only justified if scale-to-zero density or unikernel-specific security posture is a real driver for this service — which the current effort has not established.

## 1. What "no base image" can mean

| Reading | Is it literally "no base image"? | What still has to exist | Relationship to the others |
|---|---|---|---|
| **Unikernel** (Unikraft, Nanos) | No, it is one image containing app + kernel; there is no distro base layer | A kernel (the unikernel itself), drivers for virtio-net/virtio-blk, a TCP/IP stack, a libc | Mutually exclusive with the two Linux-kernel readings below |
| **Firecracker with initramfs, no rootfs disk** | No, Firecracker still requires a guest kernel image; the initramfs is a second image | An uncompressed Linux kernel (`vmlinux`) and a cpio initramfs; optional non-root data drive | Mutually exclusive with a unikernel as the guest OS |
| **Bare-metal Rust with a minimal kernel** | Yes, no OS below the app | Bootloader, CPU init, interrupt controller, virtio or real NIC driver, TCP/IP stack, allocator | Contradicts "microVM" (no hypervisor); a different project shape |
| **`FROM scratch` + static musl in a container** | Yes at the OCI layer (zero base layers) | A host kernel; if placed in a microVM, a guest kernel + rootfs/initramfs anyway | Orthogonal packaging choice; can sit on top of reading 2, cannot replace the guest kernel |

Sources: Unikraft describes itself as a library OS compiled with the application into one image ([unikraft.org, accessed 2026-12-12](https://unikraft.org/)); Nanos is "a kernel designed to run one and only one application" ([nanovms/nanos README, accessed 2026-12-12](https://github.com/nanovms/nanos)). Firecracker's boot source requires `kernel_image_path`, and its initrd documentation says to add `initrd_path` and not to use a root drive ([Firecracker `initrd.md`, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker/blob/main/docs/initrd.md)). Docker reserves `scratch` as the empty first layer and warns that anything beyond a simple static program needs runtime files such as CA certificates ([Docker "Base images", updated 2026-06-30](https://docs.docker.com/build/building/base-images)).

Two clarifications matter for this project:

- **A scratch container is not a microVM.** `FROM scratch` says nothing about isolation; a container still shares the host kernel unless a microVM runtime (Firecracker via Kata/firecracker-containerd, or a platform runtime) supplies a guest kernel. The Unikraft Cloud image model makes this explicit: an image can be *kernel-less* and boot on the node's platform kernel, or carry its own kernel ([Unikraft Cloud "Images", accessed 2026-12-12](https://unikraft.com/docs/platform/images)).
- **Unikernel and container packaging are not exclusive.** Unikraft Cloud images are OCI-format images that may include a kernel component ([Unikraft Cloud platform API, accessed 2026-12-12](https://unikraft.com/docs/api/platform/v1)). The meaningful distinction is the guest OS, not the registry format.

**Most plausible reading of the requester's phrase:** a single-purpose artifact with no general-purpose userland, run under a microVM VMM. That is either a unikernel (reading 1) or a minimal Linux guest with only the app (reading 2). Reading 3 is out because the requester said microVM. Reading 4 alone is insufficient because it does not provide the microVM.

## 2. Networking and TLS in each shape

| Shape | TCP/IP comes from | TLS options | Who terminates TLS in practice |
|---|---|---|---|
| Firecracker + Linux guest | Guest kernel TCP/IP over virtio-net; app uses normal sockets | `rustls` (or OpenSSL) in the app, over kernel sockets | The app, unless a platform proxy sits in front |
| Unikraft | lwIP port, exposed through the POSIX socket shim; not kernel sockets | OpenSSL port (proven for nginx HTTPS); rustls theoretically possible with std + musl target, but no public example found | Unikraft Cloud gateway terminates and forwards plaintext; self-hosted can terminate in-app |
| Nanos | lwIP fork compiled into the kernel; POSIX-like syscalls | mbedtls fork plus a `tls` klib; an `acme` klib renews certificates | The app (nginx example serves TLS on 4443) |
| Bare-metal Rust | `smoltcp` or hand-written stack | `rustls` no_std path (requires alloc; unbuffered API) or `embedded-tls` | The app, after you also write the NIC driver and event loop |

### Firecracker

Firecracker's device model is deliberately tiny: virtio-block, virtio-net, virtio-vsock and a serial console ([Firecracker README, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker)). The guest is a normal Linux kernel, so the TCP/IP stack is the kernel's and `rustls` works over ordinary `std::net` sockets. TLS is entirely the application's decision; no TLS is provided by Firecracker.

### Unikraft

Unikraft does **not** provide networking by default; the Rust target documentation says the basic musl configuration has no `poll` or networking until `LIBPOSIX_EVENT` and lwIP are enabled ([rustc book, `*-unikraft-linux-musl`, accessed 2026-12-12](https://doc.rust-lang.org/stable/rustc/platform-support/unikraft-linux-musl.html)). The stack is lwIP, not kernel sockets ([Unikraft lwIP port, accessed 2026-12-12](https://github.com/unikraft/lib-lwip)).

TLS inside a Unikraft unikernel is possible: there is an OpenSSL port, and the 2026 GSoC work reports an nginx HTTPS server booting and serving a page with OpenSSL 3.5.7 ([Unikraft GSoC 2026 work product, 2026](https://github.com/unikraft/gsoc/blob/staging/gsoc-2026/work-product/Cristian-Andrei-Unikraft-Library-Updates.md)). But the public Unikraft Cloud path does not terminate TLS in the guest. Its `tls` handler "terminate[s] the TLS connection at the Unikraft Cloud gateway ... [and] forwards the unencrypted traffic to your application" ([Unikraft Cloud "Services", accessed 2026-12-12](https://unikraft.com/docs/platform/services)). Published ports are constrained: 443 must have `http` + `tls`, every other port must have `tls` and must not have `http`, and 80 must be plain HTTP. There is no documented passthrough handler. So on Unikraft Cloud, **end-to-end TLS into the application is not an available configuration**; the encrypted endpoint is a platform property. Self-hosted Unikraft can terminate in-app, but that is a different deployment.

Rust-specific TLS support in Unikraft is thin. I found no public example of `rustls` running in a Unikraft unikernel. The crypto backend complicates it: Unikraft's Rust target is cross-compiled and says C code must be built with the same compiler and flags as the Unikraft build ([rustc book, accessed 2026-12-12](https://doc.rust-lang.org/stable/rustc/platform-support/unikraft-linux-musl.html)); `aws-lc-rs`, rustls's default provider, lists supported platforms but not Unikraft ([aws-lc-rs Platform Support, accessed 2026-12-12](https://awslabs.github.io/aws-lc-rs/platform_support.html)). This may be solvable with `ring` or a pure-Rust provider, but it is unproven and would need a spike. Treat "rustls inside Unikraft" as unknown, not as a fact either way.

### Nanos

Nanos is friendlier to in-app TLS. Its kernel carries an lwIP fork and an mbedtls fork, and `tls` is a klib used by other klibs and by applications; an `acme` klib handles certificate renewal ([Nanos klibs documentation, accessed 2026-12-12](https://github.com/nanovms/ops-documentation/blob/master/klibs.md)). The nginx tutorial serves TLS directly from the unikernel on port 4443 ([Nanos ACME tutorial, accessed 2026-12-12](https://nanovms.com/dev/tutorials/auto-renewing-ssl-certificates-with-acme-nanos-unikernel)). Nanos takes ordinary Linux ELF binaries, so a Rust service with `rustls` over `std::net` is plausible — but the kernel's syscall surface is a subset of Linux, and sockets are implemented over its own stack, not the Linux kernel's.

### Bare metal

`smoltcp` is a credible bare-metal TCP/IP stack: no heap allocation required, event-driven, IPv4/IPv6, TCP with retransmission and keep-alive, no SACK ([smoltcp README, accessed 2026-12-12](https://github.com/smoltcp-rs/smoltcp)). `rustls` has had `no_std` support since 0.23, but requires `alloc` and the unbuffered API ([rustls 0.23.0 release notes, 2024-02-29](https://github.com/rustls/rustls/releases/tag/v%2F0.23.0)). The default `aws-lc-rs` provider requires `std`, so a no_std build must use `ring` or a custom provider ([aws-lc-rs README, accessed 2026-12-12](https://github.com/aws/aws-lc-rs/blob/main/aws-lc-rs/README.md)). None of this is impossible; it is simply a kernel-and-driver project, not a service project.

## 3. Toolchain, allocator, and storage

### Static musl vs glibc

The `x86_64-unknown-linux-musl` Rust target statically links the C runtime by default (`crt_static_default = true`) ([rustc target spec, accessed 2026-12-12](https://github.com/rust-lang/rust/blob/main/compiler/rustc_target/src/spec/targets/x86_64_unknown_linux_musl.rs)); the target is Tier 2 with host tools and ships musl 1.2.5 as of Rust 1.93 ([Rust blog, 2025-12-05](https://blog.rust-lang.org/2025/12/05/Updating-musl-1.2.5)). A static musl binary is genuinely self-contained for a server process, which is why it fits a scratch image or an initramfs.

glibc static is the wrong choice for this: glibc uses `dlopen` internally for NSS, iconv, IDN and thread cancellation, so a "static" glibc binary may still load the host's `libnss_*.so` at runtime ([Red Hat Developer, 2023-08-31](https://developers.redhat.com/articles/2023/08/31/how-we-ensure-statically-linked-applications-stay-way)); the glibc manual itself warns to avoid NSS functions such as `getaddrinfo` in static binaries unless NSS is built-in ([glibc manual 2.44, accessed 2026-12-12](https://www.sourceware.org/glibc/manual/2.44/html_node/Dynamic-Linker-Hardening.html)).

The cost of musl is allocator contention, not correctness. A 2025 benchmark measured a 7× slowdown for a multithreaded workload with musl's default allocator versus glibc, traced to lock contention, and recommended mimalloc for musl builds ([nickb.dev, 2025-02-02](https://nickb.dev/blog/default-musl-allocator-considered-harmful-to-performance)); a second write-up measured roughly 10× on a thread-heavy password generator ([raniz.blog, 2025-02-06](https://raniz.blog/2025-02-06_rust-musl-malloc)). Chainguard measured about 4× on a multithreaded Rust benchmark ([Chainguard Academy, 2024-08-26](https://edu.chainguard.dev/chainguard/containers/concepts/glibc-vs-musl)). With a thread-per-core runtime, this is a real but known and fixable cost: set `#[global_allocator]` to mimalloc or jemalloc. A unikernel's single-address-space execution model changes the picture, and at the time of the 2025 Tyk PoC Unikraft Cloud was single-core ([Tyk/Unikraft PoC, 2025-05-15](https://tyk.io/blog/deploying-tyk-with-unikraft-exploring-the-alignment-of-unikernels-with-api-gateways)); the current API advertises vertical vCPU scaling, so verify this before relying on it.

### What embedded graph/store crates assume

| Store | Media assumptions | Fit for "no userland" |
|---|---|---|
| **redb** (pure Rust) | A file exposed through `File`; durability relies on atomic single-byte writes, `fsync`, and "powersafe overwrite"; no mmap backend since 0.14 ([redb design doc, accessed 2026-12-12](https://github.com/cberner/redb/blob/master/docs/design.md); [changelog 0.14.0, 2023-03-26](https://github.com/cberner/redb/blob/master/CHANGELOG.md)) | Good on Linux/musl and Firecracker. On Unikraft, `fsync` is wired, but file locking is stubbed (below), and the initrd filesystem is volatile |
| **LMDB** (C) | "The entire database is exposed in a memory map"; `MAP_SHARED` mmap; a lock file and POSIX/System V locking; single writer ([LMDB docs, accessed 2026-12-12](http://www.lmdb.tech/doc/index.html); [lmdb.h](https://github.com/LMDB/lmdb/blob/mdb.master/libraries/liblmdb/lmdb.h)); LMDB "relies on mmap exclusively" ([Crotty et al., CIDR'22, 2022-01-09](https://db.cs.cmu.edu/papers/2022/p13-crotty.pdf)) | Risky on a unikernel: needs working file-backed shared mmap and real file locking. LMDB's own docs say the filesystem "must provide proper locking support" ([lmdbjava wiki, accessed 2026-12-12](https://github.com/lmdbjava/lmdbjava/wiki/Concurrency)) |
| **RocksDB** (C++) | A POSIX-like `Env`/`FileSystem` with `open`/`pread`/`pwrite`/`fsync`, a lock file, background threads, optional mmap ([RocksDB `file_system.h`/`env.h`, accessed 2026-12-12](https://github.com/facebook/rocksdb/blob/main/include/rocksdb/file_system.h)) | Works fine in a Linux microVM; no Unikraft port was found in the official catalog ([Unikraft catalog, accessed 2026-12-12](https://github.com/unikraft/catalog)). Heavy for a minimal guest |
| **In-memory graph** (e.g. petgraph) | None; persistence must be added | Easiest, but does not answer the durability question |

Two Unikraft-specific findings make the store choice concrete:

1. **File locking is a stub.** `fcntl(F_SETLK/F_SETLKW)` is a no-op that succeeds, `F_GETLK` always reports unlocked, and `flock` "always succeeds" ([Unikraft `lib/posix-fdio/fdctl.c`, accessed 2026-12-12](https://github.com/unikraft/unikraft/blob/staging/lib/posix-fdio/fdctl.c)). A single-process guest does not need cross-process locking, but any store that uses locks for safety (LMDB certainly does; redb's ecosystem documentation describes byte-range locks, [fasm-storage-redb docs, accessed 2026-12-12](https://docs.rs/fasm-storage-redb/latest/fasm_storage_redb/)) is operating outside its documented assumptions. This is not a reason to avoid redb in a single-writer process, but it must be an explicit accepted risk.
2. **Persistent filesystem support is new and partial.** Unikraft's root filesystem is optional, and the initramfs is memory-resident: the docs say external volumes are for applications that need persistence, while the initramfs suits stateless workloads ([Unikraft "Filesystems", accessed 2026-12-12](https://unikraft.org/docs/cli/filesystem)). The new VFS stack shipped in 0.20 (September 2025) explicitly had **no persistent drivers** and told users of 9pfs to stay on the legacy stack ([Unikraft filesystem blog, 2025-09-09](https://unikraft.org/blog/2025-09-09-unikraft-filesystem-stack)). VirtioFS support arrived in 0.21 (April 2026) ([Unikraft 0.21 release notes, 2026-04-20](https://unikraft.org/blog/2026-04-20-unikraft-releases-v0.21.0)). ext4 is not in the current VFS stack documentation; the platform handles ext4 volumes, not the guest filesystem layer.

### Does persistent storage survive a microVM restart?

| Deployment | Root filesystem | Survives restart? | Data volume |
|---|---|---|---|
| Firecracker from initramfs | cpio in RAM | No | A non-root virtio-blk drive backed by a host file does survive; Firecracker's snapshot docs note disks are "managed by the users" and are not copied into the snapshot ([Firecracker snapshot docs, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md)) |
| Firecracker with ext4 rootfs | Host file | Yes, if the same file is reattached and not read-only | Same |
| Unikraft Cloud | EROFS/CPIO, RAM | No; "changes ... are lost when the instance is stopped" | Volumes are persistent, ext4 or virtiofs ([Unikraft Cloud "Rootfses, Volumes and ROMs", accessed 2026-12-12](https://unikraft.com/docs/tutorials/rootfs-volumes-roms); [Volumes](https://unikraft.com/docs/platform/volumes)) |
| Nanos | Root image / TFS, typically per-instance | Not documented as durable | `ops volume` attaches a separate raw volume that can be detached and reattached ([Nanos volumes docs, accessed 2026-12-12](https://github.com/nanovms/ops-documentation/blob/master/volumes.md)); the docs do not spell out restart durability, so treat it as an open question |

Firecracker snapshots preserve guest RAM and device state, but **not** disk contents, TAP devices, MMDS data, logger/metrics config, or open vsock/TCP connections; network packet loss and broken connections are expected after restore ([Firecracker snapshot docs, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md)). For a graph service this means: if the database lives on the root filesystem, a snapshot restore can pair an old memory image with a newer disk, or vice versa. The store must live on a separately managed volume or an external service, and the snapshot must be treated as single-use once the disk changes.

## 4. Build, deploy, debugging, forensics, observability

| Shape | Build and deploy | Debugging | Crash forensics | Observability without a shell |
|---|---|---|---|---|
| Unikraft Cloud | Dockerfile + Kraftfile, BuildKit required; kernel-less images are possible; Rust examples boot in 17–21 ms ([Rust HTTP guide, accessed 2026-12-12](https://unikraft.com/docs/guides/httpserver-rust1.91); [Rust Tokio guide](https://unikraft.com/docs/guides/rust-tokio)) | GDB stub since 0.18 over serial ([0.18 release notes, 2024-12-21](https://unikraft.org/blog/2024-12-21-unikraft-releases-v0.18.0)); crash screen/crashdump since 0.21 ([0.21 release notes, 2026-04-20](https://unikraft.org/blog/2026-04-20-unikraft-releases-v0.21.0)) | Structured stop reason + stop code via the API; crash output in logs ([Unikraft Cloud instances docs, accessed 2026-12-12](https://unikraft.com/docs/platform/instances); [Troubleshooting](https://unikraft.com/docs/platform/troubleshooting)) | Logs and metrics APIs; shell/exec only through the optional sandbox plugin, and the shell requires a `base-compat` runtime with Linux utilities ([Sandbox plugin](https://unikraft.com/docs/plugins/sandbox)) |
| Firecracker | You supply kernel + rootfs/initramfs; no image builder; kernel build itself can take a long time on a small host ([Firecracker rootfs docs, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker/blob/main/docs/rootfs-and-kernel-setup.md); [Arani, 2025-08-14](https://arani.dev/writing/firecracker-part-one-first-microvm)) | Guest-kernel GDB exists but requires building Firecracker with `gdb` and is "not for production use" ([Firecracker gdb docs, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker/blob/main/docs/gdb-debugging.md)); serial console is the main tool | Kernel panic or app exit visible on serial/exit code; no core file unless you wire one to a volume; serial console should be disabled in production because the guest can flood it ([Firecracker prod host setup, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker/blob/main/docs/prod-host-setup.md)) | Firecracker metrics/logs are VMM-level only and flush every 60 s ([Firecracker metrics docs, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker/blob/main/docs/metrics.md)); app metrics must be exported by the app over the network |
| Nanos | `ops` packages an ELF; no Rust target needed ([Nanos README, accessed 2026-12-12](https://github.com/nanovms/nanos); [ops docs](https://docs.ops.city/ops)) | GDB tutorial; Radar APM for crash/telemetry (commercial) ([Nanos tutorials, accessed 2026-12-12](https://nanovms.com/dev/tutorials)) | Crash output/telemetry through Radar; no shell by design | Syslog, CloudWatch, GCP and Radar klibs run as kernel services ([Nanos klibs docs, accessed 2026-12-12](https://github.com/nanovms/ops-documentation/blob/master/klibs.md)) |
| scratch/musl container | Normal `cargo build` + `docker build`; small image, seconds after compilation | No shell in the image; host debugger or debug sidecar; ephemeral containers on Kubernetes | Core dumps depend on host `core_pattern`; app panic prints to stderr | App must expose metrics/logs; no `/proc`, no shell, no package manager |

Notes that matter more than the table:

- **Boot time is not the same as first-request latency.** A 2025 KraftKit issue reported >6 s to first HTTP response for the official C and Rust examples on QEMU, while the unikernel was already listening; maintainers suspected DHCP/network setup rather than unikernel boot ([kraftkit#2342, 2025-06-18](https://github.com/unikraft/kraftkit/issues/2342)). Unikraft's own API exposes `boot_time_us` and `net_time_us` separately, which is the honest way to measure ([Unikraft Cloud instances docs, accessed 2026-12-12](https://unikraft.com/docs/platform/instances)).
- **The Rust target is Tier 3.** `x86_64-unikraft-linux-musl` supports `std` but ships no prebuilt artifacts; you must build Rust yourself or use `build-std`, and final linking goes through a KraftKit linker shim. The target does not support running the Rust test suite ([rustc book, accessed 2026-12-12](https://doc.rust-lang.org/stable/rustc/platform-support/unikraft-linux-musl.html)). This is a permanent toolchain tax, not a one-time setup.
- **A unikernel's trusted computing base is genuinely smaller**, which is Unikraft's main security argument ([unikraft.org, accessed 2026-12-12](https://unikraft.org/)). For a multi-tenant agent-facing service that may matter; for a single-tenant internal service it is a preference, not a requirement.

## 5. Prior art and failure stories

### Credible prior art

- **Unikraft Cloud is production.** Named customers include Prisma Postgres (single-digit-ms cold starts, claimed 100,000+ instances per machine), Netlify edge functions, FlutterFlow, Altrina, Browser Use and Cuemby ([Unikraft customer stories, page last updated 2026-12-08](https://unikraft.com/customer-stories); [Prisma engineering post, 2025-02-05](https://www.prisma.io/blog/cloudflare-unikernels-and-bare-metal-life-of-a-prisma-postgres-query)). The platform is Firecracker-based and the instance API exposes a `micro` type on Firecracker ([Unikraft Cloud instances docs, accessed 2026-12-12](https://unikraft.com/docs/platform/instances)). However, none of the named production workloads is described as a Rust service terminating its own TLS. Rust is supported through catalog examples (plain, Tokio, Actix, Rocket) and Cloud guides ([Unikraft catalog, accessed 2026-12-12](https://github.com/unikraft/catalog); [Rust Rocket guide](https://unikraft.com/docs/guides/rust-rocket)).
- **Nanos is production-ish and Rust-friendly.** Its CEO says the most popular workloads are "probably Rust, and then Go" ([Conf42 interview, 2026-10-01](https://www.conf42.com/conf42cast_ep28_ian_eyberg_unikernels_and_nanovms)). The project has a Rust quickstart and a Rust cross-build example ([Nanos README](https://github.com/nanovms/nanos); [ops-examples](https://github.com/nanovms/ops-examples)). But no named production Rust customer was found, and the vendor does not publish telemetry by design (same interview), so production claims are self-reported.
- **Firecracker prior art mostly uses a base rootfs, not "no base image".** Fly.io runs Firecracker microVMs but boots ordinary Linux images and terminates TLS at its Rust `fly-proxy` ([Fly architecture, accessed 2026-12-12](https://docs.fly.io/reference/architecture)). AWS Lambda's microVM images are built from container images and snapshotted ([Lambda microVM images, accessed 2026-12-12](https://docs.aws.amazon.com/lambda/latest/dg/microvms-images-snapshots.html)). The earliest public Rust-on-Firecracker sample (a Gotham web server) used an Alpine ext4 rootfs ([andynog sample, 2018-era Firecracker v0.13](https://github.com/andynog/firecracker-microvm-samples/blob/master/microvm-web-server/README.md)). Recent hobby projects likewise build a rootfs from a container image ([Rabzelj, 2026-02-27](https://rabzelj.com/blog/serverless-platform-firecracker-vm)). The mainstream is "minimal base image + platform TLS", not "no base image + in-VM TLS".

### Failure stories and sharp edges

- **Fly.io resume race (September 2025).** About 0.6% of machine resumes failed because the supervisor saw the Firecracker API socket file before `listen()` had been called; the fix was retrying `ECONNREFUSED` ([Fly community, 2025-09-24](https://community.fly.io/t/more-reliable-machine-resumes/26007)). This is the class of bug you inherit when you own the VMM/client plumbing rather than a container runtime.
- **Firecracker snapshots do not include the disk or network state**, and TCP connections are not guaranteed to survive; the docs are explicit ([Firecracker snapshot docs, accessed 2026-12-12](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md)). Any "fast restart" story that assumes otherwise is wrong.
- **Firecracker GDB is explicitly not for production**, and the serial console is a guest-controllable log sink that should be rate-limited or disabled ([Firecracker gdb docs](https://github.com/firecracker-microvm/firecracker/blob/main/docs/gdb-debugging.md); [prod host setup](https://github.com/firecracker-microvm/firecracker/blob/main/docs/prod-host-setup.md)).
- **Unikraft Cloud limits showed up in a real PoC.** Tyk's May 2025 PoC found the platform single-core at the time, a file-descriptor limit of 1024 versus Tyk's recommended 80,000, and faster boot with 1024 MB than 512 MB ([Tyk, 2025-05-15](https://tyk.io/blog/deploying-tyk-with-unikraft-exploring-the-alignment-of-unikernels-with-api-gateways)). Those numbers may have changed, but they are the kind of platform constraint a connection-heavy MCP service must check.
- **The unikernel ecosystem is small and uneven.** Nanos release 0.1.54 (2025-06-05) to 0.1.55 (2026-04-26) is an eleven-month gap; 0.1.56 followed on 2026-09-21 ([Nanos releases, accessed 2026-12-12](https://github.com/nanovms/nanos/releases)). Binary builds from NanoVMs require a commercial subscription for organizations over 50 employees ([Nanos README](https://github.com/nanovms/nanos)). Unikraft raised a $6M seed in October 2025 ([BusinessWire, 2025-10-10](https://www.businesswire.com/news/home/20251009046776/en/Unikraft-Launches-With-%246M-to-Drive-Dramatic-New-Efficiencies-in-Scale-and-Cost-for-Cloud-Computing-in-the-AI-Era)); it is a startup, and the core is still 0.x (0.21 in April 2026).
- **The hype did not turn into a general-purpose platform.** A 2021 podcast revisited in November 2026 concluded that "the hype collapsed, unikernels stayed niche, and they might find a niche again in AI workloads where boot speed matters" ([DevSecOps podcast, updated 2026-11-13](https://devsecops.fm/episodes/029-unikernels)). That is consistent with the prior art above: unikernels are real in specific platforms, not the default way to run a web service.

## 6. Decision analysis

### Is it a hard requirement, a preference, or a mis-specification?

**It is a preference with a hard core, and its literal wording is a mis-specification.**

- The hard core worth keeping: **no general-purpose distro userland in the production artifact**, no shell, no package manager, no unused services; reproducible build; small attack surface; a single process that is the app.
- The mis-specified part: "no base image" as an absolute. Firecracker requires a kernel image; a unikernel is a kernel image; a scratch image still needs a host kernel. The only coherent absolute is "no *distribution* base layer", which is a packaging and composition rule, not a VMM feature.
- The expensive, optional part: **unikernel** specifically. It is a legitimate preference if boot density, scale-to-zero, or the reduced trusted computing base is a real product driver. Nothing in the current effort establishes that. An MCP graph provider is a long-lived, stateful service whose value is retrieval quality, not 20 ms cold starts; scale-to-zero is a hosting-cost optimisation, not a domain requirement.

### Cost ranking (relative, not measured)

| Option | Incremental engineering cost | Meets "no distro userland" | In-app TLS | Persistent graph store | Main risk |
|---|---|---|---|---|---|
| **Static musl Rust + Firecracker (kernel + initramfs, data on virtio-blk)** | Low | Yes | Yes, `rustls` (musl supported) | Yes, separate volume | You own kernel/rootfs build and crash forensics |
| **Static musl Rust + Firecracker (one-binary ext4 rootfs)** | Low–medium | Yes | Yes | Yes, rootfs or data disk | Rootfs build tooling; disk/snapshot discipline |
| **Unikraft Cloud, kernel-less image, gateway TLS** | Medium | Yes (EROFS rootfs, no userland) | No (gateway terminates) | Yes, volumes | Historically single-core micro instances, POSIX gaps, platform lock-in |
| **Self-hosted Unikraft, in-app OpenSSL** | High | Yes | Yes, but via OpenSSL, not rustls | Yes, 9pfs/virtiofs; locking stubs | Tier-3 Rust target, lwIP, 0.x APIs, filesystem maturity |
| **Nanos** | Medium | Yes | Yes, mbedtls/`tls` klib | Separate volumes; restart durability undocumented | Small vendor, uneven releases, subset syscalls |
| **Bare-metal Rust** | Very high | Yes | Yes, `rustls` no_std | You write the storage stack | Contradicts microVM; no production prior art |

### Recommendation

1. **Restate the constraint** in the spec as: "production artifact contains no general-purpose base image: a single static Rust binary, no shell, no package manager, no distro userland; the guest is a minimal Linux kernel supplied by the platform or built with the service." That is satisfiable and testable.
2. **Default implementation shape:** static `x86_64-unknown-linux-musl` Rust service, `rustls` with the `ring` or `aws-lc-rs` provider, run as the only process in a Firecracker guest. Boot from a kernel + initramfs (no rootfs disk) and put the graph on a separate virtio-blk volume, or use a one-binary ext4 rootfs if the store needs a normal filesystem. Keep a separate debug image with a shell and gdbserver; production keeps none.
3. **Decide TLS termination explicitly.** If the service runs behind a platform gateway (Unikraft Cloud, Fly, an ALB/API gateway), the endpoint is encrypted in transit but the app sees plaintext, and "authenticated encrypted endpoint" is a platform property. If end-to-end encryption into the process is required, the app must terminate TLS; that rules out Unikraft Cloud's public services and points to the static-musl/Firecracker or Nanos shapes.
4. **Only pay for a unikernel if a driver is named.** If scale-to-zero per request or unikernel isolation is a real product requirement, run a short spike (one week) on Unikraft Cloud kernel-less images with a volume, measuring: first-request latency, file-descriptor ceiling, store behaviour on the volume, and crash diagnosis via logs. If the spike fails, fall back to shape 2 with no loss to the domain work.
5. **Do not do bare-metal Rust for this service.** It contradicts the microVM input and turns a domain problem into a kernel/driver problem.

### What would change the answer

- A hard multi-tenant isolation requirement with untrusted code in the same service → unikernel or microVM both qualify; the unikernel's smaller TCB becomes a stronger argument.
- A requirement that the graph store survive host loss without an external database → managed volumes and snapshot discipline matter more than the guest shape; verify the chosen platform's volume semantics first.
- A requirement to terminate TLS with a customer-supplied certificate inside the process → Unikraft Cloud is out; Nanos or static-musl/Firecracker.
- A requirement for per-request isolation at thousands of requests per second → boot time becomes a first-class metric; the unikernel option deserves a real benchmark.

## 7. Where the evidence is thin or contradictory

- **No standard definition of "no base image".** The phrase is used loosely by platforms (Unikraft Cloud's "kernel-less image" is the closest formal equivalent) and by container tooling (`FROM scratch`). The two are not the same thing. This report treats the requester's phrase as ambiguous by design; the resolution depends on which layer they mean.
- **No public `rustls`-on-Unikraft example was found.** The OpenSSL path is proven; the rustls path is not. This is a gap in public evidence, not proof that it fails.
- **No published build-time benchmarks.** Claims about Unikraft build time versus Firecracker image build time are qualitative in this report. The only concrete latency numbers found are boot/first-response measurements from guides and issues.
- **Unikraft Cloud limits are time-sensitive.** The 1024-fd and single-core findings come from a May 2025 PoC and may be stale; the current instance API advertises vertical scaling of vCPUs and memory ([instances docs, accessed 2026-12-12](https://unikraft.com/docs/platform/instances)), which suggests the single-core limitation may have changed. Verify before relying on either number.
- **Vendor production claims are self-reported.** Unikraft's customer stories and Nanos's "production" language are first-party marketing unless independently corroborated. Prisma's engineering post is the strongest third-party corroboration found.
- **Some operational detail comes from secondary write-ups.** Where a claim rests on a blog rather than project docs (for example, Firecracker's boot-time breakdown), it is not used to support a decision-critical claim here.

## Key sources and dates

| Source | Date | Used for |
|---|---|---|
| [Firecracker `initrd.md`](https://github.com/firecracker-microvm/firecracker/blob/main/docs/initrd.md) | accessed 2026-12-12 | Rootfs-less boot is supported; no root drive with initrd |
| [Firecracker snapshot docs](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md) | accessed 2026-12-12 | Disk/network not in snapshot; TCP loss |
| [Firecracker gdb docs](https://github.com/firecracker-microvm/firecracker/blob/main/docs/gdb-debugging.md) | accessed 2026-12-12 | GDB not for production |
| [Firecracker metrics docs](https://github.com/firecracker-microvm/firecracker/blob/main/docs/metrics.md) | accessed 2026-12-12 | VMM-only metrics, 60 s flush |
| [Firecracker prod host setup](https://github.com/firecracker-microvm/firecracker/blob/main/docs/prod-host-setup.md) | accessed 2026-12-12 | Serial console risk |
| [Unikraft Cloud services](https://unikraft.com/docs/platform/services) | accessed 2026-12-12 | Gateway TLS termination; port handler rules |
| [Unikraft Cloud volumes](https://unikraft.com/docs/platform/volumes) | accessed 2026-12-12 | Persistent volumes across restarts |
| [Unikraft Cloud images](https://unikraft.com/docs/platform/images) | accessed 2026-12-12 | Kernel-less images and platform kernel |
| [Unikraft Cloud instances](https://unikraft.com/docs/platform/instances) | accessed 2026-12-12 | Stop reasons, logs/metrics, micro = Firecracker |
| [Unikraft 0.21 release](https://unikraft.org/blog/2026-04-20-unikraft-releases-v0.21.0) | 2026-04-20 | Crash screen, VirtioFS |
| [Unikraft filesystem stack](https://unikraft.org/blog/2025-09-09-unikraft-filesystem-stack) | 2025-09-09 | New VFS; no persistent drivers in 0.20 |
| [Unikraft `fdctl.c`](https://github.com/unikraft/unikraft/blob/staging/lib/posix-fdio/fdctl.c) | accessed 2026-12-12 | fcntl/flock stubs |
| [rustc Unikraft target](https://doc.rust-lang.org/stable/rustc/platform-support/unikraft-linux-musl.html) | accessed 2026-12-12 | Tier 3, no prebuilt std, lwIP not default |
| [Rust musl target spec](https://github.com/rust-lang/rust/blob/main/compiler/rustc_target/src/spec/targets/x86_64_unknown_linux_musl.rs) | accessed 2026-12-12 | Static CRT default |
| [Rust musl 1.2.5 blog](https://blog.rust-lang.org/2025/12/05/Updating-musl-1.2.5) | 2025-12-05 | musl version in Rust 1.93 |
| [rustls 0.23.0](https://github.com/rustls/rustls/releases/tag/v%2F0.23.0) | 2024-02-29 | no_std; aws-lc-rs default |
| [aws-lc-rs platform support](https://awslabs.github.io/aws-lc-rs/platform_support.html) | accessed 2026-12-12 | musl support; no Unikraft listed |
| [redb design](https://github.com/cberner/redb/blob/master/docs/design.md) | accessed 2026-12-12 | fsync/atomic-write assumptions |
| [LMDB docs](http://www.lmdb.tech/doc/index.html) | accessed 2026-12-12 | mmap and lock-file requirements |
| [Docker base images](https://docs.docker.com/build/building/base-images) | 2026-06-30 | `scratch` semantics and missing CA certs |
| [Tyk/Unikraft PoC](https://tyk.io/blog/deploying-tyk-with-unikraft-exploring-the-alignment-of-unikernels-with-api-gateways) | 2025-05-15 | Single core, 1024 fd, boot/memory observations |
| [KraftKit issue 2342](https://github.com/unikraft/kraftkit/issues/2342) | 2025-06-18 | 6 s first response; DHCP suspicion |
| [Fly resume fix](https://community.fly.io/t/more-reliable-machine-resumes/26007) | 2025-09-24 | 0.6% resume failures |
| [Nanos releases](https://github.com/nanovms/nanos/releases) | accessed 2026-12-12 | Release cadence |
| [Nanos klibs](https://github.com/nanovms/ops-documentation/blob/master/klibs.md) | accessed 2026-12-12 | tls/acme/syslog/cloudwatch klibs |
| [Nanos volumes](https://github.com/nanovms/ops-documentation/blob/master/volumes.md) | accessed 2026-12-12 | Persistent volumes |
| [DevSecOps podcast, ep. 29](https://devsecops.fm/episodes/029-unikernels) | updated 2026-11-13 | Unikernel niche verdict |
| [Unikraft customer stories](https://unikraft.com/customer-stories) | last updated 2026-12-08 | Production adopters |
| [Prisma unikernel post](https://www.prisma.io/blog/cloudflare-unikernels-and-bare-metal-life-of-a-prisma-postgres-query) | 2025-02-05 | Third-party production corroboration |
