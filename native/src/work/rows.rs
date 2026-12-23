//! The rows of a reply's work (ToolActivity.svelte): Work history's heading and its end, each group of
//! calls and each call while closed, and while the reply runs what each call does.
mod call;
mod group;
mod live;

pub use call::{agents, call_name, card, is_new_file};
pub use group::Group;
pub use live::{OPENS, live, live_name};

use super::{lane::Lane, marks::told, outputs};
use crate::{
    look::{HasLook, Tokens},
    model::{Status, Tool, limits::limit_of},
    motion::{fading, moving},
    ui::{Held, Hinted, TextStyles, Touchable, icon, ringed},
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, FocusHandle, Hsla, IntoElement, ParentElement, Pixels,
    SharedString, Styled, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// The room a row's icon takes, and the text beside it is set in by.
pub fn inset(look: &Tokens) -> Pixels {
    px(8.) + look.control_px(16.)
}

/// A row that opens something (`summary`).
pub struct Opens {
    pub id: ElementId,
    /// What it says, whole, to assistive technology.
    pub says: SharedString,
    pub hint: Option<SharedString>,
    pub open: bool,
    /// Its color at rest and under the pointer.
    pub colors: [Hsla; 2],
    /// It fills the room there is.
    pub wide: bool,
    /// Its place for the keyboard, where whoever keeps it gives it that.
    pub focus: Option<FocusHandle>,
}

type Toggles = Box<dyn Fn(bool, &mut Window, &mut App)>;

/// How a row looks now.
pub struct Lit {
    /// Its text.
    pub color: Hsla,
    /// What the pointer lays under it.
    pub under: Hsla,
    /// How far its arrow has turned.
    pub turned: f32,
}

impl Opens {
    /// Lights up under the pointer and takes the keyboard. `draw` fills it, told how it looks now.
    pub fn row(
        self,
        draw: impl FnOnce(Div, Lit, &mut Window, &mut App) -> Div,
        toggle: Toggles,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let held = Held::new(self.id, self.focus.as_ref(), true, window, cx);
        let (id, open) = (held.id.clone(), self.open);
        let [rest, hovered] = self.colors;
        let (background, color) = match held.hovered() {
            true => (look.hover, hovered),
            false => (gpui_kit::transparent_black(), rest),
        };
        let background = fading(&id, "background", background, window, cx);
        let color = fading(&id, "color", color, window, cx);
        let turned = if open { 0.5 } else { 0. };
        let (over, curve) = (look.duration, look.ease_out);
        let turned = moving(&id, "arrow", turned, over, curve, window, cx);
        let lit = Lit {
            color,
            under: background,
            turned,
        };
        let line = draw(div().w_full(), lit, window, cx);
        let button = base::Button::new(id)
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(self.says)
            .aria_expanded(open)
            .relative()
            .block()
            .max_w_full()
            .min_w(px(0.))
            .rounded(look.radius_md)
            .bg(background)
            .text_color(color)
            .cursor_pointer()
            .when(self.wide, |this| this.w_full())
            .when_some(self.hint, |this, hint| this.hint(hint))
            .on_click(move |_, window, cx| toggle(!open, window, cx))
            .child(line);
        ringed(button, &held, look.radius_md)
            .offset(px(0.))
            .into_any_element()
    }
}

/// What the time beside a call is.
pub const MEASURED: &str = "Elapsed time recorded on the execution computer";

/// The arrow of a row, down while it is closed.
fn arrow(size: f32, turned: f32, color: Hsla) -> impl IntoElement {
    icon("chevron-down", size).color(color).turned(turned)
}

/// Sets a row out by the room before its icon, which its hover color fills.
fn hanging(row: AnyElement) -> AnyElement {
    let line = div().flex().w_full().ml(px(-6.)).child(row);
    line.into_any_element()
}

/// Opens or closes `name` in the lane.
fn toggles(lane: &Rc<Lane>, name: SharedString) -> Toggles {
    let lane = lane.clone();
    Box::new(move |open, _, cx| lane.set_open(&name, open, cx))
}

/// Opens or closes the call `tool` as `name` in the lane. A result that could not be read is asked for
/// anew as the call opens again.
fn toggles_call(lane: &Rc<Lane>, name: SharedString, tool: &Tool) -> Toggles {
    let (lane, tool) = (lane.clone(), tool.id.clone());
    Box::new(move |open, _, cx| {
        outputs::forget_failed(|asked| asked.tool == tool, cx);
        lane.set_open(&name, open, cx);
    })
}

/// `Work history`, which a part of the work that is over stays closed under, and how the reply
/// ended where this is its `last` part.
pub fn history(
    lane: &Rc<Lane>,
    open: bool,
    last: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let ended = lane
        .message(cx)
        .filter(|_| last)
        .and_then(|message| match message.status {
            Status::Cancelled => Some(("Stopped", look.text_muted)),
            _ if limit_of(message).is_some() => Some(("Limit reached", look.warning)),
            Status::Error => Some(("Failed", look.danger)),
            _ => None,
        });
    let row = Opens {
        id: lane.key("history").into(),
        says: "Work history".into(),
        hint: None,
        open,
        colors: [look.text_muted, look.text],
        wide: false,
        focus: Some(lane.focus(cx)),
    };
    let look = look.clone();
    let row = row.row(
        move |line, Lit { color, turned, .. }, _, _| {
            line.flex()
                .items_center()
                .gap(px(7.))
                .pl(px(6.))
                .pr(px(8.))
                .py(px(4.))
                .sized(look.text_sm, &look)
                .weight(500.)
                .whitespace_nowrap()
                .child(arrow(14., turned, color))
                .child("Work history")
                .children(ended.map(|(said, color)| {
                    div()
                        .sized(look.text_xs, &look)
                        .text_color(color)
                        .child(said)
                }))
        },
        toggles(lane, "history".into()),
        window,
        cx,
    );
    hanging(row)
}

/// The end of an open Work history: a line that begins with what closes it.
pub fn history_end(lane: &Rc<Lane>, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let row = Opens {
        id: lane.key("collapse").into(),
        says: "Collapse Work history".into(),
        hint: None,
        open: true,
        colors: [look.text_muted, look.text],
        wide: false,
        focus: None,
    };
    let sizes = look.clone();
    let row = row.row(
        move |line, Lit { color, .. }, _, _| {
            line.flex()
                .items_center()
                .gap(px(7.))
                .pl(px(6.))
                .pr(px(8.))
                .py(px(4.))
                .sized(sizes.text_sm, &sizes)
                .weight(500.)
                .child(icon("chevron-up", 14.).color(color))
                .child("Collapse")
        },
        // The heading takes the keyboard from what is gone.
        Box::new({
            let lane = lane.clone();
            move |_, window, cx| {
                lane.set_open(&"history".into(), false, cx);
                lane.focus(cx).focus(window, cx);
            }
        }),
        window,
        cx,
    );
    div()
        .flex()
        .items_center()
        .w_full()
        .gap(px(8.))
        .child(div().flex().flex_none().ml(px(-6.)).child(row))
        .child(div().flex_1().h(px(1.)).bg(look.border))
        .into_any_element()
}

/// A call of an open group, beside the line that runs from the first of them to the last.
pub fn beside_line(card: AnyElement, first: bool, last: bool, cx: &App) -> AnyElement {
    let look = cx.look();
    div()
        .w_full()
        .pl(px(8.))
        .when(first, |this| this.pt(px(4.)))
        .when(last, |this| this.pb(px(6.)))
        .child(
            div()
                .w_full()
                .min_w(px(0.))
                .border_l_1()
                .border_color(look.border_strong)
                .pl(px(14.))
                .when(!first, |this| this.pt(px(2.)))
                .child(card),
        )
        .into_any_element()
}

/// How many more calls run than a group shows.
pub fn more(count: usize, cx: &App) -> AnyElement {
    let look = cx.look();
    let says = SharedString::from(format!("{count} more running"));
    told(div(), says.clone())
        .py(px(2.))
        .pl(inset(&look))
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(says)
        .into_any_element()
}
