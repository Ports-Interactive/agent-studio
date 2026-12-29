# The server as the release workflow builds it, and the answer the VPS updater asks of it. Its build folder
# stays, so that a second run compiles only what changed: /var/tmp/beta-next-server, removed after the release.
set -euo pipefail
work=/var/tmp/beta-next-server
export PATH="$HOME/.cargo/bin:/usr/bin:/bin" CARGO_TARGET_DIR=$work/target
rm -rf "$work/source"
mkdir -p "$work/source"
tar -xf "$1" -C "$work/source"
cd "$work/source"
rustc --version
cargo build --manifest-path src-tauri/Cargo.toml --release --locked -p agent-studio-server -j 8 2>&1 | grep -E 'warning|error|Finished|agent-studio' | tail -20
file=$CARGO_TARGET_DIR/release/agent-studio-server
ls -l "$file" | awk '{print $5, "bytes"}'
echo "check answers: $("$file" --server-check)"
objdump -T "$file" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1
