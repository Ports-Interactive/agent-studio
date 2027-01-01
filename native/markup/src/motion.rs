//! How elements move: on their way from what they showed to what the sheet has them show now
//! (`transition`), as they come (`animation`), and as long as they are there, which the window does by
//! itself without drawing them anew.
use crate::{
    computed::{Animation, Computed, Curve, Layer, Paint, Round, Transition},
    css::{Declaration, Property, What},
    page::Page,
    split::words,
    value::{self, Length, Sum, Units, between, filled},
};
use gpui_kit::{
    AbsoluteLength, App, BoxShadow, DefiniteLength, ElementId, Hsla, LetterLight, LightPasses,
    Pixels, Size, TimedTransformation, Transformation, Window, px,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

/// How something shows at a moment of an animation, beside what the sheet has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    opacity: Option<f32>,
    scale: Option<f32>,
    moved: Option<(Length, Length)>,
    /// How far in from its top, right, foot and left it shows.
    cut: Option<[Sum; 4]>,
}

/// What an element showed, and since when it goes on to what it is to show.
struct Way {
    from: Rc<Computed>,
    to: Rc<Computed>,
    began: Instant,
    /// It came at this moment.
    came: Instant,
}

/// What an element shows now.
pub struct Now {
    pub computed: Rc<Computed>,
    /// Its opacity goes up and down for as long as it is there.
    pub pulse: Option<TimedTransformation>,
    /// How what colors its letters passes over them for as long as it is there.
    pub passes: Option<LightPasses>,
    /// How much of its letters shows a while after everything began that goes on, as they pulse with it.
    pub fades: Option<Fades>,
}

fn sampled(curve: Curve, share: f32) -> f32 {
    match curve {
        Curve::Along([x1, y1, x2, y2]) => {
            let easing = gpui_kit::base::motion::Easing::cubic_bezier(x1, y1, x2, y2);
            easing.map_or(share, |easing| easing.sample(share))
        }
        Curve::Steps(steps) => (share * steps as f32).floor() / steps.max(1) as f32,
    }
}

/// What the element `path` shows of `target`, which the sheet has it come to.
pub fn shown(path: u64, target: &Rc<Computed>, window: &mut Window, cx: &mut App) -> Now {
    let plain = || Now {
        computed: target.clone(),
        pulse: None,
        passes: None,
        fades: None,
    };
    if cx.reduce_motion() || (target.transitions.is_empty() && target.animations.is_empty()) {
        return plain();
    }
    let now = cx.background_executor().now();
    let own = ElementId::NamedInteger("moving".into(), path);
    let (computed, came, moves) = window.with_global_id(own, |id, window| {
        window.with_element_state(id, |way: Option<Way>, _| {
            let mut way = way.unwrap_or_else(|| Way {
                from: target.clone(),
                to: target.clone(),
                began: now,
                came: now,
            });
            let turned = !Rc::ptr_eq(&way.to, target) && differ(&way.to, target);
            if turned {
                // From where it is by now, which may be half-way itself.
                way.from = along(&way, now, cx).0;
                way.began = now;
            }
            way.to = target.clone();
            let (computed, moves) = along(&way, now, cx);
            if !moves {
                way.from = target.clone();
            }
            ((computed, way.came, moves), way)
        })
    });
    // All of them together, as those of a page that began at once.
    let pulse = pulse(&computed, cx);
    let began = cx.global::<Page>().began;
    let fades = pulse.as_ref().map(|pulse| (began, pulse.shows));
    let pulse = pulse.map(|pulse| TimedTransformation::following(began, pulse.moves));
    let passes = passes(&computed, cx);
    let mut shows = Now {
        computed,
        pulse,
        passes,
        fades,
    };
    let mut goes_on = moves;
    let ends = |animation: &&Animation| animation.times.is_some();
    for animation in target.animations.iter().filter(ends) {
        let passed = now.saturating_duration_since(came).as_secs_f32() * 1000. - animation.after;
        let long = animation.takes * animation.times.unwrap_or(1.);
        if passed >= long && !animation.stays {
            continue;
        }
        goes_on |= passed < long;
        let share =
            (passed.clamp(0., long) / animation.takes.max(1.)).min(animation.times.unwrap_or(1.));
        let share = if share > 0. && share.fract() == 0. {
            1.
        } else {
            share.fract()
        };
        if let Some(pose) = pose_at(animation, share, target, cx) {
            let mut computed = (*shows.computed).clone();
            if let Some(opacity) = pose.opacity {
                computed.opacity = opacity;
            }
            if let Some(scale) = pose.scale {
                computed.scale = scale;
            }
            if let Some(moved) = pose.moved {
                computed.moved = moved;
            }
            computed.cut = pose.cut;
            shows.computed = Rc::new(computed);
        }
    }
    if goes_on {
        window.request_animation_frame();
    }
    shows
}

/// The same of something that is not there now: it is what it comes to at once, and goes on from that as it comes.
pub fn rests(path: u64, target: &Rc<Computed>, window: &mut Window, cx: &mut App) -> Now {
    let now = cx.background_executor().now();
    if !cx.reduce_motion() && !target.transitions.is_empty() {
        let own = ElementId::NamedInteger("moving".into(), path);
        window.with_global_id(own, |id, window| {
            window.with_element_state(id, |_: Option<Way>, _| {
                let way = Way {
                    from: target.clone(),
                    to: target.clone(),
                    began: now,
                    came: now,
                };
                ((), way)
            });
        });
    }
    Now {
        computed: target.clone(),
        pulse: None,
        passes: None,
        fades: None,
    }
}

/// Whether two looks differ in anything a transition of the later one is of.
fn differ(before: &Computed, after: &Computed) -> bool {
    after.transitions.iter().any(|transition| {
        let is = |property| transition.of.is_none_or(|of| of == property);
        (is(Property::Background) && before.layers != after.layers)
            || (is(Property::Color) && before.letters.color != after.letters.color)
            || (is(Property::Opacity)
                && (before.opacity != after.opacity || endless(before) != endless(after)))
            || (is(Property::Translate) && before.moved != after.moved)
            || (is(Property::Scale) && before.scale != after.scale)
            || (is(Property::Rotate) && before.turned != after.turned)
            || (is(Property::BoxShadow) && before.shadows != after.shadows)
            || (is(Property::ClipPath) && before.round != after.round)
            || (is(Property::Width) && before.style.size.width != after.style.size.width)
            || (is(Property::Height) && before.style.size.height != after.style.size.height)
            || (is(Property::FlexGrow) && before.style.flex_grow != after.style.flex_grow)
            || (is(Property::Top) && before.style.inset != after.style.inset)
    })
}

/// What shows at `now` of what is on its way, and whether it is not there yet.
fn along(way: &Way, now: Instant, cx: &App) -> (Rc<Computed>, bool) {
    if Rc::ptr_eq(&way.from, &way.to) {
        return (way.to.clone(), false);
    }
    let passed = now.saturating_duration_since(way.began).as_secs_f32() * 1000.;
    let mut computed = (*way.to).clone();
    let (from, to) = (&*way.from, &*way.to);
    let mut moves = false;
    for Transition { of, takes, curve } in &to.transitions {
        if passed >= *takes {
            continue;
        }
        moves = true;
        let share = sampled(Curve::Along(*curve), passed / takes);
        let is = |property| of.is_none_or(|of| of == property);
        if is(Property::Background) && from.layers != to.layers {
            computed.layers = layers_between(&from.layers, &to.layers, share);
        }
        if is(Property::Color) && from.letters.color != to.letters.color {
            let mut letters = (*computed.letters).clone();
            letters.color = between(from.letters.color, to.letters.color, share);
            computed.style.text.color = Some(letters.color);
            computed.letters = Rc::new(letters);
        }
        let mixed = |from: f32, to: f32| from + (to - from) * share;
        if is(Property::Opacity) && endless(from) == endless(to) {
            computed.opacity = mixed(from.opacity, to.opacity);
        } else if is(Property::Opacity) {
            // What stops pulsing, or begins to, does so from what shows of it now, and is the window's to
            // move only once it is there.
            let passed = now.saturating_duration_since(cx.global::<Page>().began);
            let shows = |one: &Computed| {
                let pulse = pulse(one, cx).map_or(1., |pulse| (pulse.shows)(passed));
                one.opacity * pulse
            };
            computed.opacity = mixed(shows(from), shows(to));
            computed.animations.retain(|own| own.times.is_some());
        }
        if is(Property::Scale) {
            computed.scale = mixed(from.scale, to.scale);
        }
        if is(Property::Rotate) {
            computed.turned = mixed(from.turned, to.turned);
        }
        if is(Property::Translate) {
            computed.moved = moved_between(from.moved, to.moved, share);
        }
        if is(Property::BoxShadow) && from.shadows != to.shadows {
            computed.shadows = shadows_between(&from.shadows, &to.shadows, share);
        }
        if is(Property::ClipPath)
            && let (Some(from), Some(to)) = (from.round, to.round)
        {
            computed.round = Some(Round::between(from, to, share));
        }
        let length = |from: &Option<gpui_kit::Length>, to: &Option<gpui_kit::Length>| {
            length_between(from.as_ref()?, to.as_ref()?, share)
        };
        if is(Property::Width)
            && let Some(width) = length(&from.style.size.width, &to.style.size.width)
        {
            computed.style.size.width = Some(width);
        }
        if is(Property::Height)
            && let Some(height) = length(&from.style.size.height, &to.style.size.height)
        {
            computed.style.size.height = Some(height);
        }
        if is(Property::FlexGrow) {
            let grow = |one: &Computed| one.style.flex_grow.unwrap_or(0.);
            computed.style.flex_grow = Some(mixed(grow(from), grow(to)));
        }
        if is(Property::Top) {
            let (before, after) = (&from.style.inset, &to.style.inset);
            for (to, from, after) in [
                (&mut computed.style.inset.top, &before.top, &after.top),
                (&mut computed.style.inset.right, &before.right, &after.right),
                (
                    &mut computed.style.inset.bottom,
                    &before.bottom,
                    &after.bottom,
                ),
                (&mut computed.style.inset.left, &before.left, &after.left),
            ] {
                if let Some(side) = length(from, after) {
                    *to = Some(side);
                }
            }
        }
    }
    match moves {
        true => (Rc::new(computed), true),
        false => (way.to.clone(), false),
    }
}

fn length_between(
    from: &gpui_kit::Length,
    to: &gpui_kit::Length,
    share: f32,
) -> Option<gpui_kit::Length> {
    use gpui_kit::Length::Definite;
    let mixed = |from: f32, to: f32| from + (to - from) * share;
    match (from, to) {
        (Definite(DefiniteLength::Fraction(from)), Definite(DefiniteLength::Fraction(to))) => {
            Some(gpui_kit::relative(mixed(*from, *to)).into())
        }
        (
            Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(from))),
            Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(to))),
        ) => Some(px(mixed(from.as_f32(), to.as_f32())).into()),
        _ => None,
    }
}

fn place_between(from: Length, to: Length, share: f32) -> Length {
    match (from, to) {
        (Length::Of(from), Length::Of(to)) => Length::Of(Sum {
            px: from.px + (to.px - from.px) * share,
            share: from.share + (to.share - from.share) * share,
        }),
        _ => to,
    }
}

fn moved_between(from: (Length, Length), to: (Length, Length), share: f32) -> (Length, Length) {
    (
        place_between(from.0, to.0, share),
        place_between(from.1, to.1, share),
    )
}

/// The one color a background is, clear for none.
fn plain(layers: &[Layer]) -> Option<Hsla> {
    match layers {
        [] => Some(gpui_kit::transparent_black()),
        [
            Layer {
                paint: Paint::Plain(color),
                size: None,
                ..
            },
        ] => Some(*color),
        _ => None,
    }
}

/// Colors that go around a middle, each on its way to where it is to stand. A page has that of a value of
/// its own (`@property`), a background never.
fn turned_between(from: &[Layer], to: &[Layer], share: f32) -> Option<Vec<Layer>> {
    let ([before], [after]) = (from, to) else {
        return None;
    };
    let (Paint::Conic { stops: own }, Paint::Conic { stops: to }) = (&before.paint, &after.paint)
    else {
        return None;
    };
    let stops = own.iter().zip(to).map(|((from, at), (to, place))| {
        let place = match (at, place) {
            (Some(at), Some(place)) => Some(place_between(*at, *place, share)),
            _ => *place,
        };
        (between(*from, *to, share), place)
    });
    let paint = Paint::Conic {
        stops: stops.collect(),
    };
    (own.len() == to.len()).then(|| {
        vec![Layer {
            paint,
            ..after.clone()
        }]
    })
}

fn layers_between(from: &[Layer], to: &[Layer], share: f32) -> Vec<Layer> {
    if let Some(turned) = turned_between(from, to, share) {
        return turned;
    }
    let (Some(before), Some(after)) = (plain(from), plain(to)) else {
        return to.to_vec();
    };
    let like = to.first().or(from.first());
    let Some(like) = like else {
        return Vec::new();
    };
    vec![Layer {
        paint: Paint::Plain(between(before, after, share)),
        ..like.clone()
    }]
}

fn shadows_between(from: &[BoxShadow], to: &[BoxShadow], share: f32) -> Vec<BoxShadow> {
    let clear = |shadow: &BoxShadow| BoxShadow {
        color: Hsla {
            a: 0.,
            ..shadow.color
        },
        ..*shadow
    };
    let mixed = |from: Pixels, to: Pixels| from + (to - from) * share;
    let count = from.len().max(to.len());
    (0..count)
        .filter_map(|at| {
            let (before, after) = (from.get(at), to.get(at));
            let after = after.cloned().or_else(|| before.map(clear))?;
            let before = before.cloned().unwrap_or_else(|| clear(&after));
            if before.inset != after.inset {
                return Some(after);
            }
            Some(BoxShadow {
                color: between(before.color, after.color, share),
                offset: gpui_kit::point(
                    mixed(before.offset.x, after.offset.x),
                    mixed(before.offset.y, after.offset.y),
                ),
                blur_radius: mixed(before.blur_radius, after.blur_radius),
                spread_radius: mixed(before.spread_radius, after.spread_radius),
                inset: after.inset,
            })
        })
        .collect()
}

// ---------- keyframes ----------
fn pose_of(block: &[Declaration], target: &Computed) -> Pose {
    let units = Units {
        em: target.letters.size,
        ch: target.letters.size * 0.6,
        zoom: target.zoom,
    };
    let mut pose = Pose::default();
    for declaration in block {
        let What::Property(property) = declaration.what else {
            continue;
        };
        let text = filled(&declaration.value, &target.own);
        let length = |text: &str| match value::length(text, units) {
            Some(length @ Length::Of(_)) => length,
            _ => Length::Of(Sum::default()),
        };
        match property {
            Property::Opacity => pose.opacity = value::number(&text),
            Property::Scale => pose.scale = value::number(&text),
            Property::Translate => {
                let parts = words(&text);
                let at = |at: usize| parts.get(at).map_or("0", |part| *part);
                pose.moved = Some((length(at(0)), length(at(1))));
            }
            Property::Transform => {
                let inside = text.trim().strip_prefix("translateY(");
                let inside = inside.and_then(|inside| inside.strip_suffix(')'));
                let down = inside.map_or(Length::Of(Sum::default()), length);
                pose.moved = Some((Length::Of(Sum::default()), down));
            }
            Property::ClipPath => {
                let inside = text.trim().strip_prefix("inset(");
                let Some(inside) = inside.and_then(|inside| inside.strip_suffix(')')) else {
                    continue;
                };
                let parts = words(inside);
                let of = |at: usize| {
                    let part = parts.get(at).map(|part| length(part));
                    match part {
                        Some(Length::Of(sum)) => Some(sum),
                        _ => None,
                    }
                };
                let top = of(0).unwrap_or_default();
                let right = of(1).unwrap_or(top);
                let bottom = of(2).unwrap_or(top);
                pose.cut = Some([top, right, bottom, of(3).unwrap_or(right)]);
            }
            _ => {}
        }
    }
    pose
}

/// How `target` shows once `share` of an animation has passed.
fn pose_at(animation: &Animation, share: f32, target: &Computed, cx: &App) -> Option<Pose> {
    let page = cx.global::<Page>();
    let frames = page.sheet().frames.get(&animation.name)?;
    let rests = Pose {
        opacity: Some(target.opacity),
        scale: Some(target.scale),
        moved: Some(target.moved),
        cut: None,
    };
    // Each thing goes by the moments that say something of it, and by the sheet beyond them.
    let poses: Vec<(f32, Pose)> = frames
        .iter()
        .map(|frame| (frame.at, pose_of(&frame.block, target)))
        .collect();
    let between_two = |says: &dyn Fn(&Pose) -> bool| -> (Pose, Pose, f32) {
        let before = poses
            .iter()
            .rev()
            .find(|(at, pose)| *at <= share && says(pose));
        let after = poses.iter().find(|(at, pose)| *at >= share && says(pose));
        let (from, before) = before.map_or((0., rests), |(at, pose)| (*at, *pose));
        let (to, after) = after.map_or((1., rests), |(at, pose)| (*at, *pose));
        let part = match to > from {
            true => sampled(animation.curve, (share - from) / (to - from)),
            false => 1.,
        };
        (before, after, part)
    };
    let mut pose = Pose::default();
    if poses.iter().any(|(_, pose)| pose.opacity.is_some()) {
        let (from, to, part) = between_two(&|pose| pose.opacity.is_some());
        let (from, to) = (from.opacity.unwrap_or(1.), to.opacity.unwrap_or(1.));
        pose.opacity = Some(from + (to - from) * part);
    }
    if poses.iter().any(|(_, pose)| pose.scale.is_some()) {
        let (from, to, part) = between_two(&|pose| pose.scale.is_some());
        let (from, to) = (from.scale.unwrap_or(1.), to.scale.unwrap_or(1.));
        pose.scale = Some(from + (to - from) * part);
    }
    if poses.iter().any(|(_, pose)| pose.moved.is_some()) {
        let (from, to, part) = between_two(&|pose| pose.moved.is_some());
        let none = (Length::Of(Sum::default()), Length::Of(Sum::default()));
        let moved = moved_between(from.moved.unwrap_or(none), to.moved.unwrap_or(none), part);
        pose.moved = Some(moved);
    }
    if poses.iter().any(|(_, pose)| pose.cut.is_some()) {
        let (from, to, part) = between_two(&|pose| pose.cut.is_some());
        let (from, to) = (from.cut.unwrap_or_default(), to.cut.unwrap_or_default());
        let mut sides = [Sum::default(); 4];
        for (side, (from, to)) in sides.iter_mut().zip(from.into_iter().zip(to)) {
            side.px = from.px + (to.px - from.px) * part;
            side.share = from.share + (to.share - from.share) * part;
        }
        pose.cut = Some(sides);
    }
    Some(pose)
}

// ---------- what goes on ----------
/// The animation of `computed` that has no end, which only ever lets something fade and come back.
fn endless(computed: &Computed) -> Option<&Animation> {
    let mut animations = computed.animations.iter();
    animations.find(|animation| animation.times.is_none())
}

/// Such an animation: how much of what it is of shows a while after it began, and the same as the window
/// moves it by itself.
struct Pulse {
    shows: fn(Duration) -> f32,
    moves: fn(Duration, Size<Pixels>) -> Transformation,
}

impl Pulse {
    fn of<const TAKES: u32, const LEAST: u32, const STEPS: u32>() -> Self {
        Self {
            shows: breath::<TAKES, LEAST, STEPS>,
            moves: |passed, _| Transformation::alpha(breath::<TAKES, LEAST, STEPS>(passed)),
        }
    }
}

/// Down to `LEAST` hundredths and back to all of it every `TAKES` milliseconds, in `STEPS` steps each way
/// if any.
fn breath<const TAKES: u32, const LEAST: u32, const STEPS: u32>(passed: Duration) -> f32 {
    let half = passed.as_secs_f32() * 1000. / TAKES as f32 % 1. * 2.;
    let share = if half < 1. { half } else { 2. - half };
    let curve = match STEPS {
        0 => Curve::Along([0.42, 0., 0.58, 1.]),
        steps => Curve::Steps(steps),
    };
    let least = LEAST as f32 / 100.;
    1. - (1. - least) * sampled(curve, share)
}

/// How often what passes over letters is seen to move at most: it changes their colors, and no place.
const PASSES: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// How what colors the letters of `computed` passes over them, if it does: by the places its keyframes put
/// that at, evenly from one to the next, each told from where the sheet has it stand.
fn passes(computed: &Computed, cx: &App) -> Option<LightPasses> {
    let animation = endless(computed).filter(|_| computed.on_letters)?;
    let frames = cx.global::<Page>().sheet().frames.get(&animation.name)?;
    let units = Units {
        em: computed.letters.size,
        ch: computed.letters.size * 0.6,
        zoom: computed.zoom,
    };
    let stands = computed.layers.first()?.at.0.px()?;
    let places = frames.iter().filter_map(|frame| {
        let is = |own: &&Declaration| own.what == What::Property(Property::BackgroundLeft);
        let own = frame.block.iter().find(is)?;
        let at = value::px(&filled(&own.value, &computed.own), units)?;
        Some((frame.at, px(at - stands)))
    });
    let places: Vec<(f32, Pixels)> = places.collect();
    let behind = (animation.after / animation.takes.max(1.)).rem_euclid(1.);
    (!places.is_empty()).then(|| LightPasses {
        period: Duration::from_secs_f32(animation.takes / 1000.),
        places: begun_later(&places, behind).into_iter().collect(),
        min_frame_interval: PASSES,
    })
}

/// The `places` of a round, each with its share of it, for one that is `behind` by such a share (`animation-delay`): it
/// begins with what is left of the round before.
fn begun_later(places: &[(f32, Pixels)], behind: f32) -> Vec<(f32, Pixels)> {
    let (Some(first), Some(last)) = (places.first(), places.last()) else {
        return Vec::new();
    };
    if behind == 0. {
        return places.to_vec();
    }
    let (from, to) = ((0., first.1), (1., last.1));
    let whole: Vec<_> = [from].iter().chain(places).chain([&to]).copied().collect();
    let cut = 1. - behind;
    let mut two = whole.windows(2);
    let seam = two.find(|two| two[1].0 >= cut).map_or(last.1, |two| {
        let ((from, a), (to, b)) = (two[0], two[1]);
        let share = if to > from {
            (cut - from) / (to - from)
        } else {
            1.
        };
        a + (b - a) * share
    });
    let left = whole.iter().filter(|(at, _)| *at > cut);
    let left = left.map(|(at, place)| (at - cut, *place));
    let own = whole.iter().filter(|(at, _)| *at <= cut);
    let own = own.map(|(at, place)| (at + behind, *place));
    let both = [(0., seam)].into_iter().chain(left).chain(own);
    both.chain([(1., seam)]).collect()
}

/// How `computed` pulses, if anything of it goes on for as long as it is there.
fn pulse(computed: &Computed, cx: &App) -> Option<Pulse> {
    let animation = endless(computed)?;
    let half = pose_at(
        &Animation {
            curve: Curve::Along([0., 0., 1., 1.]),
            ..animation.clone()
        },
        0.5,
        computed,
        cx,
    )?;
    let least = (half.opacity? * 100.).round() as u32;
    let steps = matches!(animation.curve, Curve::Steps(_));
    Some(match (animation.takes as u32, least, steps) {
        (..=1500, 40, false) => Pulse::of::<1300, 40, 0>(),
        (_, 40, false) => Pulse::of::<2600, 40, 0>(),
        (_, 40, true) => Pulse::of::<2600, 40, 2>(),
        (_, 30, false) => Pulse::of::<3400, 30, 0>(),
        (..=1500, _, _) => Pulse::of::<1300, 50, 0>(),
        _ => Pulse::of::<2600, 50, 0>(),
    })
}

// ---------- a color on its way ----------
thread_local! {
    /// The colors around that are on their way: what is to be, and what shows.
    static TINTS: RefCell<Vec<(Hsla, Hsla)>> = const { RefCell::new(Vec::new()) };
    /// What pulses around what is drawn now.
    static PULSE: RefCell<Option<TimedTransformation>> = const { RefCell::new(None) };
    /// How letters around that pulse with it, and the color they do that in.
    static FADING: std::cell::Cell<Option<(Fades, Hsla)>> = const { std::cell::Cell::new(None) };
}

/// How much of what pulses shows a while after a moment.
pub type Fades = (Instant, fn(Duration) -> f32);

/// How letters of `color` pulse here: with what they are in, whose letters have another color.
pub fn fading(color: Hsla) -> Option<Fades> {
    let around = FADING.get().filter(|(_, own)| *own != color);
    around.map(|(fades, _)| fades)
}

/// A light of one color, by which letters pulse.
pub fn pulses_in(color: Hsla, fades: Option<Fades>) -> LetterLight {
    LetterLight {
        colors: [(color, px(0.))].into_iter().collect(),
        fades,
        ..LetterLight::default()
    }
}

/// Does `within` while letters of that color pulse by themselves.
pub fn in_fading<R>(fades: Option<(Fades, Hsla)>, within: impl FnOnce() -> R) -> R {
    if fades.is_none() {
        return within();
    }
    let before = FADING.replace(fades);
    let result = within();
    FADING.set(before);
    result
}

/// Does `within` while what takes the color `to` from around it shows `shown`.
pub fn in_tint<R>(tint: Option<(Hsla, Hsla)>, within: impl FnOnce() -> R) -> R {
    let Some(tint) = tint else {
        return within();
    };
    TINTS.with_borrow_mut(|tints| tints.push(tint));
    let result = within();
    TINTS.with_borrow_mut(|tints| tints.pop());
    result
}

/// A color as it shows now: what is taken from an element whose color is on its way goes with it.
pub fn tinted(color: Hsla) -> Hsla {
    TINTS.with_borrow(|tints| {
        let own = tints.iter().rev().find(|(to, _)| *to == color);
        own.map_or(color, |(_, shown)| *shown)
    })
}

/// Does `within` while all that is drawn pulses.
pub fn in_pulse<R>(pulse: Option<TimedTransformation>, within: impl FnOnce() -> R) -> R {
    if pulse.is_none() {
        return within();
    }
    let before = PULSE.replace(pulse);
    let result = within();
    PULSE.replace(before);
    result
}

pub fn pulsing() -> Option<TimedTransformation> {
    PULSE.with_borrow(|pulse| *pulse)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{El, Face, Own, el};
    use gpui_kit::{
        AppContext as _, Bounds, Context, FontFallbacks, FontFeatures, IntoElement, Render,
        TestAppContext, VisualTestContext, point, size,
    };
    use std::cell::Cell;

    const SHEET: &str = "
        .box { width: 100px; height: 20px; color: #000000; transition: color 100ms linear, opacity 0.1s linear; }
        .box.on { color: #ffffff; opacity: 0.5 }
        .box b { display: block; height: 10px }
        .comes { height: 20px; animation: comes 100ms linear }
        .goes { height: 20px; background: #ff0000; animation: goes 2.6s ease-in-out infinite }
        .round { width: 20px; clip-path: circle(50%); transition: clip-path 100ms linear }
        .small .round { clip-path: circle(20%) }
        .turns { height: 20px; background: conic-gradient(#ff0000 var(--at, 0%), #0000ff 0); transition: background 100ms linear }
        .light { position: relative; width: 14px; height: 14px }
        .light b { display: block; position: absolute; inset: 0 }
        .light .ring { border-radius: 99px; background: conic-gradient(#ff0000 var(--at), #0000ff 0); mask: radial-gradient(farthest-side, transparent 75%, #000 78%) }
        .light .dot { background: #ff0000; clip-path: circle(17.86%) }
        .light.on .dot { animation: goes 2.6s ease-in-out infinite }
        .rests { height: 20px; background: #00ff00; transition: opacity 0.1s linear, background 0.1s linear }
        .rests.on { background: #ff0000; animation: goes 2.6s ease-in-out infinite }
        @keyframes comes { from { opacity: 0; translate: 0 10px } }
        @keyframes goes { 50% { opacity: 0.4 } }
        .room { container-type: inline-size }
        .room i { display: block; height: 10px }
        @container (max-width: 100px) { .room i { height: 30px } }
        .ringed { display: grid; place-items: center; width: 46px; height: 40px }
        .ringed::before { content: ''; width: 30px; height: 30px; outline: 2px solid #ff0000; outline-offset: 1px }
        .lined { position: relative; padding: 5px 0 }
        .lined::before { content: ''; position: absolute; left: 10px; top: 0; bottom: 0; width: 1px; background: #ff0000 }
        .lined::after { content: ''; position: absolute; left: 0; bottom: 0; width: 3px; height: 2px; background: #0000ff }
        .sweeps { width: 200px; height: 20px; color: #000000; background: linear-gradient(90deg, currentcolor 980px, #ff0000 1045px, #ffffff 1070px, #ff0000 1095px, currentcolor 1160px) -1200px 0 / 2200px 100%; background-clip: text; animation: sweep 4s linear infinite }
        .sweeps.later { animation-delay: calc(var(--place, 0) * 0.5s - 400s) }
        .lit { width: 200px; height: 20px; color: #000000; background-image: linear-gradient(270deg, #ff0000, #0000ff 25%, currentcolor 75%); background-clip: text }
        .tag { height: 20px; color: #0000ff; background: #ff0000; animation: goes 2.6s ease-in-out infinite }
        .tag s { color: #00ff00 }
        .grows { width: 100px; height: 20px; background: #ff0000; transform-origin: right; animation: grows 100ms linear }
        .edge { position: relative; width: 200px; height: 34px; background: radial-gradient(50% 50% at 100% 50%, #ff0000, color-mix(in srgb, #ff0000 20%, transparent) 50%, transparent) }
        .cuts { width: 100px; height: 40px; overflow: hidden; border-radius: 8px }
        .cuts .lamp { width: 60px; height: 60px; margin: -10px 0 0 -20px; border-radius: 1px; background: radial-gradient(closest-side, #ff0000, transparent); animation: goes 2.6s ease-in-out infinite }
        .cuts .in-steps { corner-shape: notch }
        .wash { width: 200px; height: 34px; border-radius: 8px; background: linear-gradient(90deg, color-mix(in srgb, #ff0000 50%, transparent), color-mix(in srgb, #ff0000 10%, transparent) 40%, transparent); animation: goes 2.6s ease-in-out infinite }
        @keyframes sweep { from { background-position-x: -1150px } 50%, to { background-position-x: -550px } }
        @keyframes grows { from { scale: 0.5; opacity: 0 } }
        .as .tall { height: var(--high) } .as[data-ways~='one'] .tall { height: calc(var(--high) * 2) }
        .wall { display: flex; flex-wrap: wrap; gap: 3px 4px; max-width: 203px; padding: 6px 2px 5px }
        .wall i { width: 11px; height: 10px; border-radius: 2px; background: #333333; box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.22) }
        .wall .ok { background: #00ff00; transition: background-color 100ms linear }
        .wall .bad { background: #ff0000; opacity: 0.85 }
        .wall.going i { transition: background-color 0s }
        .wall.going .ok { background: #0000ff }
        .lists b:first-child { width: 7px }
        .lists:has(> i:first-child) { height: 40px }
    ";

    struct Shows(Rc<dyn Fn() -> El>);

    impl Render for Shows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            (self.0)()
        }
    }

    fn face(_: &str, _: &App) -> Rc<Face> {
        Rc::new(Face {
            family: "Test".into(),
            fallbacks: FontFallbacks::from_fonts(Vec::new()),
            features: FontFeatures::default(),
            ascent: 1.,
            descent: 0.25,
        })
    }

    /// A window that shows what `shows` makes, by a sheet of these tests.
    pub(crate) fn window(
        shows: impl Fn() -> El + 'static,
        cx: &mut TestAppContext,
    ) -> &mut VisualTestContext {
        cx.update(|cx| {
            let sheet = Rc::new(Page::read(&[SHEET]));
            Page::show(sheet, Rc::new(Own::default()), Rc::new(face), cx);
        });
        let (_, cx) = cx.add_window_view(|_, _| Shows(Rc::new(shows)));
        cx
    }

    pub(crate) fn passes(cx: &mut VisualTestContext, milliseconds: u64) {
        cx.executor()
            .advance_clock(Duration::from_millis(milliseconds));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_change_takes_its_time_and_a_color_goes_to_those_in_it(cx: &mut TestAppContext) {
        let on = Rc::new(Cell::new(false));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let (turned, told) = (on.clone(), seen.clone());
        let cx = window(
            move || {
                let told = told.clone();
                let probe = gpui_kit::canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let color = window.text_style().color;
                        told.borrow_mut().push((color.l * 100.).round());
                    },
                );
                let inner = el("b").put(probe);
                el("div.box").class_if(turned.get(), "on").child(inner)
            },
            cx,
        );
        passes(cx, 0);
        assert_eq!(seen.borrow().last(), Some(&0.));
        on.set(true);
        passes(cx, 0);
        passes(cx, 50);
        let half = *seen.borrow().last().unwrap();
        assert!((40. ..60.).contains(&half), "{:?}", seen.borrow());
        passes(cx, 60);
        assert_eq!(seen.borrow().last(), Some(&100.));
    }

    fn computed_of(sign: &'static str, cx: &mut TestAppContext) -> Rc<Computed> {
        let kept = Rc::new(RefCell::new(None));
        let told = kept.clone();
        let cx = window(
            move || {
                let told = told.clone();
                let probe = gpui_kit::canvas(
                    move |_, _, _| {
                        let around = crate::around().map(|around| around.computed().clone());
                        *told.borrow_mut() = around;
                    },
                    |_, _, _, _| {},
                );
                el(sign).put(probe)
            },
            cx,
        );
        passes(cx, 0);
        kept.take().expect("it was laid out")
    }

    #[gpui_kit::test]
    fn what_comes_goes_by_its_moments(cx: &mut TestAppContext) {
        let comes = computed_of("div.comes", cx);
        cx.update(|cx| {
            let own = &comes.animations[0];
            let at = |share: f32| pose_at(own, share, &comes, cx).unwrap();
            assert_eq!(at(0.).opacity, Some(0.));
            assert_eq!(at(0.5).opacity, Some(0.5));
            assert_eq!(at(1.).opacity, Some(1.));
            let down = |pose: Pose| match pose.moved {
                Some((_, Length::Of(sum))) => sum.px,
                _ => f32::NAN,
            };
            assert_eq!([down(at(0.)), down(at(0.5)), down(at(1.))], [10., 5., 0.]);
        });
    }

    #[gpui_kit::test]
    fn what_goes_on_is_left_to_the_window(cx: &mut TestAppContext) {
        let goes = computed_of("div.goes", cx);
        let pulse = cx.update(|cx| pulse(&goes, cx)).expect("it pulses");
        // Down to two fifths half-way, and back.
        for (milliseconds, shows) in [(0, 1.), (1300, 0.4), (2600, 1.)] {
            let passed = Duration::from_millis(milliseconds);
            assert!(((pulse.shows)(passed) - shows).abs() < 1e-3);
            let moves = format!("{:.3?}", (pulse.moves)(passed, Size::default()));
            assert_eq!(moves, format!("{:.3?}", Transformation::alpha(shows)));
        }
    }

    /// What stops pulsing goes on from what shows of it by then, and so does what begins to: nothing leaps
    /// on the way, and the window has it as soon as it is there.
    #[gpui_kit::test]
    fn a_pulse_leaves_and_comes_without_a_leap(cx: &mut TestAppContext) {
        let on = Rc::new(Cell::new(true));
        let seen = Rc::new(Cell::new((0., false)));
        let (own, told) = (on.clone(), seen.clone());
        let cx = window(
            move || {
                let told = told.clone();
                let probe = gpui_kit::canvas(
                    move |_, window, cx| {
                        let target = crate::around().expect("it is in a box").computed().clone();
                        let now = shown(7, &target, window, cx);
                        let passed = cx.background_executor().now() - cx.global::<Page>().began;
                        let pulse = match now.pulse {
                            Some(_) => breath::<2600, 40, 0>(passed),
                            None => 1.,
                        };
                        told.set((now.computed.opacity * pulse, now.pulse.is_some()));
                    },
                    |_, _, _, _| {},
                );
                el("div.rests").class_if(own.get(), "on").put(probe)
            },
            cx,
        );
        passes(cx, 0);
        let mut last = seen.get().0;
        // Five milliseconds a frame for six seconds: it turns wherever the pulse is, and twice before it has come.
        let turns = [1300, 1900, 2500, 2540, 2700, 3900, 4600, 5200];
        for at in (5..=6000).step_by(5) {
            if turns.contains(&at) {
                on.set(!on.get());
            }
            passes(cx, 5);
            let (shows, by_the_window) = seen.get();
            assert!((shows - last).abs() < 0.04, "{last} to {shows} at {at}");
            last = shows;
            let turned = turns.iter().rev().find(|turn| **turn <= at);
            let rests = turned.is_none_or(|turned| at - turned > 105);
            assert!(!rests || by_the_window == on.get(), "at {at}");
            assert!(!rests || on.get() || shows == 1., "{shows} at {at}");
        }
    }

    /// All that pulses does so together and without a leap, whenever each of it was drawn: a row whose
    /// time goes on is drawn every second, while the one under it stays as it is.
    #[gpui_kit::test]
    fn what_pulses_keeps_step_whenever_it_is_drawn(cx: &mut TestAppContext) {
        struct Goes;
        impl Render for Goes {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                el("div.goes")
            }
        }
        let rows = [cx.new(|_| Goes), cx.new(|_| Goes)];
        let own = rows.clone();
        let cx = window(
            move || {
                let kept = |row: &gpui_kit::Entity<Goes>| row.clone().kept(px(80.), 0);
                let [first, second] = own.each_ref().map(kept);
                el("div")
                    .put(first.into_any_element())
                    .put(second.into_any_element())
            },
            cx,
        );
        passes(cx, 0);
        for moment in 1..=26 {
            cx.executor().advance_clock(Duration::from_millis(200));
            if moment % 3 == 0 {
                rows[0].update(cx, |_, cx| cx.notify());
                cx.run_until_parked();
            }
            let (marks, passed) = cx.update(|window, cx| {
                let passed = cx.background_executor().now() - cx.global::<Page>().began;
                (window.moving_marks(cx), passed)
            });
            let half = passed.as_secs_f32() / 1.3 % 2.;
            let curve = Curve::Along([0.42, 0., 0.58, 1.]);
            let due = 1. - 0.6 * sampled(curve, if half < 1. { half } else { 2. - half });
            let shown: Vec<f32> = marks.iter().map(|(_, shows)| *shows).collect();
            assert_eq!(shown.len(), 2);
            let is_due = |shows: &f32| (shows - due).abs() < 1e-3;
            assert!(
                shown.iter().all(is_due),
                "{shown:?} at {passed:?}, not {due}"
            );
        }
    }

    /// The lights over letters now: the color and the place of each of their stops, in whole pixels.
    fn lights(cx: &mut VisualTestContext) -> Vec<Vec<(String, i32)>> {
        let lights = cx.update(|window, cx| window.letter_lights(cx));
        let told = |(color, at): (Hsla, Pixels)| {
            let rgb = u32::from(gpui_kit::Rgba::from(color)) >> 8;
            (format!("{rgb:06x}"), at.as_f32().round() as i32)
        };
        let lights = lights.into_iter();
        lights
            .map(|(colors, _)| colors.into_iter().map(told).collect())
            .collect()
    }

    #[gpui_kit::test]
    fn a_light_goes_over_the_letters_it_is_cut_out_by(cx: &mut TestAppContext) {
        let row = || el("div.sweeps").child("Hours on a phone");
        let cx = window(move || el("div").child(row()).child(row()), cx);
        passes(cx, 0);
        // Its brightest place begins 80 pixels before the letters.
        let brightest = |cx: &mut VisualTestContext| {
            let all = lights(cx);
            assert_eq!(all.len(), 2);
            assert_eq!(all[0], all[1], "all of them together");
            let colors: Vec<&str> = all[0].iter().map(|(color, _)| color.as_str()).collect();
            assert_eq!(colors, ["000000", "ff0000", "ffffff", "ff0000", "000000"]);
            all[0][2].1
        };
        let first = brightest(cx);
        cx.executor().advance_clock(Duration::from_millis(500));
        // 600 pixels in two seconds.
        assert_eq!(brightest(cx) - first, 150);
        let quads = cx.update(|window, _| window.painted_quads().len());
        assert_eq!(quads, 0, "it fills no box");
    }

    /// By how much its animation begins later than another's, a light is behind that one, whenever both began.
    #[gpui_kit::test]
    fn a_light_that_begins_later_is_that_far_behind(cx: &mut TestAppContext) {
        let row = |place: &'static str| el("div.sweeps.later").own("--place", place).child("Hours");
        let rows = move || {
            let first = el("div").child(el("div.sweeps").child("Hours"));
            first.children(["0", "1", "3", "8", "9"].map(row))
        };
        let cx = window(rows, cx);
        passes(cx, 0);
        let brightest = |cx: &mut VisualTestContext| -> Vec<i32> {
            let all = lights(cx).into_iter();
            all.map(|own| own[2].1).collect()
        };
        let began = brightest(cx)[0];
        // It goes 600 pixels in the first two seconds of the four a round takes, and waits there for the others. Each
        // place is half a second later, so the fourth is a whole round behind, which is where the first is.
        let mut had = 0;
        for (passed, due) in [
            (250, [75, 75, 600, 600, 75, 600]),
            (1750, [525, 525, 375, 75, 525, 375]),
            (3000, [600, 600, 600, 450, 600, 600]),
        ] {
            cx.executor()
                .advance_clock(Duration::from_millis(passed - had));
            had = passed;
            let all = brightest(cx).into_iter().map(|at| at - began);
            assert_eq!(all.collect::<Vec<_>>(), due, "after {passed} ms");
        }
    }

    #[gpui_kit::test]
    fn letters_have_the_colors_of_a_light_from_the_right(cx: &mut TestAppContext) {
        let cx = window(|| el("div.lit").child("Hours"), cx);
        passes(cx, 0);
        let of = |color: &str, at: i32| (color.to_owned(), at);
        let due = [of("000000", 50), of("0000ff", 150), of("ff0000", 200)];
        assert_eq!(lights(cx), [due]);
    }

    /// What pulses takes its letters along, each in the color it has.
    #[gpui_kit::test]
    fn letters_pulse_with_what_they_are_in(cx: &mut TestAppContext) {
        let tag = || el("div.tag").child("now").child(el("s").child("12m"));
        let cx = window(tag, cx);
        passes(cx, 0);
        cx.executor().advance_clock(Duration::from_millis(700));
        let (marks, lights) =
            cx.update(|window, cx| (window.moving_marks(cx), window.letter_lights(cx)));
        assert_eq!((marks.len(), lights.len()), (1, 2));
        for (_, shows) in &lights {
            assert!(
                (shows - marks[0].1).abs() < 1e-3 && *shows < 0.95,
                "{shows}"
            );
        }
        let colors = lights
            .iter()
            .map(|(colors, _)| gpui_kit::Rgba::from(colors[0].0));
        let colors: Vec<[f32; 3]> = colors.map(|own| [own.r, own.g, own.b]).collect();
        assert_eq!(colors, [[0., 0., 1.], [0., 1., 0.]]);
    }

    /// A box that holds nothing fades by itself, and one with something in it as one picture.
    #[gpui_kit::test]
    fn only_what_holds_something_fades_as_one_picture(cx: &mut TestAppContext) {
        let full = Rc::new(Cell::new(false));
        let own = full.clone();
        let cx = window(
            move || {
                let faint = el("div.goes").style("opacity: 0.38; animation: none");
                match own.get() {
                    true => faint.child("Hours"),
                    false => faint,
                }
            },
            cx,
        );
        let drawn = |cx: &mut VisualTestContext| {
            passes(cx, 0);
            cx.update(|window, _| {
                let scene = window.rendered_scene();
                let ground = scene.quads[0].background.as_solid().unwrap();
                (scene.group_opacities.len(), (ground.a * 100.).round())
            })
        };
        assert_eq!(drawn(cx), (0, 38.));
        full.set(true);
        assert_eq!(drawn(cx), (2, 100.));
    }

    #[gpui_kit::test]
    fn what_grows_as_it_comes_does_so_from_where_it_stands(cx: &mut TestAppContext) {
        let seen = Rc::new(Cell::new((0., 0., (0., 0.))));
        let told = seen.clone();
        let cx = window(
            move || {
                let told = told.clone();
                told_of(el("div.grows"), move |own| {
                    told.set((own.scale, own.opacity, own.origin));
                })
            },
            cx,
        );
        passes(cx, 0);
        assert_eq!(seen.get(), (0.5, 0., (1., 0.5)));
        passes(cx, 50);
        let (scale, opacity, _) = seen.get();
        assert!((scale - 0.75).abs() < 0.01 && (opacity - 0.5).abs() < 0.01);
        passes(cx, 60);
        assert_eq!(seen.get(), (1., 1., (1., 0.5)));
    }

    /// A light at an edge is one small mask, however large its box is, and one that pulses is moved by the
    /// window.
    #[gpui_kit::test]
    fn a_light_is_a_mask(cx: &mut TestAppContext) {
        let cx = window(|| el("div").child(el("div.edge")).child(el("div.wash")), cx);
        passes(cx, 0);
        let marks = cx.update(|window, cx| window.moving_marks(cx));
        assert_eq!(marks.len(), 1, "the one that pulses");
        assert_eq!(
            marks[0].0.size.width.as_f32(),
            200. * cx.update(|window, _| window.scale_factor())
        );
    }

    /// Where a light begins and how far it goes is told by all of its box, whatever cuts that and whatever its own
    /// corners are.
    #[gpui_kit::test]
    fn a_light_that_is_cut_stays_where_it_is(cx: &mut TestAppContext) {
        let lamp = |sign: &'static str| el("div.cuts").child(el(sign));
        let all = move || {
            el("div")
                .child(lamp("div.lamp"))
                .child(lamp("div.lamp.in-steps"))
        };
        let cx = window(all, cx);
        passes(cx, 0);
        let marks = cx.update(|window, cx| window.moving_marks(cx));
        let places = marks.iter().map(|own| own.0.map(|side| side.as_f32()));
        let scale = cx.update(|window, _| window.scale_factor());
        let of = |top: f32| Bounds {
            origin: point(-20. * scale, (top - 10.) * scale),
            size: size(60. * scale, 60. * scale),
        };
        assert_eq!(places.collect::<Vec<_>>(), [of(0.), of(40.)]);
    }

    /// The box `own`, of which `tells` hears what shows now.
    fn told_of(own: El, tells: impl Fn(&Computed) + 'static) -> El {
        let probe = gpui_kit::canvas(
            move |_, window, cx| {
                let target = crate::around().expect("it is in a box").computed().clone();
                tells(&shown(7, &target, window, cx).computed);
            },
            |_, _, _, _| {},
        );
        own.put(probe)
    }

    /// How far the colors that go around `shown` have come, in hundredths of the way around.
    fn turned(shown: &Computed) -> Vec<f32> {
        let [layer] = &shown.layers[..] else {
            panic!("it has one background");
        };
        let Paint::Conic { stops } = &layer.paint else {
            panic!("its colors go around");
        };
        let places = crate::computed::places(stops, 1.);
        places.iter().map(|(_, at)| (at * 100.).round()).collect()
    }

    /// What went around so far goes on from there, whichever way it is to go.
    #[gpui_kit::test]
    fn what_goes_around_comes_to_its_place_in_time(cx: &mut TestAppContext) {
        let share = Rc::new(Cell::new("20%"));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let (own, told) = (share.clone(), seen.clone());
        let cx = window(
            move || {
                let told = told.clone();
                let turns = el("div.turns").own("--at", own.get());
                told_of(turns, move |shown| *told.borrow_mut() = turned(shown))
            },
            cx,
        );
        passes(cx, 0);
        assert_eq!(*seen.borrow(), [20., 20.], "it comes as it is");
        let mut goes = |to: &'static str, after: u64| {
            share.set(to);
            passes(cx, 0);
            passes(cx, after);
            seen.borrow().clone()
        };
        assert_eq!(goes("60%", 50), [40., 40.]);
        assert_eq!(goes("60%", 60), [60., 60.]);
        assert_eq!(goes("20%", 50), [40., 40.]);
        assert_eq!(goes("80%", 25), [50., 50.], "from where it was by then");
        assert_eq!(goes("80%", 80), [80., 80.]);
    }

    /// A round that grows and shrinks in its box stays in the middle of it, and pulses on as it does.
    #[gpui_kit::test]
    fn a_round_grows_and_shrinks_where_it_is(cx: &mut TestAppContext) {
        let small = Rc::new(Cell::new(false));
        let seen = Rc::new(Cell::new(None));
        let (own, told) = (small.clone(), seen.clone());
        let cx = window(
            move || {
                let told = told.clone();
                let round = told_of(el("div.goes.round"), move |shown| told.set(shown.round));
                el("div").class_if(own.get(), "small").child(round)
            },
            cx,
        );
        passes(cx, 0);
        let marks = |cx: &mut VisualTestContext| cx.update(|window, cx| window.moving_marks(cx));
        let before = marks(cx);
        assert_eq!((seen.get(), before.len()), (Some(Round::of(0.5)), 1));
        small.set(true);
        passes(cx, 0);
        passes(cx, 50);
        // From all 20 pixels of its box to eight.
        let half = seen.get().unwrap().across(20.);
        assert!((half - 14.).abs() < 0.1, "{half}");
        assert_eq!(marks(cx)[0].0, before[0].0, "its box stays where it was");
        assert!(marks(cx)[0].1 < before[0].1, "it breathes on");
        passes(cx, 60);
        assert_eq!(seen.get(), Some(Round::of(0.2)));
    }

    /// At rest a round leaves whole pixels free at either side, and nearly the size it has by the sheet; on
    /// its way from one size to another it leaps to none.
    #[test]
    fn a_round_rests_on_whole_pixels() {
        let across = |share: f32, side: f32| Round::of(share).across(side);
        // A box of 14 pixels on a display at 150%, which are 21 of its own.
        assert_eq!(
            [0.5, 0.3571, 0.2857, 0.1786].map(|share| across(share, 21.)),
            [21., 15., 11., 7.]
        );
        for side in [8_f32, 10., 14., 17.5, 21., 24.5, 28., 35.] {
            for hundredths in 5..=50 {
                let share = hundredths as f32 / 100.;
                let free = (side.ceil() - across(share, side)) / 2.;
                assert_eq!(free, free.round(), "{share} of {side}");
                let off = across(share, side) - 2. * share * side;
                assert!((-1.01..1.01).contains(&off), "{share} of {side}: {off}");
            }
        }
        let on_its_way = |along| Round::between(Round::of(0.5), Round::of(0.1786), along);
        let sizes = [0., 0.25, 0.5, 1.].map(|along| on_its_way(along).across(21.));
        assert_eq!(sizes, [21., 17.5, 14., 7.]);
        // Turned back halfway, it goes on from what showed by then.
        let back = Round::between(on_its_way(0.5), Round::of(0.5), 0.);
        assert!((back.across(21.) - 14.).abs() <= 1., "{back:?}");
    }

    /// A ring and the round in it stand around one middle, on whole pixels of the display, wherever they were
    /// laid out: every other line of a list begins between two of them. A round that does not pulse is drawn
    /// as one that does, and a ring that is whole as one in parts.
    #[gpui_kit::test]
    fn a_ring_and_the_round_in_it_stand_around_one_middle(cx: &mut TestAppContext) {
        gpui_kit::use_browser_layout();
        let laid = Rc::new(Cell::new((0., "40%")));
        let own = laid.clone();
        let cx = window(
            move || {
                let (at, share) = own.get();
                let ring = || el("b.ring").own("--at", share);
                let light = |of: &'static str| el(of).child(ring()).child(el("b.dot"));
                el("div")
                    .style(format!("margin-left: {at}px; padding-top: {at}px"))
                    .child(light("div.light.on"))
                    .child(light("div.light"))
            },
            cx,
        );
        cx.update(|window, _| window.set_scale_factor(1.5));
        for at in [0., 0.25, 0.4, 0.5, 1., 7.3] {
            for share in ["0%", "40%", "100%"] {
                laid.set((at, share));
                passes(cx, 0);
                cx.update(|window, _| {
                    let scene = window.rendered_scene();
                    let dots = &scene.monochrome_sprites;
                    assert_eq!(dots.len(), 2);
                    assert_eq!(dots[0].tile, dots[1].tile, "the still one is another");
                    let parts = scene.paths.len() / 2;
                    assert_eq!(parts, if share == "40%" { 2 } else { 1 });
                    for (ring, dot) in scene.paths.chunks(parts).zip(dots) {
                        let mut curves = Vec::new();
                        for part in ring {
                            part.append_to(&mut Vec::new(), &mut curves, &mut Vec::new());
                        }
                        let ends = |of: fn(&gpui_kit::Point<f32>) -> f32| {
                            let all = curves.iter().flat_map(|curve| [curve.p0, curve.p1]);
                            let all = all.map(|point| of(&point));
                            let least = all.clone().fold(f32::INFINITY, f32::min);
                            (least, all.fold(0., f32::max))
                        };
                        let middle = dot.bounds.center().map(|at| at.as_f32());
                        for ((from, to), middle) in [
                            (ends(|point| point.x), middle.x),
                            (ends(|point| point.y), middle.y),
                        ] {
                            let told = format!("{from} to {to} around {middle}, at {at}");
                            let is_whole = |side: f32| (side - side.round()).abs() < 0.05;
                            assert!(is_whole(from) && is_whole(to), "{told}");
                            assert!(((from + to) / 2. - middle).abs() < 0.05, "{told}");
                            assert!((to - from - 21.).abs() < 0.1, "{told}");
                        }
                    }
                });
            }
        }
    }

    /// A kept view that lies elsewhere is drawn anew as it is placed, after everything was laid out.
    #[gpui_kit::test]
    fn a_view_that_is_drawn_as_it_is_placed_has_the_letters_around_it(cx: &mut TestAppContext) {
        struct Tells(Rc<RefCell<Vec<f32>>>);
        impl Render for Tells {
            fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let size = window.text_style().font_size.to_pixels(window.rem_size());
                self.0.borrow_mut().push(size.as_f32());
                el("b")
            }
        }
        let sizes = Rc::new(RefCell::new(Vec::new()));
        let lower = Rc::new(Cell::new(false));
        let view = cx.new(|_| Tells(sizes.clone()));
        let own = lower.clone();
        let cx = window(
            move || {
                let kept = view.clone().kept(px(80.), 0).into_any_element();
                let letters = el("div")
                    .style("font-size: 11px")
                    .child(el("div").put(kept));
                let above = own.get().then(|| el("div").style("height: 7.5px"));
                el("div").children(above).child(letters)
            },
            cx,
        );
        passes(cx, 0);
        lower.set(true);
        passes(cx, 0);
        let sizes = sizes.borrow();
        assert!(sizes.len() > 1, "it was not drawn again");
        assert!(sizes.iter().all(|size| *size == 11.), "{sizes:?}");
    }

    /// Text is set as the sheet has it, whatever stands between two of its elements sets.
    #[gpui_kit::test]
    fn an_element_in_a_view_has_the_letters_of_the_sheet(cx: &mut TestAppContext) {
        use gpui_kit::{ParentElement as _, Styled as _};
        let size = Rc::new(Cell::new(0.));
        let told = size.clone();
        let cx = window(
            move || {
                let told = told.clone();
                let probe = gpui_kit::canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let size = window.text_style().font_size.to_pixels(window.rem_size());
                        told.set(size.as_f32());
                    },
                );
                let view = gpui_kit::div().text_size(px(30.)).child(el("b").put(probe));
                el("div").style("font-size: 11px").put(view)
            },
            cx,
        );
        passes(cx, 0);
        assert_eq!(size.get(), 11.);
    }

    /// Text is told once, wherever it stands, and a mark by what it says: the outermost element of a view,
    /// which nothing lays out, as well as those in it.
    #[gpui_kit::test]
    fn what_shows_is_told_to_assistive_technology(cx: &mut TestAppContext) {
        let shown = Rc::new(Cell::new(0));
        let own = shown.clone();
        let cx = window(
            move || match own.get() {
                0 => el("p").child("No tray here."),
                _ => {
                    let press = el("button")
                        .press(|_, _, _| {})
                        .title("Ends it")
                        .child("Stop");
                    let alert = el("p").role("alert").child("It failed.");
                    let mark = el("i").title("Seen");
                    el("div").child(press).child(alert).child(mark)
                }
            },
            cx,
        );
        cx.simulate_accessibility_activation();
        let mut told = |of: usize| {
            shown.set(of);
            passes(cx, 0);
            let tree = cx.update(|window, _| window.debug_a11y_tree_json());
            let tree: serde_json::Value = serde_json::from_str(&tree.expect("a tree")).unwrap();
            let nodes = tree["nodes"].as_object().expect("its nodes").values();
            let told = nodes.filter_map(|node| {
                let of = |part: &str| node["aria"][part].as_str();
                Some(
                    [
                        of("role")?,
                        // Plain text is what a label holds, not what it is called.
                        of("label").or_else(|| of("value"))?,
                        of("description").unwrap_or_default(),
                    ]
                    .join("|"),
                )
            });
            let mut told = told.collect::<Vec<_>>();
            told.sort();
            told
        };
        assert_eq!(told(0), ["Label|No tray here.|"]);
        assert_eq!(
            told(1),
            ["Alert|It failed.|", "Button|Stop|Ends it", "Label|Seen|"]
        );
    }

    #[gpui_kit::test]
    fn an_element_knows_what_it_holds_by_its_place(cx: &mut TestAppContext) {
        let first = Rc::new(Cell::new(true));
        let high = Rc::new(Cell::new(px(0.)));
        let (own, told) = (first.clone(), high.clone());
        let cx = window(
            move || {
                let told = told.clone();
                let lists = el("div.lists").lies(move |bounds, _, _| told.set(bounds.size.height));
                el("div").child(match own.get() {
                    true => lists.child(el("i")).child(el("b")),
                    false => lists.child(el("b")).child(el("i")),
                })
            },
            cx,
        );
        passes(cx, 0);
        assert_eq!(high.get(), px(40.));
        first.set(false);
        passes(cx, 0);
        assert!(high.get() < px(40.), "{:?}", high.get());
    }
}
