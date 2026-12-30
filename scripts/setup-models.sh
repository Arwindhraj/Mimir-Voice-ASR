#!/usr/bin/env bash
# Download only the selected language pack and Silero, at the crate's source revision.
set -euo pipefail
revision=fd0f28d69037f8910ae432377334c790bdc21016
base="https://raw.githubusercontent.com/dkaraush/tinyasr/$revision/models"
dir="${MIMIR_MODEL_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mimir-voice}"
pack="${1:-en-ru-uk}"
if [[ ! $pack =~ ^[a-z]+(-[a-z]+)*$ || $# -gt 1 ]]; then
    echo "Usage: $0 [pack-name] (for example en-ru-uk)" >&2
    exit 2
fi
mkdir -p "$dir"
tmp=$(mktemp -d "$dir/.download.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT

fetch() {
    local file=$1 digest=$2
    echo "Downloading $file.gz"
    curl --fail --show-error --location --retry 3 --proto '=https' "$base/$file.gz" -o "$tmp/$file.gz"
    if [[ -n $digest ]]; then
        echo "$digest  $tmp/$file.gz" | sha256sum --check
    fi
    gzip -dc "$tmp/$file.gz" > "$tmp/$file"
    mv -f "$tmp/$file" "$dir/$file"
}

digest=''
if [[ $pack == en-ru-uk ]]; then
    digest=5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53
fi
fetch "$pack.tzf" "$digest"
fetch silero_vad.onnx 4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13
echo "Installed $pack and Silero in $dir"
