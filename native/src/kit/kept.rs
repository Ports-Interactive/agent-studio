//! Parts that stay as they were drawn while nothing they show has changed (`ui::kept`), nor where they
//! stand: what an element looks like goes by what it is in.
//!
//! One that slides is drawn whole, out of sight too: it may hold no list that makes only its rows in sight (`ui::rows`).
//! What answers the moving pointer in it asks where it is now (`Hitbox::current_bounds`), and what is cut to what shows
//! takes `window.sight()`, not `content_mask()`. A state its page holds by itself notifies that page with every notch of
//! the wheel: leave the page out of what the part reads (`slides_but_for`), and put the state in its number.
use super::{Child, El, standing};
use crate::ui;
use agent_studio_markup::room;
use gpui_kit::{
    AnyElement, App, Context, ElementId, EntityId, IntoElement, Pixels, RenderOnce, Window,
};
use std::{cell::Cell, hash::Hash};

/// Has the part that is drawn now, which is one `kept` as wide as it is told, stay as it was drawn where `whole` shows
/// what it did, though something it reads changed (`Window::tell_shown`). What answers the pointer and the keyboard
/// in it stays as well: it may go by nothing that `whole` does not show, is not known by or does not say (`El::leads`).
pub fn tells_shown(whole: &El, window: &mut Window) {
    if let Some(shows) = whole.shows(window.is_a11y_active()) {
        window.tell_shown(shows);
    }
}

/// A part made as it is laid out, by when it is known what it stands in: the width that has its rules
/// hold, above all.
#[derive(IntoElement)]
struct Part(Makes);

type Makes = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

impl RenderOnce for Part {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

impl Part {
    fn of(make: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static) -> Child {
        Child::Any(Self(Box::new(make)).into_any_element())
    }
}

/// What `draw` draws, the part `name`, `width` wide, drawn again as `of`, what it reads or how what is
/// around it looks changes.
pub fn kept(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    of: impl Hash,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Child {
    kept_but_for(name, id, width, (ui::made_of(of), &[]), draw, window, cx)
}

/// As `kept`, though not drawn again as the entities of `of` change, whose number tells as much of
/// them as the part shows.
pub fn kept_but_for(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    (of, but_for): (u64, &[EntityId]),
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    _: &mut Window,
    _: &mut App,
) -> Child {
    let (id, but_for) = (id.into(), but_for.to_vec());
    Part::of(move |window, cx| {
        let of = (ui::made_of((of, standing(cx))), but_for.as_slice());
        ui::kept_but_for(name, id, width, of, draw, window, cx)
    })
}

/// As `kept`, for a part of a page that scrolls: it is moved as it was drawn.
pub fn sliding(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    of: impl Hash,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    _: &mut Window,
    _: &mut App,
) -> Child {
    sliding_but_for(name, id, width, (ui::made_of(of), &[]), draw)
}

/// As `sliding`, though not drawn again as the entities of `of` change (`kept_but_for`).
pub fn sliding_but_for(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    (of, but_for): (u64, &[EntityId]),
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> Child {
    let (id, but_for) = (id.into(), but_for.to_vec());
    Part::of(move |window, cx| {
        let of = (ui::made_of((of, standing(cx))), but_for.as_slice());
        ui::sliding_but_for(name, id, width, of, draw, window, cx)
    })
}

/// The `children` of an element, all `of` the same, each a part of its own (`sliding`): one that shows the same stays
/// as it was drawn as another changes (`El::shows`). What answers the pointer and the keyboard in it stays as well, so
/// that goes by nothing but what they are of, what shows there, what it is known by and what it says it `leads` to. The
/// rules go by how wide the element is (`container-type`), and ask of a child no more than which of them it is.
pub fn apart(
    name: &'static str,
    of: impl Hash,
    children: Vec<Child>,
    window: &Window,
) -> Vec<Child> {
    let (of, last) = (ui::made_of(of), children.len().saturating_sub(1));
    let listens = window.is_a11y_active();
    let children = children.into_iter().enumerate();
    let apart = children.map(|(at, child)| match child {
        Child::El(own) => match own.shows(listens) {
            Some(shows) => alone(name, (of, shows), *own, (at, at == last)),
            None => Child::El(own),
        },
        other => other,
    });
    apart.collect()
}

/// `own`, which `shows` something, as such a part at its place among the others.
fn alone(name: &'static str, shows: (u64, u64), own: El, place: (usize, bool)) -> Child {
    let id = match own.known_by() {
        Some(key) => ElementId::from((key.clone(), "apart")),
        None => ElementId::from((name, place.0)),
    };
    Part::of(move |window, cx| {
        let Some(wide) = room(cx) else {
            return own.into_any_element();
        };
        let of = ui::made_of((shows, place, standing(cx)));
        let but_for = ui::counted_on(cx);
        // It is drawn once at most: what it is made of is made anew each time what is around it is drawn.
        let own = Cell::new(Some(own));
        let draw = move |_: &mut Window, _: &mut App| {
            let own = own.take().unwrap_or_else(|| super::el("div"));
            own.into_any_element()
        };
        ui::sliding_but_for(name, id, wide, (of, &but_for), draw, window, cx)
    })
}

/// As `kept`, for a part of the view that is drawn now, which `draw` draws: not drawn again as that view alone
/// changes, of which `of` tells what the part shows.
pub fn keeps<V: 'static>(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    of: impl Hash,
    draw: impl Fn(&mut V, &mut Window, &mut Context<V>) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Child {
    let view = cx.entity();
    let draw =
        move |window: &mut Window, cx: &mut App| view.update(cx, |view, cx| draw(view, window, cx));
    let own = [cx.entity_id()];
    kept_but_for(name, id, width, (ui::made_of(of), &own), draw, window, cx)
}

/// As `keeps`, for a part as large as the flex box it stands in has it.
pub fn keeps_in<V: 'static>(
    name: &'static str,
    of: impl Hash,
    draw: impl Fn(&mut V, &mut Window, &mut Context<V>) -> El + 'static,
    cx: &mut Context<V>,
) -> Child {
    let (of, view, own) = (ui::made_of(of), cx.entity(), [cx.entity_id()]);
    let draw = move |window: &mut Window, cx: &mut App| {
        view.update(cx, |view, cx| draw(view, window, cx).into_any_element())
    };
    Part::of(move |window, cx| {
        let of = (ui::made_of((of, standing(cx))), own.as_slice());
        ui::kept_in(name, name, of, draw, window, cx)
    })
}

/// As `sliding`, for a part as large as the flex box it stands in has it, of which `of` tells all that `draw` shows.
pub fn fills(
    name: &'static str,
    id: impl Into<ElementId>,
    of: impl Hash,
    draw: impl Fn() -> El + 'static,
) -> Child {
    let (id, of) = (id.into(), ui::made_of(of));
    Part::of(move |window, cx| {
        let but_for = ui::counted_on(cx);
        let of = (ui::made_of((of, standing(cx))), but_for.as_slice());
        let draw = move |_: &mut Window, _: &mut App| draw().into_any_element();
        ui::sliding_in(name, id, of, draw, window, cx)
    })
}

/// As `keeps`, for a part as large as the flex box it stands in has it, which is moved as it was drawn where
/// that scrolls.
pub fn slides_in<V: 'static>(
    name: &'static str,
    id: impl Into<ElementId>,
    of: impl Hash,
    draw: impl Fn(&mut V, &mut Window, &mut Context<V>) -> El + 'static,
    cx: &mut Context<V>,
) -> Child {
    let (id, of, view) = (id.into(), ui::made_of(of), cx.entity());
    let own = [cx.entity_id()];
    let draw = move |window: &mut Window, cx: &mut App| {
        view.update(cx, |view, cx| draw(view, window, cx).into_any_element())
    };
    Part::of(move |window, cx| {
        let of = (ui::made_of((of, standing(cx))), own.as_slice());
        ui::sliding_in(name, id, of, draw, window, cx)
    })
}

/// As `sliding`, for a part of the view that is drawn now, which `draw` draws.
pub fn slides<V: 'static>(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    of: impl Hash,
    draw: impl Fn(&mut V, &mut Window, &mut Context<V>) -> El + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Child {
    slides_but_for(name, id, width, (ui::made_of(of), &[]), draw, window, cx)
}

/// As `slides`, though not drawn again as the entities of `of` change, whose number tells as much of
/// them as the part shows.
pub fn slides_but_for<V: 'static>(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    (of, but_for): (u64, &[EntityId]),
    draw: impl Fn(&mut V, &mut Window, &mut Context<V>) -> El + 'static,
    _: &mut Window,
    cx: &mut Context<V>,
) -> Child {
    let view = cx.entity();
    let draw = move |window: &mut Window, cx: &mut App| {
        view.update(cx, |view, cx| draw(view, window, cx).into_any_element())
    };
    sliding_but_for(name, id, width, (of, but_for), draw)
}
