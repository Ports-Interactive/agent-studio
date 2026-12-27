//! Parts that stay as they were drawn while nothing they show has changed (`ui::kept`), nor where they
//! stand: what an element looks like goes by what it is in.
use super::{Child, El, standing};
use crate::ui;
use gpui_kit::{
    AnyElement, App, Context, ElementId, EntityId, IntoElement, Pixels, RenderOnce, Window,
};
use std::hash::Hash;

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
fn sliding_but_for(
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
