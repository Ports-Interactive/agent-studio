use agent_studio_native::{
    look::{HasLook, parsed},
    ui::TextStyles,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

const PAIRS: [[&str; 2]; 16] = [
    ["#ffffff", "#000000"],
    ["#ececee", "#111113"],
    ["#b4b4bb", "#111113"],
    ["#8b8b94", "#111113"],
    ["#65656e", "#111113"],
    ["#000000", "#ffffff"],
    ["#18181b", "#ffffff"],
    ["#6b6b76", "#ffffff"],
    ["#9d9da7", "#ffffff"],
    ["#c4eb8b", "#111113"],
    ["#ff0000", "#ffffff"],
    ["#0000ff", "#ffffff"],
    ["#ff00ff", "#000000"],
    ["#ff8000", "#000000"],
    ["#404040", "#ffffff"],
    ["#c0c0c0", "#000000"],
];

pub fn draw(_: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let mut rows = div();
    for (row, [ink, paper]) in PAIRS.into_iter().enumerate() {
        rows = rows.child(
            div()
                .absolute()
                .left_0()
                .top(px(row as f32 * 24.))
                .w(px(640.))
                .h(px(24.))
                .pl(px(8.))
                .bg(parsed(paper, look.bg))
                .text_color(parsed(ink, look.text))
                .interface_ink(ink, &look)
                .child("Hamburgefonstiv 0123456789 quick brown foxes jumped, WAVY & edgy glyphs"),
        );
    }
    rows.into_any_element()
}

trait Ink: Styled + Sized {
    fn interface_ink(self, ink: &str, look: &agent_studio_native::look::Tokens) -> Self {
        self.text_size(px(14.))
            .line_height(px(24.))
            .whitespace_nowrap()
            .weight(400.)
            .text_color(parsed(ink, look.text))
    }
}

impl<E: Styled + Sized> Ink for E {}
