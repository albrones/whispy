#!/bin/bash
# A prebuilt Whispy on a fresh machine without a compiler: the Linux archive,
# the .deb or, on Arch, the AUR package (its PKGBUILD next to the archive) of dist/ (packaging/linux/build_packages.sh), models downloaded for
# real. It must end ready to dictate, update without building a second copy,
# and leave cleanly.
#
#   v2/whispy2/linux-e2e/package.sh <image> <whispy2-*.tar.gz | whispy2_*.deb | PKGBUILD>
#
# Needs Docker with privileged containers and the network. Run by
# .github/workflows/packages.yml.
set -euo pipefail
base=${1:?usage: package.sh <image> <package>}
package=${2:?usage: package.sh <image> <package>}
here=$(cd "$(dirname "$0")" && pwd)
name=whispy-package-$(echo "$base" | tr -c 'a-z0-9\n' '-')
docker build -q -t "$name" --build-arg BASE="$base" "$here/fresh" >/dev/null
docker rm -f "$name" >/dev/null 2>&1 || true
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
docker run -d --name "$name" --privileged --cgroupns=private --tmpfs /run --tmpfs /run/lock "$name" >/dev/null
docker exec "$name" bash -c 'for _ in $(seq 60); do [ -S /run/user/$(id -u e2e)/bus ] && exit 0; sleep 1; done; exit 1'
case $package in
*PKGBUILD) docker cp -q "$(dirname "$package")/." "$name:/srv/" ;;
*) docker cp -q "$package" "$name:/srv/$(basename "$package")" ;;
esac
docker cp -q "$here/../../../packaging" "$name:/srv/packaging"
as_user() {
  docker exec -u e2e -w /home/e2e "$name" bash -c \
    'export HOME=/home/e2e XDG_RUNTIME_DIR=/run/user/$(id -u); export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus PATH=$HOME/.local/bin:$PATH; set -euo pipefail; '"$1"
}
say() { echo "== $*"; }
say "$(docker exec "$name" sh -c '. /etc/os-release; echo "$PRETTY_NAME $(uname -m)"'), $(basename "$package")"

case $package in
*.tar.gz)
  # What a desktop of each distribution has anyway.
  docker exec "$name" bash -c 'if command -v apt-get; then apt-get update; apt-get install -y curl git libnotify-bin libxkbcommon0 libasound2t64 || apt-get install -y curl git libnotify-bin libxkbcommon0 libasound2
    elif command -v dnf; then dnf install -y curl git libnotify libxkbcommon alsa-lib
    else pacman -S --noconfirm --needed curl git libnotify libxkbcommon alsa-lib; fi' >/dev/null 2>&1
  as_user 'mkdir /tmp/w && tar -xzf /srv/whispy2-*.tar.gz -C /tmp/w && /tmp/w/whispy2-*/install-whispy.sh && rm -rf /tmp/w'
  as_user 'cat ~/.local/share/whispy2/channel; ! command -v cargo'
  update_leaves='~/.local/share/whispy2/install-whispy.sh --uninstall; [ ! -e ~/.local/bin/whispy2 ] && [ ! -e ~/.local/share/whispy2 ]'
  ;;
*PKGBUILD)
  docker exec "$name" bash -c 'pacman -S --noconfirm --needed base-devel jq >/dev/null 2>&1; chown -R e2e /srv'
  # makepkg takes the archive that lies next to the PKGBUILD, hash checked.
  as_user 'cd /srv && makepkg --printsrcinfo | diff - .SRCINFO && makepkg -si --noconfirm 2>&1 | tail -15'
  as_user 'systemctl --user daemon-reload; systemctl --user enable --now whispy2; cat /usr/share/whispy2/channel; [ "$(readlink -f /usr/bin/whispy)" = /usr/bin/whispy2 ]'
  as_user 'for _ in $(seq 300); do s=$(whispy2 send status 2>/dev/null || true); case $s in *"\"models\":\"ready\""*) exit 0 ;; *"\"models\":\"failed\""*) echo "$s"; exit 1 ;; esac; sleep 1; done; exit 1'
  as_user 'if bash /srv/packaging/linux/reinstall.sh 2>/tmp/refused; then exit 1; fi; grep "already installed as a system package" /tmp/refused || { cat /tmp/refused; exit 1; }'
  # The Omarchy links, with a stand-in for Omarchy itself.
  as_user 'mkdir -p ~/.local/bin ~/.config/omarchy; printf "#!/bin/sh\n" > ~/.local/bin/omarchy-dictation; chmod +x ~/.local/bin/omarchy-dictation
    /usr/share/whispy2/packaging/omarchy/link.sh
    [ -x ~/.local/bin/omarchy-dictation-whispy ] && [ -f ~/.config/omarchy/plugins/whispy-panel/manifest.json ] && [ -s ~/.config/whispy/shortcuts.lua ]'
  update_leaves=
  ;;
*.deb)
  docker exec "$name" bash -c 'apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq /srv/whispy2_*.deb' | tail -4
  as_user 'systemctl --user daemon-reload; systemctl --user start whispy2; cat /usr/share/whispy2/channel; systemctl --user is-enabled whispy2'
  as_user 'for _ in $(seq 180); do s=$(whispy2 send status 2>/dev/null || true); case $s in *"\"models\":\"ready\""*) exit 0 ;; *"\"models\":\"failed\""*) echo "$s"; exit 1 ;; esac; sleep 1; done; echo "never ready: $s"; ldd -r /usr/bin/whispy2 | grep -iE "asound|undefined|not found" | head; journalctl --user --no-pager -u whispy2 | tail -20; exit 1'
  # A build on this machine would hide the package's unit: refused.
  as_user 'if bash /srv/packaging/linux/reinstall.sh 2>/tmp/refused; then exit 1; fi; grep "already installed as a system package" /tmp/refused || { cat /tmp/refused; exit 1; }'
  update_leaves=
  ;;
esac
as_user 'whispy2 send status | tee /dev/stderr | grep -q "\"models\":\"ready\""; systemctl --user is-active whispy2'
if [ -n "$update_leaves" ]; then
  as_user "$update_leaves"
else
  as_user 'systemctl --user disable --now whispy2'
  docker exec "$name" bash -c 'if command -v pacman >/dev/null; then pacman -R --noconfirm whispy2-bin; else DEBIAN_FRONTEND=noninteractive apt-get remove -y -qq whispy2; fi >/dev/null && [ ! -e /usr/bin/whispy2 ]'
fi
as_user '! pgrep -x whispy2 && [ -s ~/.whispy/models/ggml-small.bin ]'
say "PASS"
