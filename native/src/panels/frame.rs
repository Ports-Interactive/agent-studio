//! How a viewer stands: docked as a card beside its chat, in a drawer over it, or large over the
//! window, under a header that says what it shows and what can be done with it.
use super::{SidePanels, sides::Mode};
use crate::{
    look::HasLook,
    motion::entering,
    ui::{Button, TextStyles, aloud, faded, icon, measured},
};
use gpui_kit::{
    AnyElement, App, Corners, Div, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, Role, SharedString, StatefulInteractiveElement, Styled,
    Window, div, px,
};

/// The room a viewer has within its border, and how round that is where its content ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub mode: Mode,
    pub docked: bool,
    pub width: Pixels,
    pub radius: Pixels,
}

/// How wide a border of a pixel is: as many whole ones of the display's as fit in it, one at least.
pub fn border(window: &Window) -> Pixels {
    let scale = window.scale_factor();
    px(scale.floor().max(1.) / scale)
}

impl Room {
    /// The corners of what ends the viewer, unless something stands `below` it.
    pub fn ends(&self, below: bool) -> Corners<Pixels> {
        let radius = if below { px(0.) } else { self.radius };
        Corners {
            top_left: px(0.),
            top_right: px(0.),
            bottom_right: radius,
            bottom_left: radius,
        }
    }
}

/// A viewer's title under what kind of thing it is, and its buttons.
pub fn header(
    kind: impl IntoElement,
    title: &SharedString,
    actions: impl IntoIterator<Item = Button>,
    cx: &App,
) -> Div {
    let look = cx.look();
    let actions: Vec<_> = actions.into_iter().collect();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .pt(px(14.))
        .pr(px(14.))
        .pb(px(12.))
        .pl(px(20.))
        .child(
            div().min_w(px(0.)).child(kind).child(
                div()
                    .mt(px(2.))
                    .text_size(look.text_lg)
                    .leading(look.leading_tight)
                    .weight(600.)
                    .letter_spacing(look.tracking_tight, &look)
                    .child(aloud(title.clone())),
            ),
        )
        .child(div().flex().flex_none().gap(px(2.)).children(actions))
}

/// Shows the artifact the other way.
pub fn turn(viewer: &str, chat: &SharedString, mode: Mode) -> Button {
    let (mark, name, other) = match mode {
        Mode::Panel => ("maximize-2", "Open in modal", Mode::Large),
        Mode::Large => ("panel-right-open", "Open in side panel", Mode::Panel),
    };
    let chat = chat.clone();
    let id = SharedString::from(format!("{viewer}/turn"));
    Button::icon(id, icon(mark, 17.), name).on_click(move |_, _, cx| {
        SidePanels::of(cx).update(cx, |sides, cx| sides.show_as(&chat, other, cx));
    })
}

/// Which viewer stands somewhere: one of its kind after another takes the place of the last.
pub struct Named {
    pub id: &'static str,
    /// What it shows, in which chat.
    pub key: SharedString,
    pub title: SharedString,
}

/// A viewer as a card beside its chat. Escape closes it while the keyboard is in it.
pub fn docked(
    Named { id, key, title }: Named,
    focus: &FocusHandle,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    content: AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let shown = entering(&ElementId::Name(key), look.duration, window, cx);
    let panel = div()
        .id(id)
        .role(Role::Dialog)
        .aria_label(title)
        .track_focus(focus)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                on_close(window, cx);
                cx.stop_propagation();
            }
        })
        .size_full()
        .flex()
        .flex_col()
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_xl)
        .bg(look.bg)
        .shadow(look.shadow_md.clone())
        .overflow_hidden()
        .interface_text(&look)
        .child(content);
    faded(measured(id, panel), shown).into_any_element()
}
