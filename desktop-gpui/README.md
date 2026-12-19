# Agent Studio 2.0 · GPUI

The Windows app and [WebAssembly PWA](#browser-and-pwa-preview) share the Rust workspace in this directory. Both have a separate offline demonstration. Tauri and Svelte remain the reference implementation. Follow [feature coverage](FEATURE-PARITY.md), [verification and open issues](MIGRATION-STATUS.md), [architecture](ARCHITECTURE.md) and the [migration plan](MIGRATION-PLAN.md) for the current state. [HANDOFF.md](HANDOFF.md) describes the original preview.

## Run

Build on Windows x64 with Rustup (MSVC), Visual Studio C++ build tools, a Windows SDK, WebView2 Runtime and Node.js 24. [rust-toolchain.toml](rust-toolchain.toml) selects Rust 1.100.1 with rustfmt and Clippy **inside this directory**. Install the locked JavaScript dependencies once from the repository root for the bundled viewers, then build the desktop.

```powershell
npm ci
Set-Location desktop-gpui
cargo build --release --locked
```

The executable is `studio-gpui.exe` in Cargo's release directory. `cargo run --release --locked` opens the 2.0 workspace. The default profile is under `AgentStudio2/profile` in the user's application data. To try the app in a fresh directory, run the following from `desktop-gpui`. Quit from the app when finished. The directory is retained for later inspection.

```powershell
$previous = $env:STUDIO_GPUI_PROFILE
$review = Join-Path (Resolve-Path ..).Path ("artifacts\gpui\review-" + [guid]::NewGuid().ToString("N"))
try {
    $env:STUDIO_GPUI_PROFILE = $review
    cargo run --release --locked
} finally {
    $env:STUDIO_GPUI_PROFILE = $previous
}
```

An explicit profile must be an absolute path to a new or empty directory, or to a profile previously created by this version. Never point it at 1.x data. Use Connections to configure providers and, if required, a relay. Local work runs through the native host. A normal chat can run real commands and consume provider quota. The [unattended computer](service/README.md) uses its own service entry point and profile.

For the self-contained demonstration with simulated answers, use either command below. The second starts with a recorded example.

```powershell
cargo run --release --locked -- --demo
cargo run --release --locked -- "Sample conversation.json"
```

## Isolated Linux X11 transfer check

Use a Linux x64 build environment with GTK 3, WebKitGTK 4.1, X11 and GPUI's graphics dependencies. The check uses Xvfb, Openbox, xdotool, xclip, xwd, dbus-run-session, cmp, timeout and software GL. Start in `desktop-gpui` after installing the repository's JavaScript dependencies.

```bash
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked -p studio-gpui
cargo build --release --locked --manifest-path surfaces/Cargo.toml --example linux_drag
runner="$PWD/qa/x11-transfer.sh"
mkdir -p ../artifacts/gpui
cd ../artifacts/gpui
for mode in --short "" --incremental
do
  sh "$runner" "$CARGO_TARGET_DIR/release/studio-gpui" "$CARGO_TARGET_DIR/release/examples/linux_drag" "$mode" || exit 1
done
```

Each case assigns a fresh display and stores a new profile, logs and captured pixels under `xdnd-*` in the current directory. The check pastes a PNG, types a draft, drags three real files from GTK, verifies all four tiles in order, compares copied text byte for byte and waits for clean exit. An empty argument tests long percent-encoded paths, and `--incremental` adds a large URI list comment to exercise the [INCR transfer](vendor/gpui_platform_linux/PATCHES.md). This covers X11 only.

## Isolated Windows clipboard check

Run `cargo run --locked --release -p studio-gpui --example private-clipboard` on a Windows test machine that allows a new window station. It requires a separate, noninteractive station and checks its identity before writing text or an image. A hidden desktop by itself still shares the user's clipboard. The check stops before opening a clipboard when the OS rejects station creation, including error 183 for an existing default station and error 5 for a named station. Treat that result as unverified.

## Live provider verification

Use this only with permission to consume the local terminal login's quota. From `desktop-gpui` on Windows, build the opt-in binary and run only the requested provider checks. Claude also accepts `--haiku` after the consent flag. Omit it for the default model.

```powershell
cargo build --release --locked -p studio-gpui --features verify-installed
node qa/installed.mjs codex --use-installed-login
node qa/installed.mjs claude --use-installed-login --haiku
node qa/installed.mjs gemini --use-installed-login
node qa/installed.mjs codex --use-installed-login --plan
node qa/installed.mjs codex --use-installed-login --rewind
node qa/installed.mjs codex --use-installed-login --structured
node qa/installed.mjs claude --use-installed-login --haiku --structured
node qa/installed.mjs codex --use-installed-login --compact
node qa/installed.mjs claude --use-installed-login --haiku --compact
```

Each run creates a separate profile and project under ignored artifacts, starts the app on a private Windows desktop and checks the saved v4 chat. The default check sends three messages and compares native session identity across a restart. With `--structured`, the check configures the schema in chat settings, sends one request, checks the exact JSON fields, saved schema and usage, and verifies that the result offers Copy and omits Run. With `--compact`, it presses Compact context after the second turn. It checks the saved event, same session and recall of a random test word after restart. Codex and Claude support both options. Codex also accepts `--plan` to propose a one-sentence reply and verify Implement in Build mode. The check only accepts an exact prearranged proposal. It compares session identity, the answer, usage and draft retention after the switch. Codex `--rewind` repeats two different random words, rewinds and undoes the second turn, then rewinds again and replaces it. It verifies the inherited native turn, new thread, answer without the removed word, absence of the history replay marker and same-branch continuation after restart. Choose at most one of `--rewind`, `--plan`, `--structured` and `--compact`. The QA build disables relay, setup, external actions and tool use in this mode. It uses installed CLI authentication. A real CLI can create its own session history. No keys, login data or installed workspace files are inputs to the script. This is excluded from ordinary verification. Build again without the feature for the standard executable.

The release phone check starts its own loopback relay and a test device. It signs into the production WASM page, sends two fixed prompts, reloads the page and restarts the host between them. Each turn must be visible in the chat and persisted at the relay. The private helper checks that the CLI resumed the same native session. The only messages it accepts are `first` and `second`. It creates both prompts itself, accepts no relay content or paths and returns only matched answer text and coarse outcomes. The device supplies synthetic usage and catalog responses. This exercises installed CLI replies in phone emulation. Use the paired desktop journeys for real job routing with disposable provider fixtures, and the device checklist for physical Safari.

Run the following from `desktop-gpui` on Windows. The first four commands do not start a provider. Only run the remaining commands for the authorized accounts. The optional `--webkit` selects Windows WebKit. Omit it to use Chromium.

```powershell
node web/build.mjs
node --test qa/installed-phone.test.mjs
cargo test --locked --manifest-path host/Cargo.toml --example phone-login
cargo build --locked --manifest-path host/Cargo.toml --release --example phone-login --target-dir target
node qa/installed-phone.mjs codex --use-installed-login
node qa/installed-phone.mjs claude --use-installed-login --haiku --webkit
node qa/installed-phone.mjs gemini --use-installed-login --webkit
```

## Browser and PWA preview

Use WebGPU or WebGL 2. The browser supplies the canvas, text input, file picker, clipboard and isolated document surfaces. GPUI renders the interface. The default route starts with a sign-in screen. A verified workspace on a compatible **same-origin** `/v1/` relay is required to use the chat. Execution runs on an online computer paired to that workspace. The static server below serves only the client. Use the paired checks below to exercise the complete path locally.

Run from the repository root after the dependency install above. The build installs the matching wasm-bindgen CLI under Cargo's target directory on first use. It writes a static site to `desktop-gpui/target/web/`.

```powershell
Set-Location desktop-gpui
rustup target add wasm32-unknown-unknown
node web/build.mjs
node web/serve.mjs
```

Open [workspace sign-in](http://127.0.0.1:4382/) or [the offline demonstration](http://127.0.0.1:4382/?demo=1). The latter starts with examples and resets on reload. The service worker caches the versioned client and bundled resources. API replies are excluded. Close all tabs using the old build before checking a new worker.

### Physical iPhone comparison

1. Serve the site on a dedicated trusted HTTPS origin reachable from the phone. Use separate review origins and isolated test workspaces for GPUI and Svelte. For authenticated testing route each origin's `/v1/` to its local test relay. Keep the existing PWA and production relay unchanged.
2. The static server accepts `GPUI_HOST` (LAN address), `GPUI_CERT` and `GPUI_KEY` (paths to trusted TLS files outside the site), and optional `GPUI_PORT` and `GPUI_BASE`. It binds only to loopback by default. On other static hosts, preserve the [viewer response headers](web/serve.mjs), serve WebAssembly as `application/wasm` and negotiate the `.br`, `.gz` and plain files. Keep `Vary: Accept-Encoding`. Set `Content-Encoding` to `br` or `gzip` only for the matching representation. The installation worker verifies the decoded public program.
3. In Safari, check **Install app** before login, use **Share → Add to Home Screen**, launch from the icon and sign into the test workspace. Check both orientations, swipe navigation, scrolling a long reply, selecting text across blocks, copy and paste, the software keyboard, safe areas and the send controls.
4. Switch apps and lock the phone with a draft and a partly read chat. Return and check the draft and reading position. Try offline relaunch, reconnect, revocation and a cold launch after iOS discards the page. Verify the sign-in boundary before accessing workspace data. Check notifications, badge clearing, launch time and memory behavior on the same phone with both PWAs. Record device, OS version and installed versus tab mode. Desktop WebKit does not settle these checks. The owner decides which PWA to use.

### Browser checks

Build the site first. From the repository root, install the test dependencies once with `npm ci` and `npx playwright install chromium webkit`. Then run the checks in the Rust workspace.

```powershell
Set-Location desktop-gpui
cargo clippy --release --locked --target wasm32-unknown-unknown -- -D warnings
node --test qa/encoding.test.mjs
node qa/module-fallback.mjs
node qa/module-cache.mjs
node qa/file-picker.mjs
node qa/scratch-reload.mjs
node qa/scratch-reload.mjs --no-worker
node qa/web.mjs
```

The tests use fresh origins, a 390 × 844 touch viewport and a 340 px narrow layout. Both engines open the chart, navigate the long list, change reasoning, edit a draft, resize the viewport, stream a local answer, open Workflow, import the sample transcript and relaunch with the server stopped. Chromium also checks a swipe, clipboard, undo, freeze and resume, and installability diagnostics. The tests inspect screenshots for visible content and save them in `artifacts/gpui/`.

Both browsers test live width changes, a reduced height with the editor focused and offline rotation on the same canvas. Windows Playwright WebKit 26.6 can present a blank screen after resizing a bare WebGL 2 surface. The [Windows WebKit patch](vendor/gpui_platform_web/PATCHES.md) addresses that port. Keep rotation on the physical device checklist.

For comparable desktop and mobile journeys, use the [matched comparison guide](qa/baselines/README.md) and [measurement results](BASELINES.md).

For a dedicated measurement run of the demo, reserve the computer in Agent Studio first, run `node qa/measure-web.mjs` from this directory, then release it. The script reports medians from three fresh contexts per browser on loopback. Launch time ends when the first GPUI frame clears the splash. The second load uses the offline cache. List timing starts on touch and ends at the next animation frame with the long chat laid out. Memory covers WebAssembly linear memory only, excluding browser and graphics allocations. Both scripts use `?qa=1` for frame state and memory size. They never read chat text through that interface.

## Verify the Windows app

From the repository root, run the native checks with Node.js 24. Install the repository dependencies first as in [Run](#run).

```powershell
node desktop-gpui/verify.mjs
```

[verify.mjs](verify.mjs) checks formatting, runs Clippy on all targets with warnings denied, runs the Rust tests and builds the locked release binary. The [smoke test](qa/smoke.mjs) opens that binary on a hidden Windows desktop, navigates the long chat in both directions, checks the scroll range, narrows the window and restores it. On failure, look in the printed `artifacts/gpui/smoke-*` directory for the last window or panic report. It uses only the synthetic examples.

For a focused test while editing, run `cargo test --release --locked scroll::` in `desktop-gpui`. Replace `scroll` with the relevant module. Use a separate Cargo target directory per checkout if overriding the default. Leave running user windows alone.

### Paired workspace checks

After building both release targets and installing the browsers, run from `desktop-gpui` on Windows. Each invocation creates a private desktop, isolated profile and synthetic CLI processes. The paired tests run the repository relay on loopback and drive both the GPUI executable and WebAssembly client. These checks use no installed accounts.

```powershell
node qa/workspace-native.mjs --paired
node qa/workspace-native.mjs --reading
node qa/workspace-native.mjs --viewer-drafts
node qa/workspace-native.mjs --remote-controls
node qa/workspace-native.mjs --paired-content
node qa/workspace-native.mjs --media
node qa/workspace-native.mjs --model-formats
node qa/workspace-native.mjs --account-credits
node qa/workspace-native.mjs --reports
node qa/workspace-native.mjs --gemini-acp
node qa/workspace-native.mjs --monitors
node qa/workspace-native.mjs --chat-collisions --renames
node qa/workspace-native.mjs --viewer-handoff --cross-tab
node qa/workspace-native.mjs --drawer
```

The two media checks send generated files through the host and examine the saved metadata and the pixels presented by each application. They include an animated glTF, an embedded two-color PNG in a GLB, binary STL and ASCII FBX. The credit check stages synthetic usage records, a lost response and an idempotent retry. It spends no credits.

See [questions, plans and approvals](INTERVIEW.md), [workflow checks](WORKFLOWS.md) and [the parity ledger](FEATURE-PARITY.md) for additional journeys.

## Try the offline demonstration

Use `--demo` on desktop or `?demo=1` in a browser. These examples and shortcuts describe the demo.

- Open **Workflow** to watch Desktop review run. Three checks run in parallel before the review and summary. Use Pause, Resume, Stop and Replay, click a step to inspect its activity, or drag the canvas and zoom. Return to **Agent** to resume your chat. All steps are visual simulations.
- Click **High** next to the send button, or type `/reasoning` and press Enter. Drag the thumb, click a name or use the arrow keys. Home picks Default. End picks the highest regular level. For the Codex example, click Persistent, press Right once more or rest on the last stop for half a second.
- Click the CPU, RAM and GPU bars above the sidebar buttons. They show live Windows totals, with the preview process in the accent color. The Resources dialog gives the numbers. The meters sample about every two seconds while visible. A dash means a reading is unavailable.
- Open Appearance with **Ctrl+,** to see the modal backdrop. A blurred frame of this window fades in behind the dialog. This temporary image stays in memory and is released on close. Turn Animations off for immediate scrolling and instant transitions.
- Click **Language breakdown** in the pinned chat. Select **Files**, click a language and switch between **Preview** and **Source**. Drag the panel edge to resize it.
- Press **Ctrl+N** and send `Find composer`. Send `Show a language chart` while the first answer streams. Click a queued prompt to return it to the composer or use Stop to skip the current reply.
- Open **Long chat**. Scroll up during a reply, select text and press **Ctrl+End** to follow the newest answer. Switch chats with a draft in the composer and return to it.
- Press **Ctrl+O** and open `Sample conversation.json` or a local Agent Studio conversation JSON file. Choose **Replay** under a recorded reply to watch its Markdown stream in a separate chat. You can also pass the path as the first argument to the executable.
- Use the gear for accent color, chat size and animation. The template button beside the lightning bolt lists example prompts.

| Shortcut                        | Action                                   |
| ------------------------------- | ---------------------------------------- |
| Ctrl+N / Ctrl+O                 | New chat / open transcript               |
| Ctrl+F or Ctrl+K                | Search titles and questions              |
| Ctrl+B                          | Toggle sidebar                           |
| Enter / Shift+Enter             | Send or queue / insert line break        |
| Ctrl+Home / Ctrl+End            | First message / follow the end           |
| Ctrl+,                          | Appearance                               |
| Ctrl+plus / Ctrl+minus / Ctrl+0 | Increase, decrease or reset chat size    |
| Arrow keys / Enter / Escape     | Move through a picker, choose or dismiss |

## Scope of the demonstration

The desktop shell, composer, scrolling conversation list, Markdown, selection, popups and source view are built in Rust with GPUI Kit 1.0. The chart opens in a separate child WebView2 window using Wry. Only the bundled chart runs HTML. Its input is the aggregate language totals.

Local examples use a frozen list of 997 tracked source, test, script and documentation paths with their sizes. The query engine supports path search, largest files, language counts and a few prepared examples. Streaming and work history are simulated. The model and reasoning selectors demonstrate the controls. Workflow plays a local 26-second demonstration. Fast changes playback speed.

The demonstration never connects to a provider, runs tools, syncs data or modifies the main application. Its chats, drafts and settings last for one process. Opening an export reads the chosen file into memory for display. The reader projects user and assistant Markdown, model names, durations and block counts. It does not restore accounts, load attachments, run imported artifacts or write to the source file. The WebView uses a separate temporary profile.

## Scrolling and resources in the demonstration

On Windows, the chat measures the turns at the current width before scrolling, caches their heights, and draws the visible area with a small margin. New text, text size changes and changes to the available width update the measurements. This trades some extra work when opening or resizing a long transcript for a stable scrollbar. The mouse wheel eases into place, and precise pixel input passes through directly.

The browser measures the visible turns and estimates the remaining height at the current width. It keeps the scrollbar range stable as GPUI learns the actual row sizes. This avoids building every Markdown view on the browser thread before the chat appears.

CPU uses changes in Windows system and process time. Memory shows physical memory in use and the preview process working set. GPU reports the busiest engine across the computer and the busiest engine for this process. Preview totals cover the main process only. Separate WebView2 processes contribute to the PC totals.

## Assets

The checked-in fixture is a frozen snapshot of paths and sizes from the 1.x tree. Keep it deterministic and free of machine paths or user data. Fonts are the Latin variable Geist Sans and Geist Mono faces. The [Sans license](assets/geist-OFL.txt), [Mono license](assets/geist-mono-OFL.txt) and [Lucide icon license](assets/LUCIDE-LICENSE.txt) ship with their assets. The window icon comes from the existing Agent Studio app. [build.rs](build.rs) embeds the SVGs in filename order.
