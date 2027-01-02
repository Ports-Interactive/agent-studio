# RELEASE_BUILDS=<a folder with 60 GB free> bash scripts/release/checks.sh <part>...
#
# The full pipeline of a beta of 2.0 as parts with names, which run side by side
# (docs/standards/releases.md). Each writes artifacts/release/<part>.log and, once it is over,
# <part>.exit with its exit code. What builds into one folder comes one after another in one part.
# Ends with 1 when one of them failed.
R=$(cd "$(dirname "$0")/../.." && (pwd -W 2>/dev/null || pwd))
T=$R/scripts/release
L=$R/artifacts/release
W=${RELEASE_BUILDS:?Name a folder for the builds in RELEASE_BUILDS.}
mkdir -p "$L" "$W"
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-8}

manifest="--manifest-path src-tauri/Cargo.toml"

# --- the page
page_check() { npm run check; }
page_build() { npm run build; }
native_web() { node scripts/native-web.mjs; }
unit() { npx vitest run --maxWorkers=4 --shard="$1/3"; }
unit_1() { unit 1; }
unit_2() { unit 2; }
unit_3() { unit 3; }

# --- formatting and the engine's record
native_fmt() { cd native && cargo fmt --check; }
core_fmt() { cargo fmt $manifest --all --check; }
fork_check() { node scripts/gpui-fork.mjs check; }

# --- Rust
native_tests() { cd native && CARGO_TARGET_DIR=$W/tests bash "$T/native-tests.sh" "$L"; }
native_lint() {
  cd native && export CARGO_TARGET_DIR=$W/lint
  cargo clippy --all-targets --features pictures,checks -- -D warnings &&
    cargo clippy --bins --features speed -- -D warnings
}
native_macos() {
  export CARGO_TARGET_DIR=$W/macos
  # Any clang will do. This one came with Unreal, on the owner's computer.
  export CC_aarch64_apple_darwin=${CC_aarch64_apple_darwin:-D:/UnrealToolchains/v26_clang-20.1.8-rockylinux8/x86_64-unknown-linux-gnu/bin/clang.exe}
  node scripts/native-macos-check.mjs clippy --all-targets --features pictures,checks -- -D warnings
}
core_tests() { CARGO_TARGET_DIR=$W/core cargo test $manifest --no-fail-fast -- --test-threads=8; }
core_ordered() {
  CARGO_TARGET_DIR=$W/core-ordered cargo test $manifest -p agent-studio-core --features serde_json/preserve_order \
    --no-fail-fast -- --test-threads=8
}
core_lint() { CARGO_TARGET_DIR=$W/core-lint cargo clippy $manifest --all-targets -- -D warnings; }
# In $W/gpui: a checkout of GPUI's release with the fork laid over it (native/FORK.md).
fork_suite() {
  cd $W/gpui && export CARGO_TARGET_DIR=$W/fork CARGO_PROFILE_DEV_DEBUG=0
  cargo +1.100.1 test -p gpui -p gpui_renderer_d3d11 -p gpui_platform_windows --lib \
    --features gpui/test-support,gpui_renderer_d3d11/test-support -- --skip test_clipboard &&
    cargo +1.100.1 test -p gpui_renderer_wgpu --lib --features test-support -- --test-threads=1
}

# --- the app in real windows
release_app() {
  export CARGO_TARGET_DIR=$W/release NATIVE_PROFILE=release NATIVE_QA=release
  node scripts/native-window-smoke.mjs && node scripts/native-reply-smoke.mjs --built
}
dev_app() {
  export CARGO_TARGET_DIR=$W/app NATIVE_QA=dev
  local failed=0 built="" name
  for name in window composer drafts pairing reply follow started-chats messages any-chat sub-agents memory context stops worktree reused-worktrees; do
    echo "== native-$name-smoke"
    node scripts/native-$name-smoke.mjs $built || { echo "FAILED: native-$name-smoke"; failed=1; }
    [ -f "$W/app/debug/agent-studio.exe" ] && built=--built
  done
  return $failed
}
pictures_build() { cd native && CARGO_TARGET_DIR=$W/lint cargo build --example pictures --features pictures; }
web_build() { cd native && CARGO_TARGET_DIR=$W/lint cargo build --profile dev --features checks --bin native-checks; }
web_smoke() {
  NATIVE_PROFILE=dev CARGO_TARGET_DIR=$W/lint \
    node scripts/native-web-smoke.mjs frame whole returns colors pages made chat opens files photo --built
}
# The installers that go out, of the commit (`HEAD`): publish.ts takes them from $L/packages, and the server beside them.
package() { node "$T/package.mjs" "$W"; }
# It keeps the packages it finds, whatever commit they are of.
update_packages() {
  rm -rf artifacts/native-updates-qa/packages
  CARGO_TARGET_DIR=$W/updates node scripts/native-updates-smoke.mjs --build
}
updates() { CARGO_TARGET_DIR=$W/updates node scripts/native-updates-smoke.mjs; }

# --- Linux: the page as the VPS updater builds and tests it, and the server that goes out. source_tar comes first.
source_tar() { git -c core.autocrlf=false archive --format=tar -o "$L/source.new" HEAD && mv "$L/source.new" "$L/source.tar"; }
in_wsl() { echo "/mnt/$(echo "${1:0:1}" | tr A-Z a-z)${1:2}"; }
linux() {
  export MSYS_NO_PATHCONV=1
  wsl.exe --exec nice -n 10 bash "$(in_wsl "$T/$1")" "$(in_wsl "$L/source.tar")" "${@:2}"
}
linux_page() { linux linux-page.sh; }
linux_server() { linux linux-server.sh "$(in_wsl "$L/packages/server")"; }

# --- the browser suite, over the built page and a dev server, both started before:
#   npm run preview -- --host 127.0.0.1 --port 1494
#   npm run dev -- --port 1493, then node scripts/warm-dev.mjs . 1493
# and `npx playwright test --list` once, or parts that start together trip over their shared cache.
# Specs that load a module of src in the page, which only the dev server has.
source_specs='model-viewer|model-texture|appearance|chat-answer'
rest() { ls tests/*.spec.ts | grep -vE "/(performance|$source_specs)\.spec"; }
browser() { STUDIO_TEST_PORT=1494 npx playwright test $(rest) --shard="$1/3" --workers=${BROWSER_WORKERS:-3} --output "test-results/browser-$1"; }
browser_1() { browser 1; }
browser_2() { browser 2; }
browser_3() { browser 3; }
browser_dev() {
  STUDIO_TEST_PORT=1493 npx playwright test $(ls tests/*.spec.ts | grep -E "/($source_specs)\.spec") --workers=${BROWSER_WORKERS:-3} --output test-results/browser-dev
}
performance() {
  STUDIO_TEST_PORT=1494 npx playwright test tests/performance.spec.ts --workers=1 --output test-results/performance
}

part() {
  local name=$1 from=$SECONDS code
  (cd "$R" && "$name") >"$L/$name.log" 2>&1
  code=$?
  echo "$code" >"$L/$name.exit"
  echo "$name exit $code in $((SECONDS - from)) s"
  return $code
}

pids=()
for name in "$@"; do
  declare -F "$name" >/dev/null || { echo "no part $name"; exit 2; }
  rm -f "$L/$name.exit"
  part "$name" &
  pids+=($!)
done
result=0
for pid in "${pids[@]}"; do wait "$pid" || result=1; done
date +%T
exit $result
