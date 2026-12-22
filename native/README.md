# The native window

Agent Studio 2.0's desktop window: GPUI draws it, in Rust, over the same core as 1.x's
(`src-tauri/core`). [docs/MIGRATION-2.0.md](../docs/MIGRATION-2.0.md) is the plan and says where it
stands. The crate is a Cargo workspace of its own, since GPUI needs a newer compiler than
`src-tauri`; `rust-toolchain.toml` names it, and `cargo` run in this folder takes it.

```bash
node scripts/native-web.mjs     # the page the web views hold, which the build embeds
cd native && cargo run          # the window, on this computer's own app data
```

A development build has the installed app's identity, so it hands over to a running app and ends.
To run beside one, give it another: `TAURI_CONFIG='{"identifier":"…","productName":"…"}' cargo run`.

## What is where

| Place | What it holds |
|---|---|
| `src/start.rs` | The app's start, in 1.x's order: helpers, the startup guard, server mode, one instance, then the core and the window |
| `src/window/`, `shell.rs`, `settings.rs` | The window, and the shell and settings that stand in until part 2 of the plan |
| `src/tray.rs`, `badge.rs`, `alerts.rs`, `autostart.rs`, `instance.rs` | What the system shows and starts of the app |
| `src/watchdog/`, `health.rs`, `updates/` | The watch over the window, and the app's updates |
| `src/look/` | The tokens, themes, fonts and sizes of Settings → Appearance |
| `src/ui/`, `motion.rs`, `wheel.rs` | The controls, how they move, and the wheel |
| `src/web/`, `web/` | Web content: the pages, their pool, WebView2, and the page the views hold |
| `src/client.rs`, `chats.rs` | The window as one of the interfaces of the app's API |
| `pictures/` | The picture checks and the checks in real windows |
| `vendor/`, `gpui-fork.json` | The GPUI fork ([FORK.md](FORK.md)) |

## The look

`look/sheet.rs` reads the tokens from 1.x's own `src/lib/theme.css`, and `look/themes.rs` works the
themes out as `src/lib/themes.ts` does; `src/lib/native-look.test.ts` records what 1.x answers, and
the tests here compare it. Elements draw with `cx.look()` and never with a color or a size of their
own, so another theme, font, size or corner reaches all of them.

Layout, text and colors follow Chromium's rules, which 1.x's look depends on:

- `ui::init` turns on the fork's browser layout: lengths keep their fractions of a display pixel
  all through layout and are rounded only where something is painted, borders down.
- A `div()` is a block, in which the margins of neighbours collapse; in a flex column they add up.
- `sized()` gives text the line height its font asks for in whole pixels, `leading()` a multiple.
- The window draws ClearType text as WebView2 does, and converts colors to the display's profile.
  `GPUI_DISABLE_COLOR_PROFILES=1` turns the second off.

## The controls

Each control of `src/ui` names the 1.x component or class it is, and stands on GPUI Kit's unstyled
one for the keyboard, the focus and what assistive technology reads. `Held` keeps what the pointer
and the keyboard do to it, `ringed` shows the focus after a key, `scaled` gives while it is pressed,
`faded` fades it as one picture, and `hint` says the name of an icon alone. Boxes that scroll are
`scroll_box`, `scroll_list` or `text_area`: Edge's scrollbar, and a wheel that glides as Chromium's.

## Web content

`WebPage` is one piece of it, `web_view` shows it, and the pool (`src/web/pool.rs`) keeps few of
them live. WebView2 draws beneath the window, so the chat clips a page and menus lie over it; under
a dialog and out of sight its last picture stands for it.

- WebView2's calls wait for the browser, a page's creation for 100 ms and more, so the views have a
  thread of their own (`webview2/thread.rs`). The window's thread only asks.
- The browser takes and gives back graphics memory as views are made, sized, hidden and shown, and
  every window's frames are late for it. So a page that opens takes the view of one out of sight, a
  view for visuals never gets smaller, and none is hidden while anything scrolls.
- The page in every view (`web/`) builds 1.x's sandboxed frames with 1.x's modules from `src/lib`.
  Build it again after a change to either: `node scripts/native-web.mjs`.

## Checks

```bash
cd native
cargo fmt --check && cargo clippy --all-targets --features pictures,checks -- -D warnings
cargo test --lib
node pictures/compare.mjs [scene …] [--all]       # every control beside 1.x's
cd ..
node scripts/native-web-smoke.mjs [check …]       # frame colors pages chat pace
node scripts/native-window-smoke.mjs              # the app: chats, tray, second launch, Ctrl+R
node scripts/native-updates-smoke.mjs             # 1.x updates to 2.0, and 2.0 to the next
node scripts/native-macos-check.mjs clippy -- -D warnings   # what only a Mac builds
npx vitest run src/lib/native-look.test.ts src/lib/native-package.test.ts
```

**Pictures.** `pictures/scenes.json` lists the scenes, their shots and the steps before each. The
page side (`pictures/page/scenes/*.svelte`) mounts 1.x's own components and classes in Edge; the
native side (`pictures/native/scenes/*.rs`) lays the same out with the controls, headless, or in a
real window on a desktop nobody sees where a scene has web pages (`"inWindow": true`).
`compare.mjs` fails on a part that lies elsewhere, on one that looks too different, and on a color
only one side has, and writes `artifacts/native-pictures/index.html` with both sides and their
difference. Both draw ClearType at 150%. A new control comes with a scene, and a screen of part 2
with its own.

**Real windows.** `scripts/native-web-smoke.mjs` runs `pictures/window` with what a user does sent
as the system sends it. `pace` holds the window to the display: at 240 Hz at most 1 frame of 100
late while text scrolls, a dialog blurs a 4K window or a theme changes, and 2 while visuals come and
go. Reserve the computer for it.

**macOS.** Nothing here has run on a Mac yet. The crate and the fork type-check for one from Windows,
with a clang and stand-in headers (`scripts/native-macos-check.mjs`), the menu bar, the Dock badge
and the updater among them; web content has no views there yet.

## Installers

`scripts/native-package.mjs` builds them with Tauri's bundler under 1.x's names, identity, feed and
key (`tauri.conf.json`), so each replaces the other in place and finds the other's updates. A QA
build needs an identifier, product name, `mainBinaryName` and key of its own, as
`scripts/native-updates-smoke.mjs` gives it: the installer closes every program of its own name.

A copy older than 1.5.10 that goes straight to 2.0 loses this device's settings, which only 1.5.10
moves out of WebView2's storage.
