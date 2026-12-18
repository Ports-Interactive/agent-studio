# Browser platform patch

This directory contains the Rust sources, published Cargo manifest and Apache 2.0 license of gpui_platform_web 0.3.0. The upstream package records [revision 531fd5d](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9) and its registry checksum is `2d7d976cfb355527f06b3b5733649b0f0403dbf4187b8fb4c28bd2ce835cf5fa`. Cargo uses this copy via the application manifest’s patch section. The desktop platform is unchanged.

## Preserve replacement text

The hidden textarea mirrors a window around a GPUI selection. The old input listener trimmed a common prefix and suffix from the changed text, then replaced the entire selection with that shortened value. Selecting all of `{"not":"a theme"}` and inserting a theme beginning with `{"name"` lost the three characters `{"n` in Chromium. Diffing individual UTF-16 code units could also split emoji.

* `src/events.rs` delegates the noncomposing edit calculation to `src/ime_edit.rs`, registered in `src/gpui_platform_web.rs`.
* The calculation trims only unchanged context outside the old selection. It honors the browser’s post-edit caret for repeated text and compares complete Unicode scalars, returning a borrowed replacement string with relative UTF-16 counts. The listener still queries the live GPUI selection immediately before applying the change.
* The mirror’s window, deferred synchronization, composition path, input configuration and focus policy are unchanged.

Run `cargo test --release --locked --test web_ime` in `desktop-gpui` for the original case, Unicode edits and selection round trips. Then run `node web/build.mjs` and `node qa/appearance-web.mjs` for real Chromium and WebKit edits on isolated loopback origins. Remove the patch when these regressions pass with the upstream implementation. Reapply the tests to the upstream edit decoder when removing this directory.

## Present the last frame on Windows WebKit

On the WebGL2 backend of the Windows WebKit port, changing from Graphite to Light could leave the canvas visibly dark until the next input. The rendered framebuffer already held white (255) where the screenshot still showed graphite (22). Another empty animation callback or GL flush did not present it.

`src/window.rs` now coalesces a single follow-up through the existing animation callback after drawing. A zero-mask GL clear changes no pixels and lets WebKit composite the latest blit. A new GPUI presentation in that callback supersedes the pending clear. The code observes the existing canvas context only for the Windows WebKit WebGL backend. The manifest enables the WebGl2RenderingContext bindings. Other browsers, physical iOS and WebGPU retain their own presentation path.

`qa/appearance-web.mjs` samples actual PNG pixels from fresh contexts, including the phone viewport on Windows WebKit. Remove this workaround when changing the theme with one tap consistently presents the final image there without further input.
