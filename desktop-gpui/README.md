# Agent Studio 2.0 · GPUI desktop

The Windows preview is a standalone Rust workspace. To pick up an assignment, see [the handoff](HANDOFF.md). The Svelte mobile PWA and Tauri 1.x app remain in the repository.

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

## Verify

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

The chat measures the turns at the current width before scrolling, caches their heights, and draws the visible area with a small margin. New text, text size changes and changes to the available width update the measurements. This trades some extra work when opening or resizing a long transcript for a stable scrollbar. The mouse wheel eases into place, and precise pixel input passes through directly.

CPU uses changes in Windows system and process time. Memory shows physical memory in use and the preview process working set. GPU reports the busiest engine across the computer and the busiest engine for this process. Preview totals cover the main process only. Separate WebView2 processes contribute to the PC totals.

## Assets

The checked-in fixture is a frozen snapshot of paths and sizes from the 1.x tree. Keep it deterministic and free of machine paths or user data. Fonts are the Latin variable Geist Sans and Geist Mono faces. The [Sans license](assets/geist-OFL.txt), [Mono license](assets/geist-mono-OFL.txt) and [Lucide icon license](assets/LUCIDE-LICENSE.txt) ship with their assets. The window icon comes from the existing Agent Studio app. [build.rs](build.rs) embeds the SVGs in filename order.
