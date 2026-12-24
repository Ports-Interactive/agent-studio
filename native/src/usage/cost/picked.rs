//! What the pointer or the keyboard is on in one of the report's charts: a column, or an hour. It
//! stays with the keyboard until that goes elsewhere, and with the pointer until it leaves the chart.
use gpui_kit::{
    App, Bounds, DispatchPhase, ElementId, Entity, Hitbox, HitboxBehavior, IntoElement,
    MouseMoveEvent, Pixels, Styled, Window, canvas,
};

pub struct Picked<T> {
    pub at: Option<T>,
    /// What can be picked, which moves with the page as it scrolls (`ui::sliding`).
    place: Option<Hitbox>,
    focused: bool,
    /// The pointer is over the chart.
    over: bool,
}

impl<T> Default for Picked<T> {
    fn default() -> Self {
        Self {
            at: None,
            place: None,
            focused: false,
            over: false,
        }
    }
}

impl<T: Copy + PartialEq + 'static> Picked<T> {
    /// That of the chart `id`, let go of once the keyboard went elsewhere.
    pub fn of(id: &ElementId, focused: bool, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let picked = window.use_keyed_state((id.clone(), "picked"), cx, |_, _| Self::default());
        picked.update(cx, |picked, _| {
            if picked.focused && !focused {
                picked.at = None;
            }
            picked.focused = focused;
        });
        picked
    }

    /// What can be picked lies at `bounds`, as its element is laid out.
    pub fn lies(&mut self, bounds: Bounds<Pixels>, window: &mut Window) {
        self.place = Some(window.insert_hitbox(bounds, HitboxBehavior::Normal));
    }

    /// Where that is now.
    pub fn place(&self, window: &Window) -> Bounds<Pixels> {
        let place = self.place.as_ref();
        place.map_or(Bounds::default(), |place| place.current_bounds(window))
    }
}

pub fn pick<T: Copy + PartialEq + 'static>(
    picked: &Entity<Picked<T>>,
    at: Option<T>,
    cx: &mut App,
) {
    if picked.read(cx).at != at {
        picked.update(cx, |picked, cx| {
            picked.at = at;
            cx.notify();
        });
    }
}

/// Lets go of what the pointer picked once it leaves the chart that holds this, which is placed
/// relatively. A key alone never does, though GPUI takes the pointer from everything while one types.
pub fn leaves<T: Copy + PartialEq + 'static>(
    picked: &Entity<Picked<T>>,
) -> impl IntoElement + use<T> {
    let picked = picked.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let over = hitbox.is_hovered(window);
                let was = picked.update(cx, |picked, _| std::mem::replace(&mut picked.over, over));
                if was && !over {
                    pick(&picked, None, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
