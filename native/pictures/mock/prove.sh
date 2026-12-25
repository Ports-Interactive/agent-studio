#!/usr/bin/env bash
# Draws the design's places natively and tells how each differs from Edge's: prove.sh [places] [compare options]
set -e
cd "$(dirname "$0")/../../.."
target=${CARGO_TARGET_DIR:-native/target}
folder=${MOCK:-artifacts/mock/studio}
places=${1:-chat}
shift || true
if [ "$places" = all ]; then files=$(ls "$folder"/*.json | grep -v native.json | grep -v causes.json); else files=$(echo "$places" | tr ',' '\n' | sed "s|.*|$folder/&.json|"); fi
# Four side by side.
echo "$files" | xargs -P 4 -n "$(( ($(echo "$files" | wc -l) + 3) / 4 ))" timeout 50 "$target/debug/examples/shoot.exe" native/look native/fonts "$folder" > "/tmp/shoot-$(basename "$folder").log" 2>&1 || true
grep -v " ms$" "/tmp/shoot-$(basename "$folder").log" | sort | uniq -c | sort -rn | head -40 || true
node native/pictures/mock/compare.mjs "$folder" "$places" "$@"
