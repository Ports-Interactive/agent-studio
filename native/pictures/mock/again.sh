#!/usr/bin/env bash
# Builds the native side of the proof and compares: again.sh [places] [compare options]
cd "$(dirname "$0")/../.."
cargo build -p agent-studio-markup --example shoot 2>&1 | grep -v "^   Compiling" | grep -A16 "^error\|^warning: unused\|^warning: field\|^warning: function\|^warning: method" | head -120
[ "${PIPESTATUS[0]}" = 0 ] && ./pictures/mock/prove.sh "$@" 2>&1 | cut -c1-260
