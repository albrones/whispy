#!/usr/bin/env bash
# Links Whispy's Omarchy pieces into this user's home: the dictation backend
# and the bar widget, as symlinks to the files next to this script, so they
# follow every update. Does nothing without Omarchy. Run by
# packaging/linux/reinstall.sh; after installing a package, run it once
# yourself: /usr/share/whispy2/packaging/omarchy/link.sh
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
BIN_DIR="$HOME/.local/bin"
PLUGIN_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/plugins"
YELLOW='\033[1;33m'; GREEN='\033[0;32m'; NC='\033[0m'
ok() { echo -e "${GREEN}[OK] $*${NC}"; }

# Puts the icon on the bar. Omarchy's shell answers that the widget is unknown
# until it has noticed the folder linked just above, so it is asked again for a
# few seconds. omarchy-bar waits by itself for a shell that is starting, and
# exits 0 when there is none: only its words tell that the icon is not there.
put_on_bar() {
    local put=(omarchy-bar put whispy.panel --section right --index 1)
    local deadline=$((SECONDS + ${WHISPY_BAR_WAIT_S:-15})) said
    while true; do
        if said="$("${put[@]}" 2>&1)"; then
            [[ "$said" == *"not put on the bar"* ]] || return 0
            break
        fi
        [ "$SECONDS" -lt "$deadline" ] || break
        sleep 0.5
    done
    echo -e "${YELLOW}[!] The Whispy icon is not on the bar: ${said##*$'\n'}${NC}" >&2
    echo "    Put it there with: ${put[*]}" >&2
}

if ! command -v omarchy-dictation >/dev/null 2>&1; then
    [ "${1:-}" = "--quiet" ] || echo -e "${YELLOW}Omarchy is not here: nothing to link.${NC}"
    exit 0
fi
mkdir -p "$BIN_DIR"
ln -sfn "$HERE/omarchy-dictation-whispy" "$BIN_DIR/omarchy-dictation-whispy"
ok "Omarchy dictation backend linked: $BIN_DIR/omarchy-dictation-whispy"
if [ -d "$(dirname "$PLUGIN_DIR")" ]; then
    mkdir -p "$PLUGIN_DIR"
    ln -sfn "$HERE/whispy-panel" "$PLUGIN_DIR/whispy-panel"
    if command -v omarchy-bar >/dev/null 2>&1 && ! grep -q '"whispy.panel"' "$(dirname "$PLUGIN_DIR")/shell.json" 2>/dev/null; then
        put_on_bar
    fi
    ok "Omarchy bar widget linked: $PLUGIN_DIR/whispy-panel (pick the dictation key there)"
fi
# The key file Omarchy loads while Whispy is the backend, for the saved
# preset; rewritten so an update restores it.
KEY=$("$HERE/omarchy-dictation-whispy" shortcuts) \
    && ok "Dictation key ($KEY) written to ~/.config/whispy/shortcuts.lua"
if [ "$(omarchy-default-dictation 2>/dev/null || true)" != "whispy" ]; then
    echo "    Select Whispy as the dictation backend once:"
    echo "      omarchy-dictation-use whispy && hyprctl reload"
fi
