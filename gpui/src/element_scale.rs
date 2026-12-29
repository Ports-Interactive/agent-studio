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

    /// Shows what it scales within `clip` alone, which is told as it was before.
    fn within(self, clip: Bounds<ScaledPixels>) -> Self {
        Self {
            clip: Some(clip),
            ..self
        }
    }

    /// This scale followed by `outer`.
    fn then(self, outer: Self) -> Self {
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

    fn bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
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
        Context, IntoElement, ParentElement, Render, Scene, Styled, canvas, div, fill, px, size,
    };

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
