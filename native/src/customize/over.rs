//! What Customize lays over the window: the picker, which has a press choose a part instead of doing what it
//! does, the frame around the part the pointer is on, and the button that is dragged from one bar to
//! another.
use super::{bars, choices, choose, parts};
use crate::{
    kit::{Child, El, el, follows, icon},
    model::HasModel,
};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, Global, InteractiveElement as _, IntoElement,
    MouseButton, MouseMoveEvent, ParentElement as _, Pixels, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

/// The part that is framed in the window.
#[derive(Default)]
struct Spot(Option<(&'static str, Bounds<Pixels>)>);

struct Shared(Entity<Spot>);

impl Global for Shared {}

fn spot(cx: &mut App) -> Entity<Spot> {
    if !cx.has_global::<Shared>() {
        let spot = cx.new(|_| Spot::default());
        cx.set_global(Shared(spot));
    }
    cx.global::<Shared>().0.clone()
}

/// Frames the part `id` where it lies, or nothing any more.
pub(super) fn point_out(id: Option<&str>, cx: &mut App) {
    let own = id.map(|id| choices::part(id).id);
    let to = own.and_then(|id| Some((id, parts::place_of(id)?)));
    frame(to, cx);
}

/// Frames the part `id` no longer, unless another one is framed by now.
pub(super) fn let_go(id: &str, cx: &mut App) {
    if spot(cx).read(cx).0.is_some_and(|own| own.0 == id) {
        frame(None, cx);
    }
}

fn frame(to: Option<(&'static str, Bounds<Pixels>)>, cx: &mut App) {
    spot(cx).update(cx, |spot, cx| {
        if spot.0 != to {
            spot.0 = to;
            cx.notify();
        }
    });
}

/// The part that is framed now.
#[cfg(test)]
pub(super) fn framed(cx: &mut App) -> Option<&'static str> {
    spot(cx).read(cx).0.map(|own| own.0)
}

pub struct Over {
    spot: Entity<Spot>,
}

impl Over {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (spot, frame) = (spot(cx), cx.model().frame.clone());
        cx.observe(&spot, |_, _, cx| cx.notify()).detach();
        cx.observe(&frame, |_, _, cx| cx.notify()).detach();
        let held = bars::held(cx);
        cx.observe(&held, |_, _, cx| cx.notify()).detach();
        Self { spot }
    }

    /// Lies over all of the window but Customize, and takes every press there.
    fn picker(&self, window: &Window) -> impl IntoElement + use<> {
        let whole = window.viewport_size();
        // Customize stands at the right, or at the foot of a narrow window.
        let studio = parts::place_of("studio");
        let (wide, high) = match studio {
            Some(studio) if studio.size.width < whole.width - px(20.) => {
                (studio.left(), whole.height)
            }
            Some(studio) => (whole.width, studio.top()),
            None => (whole.width, whole.height),
        };
        div()
            .id("picker")
            .absolute()
            .left_0()
            .top_0()
            .w(wide)
            .h(high)
            .block_mouse_except_scroll()
            .cursor_crosshair()
            .on_mouse_move(|event: &MouseMoveEvent, _, cx| {
                let under = parts::under(event.position);
                frame(under.map(|(id, at)| (choices::part(id).id, at)), cx);
            })
            .on_hover(|on, _, cx| {
                if !on {
                    frame(None, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(|event, _, cx| {
                if let Some((id, _)) = parts::under(event.position()) {
                    choose(id, cx);
                }
            })
    }

    fn framed(&self, window: &Window, cx: &App) -> Option<El> {
        let (id, at) = self.spot.read(cx).0?;
        let high = window.viewport_size().height;
        let side = match at.size.height < px(130.) && at.bottom() + px(36.) < high {
            true => "said-below",
            false => "said-above",
        };
        let place = format!(
            "left:{}px;top:{}px;width:{}px;height:{}px",
            at.left().as_f32(),
            at.top().as_f32(),
            at.size.width.as_f32(),
            at.size.height.as_f32(),
        );
        let own = el("div.framed")
            .key("framed")
            .class_if(at.size.height < px(130.), side);
        Some(
            own.style(place)
                .child(el("span").child(choices::part(id).name)),
        )
    }

    /// The button that is dragged, at the pointer.
    fn ghost(&self, cx: &mut Context<Self>) -> Option<Child> {
        let held = bars::held(cx);
        let own = held.read(cx).0.clone()?;
        let hears = follows(
            |at, _, cx| bars::drag_to(at, cx),
            |window, cx| {
                // What the pointer is on hears first that it let go.
                window.defer(cx, |_, cx| bars::drop_it(cx));
            },
        );
        let veil = own
            .moved
            .then(|| div().id("dragging").absolute().inset_0().occlude());
        let ghost = own.moved.then(|| {
            let (name, glyph) = bars::called(&own.piece);
            let leaves = own.to.is_none() && own.from.is_some();
            let at = own.at;
            let place = format!("left:{}px;top:{}px", at.x.as_f32(), at.y.as_f32());
            el("span.ghost")
                .key("ghost")
                .class_if(leaves, "leaving")
                .style(place)
                .child(icon(glyph, 16.))
                .child(name)
        });
        let whole = div()
            .absolute()
            .inset_0()
            .child(hears)
            .children(veil)
            .children(ghost);
        Some(Child::Any(whole.into_any_element()))
    }
}

impl Render for Over {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picking = cx.model().frame.read(cx).picking;
        let whole = div().absolute().inset_0();
        let whole = whole.children(picking.then(|| self.picker(window)));
        let whole = whole.children(self.framed(window, cx));
        match self.ghost(cx) {
            Some(Child::Any(ghost)) => whole.child(ghost),
            _ => whole,
        }
    }
}
