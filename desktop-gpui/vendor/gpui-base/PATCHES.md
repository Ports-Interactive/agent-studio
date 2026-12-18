# GPUI Base text extensions

This is the Apache 2.0 [gpui-base 1.0.0](https://crates.io/crates/gpui-base/1.0.0) Rust package, from [upstream revision 9c586e3](https://github.com/longbridge/gpui-kit/tree/9c586e3a6ee147841a75aed97a33dcc8f47a870f/crates/base). The registry archive checksum is `4c7a05a747520b5773fdb405b8b22aec17148831864905274dae850125d58783`. The import includes the published manifest, library, tests, benches, README and license. Cargo's local metadata and the dependency's standalone lock file are unnecessary. The application's `[patch.crates-io]` selects this copy on both targets.

The upstream `MarkdownPlugin` can substitute one atomic widget for a link. This loses the label's normal wrapping, text formatting and selection. Upstream code actions always occupy the top corner and provide no place below the block for a failed console action. We keep the original parser, selection and text state. The following opt-in hooks default to the upstream behavior.

* `src/text/markdown_ext.rs` adds `MarkdownExtensions::soft_breaks`, `images`, `link_prefix` and `code_surface`. The first three affect the parser's configuration. Changes to the surface renderer alone preserve parsed content.
* `src/text/format/markdown.rs` preserves source line breaks when requested, omits disabled Markdown images before layout and inserts a zero-source-width prefix object before resolved links. The host supplies the link policy and a registered inline renderer. Turn off raw HTML separately for untrusted input.
* `src/text/node.rs` passes the existing selectable and highlighted code body into the optional host renderer. Its controls and messages live inside the original per-block ID scope. This leaves copy, busy state, horizontal scroll and failure messages under application control.

To review local changes, compare these files against the above package. Revert the patch once upstream provides equivalent behavior and the Studio prose tests pass against it. The two targets must both compile, render multi-line and reference links, keep the label selectable, skip image requests and preserve the expected code actions and their keyboard behavior.
