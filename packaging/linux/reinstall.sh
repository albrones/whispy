#!/usr/bin/env bash
# Build Whispy V2 (whispy2) for Linux, install it as ~/.local/bin/whispy2,
# replace a Whispy V1 install, run it as the `systemd --user` unit
# whispy2.service, wait until its control socket answers `status`, then until
# its speech models are there (a first launch downloads them): it fails when
# they are not, since such a Whispy cannot dictate.
# scripts/bootstrap.sh runs it after installing the build tools; run it again
# after every change (`make v2-reinstall`): a plain restart reruns the old build.
#
# Usage (from anywhere):  ./packaging/linux/reinstall.sh
#         ./packaging/linux/reinstall.sh --uninstall
#         ./packaging/linux/reinstall.sh --prebuilt <whispy2>
# --prebuilt installs an existing binary instead of building: the archive's
# install-whispy.sh (packaging/linux/archive-install.sh) runs it from its own copy of
# this folder.
set -euo pipefail

YELLOW='\033[1;33m'; GREEN='\033[0;32m'; RED='\033[0;31m'; NC='\033[0m'

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

BIN_DIR="$HOME/.local/bin"
BIN="$BIN_DIR/whispy2"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
UNIT="whispy2.service"
UNIT_PATH="$UNIT_DIR/$UNIT"
V1_UNIT="whispy.service"
PLUGIN_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/plugins"
# How Whispy was installed, for its update (v2/whispy2/src/update.rs): the
# archive leaves `channel` there, a build on this machine leaves nothing.
ARCHIVE_HOME="$HOME/.local/share/whispy2"
SOCK="${WHISPY_V2_SOCKET:-$HOME/.whispy/v2/control.sock}"
LOG="$HOME/.whispy/v2/whispy2.log"

die() { echo -e "${RED}[FAIL] $*${NC}" >&2; exit 1; }
warn() { echo -e "${YELLOW}[!] $*${NC}" >&2; }
info() { echo -e "${YELLOW}$*${NC}"; }
ok() { echo -e "${GREEN}[OK] $*${NC}"; }

# shellcheck source=packaging/wait_for_models.sh
. "$SCRIPT_DIR/../wait_for_models.sh"

have_user_systemd() { command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; }

# PipeWire holds the microphone, and ALSA, which Whispy records through, is not
# pointed at it: the package pipewire-alsa does that. bootstrap.sh installs it;
# the archive and an update have no sudo, so they say it.
lacks_pipewire_alsa() {
    command -v pipewire >/dev/null 2>&1 && ! command -v pulseaudio >/dev/null 2>&1 \
        && ! grep -Eqs '^[^#]*pcm\.!?default' "${WHISPY_ALSA_CONF_DIR:-/etc/alsa/conf.d}"/*.conf /etc/asound.conf "$HOME/.asoundrc"
}
say_microphone_out_of_reach() {
    lacks_pipewire_alsa || return 0
    local install="install the package pipewire-alsa"
    if command -v pacman >/dev/null 2>&1; then install="sudo pacman -S pipewire-alsa"
    elif command -v apt-get >/dev/null 2>&1; then install="sudo apt install pipewire-alsa"
    elif command -v dnf >/dev/null 2>&1; then install="sudo dnf install pipewire-alsa"
    fi
    warn "Whispy cannot reach the microphone yet: PipeWire's ALSA plugin is missing."
    echo "    Install it: $install" >&2
}

# ~/.local/bin/whispy is ours when it is V2's link or V1's wrapper script. Any
# other file there is another program with the same name: never touched.
is_our_whispy_command() {
    if [ -L "$BIN_DIR/whispy" ]; then
        [ "$(readlink "$BIN_DIR/whispy")" = "$BIN" ]
    else
        [ -f "$BIN_DIR/whispy" ] && grep -q 'whispy_daemon\.py' "$BIN_DIR/whispy" 2>/dev/null
    fi
}

# Whispy V1 (Python): its systemd --user unit, its venv and its `whispy`
# wrapper. Its settings (~/.config/whispy/config.json) are V2's too and stay,
# as does the Parakeet cache it downloaded, which V2 reuses.
retire_v1() {
    local v1_unit_path="$UNIT_DIR/$V1_UNIT" found=""
    if [ -f "$v1_unit_path" ]; then
        found=1
        if have_user_systemd; then
            systemctl --user disable --now "$V1_UNIT" >/dev/null 2>&1 || true
        fi
        rm -f "$v1_unit_path"
        have_user_systemd && systemctl --user daemon-reload || true
        ok "Whispy V1 unit stopped and removed ($V1_UNIT)"
    fi
    # A V1 started by hand: it holds the trigger key and V2 would step aside.
    if pkill -f 'whispy_daemon\.py' 2>/dev/null; then
        found=1
        ok "Whispy V1 process stopped"
    fi
    if [ -d "$REPO_ROOT/.venv" ]; then
        found=1
        rm -rf "$REPO_ROOT/.venv"
        ok "Whispy V1 virtual environment removed"
    fi
    # V1's wrapper script; V2 puts a link to whispy2 in its place below.
    if [ ! -L "$BIN_DIR/whispy" ] && is_our_whispy_command; then
        found=1
        rm -f "$BIN_DIR/whispy"
    fi
    rm -f "$HOME/.config/whispy/config.token"
    [ -n "$found" ] && echo "    Your settings in ~/.config/whispy/config.json are kept."
    return 0
}

uninstall() {
    retire_v1
    if have_user_systemd; then
        systemctl --user disable --now "$UNIT" >/dev/null 2>&1 || true
    fi
    rm -f "$UNIT_PATH"
    have_user_systemd && systemctl --user daemon-reload || true
    if is_our_whispy_command; then rm -f "$BIN_DIR/whispy"; fi
    rm -f "$BIN" "$BIN_DIR/omarchy-dictation-whispy"
    rm -f "$PLUGIN_DIR/whispy-panel"
    ok "Whispy removed (unit, ~/.local/bin/whispy2, Omarchy links)"
    echo "    Kept: settings in ~/.config/whispy, models and logs in ~/.whispy."
    echo "    Delete those folders to get the space back."
}

if [ "${1:-}" = "--uninstall" ]; then
    uninstall
    exit 0
fi

[ "$(uname -s)" = "Linux" ] || die "Linux only (macOS: packaging/macos-v2/reinstall.sh)."

# A package (.deb, AUR) already runs whispy2.service: a second copy in ~/.local
# would hide it and update apart from it.
if [ -e "${WHISPY_SYSTEM_SHARE:-/usr/share/whispy2}/channel" ]; then
    die "Whispy is already installed as a system package. Update it with your package manager, or remove it first."
fi

if [ "${1:-}" = "--prebuilt" ]; then
info "=== 1/6 Checking the prebuilt whispy2 ==="
BUILT="${2:?usage: reinstall.sh --prebuilt <whispy2>}"
[ -x "$BUILT" ] || die "$BUILT is missing."
else
# --- 1. Build first: a failed build leaves the installed Whispy alone ------
info "=== 1/6 Building whispy2 (the first build takes several minutes) ==="
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
command -v cargo >/dev/null 2>&1 || die "cargo not found: install Rust (https://rustup.rs) or run scripts/bootstrap.sh."
# clang builds whisper.cpp everywhere (GCC 12 cannot build its ARM kernels).
command -v clang >/dev/null 2>&1 && export CC="${CC:-clang}" CXX="${CXX:-clang++}"
(cd "$REPO_ROOT/v2" && cargo build --release --locked -p whispy2) || die "Build failed — the installed Whispy is untouched."
TARGET_DIR="${CARGO_TARGET_DIR:-$REPO_ROOT/v2/target}"
BUILT="$TARGET_DIR/release/whispy2"
[ -x "$BUILT" ] || die "Build reported success but $BUILT is missing."
ok "Built $BUILT"
fi

# --- 2. Retire Whispy V1 -----------------------------------------------------
info "=== 2/6 Replacing Whispy V1, if present ==="
retire_v1

# --- 3. Install the binary and the Omarchy pieces ----------------------------
info "=== 3/6 Installing ~/.local/bin/whispy2 ==="
mkdir -p "$BIN_DIR"
# A copy, renamed into place: the running whispy2 keeps its file until restart.
install -m 755 "$BUILT" "$BIN.incoming"
mv -f "$BIN.incoming" "$BIN"
# Omarchy binds its dictation keys only when the backend's own program, named
# like the backend (`whispy`), is on PATH.
if is_our_whispy_command || { [ ! -e "$BIN_DIR/whispy" ] && [ ! -L "$BIN_DIR/whispy" ]; }; then
    ln -sfn "$BIN" "$BIN_DIR/whispy"
else
    warn "$BIN_DIR/whispy is another program: left alone. Whispy's own command is whispy2."
fi
ok "whispy2 installed: $BIN"
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) warn "$BIN_DIR is not on your PATH yet, so the whispy2 command is not found: log out and in, or add that folder to your PATH." ;; esac

"$REPO_ROOT/packaging/omarchy/link.sh" --quiet
# Built here over an archive install: from now on, updates build here too.
[ "$REPO_ROOT" = "$ARCHIVE_HOME" ] || rm -rf "$ARCHIVE_HOME"

# --- 4. The systemd --user unit ----------------------------------------------
info "=== 4/6 Running it as the systemd --user unit $UNIT ==="
if ! have_user_systemd; then
    warn "No systemd user session here: Whispy is installed but not started."
    echo "    From your desktop session, run: whispy2"
    say_microphone_out_of_reach
    exit 0
fi
mkdir -p "$UNIT_DIR"
# A session that activates graphical-session.target (Hyprland under uwsm,
# GNOME, KDE) imports WAYLAND_DISPLAY/DISPLAY into the user manager when it
# does; binding the unit to that target starts Whispy once they are there,
# after every login. Other sessions never activate the target: default.target.
START_TARGET="default.target"
if systemctl --user is-active --quiet graphical-session.target 2>/dev/null; then
    START_TARGET="graphical-session.target"
fi
cat > "$UNIT_PATH" << UNITEOF
[Unit]
Description=Whispy voice dictation (V2)
After=graphical-session.target
PartOf=graphical-session.target

[Service]
Type=simple
ExecStart=%h/.local/bin/whispy2
Restart=on-failure
RestartSec=2
# The session's display variables, imported into the user manager.
PassEnvironment=DISPLAY XAUTHORITY WAYLAND_DISPLAY XDG_SESSION_TYPE
# notify-send, wl-copy and xclip are not always in /usr/bin.
Environment=PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin

[Install]
WantedBy=$START_TARGET
UNITEOF
ok "Unit written: $UNIT_PATH (started with $START_TARGET)"
# This terminal's display, for a session that does not import it itself.
for var in DISPLAY XAUTHORITY WAYLAND_DISPLAY XDG_SESSION_TYPE; do
    [ -n "${!var:-}" ] && systemctl --user import-environment "$var" 2>/dev/null || true
done
systemctl --user daemon-reload
# Re-enabled, so a unit moved to another target drops its old link.
systemctl --user disable "$UNIT" >/dev/null 2>&1 || true
systemctl --user enable "$UNIT" >/dev/null 2>&1 || die "systemctl --user enable $UNIT failed."
systemctl --user reset-failed "$UNIT" >/dev/null 2>&1 || true
systemctl --user restart "$UNIT" || die "systemctl --user restart $UNIT failed: journalctl --user -u whispy2"

# --- 5. Wait for its control socket ----------------------------------------------
info "=== 5/6 Waiting for Whispy to answer ==="
answer=""
for _ in $(seq 1 60); do
    answer="$("$BIN" send status 2>/dev/null || true)"
    [ -n "$answer" ] && break
    sleep 0.5
done
[ -n "$answer" ] || die "Whispy did not answer on $SOCK within 30 s. See: journalctl --user -u whispy2, $LOG"
ok "Whispy answers"

# --- 6. Wait for its speech models -----------------------------------------------
info "=== 6/6 Waiting for the speech models (downloaded once, about 1.2 GB) ==="
if ! wait_for_models "$BIN" send status; then
    echo "    Whispy is installed and running, but it cannot dictate without them." >&2
    echo "    To try again: systemctl --user restart whispy2   (log: $LOG)" >&2
    die "The speech models are missing."
fi
say_microphone_out_of_reach
ok "Whispy is ready to dictate"
