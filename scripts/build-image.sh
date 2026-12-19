#!/usr/bin/env bash
# Copyright (C) 2026 Michael Schiebel
# SPDX-License-Identifier: AGPL-3.0-only
# Build the release OCI image (ticket #63): static-musl binary, FROM scratch, no userland.
# The build context is target/image, which contains only the binary — never the repository.
# Optional env: CONTAINER_ENGINE (podman|docker), IMAGE (tag), VERSION (label).
set -euo pipefail
cd "$(dirname "$0")/.."

engine="${CONTAINER_ENGINE:-}"
if [[ -z "$engine" ]]; then
    for candidate in podman docker; do
        if command -v "$candidate" >/dev/null 2>&1; then engine="$candidate"; break; fi
    done
fi
[[ -n "$engine" ]] || { echo "no podman or docker on PATH" >&2; exit 1; }

image="${IMAGE:-ontograph:local}"
version="${VERSION:-$(git describe --always --dirty 2>/dev/null || echo dev)}"
target="x86_64-unknown-linux-musl"
bin="target/$target/release/ontograph"

# The size/purity gate: static, stripped, <= T1 8 MiB, no C/C++ build crate.
scripts/check-static-musl.sh ontograph

context="target/image"
rm -rf "$context"
mkdir -p "$context"
cp "$bin" "$context/ontograph"

"$engine" build --build-arg "VERSION=$version" -t "$image" -f Containerfile "$context"

bytes=$(stat -c %s "$bin")
image_bytes=$("$engine" image inspect --format '{{.Size}}' "$image")
printf 'binary: %s bytes (%.2f MiB)\nimage:  %s bytes (%.2f MiB)\ntag:    %s\n' \
    "$bytes" "$(awk "BEGIN{print $bytes/1048576}")" \
    "$image_bytes" "$(awk "BEGIN{print $image_bytes/1048576}")" "$image"
