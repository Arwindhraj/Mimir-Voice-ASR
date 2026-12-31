#!/usr/bin/env bash
set -euo pipefail
dir="${MIMIR_MODEL_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mimir-voice}"
base=https://huggingface.co/freyavoice/miskal-en/resolve/498b3147c4750e775a09d7de59778cbc600a9b82
mkdir -p "$dir"
tmp=$(mktemp -d "$dir/.miskal.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
for file in miskal-en.fry spm-en-1024-v1.model; do
  curl --fail --show-error --location --retry 3 --proto '=https' --proto-redir '=https' "$base/$file" -o "$tmp/$file"
  test -s "$tmp/$file"
done
printf '%s  %s\n' 4e33219daf775b16fc2ea7decd5d8c689e833d67d9ad525382e9876e75b1030e "$tmp/miskal-en.fry" 277660be595c3c99abecbcc7b5375507920cf76a6a6d7f765389cd3331f74d4f "$tmp/spm-en-1024-v1.model" | sha256sum --check
for file in miskal-en.fry spm-en-1024-v1.model; do mv -f "$tmp/$file" "$dir/$file"; done
echo "Miskal installed in $dir"
