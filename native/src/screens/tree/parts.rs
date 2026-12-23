//! What the rows of the tree are made of: a heading that folds what is under it, the button that begins
//! a group there, what is drawn over the others while it moves, and what notes where each stands.
use super::Laid;
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
    ui::{
        DISABLED, Held, Hinted, Pass, TextStyles, Touchable, cut, faded, icon, part, ringed,
        scaled, shows_focus,
    },
};
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Div, Element, ElementId, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Point, Role, SharedString,
    Styled, Window, canvas, div, point, prelude::*, px,
};
use std::{cell::RefCell, rc::Rc};

/// Notes where what holds this stands, each time it is laid out.
pub fn notes<F: FnOnce(&mut Laid, Bounds<Pixels>, Bounds<Pixels>) + 'static>(
    laid: &Rc<RefCell<Laid>>,
    note: F,
) -> impl IntoElement + use<F> {
    let laid = laid.clone();
    canvas(
        move |bounds, window, _| {
            let sight = bounds.intersect(&window.content_mask().bounds);
            note(&mut laid.borrow_mut(), bounds, sight);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// `child` drawn `by` from its place over the rest of the list, which stays as if it were there.
pub struct Lifted {
    pub child: Option<AnyElement>,
    pub by: Point<Pixels>,
}

impl Element for Lifted {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Pass {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = self.child.as_mut().expect("it is laid out once");
        (child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        if let Some(child) = self.child.take() {
            let (at, within) = (window.element_offset() + self.by, window.content_mask());
            window.defer_draw(child, at, 0, Some(within));
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// The chevron of a heading, shown while the heading is pointed at, has the keyboard, or hides what is
/// under it.
pub fn chevron(
    id: &ElementId,
    shows: bool,
    expanded: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let id = part(id, "chevron");
    let shows = if shows { 1. } else { 0. };
    let shows = moving(&id, "shows", shows, look.duration_fast, EASE, window, cx);
    let turned = if expanded { 0.25 } else { 0. };
    let (over, curve) = (look.duration, look.ease_out);
    let turned = moving(&id, "turned", turned, over, curve, window, cx);
    let mark = icon("chevron-right", 12.).color(look.text_faint);
    faded(mark.turned(turned), shows)
}

/// A heading that folds what is under it.
pub struct Heading {
    pub held: Held,
    pub name: SharedString,
    pub hint: SharedString,
    pub expanded: bool,
    /// It is pointed at, or something of its row.
    pub own: bool,
    pub hovered: bool,
    pub group: bool,
    pub offline: bool,
}

impl Heading {
    /// Its button, which its row gives what it does.
    pub fn draw(self, window: &mut Window, cx: &mut App) -> gpui_kit::Stateful<Div> {
        let look = cx.look();
        let (id, own) = (self.held.id.clone(), self.own);
        let ink = match (self.group, own) {
            (false, false) => look.text_faint,
            (false, true) | (true, false) => look.text_secondary,
            (true, true) => look.text,
        };
        let ground = look.hover.opacity(if own { 1. } else { 0. });
        let ground = fading(&id, "background", ground, window, cx);
        let ink = fading(&id, "color", ink, window, cx);
        let (size, least, around) = match self.group {
            true => (look.text_base, 30., 10.),
            false => (look.text_xs, 28., 8.),
        };
        let glyph = match (self.group, self.expanded) {
            (true, true) => icon("folder-open", 13.).color(look.text_muted),
            (true, false) => icon("folder", 13.).color(look.text_muted),
            _ => icon("laptop", 13.).color(look.text_faint),
        };
        let offline = self.offline.then(|| {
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
        });
        let shows = self.hovered || !self.expanded || shows_focus(&self.held.focus, window);
        div()
            .id(id.clone())
            .touches(&self.held.touch)
            .track_focus(&self.held.focus)
            .role(Role::Button)
            .aria_label(match self.offline {
                true => format!("{} Offline", self.name).into(),
                false => self.name.clone(),
            })
            .aria_expanded(self.expanded)
            .hint(self.hint)
            .relative()
            .flex_1()
            .min_w(px(0.))
            .h((look.line(size) + px(around)).max(px(least)))
            .flex()
            .items_center()
            .gap(px(if self.group { 6. } else { 7. }))
            .pl(px(around.max(8.)))
            .pr(px(8.))
            .rounded(look.radius_sm)
            .bg(ground)
            .text_color(ink)
            .sized(size, &look)
            .weight(500.)
            .cursor_pointer()
            .child(glyph)
            .child(div().flex_1().min_w(px(0.)).child(cut(self.name)))
            .children(offline)
            .child(chevron(&id, shows, self.expanded, window, cx))
    }
}

/// The button at the end of a heading that begins a group there.
pub fn new_group(
    id: ElementId,
    name: String,
    [row, usable]: [bool; 2],
    begins: impl Fn(FocusHandle, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(id, None, usable, window, cx);
    let shows = match row || shows_focus(&held.focus, window) {
        true => 1.,
        // One that cannot be used is never quite hidden.
        false if !usable => DISABLED,
        false => 0.,
    };
    let shows = moving(
        &held.id,
        "shows",
        shows,
        look.duration_fast,
        EASE,
        window,
        cx,
    );
    let lit = held.hovered();
    let ground = look.active.opacity(if lit { 1. } else { 0. });
    let ground = fading(&held.id, "background", ground, window, cx);
    let ink = if lit { look.text } else { look.text_faint };
    let ink = fading(&held.id, "color", ink, window, cx);
    let focus = held.focus.clone();
    let button = div()
        .id(held.id.clone())
        .touches(&held.touch)
        .track_focus(&held.focus.clone().tab_stop(usable))
        .role(Role::Button)
        .aria_label(name.clone())
        .hint(name)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(look.control_px(26.))
        .rounded(look.radius_sm)
        .bg(ground)
        .map(|button| match usable {
            true => button
                .cursor_pointer()
                .on_click(move |_, window, cx| begins(focus.clone(), window, cx)),
            false => button.cursor_not_allowed(),
        })
        .child(icon("folder-plus", 14.).color(ink));
    let scale = if held.pressed() { 0.93 } else { 1. };
    let button = ringed(button, &held, look.radius_sm);
    faded(scaled(&held.id, scale, button, window, cx), shows).into_any_element()
}

/// A place something would land in.
pub fn takes(place: Div, is_it: bool, cx: &App) -> Div {
    let look = cx.look();
    let edge = BoxShadow {
        color: look.accent_border,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: true,
    };
    place.when(is_it, |place| {
        place
            .rounded(look.radius_sm)
            .bg(look.accent_soft)
            .shadow(vec![edge])
    })
}

/// A heading's button with the one at its end.
pub fn heading_row(toggle: impl IntoElement, button: Option<AnyElement>) -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(2.))
        .child(div().flex().flex_1().min_w(px(0.)).child(toggle))
        .children(button)
}
