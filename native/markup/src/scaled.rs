//! Something laid out as large as it is and drawn at another size, as a page's `transform: scale()` has it: a
//! window as a small picture, or a sample one looks at more closely. It is to be looked at and answers nothing:
//! where the pointer would find what is in it is where that was laid out.
use crate::paint::seen_from;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Point, Size, Style, Window, point, px,
    relative, size,
};
use std::rc::Rc;

/// As far beyond what is drawn anything of it lies, as its shadow does.
const BEYOND: Pixels = px(400.);

/// How something is seen in the box it is given: from where, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// Where its upper left corner is, from that of the box.
    pub at: Point<Pixels>,
    pub times: f32,
}

/// Told how large the box is and what it holds came to, and says how that is seen in it.
type Sees = Rc<dyn Fn(Size<Pixels>, Size<Pixels>, &mut Window, &mut App) -> Seen>;

/// How wide something is laid out for a box as wide as this, and how high where that is said.
type Lays = Box<dyn Fn(Size<Pixels>) -> (Pixels, Option<Pixels>)>;

pub struct Scaled {
    child: AnyElement,
    lays: Lays,
    sees: Sees,
}

/// Draws `child`, which is laid out in `laid`, as `sees` says once that is done and each part of it is where it lies.
/// It is cut by the box around it, which it fills.
pub fn scaled(
    child: impl IntoElement,
    laid: Size<Pixels>,
    sees: impl Fn(Size<Pixels>, &mut Window, &mut App) -> Seen + 'static,
) -> Scaled {
    Scaled {
        child: child.into_any_element(),
        lays: Box::new(move |_| (laid.width, Some(laid.height))),
        sees: Rc::new(move |room, _, window, cx| sees(room, window, cx)),
    }
}

/// Draws `child`, laid out `wide`, as wide as the box around it is, which cuts it: from `from` of it on, or with its
/// middle in the middle of the box where that says nothing.
pub fn fitted(child: impl IntoElement, wide: Pixels, from: Option<Pixels>) -> Scaled {
    Scaled {
        child: child.into_any_element(),
        lays: Box::new(move |_| (wide, None)),
        sees: Rc::new(move |room, own, _, _| {
            let times = room.width / own.width.max(px(1.));
            let top = match from {
                Some(from) => -from * times,
                None => (room.height - own.height * times) / 2.,
            };
            Seen {
                at: point(px(0.), top),
                times,
            }
        }),
    }
}

/// Draws `child` at `times` its size, laid out as wide as the box around it has room for then.
pub fn at_times(child: impl IntoElement, times: f32) -> Scaled {
    Scaled {
        child: child.into_any_element(),
        lays: Box::new(move |room| (room.width / times, None)),
        sees: Rc::new(move |_, _, _, _| Seen {
            at: point(px(0.), px(0.)),
            times,
        }),
    }
}

impl Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = Seen;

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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Seen {
        let (wide, high) = (self.lays)(bounds.size);
        let high = high.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite);
        let room = size(AvailableSpace::Definite(wide), high);
        let own = self.child.layout_as_root(room, window, cx);
        // All of it is drawn as it is, whatever shows of that once it has its size and its place.
        let all = Bounds {
            origin: bounds.origin,
            size: own,
        };
        window.with_mask_of_its_own(all.dilate(BEYOND), |window| {
            self.child.prepaint_at(bounds.origin, window, cx);
        });
        (self.sees)(bounds.size, own, window, cx)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        seen: &mut Seen,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Up to the nearest pixel of the display, as any box is cut.
        let scale = window.scale_factor();
        let whole = |side: Pixels| px((side.as_f32() * scale).round() / scale);
        let mask = Bounds::from_corners(
            point(whole(bounds.left()), whole(bounds.top())),
            point(whole(bounds.right()), whole(bounds.bottom())),
        );
        let (from, to, times) = (bounds.origin, bounds.origin + seen.at, seen.times);
        if times <= 0. {
            return;
        }
        #[cfg(feature = "rules")]
        let _picture = crate::rules::Picture::begins(mask, window);
        let before = move |at: Point<Pixels>| from + (at - to).map(|far| far / times);
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
            window.with_scale_between(from, to, times, |window| {
                seen_from(bounds, before, times, || self.child.paint(window, cx));
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        el::{El, el},
        motion::tests::{passes, window},
    };
    use gpui_kit::TestAppContext;

    /// The boxes that are painted of `color` as they show, each cut by what cuts it.
    fn painted(color: &str, window: &Window) -> Bounds<Pixels> {
        let color = crate::value::color(color, gpui_kit::black()).unwrap();
        let scale = window.scale_factor();
        let quads = window.painted_quads().into_iter();
        let own = quads.filter(|quad| quad.background.as_solid() == Some(color));
        let own = own.map(|quad| quad.bounds.intersect(&quad.content_mask.bounds));
        let all = own.reduce(|one, other| one.union(&other)).unwrap();
        all.map(|side| px(side.as_f32() / scale))
    }

    /// What is drawn smaller or larger than it is laid out fills the box it is in, whatever cuts that: a box with
    /// round corners cut it once more where it was laid out, so that a window drawn small ended in the middle.
    #[gpui_kit::test]
    fn what_is_drawn_small_fills_a_round_box(cx: &mut TestAppContext) {
        const BOX: &str = "width: 200px; height: 100px; overflow: hidden; border-radius: 12px";
        let whole = || el("div").style("width: 400px; height: 300px; background: #00ff00");
        let boxed = move |own: Scaled| -> El { el("div").style(BOX).put(own) };
        let cx = window(
            move || {
                let fits = fitted(whole(), px(400.), Some(px(20.)));
                let small = at_times(el("div").style("height: 90px; background: #0000ff"), 0.5);
                let large = scaled(
                    el("div").style("width: 50px; height: 50px; background: #ff0000"),
                    size(px(50.), px(50.)),
                    |room, _, _| Seen {
                        at: point(room.width / 2., px(0.)),
                        times: 1.5,
                    },
                );
                let all = el("div").child(boxed(fits)).child(boxed(small));
                all.child(boxed(large))
            },
            cx,
        );
        passes(cx, 0);
        let of = |x: f32, y: f32, wide: f32, high: f32| Bounds {
            origin: point(px(x), px(y)),
            size: size(px(wide), px(high)),
        };
        cx.update(|window, _| {
            // Half as large, and cut by the box.
            assert_eq!(painted("#00ff00", window), of(0., 0., 200., 100.));
            // As wide as the box at half its size.
            assert_eq!(painted("#0000ff", window), of(0., 100., 200., 45.));
            // From the middle of the box on.
            assert_eq!(painted("#ff0000", window), of(100., 200., 75., 75.));
        });
    }
}
