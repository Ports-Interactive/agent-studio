// todo("windows"): remove
#![cfg_attr(windows, allow(dead_code))]

use gpui_scheduler::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    AtlasTextureId, AtlasTile, BackdropBlur, Background, Bounds, ContentMask, Corners, Edges,
    GroupOpacity, HitboxId, Hsla, NativeViewId, Path, PathTiles, Pixels, Point, Radians,
    ScaledPixels, Size, TimedTransformation, Transformation,
    bounds_tree::BoundsTree,
    element_scale::ElementScale,
    group_opacity::assign_slots,
    letter_light::{LightAt, SceneLight},
};
use smallvec::SmallVec;
use std::{
    collections::VecDeque, fmt::Debug, iter::Peekable, ops::Range, rc::Rc, slice, time::Duration,
};

#[expect(missing_docs)]
pub type DrawOrder = u32;

/// A boolean stored as a `u32` so that GPU-facing structs contain no
/// compiler-inserted padding bytes, which would be undefined behavior to
/// reinterpret as `&[u8]` when writing instance buffers. Guaranteed to be
/// `0` or `1` by construction; shaders read it as a `u32`/`uint`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct PaddedBool32(u32);

impl From<bool> for PaddedBool32 {
    fn from(value: bool) -> Self {
        PaddedBool32(value as u32)
    }
}

impl PaddedBool32 {
    /// The wrapped boolean.
    pub fn as_bool(self) -> bool {
        self.0 != 0
    }
}

struct Layer {
    primitives: SmallVec<[Range<usize>; 1]>,
    bounds: Bounds<ScaledPixels>,
    max_kind: PrimitiveKind,
    max_shared_kind: PrimitiveKind,
    /// Whether a native view, a backdrop blur or the edge of a group that fades was
    /// painted in the layer, which then can't be drawn as one: what was painted after it has to cover it.
    has_native_view: bool,
}

#[derive(Default)]
#[expect(missing_docs)]
pub struct Scene {
    pub(crate) paint_operations: Vec<PaintOperation>,
    primitive_bounds: BoundsTree,
    layer_stack: Vec<usize>,
    layers: VecDeque<Layer>,
    pub shadows: Vec<Shadow>,
    pub quads: Vec<Quad>,
    pub paths: Vec<PaintedPath>,
    pub underlines: Vec<Underline>,
    pub monochrome_sprites: Vec<MonochromeSprite>,
    pub subpixel_sprites: Vec<SubpixelSprite>,
    pub polychrome_sprites: Vec<PolychromeSprite>,
    pub surfaces: Vec<PaintSurface>,
    pub native_views: Vec<PaintNativeView>,
    pub backdrop_blurs: Vec<BackdropBlur>,
    pub group_opacities: Vec<GroupOpacity>,
    /// How many groups began, and those that have not ended.
    groups: usize,
    open_groups: Vec<usize>,
    animations: Vec<SpriteAnimation>,
    /// What letters are colored by where they stand in it (`Window::with_letter_light`).
    lights: Vec<SceneLight>,
    /// The one of them that letters inserted now stand in.
    pub(crate) light: SpriteAnimationId,
    /// Scales what is inserted while it is set (`Window::with_scale`).
    pub(crate) element_scale: Option<ElementScale>,
    /// Set while the last frame's primitives, which were scaled then, are inserted again.
    replaying: bool,
    /// Where what is inserted shows, while a view that may be moved as it was drawn is painted: whole,
    /// beyond this too, so that what is out of sight now can come into it.
    pub(crate) clip: Option<Bounds<ScaledPixels>>,
}

#[expect(missing_docs)]
impl Scene {
    pub fn clear(&mut self) {
        self.paint_operations.clear();
        self.primitive_bounds.clear();
        self.layer_stack.clear();
        self.layers.clear();
        self.paths.clear();
        self.shadows.clear();
        self.quads.clear();
        self.underlines.clear();
        self.monochrome_sprites.clear();
        self.subpixel_sprites.clear();
        self.polychrome_sprites.clear();
        self.surfaces.clear();
        self.native_views.clear();
        self.backdrop_blurs.clear();
        self.group_opacities.clear();
        self.groups = 0;
        self.open_groups.clear();
        self.animations.clear();
        self.lights.clear();
        self.light = SpriteAnimationId::NONE;
        self.element_scale = None;
        self.replaying = false;
        self.clip = None;
    }

    /// Whether what is inserted now fades with others as one picture.
    pub(crate) fn is_fading(&self) -> bool {
        !self.open_groups.is_empty()
    }

    /// Inserts a sprite that [`Self::advance_animations`] keeps moving. The
    /// sprite's color is taken as its color before the animation's alpha.
    pub(crate) fn insert_animated_sprite(
        &mut self,
        mut sprite: MonochromeSprite,
        mut animation: SpriteAnimation,
    ) {
        sprite.animation = SpriteAnimationId(self.animations.len() as u32);
        animation.base_color = sprite.color;
        if !self.replaying {
            animation.around = self.element_scale;
        }
        if self.try_insert_primitive(sprite.into()) {
            self.animations.push(animation);
        }
    }

    /// Adds a light for letters to stand in, and answers how they name it.
    pub(crate) fn insert_light(&mut self, light: SceneLight) -> SpriteAnimationId {
        self.lights.push(light);
        SpriteAnimationId::of_light(self.lights.len() - 1)
    }

    /// The light that a letter at `bounds` stands in as it is inserted now, and the color it has there
    /// until [`Self::advance_animations`] gives it that of the moment.
    pub(crate) fn lit(&self, bounds: &Bounds<ScaledPixels>) -> (SpriteAnimationId, Option<Hsla>) {
        let own = self.light.light().and_then(|light| self.lights.get(light));
        let color = own.map(|light| light.color(bounds, light.at(Duration::ZERO)));
        (self.light, color)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn lights(&self) -> &[SceneLight] {
        &self.lights
    }

    /// Each letter that stands in a light, with the color it has.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn letters_in_light(&self) -> Vec<(Bounds<ScaledPixels>, Hsla)> {
        let subpixel = self.subpixel_sprites.iter();
        let subpixel = subpixel.map(|sprite| (sprite.animation, sprite.shown(), sprite.color));
        let gray = self.monochrome_sprites.iter();
        let gray = gray.map(|sprite| (sprite.animation, sprite.shown(), sprite.color));
        let all = subpixel.chain(gray);
        let mut lit: Vec<_> = all
            .filter(|(id, ..)| id.light().is_some())
            .map(|(_, bounds, color)| (bounds, color))
            .collect();
        lit.sort_by(|(one, _), (other, _)| {
            let place = |own: &Bounds<ScaledPixels>| (own.origin.y.0.round(), own.origin.x.0);
            let (one, other) = (place(one), place(other));
            one.0.total_cmp(&other.0).then(one.1.total_cmp(&other.1))
        });
        lit
    }

    #[cfg(feature = "profiler")]
    pub(crate) fn animation_count(&self) -> usize {
        self.animations.len()
    }

    /// How long the window may wait between presents of this scene while only
    /// its animations need a frame: `None` when nothing in it animates, and
    /// zero when an animation wants every frame.
    pub(crate) fn animation_frame_interval(&self) -> Option<Duration> {
        // One whose sprite is clipped away has none of the scene's.
        let shown = self.animations.iter();
        let marks = shown
            .filter(|animation| animation.sprite_index != usize::MAX)
            .map(|animation| {
                animation
                    .transformation
                    .min_frame_interval()
                    .unwrap_or_default()
            });
        let lights = self
            .lights
            .iter()
            .filter_map(SceneLight::min_frame_interval);
        marks.chain(lights).min()
    }

    /// What of the scene its animations move in, which can then be presented again and again
    /// without drawing the rest. `reached` holds where some of them were found beyond what was
    /// expected of them. None where that would be much of the window, or lies among what is drawn from
    /// the frame as it stands, such as beneath a blur.
    pub(crate) fn moving_part(
        &self,
        elapsed: Duration,
        reached: &[Bounds<ScaledPixels>],
        viewport: Size<ScaledPixels>,
    ) -> Option<MovingPart> {
        /// Poses to look at. One between them reaches little further, which the room around takes.
        const POSES: u32 = 12;
        // The pixels there are: a change told of beyond them is refused.
        let window = Bounds::new(
            Point::default(),
            viewport.map(|side| ScaledPixels(side.0.round())),
        );
        // Where each of them moves, as far as that shows.
        let reach = |animation: &SpriteAnimation, sprite: &MonochromeSprite| {
            let poses = (0..POSES).map(|at| {
                let passed = animation.transformation.span() * at / POSES;
                animation.reaches(sprite, elapsed + passed)
            });
            let all = poses.reduce(|all, pose| all.union(&pose)).unwrap_or_default();
            let within = window.intersect(&sprite.content_mask.bounds);
            whole_pixels(all)
                .intersect(&whole_pixels(within))
                .intersect(&window)
        };
        let reaches: Vec<_> = self
            .animations
            .iter()
            .map(|animation| {
                let sprite = self.monochrome_sprites.get(animation.sprite_index);
                sprite.map_or_else(Bounds::default, |sprite| reach(animation, sprite))
            })
            .collect();
        let further = reached
            .iter()
            .map(|bounds| whole_pixels(*bounds).intersect(&window));
        let lit = self.lit_places().into_iter();
        let lit = lit.map(|bounds| whole_pixels(bounds).intersect(&window));
        let all = reaches.iter().copied().chain(further).chain(lit);
        let bounds = apart(all.filter(|bounds| !bounds.is_empty()).collect());
        let area = |bounds: &Bounds<ScaledPixels>| bounds.size.width.0 * bounds.size.height.0;
        if bounds.iter().map(area).sum::<f32>() > area(&window) / 4. {
            return None;
        }
        let touches = |clipped: Bounds<ScaledPixels>| {
            let mut all = bounds.iter();
            all.any(|bounds| bounds.intersects(&clipped))
        };
        let blurs = self.backdrop_blurs.iter().map(|it| (it.bounds, it.content_mask.bounds));
        let groups = self.group_opacities.iter().map(|it| (it.bounds, it.content_mask.bounds));
        let views = self.native_views.iter().map(|it| (it.bounds, it.content_mask.bounds));
        let surfaces = self.surfaces.iter().map(|it| (it.bounds, it.content_mask.bounds));
        let mut alone = blurs.chain(groups).chain(views).chain(surfaces);
        if alone.any(|(bounds, mask)| touches(bounds.intersect(&mask))) {
            return None;
        }
        // Letters go on naming their light by its place among all of them.
        let mut scene = Scene {
            lights: self.lights.clone(),
            ..Scene::default()
        };
        /// Each of these within each of the bounds it touches, which clip it there.
        macro_rules! within {
            ($kind:ident, $mask:ident $(. $rest:ident)*) => {
                for of in &self.$kind {
                    let clipped = of.bounds.intersect(&of.$mask$(.$rest)*.bounds);
                    for bounds in bounds.iter().filter(|bounds| bounds.intersects(&clipped)) {
                        let mut of = of.clone();
                        of.$mask$(.$rest)*.bounds = of.$mask$(.$rest)*.bounds.intersect(bounds);
                        scene.$kind.push(of);
                    }
                }
            };
        }
        within!(shadows, content_mask);
        within!(quads, content_mask);
        within!(paths, paint.content_mask);
        within!(underlines, content_mask);
        within!(polychrome_sprites, content_mask);
        for sprite in &self.subpixel_sprites {
            let clipped = sprite.shown().intersect(&sprite.content_mask.bounds);
            for bounds in bounds.iter().filter(|own| own.intersects(&clipped)) {
                let mut part = *sprite;
                part.content_mask.bounds = sprite.content_mask.bounds.intersect(bounds);
                scene.subpixel_sprites.push(part);
            }
        }
        let mut masks = Vec::new();
        for sprite in &self.monochrome_sprites {
            let number = sprite.animation.0 as usize;
            let animation = self.animations.get(number);
            // One that turns or moves is wherever its poses are, not where it was laid out.
            let clipped = match animation {
                Some(_) => reaches[number],
                None => sprite.shown().intersect(&sprite.content_mask.bounds),
            };
            // One that was found beyond that may be anywhere.
            let anywhere = animation.is_some() && !reached.is_empty();
            for bounds in bounds
                .iter()
                .filter(|bounds| anywhere || bounds.intersects(&clipped))
            {
                let mut part = *sprite;
                part.content_mask.bounds = sprite.content_mask.bounds.intersect(bounds);
                if let Some(animation) = animation {
                    part.animation = SpriteAnimationId(scene.animations.len() as u32);
                    scene.animations.push(SpriteAnimation {
                        sprite_index: scene.monochrome_sprites.len(),
                        ..*animation
                    });
                    masks.push(window.intersect(&sprite.content_mask.bounds));
                }
                scene.monochrome_sprites.push(part);
            }
        }
        Some(MovingPart {
            scene,
            bounds,
            masks,
        })
    }

    /// Moves every animated sprite to its pose at `elapsed` time on the app's
    /// synced animation clock, without the scene being rebuilt.
    pub(crate) fn advance_animations(&mut self, elapsed: Duration) {
        for animation in &self.animations {
            let Some(sprite) = self.monochrome_sprites.get_mut(animation.sprite_index) else {
                continue;
            };
            let (bounds, epoch) = (animation.bounds, animation.epoch);
            let pose = animation.transformation.at(elapsed, epoch, bounds.size);
            sprite.transformation = animation.matrix(pose);
            sprite.color = animation.base_color.opacity(pose.alpha_factor());
        }
        self.change_lights(elapsed);
    }

    /// Gives the letters in a light that changes the color they have there at `elapsed`.
    fn change_lights(&mut self, elapsed: Duration) {
        if !self.lights.iter().any(SceneLight::changes) {
            return;
        }
        let now = self.lights.iter().map(|light| light.at(elapsed));
        let now: SmallVec<[LightAt; 16]> = now.collect();
        let lights = &self.lights;
        let color = |id: SpriteAnimationId, bounds: &Bounds<ScaledPixels>| {
            let at = id.light()?;
            let light = lights.get(at).filter(|light| light.changes())?;
            Some(light.color(bounds, now[at]))
        };
        for sprite in &mut self.subpixel_sprites {
            if let Some(color) = color(sprite.animation, &sprite.shown()) {
                sprite.color = color;
            }
        }
        for sprite in &mut self.monochrome_sprites {
            if sprite.animation.light().is_some()
                && let Some(color) = color(sprite.animation, &sprite.shown())
            {
                sprite.color = color;
            }
        }
    }

    /// Where the letters are of each light that changes, all of one together.
    fn lit_places(&self) -> Vec<Bounds<ScaledPixels>> {
        let mut places: Vec<Option<Bounds<ScaledPixels>>> = vec![None; self.lights.len()];
        let mut add = |id: SpriteAnimationId, shown: Bounds<ScaledPixels>| {
            let Some(at) = id.light().filter(|at| self.lights[*at].changes()) else {
                return;
            };
            if !shown.is_empty() {
                let known = &mut places[at];
                *known = Some(known.map_or(shown, |known| known.union(&shown)));
            }
        };
        for sprite in &self.subpixel_sprites {
            add(
                sprite.animation,
                sprite.shown().intersect(&sprite.content_mask.bounds),
            );
        }
        for sprite in &self.monochrome_sprites {
            add(
                sprite.animation,
                sprite.shown().intersect(&sprite.content_mask.bounds),
            );
        }
        places.into_iter().flatten().collect()
    }

    /// Where each sprite that moves was laid out, and how much of its color showed as it was moved
    /// last.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn moving_marks(&self) -> Vec<(Bounds<ScaledPixels>, f32)> {
        let shown = self.animations.iter().filter_map(|animation| {
            let sprite = self.monochrome_sprites.get(animation.sprite_index)?;
            Some((sprite.bounds, sprite.color.a / animation.base_color.a))
        });
        shown.collect()
    }

    pub fn len(&self) -> usize {
        self.paint_operations.len()
    }

    pub fn push_layer(&mut self) {
        self.layer_stack.push(self.layers.len());
        self.layers.push_back(Layer {
            primitives: SmallVec::new(),
            bounds: Bounds::default(),
            max_kind: PrimitiveKind::Shadow,
            max_shared_kind: PrimitiveKind::LAST,
            has_native_view: false,
        });
        self.paint_operations.push(PaintOperation::StartLayer);
    }

    pub fn pop_layer(&mut self) {
        self.layer_stack.pop();
        if self.layer_stack.is_empty() {
            while let Some(layer) = self.layers.pop_front() {
                self.insert_layer(layer);
            }
        }
        self.paint_operations.push(PaintOperation::EndLayer);
    }

    fn insert_layer(&mut self, layer: Layer) {
        if layer.primitives.is_empty() {
            return;
        }
        if layer.has_native_view {
            self.insert_layer_around_native_views(layer);
            return;
        }
        let order =
            self.primitive_bounds
                .insert(layer.bounds, layer.max_kind, layer.max_shared_kind);
        for index in layer.primitives.into_iter().flatten() {
            if let PaintOperation::Primitive(primitive, clip) = &self.paint_operations[index] {
                let primitive = primitive.clone().clipped_to(*clip);
                self.push_primitive(primitive, order);
            }
        }
    }

    /// Inserts a layer that a native view or a backdrop blur was painted in.
    ///
    /// A layer's primitives share one place in the drawing order, where they
    /// are drawn by kind and not in the order they were painted. A native
    /// view erases what is drawn before it, and a backdrop blur reads it, so the
    /// layer is inserted in parts: what was painted before each of them, it, and
    /// what was painted after.
    fn insert_layer_around_native_views(&mut self, layer: Layer) {
        let mut part = Vec::new();
        for index in layer.primitives.into_iter().flatten() {
            let PaintOperation::Primitive(primitive, clip) = &self.paint_operations[index] else {
                continue;
            };
            let primitive = primitive.clone().clipped_to(*clip);
            if primitive.kind().is_drawn_alone() {
                self.insert_layer_part(std::mem::take(&mut part));
                self.insert_layer_part(vec![primitive]);
            } else {
                part.push(primitive);
            }
        }
        self.insert_layer_part(part);
    }

    fn insert_layer_part(&mut self, primitives: Vec<Primitive>) {
        let Some(first) = primitives.first() else {
            return;
        };
        let mut bounds = first.clipped_bounds();
        let mut max_kind = PrimitiveKind::Shadow;
        let mut max_shared_kind = PrimitiveKind::LAST;
        for primitive in &primitives {
            let kind = primitive.kind();
            bounds = bounds.join(&primitive.clipped_bounds());
            max_kind = max_kind.max(kind);
            max_shared_kind = max_shared_kind.min(kind.max_shared_kind());
        }
        let order = self
            .primitive_bounds
            .insert(bounds, max_kind, max_shared_kind);
        for primitive in primitives {
            self.push_primitive(primitive, order);
        }
    }

    pub fn insert_primitive(&mut self, primitive: impl Into<Primitive>) {
        self.try_insert_primitive(primitive.into());
    }

    /// Returns whether the primitive was kept, rather than clipped away.
    fn try_insert_primitive(&mut self, primitive: Primitive) -> bool {
        let primitive = match self.element_scale {
            Some(scale) if !self.replaying => scale.apply(primitive),
            _ => primitive,
        };
        let mut clipped_bounds = primitive.clipped_bounds();
        if clipped_bounds.is_empty() {
            return false;
        }
        if let Some(clip) = self.clip {
            clipped_bounds = clipped_bounds.intersect(&clip);
            if clipped_bounds.is_empty() {
                // It is kept for when the view that it is of has moved.
                self.paint_operations
                    .push(PaintOperation::Primitive(primitive, self.clip));
                return true;
            }
        }

        let primitive = match primitive {
            Primitive::GroupOpacity(edge) => Primitive::GroupOpacity(self.pair_group_edge(edge)),
            primitive => primitive,
        };

        let kind = primitive.kind();
        if let Some(&layer) = self.layer_stack.last()
            && let Some(layer) = self.layers.get_mut(layer)
        {
            layer.bounds = layer.bounds.join(&clipped_bounds);
            layer.max_kind = layer.max_kind.max(kind);
            layer.max_shared_kind = layer.max_shared_kind.min(kind.max_shared_kind());
            layer.has_native_view |= kind.is_drawn_alone();
            let index = self.paint_operations.len();
            match layer.primitives.last_mut() {
                Some(range) if range.end == index => range.end += 1,
                _ => layer.primitives.push(index..index + 1),
            }
        } else {
            let order = self
                .primitive_bounds
                .insert(clipped_bounds, kind, kind.max_shared_kind());
            self.push_primitive(primitive.clone().clipped_to(self.clip), order);
        }
        self.paint_operations
            .push(PaintOperation::Primitive(primitive, self.clip));
        true
    }

    /// Gives a group's beginning and its end the same number, which a replayed scene's would share
    /// with others.
    fn pair_group_edge(&mut self, edge: GroupOpacity) -> GroupOpacity {
        let group = if edge.opacity.is_none() {
            self.open_groups.push(self.groups);
            self.groups += 1;
            self.groups - 1
        } else {
            self.open_groups.pop().unwrap_or_default()
        };
        GroupOpacity { group, ..edge }
    }

    fn push_primitive(&mut self, primitive: Primitive, order: DrawOrder) {
        match primitive {
            Primitive::Shadow(shadow) => self.shadows.push(Shadow { order, ..shadow }),
            Primitive::Quad(quad) => self.quads.push(Quad { order, ..quad }),
            Primitive::Path(mut path) => {
                path.order = order;
                self.paths.push(path);
            }
            Primitive::Underline(underline) => {
                self.underlines.push(Underline { order, ..underline })
            }
            Primitive::MonochromeSprite(sprite) => self
                .monochrome_sprites
                .push(MonochromeSprite { order, ..sprite }),
            Primitive::SubpixelSprite(sprite) => self
                .subpixel_sprites
                .push(SubpixelSprite { order, ..sprite }),
            Primitive::PolychromeSprite(sprite) => self
                .polychrome_sprites
                .push(PolychromeSprite { order, ..sprite }),
            Primitive::Surface(mut surface) => {
                surface.order = order;
                self.surfaces.push(surface);
            }
            Primitive::NativeView(native_view) => self.native_views.push(PaintNativeView {
                order,
                ..native_view
            }),
            Primitive::BackdropBlur(blur) => {
                self.backdrop_blurs.push(BackdropBlur { order, ..blur })
            }
            Primitive::GroupOpacity(edge) => {
                self.group_opacities.push(GroupOpacity { order, ..edge })
            }
        }
    }

    pub fn replay(&mut self, range: Range<usize>, prev_scene: &Scene) {
        self.replay_seen(range, prev_scene, Seen::AsItWas, None);
    }

    /// As `replay`, with what was painted while there was a `clip` moved or stretched, to show within another.
    /// What a `cut` leaves out of it is gone from there on, as if it had been painted within that.
    pub(crate) fn replay_seen(
        &mut self,
        range: Range<usize>,
        prev_scene: &Scene,
        seen: Seen,
        cut: Option<Bounds<ScaledPixels>>,
    ) {
        let replaying = std::mem::replace(&mut self.replaying, true);
        let clip = self.clip;
        self.replay_operations(range, prev_scene, seen, cut);
        self.clip = clip;
        self.replaying = replaying;
    }

    fn replay_operations(
        &mut self,
        range: Range<usize>,
        prev_scene: &Scene,
        seen: Seen,
        cut: Option<Bounds<ScaledPixels>>,
    ) {
        // The lights of the scene it comes from, with what they are called here.
        let mut lights: SmallVec<[(usize, SpriteAnimationId); 8]> = SmallVec::new();
        for operation in &prev_scene.paint_operations[range] {
            match operation {
                PaintOperation::Primitive(primitive, clip) => {
                    self.clip = match seen {
                        Seen::AsItWas => *clip,
                        Seen::Moved(moved) => Some(moved.clip),
                        // What was painted within what clips it has nothing to show beyond that.
                        Seen::Stretched(_, within) => clip.map(|_| within),
                    };
                    let mut primitive = match seen {
                        Seen::AsItWas => primitive.clone(),
                        Seen::Moved(moved) => primitive.clone().moved(moved.by),
                        Seen::Stretched(to, _) => primitive.clone().stretched(&to),
                    };
                    let named = match &mut primitive {
                        Primitive::SubpixelSprite(sprite) => Some(&mut sprite.animation),
                        Primitive::MonochromeSprite(sprite) => Some(&mut sprite.animation),
                        _ => None,
                    };
                    if let Some(id) = named
                        && let Some(at) = id.light()
                        && let Some(light) = prev_scene.lights.get(at)
                    {
                        // Letters of one light come one after another.
                        let known = lights.iter().rev().find(|(known, _)| *known == at);
                        *id = known.map(|(_, id)| *id).unwrap_or_else(|| {
                            let mut light = light.clone();
                            light.shows = false;
                            match seen {
                                Seen::AsItWas => {}
                                Seen::Moved(moved) => light.from += moved.by.x,
                                Seen::Stretched(to, _) => light.stretch(&to),
                            }
                            let own = self.insert_light(light);
                            lights.push((at, own));
                            own
                        });
                    }
                    let primitive = primitive.clipped_to(cut);
                    // Animation ids index the scene they were inserted into.
                    if let Primitive::MonochromeSprite(sprite) = &primitive
                        && let Some(animation) =
                            prev_scene.animations.get(sprite.animation.0 as usize)
                    {
                        let mut animation = *animation;
                        animation.sprite_index = usize::MAX;
                        match seen {
                            Seen::AsItWas => {}
                            Seen::Moved(moved) => {
                                let scale = animation.scale_factor;
                                animation.bounds.origin += moved.by.map(|by| Pixels(by.0 / scale));
                                animation.around =
                                    animation.around.map(|around| around.moved(moved.by));
                            }
                            Seen::Stretched(to, _) => {
                                let around = animation.around;
                                animation.around =
                                    Some(around.map_or(to, |around| around.then(to)));
                            }
                        }
                        self.insert_animated_sprite(*sprite, animation);
                    } else {
                        self.insert_primitive(primitive);
                    }
                }
                PaintOperation::StartLayer => self.push_layer(),
                PaintOperation::EndLayer => self.pop_layer(),
            }
        }
    }

    pub fn finish(&mut self) {
        debug_assert!(self.layer_stack.is_empty(), "unbalanced scene layers");
        let keys = &mut Vec::new();
        sort_in_place(&mut self.shadows, keys, |shadow| (shadow.order, 0));
        sort_in_place(&mut self.quads, keys, |quad| (quad.order, 0));
        self.paths.sort_by_key(|path| path.order);
        sort_in_place(&mut self.underlines, keys, |underline| (underline.order, 0));
        sort_in_place(&mut self.monochrome_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        sort_in_place(&mut self.subpixel_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        sort_in_place(&mut self.polychrome_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        self.surfaces.sort_by_key(|surface| surface.order);
        self.native_views
            .sort_by_key(|native_view| native_view.order);
        self.backdrop_blurs.sort_by_key(|blur| blur.order);
        self.group_opacities.sort_by_key(|edge| edge.order);
        assign_slots(&mut self.group_opacities);
        self.keep_first_painted_native_views();

        // Sorting moved the sprites, so animations learn where theirs ended up.
        if !self.animations.is_empty() {
            for (index, sprite) in self.monochrome_sprites.iter().enumerate() {
                if let Some(animation) = self.animations.get_mut(sprite.animation.0 as usize) {
                    animation.sprite_index = index;
                }
            }
        }
        if self.lights.iter().any(SceneLight::changes) {
            let subpixel = self.subpixel_sprites.iter().map(|sprite| sprite.animation);
            let gray = self.monochrome_sprites.iter();
            for id in subpixel.chain(gray.map(|sprite| sprite.animation)) {
                if let Some(at) = id.light() {
                    self.lights[at].shows = true;
                }
            }
        }
    }

    /// Drops every occurrence of a native view but the one painted first,
    /// because a platform view can only be in one place.
    ///
    /// That is the occurrence whose hitbox takes the view's mouse input. It
    /// isn't always the first in the drawing order, which depends on what each
    /// occurrence overlaps.
    fn keep_first_painted_native_views(&mut self) {
        let native_views = &self.native_views;
        let is_repeated = native_views.iter().enumerate().any(|(index, native_view)| {
            native_views[..index]
                .iter()
                .any(|earlier| earlier.id == native_view.id)
        });
        if !is_repeated {
            return;
        }
        let mut first_painted: Vec<(NativeViewId, HitboxId)> = Vec::new();
        for operation in &self.paint_operations {
            if let PaintOperation::Primitive(primitive, clip) = operation
                && let Primitive::NativeView(native_view) = primitive
                && clip.is_none_or(|clip| primitive.clipped_bounds().intersects(&clip))
                && !first_painted.iter().any(|(id, _)| *id == native_view.id)
            {
                first_painted.push((native_view.id, native_view.hitbox_id));
            }
        }
        self.native_views
            .retain(|native_view| first_painted.contains(&(native_view.id, native_view.hitbox_id)));
    }

    #[cfg_attr(
        all(
            any(target_os = "linux", target_os = "freebsd"),
            not(any(feature = "x11", feature = "wayland"))
        ),
        allow(dead_code)
    )]
    pub fn batches(&self) -> impl Iterator<Item = PrimitiveBatch> + '_ {
        BatchIterator {
            shadows_start: 0,
            shadows_iter: self.shadows.iter().peekable(),
            quads_start: 0,
            quads_iter: self.quads.iter().peekable(),
            paths_start: 0,
            paths_iter: self.paths.iter().peekable(),
            underlines_start: 0,
            underlines_iter: self.underlines.iter().peekable(),
            monochrome_sprites_start: 0,
            monochrome_sprites_iter: self.monochrome_sprites.iter().peekable(),
            subpixel_sprites_start: 0,
            subpixel_sprites_iter: self.subpixel_sprites.iter().peekable(),
            polychrome_sprites_start: 0,
            polychrome_sprites_iter: self.polychrome_sprites.iter().peekable(),
            surfaces_start: 0,
            surfaces_iter: self.surfaces.iter().peekable(),
            native_views_start: 0,
            native_views_iter: self.native_views.iter().peekable(),
            backdrop_blurs_start: 0,
            backdrop_blurs_iter: self.backdrop_blurs.iter().peekable(),
            group_opacities_start: 0,
            group_opacities_iter: self.group_opacities.iter().peekable(),
        }
    }
}

/// Sorts small `(key, index)` pairs instead of the primitives themselves, then moves each
/// primitive into place once. Primitives are large, so a comparison sort that shuffles them
/// directly spends most of its time copying. Ties keep insertion order, as `sort_by_key`
/// does, because the index is part of what is sorted.
fn sort_in_place<T: Copy>(
    primitives: &mut [T],
    keys: &mut Vec<(u64, u32)>,
    key: impl Fn(&T) -> (u32, u32),
) {
    if primitives.is_sorted_by_key(&key) {
        return;
    }
    keys.clear();
    keys.extend(primitives.iter().enumerate().map(|(index, primitive)| {
        let (major, minor) = key(primitive);
        ((major as u64) << 32 | minor as u64, index as u32)
    }));
    keys.sort_unstable();

    // `keys[target].1` is the source index for `target`. Follow each cycle of that
    // permutation, marking visited slots by pointing them at themselves.
    for start in 0..primitives.len() {
        if keys[start].1 as usize == start {
            continue;
        }
        let displaced = primitives[start];
        let mut target = start;
        loop {
            let source = keys[target].1 as usize;
            keys[target].1 = target as u32;
            if source == start {
                primitives[target] = displaced;
                break;
            }
            primitives[target] = primitives[source];
            target = source;
        }
    }
}

/// The depth step between consecutive quads in a frame with `quad_count` quads.
pub fn quad_depth_scale(quad_count: usize) -> f32 {
    let denominator = (quad_count.min((1 << 24) - 1) + 1).next_power_of_two();
    1.0 / denominator as f32
}

/// Maps a quad's index in [`Scene::quads`] to depth, with greater values closer.
pub fn quad_depth(quad_id: u32, scale: f32) -> f32 {
    ((quad_id + 1) as f32 * scale).min(1.0)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Default)]
#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
pub(crate) enum PrimitiveKind {
    Shadow,
    #[default]
    Quad,
    Path,
    Underline,
    MonochromeSprite,
    SubpixelSprite,
    PolychromeSprite,
    Surface,
    NativeView,
    /// Last, so that within one draw order it comes after everything it blurs,
    /// and whatever is painted over it needs a later order.
    BackdropBlur,
    /// After everything the group holds, or lies over where it begins.
    GroupOpacity,
}

impl PrimitiveKind {
    const LAST: Self = Self::GroupOpacity;

    /// Whether what was painted before it in a layer must be drawn before it,
    /// and what was painted after it, after it.
    fn is_drawn_alone(self) -> bool {
        matches!(
            self,
            Self::NativeView | Self::BackdropBlur | Self::GroupOpacity
        )
    }

    /// We guarantee that overlapping primitives are drawn in paint order.
    /// But, to improve GPU draw batching, the renderer sorts primitives that
    /// share a draw order by kind, then by atlas texture, and only then in
    /// paint order. So, a primitive can only share the draw order of the
    /// topmost primitive it overlaps if that primitive's kind is at most the
    /// one returned here. Otherwise, it needs a new draw order.
    fn max_shared_kind(self) -> Self {
        match self {
            Self::MonochromeSprite => Self::Underline,
            Self::SubpixelSprite => Self::MonochromeSprite,
            Self::PolychromeSprite => Self::SubpixelSprite,
            kind => kind,
        }
    }
}

pub(crate) enum PaintOperation {
    /// What was painted, and what of the window it shows in where it was painted beyond that.
    Primitive(Primitive, Option<Bounds<ScaledPixels>>),
    StartLayer,
    EndLayer,
}

/// How what was painted shows in another frame.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Seen {
    AsItWas,
    Moved(SceneMove),
    /// Larger or smaller and elsewhere, by what it is changed by, and within what it shows.
    Stretched(ElementScale, Bounds<ScaledPixels>),
}

/// How what a view painted is moved, and where it shows now.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SceneMove {
    pub(crate) by: Point<ScaledPixels>,
    pub(crate) clip: Bounds<ScaledPixels>,
}

#[derive(Clone)]
#[expect(missing_docs)]
pub enum Primitive {
    Shadow(Shadow),
    Quad(Quad),
    Path(PaintedPath),
    Underline(Underline),
    MonochromeSprite(MonochromeSprite),
    SubpixelSprite(SubpixelSprite),
    PolychromeSprite(PolychromeSprite),
    Surface(PaintSurface),
    NativeView(PaintNativeView),
    BackdropBlur(BackdropBlur),
    GroupOpacity(GroupOpacity),
}

#[expect(missing_docs)]
impl Primitive {
    pub(crate) fn kind(&self) -> PrimitiveKind {
        match self {
            Primitive::Shadow(_) => PrimitiveKind::Shadow,
            Primitive::Quad(_) => PrimitiveKind::Quad,
            Primitive::Path(_) => PrimitiveKind::Path,
            Primitive::Underline(_) => PrimitiveKind::Underline,
            Primitive::MonochromeSprite(_) => PrimitiveKind::MonochromeSprite,
            Primitive::SubpixelSprite(_) => PrimitiveKind::SubpixelSprite,
            Primitive::PolychromeSprite(_) => PrimitiveKind::PolychromeSprite,
            Primitive::Surface(_) => PrimitiveKind::Surface,
            Primitive::NativeView(_) => PrimitiveKind::NativeView,
            Primitive::BackdropBlur(_) => PrimitiveKind::BackdropBlur,
            Primitive::GroupOpacity(_) => PrimitiveKind::GroupOpacity,
        }
    }

    pub fn bounds(&self) -> &Bounds<ScaledPixels> {
        match self {
            Primitive::Shadow(shadow) => &shadow.bounds,
            Primitive::Quad(quad) => &quad.bounds,
            Primitive::Path(path) => &path.bounds,
            Primitive::Underline(underline) => &underline.bounds,
            Primitive::MonochromeSprite(sprite) => &sprite.bounds,
            Primitive::SubpixelSprite(sprite) => &sprite.bounds,
            Primitive::PolychromeSprite(sprite) => &sprite.bounds,
            Primitive::Surface(surface) => &surface.bounds,
            Primitive::NativeView(native_view) => &native_view.bounds,
            Primitive::BackdropBlur(blur) => &blur.bounds,
            Primitive::GroupOpacity(edge) => &edge.bounds,
        }
    }

    fn transformation(&self) -> TransformationMatrix {
        match self {
            Primitive::MonochromeSprite(sprite) => sprite.transformation,
            Primitive::SubpixelSprite(sprite) => sprite.transformation,
            _ => TransformationMatrix::unit(),
        }
    }

    fn clipped_bounds(&self) -> Bounds<ScaledPixels> {
        self.transformation()
            .transform_bounds(*self.bounds())
            .intersect(&self.content_mask().bounds)
    }

    fn content_mask_mut(&mut self) -> &mut ContentMask<ScaledPixels> {
        match self {
            Primitive::Shadow(shadow) => &mut shadow.content_mask,
            Primitive::Quad(quad) => &mut quad.content_mask,
            Primitive::Path(path) => &mut path.paint.content_mask,
            Primitive::Underline(underline) => &mut underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &mut sprite.content_mask,
            Primitive::SubpixelSprite(sprite) => &mut sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &mut sprite.content_mask,
            Primitive::Surface(surface) => &mut surface.content_mask,
            Primitive::NativeView(native_view) => &mut native_view.content_mask,
            Primitive::BackdropBlur(blur) => &mut blur.content_mask,
            Primitive::GroupOpacity(edge) => &mut edge.content_mask,
        }
    }

    /// What of it shows within `clip`.
    fn clipped_to(mut self, clip: Option<Bounds<ScaledPixels>>) -> Self {
        if let Some(clip) = clip {
            let mask = self.content_mask_mut();
            mask.bounds = mask.bounds.intersect(&clip);
        }
        self
    }

    /// The same elsewhere.
    fn moved(mut self, by: Point<ScaledPixels>) -> Self {
        self.content_mask_mut().bounds.origin += by;
        let turned = |matrix: &mut TransformationMatrix| {
            if *matrix != TransformationMatrix::unit() {
                let [[xx, xy], [yx, yy]] = matrix.rotation_scale;
                let (x, y) = (by.x.0, by.y.0);
                matrix.translation[0] += x - (xx * x + xy * y);
                matrix.translation[1] += y - (yx * x + yy * y);
            }
        };
        let bounds = match &mut self {
            Primitive::Shadow(shadow) => {
                shadow.shape_bounds.origin += by;
                shadow.cut_bounds.origin += by;
                &mut shadow.bounds
            }
            Primitive::Quad(quad) => &mut quad.bounds,
            Primitive::Path(path) => {
                path.moved += by;
                path.paint.bounds.origin += by;
                &mut path.bounds
            }
            Primitive::Underline(underline) => &mut underline.bounds,
            Primitive::MonochromeSprite(sprite) => {
                turned(&mut sprite.transformation);
                &mut sprite.bounds
            }
            Primitive::SubpixelSprite(sprite) => {
                turned(&mut sprite.transformation);
                &mut sprite.bounds
            }
            Primitive::PolychromeSprite(sprite) => &mut sprite.bounds,
            Primitive::Surface(surface) => &mut surface.bounds,
            Primitive::NativeView(native_view) => &mut native_view.bounds,
            Primitive::BackdropBlur(blur) => &mut blur.bounds,
            Primitive::GroupOpacity(edge) => &mut edge.bounds,
        };
        bounds.origin += by;
        self
    }

    /// The same as another scale shows it. Letters and shapes keep the pixels they were drawn in, which are drawn
    /// larger or smaller: they are drawn at that size once what they are of is painted again.
    fn stretched(self, to: &ElementScale) -> Self {
        match self {
            Primitive::Path(path) => Primitive::Path(path.stretched(to)),
            primitive => to.apply(primitive),
        }
    }

    pub fn content_mask(&self) -> &ContentMask<ScaledPixels> {
        match self {
            Primitive::Shadow(shadow) => &shadow.content_mask,
            Primitive::Quad(quad) => &quad.content_mask,
            Primitive::Path(path) => &path.paint.content_mask,
            Primitive::Underline(underline) => &underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &sprite.content_mask,
            Primitive::SubpixelSprite(sprite) => &sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &sprite.content_mask,
            Primitive::Surface(surface) => &surface.content_mask,
            Primitive::NativeView(native_view) => &native_view.content_mask,
            Primitive::BackdropBlur(blur) => &blur.content_mask,
            Primitive::GroupOpacity(edge) => &edge.content_mask,
        }
    }
}

#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
struct BatchIterator<'a> {
    shadows_start: usize,
    shadows_iter: Peekable<slice::Iter<'a, Shadow>>,
    quads_start: usize,
    quads_iter: Peekable<slice::Iter<'a, Quad>>,
    paths_start: usize,
    paths_iter: Peekable<slice::Iter<'a, PaintedPath>>,
    underlines_start: usize,
    underlines_iter: Peekable<slice::Iter<'a, Underline>>,
    monochrome_sprites_start: usize,
    monochrome_sprites_iter: Peekable<slice::Iter<'a, MonochromeSprite>>,
    subpixel_sprites_start: usize,
    subpixel_sprites_iter: Peekable<slice::Iter<'a, SubpixelSprite>>,
    polychrome_sprites_start: usize,
    polychrome_sprites_iter: Peekable<slice::Iter<'a, PolychromeSprite>>,
    surfaces_start: usize,
    surfaces_iter: Peekable<slice::Iter<'a, PaintSurface>>,
    native_views_start: usize,
    native_views_iter: Peekable<slice::Iter<'a, PaintNativeView>>,
    backdrop_blurs_start: usize,
    backdrop_blurs_iter: Peekable<slice::Iter<'a, BackdropBlur>>,
    group_opacities_start: usize,
    group_opacities_iter: Peekable<slice::Iter<'a, GroupOpacity>>,
}

impl<'a> Iterator for BatchIterator<'a> {
    type Item = PrimitiveBatch;

    fn next(&mut self) -> Option<Self::Item> {
        let mut orders_and_kinds = [
            (
                self.shadows_iter.peek().map(|s| s.order),
                PrimitiveKind::Shadow,
            ),
            (self.quads_iter.peek().map(|q| q.order), PrimitiveKind::Quad),
            (
                self.paths_iter.peek().map(|path| path.order),
                PrimitiveKind::Path,
            ),
            (
                self.underlines_iter.peek().map(|u| u.order),
                PrimitiveKind::Underline,
            ),
            (
                self.monochrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::MonochromeSprite,
            ),
            (
                self.subpixel_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::SubpixelSprite,
            ),
            (
                self.polychrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::PolychromeSprite,
            ),
            (
                self.surfaces_iter.peek().map(|s| s.order),
                PrimitiveKind::Surface,
            ),
            (
                self.native_views_iter
                    .peek()
                    .map(|native_view| native_view.order),
                PrimitiveKind::NativeView,
            ),
            (
                self.backdrop_blurs_iter.peek().map(|blur| blur.order),
                PrimitiveKind::BackdropBlur,
            ),
            (
                self.group_opacities_iter.peek().map(|edge| edge.order),
                PrimitiveKind::GroupOpacity,
            ),
        ];
        orders_and_kinds.sort_by_key(|(order, kind)| (order.unwrap_or(u32::MAX), *kind));

        let first = orders_and_kinds[0];
        let second = orders_and_kinds[1];
        let (batch_kind, max_order_and_kind) = if first.0.is_some() {
            (first.1, (second.0.unwrap_or(u32::MAX), second.1))
        } else {
            return None;
        };

        match batch_kind {
            PrimitiveKind::Shadow => {
                let shadows_start = self.shadows_start;
                let mut shadows_end = shadows_start + 1;
                self.shadows_iter.next();
                while self
                    .shadows_iter
                    .next_if(|shadow| (shadow.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    shadows_end += 1;
                }
                self.shadows_start = shadows_end;
                Some(PrimitiveBatch::Shadows(shadows_start..shadows_end))
            }
            PrimitiveKind::Quad => {
                let quads_start = self.quads_start;
                let mut quads_end = quads_start + 1;
                self.quads_iter.next();
                while self
                    .quads_iter
                    .next_if(|quad| (quad.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    quads_end += 1;
                }
                self.quads_start = quads_end;
                Some(PrimitiveBatch::Quads(quads_start..quads_end))
            }
            PrimitiveKind::Path => {
                let paths_start = self.paths_start;
                let mut paths_end = paths_start + 1;
                self.paths_iter.next();
                while self
                    .paths_iter
                    .next_if(|path| (path.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    paths_end += 1;
                }
                self.paths_start = paths_end;
                Some(PrimitiveBatch::Paths(paths_start..paths_end))
            }
            PrimitiveKind::Underline => {
                let underlines_start = self.underlines_start;
                let mut underlines_end = underlines_start + 1;
                self.underlines_iter.next();
                while self
                    .underlines_iter
                    .next_if(|underline| (underline.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    underlines_end += 1;
                }
                self.underlines_start = underlines_end;
                Some(PrimitiveBatch::Underlines(underlines_start..underlines_end))
            }
            PrimitiveKind::MonochromeSprite => {
                let texture_id = self.monochrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.monochrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.monochrome_sprites_iter.next();
                while self
                    .monochrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.monochrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::MonochromeSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::SubpixelSprite => {
                let texture_id = self.subpixel_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.subpixel_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.subpixel_sprites_iter.next();
                while self
                    .subpixel_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.subpixel_sprites_start = sprites_end;
                Some(PrimitiveBatch::SubpixelSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::PolychromeSprite => {
                let texture_id = self.polychrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.polychrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.polychrome_sprites_iter.next();
                while self
                    .polychrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.polychrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::PolychromeSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::Surface => {
                let surfaces_start = self.surfaces_start;
                let mut surfaces_end = surfaces_start + 1;
                self.surfaces_iter.next();
                while self
                    .surfaces_iter
                    .next_if(|surface| (surface.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    surfaces_end += 1;
                }
                self.surfaces_start = surfaces_end;
                Some(PrimitiveBatch::Surfaces(surfaces_start..surfaces_end))
            }
            PrimitiveKind::NativeView => {
                let native_views_start = self.native_views_start;
                let mut native_views_end = native_views_start + 1;
                self.native_views_iter.next();
                while self
                    .native_views_iter
                    .next_if(|native_view| (native_view.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    native_views_end += 1;
                }
                self.native_views_start = native_views_end;
                Some(PrimitiveBatch::NativeViews(
                    native_views_start..native_views_end,
                ))
            }
            // One at a time: each reads what the ones before it left.
            PrimitiveKind::BackdropBlur => {
                let start = self.backdrop_blurs_start;
                self.backdrop_blurs_iter.next();
                self.backdrop_blurs_start = start + 1;
                Some(PrimitiveBatch::BackdropBlurs(start..start + 1))
            }
            PrimitiveKind::GroupOpacity => {
                let start = self.group_opacities_start;
                self.group_opacities_iter.next();
                self.group_opacities_start = start + 1;
                Some(PrimitiveBatch::GroupOpacities(start..start + 1))
            }
        }
    }
}

#[derive(Debug)]
#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
#[allow(missing_docs)]
pub enum PrimitiveBatch {
    Shadows(Range<usize>),
    Quads(Range<usize>),
    Paths(Range<usize>),
    Underlines(Range<usize>),
    MonochromeSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    SubpixelSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    PolychromeSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    Surfaces(Range<usize>),
    NativeViews(Range<usize>),
    BackdropBlurs(Range<usize>),
    GroupOpacities(Range<usize>),
}

impl PrimitiveBatch {
    #[expect(missing_docs)]
    pub fn label(&self) -> String {
        match self {
            Self::Shadows(range) => format!("shadows ({})", range.len()),
            Self::Quads(range) => format!("quads ({})", range.len()),
            Self::Paths(range) => format!("paths ({})", range.len()),
            Self::Underlines(range) => format!("underlines ({})", range.len()),
            Self::MonochromeSprites { texture_id, range } => {
                format!(
                    "monochrome sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::SubpixelSprites { texture_id, range } => {
                format!(
                    "subpixel sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::PolychromeSprites { texture_id, range } => {
                format!(
                    "polychrome sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::Surfaces(range) => format!("surfaces ({})", range.len()),
            Self::NativeViews(range) => format!("native views ({})", range.len()),
            Self::BackdropBlurs(range) => format!("backdrop blurs ({})", range.len()),
            Self::GroupOpacities(range) => format!("group opacities ({})", range.len()),
        }
    }
}

#[derive(Default, Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Quad {
    pub order: DrawOrder,
    pub border_style: BorderStyle,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub background: Background,
    pub border_color: Hsla,
    pub corner_radii: Corners<ScaledPixels>,
    pub border_widths: Edges<ScaledPixels>,
}

impl From<Quad> for Primitive {
    fn from(quad: Quad) -> Self {
        Primitive::Quad(quad)
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Underline {
    pub order: DrawOrder,
    pub pad: u32, // align to 8 bytes
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub thickness: ScaledPixels,
    pub wavy: PaddedBool32,
}

impl From<Underline> for Primitive {
    fn from(underline: Underline) -> Self {
        Primitive::Underline(underline)
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Shadow {
    pub order: DrawOrder,
    pub blur_radius: ScaledPixels,
    pub bounds: Bounds<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub shape_bounds: Bounds<ScaledPixels>,
    pub shape_corner_radii: Corners<ScaledPixels>,
    pub inset: PaddedBool32,
    /// Whether nothing of a drop shadow is drawn in the box that casts it, as CSS has it: one that
    /// can be seen through shows what lies beneath it, and not its shadow.
    pub cut: PaddedBool32,
    pub cut_bounds: Bounds<ScaledPixels>,
    pub cut_corner_radii: Corners<ScaledPixels>,
}

impl From<Shadow> for Primitive {
    fn from(shadow: Shadow) -> Self {
        Primitive::Shadow(shadow)
    }
}

/// The style of a border.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[repr(C)]
pub enum BorderStyle {
    /// A solid border.
    #[default]
    Solid = 0,
    /// A dashed border.
    Dashed = 1,
}

/// A data type representing a 2 dimensional transformation that can be applied to an element.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct TransformationMatrix {
    /// 2x2 matrix containing rotation and scale,
    /// stored row-major
    pub rotation_scale: [[f32; 2]; 2],
    /// translation vector
    pub translation: [f32; 2],
}

impl Eq for TransformationMatrix {}

impl TransformationMatrix {
    /// The unit matrix, has no effect.
    pub fn unit() -> Self {
        Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [0.0, 0.0],
        }
    }

    /// Move the origin by a given point
    pub fn translate(self, point: Point<ScaledPixels>) -> Self {
        self.compose(Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [point.x.0, point.y.0],
        })
    }

    /// Clockwise rotation in radians around the origin
    pub fn rotate(self, angle: Radians) -> Self {
        self.compose(Self {
            rotation_scale: [
                [angle.0.cos(), -angle.0.sin()],
                [angle.0.sin(), angle.0.cos()],
            ],
            translation: [0.0, 0.0],
        })
    }

    /// Scale around the origin
    pub fn scale(self, size: Size<f32>) -> Self {
        self.compose(Self {
            rotation_scale: [[size.width, 0.0], [0.0, size.height]],
            translation: [0.0, 0.0],
        })
    }

    /// Perform matrix multiplication with another transformation
    /// to produce a new transformation that is the result of
    /// applying both transformations: first, `other`, then `self`.
    #[inline]
    pub fn compose(self, other: TransformationMatrix) -> TransformationMatrix {
        if other == Self::unit() {
            return self;
        }
        // Perform matrix multiplication
        TransformationMatrix {
            rotation_scale: [
                [
                    self.rotation_scale[0][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][0],
                    self.rotation_scale[0][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][1],
                ],
                [
                    self.rotation_scale[1][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][0],
                    self.rotation_scale[1][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][1],
                ],
            ],
            translation: [
                self.translation[0]
                    + self.rotation_scale[0][0] * other.translation[0]
                    + self.rotation_scale[0][1] * other.translation[1],
                self.translation[1]
                    + self.rotation_scale[1][0] * other.translation[0]
                    + self.rotation_scale[1][1] * other.translation[1],
            ],
        }
    }

    /// The smallest bounds that contain `bounds` once it is transformed.
    pub(crate) fn transform_bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        if *self == Self::unit() {
            return bounds;
        }
        let [[xx, xy], [yx, yy]] = self.rotation_scale;
        let [translate_x, translate_y] = self.translation;
        let corners = [
            bounds.origin,
            bounds.top_right(),
            bounds.bottom_left(),
            bounds.bottom_right(),
        ]
        .map(|corner| {
            Point::new(
                ScaledPixels(xx * corner.x.0 + xy * corner.y.0 + translate_x),
                ScaledPixels(yx * corner.x.0 + yy * corner.y.0 + translate_y),
            )
        });
        let [first, rest @ ..] = corners;
        let top_left = rest.iter().fold(first, |min, corner| min.min(corner));
        let bottom_right = rest.iter().fold(first, |max, corner| max.max(corner));
        Bounds::from_corners(top_left, bottom_right)
    }

    /// Apply transformation to a point, mainly useful for debugging
    pub fn apply(&self, point: Point<Pixels>) -> Point<Pixels> {
        let input = [point.x.0, point.y.0];
        let mut output = self.translation;
        for (i, output_cell) in output.iter_mut().enumerate() {
            for (k, input_cell) in input.iter().enumerate() {
                *output_cell += self.rotation_scale[i][k] * *input_cell;
            }
        }
        Point::new(output[0].into(), output[1].into())
    }
}

impl Default for TransformationMatrix {
    fn default() -> Self {
        Self::unit()
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct MonochromeSprite {
    pub order: DrawOrder,
    pub animation: SpriteAnimationId,
    pub tile: AtlasTile,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub transformation: TransformationMatrix,
}

/// Refers to an animation of the scene a sprite is inserted into.
///
/// A single `u32` so it fits the sprite's existing padding and leaves the
/// instance layout unchanged on every backend. Renderers only tell text by it,
/// which is never animated, from icons: what names a light that letters stand
/// in is text as well (`letter_light.rs`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct SpriteAnimationId(u32);

impl SpriteAnimationId {
    pub(crate) fn numbered(number: u32) -> Self {
        Self(number)
    }

    pub(crate) fn number(self) -> u32 {
        self.0
    }

    /// No animation, as text has none.
    pub const NONE: Self = Self(u32::MAX);
    /// No animation, for an icon: its coverage is drawn as it is, without the
    /// correction for contrast and gamma that text gets.
    pub const STILL_ICON: Self = Self(u32::MAX - 1);
}

impl Default for SpriteAnimationId {
    fn default() -> Self {
        Self::NONE
    }
}

/// A [`TimedTransformation`] the window applies to a sprite right before
/// every present, so the scene can be presented again without being redrawn.
#[derive(Copy, Clone, Debug)]
pub(crate) struct SpriteAnimation {
    transformation: TimedTransformation,
    bounds: Bounds<Pixels>,
    scale_factor: f32,
    /// When the clock it is moved by started.
    epoch: Instant,
    base_color: Hsla,
    sprite_index: usize,
    /// How what it is painted in is scaled.
    around: Option<ElementScale>,
}

/// What of a scene its animations move in (`Scene::moving_part`).
pub struct MovingPart {
    /// Everything drawn there, cut to `bounds`.
    pub scene: Scene,
    /// Where that is, in whole pixels of the display and apart from each other.
    pub bounds: Vec<Bounds<ScaledPixels>>,
    /// What each animated sprite shows within, by its animation.
    masks: Vec<Bounds<ScaledPixels>>,
}

impl MovingPart {
    /// Moves what is animated to its pose at `elapsed`. Answers where some of it is beyond the part's
    /// bounds then, which has to be made again around that.
    pub(crate) fn advance(&mut self, elapsed: Duration) -> Vec<Bounds<ScaledPixels>> {
        self.scene.advance_animations(elapsed);
        let animations = self.scene.animations.iter().zip(&self.masks);
        let shown = animations.map(|(animation, mask)| {
            let sprite = &self.scene.monochrome_sprites[animation.sprite_index];
            transformed(sprite.bounds, &sprite.transformation).intersect(mask)
        });
        let is_within = |shown: &Bounds<ScaledPixels>| {
            let mut all = self.bounds.iter();
            shown.is_empty() || all.any(|bounds| bounds.intersect(shown) == *shown)
        };
        shown.filter(|shown| !is_within(shown)).collect()
    }
}

/// Where a sprite is drawn, turned and moved.
fn transformed(
    bounds: Bounds<ScaledPixels>,
    transformation: &TransformationMatrix,
) -> Bounds<ScaledPixels> {
    let corners = [
        bounds.origin,
        bounds.top_right(),
        bounds.bottom_left(),
        bounds.bottom_right(),
    ]
    .map(|corner| {
        let [x, y] = [corner.x.0, corner.y.0];
        let [across, down] = transformation.rotation_scale;
        let [left, top] = transformation.translation;
        Point::new(
            ScaledPixels(across[0] * x + across[1] * y + left),
            ScaledPixels(down[0] * x + down[1] * y + top),
        )
    });
    let across = corners.map(|corner| corner.x.0);
    let down = corners.map(|corner| corner.y.0);
    let least = |all: [f32; 4]| ScaledPixels(all.into_iter().fold(f32::INFINITY, f32::min));
    let most = |all: [f32; 4]| ScaledPixels(all.into_iter().fold(f32::NEG_INFINITY, f32::max));
    Bounds::from_corners(
        Point::new(least(across), least(down)),
        Point::new(most(across), most(down)),
    )
}

/// The whole pixels of the display that hold these, with some room around them.
fn whole_pixels(bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
    const ROOM: f32 = 2.;
    let least = bounds.origin.map(|at| ScaledPixels((at.0 - ROOM).floor()));
    let most = bounds
        .bottom_right()
        .map(|at| ScaledPixels((at.0 + ROOM).ceil()));
    Bounds::from_corners(least, most)
}

/// The same places with those that touch made one, so that nothing is drawn twice in any.
fn apart(mut all: Vec<Bounds<ScaledPixels>>) -> Vec<Bounds<ScaledPixels>> {
    let mut at = 0;
    while at < all.len() {
        let own = all[at];
        let other = (at + 1..all.len()).find(|other| all[*other].intersects(&own));
        match other {
            // What it is now may touch one that it did not before.
            Some(other) => {
                all[at] = own.union(&all.swap_remove(other));
                at = 0;
            }
            None => at += 1,
        }
    }
    all
}

impl SpriteAnimation {
    /// Where `sprite` is drawn at `elapsed`.
    fn reaches(&self, sprite: &MonochromeSprite, elapsed: Duration) -> Bounds<ScaledPixels> {
        let pose = self
            .transformation
            .at(elapsed, self.epoch, self.bounds.size);
        transformed(sprite.bounds, &self.matrix(pose))
    }

    /// The sprite's own matrix at `pose`, in what it is painted in.
    fn matrix(&self, pose: Transformation) -> TransformationMatrix {
        let own = pose.into_matrix(self.bounds.center(), self.scale_factor);
        self.around.map_or(own, |around| around.matrix(own))
    }

    pub(crate) fn new(
        transformation: TimedTransformation,
        bounds: Bounds<Pixels>,
        scale_factor: f32,
        epoch: Instant,
    ) -> Self {
        Self {
            transformation,
            bounds,
            scale_factor,
            epoch,
            base_color: Hsla::default(),
            sprite_index: usize::MAX,
            around: None,
        }
    }
}

impl MonochromeSprite {
    /// Where it shows, which is elsewhere than it was laid out where it turns, moves or is seen at another scale.
    fn shown(&self) -> Bounds<ScaledPixels> {
        self.transformation.transform_bounds(self.bounds)
    }
}

impl From<MonochromeSprite> for Primitive {
    fn from(sprite: MonochromeSprite) -> Self {
        Primitive::MonochromeSprite(sprite)
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct SubpixelSprite {
    pub order: DrawOrder,
    /// The light its letter stands in, or none. It aligns the rest to 8 bytes.
    pub animation: SpriteAnimationId,
    pub tile: AtlasTile,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub transformation: TransformationMatrix,
}

impl SubpixelSprite {
    /// Where it shows, which another scale can have elsewhere than it was laid out.
    fn shown(&self) -> Bounds<ScaledPixels> {
        self.transformation.transform_bounds(self.bounds)
    }
}

impl From<SubpixelSprite> for Primitive {
    fn from(sprite: SubpixelSprite) -> Self {
        Primitive::SubpixelSprite(sprite)
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PolychromeSprite {
    pub order: DrawOrder,
    pub pad: u32,
    pub tile: AtlasTile,
    pub grayscale: PaddedBool32,
    pub opacity: f32,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
}

impl From<PolychromeSprite> for Primitive {
    fn from(sprite: PolychromeSprite) -> Self {
        Primitive::PolychromeSprite(sprite)
    }
}

#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct PaintSurface {
    pub order: DrawOrder,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub image_buffer: objc2_core_foundation::CFRetained<objc2_core_video::CVPixelBuffer>,
}

impl From<PaintSurface> for Primitive {
    fn from(surface: PaintSurface) -> Self {
        Primitive::Surface(surface)
    }
}

/// Where a platform view shows through the scene.
///
/// The view sits beneath the window's rendered content, so the renderer
/// erases everything painted earlier within these bounds, and everything
/// painted later covers the view. The view is therefore treated as opaque.
#[derive(Clone, Copy, Debug)]
pub struct PaintNativeView {
    /// The view's position among the scene's other primitives.
    pub order: DrawOrder,
    /// The view these bounds belong to.
    pub id: NativeViewId,
    /// The hitbox that decides whether a mouse position reaches the view.
    pub hitbox_id: HitboxId,
    /// Where the view is laid out, before clipping.
    pub bounds: Bounds<ScaledPixels>,
    /// The clip applied to the view.
    pub content_mask: ContentMask<ScaledPixels>,
    /// The color to show where the view has not caught up with these bounds,
    /// or a transparent color for none.
    pub background: Hsla,
    /// Rounds the view's corners, and so what shows of it.
    pub corner_radii: Corners<ScaledPixels>,
}

impl From<PaintNativeView> for Primitive {
    fn from(native_view: PaintNativeView) -> Self {
        Primitive::NativeView(native_view)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathCurve {
    pub p0: Point<f32>,
    pub p1: Point<f32>,
    pub a: Point<f32>,
    pub b: Point<f32>,
    pub sign: f32,
    pub pad: u32, // align to 8 bytes
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathPaint {
    /// The path's bounds, in device pixels.
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Background,
    pub even_odd: PaddedBool32,
    pub pad: u32, // align to 8 bytes
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathTile {
    pub paint: u32,
    pub curve_start: u32,
    pub curve_count: u32,
    pub backdrop: i32,
    pub top_left: Point<f32>,
    pub bottom_right: Point<f32>,
    pub reference: Point<f32>,
    pub curves_top_left: Point<f32>,
    pub curves_bottom_right: Point<f32>,
}

#[derive(Clone, Debug)]
#[expect(missing_docs)]
pub struct PaintedPath {
    order: DrawOrder,
    bounds: Bounds<ScaledPixels>,
    tiles: Rc<PathTiles>,
    /// How far from where its tiles are it lies, once it is so many times as large.
    moved: Point<ScaledPixels>,
    times: f32,
    paint: PathPaint,
}

#[expect(missing_docs)]
impl PaintedPath {
    /// Bins `path` into tiles, to be filled with `color` within `content_mask`.
    pub fn new(
        path: Path,
        scale_factor: f32,
        content_mask: ContentMask<Pixels>,
        color: Background,
    ) -> Self {
        let content_mask = content_mask.scale(scale_factor);
        let mut tiles = path.bin(scale_factor);
        tiles.retain_visible(content_mask.bounds);
        let paint = PathPaint {
            bounds: tiles.bounds(),
            content_mask,
            color,
            even_odd: path.even_odd().into(),
            pad: 0,
        };
        Self {
            order: 0,
            bounds: tiles.painted_bounds(),
            tiles: Rc::new(tiles),
            moved: Point::default(),
            times: 1.,
            paint,
        }
    }

    /// The same as another scale shows it, by the tiles it has.
    fn stretched(mut self, to: &ElementScale) -> Self {
        self.moved = to.point(self.moved);
        self.times *= to.scale;
        self.bounds = to.bounds(self.bounds);
        self.paint.bounds = to.bounds(self.paint.bounds);
        self.paint.content_mask = to.mask(self.paint.content_mask);
        self
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.tiles().len()
    }

    pub fn append_to(
        &self,
        paints: &mut Vec<PathPaint>,
        curves: &mut Vec<PathCurve>,
        tiles: &mut Vec<PathTile>,
    ) {
        let paint_index = paints.len() as u32;
        let curve_start = curves.len() as u32;
        paints.push(self.paint);
        let (times, by) = (self.times, self.moved.map(|by| by.0));
        let at = |place: Point<f32>| place.map(|own| own * times) + by;
        let own = self.tiles.curves().iter();
        curves.extend(own.map(|curve| PathCurve {
            p0: at(curve.p0),
            p1: at(curve.p1),
            // These are the curve's shape, wherever that is.
            a: curve.a.map(|own| own * times),
            b: curve.b.map(|own| own * times),
            ..*curve
        }));
        tiles.extend(self.tiles.tiles().iter().map(|tile| PathTile {
            paint: paint_index,
            curve_start: curve_start + tile.curve_start,
            top_left: at(tile.top_left),
            bottom_right: at(tile.bottom_right),
            reference: at(tile.reference),
            curves_top_left: at(tile.curves_top_left),
            curves_bottom_right: at(tile.curves_bottom_right),
            ..*tile
        }));
    }
}

impl From<PaintedPath> for Primitive {
    fn from(path: PaintedPath) -> Self {
        Primitive::Path(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AtlasTextureKind, TileId, Transformation, point, size};

    fn square(x: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(0.)),
            size: size(ScaledPixels(10.), ScaledPixels(10.)),
        }
    }

    fn quad(x: f32) -> Quad {
        Quad {
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            ..Default::default()
        }
    }

    fn underline(x: f32) -> Underline {
        Underline {
            order: 0,
            pad: 0,
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            color: Hsla::default(),
            thickness: ScaledPixels(1.),
            wavy: false.into(),
        }
    }

    /// A sprite that grows and shrinks at `at` in a window of 100 pixels a side, as it is laid out.
    fn pulse(at: Point<ScaledPixels>) -> (MonochromeSprite, SpriteAnimation) {
        let bounds = Bounds::new(at, size(ScaledPixels(10.), ScaledPixels(10.)));
        let window = size(ScaledPixels(100.), ScaledPixels(100.));
        let sprite = MonochromeSprite {
            order: 0,
            animation: SpriteAnimationId(0),
            tile: AtlasTile {
                texture_id: AtlasTextureId {
                    index: 0,
                    kind: AtlasTextureKind::Monochrome,
                },
                tile_id: TileId(0),
                padding: 0,
                bounds: Bounds::default(),
            },
            bounds,
            content_mask: ContentMask {
                bounds: Bounds::new(Point::default(), window),
            },
            color: Hsla::default(),
            transformation: TransformationMatrix::unit(),
        };
        let moves = TimedTransformation::new(Duration::from_secs(1))
            .from(Transformation::scale(size(1., 1.)))
            .to(Transformation::scale(size(3., 3.)));
        let lies = bounds.map(|side| crate::px(side.0));
        (sprite, SpriteAnimation::new(moves, lies, 1., Instant::now()))
    }

    /// A mark that moves in what is scaled stays where that shows it, also as it is drawn as it was.
    #[test]
    fn a_mark_moves_within_the_scale_it_is_in() {
        let at = |x: f32, y: f32| point(ScaledPixels(x), ScaledPixels(y));
        let half = ElementScale::around(at(20., 0.), 0.5);
        assert_eq!(half.moved(at(8., 2.)).point(at(48., 42.)), at(38., 22.));
        let mut scene = Scene::default();
        let (sprite, animation) = pulse(at(40., 40.));
        scene.element_scale = Some(half);
        scene.insert_animated_sprite(sprite, animation);
        scene.element_scale = None;
        scene.finish();
        // Half of its second on it is twice as large, around its middle, which shows at 32.5, 22.5.
        let lies = |scene: &mut Scene| {
            scene.advance_animations(Duration::from_millis(500));
            let sprite = scene.monochrome_sprites[0];
            transformed(sprite.bounds, &sprite.transformation)
        };
        let due = |left: f32, top: f32| {
            let side = ScaledPixels(10.);
            Bounds::new(at(left, top), size(side, side))
        };
        let near = |one: Bounds<ScaledPixels>, other: Bounds<ScaledPixels>| {
            let corner = one.origin - other.origin;
            let far = (one.size.width - other.size.width).0.abs();
            corner.x.0.abs() < 0.01 && corner.y.0.abs() < 0.01 && far < 0.01
        };
        assert!(near(lies(&mut scene), due(27.5, 17.5)));
        let whole = 0..scene.paint_operations.len();
        let clip = Bounds::new(
            Point::default(),
            size(ScaledPixels(100.), ScaledPixels(100.)),
        );
        let mut next = Scene::default();
        let by = at(3., 4.);
        next.replay_seen(whole, &scene, Seen::Moved(SceneMove { by, clip }), None);
        next.finish();
        assert!(near(lies(&mut next), due(30.5, 21.5)));
        // Seen at another size as it was drawn, it goes on where that shows it.
        let twice = ElementScale::around(at(10., 10.), 2.);
        let mut seen = Scene::default();
        seen.replay_seen(
            0..scene.paint_operations.len(),
            &scene,
            Seen::Stretched(twice, clip),
            None,
        );
        seen.finish();
        let shown = lies(&mut seen);
        let larger = Bounds::new(at(45., 25.), size(ScaledPixels(20.), ScaledPixels(20.)));
        assert!(near(shown, larger), "{shown:?}");
    }

    #[test]
    fn what_moves_at_the_edges_is_told_of_within_the_window() {
        // As large as a window comes out whose size was a third of a pixel off.
        let viewport = size(ScaledPixels(100.00001), ScaledPixels(99.99999));
        let window = Bounds::new(
            Point::default(),
            size(ScaledPixels(100.), ScaledPixels(100.)),
        );
        for (x, y) in [(0., 0.), (90., 0.), (0., 90.), (90., 90.), (45., 90.)] {
            let mut scene = Scene::default();
            let (sprite, animation) = pulse(point(ScaledPixels(x), ScaledPixels(y)));
            scene.insert_animated_sprite(sprite, animation);
            scene.finish();
            let part = scene.moving_part(Duration::ZERO, &[], viewport).unwrap();
            assert_eq!(part.bounds.len(), 1);
            let told = part.bounds[0];
            assert_eq!(told.intersect(&window), told, "{told:?} at {x}, {y}");
            assert!(told.intersects(&sprite.bounds));
        }
    }

    fn batch_labels(scene: &mut Scene) -> Vec<String> {
        scene.finish();
        scene.batches().map(|batch| batch.label()).collect()
    }

    #[test]
    fn a_native_view_in_a_layer_is_covered_by_what_the_layer_paints_after_it() {
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(PaintNativeView {
            order: 0,
            id: NativeViewId::for_test(1),
            hitbox_id: HitboxId::placeholder(),
            bounds: square(0.),
            content_mask: ContentMask { bounds: square(0.) },
            background: Hsla::default(),
            corner_radii: Corners::default(),
        });
        scene.insert_primitive(quad(0.));
        // A quad beside the view shares nothing with it, so it isn't held back.
        scene.insert_primitive(quad(20.));
        scene.pop_layer();
        assert_eq!(
            batch_labels(&mut scene),
            ["quads (1)", "native views (1)", "quads (2)"]
        );
    }

    #[test]
    fn a_native_view_painted_twice_is_kept_where_it_was_painted_first() {
        let native_view = |hitbox_id: HitboxId, x: f32| PaintNativeView {
            order: 0,
            id: NativeViewId::for_test(1),
            hitbox_id,
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            background: Hsla::default(),
            corner_radii: Corners::default(),
        };
        let first_hitbox = HitboxId::placeholder();
        let second_hitbox = first_hitbox.next();
        let mut scene = Scene::default();
        // The quad can't be drawn with the underline it covers, so the first
        // occurrence, painted over both, is drawn after the second, which
        // overlaps nothing.
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(native_view(first_hitbox, 0.));
        scene.insert_primitive(native_view(second_hitbox, 20.));
        scene.finish();

        let shown = scene
            .native_views
            .iter()
            .map(|native_view| native_view.bounds)
            .collect::<Vec<_>>();
        assert_eq!(shown, [square(0.)]);
    }

    #[test]
    fn layers_are_drawn_in_paint_order() {
        // A quad painted after a layer goes above it.
        let mut scene = Scene::default();
        scene.insert_primitive(quad(0.));
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(underline(5.));
        scene.pop_layer();
        scene.insert_primitive(quad(5.));
        assert_eq!(
            batch_labels(&mut scene),
            ["quads (1)", "underlines (2)", "quads (1)"]
        );

        // A layer goes above the layer painted before it.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.pop_layer();
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (1)", "quads (1)"]);
    }

    #[test]
    fn nested_layers_are_drawn_above_their_parents() {
        // A layer has one draw order, so what it paints after a nested layer
        // still goes below that layer.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        scene.insert_primitive(underline(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (2)", "quads (1)"]);

        // The same holds when the nested layer shares its parent's order.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(quad(0.));
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        scene.insert_primitive(quad(8.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["quads (3)"]);
        assert_eq!(
            scene
                .quads
                .iter()
                .map(|quad| quad.bounds)
                .collect::<Vec<_>>(),
            [square(0.), square(8.), square(5.)]
        );

        // A layer goes above the layers nested in the layer before it.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.pop_layer();
        scene.pop_layer();
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (1)", "quads (1)"]);
    }
}
