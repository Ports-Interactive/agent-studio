//! The headings of the lists: the names above cards, runs and pinned chats, a computer's, a
//! session's and a folder's, which fold theirs away and start a chat there, and the cards of chats
//! that wait atop Active.
use super::{
    actions,
    groups::{Folder, Kind, Section},
    lines::{Empty, Title},
    rows::{Drawing, title},
    state::{is_open, lists},
};
use crate::{
    look::HasLook,
    model::HasModel,
    motion::{EASE, fading, moving},
    ui::{
        Held, Hinted, TextStyles, Touchable, faded, folder_icon, icon, measured, part, ringed,
        scaled, shows_focus, touch,
    },
};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, Hsla, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Role, SharedString, Styled, Window, div, linear_color_stop, linear_gradient,
    prelude::*, px,
};
use std::rc::Rc;

/// A name above what follows it.
pub(super) fn heading(name: Title, cx: &App) -> AnyElement {
    let look = cx.look();
    let (glyph, text) = match name {
        Title::Snoozed => ("alarm-clock", "Snoozed"),
        Title::Reset => ("timer-reset", "Limit reset"),
        Title::Workflows => ("workflow", "Workflows"),
        Title::Pinned => ("pin", "Pinned"),
    };
    div()
        .id(text)
        .role(Role::Heading)
        .aria_label(text)
        .size_full()
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(8.))
        .text_color(look.text_faint)
        .sized(look.text_xs, &look)
        .weight(500.)
        .child(icon(glyph, 13.).color(look.text_faint))
        .child(text)
        .into_any_element()
}

/// What an empty list shows: a quiet icon above one short line (`SidebarEmpty.svelte`).
pub(super) fn empty(what: Empty, cx: &App) -> AnyElement {
    let look = cx.look();
    let (glyph, text) = match what {
        Empty::Unmatched => ("search-x", "No matches"),
        Empty::Active => ("message-square", "No active conversations"),
        Empty::History => ("rotate-ccw-clock", "No conversations in History"),
        Empty::Workflows => ("workflow", "No workflows"),
    };
    let tile = div()
        .flex()
        .items_center()
        .justify_center()
        .size(look.control_px(36.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_1)
        .child(icon(glyph, 17.).color(look.text_muted));
    let said = div()
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .weight(500.)
        .text_color(look.text_secondary)
        .child(text);
    let whole = div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .pt(px(32.))
        .pb(px(16.))
        .px(px(12.))
        .child(tile)
        .child(said);
    measured("empty", whole).into_any_element()
}

/// Starts a chat where a heading stands.
type Start = Rc<dyn Fn(&mut App)>;

/// A group's heading: what it holds folds away under it, and its button starts a chat there.
struct Group {
    held: Held,
    name: SharedString,
    hint: SharedString,
    folded: bool,
    /// The key its folding goes by.
    key: SharedString,
    /// What the button at its end says, and does unless it is none.
    plus: Option<(String, String)>,
    usable: bool,
    start: Option<Start>,
    folder: bool,
    /// It can be moved within its list, by its line's key.
    moves: Option<SharedString>,
}

/// The chevron of a heading, shown while the heading is pointed at, has the keyboard, or hides its
/// chats.
fn chevron(
    id: &ElementId,
    shows: bool,
    folded: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let id = part(id, "chevron");
    let shows = if shows { 1. } else { 0. };
    let shows = moving(&id, "shows", shows, look.duration_fast, EASE, window, cx);
    let turned = if folded { 0. } else { 0.25 };
    let turned = moving(
        &id,
        "turned",
        turned,
        look.duration,
        look.ease_out,
        window,
        cx,
    );
    let mark = icon("chevron-right", 12.).color(look.text_faint);
    faded(mark.turned(turned), shows)
}

impl Group {
    fn draw(
        self,
        glyph: AnyElement,
        after: Vec<AnyElement>,
        of: &Drawing,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let id = self.held.id.clone();
        let plus = part(&id, "new");
        let over_plus = self.plus.is_some() && touch(&plus, window, cx).read(cx).hovered;
        let hovered = self.held.hovered();
        let shows = hovered || over_plus || self.folded || shows_focus(&self.held.focus, window);
        let ink = match (self.folder, hovered) {
            (false, false) => look.text_faint,
            (false, true) => look.text_secondary,
            (true, false) => look.text_secondary,
            (true, true) => look.text,
        };
        let ground = if hovered {
            look.hover
        } else {
            look.hover.opacity(0.)
        };
        let ground = fading(&id, "background", ground, window, cx);
        let ink = fading(&id, "color", ink, window, cx);
        let size = if self.folder {
            look.text_base
        } else {
            look.text_xs
        };
        let radius = look.radius_sm;
        let (least, room) = if self.folder {
            (px(30.), px(5.))
        } else {
            (px(28.), px(4.))
        };
        let folded = self.folded;
        let (list, key) = (of.list.clone(), self.key);
        let fold = move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            // The click that ends a drag leaves the group as it was.
            if !list.update(cx, |list, _| list.was_dragged()) {
                lists(cx).update(cx, |lists, cx| lists.fold(&key, !folded, cx));
            }
        };
        let toggle = div()
            .id(id.clone())
            .touches(&self.held.touch)
            .track_focus(&self.held.focus.clone().tab_stop(true))
            .role(Role::Button)
            .aria_label(self.name.clone())
            .aria_expanded(!folded)
            .hint(self.hint)
            .relative()
            .flex_1()
            .min_w(px(0.))
            .min_h(least)
            .py(room)
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(8.))
            .rounded(radius)
            .bg(ground)
            .text_color(ink)
            .sized(size, &look)
            .weight(500.)
            .cursor_pointer()
            .on_click(fold)
            .child(glyph)
            .child(title(self.name))
            .children(after)
            .child(chevron(&id, shows, folded, window, cx));
        let toggle = toggle.when_some(self.moves, |toggle, line| {
            let (list, pressed) = (of.list.clone(), line.clone());
            let keyed = of.list.clone();
            toggle
                .aria_keyshortcuts("Alt+ArrowUp Alt+ArrowDown")
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    list.update(cx, |list, _| list.press(&pressed, event));
                })
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    let moved = keyed.update(cx, |list, cx| list.key_moves(&line, event, cx));
                    if moved {
                        cx.stop_propagation();
                    }
                })
        });
        let button = self.plus.map(|(hint, name)| {
            let start = self.start;
            let held = Held::new(plus, None, self.usable, window, cx);
            let lit = held.hovered();
            let shows = shows || shows_focus(&held.focus, window);
            let usable = self.usable;
            let shows = match (shows, usable) {
                (true, true) => 1.,
                (true, false) => crate::ui::DISABLED,
                _ => 0.,
            };
            let id = held.id.clone();
            let shows = moving(&id, "shows", shows, look.duration_fast, EASE, window, cx);
            let ground = look.active.opacity(if lit { 1. } else { 0. });
            let ground = fading(&id, "background", ground, window, cx);
            let ink = if lit { look.text } else { look.text_faint };
            let ink = fading(&id, "color", ink, window, cx);
            let button = div()
                .id(id.clone())
                .touches(&held.touch)
                .track_focus(&held.focus.clone().tab_stop(usable))
                .role(Role::Button)
                .aria_label(name)
                .hint(hint)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(look.control_px(26.))
                .rounded(radius)
                .bg(ground)
                .when(usable, |button| button.cursor_pointer())
                .when_some(start.filter(|_| usable), |button, start| {
                    button.on_click(move |_, _, cx| start(cx))
                })
                .child(icon("plus", 14.).color(ink));
            let scale = if held.pressed() { 0.93 } else { 1. };
            let button = ringed(button, &held, radius);
            faded(scaled(&id, scale, button, window, cx), shows)
        });
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(0.))
                    .child(ringed(toggle, &self.held, radius)),
            )
            .children(button)
            .into_any_element()
    }
}

/// Whether a computer, as the lists name one, can be asked anything now.
fn online(id: &str, cx: &App) -> Option<bool> {
    let model = cx.model();
    let views = model.workspace.read(cx).settings().fleet.computer_views();
    let view = views.into_iter().find(|view| view.id == id)?;
    let accounts = model.accounts.read(cx);
    let mut places = view.environments.iter();
    Some(places.any(|place| accounts.is_online(&place.id, cx)))
}

/// A computer of Active, or a session or day of History.
#[allow(clippy::too_many_arguments)]
pub(super) fn section(
    section: &Section,
    key: SharedString,
    line: SharedString,
    folded: bool,
    held: Held,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let computer = section.kind == Kind::Computer;
    let glyph = match section.kind {
        Kind::Computer => "laptop",
        Kind::Session => "rotate-ccw-clock",
        Kind::Day => "calendar-days",
    };
    let known = online(&section.id, cx).filter(|_| computer);
    let offline = (computer && known != Some(true)).then(|| {
        div()
            .flex_none()
            .px(px(6.))
            .rounded_full()
            .bg(look.warning_soft)
            .text_color(look.warning)
            .text_size(look.text_2xs)
            .weight(500.)
            .line_height(look.text_px(16.))
            .child("Offline")
            .into_any_element()
    });
    let id = section.id.clone();
    let start: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| actions::new_chat_in(id.clone(), None, cx));
    let name = format!("New conversation on {}", section.name);
    let group = Group {
        held,
        name: section.name.clone(),
        hint: section.detail.clone(),
        folded,
        key,
        plus: computer.then(|| (name.clone(), name)),
        usable: known.is_some(),
        start: computer.then_some(start),
        folder: false,
        moves: computer.then_some(line),
    };
    let glyph = icon(glyph, 13.).color(look.text_faint).into_any_element();
    group.draw(glyph, offline.into_iter().collect(), of, window, cx)
}

/// A folder of a computer or of a session.
#[allow(clippy::too_many_arguments)]
pub(super) fn folder(
    section: &Section,
    folder: &Folder,
    key: SharedString,
    line: SharedString,
    folded: bool,
    held: Held,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let location = folder.location.clone();
    let within = location.as_ref().filter(|location| location.has_folder());
    let glyph = match within {
        Some(location) => {
            let board = of.shown.board.borrow();
            folder_icon(board.icons.of(location), 14.)
        }
        None => icon("message-circle", 14.),
    };
    let (hint, name) = match within {
        Some(_) => (
            format!("New conversation in {}", folder.name),
            format!(
                "New conversation in {} on {}",
                folder.name, folder.computer_name
            ),
        ),
        None => (
            "New standalone conversation".to_owned(),
            format!("New standalone conversation on {}", folder.computer_name),
        ),
    };
    // Sessions with chats of several computers say which one each folder is on.
    let computer = (section.kind != Kind::Computer && section.computers > 1).then(|| {
        div()
            .flex_none()
            .text_color(look.text_faint)
            .sized(look.text_xs, &look)
            .weight(400.)
            .child(folder.computer_name.clone())
            .into_any_element()
    });
    let computer_id = folder.computer.clone();
    let start = location.clone().map(|location| {
        let start: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
            actions::new_chat_in(computer_id.clone(), Some(location.clone()), cx);
        });
        start
    });
    let group = Group {
        held,
        name: folder.name.clone(),
        hint: folder.detail.clone(),
        folded,
        key,
        plus: Some((hint, name)),
        usable: start.is_some(),
        start,
        folder: true,
        moves: Some(line),
    };
    let glyph = glyph.color(look.text_muted).into_any_element();
    group.draw(glyph, computer.into_iter().collect(), of, window, cx)
}

/// What a button of a card does with its chat.
type Act = fn(&SharedString, &mut App);

/// A chat that waits atop Active: snoozed until now, or let go of by a usage limit.
pub(super) fn card(
    id: &SharedString,
    reset: bool,
    held: Held,
    first: &FocusHandle,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let workspace = cx.model().workspace.read(cx);
    let Some(row) = workspace.row(id).cloned() else {
        return div().into_any_element();
    };
    let fleet = &workspace.settings().fleet;
    let location = row.listed_at(fleet, workspace.installation());
    let current = is_open(&row, cx);
    let within = location.as_ref().filter(|location| location.has_folder());
    let glyph = match within {
        Some(location) => {
            let board = of.shown.board.borrow();
            folder_icon(board.icons.of(location), 13.)
        }
        None => icon("message-circle", 13.),
    };
    let quiet = if current {
        look.text_secondary
    } else {
        look.text_muted
    };
    let ink = if current {
        look.text
    } else {
        look.text_secondary
    };
    let name = div()
        .id(part(&held.id, "title"))
        .hint(row.title.clone())
        .flex()
        .flex_1()
        .min_w(px(0.))
        .items_center()
        .gap(px(7.))
        .text_color(ink)
        .sized(look.text_base, &look)
        .weight(if current { 500. } else { 400. })
        .child(glyph.color(quiet))
        .child(title(row.title.clone()));
    let accent = look.accent_text;
    let snooze_again: Act = |id, cx| _ = actions::snooze(id, cx);
    let end: Act = |id, cx| actions::end_snooze(id, cx);
    let go_on: Act = |id, cx| actions::go_on(id, cx);
    let dismiss: Act = |id, cx| actions::dismiss(id, cx);
    let open: Act = |id, cx| actions::open_card(id, cx);
    let buttons: [(&'static str, &'static str, &'static str, Option<Hsla>, Act); 3] = if reset {
        [
            ("open", "Open", "message-square", None, open),
            ("go-on", "Continue", "play", Some(accent), go_on),
            ("dismiss", "Dismiss", "x", None, dismiss),
        ]
    } else {
        [
            ("open", "Open", "message-square", Some(accent), open),
            ("again", "Snooze again", "alarm-clock", None, snooze_again),
            ("close", "Close", "x", None, end),
        ]
    };
    let buttons = buttons.map(|(key, name, glyph, own, act)| {
        let button = part(&held.id, key);
        // Its first button is where the keyboard goes on to the card.
        let focus = (key == "open").then_some(first);
        let held = Held::new(button, focus, true, window, cx);
        card_button(held, name, glyph, own, act, id, of, window, cx)
    });
    let edge = if current {
        look.border_strong
    } else {
        look.border
    };
    // The selected surface lies over the card's own.
    let over = linear_gradient(
        0.,
        linear_color_stop(look.selected, 0.),
        linear_color_stop(look.selected, 1.),
    );
    let card = div()
        .id(held.id.clone())
        .role(Role::Group)
        .aria_label(row.title.clone())
        .relative()
        .size_full()
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(10.))
        .pr(px(4.))
        .border_1()
        .border_color(edge)
        .rounded(look.radius_md)
        .bg(look.surface_1)
        .when(current, |card| {
            card.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded((look.radius_md - px(1.)).max(px(0.)))
                    .bg(over),
            )
            .child(
                div()
                    .absolute()
                    .left(px(-1.))
                    .top(gpui_kit::relative(0.5))
                    .mt(px(-8.))
                    .w(px(3.))
                    .h(px(16.))
                    .rounded_full()
                    .bg(look.accent_strong),
            )
        })
        .child(name)
        .child(
            div()
                .relative()
                .flex()
                .flex_none()
                .gap(px(2.))
                .children(buttons),
        );
    measured(format!("card:{id}"), card).into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn card_button(
    held: Held,
    name: &'static str,
    glyph: &'static str,
    own: Option<Hsla>,
    act: Act,
    chat: &SharedString,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let lit = held.hovered();
    let ink = match own {
        Some(own) => own,
        None if lit => look.text,
        None => look.text_muted,
    };
    let ground = look.active.opacity(if lit { 1. } else { 0. });
    let ground = fading(&held.id, "background", ground, window, cx);
    let ink = fading(&held.id, "color", ink, window, cx);
    let (list, chat, leaves) = (of.list.clone(), chat.clone(), name != "Open");
    let button = div()
        .id(held.id.clone())
        .touches(&held.touch)
        .track_focus(&held.focus.clone().tab_stop(true))
        .role(Role::Button)
        .aria_label(name)
        .hint(name)
        .flex()
        .items_center()
        .justify_center()
        .size(look.control_px(24.))
        .rounded(look.radius_sm)
        .bg(ground)
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            if leaves {
                // The card goes, and the keyboard moves on to the one now in its place.
                list.update(cx, |list, cx| list.leave_card(&chat, act, cx));
            } else {
                act(&chat, cx);
            }
        })
        .child(icon(glyph, 14.).color(ink));
    ringed(button, &held, look.radius_sm).into_any_element()
}
