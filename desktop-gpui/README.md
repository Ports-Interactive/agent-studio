# Agent Studio 2.0 · GPUI preview

The Windows and [browser previews](#browser-and-pwa-preview) share a standalone Rust workspace. To pick up an assignment, see [the handoff](HANDOFF.md). The Svelte mobile PWA and Tauri 1.x app remain in the repository.

## Run

Use Windows x64 with Rustup (MSVC), Visual Studio C++ build tools, a Windows SDK and the WebView2 Runtime for the bundled chart. [rust-toolchain.toml](rust-toolchain.toml) selects Rust 1.100.1 with rustfmt and Clippy **inside this directory**. The first build downloads the toolchain and dependencies.

From the repository root, open the preview with the built-in examples.

```powershell
Set-Location desktop-gpui
cargo run --release --locked
```

To start with a recorded example, run this from `desktop-gpui`.

```powershell
cargo run --release --locked -- "Sample conversation.json"
```

The executable is `studio-gpui.exe` in Cargo's release directory. It embeds the demo data, fonts, icons and chart. The preview can run alongside the installed app. There is no server to start.

## Live provider verification

Use this only with permission to consume the local terminal login's quota. From `desktop-gpui` on Windows, build the opt-in binary and run only the requested provider checks. Claude also accepts `--haiku` after the consent flag. Omit it for the default model.

```powershell
cargo build --release --locked -p studio-gpui --features verify-installed
node qa/installed.mjs codex --use-installed-login
node qa/installed.mjs claude --use-installed-login --haiku
node qa/installed.mjs gemini --use-installed-login
```

Each run creates a separate profile and project under ignored artifacts, starts the Windows window on a private desktop, exercises a fresh conversation and continuation across a restart, and checks the saved v4 chat. The QA build disables relay, setup, external actions and tool use in this mode. It uses installed CLI authentication. A real CLI can create its own session history. No keys, login data or installed workspace files are inputs to the script. This is excluded from ordinary verification. Build again without the feature for the standard executable.

## Browser and PWA preview

The same Rust chat, composer, pickers, Markdown and workflow also build for WebAssembly. The browser supplies the canvas, file picker, clipboard and a sandboxed frame for the bundled chart. Use a browser with WebGPU or WebGL 2. Windows resource meters and the native backdrop capture stay on Windows. This is a local experiment with sample data. It has no sign-in or relay connection. Reloading resets chats and drafts.

Run from the repository root with Node.js 24 and Rustup. The build installs the matching wasm-bindgen CLI under Cargo's target directory on first use. It writes a static site to `desktop-gpui/target/web/`.

```powershell
Set-Location desktop-gpui
rustup target add wasm32-unknown-unknown
node web/build.mjs
node web/serve.mjs
```

Open [the local preview](http://127.0.0.1:4382/). Use the top-left button on small screens for **Long chat** and **Workflow**. The paperclip opens a local transcript. The service worker caches the app and bundled examples. Close all preview tabs after rebuilding so the updated worker can activate.

To test on an iPhone, serve that directory on its own trusted HTTPS origin reachable from the phone. Keep it separate from the 1.x PWA. The preview server accepts `GPUI_HOST` (the computer's LAN address), `GPUI_CERT` and `GPUI_KEY` (paths to trusted TLS certificate and key files outside the site), and optional `GPUI_PORT`. It binds only to loopback by default. On a static host, serve WebAssembly as `application/wasm` and set `Content-Encoding: gzip` when returning the precompressed files.

In Safari, open the site, use **Share → Add to Home Screen**, launch it, then reopen it offline. Test a swipe in Long chat, the software keyboard, text selection handles, copy and paste, rotation, and returning to a draft after locking the phone. A page that iOS discards will restart with sample data. Desktop WebKit emulation cannot verify these device behaviors.

### Browser checks

Build the site first. From the repository root, install the test dependencies once with `npm ci` and `npx playwright install chromium webkit`. Then run the checks in the Rust workspace.

```powershell
Set-Location desktop-gpui
cargo clippy --release --locked --target wasm32-unknown-unknown -- -D warnings
node qa/web.mjs
```

The tests use fresh origins, a 390 × 844 touch viewport and a 340 px narrow layout. Both engines open the chart, navigate the long list, change reasoning, edit a draft, resize the viewport, stream a local answer, open Workflow, import the sample transcript and relaunch with the server stopped. Chromium also checks a swipe, clipboard, undo, freeze and resume, and installability diagnostics. The tests inspect screenshots for visible content and save them in `artifacts/gpui/`.

Windows Playwright WebKit 26.6 produced blank screenshots after changing the backing width of a WebGL 2 canvas. A plain canvas clearing to green reproduced this without GPUI. On Windows the WebKit test opens the narrower layout on a fresh navigation. Chromium tests a live width change and restoration. Both exercise the reduced height with the editor focused. Keep rotation on the physical device checklist.

For a dedicated measurement run, reserve the computer in Agent Studio first, run `node qa/measure-web.mjs` from this directory, then release it. The script reports medians from three fresh contexts per browser on loopback. Launch time ends when the first GPUI frame clears the splash. The second load uses the offline cache. List timing starts on touch and ends at the next animation frame with the long chat laid out. Memory covers WebAssembly linear memory only, excluding browser and graphics allocations. Both scripts use `?qa=1` for frame state and memory size. They never read chat text through that interface.

## Verify the Windows preview

From the repository root, run the native checks with Node.js 24. Only Node built-ins and the repository's Windows desktop helper are used. No npm install is needed.

```powershell
node desktop-gpui/verify.mjs
```

[verify.mjs](verify.mjs) checks formatting, runs Clippy on all targets with warnings denied, runs the Rust tests and builds the locked release binary. The [smoke test](qa/smoke.mjs) opens that binary on a hidden Windows desktop, navigates the long chat in both directions, checks the scroll range, narrows the window and restores it. On failure, look in the printed `artifacts/gpui/smoke-*` directory for the last window or panic report. It uses only the synthetic examples.

For a focused test while editing, run `cargo test --release --locked scroll::` in `desktop-gpui`. Replace `scroll` with the relevant module. Use a separate Cargo target directory per checkout if overriding the default. Leave running user windows alone.

## Try it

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

## Scope

The desktop shell, composer, scrolling conversation list, Markdown, selection, popups and source view are built in Rust with GPUI Kit 1.0. The chart opens in a separate child WebView2 window using Wry. Only the bundled chart runs HTML. Its input is the aggregate language totals.

Local examples use a frozen list of 997 tracked source, test, script and documentation paths with their sizes. The query engine supports path search, largest files, language counts and a few prepared examples. Streaming and work history are simulated. The model and reasoning selectors demonstrate the controls. Workflow plays a local 26-second demonstration. Fast changes playback speed.

The app never connects to a provider, runs tools, syncs data or modifies the main application. Its chats, drafts and settings last for one process. Opening an export reads the chosen file into memory for display. The reader projects user and assistant Markdown, model names, durations and block counts. It does not restore accounts, load attachments, run imported artifacts or write to the source file. The WebView uses a separate temporary profile.

## Scrolling and resources

On Windows, the chat measures the turns at the current width before scrolling, caches their heights, and draws the visible area with a small margin. New text, text size changes and changes to the available width update the measurements. This trades some extra work when opening or resizing a long transcript for a stable scrollbar. The mouse wheel eases into place, and precise pixel input passes through directly.

The browser measures the visible turns and estimates the remaining height at the current width. It keeps the scrollbar range stable as GPUI learns the actual row sizes. This avoids building every Markdown view on the browser thread before the chat appears.

CPU uses changes in Windows system and process time. Memory shows physical memory in use and the preview process working set. GPU reports the busiest engine across the computer and the busiest engine for this process. Preview totals cover the main process only. Separate WebView2 processes contribute to the PC totals.

## Assets

The checked-in fixture is a frozen snapshot of paths and sizes from the 1.x tree. Keep it deterministic and free of machine paths or user data. Fonts are the Latin variable Geist Sans and Geist Mono faces. The [Sans license](assets/geist-OFL.txt), [Mono license](assets/geist-mono-OFL.txt) and [Lucide icon license](assets/LUCIDE-LICENSE.txt) ship with their assets. The window icon comes from the existing Agent Studio app. [build.rs](build.rs) embeds the SVGs in filename order.
