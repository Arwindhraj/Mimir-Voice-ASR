#!/usr/bin/env bash
# Build on Ubuntu 24.04 amd64 for Ubuntu 24.04 amd64.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(dpkg --print-architecture) == amd64 ]] || { echo 'This package targets amd64.' >&2; exit 1; }
cargo build --release --locked
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pkg="$tmp/package"
mkdir -p "$pkg/DEBIAN" "$pkg/usr/share/mimir-voice/models" "$pkg/usr/share/applications"
MIMIR_MODEL_DIR="$pkg/usr/share/mimir-voice/models" scripts/setup-models.sh
install -Dm755 target/release/mimir-voice "$pkg/usr/lib/mimir-voice/mimir-voice"
install -Dm755 scripts/deb-launch.sh "$pkg/usr/bin/mimir-voice"
install -Dm755 scripts/setup-models.sh "$pkg/usr/bin/mimir-voice-setup-models"
install -Dm644 assets/mimir-voice.png "$pkg/usr/share/icons/hicolor/512x512/apps/mimir-voice.png"
install -Dm644 README.md "$pkg/usr/share/doc/mimir-voice/README.md"
install -Dm644 "$HOME"/.cargo/registry/src/*/tinyasr-0.1.0/LICENSE "$pkg/usr/share/doc/mimir-voice/tinyasr-LICENSE"
cat > "$pkg/usr/share/applications/mimir-voice.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Mimir Voice
Comment=Dictate locally with a keyboard shortcut
Exec=/usr/bin/mimir-voice --desktop
Icon=mimir-voice
Terminal=false
Categories=Utility;Accessibility;
Keywords=Speech;Dictation;Voice;Transcription;
EOF
cat > "$pkg/DEBIAN/control" <<'EOF'
Package: mimir-voice
Version: 0.2.0
Architecture: amd64
Maintainer: Mimir Voice contributors
Depends: libc6 (>= 2.39), libcairo2, libgcc-s1, pulseaudio-utils, python3-gi, gir1.2-adw-1, python3-dbus, libnotify-bin, sound-theme-freedesktop, curl, gzip
Recommends: gnome-shell-extension-appindicator, wl-clipboard
Section: utils
Priority: optional
Description: Local push-to-talk dictation for Ubuntu
 Offline speech recognition powered by TinyASR. Includes the English,
 Russian and Ukrainian model pack and a desktop launcher.
EOF
mkdir -p dist
dpkg-deb --root-owner-group --build "$pkg" dist/mimir-voice_0.2.0_amd64.deb
