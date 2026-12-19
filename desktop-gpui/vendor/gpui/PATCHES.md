# Local GPUI source

This directory contains the [gpui 0.3.0 package](https://crates.io/crates/gpui/0.3.0) under Apache 2.0.
The original license is in `LICENSE-APACHE`. The registry archive SHA-256 is
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`.
Its VCS record names [zed-industries/gpui at 531fd5df](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui).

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
