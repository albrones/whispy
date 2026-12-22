#!/bin/bash
# The one-line installer on a fresh Ubuntu, Fedora or Arch, models downloaded
# for real: it must end with a Whispy that can dictate, run again over itself,
# leave another program named `whispy` alone, and uninstall. Installs the
# current commit of this checkout, not `main`.
#
#   v2/whispy2/linux-e2e/fresh.sh <image>     # ubuntu:latest, fedora:latest, archlinux:latest
#
# Needs Docker with privileged containers (systemd runs as PID 1) and the
# network (packages, Rust, about 1.2 GB of models). Run by
# .github/workflows/install.yml.
set -euo pipefail
base=${1:?usage: fresh.sh <image>}
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
name=whispy-fresh-$(echo "$base" | tr -c 'a-z0-9\n' '-')
work=$(mktemp -d)
trap 'docker rm -f "$name" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT

docker build -q -t "$name" --build-arg BASE="$base" "$here/fresh" >/dev/null
docker rm -f "$name" >/dev/null 2>&1 || true
docker run -d --name "$name" --privileged --cgroupns=private --tmpfs /run --tmpfs /run/lock "$name" >/dev/null

git init -q --bare "$work/whispy.git"
git -C "$work/whispy.git" config receive.shallowUpdate true # CI checks out one commit
git -C "$repo" push -q "$work/whispy.git" HEAD:refs/heads/fresh
docker cp -q "$work/whispy.git" "$name:/srv/whispy.git"
docker cp -q "$repo/scripts/bootstrap.sh" "$name:/srv/bootstrap.sh"
docker exec "$name" bash -c 'chown -R e2e /srv; for _ in $(seq 60); do [ -S /run/user/$(id -u e2e)/bus ] && exit 0; sleep 1; done; exit 1'

as_user() {
  docker exec -u e2e -w /home/e2e "$name" bash -c \
    'export HOME=/home/e2e XDG_RUNTIME_DIR=/run/user/$(id -u); export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus; set -euo pipefail; '"$1"
}
installer='cat /srv/bootstrap.sh | WHISPY_REPO=file:///srv/whispy.git WHISPY_REF=fresh bash'
say() { echo "== $*"; }

say "$(docker exec "$name" sh -c '. /etc/os-release; echo "$PRETTY_NAME $(uname -m)"'), tools: [$(docker exec "$name" sh -c 'command -v git curl cargo cc cmake || true' | tr '\n' ' ')]"
as_user 'mkdir -p ~/.local/bin; printf "#!/bin/sh\necho another\n" > ~/.local/bin/whispy; chmod +x ~/.local/bin/whispy'

say "1. install"
start=$(date +%s)
as_user "$installer"
say "installed in $(( $(date +%s) - start )) s"
as_user '~/.local/bin/whispy2 send status | tee /dev/stderr | grep -q "\"models\":\"ready\""'
as_user 'systemctl --user is-active whispy2; systemctl --user is-enabled whispy2; [ "$(~/.local/bin/whispy)" = another ]'

say "2. the same command again"
as_user "$installer" | tail -5
as_user '~/.local/bin/whispy2 send status | grep -q "\"models\":\"ready\""'

say "3. uninstall"
as_user 'cat /srv/bootstrap.sh | bash -s -- --uninstall'
as_user '[ ! -e ~/.local/bin/whispy2 ] && [ ! -e ~/.config/systemd/user/whispy2.service ] && [ ! -e ~/.local/share/whispy ]
  [ "$(~/.local/bin/whispy)" = another ] && [ -s ~/.whispy/models/ggml-small.bin ] && ! pgrep -x whispy2'
say "PASS"
