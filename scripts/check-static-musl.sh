#!/usr/bin/env bash
# Copyright (C) 2026 Michael Schiebel
# SPDX-License-Identifier: AGPL-3.0-only
# Acceptance criterion 1 (ticket #36): one stripped static-musl binary at or under the T1
# ≤8 MiB boundary. The `smoke` acceptance fixture is not counted as the deliverable.
# Optional argument: deliverable binary name.
set -euo pipefail
cd "$(dirname "$0")/.."

target="x86_64-unknown-linux-musl"
release_dir="target/$target/release"

cargo build --release --bins --target "$target" --locked

if [[ $# -gt 0 ]]; then
    bin="$release_dir/$1"
else
    mapfile -t bins < <(find "$release_dir" -maxdepth 1 -type f -executable | sort)
    candidates=()
    for candidate in "${bins[@]}"; do
        [[ "$(basename "$candidate")" == smoke ]] || candidates+=("$candidate")
    done
    [[ ${#candidates[@]} -eq 1 ]] || {
        echo "expected one deliverable binary in $release_dir, found: ${candidates[*]:-none}" >&2
        exit 1
    }
    bin="${candidates[0]}"
fi
[[ -f "$bin" ]] || { echo "missing binary: $bin" >&2; exit 1; }

file_out=$(file -b "$bin")
[[ "$file_out" == *"statically linked"* || "$file_out" == *"static-pie linked"* ]] ||
    { echo "not static: $file_out" >&2; exit 1; }
[[ "$file_out" == *"stripped"* ]] || { echo "not stripped: $file_out" >&2; exit 1; }

bytes=$(stat -c %s "$bin")
limit=$((8 * 1024 * 1024))
[[ "$bytes" -le "$limit" ]] || { echo "over T1: $bytes bytes > $limit" >&2; exit 1; }

# Criterion 2 guard at the build graph level: no C/C++-compiling or bindgen build crate.
tree_file=$(mktemp "${TMPDIR:-/tmp}/ontograph-cargo-tree.XXXXXX")
trap 'rm -f "$tree_file"' EXIT
cargo tree -e normal,build --target "$target" --locked > "$tree_file"
if grep -Eq '(^| )(cc|bindgen|cmake|pkg-config) v[0-9]| -sys v[0-9]' "$tree_file"; then
    echo "C/C++ build crate in the dependency graph" >&2
    exit 1
fi

echo "ok: $(basename "$bin") $bytes bytes (T1 limit $limit), static, stripped"
