//! A part of a view that stays as it was drawn while nothing it shows has changed, so that a frame
//! costs what changed in it and not all that is on screen (docs/standards/performance.md).
use crate::model::Model;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EntityId, IntoElement, Pixels,
    Render, StyleRefinement, Styled as _, Window, px,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

#[cfg(test)]
mod tests;

type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The part, a view of its own: what is hovered, focused or moves in it draws it alone.
struct Part {
    name: &'static str,
    draw: Draw,
}

impl Render for Part {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws(self.name);
        counts_on_the_model(cx);
        (self.draw)(window, cx)
    }
}

/// Counts that the part `name` of the window is drawn, for the checks of what a frame draws.
pub fn draws(name: &'static str) {
    #[cfg(any(test, feature = "checks"))]
    DRAWN.with_borrow_mut(|drawn| *drawn.entry(name.to_owned()).or_default() += 1);
    let _ = name;
}

#[cfg(any(test, feature = "checks"))]
thread_local!(static DRAWN: std::cell::RefCell<std::collections::BTreeMap<String, usize>> = std::cell::RefCell::default());

/// How often each part was drawn since the last time this was asked.
#[cfg(any(test, feature = "checks"))]
pub fn drawn() -> std::collections::BTreeMap<String, usize> {
    DRAWN.take()
}

/// A number that stands for what a kept part is drawn from beside entities.
pub fn made_of(of: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    of.hash(&mut hash);
    hash.finish()
}

/// Has the view drawn now drawn again as the chats, the settings, the accounts or the next message
/// change. What a screen works out of them once and keeps by itself is not read again as
/// it is drawn, so a kept view would not hear that it is out of date.
pub fn counts_on_the_model(cx: &App) {
    let Some(model) = cx.try_global::<Model>() else {
        return;
    };
    let _ = model.workspace.read(cx);
    let _ = model.accounts.read(cx);
    let _ = model.next.read(cx);
    let _ = model.device.read(cx);
}

/// What every part counts on so, for one that was made of these before it is laid out: it is drawn again as the number
/// of what it shows changes, and not as they do.
pub fn counted_on(cx: &App) -> Vec<EntityId> {
    let model = cx.try_global::<Model>();
    let counted = model.map(|model| {
        [
            model.workspace.entity_id(),
            model.accounts.entity_id(),
            model.next.entity_id(),
            model.device.entity_id(),
        ]
    });
    counted.into_iter().flatten().collect()
}

/// What `draw` draws, the part `name`, `width` wide and as high as it asks for, drawn again only as an
/// entity it reads changes, or `of` does: whatever else it is drawn from.
pub fn kept(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    of: impl Hash,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    kept_but_for(name, id, width, (made_of(of), &[]), draw, window, cx)
}

/// As `kept`, though not drawn again as the entities of `of` change, whose number tells as much of them
/// as the part shows.
pub fn kept_but_for(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    (of, but_for): (u64, &[EntityId]),
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (id, draw): (ElementId, Draw) = (id.into(), Rc::new(draw));
    let part = part(name, &id, draw, window, cx);
    let part = part.kept(width, of).named(id);
    part.but_for(but_for.iter().copied()).into_any_element()
}

/// As `sliding`, though not drawn again as the entities of `of` change (`kept_but_for`).
pub fn sliding_but_for(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    of: (u64, &[EntityId]),
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    sliding_up_to(name, id, [width, Pixels::MAX], of, draw, window, cx)
}

/// The same where it comes out no higher than `most`: what is much higher than shows of it is drawn anew at each
/// place, of what is in sight alone.
pub fn sliding_up_to(
    name: &'static str,
    id: impl Into<ElementId>,
    [width, most]: [Pixels; 2],
    (of, but_for): (u64, &[EntityId]),
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (id, draw): (ElementId, Draw) = (id.into(), Rc::new(draw));
    let part = part(name, &id, draw, window, cx);
    let part = part.kept(width, of).named(id).slides_up_to(most);
    part.but_for(but_for.iter().copied()).into_any_element()
}

/// The same for a part as large as the flex box it stands in has it.
pub fn sliding_in(
    name: &'static str,
    id: impl Into<ElementId>,
    (of, but_for): (u64, &[EntityId]),
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (id, draw): (ElementId, Draw) = (id.into(), Rc::new(draw));
    let fills = StyleRefinement::default().flex_1().h_full().min_w(px(0.));
    let part = part(name, &id, draw, window, cx);
    let part = part.cached_while(fills, of).named(id).slides();
    part.but_for(but_for.iter().copied()).into_any_element()
}

/// As `kept_but_for`, for a part as large as the flex box it stands in has it.
pub fn kept_in(
    name: &'static str,
    id: impl Into<ElementId>,
    (of, but_for): (u64, &[EntityId]),
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (id, draw): (ElementId, Draw) = (id.into(), Rc::new(draw));
    let fills = StyleRefinement::default().flex_1().size_full();
    let fills = fills.min_w(px(0.)).min_h(px(0.));
    let part = part(name, &id, draw, window, cx);
    let part = part.cached_while(fills, of).named(id);
    part.but_for(but_for.iter().copied()).into_any_element()
}

/// The view of the part `id`, which draws `draw` from now on.
fn part(
    name: &'static str,
    id: &ElementId,
    draw: Draw,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Part> {
    // Not `use_keyed_state`, which has the view around it drawn as the part is, and with that every
    // other part that reads that view.
    let part = window.with_global_id((id.clone(), "part").into(), |id, window| {
        window.with_element_state(id, |part: Option<Entity<Part>>, _| {
            let part = part.unwrap_or_else(|| {
                let draw = draw.clone();
                cx.new(|_| Part { name, draw })
            });
            (part.clone(), part)
        })
    });
    part.update(cx, |part, _| part.draw = draw);
    part
}
