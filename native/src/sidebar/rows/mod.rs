//! The rows of the lists: a chat with everything it tells (`conversationRow` in
//! src/routes/+page.svelte), what lies under one (`subchatRows`), a draft, and a workflow.
mod chat;
mod flows;
mod under;

pub(super) use chat::chat;
pub(super) use flows::{draft, workflow};
pub(super) use under::{agent, started_chat, waiting_run, worker};

use super::{
    flights::Shared,
    list::{List, Shown},
    marks::Uses,
    menus::Of,
    signs,
};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::{HasModel, Message, Row, limits},
    motion::{EASE, fading, moving},
    ui::{
        Held, Hinted, ModelMark, TextStyles, Touchable, account_color, asks_menu, chat_uses, cut,
        faded, icon, limit_mark, part, pointed, ringed, scaled, shows_focus, spinner, touch,
    },
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, FocusHandle, Hsla, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement, Pixels, Role, SharedString, Stateful, Styled,
    Window, div, prelude::*, px,
};
use std::rc::Rc;

/// What every line is drawn with.
pub struct Drawing<'a> {
    pub list: &'a Entity<List>,
    pub shown: &'a Rc<Shown>,
    pub stage: &'a Shared,
}

/// How a row stands among the others.
#[derive(Clone, Copy, Default)]
pub(super) struct Stands {
    pub current: bool,
    /// Quieter than its neighbours until the pointer is on it.
    pub quiet: bool,
    /// It lies under another.
    pub under: bool,
}

/// What a row says of itself.
#[derive(Default)]
pub(super) struct Says {
    /// On hover.
    pub hint: String,
    /// To assistive technology, instead of its title.
    pub name: Option<String>,
    pub about: Option<String>,
}

/// A row to press: its surface, its bar while it is the open one, and room for its title from
/// `left` to `right` of its edges.
pub(super) fn surface(
    held: &Held,
    stands: Stands,
    says: Says,
    (left, right): (Pixels, Pixels),
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let look = cx.look();
    let hovered = held.hovered();
    let clear = look.hover.opacity(0.);
    let ground = match (stands.current, hovered) {
        (true, _) => look.selected,
        (_, true) => look.hover,
        _ => clear,
    };
    let ink = match (stands.current || hovered, stands.quiet) {
        (true, _) => look.text,
        (_, true) => look.text_muted,
        _ => look.text_secondary,
    };
    let ground = fading(&held.id, "background", ground, window, cx);
    let ink = fading(&held.id, "color", ink, window, cx);
    let (size, bar) = if stands.under {
        (look.text_sm, 14.)
    } else {
        (look.text_base, 16.)
    };
    div()
        .id(held.id.clone())
        .touches(&held.touch)
        .track_focus(&held.focus.clone().tab_stop(true))
        .role(Role::Button)
        .when_some(says.name, |row, name| row.aria_label(name))
        .when_some(says.about, |row, about| row.aria_description(about))
        .when(stands.current, |row| row.aria_selected(true))
        .hint(says.hint)
        .relative()
        .size_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(left)
        .pr(right)
        .rounded(look.radius_sm)
        .bg(ground)
        .text_color(ink)
        .sized(size, &look)
        .weight(if stands.current { 500. } else { 400. })
        .cursor_pointer()
        .when(stands.current, |row| {
            row.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(gpui_kit::relative(0.5))
                    .mt(px(-bar / 2.))
                    .w(px(3.))
                    .h(px(bar))
                    .rounded_full()
                    .bg(look.accent_strong),
            )
        })
}

/// A row's title, cut short where it has no room.
pub(super) fn title(text: SharedString) -> Div {
    div().flex_1().min_w(px(0.)).child(cut(text))
}

/// A small button at the end of a row, over it: it shows while the row is pointed at or has the
/// keyboard.
pub(super) struct Tail {
    pub id: ElementId,
    pub icon: &'static str,
    pub icon_size: f32,
    /// A share of a whole turn it is turned by.
    pub turned: f32,
    pub name: String,
    pub hint: String,
    pub right: Pixels,
    pub shows: bool,
    /// What is under it is open: said to assistive technology.
    pub expanded: Option<bool>,
}

impl Tail {
    /// Whether the pointer or the keyboard is on the button `id`.
    pub fn touched(id: &ElementId, window: &mut Window, cx: &mut App) -> (bool, bool) {
        let hovered = touch(id, window, cx).read(cx).hovered;
        let focus = window.use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle());
        let focus = focus.read(cx).clone();
        (hovered, shows_focus(&focus, window))
    }

    pub fn draw(
        self,
        act: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let held = Held::new(self.id, None, true, window, cx);
        let lit = held.hovered();
        let clear = look.active.opacity(0.);
        let ground = if lit { look.active } else { clear };
        let ink = if lit { look.text } else { look.text_faint };
        let ground = fading(&held.id, "background", ground, window, cx);
        let ink = fading(&held.id, "color", ink, window, cx);
        let shows = if self.shows { 1. } else { 0. };
        let shows = moving(
            &held.id,
            "shows",
            shows,
            look.duration_fast,
            EASE,
            window,
            cx,
        );
        let turned = moving(
            &held.id,
            "turned",
            self.turned,
            look.duration,
            look.ease_out,
            window,
            cx,
        );
        let side = look.control_px(24.);
        let button = div()
            .id(held.id.clone())
            // The wheel over it turns the list all the same.
            .block_mouse_except_scroll()
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(true))
            .role(Role::Button)
            .aria_label(self.name)
            .when_some(self.expanded, |button, open| button.aria_expanded(open))
            .hint(self.hint)
            .flex()
            .items_center()
            .justify_center()
            .size(side)
            .rounded(look.radius_sm)
            .bg(ground)
            .cursor_pointer()
            // What holds it opens the chat.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                act(window, cx);
            })
            .child(icon(self.icon, self.icon_size).color(ink).turned(turned));
        let scale = if held.pressed() { 0.93 } else { 1. };
        let id = held.id.clone();
        let button = ringed(button, &held, look.radius_sm);
        let button = scaled(&id, scale, button, window, cx);
        div()
            .absolute()
            .right(self.right)
            .top(gpui_kit::relative(0.5))
            .mt(-side / 2.)
            .child(faded(button, shows))
            .into_any_element()
    }
}

/// The time a reply has run, or a spinner where its start cannot be read.
fn running_time(began: Option<format::Millis>, idle: bool, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let Some(began) = began else {
        return spinner(14., look.accent_strong, cx);
    };
    let passed = format::elapsed((cx.clock() - began).max(0));
    let ink = if idle {
        look.text_muted
    } else {
        look.accent_text
    };
    div()
        .flex_none()
        .sized(look.text_xs, &look)
        .weight(500.)
        .text_color(ink)
        .font_features(look.interface.with(&[("tnum", 1)]))
        .child(passed)
        .into_any_element()
}

/// The green dot of a chat that has something its reader has not seen.
fn unread_dot(look: &Tokens) -> impl IntoElement + use<> {
    let ring = gpui_kit::BoxShadow {
        color: look.success_soft,
        offset: gpui_kit::point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(3.),
        inset: false,
    };
    div()
        .flex_none()
        .size(px(8.))
        .mx(px(3.))
        .rounded_full()
        .bg(look.success)
        .shadow(vec![ring])
}

/// What a chat uses, as its row marks it.
pub struct Used {
    pub mark: ModelMark,
    /// The color of its account, and its model and account in words.
    pub account: Option<Hsla>,
    pub label: String,
}

/// What the chat `row` uses, whose messages `voice` holds.
pub fn used(row: &Row, voice: &Row, cx: &App) -> Used {
    let uses = Uses::of(&row.settings, voice);
    of_account(&uses.model, uses.provider, uses.connection.as_deref(), cx)
}

fn of_account(
    model: &str,
    provider: crate::model::Provider,
    connection: Option<&str>,
    cx: &App,
) -> Used {
    let settings = cx.model().workspace.read(cx).settings();
    let connection = connection.and_then(|id| settings.fleet.connection(id));
    let account = connection.map(|connection| &connection.account_id);
    let name = account.and_then(|id| Some(&settings.fleet.account(id)?.name));
    let parts = [Some(model), name.map(|name| name.as_ref())];
    let parts: Vec<&str> = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    let look = cx.look();
    Used {
        mark: ModelMark::of(provider, model),
        account: account.map(|id| account_color(settings.account_color(id), &look)),
        label: parts.join(" · "),
    }
}

/// The mark at the start of a row, centred under its folder's icon.
fn uses_mark(id: &ElementId, used: &Used, under: bool, cx: &App) -> impl IntoElement + use<> {
    let look = cx.look();
    let side = if under { look.control_px(16.) } else { px(18.) };
    let left = if under {
        px(15.) + look.control_px(14.)
    } else {
        px(8.) + look.control_px(7.) - side / 2.
    };
    div()
        .id(part(id, "uses"))
        .hint(used.label.clone())
        .absolute()
        .left(left)
        .top(gpui_kit::relative(0.5))
        .mt(-side / 2.)
        .child(chat_uses(&used.mark, used.account, side, cx))
}

/// How much of the wait for a usage limit is left.
fn limited_mark(chat: &Row, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let reply = chat.last();
    let wait = reply.and_then(|reply| limits::wait(reply, chat.settings.provider));
    let left = wait.map_or(100, |wait| {
        let still = cx.model().clock.read(cx).now();
        // The clock ticks for it only while the wait goes on.
        let now = if wait.until > still {
            cx.clock()
        } else {
            still
        };
        wait.left(now)
    });
    limit_mark(left, 14., look.warning, cx).into_any_element()
}

/// The question mark of a chat that waits for its user's answer.
fn question(id: &ElementId, cx: &App) -> AnyElement {
    signs::question(id.clone(), cx.look().warning).into_any_element()
}

fn began(reply: &Message) -> Option<format::Millis> {
    format::parse(&reply.created_at)
}

/// The chevron that folds away what lies under a row.
fn fold_button(
    id: ElementId,
    key: String,
    owner: &str,
    folded: bool,
    shows: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let tail = Tail {
        id,
        icon: "chevron-right",
        icon_size: 12.,
        turned: if folded { 0. } else { 0.25 },
        name: format!("{owner}: sub-chats"),
        hint: "Sub-chats".into(),
        right: px(3.),
        shows,
        expanded: Some(!folded),
    };
    let key = SharedString::from(key);
    tail.draw(
        move |_, cx| {
            let lists = crate::sidebar::state::lists(cx);
            lists.update(cx, |lists, cx| lists.fold_under(&key, !folded, cx));
        },
        window,
        cx,
    )
}

/// What a press, the menu's button or key, and Alt with the arrows do on a row that can be moved.
fn presses(face: Stateful<Div>, focus: &FocusHandle, what: Of, of: &Drawing) -> Stateful<Div> {
    let (list, menu, focus) = (of.list.clone(), what.clone(), focus.clone());
    let right = move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
        list.update(cx, |list, cx| {
            list.open_menu(
                menu.clone(),
                Some(pointed(event.position)),
                &focus,
                window,
                cx,
            );
        });
        cx.stop_propagation();
    };
    let moved = match &what {
        Of::Chat(id) => Some((super::lines::chat_key(id), id.clone())),
        _ => None,
    };
    let face = face.on_mouse_down(MouseButton::Right, right);
    let list = of.list.clone();
    let key_list = of.list.clone();
    let key_of = moved.clone();
    face.on_key_down(move |event: &KeyDownEvent, window, cx| {
        if asks_menu(event) {
            let what = what.clone();
            key_list.update(cx, |list, cx| {
                let focus = window.focused(cx);
                if let Some(focus) = focus {
                    list.open_menu(what, None, &focus, window, cx);
                }
            });
            cx.stop_propagation();
        } else if let Some((key, _)) = &key_of {
            let moved = key_list.update(cx, |list, cx| list.key_moves(key, event, cx));
            if moved {
                cx.stop_propagation();
            }
        }
    })
    .when_some(moved, |face, (key, id)| {
        face.on_mouse_down(MouseButton::Left, move |event, _, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| workspace.expects(&id, cx));
            list.update(cx, |list, _| list.press(&key, event));
        })
    })
}
