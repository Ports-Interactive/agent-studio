#!/bin/bash
# The preview of the native window: an app of its own beside the installed one, which no release updates.
# Into artifacts/preview, from whichever build folder CARGO_TARGET_DIR names.
set -e
cd "$(dirname "$0")/../.."
export TAURI_CONFIG='{"productName":"Agent Studio Revamp Preview","identifier":"com.vinicius.agentstudio.preview-revamp","plugins":{"updater":{"endpoints":["https://127.0.0.1:9/none.json"]}}}'
(cd native && cargo build --profile pictures --bin agent-studio)
mkdir -p artifacts/preview
cp "${CARGO_TARGET_DIR:-native/target}/pictures/agent-studio.exe" artifacts/preview/agent-studio-revamp-preview.exe
ls -la artifacts/preview/agent-studio-revamp-preview.exe
