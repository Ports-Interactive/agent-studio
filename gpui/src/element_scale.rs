//! Draws elements larger or smaller than they are laid out, as CSS `scale` does: what is painted
//! changes size around a point, while layout and hit testing stay where they are.

use crate::{
    BackdropBlur, Bounds, ContentMask, Corners, GroupOpacity, MonochromeSprite, Pixels, Point,
    PolychromeSprite, Primitive, Quad, ScaledPixels, Shadow, SubpixelSprite, TransformationMatrix,
    Underline, Window, point,
};

/// A uniform scale followed by a translation, in device pixels: `point * scale + offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ElementScale {
    pub(crate) scale: f32,
    offset: Point<ScaledPixels>,
    /// Where what is scaled shows, which does not scale with it.
    clip: Option<Bounds<ScaledPixels>>,
}

impl ElementScale {
    /// As it was.
    pub(crate) const SAME: Self = Self {
        scale: 1.,
        offset: Point {
            x: ScaledPixels(0.),
            y: ScaledPixels(0.),
        },
        clip: None,
    };

    /// Scales by `scale` around `origin`.
    #[cfg(test)]
    pub(crate) fn around(origin: Point<ScaledPixels>, scale: f32) -> Self {
        Self::between(origin, origin, scale)
    }

    /// Scales by `scale` such that what lies at `from` shows at `to`.
    pub(crate) fn between(from: Point<ScaledPixels>, to: Point<ScaledPixels>, scale: f32) -> Self {
        Self {
            scale,
            offset: to - from.map(|value| ScaledPixels(value.0 * scale)),
            clip: None,
        }
    }

    /// What takes something from where `was` shows it to where `now` does, which lies `by` further where it was laid
    /// out: nothing where it shows as it did.
    pub(crate) fn change(
        was: Option<Self>,
        by: Point<ScaledPixels>,
        now: Option<Self>,
    ) -> Option<Self> {
        let of =
            |own: Option<Self>| own.map_or((1., Point::default()), |own| (own.scale, own.offset));
        let ((before, from), (scale, to)) = (of(was), of(now));
        let times = if before > 0. { scale / before } else { 1. };
        let offset = to + by.map(|by| ScaledPixels(by.0 * scale))
            - from.map(|at| ScaledPixels(at.0 * times));
        let same = (times - 1.).abs() < 1e-6 && offset.x.0.abs() < 1e-3 && offset.y.0.abs() < 1e-3;
        (!same).then_some(Self {
            scale: times,
            offset,
            clip: None,
        })
    }

    /// The same without what clips it, for what is painted beyond that.
    pub(crate) fn whole(self) -> Self {
        Self { clip: None, ..self }
    }

    /// Shows what it scales within `clip` alone, which is told as it was before.
    fn within(self, clip: Bounds<ScaledPixels>) -> Self {
        Self {
            clip: Some(clip),
            ..self
        }
    }

    /// This scale followed by `outer`.
    pub(crate) fn then(self, outer: Self) -> Self {
        Self {
            scale: self.scale * outer.scale,
            offset: outer.point(self.offset),
            clip: self
                .clip
                .map(|bounds| outer.mask(ContentMask { bounds }).bounds),
        }
    }

    fn length(&self, length: ScaledPixels) -> ScaledPixels {
        ScaledPixels(length.0 * self.scale)
    }

    pub(crate) fn point(&self, position: Point<ScaledPixels>) -> Point<ScaledPixels> {
        point(
            ScaledPixels(position.x.0 * self.scale + self.offset.x.0),
            ScaledPixels(position.y.0 * self.scale + self.offset.y.0),
        )
    }

    pub(crate) fn bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        Bounds {
            origin: self.point(bounds.origin),
            size: bounds.size.map(|length| self.length(length)),
        }
    }

    pub(crate) fn mask(&self, mask: ContentMask<ScaledPixels>) -> ContentMask<ScaledPixels> {
        let bounds = self.bounds(mask.bounds);
        ContentMask {
            bounds: self.clip.map_or(bounds, |clip| bounds.intersect(&clip)),
        }
    }

    fn corners(&self, corners: Corners<ScaledPixels>) -> Corners<ScaledPixels> {
        corners.map(|radius| self.length(*radius))
    }

    /// Where what was laid out at `bounds` shows, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn shows(&self, bounds: Bounds<Pixels>, scale_factor: f32) -> Bounds<Pixels> {
        let shown = self.bounds(bounds.scale(scale_factor));
        shown.map(|side| Pixels(side.0 / scale_factor))
    }

    /// The same for what has moved so far, and what it scales around with it.
    pub(crate) fn moved(self, by: Point<ScaledPixels>) -> Self {
        let clip = self.clip.map(|clip| clip + by);
        Self {
            offset: self.offset + by.map(|by| ScaledPixels(by.0 * (1. - self.scale))),
            clip,
            ..self
        }
    }

    /// What is painted `by` further.
    pub(crate) fn moves(by: Point<ScaledPixels>) -> Self {
        Self {
            offset: by,
            ..Self::SAME
        }
    }

    /// The same for what lies `by` further by now than as it was painted by this, and was taken `to` where it shows as
    /// it was.
    pub(crate) fn went(self, by: Point<ScaledPixels>, to: Self) -> Self {
        let lies = by.map(|by| ScaledPixels(by.0 * self.scale));
        Self {
            offset: self.offset - lies,
            ..self
        }
        .then(to)
    }

    /// A sprite's own matrix, then this scale.
    pub(crate) fn matrix(&self, matrix: TransformationMatrix) -> TransformationMatrix {
        let scale = self.scale;
        TransformationMatrix {
            rotation_scale: matrix
                .rotation_scale
                .map(|row| row.map(|value| value * scale)),
            translation: [
                matrix.translation[0] * scale + self.offset.x.0,
                matrix.translation[1] * scale + self.offset.y.0,
            ],
        }
    }

    /// How far a path moves, in the units it is drawn in, before it is binned at `scale_factor`
    /// times this scale.
    pub(crate) fn path_offset(&self, scale_factor: f32) -> Point<Pixels> {
        self.offset
            .map(|value| Pixels(value.0 / (scale_factor * self.scale)))
    }

    /// The primitive as it is drawn. Glyphs and paths are placed and sized for the scale where
    /// they are painted, and what the platform composites itself keeps its size.
    pub(crate) fn apply(&self, primitive: Primitive) -> Primitive {
        match primitive {
            Primitive::Shadow(shadow) => Primitive::Shadow(Shadow {
                blur_radius: self.length(shadow.blur_radius),
                bounds: self.bounds(shadow.bounds),
                corner_radii: self.corners(shadow.corner_radii),
                content_mask: self.mask(shadow.content_mask),
                shape_bounds: self.bounds(shadow.shape_bounds),
                shape_corner_radii: self.corners(shadow.shape_corner_radii),
                cut_bounds: self.bounds(shadow.cut_bounds),
                cut_corner_radii: self.corners(shadow.cut_corner_radii),
                ..shadow
            }),
            Primitive::Quad(quad) => Primitive::Quad(Quad {
                bounds: self.bounds(quad.bounds),
                content_mask: self.mask(quad.content_mask),
                corner_radii: self.corners(quad.corner_radii),
                border_widths: quad.border_widths.map(|width| self.length(*width)),
                ..quad
            }),
            Primitive::Underline(underline) => Primitive::Underline(Underline {
                bounds: self.bounds(underline.bounds),
                content_mask: self.mask(underline.content_mask),
                thickness: self.length(underline.thickness),
                ..underline
            }),
            Primitive::MonochromeSprite(sprite) => Primitive::MonochromeSprite(MonochromeSprite {
                content_mask: self.mask(sprite.content_mask),
                transformation: self.matrix(sprite.transformation),
                ..sprite
            }),
            Primitive::SubpixelSprite(sprite) => Primitive::SubpixelSprite(SubpixelSprite {
                content_mask: self.mask(sprite.content_mask),
                transformation: self.matrix(sprite.transformation),
                ..sprite
            }),
            Primitive::PolychromeSprite(sprite) => Primitive::PolychromeSprite(PolychromeSprite {
                bounds: self.bounds(sprite.bounds),
                content_mask: self.mask(sprite.content_mask),
                corner_radii: self.corners(sprite.corner_radii),
                ..sprite
            }),
            Primitive::BackdropBlur(blur) => Primitive::BackdropBlur(BackdropBlur {
                sigma: blur.sigma * self.scale,
                bounds: self.bounds(blur.bounds),
                content_mask: self.mask(blur.content_mask),
                corner_radii: self.corners(blur.corner_radii),
                ..blur
            }),
            Primitive::GroupOpacity(edge) => Primitive::GroupOpacity(GroupOpacity {
                bounds: self.bounds(edge.bounds),
                content_mask: self.mask(edge.content_mask),
                ..edge
            }),
            primitive => primitive,
        }
    }
}

impl Window {
    /// Paints what `f` paints scaled by `scale` around `origin`, as CSS `scale` does: layout and
    /// hit testing stay where they are, and so does what clips it. Text and paths are drawn at the size
    /// they are shown at, rather than stretched. Scales inside one another multiply.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn with_scale<R>(
        &mut self,
        origin: Point<Pixels>,
        scale: f32,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.with_scale_between(origin, origin, scale, f)
    }

    /// The same with what was laid out at `from` shown at `to`, as CSS `transform` has it: what is looked at from
    /// elsewhere needs not be laid out anew for that.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn with_scale_between<R>(
        &mut self,
        from: Point<Pixels>,
        to: Point<Pixels>,
        scale: f32,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let clip = self.snapped_content_mask().bounds;
        let [here, there] = [from, to].map(|at| at.scale(self.scale_factor()));
        let around = ElementScale::between(here, there, scale).within(clip);
        // What clips it, told as what of it that leaves.
        let mask = self.content_mask().bounds;
        let before = |at: Point<Pixels>| from + (at - to).map(|far| far / scale);
        let mask = match scale > 0. {
            true => Bounds::from_corners(before(mask.origin), before(mask.bottom_right())),
            false => mask,
        };
        self.content_mask_stack.push(ContentMask { bounds: mask });
        let outer = self.next_frame.scene.element_scale;
        self.next_frame.scene.element_scale = Some(match outer {
            Some(outer) => around.then(outer),
            None => around,
        });
        let result = f(self);
        self.next_frame.scene.element_scale = outer;
        self.content_mask_stack.pop();
        result
    }

    /// Prepaints in `f` what is painted at another size or place than it is laid out at
    /// ([`Self::with_scale_between`]), clipped by `bounds` alone: what clips it as it is painted does not lie
    /// where it is laid out.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn with_mask_of_its_own<R>(
        &mut self,
        bounds: Bounds<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_prepaint();
        self.content_mask_stack.push(ContentMask { bounds });
        let result = f(self);
        self.content_mask_stack.pop();
        result
    }

    /// How many times as large what is painted now shows as it was laid out.
    pub fn painted_scale(&self) -> f32 {
        let scale = self.next_frame.scene.element_scale;
        scale.map_or(1., |scale| scale.scale)
    }

    /// Runs `f` with what it paints taken as it is: already placed and sized for the scale.
    pub(crate) fn without_scale<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let scale = self.next_frame.scene.element_scale.take();
        let result = f(self);
        self.next_frame.scene.element_scale = scale;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AnyElement, App, AppContext as _, Context, Element, ElementId, Entity, GlobalElementId,
        Hsla, InspectorElementId, IntoElement, LayoutId, ParentElement, Render, Scene,
        StyleRefinement, Styled, VisualTestContext, canvas, div, fill, px, size,
    };
    use std::{cell::Cell, rc::Rc};

    /// How far to the right something is seen, and how large.
    type Seen = Rc<Cell<(f32, f32)>>;

    struct Boxes(Rc<Cell<usize>>);

    impl Render for Boxes {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.set(self.0.get() + 1);
            let draws = |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                for (left, color) in [(0., crate::red()), (100., crate::blue())] {
                    let origin = bounds.origin + point(px(left), px(0.));
                    window.paint_quad(fill(Bounds::new(origin, size(px(10.), px(10.))), color));
                }
            };
            canvas(|_, _, _| {}, draws).size_full()
        }
    }

    /// Shows its child so far to the right and so large.
    struct Looks(AnyElement, Seen);

    impl Element for Looks {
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
            (self.0.request_layout(window, cx), ())
        }

        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            bounds: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            window.with_mask_of_its_own(bounds, |window| self.0.prepaint(window, cx));
        }

        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            bounds: Bounds<Pixels>,
            _: &mut (),
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            let ((left, times), from) = (self.1.get(), bounds.origin);
            let to = from + point(px(left), px(0.));
            window.with_scale_between(from, to, times, |window| self.0.paint(window, cx));
        }
    }

    /// The boxes that show: the color of each, where it begins and how wide it is.
    fn shown(cx: &mut VisualTestContext) -> Vec<(Hsla, f32, f32)> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let quads = window.painted_quads().into_iter();
            let quads = quads.map(|own| {
                let color = own.background.as_solid().unwrap();
                let (left, wide) = (own.bounds.origin.x.0, own.bounds.size.width.0);
                (color, left / scale, wide / scale)
            });
            quads.collect()
        })
    }

    fn device(x: f32, y: f32) -> Point<ScaledPixels> {
        point(ScaledPixels(x), ScaledPixels(y))
    }

    fn quad(x: f32, y: f32, side: f32) -> Quad {
        let bounds = Bounds {
            origin: device(x, y),
            size: size(ScaledPixels(side), ScaledPixels(side)),
        };
        Quad {
            bounds,
            content_mask: ContentMask { bounds },
            corner_radii: Corners::all(ScaledPixels(4.)),
            ..Default::default()
        }
    }

    #[test]
    fn scales_around_a_point_and_inside_another_scale() {
        let half = ElementScale::around(device(10., 20.), 0.5);
        assert_eq!(half.point(device(10., 20.)), device(10., 20.));
        assert_eq!(half.point(device(20., 40.)), device(15., 30.));
        let twice = ElementScale::around(device(0., 0.), 2.);
        assert_eq!(half.then(twice).point(device(20., 40.)), device(30., 60.));
    }

    #[test]
    fn what_lies_at_one_place_shows_at_another() {
        let twice = ElementScale::between(device(10., 20.), device(100., 0.), 2.);
        assert_eq!(twice.point(device(10., 20.)), device(100., 0.));
        assert_eq!(twice.point(device(15., 30.)), device(110., 20.));
        let same = ElementScale::between(device(10., 20.), device(4., 8.), 1.);
        assert_eq!(same.point(device(10., 20.)), device(4., 8.));
    }

    #[test]
    fn what_clips_it_stays_where_it_is() {
        let at = |x: f32, y: f32, side: f32| Bounds {
            origin: device(x, y),
            size: size(ScaledPixels(side), ScaledPixels(side)),
        };
        let mask = |scale: ElementScale, bounds| scale.mask(ContentMask { bounds }).bounds;
        let twice = ElementScale::around(device(0., 0.), 2.).within(at(0., 0., 50.));
        assert_eq!(mask(twice, at(10., 10., 10.)), at(20., 20., 20.));
        assert_eq!(mask(twice, at(20., 20., 90.)), at(40., 40., 10.));
        // In another one it is where that shows it.
        let half = ElementScale::around(device(0., 0.), 0.5);
        assert_eq!(mask(twice.then(half), at(0., 0., 90.)), at(0., 0., 25.));
    }

    #[test]
    fn what_was_drawn_goes_to_where_another_scale_shows_it() {
        let half = ElementScale::between(device(0., 0.), device(20., 10.), 0.5);
        let twice = ElementScale::between(device(0., 0.), device(-30., 4.), 2.);
        let none = Point::default();
        let to = |was, by, now| ElementScale::change(was, by, now).unwrap();
        for at in [device(0., 0.), device(100., 40.)] {
            assert_eq!(
                to(Some(half), none, Some(twice)).point(half.point(at)),
                twice.point(at)
            );
            assert_eq!(to(Some(half), none, None).point(half.point(at)), at);
            assert_eq!(to(None, none, Some(half)).point(at), half.point(at));
            // It lies further by then.
            let (by, further) = (device(6., 2.), at + device(6., 2.));
            assert_eq!(
                to(Some(half), by, Some(twice)).point(half.point(at)),
                twice.point(further)
            );
        }
        assert_eq!(ElementScale::change(Some(half), none, Some(half)), None);
        assert_eq!(ElementScale::change(None, none, None), None);
    }

    /// A kept view that is drawn whole is seen at any size and from anywhere as it was drawn, with what lay out of
    /// sight then.
    #[crate::test]
    fn a_view_is_seen_at_another_size_as_it_was_drawn(cx: &mut crate::TestAppContext) {
        struct Floor(Entity<Boxes>, Seen);

        impl Render for Floor {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let style = StyleRefinement::default().w(px(200.)).h(px(20.));
                let own = self.0.clone().cached_while(style, 1).stretches();
                let looks = Looks(own.into_any_element(), self.1.clone());
                div().w(px(50.)).h(px(20.)).overflow_hidden().child(looks)
            }
        }

        let (drawn, seen): (Rc<Cell<usize>>, Seen) = (Rc::default(), Rc::new(Cell::new((0., 1.))));
        let (count, looks) = (drawn.clone(), seen.clone());
        let (floor, cx) = cx.add_window_view(|_, cx| Floor(cx.new(|_| Boxes(count)), looks));
        let mut shows = |left: f32, times: f32| -> Vec<(Hsla, f32, f32)> {
            seen.set((left, times));
            floor.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            shown(cx)
        };
        assert_eq!(shows(0., 1.), [(crate::red(), 0., 10.)]);
        // What was out of sight comes into it.
        assert_eq!(shows(-90., 1.), [(crate::blue(), 10., 10.)]);
        assert_eq!(shows(4., 2.), [(crate::red(), 4., 20.)]);
        assert_eq!(
            shows(0., 0.25),
            [(crate::red(), 0., 2.5), (crate::blue(), 25., 2.5)]
        );
        assert_eq!(shows(0., 1.), [(crate::red(), 0., 10.)]);
        assert_eq!(drawn.get(), 1, "it was drawn once");
    }

    /// One within it is taken over as it is drawn anew, and shows as far as it does by then, though it is seen where and
    /// as large as before.
    #[crate::test]
    fn what_is_within_a_view_shows_as_far_as_that(cx: &mut crate::TestAppContext) {
        struct Holds(Entity<Boxes>);

        impl Render for Holds {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let style = StyleRefinement::default().w(px(200.)).h(px(20.));
                div()
                    .size_full()
                    .child(self.0.clone().cached_while(style, 1))
            }
        }

        struct Floor {
            holds: Entity<Holds>,
            of: u64,
            wide: f32,
            seen: Seen,
        }

        impl Render for Floor {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let style = StyleRefinement::default().w(px(200.)).h(px(20.));
                let own = self.holds.clone().cached_while(style, self.of).stretches();
                let looks = Looks(own.into_any_element(), self.seen.clone());
                let clips = div().w(px(self.wide)).h(px(20.));
                clips.overflow_hidden().child(looks)
            }
        }

        let (drawn, seen): (Rc<Cell<usize>>, Seen) = (Rc::default(), Rc::new(Cell::new((0., 1.))));
        let (count, looks) = (drawn.clone(), seen.clone());
        let (floor, cx) = cx.add_window_view(|_, cx| {
            let boxes = cx.new(|_| Boxes(count));
            Floor {
                holds: cx.new(|_| Holds(boxes)),
                of: 1,
                wide: 50.,
                seen: looks,
            }
        });
        let mut shows = |wide: f32, times: f32| {
            seen.set((0., times));
            floor.update(cx, |floor, cx| {
                (floor.wide, floor.of) = (wide, floor.of + 1);
                cx.notify();
            });
            cx.run_until_parked();
            shown(cx)
        };
        let [red, blue] = [(crate::red(), 0.), (crate::blue(), 100.)]
            .map(|(color, left)| move |times: f32| (color, left * times, 10. * times));
        assert_eq!(shows(50., 1.), [red(1.)]);
        assert_eq!(shows(150., 1.), [red(1.), blue(1.)]);
        assert_eq!(shows(150., 0.5), [red(0.5), blue(0.5)]);
        assert_eq!(shows(30., 0.5), [red(0.5)]);
        assert_eq!(shows(150., 0.5), [red(0.5), blue(0.5)]);
        assert_eq!(drawn.get(), 1, "it was drawn once");
    }

    /// It shows as far as there is room for it, though nothing but that is another: it is as it was drawn, and seen from
    /// where it was.
    #[crate::test]
    fn what_is_seen_shows_as_far_as_there_is_room(cx: &mut crate::TestAppContext) {
        struct Floor(Entity<Boxes>, Seen, f32);

        impl Render for Floor {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let style = StyleRefinement::default().w(px(200.)).h(px(20.));
                let own = self.0.clone().cached_while(style, 1).stretches();
                let looks = Looks(own.into_any_element(), self.1.clone());
                let clips = div().w(px(self.2)).h(px(20.));
                clips.overflow_hidden().child(looks)
            }
        }

        for times in [1., 0.5, 2.] {
            let drawn: Rc<Cell<usize>> = Rc::default();
            let (count, seen) = (drawn.clone(), Rc::new(Cell::new((0., times))));
            let (floor, cx) =
                cx.add_window_view(|_, cx| Floor(cx.new(|_| Boxes(count)), seen, 30.));
            let mut shows = |wide: f32| {
                floor.update(cx, |floor, cx| {
                    floor.2 = wide;
                    cx.notify();
                });
                cx.run_until_parked();
                shown(cx)
            };
            let red = (crate::red(), 0., 10. * times);
            let blue = (crate::blue(), 100. * times, 10. * times);
            assert_eq!(shows(30.), [red]);
            assert_eq!(shows(250.), [red, blue], "{times}");
            assert_eq!(shows(40.), [red], "{times}");
            assert_eq!(shows(260.), [red, blue]);
            assert_eq!(drawn.get(), 1, "it was drawn once");
        }
    }

    /// What is seen at another size goes along with a view that slides, once, whichever of them holds the other: it is
    /// still there as that is drawn anew.
    #[crate::test]
    fn what_is_seen_smaller_goes_along_with_what_slides(cx: &mut crate::TestAppContext) {
        fn seen_at(own: AnyElement, times: f32) -> AnyElement {
            Looks(own, Rc::new(Cell::new((0., times)))).into_any_element()
        }

        struct Holds(Entity<Boxes>, f32);

        impl Render for Holds {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let style = StyleRefinement::default().w(px(200.)).h(px(20.));
                let own = self.0.clone().cached_while(style, 1).into_any_element();
                match self.1 {
                    1. => own,
                    times => seen_at(own, times),
                }
            }
        }

        struct Page {
            holds: Entity<Holds>,
            of: u64,
            left: f32,
            times: f32,
            /// It is seen in one place wherever it lies.
            stays: bool,
        }

        impl Render for Page {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let style = StyleRefinement::default().w(px(200.)).h(px(20.));
                let own = self.holds.clone().cached_while(style, self.of).slides();
                let by = if self.stays { 80. - self.left } else { 0. };
                let own = match (self.times, by) {
                    (1., 0.) => own.into_any_element(),
                    seen => {
                        let seen = Rc::new(Cell::new((by, seen.0)));
                        Looks(own.into_any_element(), seen).into_any_element()
                    }
                };
                div().size_full().pl(px(self.left)).child(own)
            }
        }

        let nested = [(1., 0.5), (0.5, 1.), (0.5, 0.5), (2., 0.5)];
        let nested = nested.map(|own| [(own, false), (own, true)]);
        for ((around, within), stays) in nested.into_iter().flatten() {
            let (page, cx) = cx.add_window_view(|_, cx| {
                let boxes = cx.new(|_| Boxes(Rc::default()));
                Page {
                    holds: cx.new(|_| Holds(boxes, within)),
                    of: 1,
                    left: 0.,
                    times: around,
                    stays,
                }
            });
            let mut shows = |left: f32, of: u64| {
                page.update(cx, |page, cx| {
                    (page.left, page.of) = (left, of);
                    cx.notify();
                });
                cx.run_until_parked();
                shown(cx)
            };
            let times = around * within;
            let at = |left: f32| {
                let left = if stays { 80. } else { left };
                let blue = (crate::blue(), left + 100. * times, 10. * times);
                [(crate::red(), left, 10. * times), blue]
            };
            for (left, of) in [(0., 1), (20., 1), (20., 2), (34., 2), (12., 2), (12., 3)] {
                let of_these = format!("{left} {of}: {around} {within} {stays}");
                assert_eq!(shows(left, of), at(left), "{of_these}");
            }
        }
    }

    #[crate::test]
    fn what_is_painted_larger_is_cut_as_what_it_is_in(cx: &mut crate::TestAppContext) {
        struct Larger;

        impl Render for Larger {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let draws = canvas(
                    |_, _, _| {},
                    |bounds, _, window, _| {
                        window.with_scale(bounds.origin, 4., |window| {
                            assert_eq!(window.painted_scale(), 4.);
                            assert_eq!(window.content_mask().bounds.size, size(px(25.), px(10.)));
                            window.paint_quad(fill(bounds, crate::red()));
                        });
                        assert_eq!(window.painted_scale(), 1.);
                    },
                );
                let clips = div().w(px(100.)).h(px(40.)).overflow_hidden();
                clips.child(draws.w(px(100.)).h(px(40.)))
            }
        }

        let (_, cx) = cx.add_window_view(|_, _| Larger);
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        let [quad] = quads.as_slice() else {
            panic!("it paints one box");
        };
        assert_eq!(quad.bounds.size.width.0, 400. * scale);
        assert_eq!(quad.content_mask.bounds.size.width.0, 100. * scale);
        assert_eq!(quad.content_mask.bounds.size.height.0, 40. * scale);
    }

    #[test]
    fn a_scene_scales_what_is_painted_once_even_when_it_is_drawn_again() {
        let mut scene = Scene::default();
        scene.element_scale = Some(ElementScale::around(device(50., 50.), 0.5));
        scene.insert_primitive(quad(40., 40., 20.));
        scene.element_scale = None;
        scene.insert_primitive(quad(0., 0., 20.));
        scene.finish();
        let drawn = |scene: &Scene| {
            let mut quads: Vec<_> = scene.quads.iter().map(|quad| quad.bounds).collect();
            quads.sort_by(|a, b| a.origin.x.0.total_cmp(&b.origin.x.0));
            quads
        };
        let expected = vec![quad(0., 0., 20.).bounds, quad(45., 45., 10.).bounds];
        assert_eq!(drawn(&scene), expected);
        assert!(
            scene
                .quads
                .iter()
                .any(|quad| quad.corner_radii == Corners::all(ScaledPixels(2.)))
        );

        // A view that did not change replays the last frame's primitives, scaled already, also
        // while the element it is in is still scaled.
        let mut next = Scene::default();
        next.element_scale = Some(ElementScale::around(device(50., 50.), 0.5));
        next.replay(0..2, &scene);
        next.finish();
        assert_eq!(drawn(&next), expected);
    }
}
