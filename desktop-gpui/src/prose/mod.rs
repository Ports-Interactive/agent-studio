//! Shared selectable prose for both real Studio clients. Media and artifact
//! spans are separate domain message parts and never enter this renderer.
mod code;
mod console;
mod fence;
mod icons;
mod links;
mod sanitize;
mod syntax;

pub use console::{Console, Shell};
pub use icons::{clear, inspect, install, site_icons};
pub(crate) use syntax::SourceSyntax;
pub use syntax::highlight;

use crate::appearance::*;
use async_channel::Sender;
use gpui_kit::{
    base::{MarkdownExtensions, TextView, TextViewMotion, TextViewStyle},
    *,
};
use std::time::Duration;
use studio_domain::Location;

pub enum Request {
    SiteIcon {
        origin: String,
        reply: Sender<Option<String>>,
    },
    Run {
        chat_id: String,
        environment_id: String,
        connection_id: Option<String>,
        location: Option<Box<Location>>,
        shell: Shell,
        code: String,
        reply: Sender<Result<String, String>>,
    },
}

fn style(size: f32, compact: bool) -> TextViewStyle {
    let p = palette();
    let mut table = StyleRefinement::default()
        .border_color(rgb(p.strong))
        .bg(rgb(p.sheet));
    table.overflow.x = Some(Overflow::Scroll);
    rich(p.accent, compact)
        .with_strong(FontWeight::SEMIBOLD, rgb(p.txt).into())
        .with_link_label(FontWeight::MEDIUM)
        .with_link_hover(rgb(p.accent_text).into())
        .with_paragraph_gap(rems(size * 12. / 14. / 16.))
        .with_block_spacing(px(size * 24. / 14.), px(size * 10. / 14.), zoom_px(14.))
        .with_heading(move |level| {
            let scale = match level {
                1 => 21.,
                2 => 18.,
                3 => 15.5,
                _ => 14.,
            } / 14.;
            StyleRefinement::default()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(size * scale))
                .line_height(px(size * scale * 1.25))
                .text_color(rgb(p.txt))
        })
        .with_list_style(
            StyleRefinement::default()
                .text_color(rgb(p.dim))
                .min_w(chat_px(22.))
                .pr(zoom_px(4.)),
        )
        .with_blockquote_style(
            StyleRefinement::default()
                .border_l(zoom_px(3.))
                .border_color(rgb(p.strong))
                .pl(zoom_px(16.))
                .py(zoom_px(4.))
                .text_color(rgb(p.sub)),
        )
        .with_inline_code_style(
            StyleRefinement::default()
                .text_size(px(size * 0.86))
                .font_family(code_font())
                .font_features(code_features())
                .text_color(rgb(p.txt))
                .bg(rgba(token_rgba("code-inline-bg")))
                .border_1()
                .border_color(rgba(token_rgba("border")))
                .rounded(radius(5.))
                .py(zoom_px(1.))
                .px(zoom_px(5.)),
        )
        .with_code_block(
            StyleRefinement::default()
                .text_size(code_px(12.5))
                .line_height(code_px(12.5 * 1.65))
                .text_color(rgb(token("code-text")))
                .bg(rgb(token("code-bg")))
                .font_family(code_font())
                .font_features(code_features()),
        )
        .with_table(table)
        .with_intrinsic_table_width(chat_px(90.))
        .with_table_cell(
            StyleRefinement::default()
                .text_size(px(size * 13. / 14.))
                .line_height(px(size * 13. / 14. * line_spacing()))
                .px(zoom_px(12.))
                .py(zoom_px(7.)),
        )
        .with_table_head(
            StyleRefinement::default()
                .bg(rgb(p.layer))
                .text_color(rgb(p.txt))
                .font_weight(FontWeight::SEMIBOLD),
        )
}

pub fn markdown(id: String, text: String, compact: bool, size: f32, streaming: bool) -> Div {
    render(id, text, compact, size, streaming, Console::default())
}

pub use code::{copy_button, structured};

/// Resolve only an explicit web page, for example a reported search source.
pub fn web_link(href: &str) -> Option<String> {
    links::web_link(href)
}

pub fn open_web_link(href: &str, cx: &mut App) {
    links::open(href, cx);
}

pub fn render(
    id: String,
    text: String,
    compact: bool,
    size: f32,
    streaming: bool,
    console: Console,
) -> Div {
    painted(
        id,
        text,
        compact,
        size,
        streaming,
        Some(console),
        palette().prose,
    )
}

/// The progress entries in ToolActivity use normal chat size and the
/// secondary text color. The TextView owns its foreground directly.
pub fn progress(
    id: String,
    text: String,
    compact: bool,
    size: f32,
    streaming: bool,
    console: Console,
) -> Div {
    painted(
        id,
        text,
        compact,
        size,
        streaming,
        Some(console),
        palette().sub,
    )
}

/// Render an untrusted transcript with local selection and copy only.
/// No links, site lookups, external pictures or command targets.
pub fn offline(id: String, text: String, compact: bool, size: f32) -> Div {
    painted(id, text, compact, size, false, None, palette().prose)
}

/// Use the device's muted foreground for reasoning. Setting the parent's
/// color alone would leave TextView painting in the answer foreground.
pub fn muted(id: String, text: String, compact: bool, size: f32, streaming: bool) -> Div {
    painted(
        id,
        text,
        compact,
        size,
        streaming,
        Some(Console::default()),
        palette().muted,
    )
}

// Virtual selection asks for unmounted Markdown only when the user copies.
// Use the renderer's parser and HTML filter. No decorations or URL requests.
pub(crate) fn selection_text(source: &str) -> String {
    TextView::plain_markdown(
        source,
        MarkdownExtensions::default()
            .images(false)
            .soft_breaks(true)
            .filter_tree(sanitize::filter),
    )
    .unwrap_or_else(|_| source.to_owned())
}

/// Match AppearanceSample.svelte with the same type metrics, inline code and
/// highlighter as a reply. This text is fixed at build time. The only link is
/// painted as a local fragment and there are no selection or clipboard actions.
pub(crate) fn appearance_sample() -> Div {
    const SOURCE: &str = concat!(
        "**Every row** was drawn again when one changed. `shown` now keeps them, as [the notes](#sample) ask:\n",
        "```ts\n",
        "// Drafts stay out\n",
        "const shown = (row: Row) =>\n",
        "  pick(row, 'sent', 40);\n",
        "```\n",
        "- Scrolling stays smooth\n",
        "- 1,200 rows take 8 ms",
    );
    let size = f32::from(chat_px(14.));
    let color = palette().prose;
    let view = TextView::markdown("appearance-sample-reply", SOURCE)
        .style(style(size, touch_controls()).with_foreground(rgb(color).into()))
        .selectable(false)
        .scrollable(false)
        .shared_code_block_highlighter(syntax::painter())
        .link(|link, _| (link.url.as_ref() == "#sample").then(|| link.clone()))
        .on_link_click(|_, _, _, _| {})
        .markdown_extensions(
            MarkdownExtensions::default()
                .images(false)
                .soft_breaks(true)
                .code_surface(|_, content, w, _| code::appearance_sample(content, w)),
        );
    prose_box(size, color).child(view)
}

fn prose_box(size: f32, color: u32) -> Div {
    div()
        .w_full()
        .min_w_0()
        .text_size(px(size))
        .line_height(px(size * line_spacing()))
        .font_family(chat_font())
        .text_color(rgb(color))
}

fn painted(
    id: String,
    text: String,
    compact: bool,
    size: f32,
    streaming: bool,
    console: Option<Console>,
    color: u32,
) -> Div {
    let key = SharedString::from(id);
    let source = SharedString::from(text);
    let motion = if streaming {
        TextViewMotion::default()
            .with_stream_fade(Duration::from_millis(195))
            .with_stream_fade_stagger(Duration::from_millis(12))
    } else {
        TextViewMotion::default()
    };
    let view = TextView::markdown(key.clone(), source.clone())
        .style(style(size, compact).with_foreground(rgb(color).into()))
        .motion(motion)
        .selectable(true)
        .scrollable(false)
        .shared_code_block_highlighter(syntax::painter())
        .image_source(|_| ImageSource::from("icons/file-text.svg"));
    let extensions = MarkdownExtensions::default()
        .images(false)
        .soft_breaks(true);
    let (view, extensions, console) = if let Some(console) = console {
        (
            view.link(links::filter)
                .on_link_click(|url, _, _, cx| links::open(url, cx)),
            extensions
                .filter_tree(sanitize::filter)
                .plugin(links::SiteMark)
                .link_prefix(links::SiteMark::prefix),
            console,
        )
    } else {
        (
            view.link(|_, _| None).on_link_click(|_, _, _, _| {}),
            extensions.filter_tree(inert_tree),
            Console::default(),
        )
    };
    let view = view.markdown_extensions(extensions.code_surface(move |block, content, w, cx| {
        code::surface(&key, &source, &console, block, content, w, cx)
    }));
    prose_box(size, color).child(view)
}

fn inert_tree(root: &mut base::markdown_ast::Node, source: &str) -> bool {
    use base::markdown_ast::{Node, Text};
    fn visit(node: &mut Node) {
        match node {
            Node::Link(_) | Node::LinkReference(_) => {
                *node = Node::Text(Text {
                    value: node.to_string(),
                    position: node.position().cloned(),
                });
            }
            Node::Html(html) => {
                // The shared sanitizer canonicalizes tag names and escapes
                // all attribute contents, including literal angle brackets.
                static ANCHOR: std::sync::LazyLock<regex::Regex> =
                    std::sync::LazyLock::new(|| regex::Regex::new(r"</?a(?: [^>]*)?>").unwrap());
                html.value = ANCHOR.replace_all(&html.value, "").into_owned();
            }
            _ => {
                if let Some(children) = node.children_mut() {
                    children.retain(|child| !matches!(child, Node::Definition(_)));
                    children.iter_mut().for_each(visit);
                }
            }
        }
    }
    let fresh = sanitize::filter(root, source);
    visit(root);
    fresh
}

#[cfg(test)]
mod spacing_tests {
    use super::style;
    use gpui_kit::px;

    #[test]
    fn headings_follow_the_chat_scale_while_fences_follow_zoom() {
        for (size, before, after) in [(14., 24., 10.), (21., 36., 15.)] {
            let prose = style(size, false);
            assert!(
                prose
                    == prose
                        .clone()
                        .with_block_spacing(px(before), px(after), px(14.))
            );
            // Cached text must notice changes to margins alone.
            assert!(
                prose
                    != prose
                        .clone()
                        .with_block_spacing(px(before), px(after), px(12.))
            );
        }
    }
}

#[cfg(test)]
mod offline_tests {
    use super::{Console, Shell, inert_tree};
    use gpui_kit::base::markdown_ast::Node;

    #[test]
    fn transcript_removes_link_destinations_and_network_sources() {
        fn check(node: &Node) {
            assert!(!matches!(
                node,
                Node::Link(_)
                    | Node::LinkReference(_)
                    | Node::Definition(_)
                    | Node::Image(_)
                    | Node::ImageReference(_)
            ));
            if let Node::Html(part) = node {
                assert!(!part.value.contains("href="));
                assert!(!part.value.contains("src="));
            }
            for part in node.children().into_iter().flatten() {
                check(part);
            }
        }
        let source = r##"[visible](https://example.invalid/link)
![remote](https://example.invalid/img)
[mark][x]

[x]: https://example.invalid

<a href="https://example.invalid">safe label</a>
<img src="https://example.invalid">

~~~bash
echo 'display only'
~~~"##;
        let mut tree = markdown::to_mdast(source, &markdown::ParseOptions::gfm()).unwrap();
        inert_tree(&mut tree, source);
        check(&tree);
        let body = tree.to_string();
        assert!(body.contains("visible") && body.contains("mark") && body.contains("safe label"));
        assert!(body.contains("display only"));
        let shell = Shell::for_label("bash").unwrap();
        assert!(Console::default().target(shell).is_none());
    }
}
