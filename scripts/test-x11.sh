#!/usr/bin/env bash
# Ubuntu 24.04 integration test. All synthetic input goes to a private X server.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked
xvfb-run -a env XDG_CURRENT_DESKTOP=XFCE GTK_A11Y=none GSK_RENDERER=cairo dbus-run-session -- bash -euo pipefail <<'TEST'
tmp=$(mktemp -d)
export XDG_CONFIG_HOME="$tmp/config" XDG_RUNTIME_DIR="$tmp" XDG_STATE_HOME="$tmp/state" XDG_SESSION_TYPE=x11
export GIO_USE_VFS=local GDK_BACKEND=x11 NO_AT_BRIDGE=1 PULSE_SERVER="unix:$tmp/pulse/native"
unset PIPEWIRE_REMOTE PIPEWIRE_RUNTIME_DIR WAYLAND_DISPLAY
cleanup() {
    local result=$?
    if ((result)); then cat "$tmp"/*.log >&2; fi
    jobs -pr | xargs -r kill 2>/dev/null || true
    wait || true
    rm -rf "$tmp"
}
trap cleanup EXIT
until_ok() {
    for _ in {1..100}; do
        if "$@" >/dev/null 2>&1; then return; fi
        sleep .05
    done
    echo "Timeout waiting for $*" >&2
    return 1
}

# Use only the routing policy, without the hardware discovery modules.
pipewire >"$tmp/pipewire.log" 2>&1 &
until_ok test -S "$tmp/pipewire-0"
wireplumber -c policy.conf >"$tmp/policy.log" 2>&1 &
pipewire-pulse >"$tmp/pulse.log" 2>&1 &
until_ok pactl get-sink-mute auto_null
/usr/bin/python3 scripts/test-desktop.py "$tmp" >"$tmp/gtk.log" 2>&1 &
until_ok test -e "$tmp/ready"
app=./target/release/mimir-voice
"$app" --check --source auto_null.monitor
"$app" --desktop --source auto_null.monitor >"$tmp/app.log" 2>&1 &
pid=$!
until_ok test -s "$tmp/service"
service=$(cat "$tmp/service")
menu() {
    gdbus call --session --dest "$service" --object-path /MenuBar --method com.canonical.dbusmenu."$@"
}
click() {
    menu Event "$1" clicked "<0>" 0 >/dev/null
}
menu GetLayout 0 1 "[]" | grep -q "Pause dictation"
until_ok xdotool search --name '^First$' windowfocus
if "$app" --check >"$tmp/conflict.log" 2>&1; then exit 1; fi
grep -q 'cannot grab' "$tmp/conflict.log"

speak() {
    xdotool keydown F8
    sleep .4
    timeout 5 paplay --device auto_null "/usr/share/sounds/alsa/$1.wav"
    sleep .4
}
echo -n "original clipboard" | xclip -selection clipboard
xdotool key Num_Lock
speak Front_Left
xdotool keydown Control_L
sleep .2
xdotool key Tab keyup Control_L
until_ok test -e "$tmp/switched"
xdotool keyup F8
until_ok grep -Eiq 'front.*left' "$tmp/Next"
[[ ! -e "$tmp/Original" && ! -e "$tmp/f8" ]]
[[ $(grep -c Listening "$tmp/app.log") == 1 ]]
first=$(cat "$tmp/Next")
restored() { [[ $(xclip -selection clipboard -o) == "original clipboard" ]]; }
until_ok restored

speak Front_Right
xdotool search --name '^Second$' windowfocus
xdotool keyup F8
until_ok grep -Eiq 'front.*right' "$tmp/Second"
[[ $first == "$(cat "$tmp/Next")" ]]
second=$(cat "$tmp/Second")

xdotool keydown F8
sleep .4
xdotool key Escape
until_ok grep -q Cancelled "$tmp/app.log"
sleep .7
xdotool keyup F8
[[ $(grep -c Listening "$tmp/app.log") == 3 ]]
xdotool keydown F8
sleep 1
xdotool keyup F8
until_ok grep -q 'No speech' "$tmp/app.log"
[[ $second == "$(cat "$tmp/Second")" && -z $(pactl list short source-outputs) ]]
xdotool keydown F8
sleep .4
click 1
until_ok grep -q 'Dictation paused' "$tmp/app.log"
xdotool keyup F8
xdotool key F8
until_ok test -e "$tmp/f8"
[[ -z $(pactl list short source-outputs) ]]
"$app" --check --source auto_null.monitor
menu GetLayout 0 1 "[]" | grep -q "Resume dictation"
if "$app" --source auto_null.monitor >"$tmp/duplicate.log" 2>&1; then exit 1; fi
grep -q 'already running' "$tmp/duplicate.log"
click 1
until_ok grep -q 'Dictation resumed' "$tmp/app.log"
speak Front_Left
xdotool keyup F8
until_ok grep -Eiq 'front.*left' "$tmp/Second"
# After release, changing focus during inference must fall back to copying.
speak Front_Right
before=$(grep -c Transcribing "$tmp/app.log")
xdotool keyup F8
started() { [[ $(grep -c Transcribing "$tmp/app.log") -gt $before ]]; }
until_ok started
xdotool search --name '^First$' windowfocus
until_ok grep -q 'Focus changed' "$tmp/app.log"
[[ $first == "$(cat "$tmp/Next")" ]]
xclip -selection clipboard -o | grep -Eiq 'front.*right'
click 8
wait "$pid"
# Save settings in the private sandbox, restart in toggle mode and edit a note.
export MIMIR_MODEL_DIR="${MIMIR_MODEL_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mimir-voice}"
export XDG_DATA_HOME="$tmp/data"
mkdir -p "$XDG_CONFIG_HOME/mimir-voice" "$XDG_DATA_HOME/applications"
printf '[Desktop Entry]\nType=Application\nName=Mimir Voice\nExec=mimir-voice --desktop\n' >"$XDG_DATA_HOME/applications/mimir-voice.desktop"
cat > "$XDG_CONFIG_HOME/mimir-voice/settings.json" <<JSON
{"key":"F9","pack":"en-ru-uk","language":"en","source":"auto_null.monitor","toggle":true,
"review":true,"history":true,"login":true,"file":"$tmp/note.md","snippets":"front, left = expanded"}
JSON
"$app" >"$tmp/toggle.log" 2>&1 &
pid=$!
until_ok grep -q Ready "$tmp/toggle.log"
xdotool key F9
until_ok grep -q Listening "$tmp/toggle.log"
until_ok pgrep -P "$pid" -x parec
kill -TERM "$(pgrep -P "$pid" -x parec)"
until_ok grep -q reconnected "$tmp/toggle.log"
sleep .4
timeout 5 paplay --device auto_null /usr/share/sounds/alsa/Front_Left.wav
sleep .4
xdotool key F9
until_ok xdotool search --name '^Review dictation$' windowfocus
sleep .4
xdotool key ctrl+End
xdotool type " edited"
xdotool key ctrl+Return
until_ok grep -q "expanded edited" "$tmp/note.md"
journal="$XDG_STATE_HOME/mimir-voice/history.json"
grep -q "expanded edited" "$journal"
[[ $(stat -c %a "$journal") == 600 ]]
"$app" --control history
until_ok xdotool search --name '^Recent dictations$'
"$app" --control settings
until_ok xdotool search --name '^Mimir Voice Settings$' windowfocus
sleep .4
xdotool key ctrl+a
xdotool type F10
xdotool key ctrl+s
until_ok test -f "$XDG_CONFIG_HOME/autostart/mimir-voice.desktop"
grep -q F10 "$XDG_CONFIG_HOME/mimir-voice/settings.json"
xdotool key F10
again() { [[ $(grep -c 'Listening  ·' "$tmp/toggle.log") -ge 2 ]]; }
until_ok again
xdotool key Escape
"$app" --control quit
wait "$pid"
echo "Passed: toggle, clipboard restoration, review, snippets, notes, private history, settings, shortcut conflict, Num Lock, repeat, audio capture, TinyASR, Ctrl+Tab, window changes, GTK paste, cancel, silence, pause, resume and quit."
TEST
