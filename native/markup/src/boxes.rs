//! Many small boxes with nothing in them, as the square for each test of a run: items of the element they stand in, laid
//! out by the engine as any are, and painted as one element. Each as an element of its own takes some 20 µs of every
//! frame that draws it, by which 400 of them cost two frames.
use crate::{
    el::{changed, stands_as},
    motion::{Now, in_pulse, rests, shown},
    page::{around, stirred},
    paint,
};
use gpui_kit::{
    App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Length, Pixels,
    Refineable, Style, Window, relative, size,
};

/// The boxes, each as the sign at its number in `kinds` writes it.
pub(crate) struct Boxes {
    pub kinds: &'static [&'static str],
    pub each: Vec<u8>,
}

pub(crate) struct Laid {
    /// What each kind shows now.
    looks: Vec<Now>,
    ids: Vec<LayoutId>,
}

impl Element for Boxes {
    type RequestLayoutState = Laid;
    type PrepaintState = Vec<Bounds<Pixels>>;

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
    ) -> (LayoutId, Laid) {
        let around = around();
        let path = around
            .as_ref()
            .map_or(0, |around| stirred(around.path, u64::MAX));
        let kinds = self.kinds.iter().enumerate();
        let looks: Vec<Now> = kinds
            .map(|(at, sign)| {
                let own = stands_as(std::slice::from_ref(sign), window, cx);
                let path = stirred(path, at as u64);
                // One of which there is none has nothing to glide, and has to be known for when there is.
                match self.each.contains(&(at as u8)) {
                    true => shown(path, &own, window, cx),
                    false => rests(path, &own, window, cx),
                }
            })
            .collect();
        let styles: Vec<Style> = looks
            .iter()
            .map(|own| {
                let mut style = Style::default();
                style.refine(&own.computed.style);
                style
            })
            .collect();
        let each = self
            .each
            .iter()
            .filter_map(|kind| styles.get(usize::from(*kind)));
        let ids: Vec<LayoutId> = each
            .map(|style| window.request_layout(style.clone(), [], cx))
            .collect();
        // As the element they stand in has its items stand, without its own room and place.
        let mut style = Style::default();
        if let Some(around) = &around {
            let own = &around.computed().style;
            (style.display, style.flex_wrap) = (
                own.display.unwrap_or_default(),
                own.flex_wrap.unwrap_or_default(),
            );
            style.gap.refine(&own.gap);
        }
        style.size = size(relative(1.).into(), Length::Auto);
        let layout = window.request_layout(style, ids.iter().copied(), cx);
        (layout, Laid { looks, ids })
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        laid: &mut Laid,
        window: &mut Window,
        _: &mut App,
    ) -> Vec<Bounds<Pixels>> {
        let ids = laid.ids.iter();
        ids.map(|id| window.layout_bounds(*id)).collect()
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        laid: &mut Laid,
        lie: &mut Vec<Bounds<Pixels>>,
        window: &mut Window,
        _: &mut App,
    ) {
        for (kind, bounds) in self.each.iter().zip(lie) {
            let Some(own) = laid.looks.get(usize::from(*kind)) else {
                continue;
            };
            in_pulse(own.pulse, || {
                changed(&own.computed, *bounds, true, window, |window| {
                    paint::beneath(&own.computed, *bounds, window);
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        El, el,
        motion::tests::{passes, window},
    };
    use gpui_kit::{Hsla, Rgba, TestAppContext, VisualTestContext};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    const KINDS: [&str; 3] = ["i", "i.ok", "i.bad"];

    /// What the window draws, box by box.
    fn drawn(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| {
            let scene = window.rendered_scene();
            let boxes = scene.quads.iter().map(|own| {
                let (round, color) = (&own.corner_radii, &own.background);
                format!("{:?} {round:?} {color:?}", own.bounds)
            });
            let shadows = scene
                .shadows
                .iter()
                .map(|own| format!("{:?} {:?}", own.bounds, own.color));
            boxes.chain(shadows).collect()
        })
    }

    /// At every scale of a display and in any room, and so does what is below them.
    #[gpui_kit::test]
    fn boxes_stand_and_look_as_elements_of_their_own(cx: &mut TestAppContext) {
        gpui_kit::use_browser_layout();
        let shows = Rc::new(RefCell::new((true, 0, String::new())));
        let now = shows.clone();
        let cx = window(
            move || {
                let (are_elements, count, style) = &*now.borrow();
                let kinds = (0..*count).map(|at| at * 7 % 3);
                let wall = el("div.wall").style(style);
                let wall = match are_elements {
                    true => wall.children(kinds.map(|at| el(KINDS[at]))),
                    false => wall.boxes(&KINDS, kinds.map(|at| at as u8).collect()),
                };
                el("div").child(wall).child(el("div.rests"))
            },
            cx,
        );
        let handle = cx.update(|window, _| window.window_handle());
        for scale in [1., 1.25, 1.5, 2.] {
            cx.simulate_window_scale_factor_change(handle, scale);
            for (wide, gap) in [
                (203., "3px"),
                (316., "2.66667px"),
                (416.9896, "3px"),
                (97.3, "2.66667px 3.2px"),
            ] {
                for count in [0, 1, 60, 330] {
                    let style = format!("max-width: {wide}px; gap: {gap}; padding: 6px 0 2px");
                    *shows.borrow_mut() = (true, count, style.clone());
                    passes(cx, 1000);
                    let each = drawn(cx);
                    assert!(each.len() > count, "{}", each.len());
                    shows.borrow_mut().0 = false;
                    passes(cx, 1000);
                    assert!(drawn(cx) == each, "{count} with {style} at {scale}");
                }
            }
        }
    }

    /// The color of the box drawn first, as its red, green and blue.
    fn first(cx: &mut VisualTestContext) -> [u8; 3] {
        cx.update(|window, _| {
            let color = window.rendered_scene().quads[0].background.as_solid();
            let own = Rgba::from(color.map_or(gpui_kit::transparent_black(), Hsla::from));
            [own.r, own.g, own.b].map(|own| (own * 255.).round() as u8)
        })
    }

    /// Draws boxes of these kinds while they go on and once they are over.
    fn goes_over<'a>(
        [goes, over]: [&'static [u8]; 2],
        cx: &'a mut TestAppContext,
    ) -> (Rc<Cell<bool>>, &'a mut VisualTestContext) {
        let is_over = Rc::new(Cell::new(false));
        let now = is_over.clone();
        let shows = move || -> El {
            let each = if now.get() { over } else { goes };
            let wall = el("div.wall").class_if(!now.get(), "going");
            wall.boxes(&KINDS, each.to_vec())
        };
        let cx = window(shows, cx);
        passes(cx, 0);
        (is_over, cx)
    }

    #[gpui_kit::test]
    fn boxes_of_a_kind_glide_as_one(cx: &mut TestAppContext) {
        let (is_over, cx) = goes_over([&[1, 0], &[1, 1]], cx);
        assert_eq!(first(cx), [0, 0, 255]);
        is_over.set(true);
        passes(cx, 0);
        passes(cx, 50);
        let [_, green, blue] = first(cx);
        assert!((100..156).contains(&green) && (100..156).contains(&blue));
        passes(cx, 60);
        assert_eq!(first(cx), [0, 255, 0]);
    }

    /// How many draw the window again with the next frame.
    fn asks(cx: &mut VisualTestContext) -> usize {
        passes(cx, 10);
        cx.update(|window, cx| window.simulate_next_frame(cx))
    }

    #[gpui_kit::test]
    fn a_kind_there_is_none_of_moves_nothing(cx: &mut TestAppContext) {
        let (is_over, cx) = goes_over([&[2, 0], &[2, 2]], cx);
        is_over.set(true);
        passes(cx, 0);
        assert_eq!(asks(cx), 0, "no box glides");
    }

    /// One of a kind that none was of before glides from what that would have been.
    #[gpui_kit::test]
    fn the_first_of_a_kind_glides_with_what_it_is_in(cx: &mut TestAppContext) {
        let (is_over, cx) = goes_over([&[0], &[1]], cx);
        is_over.set(true);
        passes(cx, 0);
        passes(cx, 50);
        let [_, green, blue] = first(cx);
        assert!((100..156).contains(&green) && (100..156).contains(&blue));
        assert!(asks(cx) > 0);
    }
}
