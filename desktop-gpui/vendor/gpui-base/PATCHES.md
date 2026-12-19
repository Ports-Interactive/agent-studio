# GPUI Base text extensions

This is the Apache 2.0 [gpui-base 1.0.0](https://crates.io/crates/gpui-base/1.0.0) Rust package, from [upstream revision 9c586e3](https://github.com/longbridge/gpui-kit/tree/9c586e3a6ee147841a75aed97a33dcc8f47a870f/crates/base). The registry archive checksum is `4c7a05a747520b5773fdb405b8b22aec17148831864905274dae850125d58783`. The import includes the published manifest, library, tests, benches, README and license. Cargo's local metadata and the dependency's standalone lock file are unnecessary. The application's `[patch.crates-io]` selects this copy on both targets.

The upstream `MarkdownPlugin` can substitute one atomic widget for a link. This loses the label's normal wrapping, text formatting and selection. Upstream code actions always occupy the top corner and provide no place below the block for a failed console action. We keep the original parser, selection and text state. The following opt-in hooks default to the upstream behavior.

* `src/text/style.rs` and `src/text/node.rs` expose `with_strong` for the weight and color of strong text. Progress and normal paragraphs have distinct foregrounds but share their strong emphasis. Render caches include both values, inverted surfaces take the container color and views that omit the option keep the original bold treatment.
* `src/text/markdown_ext.rs` adds `MarkdownExtensions::soft_breaks`, `images`, `filter_tree`, `link_prefix` and `code_surface`. The first four affect the parser's configuration. Changes to the surface renderer alone preserve parsed content.
* `src/text/format/markdown.rs` applies the host's optional tree filter before resolving links, preserves source line breaks when requested, omits disabled Markdown images before layout and inserts a zero-source-width prefix object before resolved links. The host supplies the filter, link policy and a registered inline renderer. Studio filters raw tags at the AST boundary because disabling HTML parsing alone would let GFM auto-link an untrusted image's source attribute.
* `src/text/document.rs` lets a filter request surrounding blocks on subsequent appends. Studio does so for a trailing HTML block, an unclosed hidden scope or cross-block link definitions. Other messages retain incremental parsing. `src/text/format/html.rs` and test literals default this field to false.
* `src/text/node.rs` passes the existing selectable and highlighted code body into the optional host renderer. Its controls and messages live inside the original per-block ID scope. This leaves copy, busy state, horizontal scroll and failure messages under application control.

* `src/text/style.rs`, `node.rs` and `inline.rs` add `with_link_label` (a minimum weight with underline on hover) and `with_intrinsic_table_width` (measured content with a minimum column width). Callers that omit these methods retain the upstream link and table defaults.

## Visible browser text and private fields

On WebAssembly the browser accessibility adapter receives the painted rows of
`SelectableText` and `TextView`. The `text/visible_text.rs` helper samples
GPUI's existing shaped glyphs and wrap boundaries. It intersects each row
with the visible viewport, scroll masks and any line-limit clip before
creating labels for the current frame. Native rich-text clients retain the
existing AccessKit text runs and selection model.

The browser's active IME receiver is the sole editable. The copy of the
editor in the semantic tree has no value or text runs. On the web a
password stays redacted in the IME even during a visual reveal. The
`private_value()` builder in `input/base/state.rs` also protects a displayed
read-only workspace key. Ordinary inputs keep their existing selection,
composition, paste and copy behavior. Run the app's `qa/accessibility.mjs`
and paired `--drawer`, `--administration` and `--reading` journeys.

## Transcript spacing

`src/text/{style,document,node}.rs` add opt-in `TextViewStyle::with_block_spacing`. Heading margins and the space on each side of a code block accept logical pixels. The prior block's trailing gap counts toward the next leading gap. The outer edges remain flush and rules count the preceding block's configured space. A new style defaults to the original heading and paragraph calculations. Explicit spacing participates in equality so cached text remeasures.

Studio sets these values in `src/prose/mod.rs` using the 1.x chat scale and zoom. `node qa/typography.mjs` records the same Opus turn before and after migration at three widths in Chromium and WebKit. The paired `--prose` and `--reading` journeys cover code actions, selection and reading position.

## Cancelled scrollbar grabs

On the gpui-pre target, `src/scrollbar.rs` captures the pointer while
a thumb is held. An exit with no held button ends the drag once at its
last position, including when the window deactivates. A normal release
runs in capture so a control underneath it cannot swallow the release.
This keeps a later, unrelated drag from moving the original document.
`node qa/tooltip.mjs` from `desktop-gpui` runs the isolated GPUI and
GPUI Base dispatch regressions.

## Virtual rows

The window selection logic retires an endpoint when its renderer is unmounted. This drops a range dragged or extended past the edge of a virtual chat. A single Markdown view already supports virtual blocks. A GPUI list of separate text and Markdown views additionally needs ordering between rows and access to text for skipped rows.

* `src/text_selection/virtual_rows.rs`, `src/text_selection.rs` and the re-export in `src/lib.rs` introduce an opt-in `VirtualListSelection`. Each list owns a handle. `row` associates painted participants with a stable message key and logical index. The original hit testing, containment, text projection and gestures still apply. Only the endpoints' rows retain their participants beyond a frame. Detached rows lose hit testing and touch handles. A remounted endpoint resumes by key and slot. The comparison uses both logical identity and coordinates because two pages can occupy the same pixels.
* `src/text/selection_adapter.rs` supplies a weak Markdown renderer reference. A pinned endpoint can serialize after scrolling out of view. The list's `read_rows` callback fills skipped complete rows only on Copy, after Studio validates the chat and both bordering message keys. `src/text/text_view.rs` adds `plain_markdown`, using the same filtered document parser without allocating a UI entity. `visible_runs` exposes geometry alone to Studio's opt-in QA probe. Ordinary input controls have no document and keep the upstream behavior.
* The artifact Source tab uses `read_slice` for an immutable virtual list with one selectable run per row. Copy projects exactly two endpoints through the retained row layouts, then slices the originating revision. This preserves tabs, blank lines, whitespace-only selections and CRLF in code. The root Copy action keeps this literal text untouched. Rich text and chats continue to use `read_rows` and trim outside whitespace as before. Run `node qa/workspace-native.mjs --published-pages` for the paired source journey.
* The Studio regression journey is `node qa/workspace-native.mjs --reading`. It uses only fixture profiles. Browser assertions inspect a synthetic clipboard sink. The hidden desktop driver never reads or writes the operating system clipboard.

To review local changes, compare these files against the above package. Revert the patch once upstream provides equivalent behavior and the Studio prose tests pass against it. The two targets must both compile, render multi-line and reference links, keep the label selectable, skip image requests and preserve the expected code actions and their keyboard behavior.
