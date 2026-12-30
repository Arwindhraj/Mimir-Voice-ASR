#!/usr/bin/env bash
set -euo pipefail
dir="${MIMIR_MODEL_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mimir-voice}"
mkdir -p "$dir"
for file in en-ru-uk.tzf silero_vad.onnx; do
    if [[ ! -e "$dir/$file" ]]; then
        tmp=$(mktemp "$dir/.mimir-model.XXXXXXXX")
        trap 'rm -f "$tmp"' EXIT
        cp "/usr/share/mimir-voice/models/$file" "$tmp"
        mv -n "$tmp" "$dir/$file"
        rm -f "$tmp"
        trap - EXIT
    fi
done
exec /usr/lib/mimir-voice/mimir-voice "$@"
