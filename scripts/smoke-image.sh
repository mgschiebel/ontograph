#!/usr/bin/env bash
# Copyright (C) 2026 Michael Schiebel
# SPDX-License-Identifier: AGPL-3.0-only
# Smoke the release image (ticket #63): stdio, loopback HTTP, and no runtime userland.
# Usage: scripts/smoke-image.sh [image]   (default: ontograph:local)
set -euo pipefail
cd "$(dirname "$0")/.."

engine="${CONTAINER_ENGINE:-}"
if [[ -z "$engine" ]]; then
    for candidate in podman docker; do
        if command -v "$candidate" >/dev/null 2>&1; then engine="$candidate"; break; fi
    done
fi
[[ -n "$engine" ]] || { echo "no podman or docker on PATH" >&2; exit 1; }
image="${1:-ontograph:local}"
root=$(mktemp -d "${TMPDIR:-/tmp}/ontograph-image.XXXXXX")
mkdir -p "$root/data"
trap 'rm -rf "$root"' EXIT

echo "1. install the example pack into a mounted store"
"$engine" run --rm \
    -v "$root/data:/data" \
    -v "$PWD/docs/examples/minimal-pack:/pack:ro" \
    "$image" install /data/store /pack

echo "2. stdio discover"
frames='{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{}}'
printf '%s\n' "$frames" | "$engine" run --rm -i -v "$root/data:/data" \
    -e ONTOGRAPH_RUNTIME_DIR=/data/run "$image" |
    grep -q '"id":"graph-rag-minimal-pack"'
echo "   discover reports the installed pack"

echo "3. loopback HTTP (host network: the binary keeps its loopback-only guard)"
port=18763
name="ontograph-smoke-$$"
"$engine" run --rm --name "$name" --network host -v "$root/data:/data" "$image" \
    /data/store --http "127.0.0.1:$port" >/dev/null 2>&1 &
server=$!
trap '"$engine" rm -f "$name" >/dev/null 2>&1 || true; kill "$server" 2>/dev/null || true; rm -rf "$root"' EXIT
for _ in $(seq 1 50); do
    code=$(curl -s -o /dev/null -w '%{http_code}' -X POST \
        -H 'Content-Type: application/json' \
        -d '{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{}}' \
        "http://127.0.0.1:$port/mcp" 2>/dev/null || true)
    [[ "$code" == 200 ]] && break
    sleep 0.1
done
[[ "$code" == 200 ]] || { echo "POST /mcp -> ${code:-no reply}" >&2; exit 1; }
echo "   POST /mcp -> 200"
"$engine" rm -f "$name" >/dev/null 2>&1 || true
kill "$server" 2>/dev/null || true
wait "$server" 2>/dev/null || true

echo "4. no distro userland in the runtime artefact"
if "$engine" run --rm --entrypoint /bin/sh "$image" -c true >/dev/null 2>&1; then
    echo "a shell ran inside the image" >&2
    exit 1
fi
echo "   /bin/sh absent"
echo "ok: $image"
