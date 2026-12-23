//! What depends on the room it is given, as a page's container query does, drawn where that room is.
//! Whatever is laid out by itself begins at a whole pixel of the display, though its place may begin
//! between two of them, as what stands beside a sidebar an odd number of pixels wide does at 150%: the
//! rest of the way is room it keeps.
use super::Pass;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Div, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Point, Size, Style, Styled,
    Window, div, px, relative, size,
};

/// The place something is drawn at by itself.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// How large it is.
    pub size: Size<Pixels>,
    /// How far it begins into the whole pixel of the display that is drawn from.
    pub into: Point<Pixels>,
}

type Draws = Box<dyn FnOnce(Place, &mut Window, &mut App) -> AnyElement>;

pub struct Within {
    draws: Option<Draws>,
}

/// Fills what holds it with what `draws` makes of the room there.
pub fn within<E: IntoElement>(
    draws: impl FnOnce(Size<Pixels>, &mut Window, &mut App) -> E + 'static,
) -> Within {
    by_itself(move |place, window, cx| room_before(place.into).child(draws(place.size, window, cx)))
}

/// As `within`, for a view that may be drawn as it was: it keeps the room before its place itself
/// (`room_before`), which nothing around it can.
pub fn by_itself<E: IntoElement>(
    draws: impl FnOnce(Place, &mut Window, &mut App) -> E + 'static,
) -> Within {
    Within {
        draws: Some(Box::new(move |place, window, cx| {
            draws(place, window, cx).into_any_element()
        })),
    }
}

/// The corner of the display's pixel that `at` lies in, and how far into it that is.
pub fn in_pixel(at: Point<Pixels>, window: &Window) -> (Point<Pixels>, Point<Pixels>) {
    let scale = window.scale_factor();
    // What is a whole one but for the least of a float stays.
    let whole = at.map(|at| (at * scale + px(1. / 256.)).floor() / scale);
    (whole, at - whole)
}

/// The room before a place that begins `into` a pixel of the display, around what is drawn there.
pub fn room_before(into: Point<Pixels>) -> Div {
    div().flex().flex_col().size_full().pl(into.x).pt(into.y)
}

impl Element for Within {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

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
        let style = Style {
            size: size(relative(1.).into(), relative(1.).into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let draws = self.draws.take()?;
        let (whole, into) = in_pixel(bounds.origin, window);
        let place = Place {
            size: bounds.size,
            into,
        };
        let room = size(
            place.size.width + place.into.x,
            place.size.height + place.into.y,
        );
        let mut drawn = draws(place, window, cx);
        drawn.layout_as_root(room.map(AvailableSpace::Definite), window, cx);
        drawn.prepaint_at(whole, window, cx);
        Some(drawn)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        drawn: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(drawn) = drawn {
            drawn.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        testing::{place, stage},
        ui::measured,
    };
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn what_it_draws_fills_the_room_and_begins_where_that_does(cx: &mut TestAppContext) {
        let (_, cx) = stage(cx, |_, _| {
            let halves = within(|room, _, _| {
                let half = div().w(room.width / 2.).h_full();
                div().flex().size_full().child(measured("half", half))
            });
            let holds = div().w(px(200.)).h(px(100.)).child(halves);
            let around = div().pl(px(40.25)).pt(px(10.125));
            around.child(measured("holds", holds)).into_any_element()
        });
        let holds = place("holds", cx).expect("it shows");
        let half = place("half", cx).expect("it shows");
        assert_eq!(half.origin, holds.origin);
        assert_eq!((half.size.width, half.size.height), (px(100.), px(100.)));
    }
}
