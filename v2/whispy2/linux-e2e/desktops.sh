#!/bin/bash
# A dictation under GNOME and under KDE (Wayland, headless): neither lets a
# client type, so the text must land on the clipboard, once, with a
# notification that says to paste it.
#
#   v2/whispy2/linux-e2e/desktops.sh <whispy2-binary> <models-dir>
#
# <whispy2-binary> is a Linux build for this Docker's architecture;
# <models-dir> holds `parakeet/` and `ggml-small.bin`, as for run.sh. Needs
# Docker with privileged containers. Run by .github/workflows/desktops.yml.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
binary=$(cd "$(dirname "${1:?usage: desktops.sh <whispy2-binary> <models-dir>}")" && pwd)/$(basename "$1")
models=$(cd "${2:?models dir}" && pwd)
name=whispy-desktops-e2e
docker build -q -t "$name" "$here/desktops" >/dev/null
docker rm -f "$name" >/dev/null 2>&1 || true
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
docker run -d --name "$name" --privileged --cgroupns=private --tmpfs /run --tmpfs /run/lock \
  -v "$here":/e2e:ro -v "$binary":/usr/local/bin/whispy2:ro -v "$models":/models:ro "$name" >/dev/null
docker exec "$name" bash -c 'for _ in $(seq 60); do [ -S /run/user/$(id -u e2e)/bus ] && exit 0; sleep 1; done; exit 1'
failed=0
for desktop in gnome kde; do
  echo "### $desktop"
  docker exec -u e2e -w /home/e2e "$name" bash /e2e/desktops/inside.sh "$desktop" || failed=1
done
exit $failed
