# Spike #16: static-musl Rust as the sole guest process in a Firecracker microVM

Run 12 December 2026 on the build host (`/dev/kvm` present, 24 cores, 93 GB RAM). Spike work is under `/tmp/opencode/spike-16`; no repo source was modified except this report.

**Verdict: PASS.** All four criterion gates passed on the final run: musl build under budget, KVM boot with serial-only observability, a real TLS 1.3 handshake terminating in in-guest `rustls` with a valid MCP `initialize` response, and a fact written on a virtio-blk ext4 volume that was read back after the VM process was killed and a fresh Firecracker instance booted on the same volume. Earlier attempts failed, including two durability failures, recorded below under **Surprise**.

## Hypothesis (verbatim from issue #16)

> A static-musl Rust binary can run as the sole guest process in a Firecracker microVM, terminate TLS with `rustls`, serve one MCP request, and keep its graph data on a volume that survives a VM restart — with no distro userland anywhere in the artifact.

## Pass/fail criterion (verbatim from issue #16)

> - Build: `cargo build --target x86_64-unknown-linux-musl`, binary under a size budget, initramfs assembled without a package manager.
> - Boot: guest reaches the server with serial-console output as the only observability.
> - TLS: a client completes a TLS handshake and gets a valid MCP response over it.
> - Durability: write a fact, restart the VM, read the fact back.
> - Every failure counts. If `/dev/kvm` is unavailable on the build host, the ticket is blocked, and that fact is recorded rather than worked around silently.

The size budget was fixed before the first build at **8 MiB (8,388,608 bytes)** for the stripped guest binary.

## What was built

One Rust crate, `spike16-init`, built for `x86_64-unknown-linux-musl` and run as PID 1 from an initramfs. The same binary does everything in the guest; there is no shell, no `ip`, no `mount` utility, no dynamic loader, no second process.

Guest responsibilities implemented in the binary:

1. Mount `devtmpfs` on `/dev` (see Surprise), wait for `/dev/vda`, mount the attached 16 MiB ext4 volume on `/data`.
2. On the first boot: write `/data/fact.json`, `fsync` the file and call `sync(2)`, log the fact to the serial console, then serve TLS on `0.0.0.0:8443`.
3. On a later boot with the persisted fact present: read it back, log it, and hold the process alive so the host can capture the console.

TLS is `rustls` 0.23.49 with the `ring` 0.17.14 provider, a self-signed RSA-2048 certificate embedded as DER in the binary, and an in-guest `TcpListener` over the kernel's TCP stack. The server speaks newline-delimited JSON-RPC 2.0 over the TLS stream and returns an MCP `initialize` result (protocol version `2025-06-18`, `capabilities.tools`, `serverInfo`). The transport is a deliberate simplification of MCP's stdio/Streamable-HTTP transports; the JSON-RPC response itself is a valid MCP `initialize` result.

Artifacts and where they came from:

| Piece | What it is | Origin |
|---|---|---|
| Kernel | `vmlinux` 6.18.62, 40,868,128 B (39 MiB), uncompressed ELF | Prebuilt Kata Containers kernel already on the host (`/opt/kata/share/kata-containers/vmlinux-6.18.62-211`); not built in this spike |
| Initramfs | `cpio -H newc` + `gzip -9`, 700,786 B; contains `/init` (1,307,384 B) and empty `dev proc sys tmp` directories only | Assembled with `cpio` and `gzip`; no package manager |
| Guest binary | static-pie, stripped, 1,307,384 B (1.25 MiB) | `cargo build --release --target x86_64-unknown-linux-musl` |
| Data volume | 16 MiB ext4 image, host file backed by Firecracker virtio-blk as `/dev/vda` | `truncate` + `mkfs.ext4 -F -q` |
| VMM | Firecracker v1.12.1 | Downloaded release tarball, installed in `~/.local/bin` |
| C toolchain | `x86_64-linux-musl-gcc` 11.2.1 (musl-cross) | User-level download, needed by `ring`'s C/assembly build |

Host toolchain: rustc/cargo 1.100.1, rustup musl target added user-level. Root was not used anywhere: the tap device and both Firecracker boots run inside `unshare -Urn` (unprivileged user + network namespace), where `ip tuntap add` and `/dev/kvm` are both available.

## Actual commands

```bash
# toolchain (user-level only)
rustup target add x86_64-unknown-linux-musl
curl -sSL -o musl-cross.tgz https://musl.cc/x86_64-linux-musl-cross.tgz && tar xzf musl-cross.tgz
curl -sSL -o firecracker.tgz \
  https://github.com/firecracker-microvm/firecracker/releases/download/v1.12.1/firecracker-v1.12.1-x86_64.tgz
install -m755 release-v1.12.1-x86_64/firecracker-v1.12.1-x86_64 ~/.local/bin/firecracker

# build guest binary, certs, initramfs, size check
cd /tmp/opencode/spike-16
export CC_x86_64_unknown_linux_musl=$PWD/x86_64-linux-musl-cross/bin/x86_64-linux-musl-gcc
export AR_x86_64_unknown_linux_musl=$PWD/x86_64-linux-musl-cross/bin/x86_64-linux-musl-ar
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=$CC_x86_64_unknown_linux_musl
cargo build --release --target x86_64-unknown-linux-musl
x86_64-linux-musl-cross/bin/x86_64-linux-musl-strip target/x86_64-unknown-linux-musl/release/spike16-init
( cd artifacts/initramfs && find . -print0 | cpio --null -o -H newc | gzip -9 ) > artifacts/initramfs.cpio.gz

# data volume
truncate -s 16M artifacts/data.img && mkfs.ext4 -F -q -L graphdata artifacts/data.img

# boot + TLS client + kill + second boot + read-back, all rootless
unshare -Urn bash build/run.sh
```

Firecracker was launched with `--config-file artifacts/fc.json --no-api` and the guest kernel arguments:

```text
console=ttyS0 reboot=k panic=1 pci=off nomodules \
ip=169.254.0.2::169.254.0.1:255.255.255.0::eth0:off rdinit=/init
```

Firecracker itself appends `virtio_mmio.device=4K@0xd0000000:5 virtio_mmio.device=4K@0xd0001000:6`, visible in the serial log. The host side of the tap is `169.254.0.1/24`; the guest is `169.254.0.2` configured by the kernel's `IP_PNP` static configuration before `/init` runs. The TLS client is a Python `ssl` client (`build/client.py`) running in the host network namespace, connecting across the tap to `169.254.0.2:8443` with the embedded certificate as its CA. It is not a loopback client inside the guest.

## Raw output

### Boot, phase 1 (serial console, excerpt)

```text
2026-12-12T12:41:07.920464339 [anonymous-instance:main] Running Firecracker v1.12.1
2026-12-12T12:41:07.942055189 [anonymous-instance:main] Successfully started microvm that was configured from one single json
[    0.000000] Linux version 6.18.62 (...) #1 SMP Tue Nov 17 12:01:13 UTC 2026
[    0.000000] Command line: console=ttyS0 reboot=k panic=1 pci=off nomodules ip=169.254.0.2::169.254.0.1:255.255.255.0::eth0:off rdinit=/init virtio_mmio.device=4K@0xd0000000:5 virtio_mmio.device=4K@0xd0001000:6
[    0.000000] Hypervisor detected: KVM
[    0.384618] virtio_blk virtio0: 1/0/0 default/read/poll queues
[    0.386740] virtio_blk virtio0: [vda] 32768 512-byte logical blocks (16.8 MB/16.0 MiB)
[    0.470063] IP-Config: Complete:
[    0.470888]      device=eth0, hwaddr=06:00:ac:10:00:02, ipaddr=169.254.0.2, mask=255.255.255.0, gw=169.254.0.1
[    0.487139] Run /init as init process
SPIKE16 INIT_START pid1 static-musl-initramfs
SPIKE16 MOUNT_DEVTMPFS ok
SPIKE16 MOUNT_OK /dev/vda -> /data fstype=ext4
SPIKE16 DURABLE_WRITE {"subject":"spike16","predicate":"ran_on","object":"firecracker_microvm","note":"written_once_before_restart"}
SPIKE16 TLS_LISTEN 0.0.0.0:8443
```

`Hypervisor detected: KVM` is the guest side of the requirement; Firecracker does not start without a usable `/dev/kvm`. No distribution userland appears anywhere in the boot: the kernel's last userspace handoff is directly to our `/init`. The full log also contains `virtio-mmio ... error -16: can't request region for resource` for both mmio devices before the successful `virtio_blk virtio0` probe; the duplicate registration (Firecracker's device arguments plus the kernel's own enumeration) is harmless here, but it is the kind of kernel-argument noise a minimal image will keep producing.

### TLS handshake and MCP response (host-side client, over virtio-net/tap)

```text
TLS_OK version=TLSv1.3 cipher=('TLS_AES_256_GCM_SHA384', 'TLSv1.3', 256) peer_subject=((('commonName', 'graph-rag-spike'),),)
MCP_RESPONSE {"id":1,"jsonrpc":"2.0","result":{"capabilities":{"tools":{"listChanged":false}},"protocolVersion":"2025-06-18","serverInfo":{"name":"graph-rag-spike","version":"0.1.0"}}}
CLIENT_PASS
```

Guest-side serial record of the same exchange:

```text
SPIKE16 MCP_REQ {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "spike16-client", "version": "0.1.0"}}}
SPIKE16 MCP_RESP {"id":1,"jsonrpc":"2.0","result":{"capabilities":{"tools":{"listChanged":false}},"protocolVersion":"2025-06-18","serverInfo":{"name":"graph-rag-spike","version":"0.1.0"}}}
SPIKE16 TLS_STREAM_OK
SPIKE16 TLS_DONE version=Some(TLSv1_3) cipher=Some("TLS13_AES_256_GCM_SHA384")
```

The client used `ssl.create_default_context(cafile=...)` with certificate and hostname verification enabled (SAN `IP:169.254.0.2`), so this is a verified handshake, not an unverified one.

### Restart durability (phase 2, fresh Firecracker process, same volume file)

Phase 1 ends by killing the Firecracker process after the fact is fsynced; the guest gets no unmount and no clean shutdown. A second Firecracker instance boots the same `data.img`:

```text
2026-12-12T12:41:08.754558542 [anonymous-instance:main] Running Firecracker v1.12.1
[    0.000000] Linux version 6.18.62 (...)
[    0.000000] Command line: console=ttyS0 ... rdinit=/init virtio_mmio.device=...
SPIKE16 INIT_START pid1 static-musl-initramfs
SPIKE16 MOUNT_DEVTMPFS ok
SPIKE16 MOUNT_OK /dev/vda -> /data fstype=ext4
SPIKE16 DURABLE_READ {"subject":"spike16","predicate":"ran_on","object":"firecracker_microvm","note":"written_once_before_restart"}
SPIKE16 PHASE_RESTART_DONE
```

Host-side confirmation that the data is on the volume, not in the initramfs, read directly from the image file after both VMs exited:

```text
$ debugfs -R 'cat fact.json' artifacts/data.img
{"subject":"spike16","predicate":"ran_on","object":"firecracker_microvm","note":"written_once_before_restart"}
```

The initramfs contains only the binary and empty directories, so the fact could not have come from anywhere except the volume:

```text
$ gzip -dc artifacts/initramfs.cpio.gz | cpio -itv
drwxr-xr-x   6 mike mike 0 .
-rwxr-xr-x   1 mike mike 1307384 init
drwxr-xr-x   2 mike mike 0 tmp
drwxr-xr-x   2 mike mike 0 sys
drwxr-xr-x   2 mike mike 0 proc
drwxr-xr-x   2 mike mike 0 dev
```

## Measurements

| Measurement | Value |
|---|---|
| Guest binary, stripped | 1,307,384 B (1.25 MiB), budget 8 MiB |
| Initramfs (`cpio` + `gzip -9`) | 700,786 B |
| Kernel (external, prebuilt) | 40,868,128 B (39 MiB) |
| Data volume | 16 MiB ext4, 32,768 512-byte sectors |
| Guest RAM / vCPUs | 256 MiB / 2 |
| Firecracker cold boot to `TLS_LISTEN` (wall, phase 1) | 734 ms |
| Cold boot to `DURABLE_READ` (wall, phase 2) | 631 ms |
| Whole two-boot + handshake + read-back test | 1,520 ms wall |
| TLS | TLS 1.3, `TLS_AES_256_GCM_SHA384` |
| Failed attempts before pass | 3 (1 Firecracker logger/config error, 2 durability failures; see Surprise) |

Boot time is measured from starting the Firecracker process to the first matching serial marker, polled at 100 ms, so it includes host launch overhead; the guest's own kernel log shows `/init` at 0.487 s of guest uptime. It is not a unikernel-class cold start, but it is well inside the range where an MCP backend start is not the user-visible bottleneck.

## Criterion checklist

| Gate | Result | Evidence |
|---|---|---|
| Build with `--target x86_64-unknown-linux-musl`, under a size budget | PASS | 1,307,384 B vs 8 MiB budget; static-pie ELF, no dynamic loader |
| Initramfs assembled without a package manager | PASS | `cpio` + `gzip` over one binary; contents listed above |
| Boot reaches the server, serial console the only observability | PASS | `Run /init as init process` → `TLS_LISTEN` on `ttyS0`; no shell, SSH, or agent in the guest, and no observability channel except the serial console |
| TLS handshake completed, valid MCP response | PASS | TLS 1.3 + `initialize` result verified by a CA-checking client across the tap |
| Fact written, VM restarted, fact read back | PASS | Phase 2 fresh Firecracker process reads the identical JSON; `debugfs` confirms it on the image |
| `/dev/kvm` availability | PASS | Present and world read-write; guest reports `Hypervisor detected: KVM` |

## Relation to issue #10

No contradiction. The spike positively confirms #10's recommended shape — static-musl Rust as the only process, kernel sockets, in-app `rustls`, graph data on a separate virtio-blk volume — and does so with evidence rather than the negative evidence #10 rested on. #10's specific negative claim was about Unikraft: on Unikraft the proven in-unikernel TLS path is OpenSSL and Unikraft Cloud terminates TLS at its gateway. That claim is about Unikraft, not Firecracker, and this spike does not test Unikraft. What this spike adds is that the *Firecracker* in-VM `rustls` path has no hidden blocker: verified TLS 1.3 termination from a musl binary works, with no gateway and no OpenSSL.

## Surprise

Two things were less boring than #10 implied. Neither overturns #10; both are refinements the service spec should carry.

1. **`CONFIG_DEVTMPFS_MOUNT=y` was not enough; a no-userland guest must mount `devtmpfs` itself.** The first build put only `/init` in the initramfs, with no `/dev` directory. `DEVTMPFS_MOUNT=y` could not mount on a mountpoint that did not exist in the cpio archive, so `/dev/vda` never appeared even though the kernel had already probed the disk (`virtio_blk virtio0: [vda] 32768 ...` in the log). The first durability attempt therefore failed with `MOUNT_FAIL /dev/vda never appeared` while TLS passed. The fix is two lines: include `dev/` in the archive *and* have PID 1 mount `devtmpfs` if the device is absent. The general point: "the app is the only process" does not mean "the app only serves requests"; PID 1 owns the small amount of kernel-facing setup that a distro init would otherwise do. This is consistent with #10's static-musl shape but is a real line item in the spec.
2. **`rustls` on musl is not a pure-Rust build.** `rustls` itself is Rust, but the `ring` provider compiles C and assembly, and for the musl target `cc` expects a musl-targeted C compiler. The build required downloading a musl-cross GCC 11.2.1 toolchain and setting `CC_x86_64_unknown_linux_musl`/`AR_x86_64_unknown_linux_musl`/`CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER`. That is a build-environment dependency, not a runtime one (the resulting binary is fully static), but it is more than `cargo build --target ...` on a stock host. A pure-Rust crypto provider would avoid it at the cost of a less-travelled TLS stack.

The first failure is reported as a failure, not folded into the pass. Attempt 1 never booted: Firecracker rejected its optional `logger` stanza while opening a log path whose directory existed (`Logger(LoggerUpdateError(Os { code: 2, kind: NotFound ... }))`); pre-creating the file let the next attempt boot, and the final configuration drops the logger because stderr plus the guest serial log carry all the evidence. Attempts 2 and 3 reached TLS but failed the durability gate for the `/dev` reason above. Attempt 4 passed all gates, and attempt 5 was a clean rerun from a fresh volume whose transcript excerpts appear above. The failure count is in the table for that reason: a TLS pass does not offset a durability fail.

## Honest limits of this result

- The kernel is a prebuilt Kata Containers `vmlinux`, not built or configured in this spike. It is a Linux kernel, so it does not weaken the "no distro userland" claim, but the artifact is not fully reproducible from this spike alone. Building a minimal `vmlinux` is a separate task.
- The MCP transport is newline-delimited JSON-RPC over TLS, not MCP's Streamable HTTP or stdio transport. The `initialize` result is valid MCP; HTTP framing, sessions, and streaming are untested.
- One request, one client, one host. No concurrency, load, reconnection, certificate rotation, or auth. The certificate is self-signed and embedded at build time.
- "Restart" is an abrupt process kill after `fsync`, not a clean shutdown. That is a stronger crash-consistency test for the fact than a graceful restart, but the ext4 journal replay path was not separately instrumented.
- Graph storage is a single JSON file written with `std::fs`; no redb/sled/property-graph crate was exercised. #10's claim that an embedded store assumes a normal filesystem is supported by ext4 mounting and ordinary file I/O, not by testing a specific store.
- Firecracker ran without the jailer, seccomp profile, or production tap ownership. The rootless user+net namespace made the test possible without root; it is not a deployment recommendation.

## Reproduction

Everything is in `/tmp/opencode/spike-16`: `src/main.rs`, `Cargo.toml`, `build/build.sh` (cert + musl build + size gate + initramfs), `build/client.py` (verified TLS client), `build/run.sh` (rootless tap, both Firecracker boots, markers and measurements), and `artifacts/` (`serial1.log`, `serial2.log`, `client1.log`, `run-output.log`, `data.img`, `initramfs.cpio.gz`). Re-run from a clean volume with:

```bash
cd /tmp/opencode/spike-16 && rm -f artifacts/data.img && bash build/build.sh && unshare -Urn bash build/run.sh
```
