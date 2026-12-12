Type: research
Status: resolved
Blocked by: —

## Question

What does "a Rust service in a microVM with no base image" actually cost, and is it viable for a network-facing TLS service?

Cover, with sources and dates:

- What "no base image" can mean in practice: unikernel (Unikraft, Nanos), Firecracker microVM with a rootfs-less initramfs, bare-metal Rust with a minimal kernel, or a statically linked musl binary in a scratch container. Which of these the phrase most plausibly refers to, and which are mutually exclusive.
- Networks and TLS in each: TCP/IP stack availability, rustls vs kernel socket support, and what unikernel targets do about TLS termination.
- Toolchain and allocator effects: static musl vs glibc dynamic, what a property-graph or embedded store crate assumes about the filesystem, and whether persistent storage survives a microVM restart.
- Build and deploy ergonomics: image build time, debug tooling, crash forensics, and observability without a shell.
- Prior art: production or credible projects running Rust services this way, and the failure stories.

Deliverable: a report that lets a decision be made on whether the no-base-image microVM constraint is a hard requirement worth paying for, a preference, or a mis-specification.

## Answer

It is a **preference with a cheap, hard core, and its literal wording is a mis-specification**. "No base image" is unsatisfiable as stated: Firecracker requires a guest kernel image, a unikernel *is* an app-stuffed kernel image, and `FROM scratch` still needs a host kernel (and a guest kernel if placed in a microVM). The only coherent absolute is "no general-purpose distribution userland in the production artifact" — a single static Rust binary, no shell, no package manager, no unused services. That is worth keeping because it is cheap and genuinely reduces attack surface; it does not require a unikernel. The realistic shapes are a static-musl Rust service as the sole process in a Firecracker guest (kernel + initramfs with the graph on a separate virtio-blk volume, or a one-binary ext4 rootfs), or a kernel-less image on a unikernel platform, and the first is materially less engineering for the same meaningful property ([report](../research/09-microvm-no-base-image.md)).

The expensive part is the unikernel specifically, and it is only justified by a named driver (scale-to-zero density, per-request isolation, or a smaller trusted computing base). Nothing in this effort establishes one: an MCP graph provider is a long-lived, stateful retrieval service, not a cold-start-sensitive function. The unikernel tax is concrete: the Rust target is Tier 3 with no prebuilt std and no test-suite support, networking comes from lwIP rather than kernel sockets, `fcntl`/`flock` are stubs, the new VFS shipped in 0.20 with no persistent drivers and only gained VirtioFS in 0.21, and on Unikraft the proven in-unikernel TLS path is OpenSSL, not rustls; on Unikraft Cloud public services TLS is always terminated at the gateway, so end-to-end TLS into the app is not available there. Against that, the static-musl path is boring and proven: `rustls` supports musl, the target is static by default, and the costs (musl allocator contention, no shell in the image, crash forensics via host tools/serial) are known and containable.

Resolution for the spec: restate the constraint as "no general-purpose base image / no distro userland", not "no image", and decide TLS termination explicitly — gateway termination is cheapest but makes the encrypted endpoint a platform property, while end-to-end encryption requires in-VM TLS and rules out Unikraft Cloud's public services. Pay for a unikernel only if a spike demonstrates the density or isolation driver on this workload; otherwise spend the effort on the ontology and retrieval domain, which is where the actual product risk sits. Bare-metal Rust is out: it contradicts the microVM input and turns a domain problem into a kernel-and-driver project.
