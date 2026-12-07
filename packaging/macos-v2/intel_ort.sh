#!/usr/bin/env bash
# Runs a command in v2/ with `ort` 2.0.0-rc.10 (ONNX Runtime 1.22): the
# version Intel Macs keep (issue #89). ONNX Runtime publishes no Intel macOS
# build after 1.23, and `ort` 2.0.0-rc.15 (ONNX Runtime 1.31, every other
# target) ships none. Cargo holds one `ort` per lockfile, so for the command
# the `ort` line of v2/whispy-core/Cargo.toml and v2/Cargo.lock are swapped
# for their Intel versions (intel-ort.lock, next to this script), then put
# back, even when the command fails.
#
# Usage: packaging/macos-v2/intel_ort.sh cargo build --release --locked -p whispy2
#        (on an Apple Silicon Mac, add --target x86_64-apple-darwin to check it)
#
# intel-ort.lock is v2/Cargo.lock resolved with that `ort` line. After a
# dependency change, refresh it (Cargo moves only what the change needs):
#   packaging/macos-v2/intel_ort.sh sh -c 'cargo metadata --format-version 1 >/dev/null && cp Cargo.lock ../packaging/macos-v2/intel-ort.lock'
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
V2="$(cd "$SCRIPT_DIR/../.." && pwd)/v2"
MANIFEST="$V2/whispy-core/Cargo.toml"
LOCK="$V2/Cargo.lock"
CURRENT='ort = { version = "=2.0.0-rc.15", default-features = false, features = ["std", "download-binaries", "copy-dylibs", "tls-rustls"] }'
INTEL='ort = { version = "=2.0.0-rc.10", default-features = false, features = ["std", "download-binaries", "copy-dylibs"] }'

[ "$#" -gt 0 ] || { echo "usage: $0 <command...>" >&2; exit 2; }
grep -qxF "$CURRENT" "$MANIFEST" || { echo "$MANIFEST has no line: $CURRENT" >&2; exit 1; }

SAVED="$(mktemp -d)"
cp "$MANIFEST" "$SAVED/Cargo.toml"
cp "$LOCK" "$SAVED/Cargo.lock"
restore() { cp "$SAVED/Cargo.toml" "$MANIFEST"; cp "$SAVED/Cargo.lock" "$LOCK"; rm -rf "$SAVED"; }
trap restore EXIT

while IFS= read -r line || [ -n "$line" ]; do
    if [ "$line" = "$CURRENT" ]; then printf '%s\n' "$INTEL"; else printf '%s\n' "$line"; fi
done < "$SAVED/Cargo.toml" > "$MANIFEST"
cp "$SCRIPT_DIR/intel-ort.lock" "$LOCK"

(cd "$V2" && "$@")
