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
}

impl ElementScale {
    /// Scales by `scale` around `origin`.
    fn around(origin: Point<ScaledPixels>, scale: f32) -> Self {
        Self {
            scale,
            offset: origin.map(|value| ScaledPixels(value.0 * (1.0 - scale))),
        }
    }

    /// This scale followed by `outer`.
    fn then(self, outer: Self) -> Self {
        Self {
            scale: self.scale * outer.scale,
            offset: outer.point(self.offset),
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
        ContentMask {
            bounds: self.bounds(mask.bounds),
        }
    }

    fn corners(&self, corners: Corners<ScaledPixels>) -> Corners<ScaledPixels> {
        corners.map(|radius| self.length(*radius))
    }

    /// A sprite's own matrix, then this scale.
    fn matrix(&self, matrix: TransformationMatrix) -> TransformationMatrix {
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
    /// hit testing stay where they are. Text and paths are drawn at the size they are shown at,
    /// rather than stretched. Scales inside one another multiply.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn with_scale<R>(
        &mut self,
        origin: Point<Pixels>,
        scale: f32,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let around = ElementScale::around(origin.scale(self.scale_factor()), scale);
        let outer = self.next_frame.scene.element_scale;
        self.next_frame.scene.element_scale = Some(match outer {
            Some(outer) => around.then(outer),
            None => around,
        });
        let result = f(self);
        self.next_frame.scene.element_scale = outer;
        result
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
    use crate::{Scene, size};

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
