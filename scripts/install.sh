#!/usr/bin/env bash
# Per-user install. Rerun after changing the app, then quit and relaunch.
set -euo pipefail
cd "$(dirname "$0")/.."
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
bin="$HOME/.local/bin/mimir-voice"
icon="$data/icons/hicolor/512x512/apps/mimir-voice.png"
entry="$data/applications/mimir-voice.desktop"
if ! /usr/bin/python3 -I -c 'import gi; gi.require_version("Adw","1"); gi.require_version("Gtk","4.0"); from gi.repository import Adw, Gtk; assert hasattr(Adw,"AlertDialog")'; then
    echo "Settings require Ubuntu 24.04 or newer with python3-gi and gir1.2-adw-1." >&2
    exit 1
fi
cargo build --release --locked

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/mimir-voice.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Mimir Voice
GenericName=Voice Dictation
Comment=Dictate locally with a keyboard shortcut
Exec="$bin" --desktop
Icon=mimir-voice
Terminal=false
StartupNotify=false
Categories=Utility;Accessibility;
Keywords=Speech;Dictation;Voice;Transcription;Microphone;ASR;Push to talk;
DESKTOP
desktop-file-validate "$tmp/mimir-voice.desktop"
install -Dm755 target/release/mimir-voice "$bin"
install -Dm644 assets/mimir-voice.png "$icon"
old="$data/icons/hicolor/scalable/apps/mimir-voice.svg"
if cmp -s "$old" assets/mimir-voice.svg; then rm -f "$old"; fi
install -Dm644 "$tmp/mimir-voice.desktop" "$entry"
update-desktop-database "$data/applications"
echo "Installed $entry. Search for Mimir Voice in Activities."
