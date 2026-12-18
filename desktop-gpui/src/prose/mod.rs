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
        .with_link_label(FontWeight::MEDIUM)
        .with_link_hover(rgb(p.accent_text).into())
        .with_paragraph_gap(rems(size * 12. / 14. / 16.))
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

pub use code::copy_button;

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
    painted(id, text, compact, size, streaming, console, palette().prose)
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
        Console::default(),
        palette().muted,
    )
}

fn painted(
    id: String,
    text: String,
    compact: bool,
    size: f32,
    streaming: bool,
    console: Console,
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
        .link(links::filter)
        .on_link_click(|url, _, _, cx| links::open(url, cx))
        .image_source(|_| ImageSource::from("icons/file-text.svg"))
        .markdown_extensions(
            MarkdownExtensions::default()
                .filter_tree(sanitize::filter)
                .images(false)
                .soft_breaks(true)
                .plugin(links::SiteMark)
                .link_prefix(links::SiteMark::prefix)
                .code_surface(move |block, content, w, cx| {
                    code::surface(&key, &source, &console, block, content, w, cx)
                }),
        );
    div()
        .w_full()
        .min_w_0()
        .text_size(px(size))
        .line_height(px(size * line_spacing()))
        .font_family(chat_font())
        .text_color(rgb(color))
        .child(view)
}
