//! What lies at the right of a workflow's graph: a step's settings, the workflow's or a run's history,
//! beside the graph with a gap that resizes it, or over the graph where there is no room for both.
use super::header::Room;
use crate::{
    look::HasLook,
    ui::{PanelWidth, by_itself, divider},
    workflows::canvas::Canvas,
};
use gpui_kit::{
    AnyElement, AnyView, App, Div, Entity, IntoElement, ParentElement, Pixels, Point, Render,
    StyleRefinement, Styled, div, prelude::*, px,
};

/// The gap between the graph and what lies at its right, which resizes that.
const GAP: Pixels = px(10.);
/// How far what lies over the graph stands from its edges.
const INSET: Pixels = px(8.);

/// The width of the panel at a graph's right, whatever it shows, is one and the same.
pub fn side_width(cx: &mut App) -> Entity<PanelWidth> {
    PanelWidth::sized("agent-studio.workflow-side-width", 300., 320., cx)
}

/// What lies there and is drawn as it was while the graph moves (`stays`).
pub trait Side: Render {
    /// How far into a pixel of the display its place begins, for the room it keeps before that
    /// (`ui::room_before`).
    fn begins(&mut self) -> &mut Point<Pixels>;
}

/// `side` beside the graph `canvas` shows: as it was drawn last while that moves, unless something of it
/// changes, so that each of those frames has the graph alone to draw.
pub fn stays<V: Side>(
    side: &Entity<V>,
    canvas: &Entity<Canvas>,
    cx: &App,
) -> impl IntoElement + use<V> {
    let moves = canvas.read(cx).is_moving(cx);
    let side = side.clone();
    by_itself(move |place, _, cx| {
        side.update(cx, |side, cx| {
            let begins = side.begins();
            if *begins != place.into {
                *begins = place.into;
                cx.notify();
            }
        });
        let side = AnyView::from(side);
        match moves {
            true => side
                .cached_while(StyleRefinement::default().size_full(), 0)
                .into_any_element(),
            false => side.into_any_element(),
        }
    })
}

/// `side` at the right of the graph in `body`. `fills` a wide panel for settings, a narrower one for a
/// history.
pub fn beside(
    body: Div,
    side: AnyElement,
    width: &Entity<PanelWidth>,
    room: &Room,
    fills: bool,
    cx: &mut App,
) -> Div {
    let look = cx.look();
    let whole = f64::from(room.width);
    let usual = match (fills, room.narrow) {
        (true, _) => (whole * 0.36).round().clamp(360., 480.),
        (false, true) => (whole * 0.48).round().min(340.),
        (false, false) => 400.,
    };
    let over = match fills {
        true => room.narrow,
        // A history keeps beside the graph a while longer, since a card chosen there shows its own.
        false => room.width <= look.text_px(560.),
    };
    if over {
        let most = room.width - INSET * 2.;
        let wide = if fills { most.min(px(400.)) } else { most };
        let side = div()
            .absolute()
            .top(INSET)
            .right(INSET)
            .bottom(INSET)
            .flex()
            .w(wide)
            .occlude()
            .rounded(look.radius_xl)
            .shadow(look.shadow_lg.clone())
            .child(side);
        return body.child(side);
    }
    let left = room.width - GAP;
    width.update(cx, |width, _| width.is_usually(usual));
    let wide = width.read(cx).within(f64::from(left));
    let gap = divider("side-width", "Resize side panel", width, left);
    body.child(div().flex_none().w(GAP).h_full().child(gap))
        .child(
            div()
                .flex()
                .flex_none()
                .w(px(wide as f32))
                .h_full()
                .child(side),
        )
}
