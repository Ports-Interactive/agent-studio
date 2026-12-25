#!/usr/bin/env bash
# Compares the pictures of all places, six side by side: seen.sh [folder] [--by 40]
cd "$(dirname "$0")/../../.."
folder=${1:-artifacts/mock/studio}
shift || true
ls "$folder"/*.native.png | sed 's|.*/||; s|.native.png||' | xargs -P 6 -n 1 -I{} node native/pictures/mock/pictures.mjs "$folder" {} --most 3 "$@" | grep "%" | sort -t: -k2 -rn | awk '{sum += $2; n++; print} END {printf "on average %.2f%%\n", sum / n}'
