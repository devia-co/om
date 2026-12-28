#!/bin/bash
# Downloads the speech model the Whisper tests use: the smallest one, 32 MB.
# It is not kept in the repository. Run once, and again after `cargo clean`.
#
# Usage, from anywhere:   backend/scripts/fetch-test-model.sh
set -euo pipefail
cd "$(dirname "$0")/.."

name="ggml-tiny-q5_1.bin"
sha256="818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7"
folder="target/test-models"

check() {
  echo "$sha256  $1" | shasum --algorithm 256 --check --status
}

if [ -f "$folder/$name" ] && check "$folder/$name"; then
  exit 0
fi

mkdir -p "$folder"
curl --fail --silent --show-error --location \
  --output "$folder/$name.part" \
  "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/$name"
# The file is only put in place if it is exactly the one expected.
check "$folder/$name.part"
mv "$folder/$name.part" "$folder/$name"
