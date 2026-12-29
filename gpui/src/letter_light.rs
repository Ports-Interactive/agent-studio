//! Colors letters by where they stand in a light, as CSS does with a gradient that text cuts out
//! (`background-clip: text`). One that moves passes over them, and one that fades has them come and go,
//! without anything being drawn again: the scene colors its letters before each present, as it moves its
//! marks. A letter has the one color of its middle, since a light is many letters wide.

use crate::{
    Bounds, Hsla, Pixels, Rgba, ScaledPixels, SpriteAnimationId, Window,
    element_scale::ElementScale,
};
use gpui_scheduler::Instant;
use smallvec::SmallVec;
use std::{rc::Rc, time::Duration};

/// A light over letters, from left to right.
#[derive(Clone, Debug, Default)]
pub struct LetterLight {
    /// Its colors, each with how far from where the light begins it stands, in that order. What lies
    /// before the first and after the last has their color.
    pub colors: SmallVec<[(Hsla, Pixels); 6]>,
    /// How it moves, if it does.
    pub passes: Option<LightPasses>,
    /// How much of its letters shows a while after that moment, if they come and go: they do so in step
    /// with a mark that follows the same (`TimedTransformation::following`).
    pub fades: Option<(Instant, fn(Duration) -> f32)>,
}

/// How a light moves, again and again, by the clock that all that moves in the app goes by.
#[derive(Clone, Debug)]
pub struct LightPasses {
    /// How long it takes until it begins anew.
    pub period: Duration,
    /// How far to the right it is by then, each with the share of the period that has passed, in that
    /// order. It goes evenly from one to the next.
    pub places: SmallVec<[(f32, Pixels); 4]>,
    /// How long the window may wait between two of its frames while nothing else needs one.
    pub min_frame_interval: Duration,
}

impl LightPasses {
    /// How far to the right the light is once so much has passed.
    fn at(&self, elapsed: Duration) -> Pixels {
        let period = self.period.as_secs_f64();
        let passed = match period > 0. {
            true => (elapsed.as_secs_f64() % period / period) as f32,
            false => 0.,
        };
        let after = self.places.iter().position(|(share, _)| *share > passed);
        match after {
            Some(0) => self.places[0].1,
            Some(after) => {
                let ((from, a), (to, b)) = (self.places[after - 1], self.places[after]);
                a + (b - a) * ((passed - from) / (to - from))
            }
            None => self.places.last().map(|own| own.1).unwrap_or_default(),
        }
    }
}

/// A light as a scene has it, in the pixels of the display.
#[derive(Clone, Debug)]
pub(crate) struct SceneLight {
    colors: SmallVec<[(Rgba, f32); 6]>,
    passes: Option<Rc<LightPasses>>,
    fades: Option<(Instant, fn(Duration) -> f32)>,
    /// When the clock began that it goes by.
    epoch: Instant,
    /// Where it begins, but for how far it has moved.
    pub(crate) from: ScaledPixels,
    /// How many pixels of the display one of the window's is wide there.
    scale: f32,
    /// How much of the letters shows.
    opacity: f32,
    /// Whether any letter in it shows.
    pub(crate) shows: bool,
}

/// How a light is at a moment: how far to the right, in pixels of the window, and how much of its letters
/// shows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LightAt {
    moved: f32,
    shows: f32,
}

impl SceneLight {
    /// Whether its letters change by themselves.
    pub(crate) fn changes(&self) -> bool {
        self.passes.is_some() || self.fades.is_some()
    }

    pub(crate) fn min_frame_interval(&self) -> Option<Duration> {
        /// What comes and goes is seen to do that by as many steps.
        const FADES: Duration = Duration::from_nanos(1_000_000_000 / 60);
        let passes = self.passes.as_ref().map(|passes| passes.min_frame_interval);
        let fades = self.fades.map(|_| FADES);
        passes.into_iter().chain(fades).min().filter(|_| self.shows)
    }

    /// Has it lie where another scale shows it, over letters that are stretched to that.
    pub(crate) fn stretch(&mut self, to: &ElementScale) {
        self.from = to.point(crate::point(self.from, ScaledPixels::default())).x;
        self.scale *= to.scale;
    }

    /// How it is once so much has passed.
    pub(crate) fn at(&self, elapsed: Duration) -> LightAt {
        let passes = self.passes.as_ref();
        LightAt {
            moved: passes.map_or(0., |passes| passes.at(elapsed).0),
            shows: self.fades.map_or(1., |(began, shows)| {
                shows((self.epoch + elapsed).saturating_duration_since(began))
            }),
        }
    }

    /// The color of a letter there, with the light as it is `now`.
    pub(crate) fn color(&self, letter: &Bounds<ScaledPixels>, now: LightAt) -> Hsla {
        let middle = letter.origin.x.0 + letter.size.width.0 / 2.;
        let at = (middle - self.from.0) / self.scale - now.moved;
        let after = self.colors.iter().position(|(_, place)| *place > at);
        let color = match after {
            Some(0) => self.colors[0].0,
            Some(after) => {
                let ((from, a), (to, b)) = (self.colors[after - 1], self.colors[after]);
                let share = (at - a) / (b - a);
                let mixed = |from: f32, to: f32| from + (to - from) * share;
                Rgba {
                    r: mixed(from.r, to.r),
                    g: mixed(from.g, to.g),
                    b: mixed(from.b, to.b),
                    a: mixed(from.a, to.a),
                }
            }
            None => self.colors.last().map(|own| own.0).unwrap_or_default(),
        };
        Hsla::from(color).opacity(self.opacity * now.shows)
    }
}

impl Window {
    /// Paints what `f` paints with its letters in the colors of `light`, which begins at `from`, whatever
    /// color they are painted in. What is no letter keeps its own.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn with_letter_light<R>(
        &mut self,
        from: Pixels,
        light: &LetterLight,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if light.colors.is_empty() {
            return f(self);
        }
        let (mut scale, mut from) = (self.scale_factor(), from.scale(self.scale_factor()));
        if let Some(around) = self.next_frame.scene.element_scale {
            from = around.point(crate::point(from, ScaledPixels::default())).x;
            scale *= around.scale;
        }
        let own = SceneLight {
            colors: light
                .colors
                .iter()
                .map(|(color, at)| (Rgba::from(*color), at.0))
                .collect(),
            passes: light.passes.clone().map(Rc::new),
            fades: light.fades,
            epoch: self.animation_epoch,
            from,
            scale,
            opacity: self.element_opacity(),
            shows: false,
        };
        let scene = &mut self.next_frame.scene;
        let own = scene.insert_light(own);
        let around = std::mem::replace(&mut scene.light, own);
        let result = f(self);
        self.next_frame.scene.light = around;
        result
    }

    /// The letters that stand in a light, as the most recently rendered frame would show them now: where
    /// each is, and its color.
    #[cfg(any(test, feature = "test-support"))]
    pub fn letters_in_light(&mut self, cx: &crate::App) -> Vec<(Bounds<ScaledPixels>, Hsla)> {
        self.advance_scene_animations(cx);
        self.rendered_frame.scene.letters_in_light()
    }

    /// The lights over letters of the most recently rendered frame, as they are now, whether a font draws any
    /// letter or not, as in tests that have none: the colors of each with where in the window they stand,
    /// and how much of its letters shows.
    #[cfg(any(test, feature = "test-support"))]
    pub fn letter_lights(&self, cx: &crate::App) -> Vec<(Vec<(Hsla, Pixels)>, f32)> {
        let elapsed = cx.background_executor().now() - cx.synced_animation_epoch;
        let lights = self.rendered_frame.scene.lights().iter();
        let lights = lights.map(|light| {
            let now = light.at(elapsed);
            let from = light.from.0 / light.scale + now.moved;
            let colors = light.colors.iter();
            let colors = colors.map(|(color, at)| (Hsla::from(*color), Pixels(from + at)));
            (colors.collect(), now.shows)
        });
        lights.collect()
    }
}

/// Which light of its scene a letter stands in. It shares the number of a sprite's animation, of which text
/// has none, so that letters keep the layout they are handed to the graphics in.
impl SpriteAnimationId {
    const LIGHTS: u32 = 1 << 31;

    pub(crate) fn of_light(light: usize) -> Self {
        Self::numbered(Self::LIGHTS + light as u32)
    }

    pub(crate) fn light(self) -> Option<usize> {
        let own = self != Self::NONE && self != Self::STILL_ICON;
        let light = self.number().checked_sub(Self::LIGHTS);
        light.filter(|_| own).map(|light| light as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AtlasTextureId, AtlasTextureKind, AtlasTile, ContentMask, Point, Scene, Size,
        SubpixelSprite, TileId, TransformationMatrix, black, point, px,
        scene::{SceneMove, Seen},
        size, white,
    };
    use smallvec::smallvec;

    fn passes() -> LightPasses {
        LightPasses {
            period: Duration::from_secs(4),
            places: smallvec![(0., px(-100.)), (0.5, px(100.)), (1., px(100.))],
            min_frame_interval: Duration::from_millis(16),
        }
    }

    #[test]
    fn a_light_goes_evenly_and_waits_where_it_is_to() {
        let passes = passes();
        let at = |millis| passes.at(Duration::from_millis(millis)).0;
        assert_eq!([at(0), at(500), at(1000), at(1500)], [-100., -50., 0., 50.]);
        assert_eq!([at(2000), at(3999)], [100., 100.]);
        // It begins anew.
        assert_eq!([at(4000), at(5000)], [-100., 0.]);
    }

    #[test]
    fn a_letter_has_the_color_of_its_middle() {
        let light = SceneLight {
            colors: smallvec![(black().into(), 10.), (white().into(), 20.)],
            passes: None,
            fades: None,
            epoch: Instant::now(),
            from: ScaledPixels(100.),
            scale: 2.,
            opacity: 1.,
            shows: true,
        };
        let letter = |left: f32| {
            let own = point(ScaledPixels(left), ScaledPixels(0.));
            let own = Bounds::new(own, size(ScaledPixels(4.), ScaledPixels(8.)));
            Rgba::from(light.color(&own, light.at(Duration::ZERO))).r
        };
        // Its middle is two pixels further.
        assert_eq!([letter(100.), letter(118.)], [0., 0.]);
        assert!((letter(128.) - 0.5).abs() < 1e-3);
        assert_eq!([letter(138.), letter(400.)], [1., 1.]);
    }

    #[test]
    fn text_in_a_light_is_text_and_no_mark() {
        assert_eq!(SpriteAnimationId::of_light(3).light(), Some(3));
        for other in [SpriteAnimationId::NONE, SpriteAnimationId::STILL_ICON] {
            assert_eq!(other.light(), None);
        }
        assert_eq!(SpriteAnimationId::numbered(7).light(), None);
    }

    /// Letters of ten pixels side by side in a scene, black but for where a light of 40 pixels passes.
    fn lit(count: usize) -> Scene {
        let mut scene = Scene::default();
        let light = SceneLight {
            colors: smallvec![
                (black().into(), -20.),
                (white().into(), 0.),
                (black().into(), 20.)
            ],
            passes: Some(Rc::new(passes())),
            fades: None,
            epoch: Instant::now(),
            from: ScaledPixels(100.),
            scale: 1.,
            opacity: 1.,
            shows: false,
        };
        scene.light = scene.insert_light(light);
        for at in 0..count {
            let corner = point(ScaledPixels(at as f32 * 10.), ScaledPixels(50.));
            let bounds = Bounds::new(corner, size(ScaledPixels(10.), ScaledPixels(12.)));
            let (animation, color) = scene.lit(&bounds);
            scene.insert_primitive(SubpixelSprite {
                order: 0,
                animation,
                tile: AtlasTile {
                    texture_id: AtlasTextureId {
                        index: 0,
                        kind: AtlasTextureKind::Subpixel,
                    },
                    tile_id: TileId(at as u32),
                    padding: 0,
                    bounds: Bounds::default(),
                },
                bounds,
                content_mask: ContentMask {
                    bounds: Bounds::new(Point::default(), window()),
                },
                color: color.unwrap(),
                transformation: TransformationMatrix::unit(),
            });
        }
        scene.light = SpriteAnimationId::NONE;
        scene
    }

    fn window() -> Size<ScaledPixels> {
        size(ScaledPixels(400.), ScaledPixels(200.))
    }

    /// Which letters are lit now.
    fn bright(scene: &Scene) -> Vec<usize> {
        let all = scene.letters_in_light().into_iter().enumerate();
        let bright = all.filter(|(_, (_, color))| Rgba::from(*color).r > 0.01);
        bright.map(|(at, _)| at).collect()
    }

    #[test]
    fn a_light_that_passes_colors_letters_without_drawing_them_again() {
        let mut scene = lit(20);
        scene.finish();
        assert_eq!(
            scene.animation_frame_interval(),
            Some(Duration::from_millis(16))
        );
        let at = |scene: &mut Scene, millis: u64| {
            scene.advance_animations(Duration::from_millis(millis));
            bright(scene)
        };
        // It comes in at the left and goes on evenly.
        assert_eq!(at(&mut scene, 0), [0, 1]);
        assert_eq!(at(&mut scene, 500), [3, 4, 5, 6]);
        assert_eq!(at(&mut scene, 1000), [8, 9, 10, 11]);
        // It is the same by whatever way one comes to a moment.
        assert_eq!(at(&mut scene, 4500), [3, 4, 5, 6]);

        // What shows it again and again holds the letters alone, and lights them as well.
        let elapsed = Duration::from_millis(500);
        let mut part = scene.moving_part(elapsed, &[], window()).unwrap();
        assert_eq!(part.bounds.len(), 1);
        assert_eq!(part.bounds[0].size.height, ScaledPixels(16.));
        assert!(part.advance(elapsed).is_empty());
        assert_eq!(bright(&part.scene), [3, 4, 5, 6]);
    }

    #[test]
    fn letters_in_one_that_fades_come_and_go() {
        let epoch = Instant::now();
        // Whole before the second that what it is in step with begins with.
        let shows = |passed: Duration| if passed.as_secs() % 2 == 0 { 1. } else { 0.25 };
        let light = SceneLight {
            colors: smallvec![(white().into(), 0.)],
            passes: None,
            fades: Some((epoch + Duration::from_secs(1), shows)),
            epoch,
            from: ScaledPixels(0.),
            scale: 1.,
            opacity: 0.5,
            shows: true,
        };
        let letter = Bounds::new(Point::default(), size(ScaledPixels(4.), ScaledPixels(8.)));
        let shows = |secs| light.color(&letter, light.at(Duration::from_secs(secs))).a;
        assert_eq!(
            [shows(0), shows(1), shows(2), shows(3)],
            [0.5, 0.5, 0.125, 0.5]
        );
        assert!(light.changes() && light.min_frame_interval().is_some());
    }

    #[test]
    fn one_out_of_sight_asks_for_no_frame() {
        let mut scene = lit(0);
        scene.finish();
        assert_eq!(scene.animation_frame_interval(), None);
    }

    #[test]
    fn letters_that_are_drawn_as_before_keep_their_light() {
        let mut before = lit(20);
        before.finish();
        let whole = 0..before.paint_operations.len();
        let mut scene = Scene::default();
        // Another scene has lights of its own.
        let other = before.lights()[0].clone();
        scene.insert_light(other);
        let by = point(ScaledPixels(30.), ScaledPixels(0.));
        let clip = Bounds::new(Point::default(), window());
        scene.replay_seen(
            whole.clone(),
            &before,
            Seen::Moved(SceneMove { by, clip }),
            None,
        );
        scene.replay(whole, &before);
        scene.finish();
        scene.advance_animations(Duration::from_millis(500));
        let lit = scene.letters_in_light().into_iter();
        let lit = lit.filter(|(_, color)| Rgba::from(*color).r > 0.01);
        let mut left: Vec<f32> = lit.map(|(bounds, _)| bounds.origin.x.0).collect();
        left.sort_by(f32::total_cmp);
        // Both by their own: the one that was moved took its light along.
        assert_eq!(left, [30., 40., 50., 60., 60., 70., 80., 90.]);
    }

    /// Seen at another size and from elsewhere as they were drawn, the same letters are lit as they would be there, and
    /// what shows them again and again holds them where that is.
    #[test]
    fn letters_seen_at_another_size_stay_in_their_light() {
        let mut before = lit(20);
        before.finish();
        let half = Duration::from_millis(500);
        before.advance_animations(half);
        let lit_before = bright(&before);
        assert_eq!(lit_before, [3, 4, 5, 6]);
        let clip = Bounds::new(Point::default(), window());
        let at = |x: f32, y: f32| point(ScaledPixels(x), ScaledPixels(y));
        for (to, times) in [
            (at(100., 0.), 1.),
            (at(-20., 40.), 1.5),
            (at(60., 20.), 0.5),
        ] {
            let mut scene = Scene::default();
            let to = ElementScale::between(Point::default(), to, times);
            let whole = 0..before.paint_operations.len();
            scene.replay_seen(whole, &before, Seen::Stretched(to, clip), None);
            scene.finish();
            scene.advance_animations(half);
            assert_eq!(bright(&scene), lit_before, "{times} times as large");
            let letters = scene.letters_in_light();
            assert_eq!(letters[3].0.origin.x.0, to.point(at(30., 50.)).x.0);
            let mut part = scene.moving_part(half, &[], window()).unwrap();
            assert!(part.advance(half).is_empty());
            let shown = part.scene.letters_in_light().into_iter();
            let shown = shown.filter(|(_, color)| Rgba::from(*color).r > 0.01);
            assert_eq!(shown.count(), 4, "{times} times as large, drawn alone");
        }
        // Where none of them shows any more, nothing asks for a frame.
        let mut gone = Scene::default();
        let whole = 0..before.paint_operations.len();
        let by = at(0., 300.);
        gone.replay_seen(whole, &before, Seen::Moved(SceneMove { by, clip }), None);
        gone.finish();
        assert_eq!(gone.animation_frame_interval(), None);
    }
}
