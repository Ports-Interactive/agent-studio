//! The top of a workflow's page (`.workflow-toolbar`): what it shows and how that stands, and what can
//! be done with it, whose names go where there is no room for them.
use super::Lies;
use crate::{
    composer,
    look::{HasLook, Tokens},
    ui::{Button, Hinted, Kind, TextStyles, icon, spoken, spoken_heading},
    workflows::going,
};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, Pixels, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, div, px,
};

/// How wide a page's content is, in the interface text's own size, below which its buttons show their
/// icons alone.
const NAMED: f32 = 520.8;
/// A page narrower than this has no room for its details beside the graph.
const NARROW: f32 = 820.;
/// How much of the room beside the buttons the name keeps before they go below it.
const HEADING: f32 = 150.;

/// How much room a page has.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    /// How wide the page's content is.
    pub width: Pixels,
    /// Its buttons have their names.
    pub named: bool,
    /// What lies at the graph's right lies over it.
    pub narrow: bool,
}

/// The room at the sides of a page's content, less at its left beside an open chat.
pub fn sides(open: bool) -> (Pixels, Pixels) {
    (px(if open { 0. } else { 20. }), px(20.))
}

impl Room {
    /// The room of a page `width` wide, beside an open chat or not.
    pub fn of(width: Pixels, open: bool, look: &Tokens) -> Self {
        let (left, right) = sides(open);
        let content = (width - left - right).max(px(0.));
        Self {
            width: content,
            named: content > look.text_px(NAMED),
            narrow: width < look.text_px(NARROW),
        }
    }
}

/// The page's own box (`.workflow-page`), called `name`.
pub fn page(name: impl Into<SharedString>, open: bool) -> Stateful<Div> {
    let (left, right) = sides(open);
    div()
        .id("workflow-page")
        .role(Role::Region)
        .aria_label(name)
        .flex()
        .flex_col()
        .size_full()
        .min_w(px(0.))
        .pt(px(12.))
        .pb(px(16.))
        .pl(left)
        .pr(right)
        .gap(px(10.))
}

/// `mark` and `title` over `line`, and `tools` at the other end.
pub fn header(
    mark: impl IntoElement,
    title: impl IntoElement,
    line: Option<AnyElement>,
    tools: Vec<AnyElement>,
    look: &Tokens,
) -> Div {
    let heading = div()
        .flex()
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(look.text_px(HEADING))
        .items_center()
        .gap(px(10.))
        .min_w(px(0.))
        .child(mark)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .child(title)
                .children(line),
        );
    let tools = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .ml_auto()
        .children(tools);
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .min_w(px(0.))
        .child(heading)
        .child(tools)
}

/// What the page is of, in the accent.
pub fn mark(glyph: &'static str, look: &Tokens) -> AnyElement {
    icon(glyph, 17.)
        .color(look.accent_strong)
        .into_any_element()
}

/// A page's name (`h1`).
pub fn title(name: impl Into<SharedString>, look: &Tokens) -> Stateful<Div> {
    let name = name.into();
    spoken_heading(name.clone())
        .lined(look.text_lg, look.leading_tight, look)
        .weight(600.)
        .letter_spacing(look.tracking_tight, look)
        .text_color(look.text)
        .one_line()
        .child(name)
}

/// The line under a page's name, which says `words` however they are drawn in it.
pub fn line(words: impl Into<SharedString>, look: &Tokens) -> Stateful<Div> {
    spoken("workflow-line", words)
        .flex()
        .items_center()
        .min_w(px(0.))
        .overflow_hidden()
        .whitespace_nowrap()
        .lined(look.text_sm, look.leading_normal, look)
        .text_color(look.text_muted)
}

/// A button of the page's top, which shows its name where there is room for it.
pub fn tool(
    id: &'static str,
    name: &'static str,
    glyph: &'static str,
    kind: Kind,
    room: &Room,
) -> Button {
    match room.named {
        true => Button::new(id, name).leading(icon(glyph, 15.)),
        false => Button::icon(id, icon(glyph, 15.), name),
    }
    .kind(kind)
}

/// The button that opens and closes the chat of the workflow `id` beside its graph or, on a page of its
/// own, goes to it. None for one that has no chat to show.
pub fn chat_tool(id: &SharedString, lies: Lies, room: &Room) -> Option<AnyElement> {
    let shown = lies.chat?;
    let id = id.clone();
    let button = tool("chat", "Chat", "message-square", Kind::Secondary, room)
        .pressed(shown)
        .accent()
        .on_click(move |_, _, cx| {
            if !lies.beside {
                return going::open(&id, cx);
            }
            if going::toggle_chat(&id, cx) {
                composer::focus(cx);
            }
        });
    Some(button.into_any_element())
}

/// How many things wait for the user (`.waiting-count`).
pub fn count(waiting: u64, cx: &App) -> impl IntoElement {
    let look = cx.look();
    div()
        .id("waiting-count")
        .hint("Waiting for you")
        .flex_none()
        .min_w(look.text_px(18.))
        .px(px(5.))
        .rounded_full()
        .bg(look.warning_soft)
        .text_color(look.warning)
        .text_size(look.text_2xs)
        .weight(600.)
        .line_height(look.text_px(18.))
        .text_center()
        .child(waiting.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn a_page_gives_up_names_and_then_room_beside_its_graph(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::look::init(&Default::default(), None, cx);
            let look = cx.look();
            let wide = Room::of(px(1200.), false, &look);
            assert!(wide.named && !wide.narrow);
            assert_eq!(wide.width, px(1160.));
            // Beside an open chat it begins where the gap ends.
            assert_eq!(Room::of(px(700.), true, &look).width, px(680.));
            let room = Room::of(px(700.), true, &look);
            assert!(room.named && room.narrow);
            assert!(!Room::of(px(540.), true, &look).named);
        });
    }
}
