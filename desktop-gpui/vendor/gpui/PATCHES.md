# Local GPUI source

This directory contains the [gpui 0.3.0 package](https://crates.io/crates/gpui/0.3.0) under Apache 2.0.
The original license is in `LICENSE-APACHE`. The registry archive SHA-256 is
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`.
Its VCS record names [zed-industries/gpui at 531fd5df](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui).

## Keyboard traversal of tracked controls

In `src/elements/div.rs`, an explicit `tab_index` or `tab_stop` now also
applies to a div with `track_focus`. Upstream applied those settings only
to generated focus handles. A tracked control therefore vanished from
keyboard navigation unless its caller had configured the handle itself.
Override only the element's local clone during layout. A handle keeps its
own defaults when no override is supplied, including programmatic focus
targets such as dialog boundaries. Numeric indices retain GPUI ordering,
including negative indices. Exclude a control with `tab_stop(false)`.

`qa/tab-focus.rs` exercises both directions, per-frame changes and
negative ordering under the GPUI test platform. `qa/native-access.mjs`
checks Windows UI Automation focus on real sidebar tabs and empty panels.

## Stationary pointer over an overlay

Tooltips use the current frame's hitboxes, including clipping, modals and
overlays that pass scrolling through. A still pointer over a control no
longer keeps its tooltip visible above a new dialog. Interactive text and
buttons retain the latest source hitbox across redraws and delayed display.
The window calculates hover after the root and deferred layers are ready.
It repeats the calculation only when the tooltip added hitboxes.

Run `node qa/tooltip.mjs` from `desktop-gpui` to exercise this with GPUI's
test platform. This uses a separate Cargo manifest under `target/` and
leaves test-only dependencies out of the production app. On Windows, also
open Import chats via the send button and leave the pointer stationary.

## Occluded content

`src/elements/div.rs` lets a container with a stable ID opt into AccessKit's
hidden flag via `aria_hidden()`. Without an explicit role the container
takes Group so the flag applies to the subtree. The phone workflow graph
stays mounted under an opaque chat for navigation. Its hidden controls
are excluded from the browser accessibility tree until it is uncovered.

### Native dialogs

`Window::scope_accessibility_to_visible_surface` opts a native window into
the same clip as its visible controls. The default native tree is unchanged.
For this app, Dialog and AlertDialog roles are modal. On the active
AccessKit frame, `src/window/a11y/modal.rs` promotes the last visible dialog
to the root's children, keeps its deferred choices and filters fully clipped
or hidden subtrees. Covered focus, action and default-click targets are
removed with the covered nodes. Empty text runs remain available for cursor
selection. Visible frames with no modal or hidden nodes skip rebuilding
the tree. No work is scheduled when the accessibility adapter is inactive.

Run `cargo test --test native_access` and on Windows also
`node qa/workspace-native.mjs --accessibility`. Retire this opt-in once
upstream handles modal precedence, popovers, clipping and stale actions on
these tests. The browser keeps its independent DOM projection.

## Native disclosures

Windows UI Automation reports ExpandCollapse for a button or combo box
with an expanded state. In AccessKit Windows 0.35.3 these controls omit
Invoke. Their provider sends Expand or Collapse, which GPUI's built-in
Click handling never receives. The unpatched native journey stopped at
“UIA Expand opens the folder picker” even though clicking the button
worked.

While native accessibility is active, `Interactivity` in
`src/elements/div.rs` supplies a missing Expand or Collapse handler for
the current state of an enabled clickable disclosure. It preserves
explicit handlers and reuses keyboard activation on the exact target.
Repeated requests in one frame cannot toggle it twice. The existing
modal projection filters its listeners. Web access continues through
the semantic DOM bridge.

`node qa/tooltip.mjs` covers state transitions, read-only and disabled
nodes, and explicit handlers. `node qa/workspace-native.mjs --accessibility`
uses ExpandCollapsePattern on the folder picker before repeating the
pointer and keyboard path. The native appearance journey checks the
buttons and disclosures of a reply at 300% zoom.

## Disabled controls

The opt-in `aria_disabled(bool)` property on Div preserves the supplied role,
name and state. It marks disabled controls unavailable in AccessKit and omits
their actions. Pointer and key listeners are unchanged, including the
caller's own guard. Run `cargo test --test web_accessibility` from the app.

## Cancelled pointer presses

Div previously cleared its active and pending click states only on
mouse-up. GPUI's application may consume the release in capture. The OS
may also cancel a press without sending that release. Window now keeps
references to the state cells of pressed controls, clears them on an
unheld exit, deactivation or consumed release and drops abandoned drags.
When native capture is lost without any exit, a button-free move first
cancels the outstanding press. This prevents replay at the next release.
No idle traversal or extra listeners on every element are needed.
Exiting with a real button still held preserves the grab. Losing the
window invalidates pending Enter and Space activations without blurring
the previously focused element.

Run `node qa/tooltip.mjs` to exercise the actual GPUI test window. The
pointer checks use the same isolated test-support manifest as the tooltip
checks. They cover cancellation without a click, an up consumed before
repaint, deactivation, a held exit, button-free re-entry and the next click.

## Text button press

`active_text_scale` is a Div opt-in for compact text controls. It reuses the
existing click state and keeps the phase in the element's persistent state.
The window applies the resulting transform to monochrome and subpixel text
sprites at paint time. Layout, shapes, hitboxes and semantic bounds stay
fixed. The default matrix is identity. Reduced motion returns immediately.
Only the initial 120 ms of each press or release asks for another frame.

## Display label tracking

`StyledText::with_tracking` is opt-in for short display labels. Each
new measurement moves the shaped clusters of an unmodified copy by
the requested number of pixels between clusters, reflowing the result
when needed. Every span in a grapheme shares the same translation. Cached
untracked lines, shaping, kerning, source indices and advances inside a
cluster are unchanged. A zero adjustment retains the shared line.
Input fields, truncating labels, chat bodies and code do not opt in.
Run `cargo test --test tracking` from the app.

## Scope

The import preserves `src/`, `build.rs`, `resources/`, `README.md`, `tests/`, `test_fonts/`
and the EXIF test fixture byte-for-byte. The registry's normalized Cargo manifest
omits only the example target declarations here. The remaining examples, docs,
registry metadata and upstream lockfile aren't needed by this application.
Like the published library, its standalone upstream SVG font tests reference
assets outside the package. Run Agent Studio's locked tests from `desktop-gpui`.

To compare with a clean extracted registry package, run
`git diff --no-index <path-to-gpui-0.3.0>/src vendor/gpui/src` from `desktop-gpui`.
The only local source changes should be the patches recorded below.

## Browser accessibility

* `src/window.rs` enables the existing AccessKit callback setup and default
  action handling on WebAssembly. The three unbounded activation, deactivation
  and action channels now use `try_send`. A closed receiver still returns an
  error. Browser builds cannot call the blocking API.
  A browser can also focus a semantic item and send an arrow key in
  the same task. On WebAssembly, keydown consumes any earlier AccessKit
  requests from the same per-window queue before dispatching the key.
  Native platforms retain their original asynchronous dispatch. The
  regression in `qa/accessibility.mjs` checks editing the previous
  search field, synchronous focus and navigation, and returning to it.
  AccessKit click requests use synthetic mouse events for hit testing. Once
  those events complete, restore keyboard modality so the newly focused
  control shows its ring. `qa/artifact-layout.mjs` compares all four painted
  edges on keyboard traversal and verifies a touch has no keyboard ring.
* `src/platform.rs` adds a WebAssembly-only `private_value` flag to the
  text input configuration. Ordinary editors default to false. The GPUI
  Base password and private-field builders opt in, including on reveal.
* `src/element.rs` clips browser accessibility geometry to the active content
  mask and visual viewport. An offscreen control has no available hit target. Partially scrolled
  targets activate at the center of their visible region. Native windows can opt into this clip
  using the method above.

* `src/elements/div.rs` and `src/window.rs` add opt-in
  `ScrollHandle::with_focus_reveal(margin)` for Div containers. Only the
  nearest opted-in handle moves, once per keyboard focus change. Subsequent
  touch or wheel scrolling remains under user control. The regression lives
  in `qa/tab-focus.rs`, using the test platform in `qa/tooltip.mjs`.

The DOM adapter lives separately in `../gpui_platform_web`. A consumer without
an accessibility adapter still receives no accessibility tree.

## External file drops after typing

In `src/window.rs`, file entry, motion and release select pointer modality
before their conversion to synthetic mouse events. Keyboard mode suppresses
hover, including the hit test for drop listeners. A file manager may own
the pointer throughout a drag, leaving no regular mouse motion to clear
that mode. Exit still cancels the drag. Run `node qa/tooltip.mjs` to check
the cancelled and successful sequences after a key press in
`qa/pointer-cancel.rs`.
