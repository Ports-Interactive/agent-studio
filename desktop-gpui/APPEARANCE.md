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

## Product checks

The same editor opens from Settings → Appearance on a device registered to an isolated workspace. These checks use disposable profiles and fixture accounts. Build the native product, synthetic CLI and PWA first. The typography comparison also needs the Svelte production bundle in `build/` on the same branch.

```powershell
node desktop-gpui/qa/workspace-native.mjs --appearance-product
node desktop-gpui/qa/workspace-native.mjs --paired-content --frame-fonts --web-only
node desktop-gpui/qa/workspace-native.mjs --reading
node desktop-gpui/qa/typography.mjs
```

| Check | Observations from 19 December 2026 |
| --- | --- |
| Product editor | The hidden Windows desktop at 150% scaling (`product-eHLIUQ`) and Chromium and Windows WebKit phone emulation (`product-FJIyxY`) exercised switching, editing and importing themes, all 20 color controls, contrast, invalid input recovery, deletion, typography, scaling, layout, animation preferences and resetting. Clicking a contrast slider now puts Home, End and arrow commands on the slider. |
| Persistence | The checks relaunch the app, compare the saved device choices, inspect synthetic shared metadata for leakage and reset to sparse defaults. Browser clipboard and denied device-font permission are simulated. Windows loads its device catalog, types the import sample directly and checks zoom and resource-meter controls. |
| Font identity | A successful file load could still leave DirectWrite on the fallback. The bundled Source Serif 4 variable face registers under `Source Serif 4 14pt` on Windows. The product test now resolves each selected GPUI font and checks the family, including after relaunch. Windows passed with Inter, Source Serif 4 and JetBrains Mono in `product-THksrP`. |
| Sandboxed fonts | In `product-t7IJft`, Chromium and Windows WebKit loaded the chosen chat family for visuals, interface family for screens and code family for both. The check asked each sandbox for the 400 and 700 weights, exercised its button, required embedded bytes for selected bundled faces only and observed no external font request. A separate Windows WebView2 pass (`product-vBBfNO`) exercised standard content. The custom family check ran in the browsers. |
| Mixed glyphs | `product-aUubUs` exposed an empty prompt and an invalid texture upload with OpenDyslexic. That face has both monochrome and color glyphs. The renderer now checks individual glyphs before requesting the color atlas. `product-t7IJft` counted 493 foreground letter pixels and over 130 colored emoji pixels on both browsers in the same prompt. See [the browser renderer notes](vendor/gpui_platform_web/PATCHES.md). |
| Reading position | Both phone engines (`product-ySYqKi`) and the hidden desktop (`product-WH0QyY`) changed type size while another chat was paused in a 997-turn transcript. The reader remeasured the paused view on return. See the [reading checks](src/scroll/README.md). |
| Chat geometry | `type-oG9cbN` contains paired screenshots and JSON from both browser engines at 390 × 844, 1180 × 820 and 844 × 390. Each site opened its own synthetic 24-chat snapshot containing the same 34-message Opus conversation. All six pairs passed the geometry assertions. |

At 390 px the outside edge of the prompt moved from about 58 px to 44.5 px. The reference was 44.64 px. Both bodies measured 322 px wide. The vertical distance from heading to closing paragraph through the code block was 226 px in GPUI versus approximately 225.97 px in Svelte. The harness compares wrapping, padding, heading rhythm, model and history alignment and footer ordering. It keeps the larger GPUI touch controls, requires a visible line of prose in short landscape and allows the overall vertical position to differ. This checks measured layout and visual samples. It cannot establish identical font rasterization or behavior on a physical phone.

## Mobile input and accessibility

```powershell
node desktop-gpui/qa/accessibility.mjs
node desktop-gpui/qa/workspace-native.mjs --drawer --web-only
node desktop-gpui/qa/workspace-native.mjs --sidebar
node desktop-gpui/qa/motion.mjs
```

The Viewer sends an AccessKit tree to a non-painting browser adapter. Only visible rows and the topmost modal reach the browser. Activating the semantic controls enters the same GPUI dispatch path as the corresponding buttons. A focused input uses the single browser keyboard receiver. The browser tree and idle receiver omit private values, including a revealed workspace key. During native text composition, the browser controls its own temporary editing buffer. The adapter retires its tree on suspension. It leaves independently titled HTML frames to the browser.

The ordinary login test uses no `?qa` parameter. Chromium checks its actual accessibility tree through CDP. Windows WebKit checks role locators and DOM focus. The sequence exercises installation, keyboard activation and return focus, a disposable workspace, showing and hiding the key, conversation search, menu and alert traversal, cancelling a keyboard-initiated delete, the visible transcript, the phone workflow overlay, sign-out and reload.

A separate viewport journey simulates safe areas and a software keyboard by adjusting browser geometry. At 744 × 390 with 47 px side cutouts, a remaining width of 650 px uses the drawer. At 844 × 390, a keyboard reducing the visible height to 220 or 185 px leaves the input and send controls reachable. The checks include two draft images, a multiline draft, changing orientation, dismissing the keyboard and sliding the drawer. Chromium injects touch events over CDP. Windows WebKit uses synthetic pointer sequences for pans and the driver's taps. This cannot establish VoiceOver, iOS composition, safe-area or keyboard behavior on an iPhone.

An older GPUI focus update could overtake a newer browser focus request. A quick Enter then went to the previous control even though the workflow list had already arrived. The adapter now protects the visible focus request until acknowledged or superseded. The test checks the seeded workflow manifest and switches modes rapidly by keyboard before opening the workflow. A second case involved a touch gesture after keyboard navigation. Removing the focused button left the document body handling Escape. The touch path restores the hardware receiver and avoids reopening the software keyboard. The 320 px drawer test checks both receiver ownership and Escape.

The tests passed on Chromium and Windows WebKit with a temporary loopback relay. Separate targeted checks passed the 320 px Chromium case (`product-h3Owxa`) and 15 rapid WebKit mode changes. For viewport testing, `product-qL5Zp9` passed on both engines. No physical screen reader or iPhone was used.

## Motion

The navigation animation follows the chosen section instead of an individual chat. Changing Active, History, Screens or Workflow fades the list for 120 ms. Changing the page or opening a docked viewer fades it for 180 ms. A fresh welcome rises 6 px over 260 ms independently of its editor. Explicit theme changes blend premultiplied colors over 260 ms. The app can start a new blend from the visible palette. Persisted settings, platform chrome and sandbox styles receive the selected colors immediately.

The browser check uses Inter at 18 px with a 2× device scale. Both Chromium and Windows WebKit (`motion-RBEjIC`) showed 156 px of text ink on the resting install button, 152 px while held, then 156 px on release. Accessible bounds stayed fixed. Reduced motion held all three samples at 156 px. The paired part checked monotonic list, page, welcome and theme transitions, stable composer bounds, the welcome offset and immediate reduced-motion endpoints. This evidence covers the tested actions. It does not establish identical effect timing on the native compositor.

The motion test seeds appearance only in the test page. Initializing every frame also ran the test hook inside sandboxed content where local storage is intentionally unavailable. Keep the top-level guard and the assertion on page errors.

## Welcome, title and sidebar type

The typography driver also samples the visible text in two independently rendered welcome pages. It checks the title, welcome heading, Agent A mark, wordmark and search prompt at 390 and 1180 CSS pixels wide. Negative spacing uses the original shaped glyphs. Only the two labels opt in. The Rust regression in `tests/tracking.rs` includes kerning positions, combining marks in a second font, a ligature, reversed visual order, reflow and shared layout ownership.

In `type-V8hHjI`, Chromium and Windows WebKit at 390 × 844 measured a title starting at x=53 and spanning 107 px in both apps. The GPUI heading spanned 214 px at x=88 against 215 px in Chromium and 214 px in WebKit for Svelte. Its top was 3 px lower. The 14 × 16 mark and the 116 px search prompt matched. The wordmark measured 80 px against 80 px in Chromium and 79 px in WebKit. Windows WebKit paints the variable weights differently, even with the same nominal weight.

At 1180 × 820 with touch enabled, the heading was 8 px higher in GPUI. Its width was within 1 px of Svelte on both engines. The search control retains its 44 px touch target instead of 32 px. The check measures the text baseline relative to each field and verifies both target sizes. The landscape case continues to test the conversation geometry. These are browser comparisons with synthetic data and do not qualify physical-device rendering.

## Verification boundaries

A passing palette comparison checks resolved color values. Text shaping, line breaks, shadows, animation, accessibility technology and actual interaction need rendered checks too. The editor uses the native renderer on Windows and browser GPU rendering for the PWA. Native OS font enumeration and browser font permission are separate paths. Browsers without local font access can use the bundled families. Device font permission, native window decorations on other Windows releases, OS theme transitions, screen readers, physical keyboards, software keyboards and real iPhone behavior still require device verification. Embedded visuals and screens receive only selected bundled font data. User-installed font files stay local to the app. Artifact documents keep their own style.
