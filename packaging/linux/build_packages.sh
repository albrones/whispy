#!/usr/bin/env bash
# Builds Whispy's Linux packages for this machine's architecture into dist/:
#
#   whispy2-X.Y.Z-linux-ARCH.tar.gz   for any distribution, installed per user
#   whispy2_X.Y.Z_DEBARCH.deb         for Debian and Ubuntu
#   SHA256SUMS-ARCH                   their hashes
#
# Run it on Ubuntu 24.04, the oldest system supported (glibc 2.39; the prebuilt
# ONNX Runtime does not link on Debian 12 or Ubuntu 22.04): what is built
# there runs on every newer one. The version is the one in
# v2/whispy2/Cargo.toml. .github/workflows/packages.yml runs it in the
# ubuntu:24.04 image. WHISPY_BINARY=<path> packages an existing build.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' v2/whispy2/Cargo.toml | head -n 1)"
ARCH="$(uname -m)"
case "$ARCH" in
    x86_64) DEB_ARCH=amd64 ;;
    aarch64) DEB_ARCH=arm64 ;;
    *) echo "[FAIL] no package for $ARCH" >&2; exit 1 ;;
esac

if [ -z "${WHISPY_BINARY:-}" ]; then
    # As the installer builds it (reinstall.sh).
    export CC="${CC:-clang}" CXX="${CXX:-clang++}"
    (cd v2 && cargo build --release --locked -p whispy2)
    WHISPY_BINARY="${CARGO_TARGET_DIR:-$ROOT/v2/target}/release/whispy2"
fi

mkdir -p dist
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# What both hold: the binary, and the packaging files Whispy uses at run time.
share() { # share <dir> <channel>
    mkdir -p "$1/packaging/linux"
    cp -a packaging/omarchy "$1/packaging/"
    cp packaging/wait_for_models.sh "$1/packaging/"
    cp packaging/linux/reinstall.sh packaging/linux/whispy2.service "$1/packaging/linux/"
    cp LICENSE NOTICE "$1/"
    echo "$2" > "$1/channel"
}

# --- The archive -------------------------------------------------------------
NAME="whispy2-$VERSION-linux-$ARCH"
share "$WORK/$NAME" archive
install -D -m 755 -s "$WHISPY_BINARY" "$WORK/$NAME/bin/whispy2"
install -m 755 packaging/linux/archive-install.sh "$WORK/$NAME/install-whispy.sh"
tar -C "$WORK" --owner=0 --group=0 --sort=name -czf "dist/$NAME.tar.gz" "$NAME"

# --- The Debian package ------------------------------------------------------
DEB="$WORK/deb"
share "$DEB/usr/share/whispy2" deb
rm -r "$DEB/usr/share/whispy2/packaging/linux" "$DEB/usr/share/whispy2/packaging/wait_for_models.sh"
install -D -m 755 -s "$WHISPY_BINARY" "$DEB/usr/bin/whispy2"
install -D -m 644 packaging/linux/whispy2.service "$DEB/usr/lib/systemd/user/whispy2.service"
install -d "$DEB/usr/share/doc/whispy2"
mv "$DEB/usr/share/whispy2/LICENSE" "$DEB/usr/share/doc/whispy2/copyright"
mv "$DEB/usr/share/whispy2/NOTICE" "$DEB/usr/share/doc/whispy2/NOTICE"
install -d "$DEB/DEBIAN"
install -m 755 packaging/linux/deb/postinst packaging/linux/deb/prerm "$DEB/DEBIAN/"
# libasound2t64 by its own name: on Ubuntu 24.04 plain « libasound2 » may bring
# liboss4-salsa-asound2, a stand-in Whispy cannot run with.
cat > "$DEB/DEBIAN/control" <<CONTROL
Package: whispy2
Version: $VERSION
Architecture: $DEB_ARCH
Maintainer: Whispy contributors <noreply@github.com>
Installed-Size: $(du -sk "$DEB/usr" | cut -f1)
Depends: libc6 (>= 2.39), libstdc++6 (>= 14), libgcc-s1, libasound2t64, libxkbcommon0, curl, git, libnotify-bin
Recommends: wl-clipboard, xclip
Suggests: pipewire-alsa
Section: sound
Priority: optional
Homepage: https://github.com/albrones/whispy
Description: private voice dictation, on your own machine
 Hold a key, speak, release: the text goes into the active app. Speech is
 transcribed locally with Parakeet TDT 0.6B v3. The first start downloads the
 speech models (about 1.2 GB).
CONTROL
dpkg-deb --root-owner-group --build "$DEB" "dist/whispy2_${VERSION}_$DEB_ARCH.deb" >/dev/null

(cd dist && sha256sum "$NAME.tar.gz" "whispy2_${VERSION}_$DEB_ARCH.deb" | tee "SHA256SUMS-$ARCH")
# The oldest system the binary runs on is a promise: hold it.
NEEDS="$(objdump -T "$WHISPY_BINARY" | grep -o 'GLIBC_2\.[0-9]*' | sort -uV | tail -n 1)"
echo "needs $NEEDS"
[ "$(printf '%s\nGLIBC_2.39\n' "$NEEDS" | sort -V | tail -n 1)" = GLIBC_2.39 ] \
    || { echo "[FAIL] the binary needs $NEEDS, more than Ubuntu 24.04 has" >&2; exit 1; }
