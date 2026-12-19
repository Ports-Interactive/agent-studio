# Reading a conversation in GPUI

Windows and the verified Viewer share the transcript, disclosures, gestures and panel layout. A reader belongs to one chat view in one window. Deleting the chat, discarding its scratch view or changing workspaces releases it. Neither a workspace save nor a relay message serializes the reading position.

## Scope

| Area | Reference in 1.x | Rust implementation |
| --- | --- | --- |
| D01 · pause, resume, send and return | `seen-end.ts`, `chat-places.ts`, `chat-recall.ts`, `virtual-space.ts`, `+page.svelte` | `reader.rs`, `place.rs`, `seen.rs`, `bar.rs`, `../scroll.rs`, `../workspace/{conversations,messages,work}.rs` |
| D02 · chat and panel layout, dates | `chat-days.ts`, `MessageView.svelte`, `PanelResize.svelte`, `side-panels.ts` | `../workspace/{dates,layout}.rs`, `../workspace/content/panels.rs`, `../history/panel.rs`, `../../usage/src/locale.rs` |
| D03, D04 · Markdown and code | `markdown.ts`, `MessageView.svelte` | `../prose/` and [the rendering guide](../../PROSE.md) |
| D05 · selection and copying | `MessageView.svelte`, `virtual-space.ts`, browser text selection | `../../vendor/gpui-base/src/text_selection/virtual_rows.rs`, `../history/selection.rs`, `../workspace/{layout,messages}.rs` |
| H04, H05 · motion, keyboard, touch | `styles.css`, `SubagentPanel.svelte`, `PanelResize.svelte`, `tests/{motion,chat-card,chat-follow}.spec.ts` | `../controls/press.rs`, `../history/{motion,panel}.rs`, `../workspace/layout.rs`, `../composition/header/actions.rs` |

## State and input

- GPUI's `ListState` owns measurement, offset, clipping and row lifetime. The scrollbar estimates the unmeasured extent from the rendered rows. A width or count change may need a new sample. Progress chunks do not walk the whole transcript to recompute it.
- Each parked transcript records the generation of its last layout. Font, size, zoom or reading-width changes remeasure only the current transcript. On return a stale transcript keeps its fractional first-row anchor and measures at the new scale. The test changes chat text from 14 to 17 px while the long conversation is parked, revisits it, restores the original size and verifies the read position again.
- Visible message, answer, work item and attachment landmarks record the actual GPUI geometry. A disclosure can pin its summary or an enclosing row and reserve the lost space below the transcript. The reserve cannot scroll beyond that position. New content and upward motion consume it. The per-chat anchor survives a temporary layout that fits all the remaining text.
- Mouse wheels, high-resolution trackpads, keys, touch panning, the scrollbar and selection drags all express reading intent. A downward request retains the recent ends the reader saw as the reply grew. A send from the end can glide once. A paused conversation stays paused. New chunks and automatic compaction do not start that animation. Reduced motion bypasses glide and compact icon compression.
- Selectable rows opt into the [vendored selection adapter](../../vendor/gpui-base/PATCHES.md). A drag can retain its two endpoint layouts after scrolling past them. Rows between the endpoints are resolved in message order on Copy. This path validates the chat and neighboring IDs, reuses the existing Markdown parser and disclosure state, and never asks a host for a hidden tool result. Existing input fields keep their own selection and clipboard handling.
- The title stays on the window surface. On a wide window a 12 px gap separates two sibling cards. Left and Right change the right panel by 10 px or 50 px with Shift. Home and End choose the smallest and largest usable width. Enter and double-click clear the preference. The sub-agent and artifact widths are independent device settings. The narrow agent drawer uses the GPUI base focus trap. Reopening a chat with a docked panel leaves focus in the chat.

## Reproduce

Build the native application, deterministic CLI fixture and WASM bundle following [the build guide](../../README.md). These product journeys create a new test profile and a private relay for each invocation. Run from `desktop-gpui` on Windows. The browser clipboard tests install a page-local sink. Native input targets only the fixture HWND on its hidden desktop.

```powershell
node qa/workspace-native.mjs --reading --native-only
$env:STUDIO_TEST_WEB = 'chromium'
node qa/workspace-native.mjs --reading --web-only
$env:STUDIO_TEST_WEB = 'webkit'
node qa/workspace-native.mjs --reading --web-only
Remove-Item Env:STUDIO_TEST_WEB
node qa/workspace-native.mjs --content
node qa/workspace-native.mjs --history
node qa/workspace-native.mjs --prose
```

A read-only diagnostic probe exposes geometry and state for synthetic tests. The application only enables the probe through the native QA switch or the browser's QA query flag.

## Windows Playwright WebKit rotation

`node src/scroll/webgl-check.mjs` runs a standalone graphics control. Each engine clears a WebGL 2 surface to red, green and then blue, captures its framebuffer and samples the displayed pixels of a screenshot. It exercises both a newly created canvas per size and a resized canvas shared across all sizes. There is no Agent Studio code, relay or worker in the page.

The Windows WebKit build tested here read back the correct GL color but presented the page background (RGB 17, 17, 19) after resizing a single WebGL canvas. A new context per canvas worked. Both variants presented correctly in Chromium. Replacing only a wgpu surface cannot move a GL device's existing textures and atlas to a new canvas. The [Windows WebKit patch](../../vendor/gpui_platform_web/PATCHES.md) keeps its original GL surface and presents through ImageBitmap on this port. Chromium, WebGPU and Apple devices retain direct presentation. A real iPhone must verify rotation, keyboard dismiss and restoration.

`--reading` always asserts actual presentation by default. For a separate check of layout and GPUI's generated frame when this specific compositor fails, opt into a mirror only in the isolated Playwright session. This copies the GPUI framebuffer at presentation to an inert 2D test canvas. Its screenshots have a `diagnostic-copy-` prefix. They cannot establish WebKit presentation or device fidelity.

```powershell
$env:STUDIO_TEST_WEB = 'webkit'
$env:STUDIO_TEST_WEBKIT_MIRROR = '1'
try {
    node qa/workspace-native.mjs --reading --web-only
} finally {
    Remove-Item Env:STUDIO_TEST_WEBKIT_MIRROR
    Remove-Item Env:STUDIO_TEST_WEB
}
```

## Verification evidence


The following captures use a disposable CLI fixture, a separate Windows desktop and a private loopback relay. The workspace contains 24 archived chats exceeding 2.4 MB together, six active chats, a 997-turn text conversation, grouped tool records and an image stored under its content hash. The GPUI fixture answers deterministic prompts. These checks do not establish live provider access or iPhone behavior.

| Invocation | Evidence | Result |
| --- | --- | --- |
| Release application tests and Clippy | `cargo test --release --locked --offline -p studio-gpui --bin studio-gpui`, native and `wasm32-unknown-unknown` app Clippy with `-D warnings`, `node web/build.mjs`, native release build | 237 application tests passed. Both lint runs and builds passed. |
| Windows `--reading --native-only` | `product-SRgQCW` | Passed. Local dates, switch and recall, 997 turns, wheel, keyboard, an open disclosure, virtual space, another device appending to the chat, send above and at the end, and pointer selection with Escape. |
| Chromium phone emulation `--reading --web-only` | `product-FVPgM3` | Passed. Forward and reverse virtual selection, repeated scrolling at the edge, a CDP long-press across a prompt and reply, image-adjacent code and Unicode text, isolated composer clipboard, portrait and landscape with a temporary fit. Held glyph width by weighted pixel spread was 92.7% of rest and 100.0% with reduced motion. |
| Windows WebKit phone emulation `--reading --web-only` | `product-OV8Th5` | Failed on the first rotation with correct framebuffer size and no context loss. Before rotation, both virtual selection directions, edge scrolling, image, code and composer passed. The held glyph measured 92.9% and 100.0%. WebKit used synthetic DOM wheel events because its mobile driver lacks Playwright wheel input. |
| Windows WebKit diagnostic mirror | `product-OEVDLX` | Before the patch, the diagnostic isolated layout and temporary-fit logic. This run did not establish presentation after rotation. |
| Windows WebKit phone emulation after the patch | `product-fZLlKr`, `web-Ml23Bg` | Passed the same unmodified `--reading` screen checks. Verified the landscape and portrait images, temporary fit and exact return to the paused position. The offline preview now covers live width changes, landscape, portrait and a subsequent tap in both engines. A subsequent [matched-layout check](../../APPEARANCE.md) requires visible prose at 844 × 390. |
| Windows and both browser engines `--reading` after the type change | `product-WH0QyY`, `product-ySYqKi` | Passed. Changed the parked 997-turn transcript to 17 px, verified the same turn in view with larger text and fewer than 40 painted rows, then restored the smaller type. |
| Windows `--content` | `product-B775kQ` | Passed at 150% DPI. Checked the full-height 12 px grip inside the gap, its physical contrast against the background (14.4:1 at the weakest of three samples), Tab and Shift+Tab, Home and End, Arrow and Shift+Arrow, Enter, a 46 px drag, Escape mid-drag and restoring the preferred width. Also exercised the interactive native preview, downloads, source, modal and panel switches, visuals, file sets and a screen. |
| Windows and both phone engines `--history` | `product-L8Wxi0` | Passed. Tool, diff and plan disclosures, receipt, docked agent resized independently, chat-local state, full-height narrow drawer, trapped forward and reverse keyboard traversal, Escape and touch reopen. |
| Windows and both phone engines `--prose` | `product-GtfE54` | Passed. Persisted Markdown and code. Browser checks copied the expected Unicode code and verified the remote console action was absent. |

The native capture does not read the machine clipboard. Real touch and VoiceOver, Windows Narrator and alternate OS font rendering still need separate checks. Keep `--reading` in its ordinary mode for any real presentation verdict.
