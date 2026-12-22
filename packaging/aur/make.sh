#!/usr/bin/env bash
# Writes the AUR package `whispy2-bin` for one release into a folder: PKGBUILD,
# .SRCINFO and whispy2-bin.install, ready to push. Publishes nothing.
#
#   packaging/aur/make.sh <version> <folder with SHA256SUMS-x86_64 and -aarch64> <output folder>
#
# The name `whispy` is taken on the AUR by another dictation app. release.yml
# attaches the three files to each release, as whispy2-bin-aur.tar.gz.
set -euo pipefail
version=${1:?version} sums=${2:?folder of the SHA256SUMS files} out=${3:?output folder}
here=$(cd "$(dirname "$0")" && pwd)
sum() { # sum <arch>
    local hash
    hash=$(awk -v f="whispy2-$version-linux-$1.tar.gz" '$2 == f {print $1}' "$sums/SHA256SUMS-$1")
    [ "${#hash}" = 64 ] || { echo "[FAIL] no hash for $1 $version in $sums" >&2; exit 1; }
    echo "$hash"
}
x86_64=$(sum x86_64) aarch64=$(sum aarch64)
mkdir -p "$out"
for file in PKGBUILD .SRCINFO; do
    sed "s/@VERSION@/$version/g; s/@SHA256_X86_64@/$x86_64/; s/@SHA256_AARCH64@/$aarch64/" "$here/$file.in" > "$out/$file"
done
cp "$here/whispy2-bin.install" "$out/"
