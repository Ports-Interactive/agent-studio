# Browser platform patch

This directory contains the Rust sources, published Cargo manifest and Apache 2.0 license of gpui_platform_web 0.3.0. The upstream package records [revision 531fd5d](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9) and its registry checksum is `2d7d976cfb355527f06b3b5733649b0f0403dbf4187b8fb4c28bd2ce835cf5fa`. Cargo uses this copy via the application manifest’s patch section. The desktop platform is unchanged.

## Mouse and pen cancellation

`src/events.rs` and `src/window.rs` track the active button's pointer
ID. A matching cancel, premature loss of pointer capture or re-entry
without held buttons sends a GPUI exit with no button. A late release
cannot complete a click. A normal up still precedes implicit capture
loss. A fresh mouse or pen down can supersede a lost pointer. A hover
from a second device leaves the active drag alone. An interrupted
touch reaches the recognizer's cancelled phase even if capture loss
is its only indication.

Run `node qa/pointer-cancel.mjs` and `node qa/motion.mjs` from
`desktop-gpui`. These use unsigned, isolated loopback sessions and Inter
at 18px and 2× pixel density. No installer runs. Both Chromium and
Windows WebKit exercise held and resting text, cancellation, loss of
capture, re-entry, a different pointer, the next tap and reduced motion.
Capture loss and cancellation on mouse, touch and pen use injected
PointerEvents. Chromium also uses CDP touch cancellation. WebKit's
touch cancellation is synthetic.

## Browser accessibility

`src/accessibility_values.rs` includes the current selection in the
description of a select-only combo box or a button with an explicit,
nonnumeric value. Previously a model had a name but its current choice,
such as Opus 5, did not reach the browser accessibility tree. Keep the
control name stable and preserve other descriptions. Reconciliation
removes the attribute when no value or hint remains. Editor, password
and numeric range values never enter this path. Test using
`cargo test --test web_accessibility` and
`node qa/workspace-native.mjs --appearance-product --web-only`.

`src/accessibility.rs` maps all seven AccessKit `AriaCurrent` values
and removes the attribute when no longer current. Sidebar destinations
use this state for the active conversation. Tab selection is separate.
`--sidebar-keys` checks activation and replacement focus in both engines.
The same adapter maps all five AccessKit `HasPopup` variants through
`src/accessibility_values.rs`. Chat rows use the menu variant and keep
`aria-current` when selected. The `web_accessibility` integration test
checks clearing and hiding a recycled node. `qa/sidebar-parity.mjs`
compares the rendered metadata and touch targets to the 1.x app. Explicit
`Live` settings also reach `aria-live`. Timers keep `off` even in a live
region so only status changes, such as a new pending chat, are announced.

`src/accessibility.rs` translates GPUI's AccessKit frame to browser roles,
names, descriptions, states, clipped geometry and visible text. The
`src/window.rs` adapter registers on window creation, including the login
screen, and releases its DOM tree on teardown. The application continues to
paint and hit-test its own canvas. The semantic layer has no pointer targets.
Existing DOM nodes retain their identity when a frame moves or changes state.
Hidden, scrolled-out, covered and suspended content leaves the tree.
Running reply clocks use the timer role with live announcements off. A screen
reader can inspect the value without interrupting speech every second.

Focus and activation go through GPUI's AccessKit action channel. Arrow keys,
Tab and Escape share the existing platform handlers in `src/events.rs`.

A focus request is asynchronous. On Windows WebKit a previous frame could
take focus between choosing a Workflow tab or Connections button and
pressing Enter. The hardware key then closed the drawer. Keep the specific
visible target until GPUI acknowledges it, another event supersedes it or
it leaves the tree. Exercise the mode changes in `qa/accessibility.mjs`
against a fresh workflow manifest without pausing before activation.

A pan following Tab navigation can dismiss a drawer that owns browser
focus. Chromium then sends the next Escape to the document body. On touch,
when an assistive node still has focus, move the hardware key receiver
back to the non-editing textarea before that node disappears. Leave GPUI
focus, live composition and independently hosted frames untouched. Check
Tab, swipe, reopen and Escape in `--drawer` at every phone width.

`src/ime_mirror.rs` stays the only DOM editor. The adapter supplies its
current accessible name without copying field values into other nodes.
For private fields the browser transfers cancellable insertions straight
into GPUI. Non-cancelable commits and completed compositions are redacted
before adopting the IME baseline. This prevents the browser from retaining
the actual key after the edit. Marked text belongs to the browser while
an IME is still composing. A suspended document and an editor that loses
focus retire their committed baseline, including after assistive navigation
with no pointer or keyboard input.

On Chromium a tap inside a preview can leave the embedded iframe holding
hardware input. Replacing the frame can instead leave focus on the body.
When a GPUI control handles the next tap outside the frame, `src/events.rs`
returns keys to the disabled-keyboard mirror only if the old frame or page
itself still has focus. It leaves new focus targets, input controls, virtual
keyboards, composition, consumed gestures and pans alone. Recheck the
modal and live-replacement paths with `node qa/artifact-layout.mjs` and
`node qa/workspace-native.mjs --artifact-revisions` before retiring this patch.

Sibling sandboxed frame documents keep their own browser-managed semantic
trees. The adapter does not enter or read them.

The application tests `node qa/accessibility.mjs` in fresh, disposable
Chromium and WebKit profiles without QA hooks. Chromium also checks the
browser accessibility tree via CDP. These checks provide no direct evidence
of VoiceOver on a physical iPhone or Narrator on a real desktop.

## Explicit browser families

The 1.x PWA always offers System and System serif. WebKit can render
these through CSS but does not supply the font files to GPUI. The app
can now request a particular CSS stack using the internal prefix in
`src/css_family.rs`. The first component selects sans, serif or mono.
A loaded metrics face and an optional family name follow. The selector
is generated in memory, never saved in place of a user preference.

`src/text_system.rs` detects these requests separately from missing
glyph fallback. The browser aliases keep distinct font IDs for style
and weight, use the loaded face for line spacing and reuse the existing
Canvas measurement and raster paths. Ordinary loaded faces never enter
the additional layout pass. `src/css_clusters.rs` maps a proxy shape in
visual order to UTF-8 source ranges. It groups extended graphemes, keeps
ligature bytes together and leaves tabs and ambiguous splits unchanged.
`src/css_layout.rs` positions the replacements using measured advances
and adjacent pair adjustments. Its bounded cache stores glyph IDs and
numbers only. No browser font file enters this path.

Verify with `cargo test --test web_text`, the appearance tests in the
app binary, `node qa/browser-fonts.mjs` and the paired
`--appearance-product` journey. The selected stack uses browser CSS
glyphs on the GPUI surface. Canvas does not supply an OpenType glyph
stream, so joins or contextual substitutions across clusters may
differ from a line entirely shaped in HTML. Check the intended fonts
and languages on a device before adopting the PWA.

## Mixed color fonts

The default Cosmic backend marks all glyphs as color emoji if a typeface
contains any COLR table. In the four OpenDyslexic faces most glyphs are
ordinary outlines. Swash returns one byte of mask coverage per pixel for
those glyphs. Passing it to a four-channel atlas produces
`In Queue::write_texture ... overrunning the bounds of the Source buffer`
and an empty chat bubble.

`src/mixed_colors.rs` reads the COLR coverage of uploaded outline faces
once via the existing ttf-parser dependency. The stored bitset has one bit
per glyph and no font bytes. `src/text_system.rs` matches the family and
actual selected style and weight before choosing each glyph's atlas.
Correcting the flag before Canvas fallback preserves color emoji alongside
ordinary letters. Bitmap color fonts retain the upstream route.

`cargo test --release --locked --test web_text` exercises every glyph in
each OpenDyslexic face. `qa/frame-fonts.mjs` checks real prompt foreground,
the terminal color emoji and renderer diagnostics in both browser engines.
Reassess this patch once Cosmic classifies individual glyphs in mixed faces.

## Mathematical symbols

The default web fonts lack some operators, including ≈ before a Model context estimate. `src/canvas_fallback.rs` admits an independent Unicode math symbol to the extended fallback policy after checking emoji presentation. Only a missing glyph reaches the browser. Combining sequences and printable ASCII stay with the original shaping path.

Windows WebKit has no OffscreenCanvas in the test harness. `src/canvas_text.rs` falls back to a detached document canvas for measure and raster operations, using the same font configuration and pixel extraction. The canvas is never added to the page. `tests/web_text.rs` includes the classifier tests in the desktop suite. Run the paired `--contexts --warnings` check for the drawn estimate.

## Preserve replacement text

The hidden textarea mirrors a window around a GPUI selection. The old input listener trimmed a common prefix and suffix from the changed text, then replaced the entire selection with that shortened value. Selecting all of `{"not":"a theme"}` and inserting a theme beginning with `{"name"` lost the three characters `{"n` in Chromium. Diffing individual UTF-16 code units could also split emoji.

* `src/events.rs` delegates the noncomposing edit calculation to `src/ime_edit.rs`, registered in `src/gpui_platform_web.rs`.
* The calculation trims only unchanged context outside the old selection. It honors the browser’s post-edit caret for repeated text and compares complete Unicode scalars, returning a borrowed replacement string with relative UTF-16 counts. The listener still queries the live GPUI selection immediately before applying the change.
* The mirror’s window, deferred synchronization, composition path, input configuration and focus policy are unchanged.

Run `cargo test --release --locked --test web_ime` in `desktop-gpui` for the original case, Unicode edits and selection round trips. Then run `node web/build.mjs` and `node qa/appearance-web.mjs` for real Chromium and WebKit edits on isolated loopback origins. Remove the patch when these regressions pass with the upstream implementation. Reapply the tests to the upstream edit decoder when removing this directory.

## Keep the keyboard mirror current on re-entry and paste

A mobile browser can deliver `beforeinput` for Backspace while its hidden textarea is still empty after focus. In a Chromium tap trace, GPUI had selected 12 bytes and the browser received the selection 9 ms after Backspace. With nothing in the field the browser applies no edit, so the application receives no `input` event. The application must keep the deferred sync to avoid restarting multi-step IME edits.

`src/ime_mirror.rs` detects a scheduled sync with both the baseline and element empty. In this interval, for nonempty GPUI selections only, `src/events.rs` sends a backward or forward deletion through the existing editing shortcut path. Composition retains ownership of its marked text. Separately, consumed paste operations now schedule a mirror sync after editing GPUI because the normal browser edit is cancelled.

Run `node qa/workspace-native.mjs --drawer` after both builds. The 761px scenario enters two lines in landscape, returns to portrait and selects and deletes them in the focused editor. `src/composition/ime.mjs` checks the hidden textarea, exact Unicode copy into an in-memory sink, synthetic paste, draft exchange with a temporary desktop and composition via CDP on Chromium and synthetic DOM events on WebKit. Recheck those journeys and real keyboards before dropping the patch.

## Respect consumed pan releases

An edge gesture that owns a horizontal pan suppresses the matching touch
`pointerup` during capture. GPUI 0.3.0 starts fling inertia *before*
dispatching its scroll-end event. Stopping the event alone let the
hidden fling swallow the next tap on Open conversations. The web adapter
in `src/events.rs` checks cancellation before applying its own DOM default
policy. It releases the touch ID as usual, dispatches Cancelled to the
recognizer and skips keyboard activation for that consumed touch. Ordinary
taps, vertical scrolling, code and grid pans keep GPUI's default path.
See `node qa/workspace-native.mjs --drawer` and remove this patch once the
recognizer supports ownership transfer mid-pan.

## Present the last frame on Windows WebKit

On the WebGL2 backend of the Windows WebKit port, changing from Graphite to Light could leave the canvas visibly dark until the next input. The rendered framebuffer already held white (255) where the screenshot still showed graphite (22). Another empty animation callback or GL flush did not present it.

A second issue persisted with a zero-mask GL clear. Resizing the backing buffer made subsequent frames disappear even with a live context and correct pixels. `node src/scroll/webgl-check.mjs` reproduces this in plain WebGL. A separate GL context per size would discard the wgpu atlas.

Only Windows WebKit with a GL backend uses `src/webgl_presenter.rs`. It detaches wgpu's original GL surface before registering listeners, copies only the canvas attributes to the one visible input target and presents a browser ImageBitmap on that target. Capture starts in the draw callback while the GL framebuffer is valid. A weak callback transfers ownership and drops superseded sizes. If more draws arrived, it requests one presentation of the latest retained scene. On a failed capture it retries once without driving an idle loop. There is no pixel readback, additional DOM canvas or CPU draw path.

Where those APIs are unavailable, Windows WebKit retains the direct GL presentation and coalesces a zero-mask GL clear after the final draw in a burst. Other browsers, physical iOS and WebGPU keep their direct path. The raw window handle always references the render surface.

`node qa/web.mjs` and `node qa/workspace-native.mjs --reading --web-only` must pass live changes in both dimensions, without diagnostic mirroring. Retest against upstream when the standalone WebGL control passes.

`qa/appearance-web.mjs` samples actual PNG pixels from fresh contexts, including the phone viewport on Windows WebKit. Remove this workaround when changing the theme with one tap consistently presents the final image there without further input.

## Resting touch and immediate selection deletion

In `src/events.rs`, predicted pointer positions retain the physical X coordinate. A clamped horizontal comparison consumes less motion than the prediction. At a stationary release GPUI would then subtract that lead a second time, moving away from the edge and capturing the next sidebar swipe. Keep upstream Y prediction and fling. The `--drawer` journey checks both limits with 27px predicted lead and a stationary release.

A selected GPUI draft can also be deleted while the pending textarea mirror still has its previous caret. The browser emits only `beforeinput` for backward deletion at the start or forward deletion at the end, even with a nonempty value. Check the boundary, pending update and actual GPUI selection before dispatching one editor deletion. Keep ordinary edits, marked text and the deferred sync path unchanged. Retest rapid Unicode selection, deletion and paste with `src/composition/ime.mjs`.
