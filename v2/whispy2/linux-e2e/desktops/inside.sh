#!/bin/bash
# Runs as the user inside the container of ../desktops.sh. See there.
set -uo pipefail
desktop=$1
export HOME=/home/e2e LC_ALL=C.UTF-8 XDG_RUNTIME_DIR=/run/user/$(id -u) XDG_SESSION_TYPE=wayland
export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus
export WHISPY_PARAKEET_DIR=/models/parakeet WHISPY_WHISPER_MODEL=/models/ggml-small.bin
unset DISPLAY
say() { echo "== $*"; }
wait_for() { local limit=$1 i=0; shift; until "$@" >/dev/null 2>&1; do i=$((i+1)); [ $i -ge $((limit*5)) ] && return 1; sleep 0.2; done; }
ready() { whispy2 send status | grep -q '"models_loaded":true'; }
idle() { whispy2 send status | grep -q '"state":"idle"'; }
unit() { systemd-run --user --quiet --collect --unit="$1" --setenv=XDG_SESSION_TYPE=wayland "${@:2}"; }
fail() {
  say "FAIL ($desktop): $*"
  tail -20 ~/.whispy/v2/whispy2.log
  journalctl --user --no-pager -u "e2e-$desktop" | tail -15
  exit 1
}

pactl info >/dev/null 2>&1 || { pulseaudio -D --exit-idle-time=-1; wait_for 10 pactl info; }
pactl list short sinks | grep -q voice || pactl load-module module-null-sink sink_name=voice >/dev/null
pactl set-default-source voice.monitor

case $desktop in
gnome)
  # --unsafe-mode opens Shell.Eval, which reads the clipboard for the test.
  unit e2e-gnome gnome-shell --headless --wayland --no-x11 --unsafe-mode --virtual-monitor 1280x800 --wayland-display e2e-gnome
  clipboard() {
    gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval \
      'imports.gi.St.Clipboard.get_default().get_text(imports.gi.St.ClipboardType.CLIPBOARD, (_, t) => { global.e2eText = t; }); ""' >/dev/null
    sleep 0.5
    gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval 'global.e2eText'
  }
  # What GNOME shows: on the bus each notification passes twice, relayed.
  notifications() {
    gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval \
      'Main.messageTray.getSources().flatMap(s => s.notifications).map(n => "<" + n.title + ">").join("")'
  } ;;
kde)
  python3 -u /e2e/notifyd.py > /tmp/notify.log 2>&1 &
  notifyd=$!
  unit e2e-kde --setenv=KWIN_COMPOSE=Q kwin_wayland --virtual --width 1280 --height 800 --no-lockscreen --socket e2e-kde
  clipboard() { timeout 5 wl-paste --no-newline; }
  notifications() { cat /tmp/notify.log; } ;;
esac
export WAYLAND_DISPLAY=e2e-$desktop
wait_for 40 test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" || fail "the compositor did not start"
sleep 3
say "virtual keyboard offered: $(wayland-info | grep -c zwp_virtual_keyboard_manager_v1); data control: $(wayland-info | grep -oE '(ext|zwlr)_data_control_manager_v1' | tr '\n' ' ')"

if [ "$desktop" = gnome ]; then
  # A keyboard, and a terminal that has the focus, as at a desk.
  rm -f /tmp/keys /tmp/pasted; mkfifo /tmp/keys
  python3 -u /e2e/desktops/keyboard.py < /tmp/keys > /tmp/keyboard.log 2>&1 &
  exec 3> /tmp/keys
  wait_for 10 grep -q ready /tmp/keyboard.log || fail "no keyboard: $(cat /tmp/keyboard.log)"
  # GNOME starts on its overview, where no window has the focus.
  gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval 'Main.overview.hide(); ""' >/dev/null
  sleep 1
  unit e2e-foot --setenv=WAYLAND_DISPLAY="$WAYLAND_DISPLAY" foot bash -c 'read -r line; printf "%s" "$line" > /tmp/pasted'
  sleep 3
fi

rm -rf ~/.whispy
whispy2 > /tmp/whispy.out 2>&1 &
app=$!
trap 'kill $app ${notifyd:-} 2>/dev/null; systemctl --user stop "e2e-$desktop" e2e-foot 2>/dev/null' EXIT
wait_for 120 ready || fail "the models did not load"
whispy2 send start >/dev/null; sleep 0.5
paplay -d voice /e2e/clip.wav; sleep 0.8
whispy2 send stop >/dev/null; sleep 1
wait_for 60 idle || fail "never idle again"
sleep 1
text=$(clipboard)
say "clipboard: [$text]"
say "status: $(whispy2 send status)"
grep -E 'could not be typed|dictation:' ~/.whispy/v2/whispy2.log
case $text in *"Ajouter 3 tests."*) ;; *) fail "the text is not on the clipboard" ;; esac
grep -q 'outcome=clipboard' ~/.whispy/v2/whispy2.log || fail "the journal does not say clipboard"
said=$(notifications)
say "notifications: $said"
[ "$(grep -o 'Text copied' <<< "$said" | wc -l)" = 1 ] || fail "not exactly one notification"
if [ "$desktop" = gnome ]; then
  # What the notification asks for, in the terminal that had the focus.
  echo 29+42+47 >&3; sleep 1; echo 28 >&3 # Ctrl+Shift+V, Return
  wait_for 10 test -s /tmp/pasted || fail "nothing pasted: the terminal did not get the focus back"
  say "pasted into the terminal: [$(cat /tmp/pasted)]"
  [ "$(cat /tmp/pasted)" = "Ajouter 3 tests." ] || fail "another text was pasted"
fi
say "PASS ($desktop)"
