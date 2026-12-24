//! CostTip.svelte: what the pointer or the keyboard is on in one of the report's charts. It lies
//! beside that place, on the side with room, and takes no pointer itself. Assistive technology reads
//! the same from the chart's own value.
use super::view::Line;
use crate::{
    look::HasLook,
    ui::{TextStyles, measured},
    usage::figures::{Figures, middling, widest},
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Point, SharedString, Style,
    Styled, Window, div, point, px, size,
};

/// Clear of the column, the cell or the amount it is about.
const GAP: Pixels = px(24.);
/// Over the page, and under what its controls open.
const LAYER: usize = 30;

pub struct Tip {
    pub title: SharedString,
    pub value: String,
    pub note: Option<String>,
    pub lines: Vec<Line>,
    /// Where it points, within a chart `room` wide and, where it can lie lower, `depth` deep.
    pub at: Point<Pixels>,
    pub room: Pixels,
    pub depth: Option<Pixels>,
}

/// A tip over the chart it is a child of, which is placed relatively.
pub fn tip(tip: Tip) -> Over {
    Over(tip)
}

pub struct Over(Tip);

/// Where a tip `wide` across goes in a chart `room` wide, for the place `x` of it.
fn beside(x: Pixels, wide: Pixels, room: Pixels) -> Pixels {
    if x + GAP + wide <= room {
        return x + GAP;
    }
    if x - GAP - wide >= px(0.) {
        return x - GAP - wide;
    }
    (x - wide / 2.).min(room - wide).max(px(0.))
}

impl Tip {
    fn draw(&self, window: &mut Window, cx: &App) -> AnyElement {
        let look = cx.look();
        // The amounts share a column, as wide as the widest.
        let values = self.lines.iter().map(|line| line.value.as_str());
        let values = widest(values, look.text_xs, 400., window, cx) + px(8.);
        let lines = self.lines.iter().map(|line| {
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .child(
                    div()
                        .flex_none()
                        .size(px(8.))
                        .rounded(px(2.))
                        .bg(line.color.color(&look)),
                )
                .child(div().flex_1().one_line().child(line.name.clone()))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_end()
                        .w(values)
                        .figures(&look)
                        .text_color(look.text)
                        .child(line.value.clone()),
                )
        });
        let lines: Vec<_> = lines.collect();
        let any = !lines.is_empty();
        let list = any.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .mt(px(6.))
                .children(lines)
        });
        // Both amounts stand on one line, however high each is.
        let [above, below] = [
            middling(look.text_lg, look.leading_tight, &look),
            middling(look.text_xs, look.leading_snug, &look),
        ];
        let note = self.note.clone().map(|note| {
            div()
                .mt(above - below)
                .text_color(look.text_muted)
                .child(note)
        });
        let amount = div()
            .flex()
            .gap(px(8.))
            .child(
                div()
                    .flex_none()
                    .text_size(look.text_lg)
                    .weight(600.)
                    .leading(look.leading_tight)
                    .letter_spacing(look.tracking_tight, &look)
                    .text_color(look.text)
                    .child(self.value.clone()),
            )
            .children(note);
        let tip = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w(look.text_px(132.))
            .max_w(look.text_px(260.).min(self.room))
            .px(px(11.))
            .pt(px(8.))
            .pb(px(9.))
            .border_1()
            .border_color(look.border_strong)
            .rounded(look.radius_md)
            .bg(look.surface_overlay)
            .shadow(look.shadow_lg.clone())
            .font(look.interface.font(gpui_kit::FontWeight(400.)))
            .text_size(look.text_xs)
            .leading(look.leading_snug)
            .text_color(look.text_secondary)
            .child(div().text_color(look.text_muted).child(self.title.clone()))
            .child(amount)
            .children(list);
        measured("tip", tip).into_any_element()
    }
}

impl Element for Over {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: gpui_kit::Position::Absolute,
            inset: gpui_kit::Edges::all(px(0.).into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        chart: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut drawn = self.0.draw(window, cx);
        let free = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let laid_out = drawn.layout_as_root(free, window, cx);
        let Tip {
            at, room, depth, ..
        } = self.0;
        // It ends with the chart, so it never lies further down than the page goes.
        let down = depth.map_or(at.y, |depth| at.y.min(depth - laid_out.height));
        let origin = chart.origin + point(beside(at.x, laid_out.width, room), down);
        // What it lies in may be drawn whole, beyond what scrolls (`ui::sliding`).
        let bounds = window.sight();
        window.defer_draw(drawn, origin, LAYER, Some(ContentMask { bounds }));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_lies_on_the_side_with_room() {
        let at = |x: f32, room: f32| beside(px(x), px(150.), px(room));
        assert_eq!(at(100., 800.), px(124.));
        assert_eq!(at(700., 800.), px(526.), "before it");
        assert_eq!(
            at(130., 260.),
            px(55.),
            "over it, where neither side has room"
        );
        assert_eq!(at(10., 160.), px(0.));
        assert_eq!(at(150., 160.), px(10.));
    }
}
