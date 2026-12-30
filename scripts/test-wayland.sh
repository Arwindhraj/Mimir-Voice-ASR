#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked
env -u DISPLAY -u WAYLAND_DISPLAY -u SWAYSOCK XDG_CURRENT_DESKTOP=sway dbus-run-session -- bash -euo pipefail <<'TEST'
tmp=$(mktemp -d)
export XDG_RUNTIME_DIR="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_STATE_HOME="$tmp/state"
export XDG_SESSION_TYPE=wayland GDK_BACKEND=wayland WLR_BACKENDS=headless WLR_RENDERER=pixman
export GDK_DEBUG=no-portals GSK_RENDERER=cairo GTK_A11Y=none GIO_USE_VFS=local NO_AT_BRIDGE=1 PULSE_SERVER="unix:$tmp/pulse/native"
unset PIPEWIRE_REMOTE PIPEWIRE_RUNTIME_DIR
cleanup(){
    local result=$?
    if ((result)); then tail -n 25 "$tmp"/*.log >&2; fi
    jobs -pr | xargs -r kill 2>/dev/null || true
    wait || true
    rm -rf "$tmp"
}
trap cleanup EXIT
until_ok(){
    for _ in {1..120}; do
        if "$@" >/dev/null 2>&1; then return; fi
        sleep .06
    done
    echo "Timeout waiting for $*" >&2
    return 1
}
pipewire >"$tmp/pipewire.log" 2>&1 &
until_ok test -S "$tmp/pipewire-0"
wireplumber -c policy.conf >"$tmp/policy.log" 2>&1 &
pipewire-pulse >"$tmp/pulse.log" 2>&1 &
until_ok pactl get-sink-mute auto_null
app="$PWD/target/release/mimir-voice"
printf 'xwayland disable\nbindsym F8 exec "%s" --control toggle\n' "$app" >"$tmp/sway"
sway --unsupported-gpu -c "$tmp/sway" >"$tmp/sway.log" 2>&1 &
until_ok test -S "$tmp/wayland-1"
export WAYLAND_DISPLAY=wayland-1
/usr/bin/python3 - "$tmp" >"$tmp/gtk.log" 2>&1 <<'PY' &
import gi, sys
gi.require_version("Gtk","3.0")
from gi.repository import Gtk
from pathlib import Path
win=Gtk.Window(title="Wayland target")
entry=Gtk.Entry()
win.add(entry)
entry.connect("changed",lambda e:(Path(sys.argv[1])/"result").write_text(e.get_text()))
win.show_all()
entry.grab_focus()
Gtk.main()
PY
"$app" --source auto_null.monitor >"$tmp/app.log" 2>&1 &
pid=$!
until_ok grep -q Ready "$tmp/app.log"
sleep .6
wtype -k F8
until_ok grep -q Listening "$tmp/app.log"
sleep .5
timeout 5 paplay --device auto_null /usr/share/sounds/alsa/Front_Left.wav
sleep .5
wtype -k F8
until_ok grep -Eiq 'front.*left' "$tmp/result"
"$app" --control quit
wait "$pid"
echo "Passed Wayland shortcut, recording, local recognition and native GTK paste."
TEST
