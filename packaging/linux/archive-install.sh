#!/usr/bin/env bash
# install-whispy.sh of the Linux archive (whispy2-X.Y.Z-linux-ARCH.tar.gz): installs
# the prebuilt Whispy for this user, with no compiler and no sudo, or replaces
# an older one. Whispy's own update runs it too.
#
#   ./install-whispy.sh               install, or update
#   ./install-whispy.sh --uninstall
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
HOME_DIR="$HOME/.local/share/whispy2"
RED='\033[0;31m'; YELLOW='\033[1;33m'; NC='\033[0m'
die() { echo -e "${RED}[FAIL] $*${NC}" >&2; exit 1; }

if [ "${1:-}" = "--uninstall" ]; then
    "$HERE/packaging/linux/reinstall.sh" --uninstall
    rm -rf "$HOME_DIR"
    exit 0
fi

# Whatever this machine lacks is said now, by name, not by a loader error later.
missing="$(ldd "$HERE/bin/whispy2" 2>&1 | grep -E 'not found' || true)"
if [ -n "$missing" ]; then
    echo "$missing" >&2
    case "$missing" in
        *GLIBC*) die "This system is too old for the prebuilt Whispy (glibc 2.39 or newer): Ubuntu 24.04, Debian 13, or a current Fedora or Arch will do." ;;
        *) die "Libraries are missing. Debian/Ubuntu: sudo apt install libasound2t64 libxkbcommon0. Fedora: sudo dnf install alsa-lib libxkbcommon. Arch: sudo pacman -S alsa-lib libxkbcommon." ;;
    esac
fi
for tool in curl git notify-send; do
    command -v "$tool" >/dev/null 2>&1 || echo -e "${YELLOW}[!] $tool is missing: Whispy uses curl for its models, git to see new releases, notify-send for alerts.${NC}"
done
command -v curl >/dev/null 2>&1 || die "curl is needed to download the speech models. Install it, then rerun this script."

# Kept in place of the previous one: the Omarchy links point into it.
if [ "$HERE" != "$HOME_DIR" ]; then
    mkdir -p "$(dirname "$HOME_DIR")"
    rm -rf "$HOME_DIR.incoming"
    cp -a "$HERE" "$HOME_DIR.incoming"
    rm -rf "$HOME_DIR"
    mv "$HOME_DIR.incoming" "$HOME_DIR"
fi
exec "$HOME_DIR/packaging/linux/reinstall.sh" --prebuilt "$HOME_DIR/bin/whispy2"
