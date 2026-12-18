# GPUI appearance and controls

## Scope and reference

The shared editor opens with Ctrl+, in the isolated preview. Desktop and WebAssembly render it in GPUI. The web bridge handles browser APIs, startup color and font bytes. The desktop bridge handles isolated device storage and Windows color and motion preferences.

| Area | 1.x reference | GPUI implementation and evidence |
| --- | --- | --- |
| Theme colors and contrast | `src/lib/theme.css`, `colors.ts`, `themes.ts` | `src/appearance/{colors,themes,tokens}.rs` and `assets/appearance.json`. Rust checks all 213 semantic colors and 20 editable colors against the TypeScript output in 73 scenarios. These cover 22 built-ins at three contrasts and seven difficult custom palettes. |
| Local customization | `appearance.svelte.ts`, `AppearanceSettings.svelte`, `ColorPicker.svelte` | `settings.rs`, `editor.rs`, `panel.rs`, `picker.rs`. Dark, Light and System, independent selections, copy on edit, duplicate, rename, deletion with confirmation, text import and export, HSV, hex, reset and the live conversation sample. |
| Type and layout | `fonts.ts`, `theme.css`, `styles.css` | `fonts.rs`, `tokens.rs`. Interface, chat and code fonts and sizes, line spacing, code ligatures, chat width, corners, sidebar motion, resource meter style and native zoom. OS reduced motion overrides animation preferences. |
| Brand and model identity | `BrandMark.svelte`, model and provider components | `marks.rs`, bundled SVGs and `qa/appearance-marks.mjs`. Seventeen original model prints, version chips, account colors and fallback identities. |
| Picker and actions | `ChoicePicker.svelte`, `styles.css` | `src/controls.rs` and `src/controls/`. GPUI focus, hover, pressed and accessible names, virtualized search and typed choices. Tests include a 50,001-option list, disabled options, movement, selection and typeahead. The three font menus use this control. |
| Device state | `src/app.html`, `src-tauri/src/appearance.rs`, `appearance.svelte.ts` | `device.rs`, `web/appearance.js`, `web/index.html` and `web/sw.js`. Sparse settings, OS and cross-tab changes, asynchronous native writes and optional fonts cached after selection. |

## Using the shared pieces

Read `appearance::palette()` once per view. Its colors use `rgb` except for `hover` and `active`, which use `rgba`. Use `token("syntax-title")` for opaque semantic colors and `token_rgba("border")` for source alpha. These names match the CSS tokens without the leading dashes. Re-read colors in hover callbacks. Use `ui_px`, `chat_px` and `code_px` for text, `control_px` for control dimensions, `zoom_px` for fixed spacing, `radius` for corners and `chat_width` for the conversation measure. Sizes already include desktop zoom.

Use `appearance::provider_mark(provider, account_color, size)` for a standalone glyph and `appearance::model_mark(model, provider, account_color, MarkShape::Chip)` for a model print. The optional account color is the named 1.x color. Shapes also include Sidebar, Tile, PhoneTile, Pill and Badge.

Create each picker in its owner once. Update its options when the backing data changes. Set the selection by stable ID and render the child entity in each frame.

```rust
use crate::controls::{ButtonKind, Choice, Picked, Picker, text_button};

let picker = cx.new(|cx| {
    Picker::new("Computer", window, cx)
        .field(true)
        .searchable(true)
});
picker.update(cx, |p, cx| {
    let local = Choice::new("local", "Desktop").icon("monitor");
    let other = Choice::new("other", "Laptop").detail("Offline").disabled(true);
    p.set_options(vec![local, other], "local", cx);
});
cx.subscribe_in(&picker, window, |s, _, choice: &Picked, window, cx| {
    s.select_computer(&choice.id, window, cx);
}).detach();

let run = text_button("run", "Run", ButtonKind::Primary)
    .on_click(cx.listener(|s, _, window, cx| s.run(window, cx)));
```

Use `glyph_button` for labeled icon-only buttons and `command` for a surface with custom content. The picker supports custom trigger, leading and aside rendering, an optional footer, typed candidates and alignment to the trailing edge. When a picker is open, let its interceptor handle navigation before app shortcuts. Call `dismiss` when an owner hides an open picker. GPUI Web's keystroke heuristic flags plain Enter and Tab as pending input. Check the text input's `is_composing()` before handling navigation or submission.

## Persistence and loading

Keep the guard returned by `appearance::prepare_device(profile_dir())` alive around the native GPUI run. The profile must already have a regular `.studio-gpui` file containing `agent-studio/2`. The editor never creates a profile. Missing or invalid markers and the demo use memory only. The writer coalesces changes, syncs a separate file, rechecks the marker and atomically replaces `appearance.json`. Shutdown waits for the last write. No appearance data belongs in a conversation, workspace export or relay.

The PWA uses `agent-studio.theme` and `agent-studio.appearance` in origin-local storage. A derived `agent-studio.opening-looks` entry supplies the background before Wasm is ready. The worker installs the default Geist faces with the app. Optional bundled families use local fingerprinted URLs and a separate cache. Only selected families are downloaded. Local device fonts require browser permission and their bytes stay out of CacheStorage.

## Checks

Run from the repository root with the prerequisites in [README.md](README.md).

```powershell
node desktop-gpui/qa/appearance-reference.mjs
node desktop-gpui/qa/appearance-marks.mjs
node desktop-gpui/verify.mjs
node desktop-gpui/qa/appearance-native.mjs
cargo clippy --manifest-path desktop-gpui/Cargo.toml --release --locked --target wasm32-unknown-unknown -- -D warnings
node desktop-gpui/web/build.mjs
node desktop-gpui/qa/appearance-web.mjs
node desktop-gpui/qa/web.mjs
```

The native test reads pixels from a hidden Windows desktop running the isolated preview. The browser test uses new loopback origins and fresh contexts, with an in-memory clipboard for exported theme text. It checks a selection replacement that exposed a [browser platform bug](vendor/gpui_platform_web/PATCHES.md). For offline relaunch, the server actually stops. Playwright's WebKit network emulation can reject navigation before the service worker sees it. Screenshots go under `artifacts/gpui`.

Optional font verification requires the repository's npm dependencies and the following isolated, pinned extraction tools. The fonts and licenses are already checked in. The tools compare bytes by default. Pass `--write` to the respective asset scripts only when deliberately refreshing a 1.x reference.

```powershell
npm.cmd install --prefix artifacts/appearance/fonts --no-save --ignore-scripts --no-fund --no-audit wawoff2@2.0.1 '@fontsource/geist@5.3.0' '@fontsource/geist-mono@5.3.0' '@fontsource/inter@5.3.1' '@fontsource/atkinson-hyperlegible-next@5.3.1' '@fontsource/source-serif-4@5.3.2' '@fontsource/jetbrains-mono@5.3.1' '@fontsource/fira-code@5.3.1'
node desktop-gpui/qa/appearance-fonts.mjs
```

## Isolated preview evidence

The 2026-12-18 Windows run on this component branch passed the reference, print and optional font checks. The native gate passed formatting, release Clippy with warnings denied, 46 application tests, three browser edit decoder tests and hidden-window smoke. At 150% display scaling the short chat stayed top-aligned and the 997-turn list returned to its exact bottom offset through 1200 → 900 → 1200 logical pixel widths. The separate native palette check passed at 1440 × 910.

The locked release Wasm Clippy and build passed. The browser appearance suite passed Chromium and WebKit at desktop and phone sizes. It checked contrast-preserving copy and import, invalid input replacement, picker confirmation, focus, sparse state, first-choice Inter downloads, cross-tab mode changes, offline relaunch, touch mode switching, emulated system light and reduced motion, and restored startup colors. Screenshot pixel checks caught a previous-frame presentation issue on Windows WebKit. The browser platform [patch notes](vendor/gpui_platform_web/PATCHES.md) cover both regressions. The standard browser checks cover the chart, file import and 997-turn list.

## Verification boundaries

A passing palette comparison checks resolved color values. Text shaping, line breaks, shadows, animation, accessibility technology and actual interaction need rendered checks too. The editor uses the native renderer on Windows and browser GPU rendering for the PWA. Native OS font enumeration and browser font permission are separate paths. Browsers without local font access can use the bundled families. Device font permission, native window decorations on other Windows releases, OS theme transitions, screen readers, physical keyboards, software keyboards and real iPhone behavior still require device verification. New views and embedded visuals or screens need to consume the corresponding role and semantic tokens as they migrate. Artifact documents keep their own style.
