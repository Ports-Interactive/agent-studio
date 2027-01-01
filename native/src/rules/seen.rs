//! What a window shows: each frame as it was drawn, by its elements that have a name, its drawings and its texts, each in
//! what it is in; and how it stands now, element by element, with every letter on what lies behind it.
use super::clear::is_box;
use crate::ui::{LIES_OVER, SCROLLS};
use agent_studio_markup::rules::{Mark, May, PICTURED, Part, Rule};
use gpui_kit::{
    Bounds, Hsla, Pixels, Point, Rgba, ScaledPixels, Size, SpriteAnimationId, Window, point, px,
    size,
};
use rustc_hash::FxHasher;
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
};

/// What a thing in a frame is.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// An element, by its key. One that has only an exception has none.
    Part(String),
    /// An icon or another drawing, by which one it is.
    Drawing(String),
    Text(String),
}

/// Something in a frame.
#[derive(Clone, Debug)]
pub struct Thing {
    pub what: What,
    /// The same for the same element with every frame, and none for a text.
    pub path: u64,
    pub at: Bounds<Pixels>,
    /// The one it stands in, by its place among them all.
    pub around: Option<usize>,
    /// It does something as it is pressed.
    pub presses: bool,
    /// The rules it is an exception to, and where that is written.
    pub may: Vec<(Rule, String)>,
}

/// A frame as it was drawn once.
#[derive(Clone, Default)]
pub struct Drawn {
    /// How often it was drawn for the same frame of the display by then: only the last of these shows.
    pub pass: usize,
    /// All of it that is in sight, each right after what it is in and what stands before it there.
    pub things: Vec<Thing>,
    /// What lies over the window and is of no sheet, by its name.
    pub menus: Vec<String>,
    /// The same for two frames that look alike, but for what goes on by itself or shows for the pointer's sake.
    pub alike: u64,
    /// Where something shows for the pointer's sake.
    hints: Vec<Bounds<Pixels>>,
    /// The same as `alike` for what shows in pictures of the window, which may move by itself.
    pub pictured: u64,
    /// All that goes by, for `RULES_TOLD=again`.
    made: Vec<String>,
}

/// Where what is shown for the sake of the pointer lies: the name of what it rests on, the look at a chat it rests on, and
/// the menu of a field.
const POINTED: [&str; 5] = [
    "hint",
    "peek",
    "costs/said",
    "context/graph/said",
    "time/said",
];

/// Whether `name` is that of one of those: more may follow it, as what a hint says does.
pub fn is_pointed(name: &str) -> bool {
    POINTED.iter().any(|own| {
        let rest = name.strip_prefix(own);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '/']))
    })
}

fn pointed(named: impl Iterator<Item = (impl AsRef<str>, Bounds<Pixels>)>) -> Vec<Bounds<Pixels>> {
    let is_one = |name: &str| is_pointed(name) || name.starts_with(LIES_OVER);
    let own = named.filter(|(name, _)| is_one(name.as_ref()));
    // With its edge and what it is set in.
    own.map(|(_, at)| at.dilate(px(14.))).collect()
}

fn is_in(places: &[Bounds<Pixels>], at: Point<Pixels>) -> bool {
    places.iter().any(|own| own.contains(&at))
}

/// Whether `text` says how long something took, which goes on by itself.
pub fn is_time(text: &str) -> bool {
    let is_part = |part: &str| {
        let count = part.trim_end_matches(['h', 'm', 's']);
        count.len() + 1 == part.len() && count.bytes().all(|own| own.is_ascii_digit())
    };
    !text.is_empty() && text.split(' ').all(is_part)
}

/// Where the window shows a picture of itself, as Customize does of what one chooses: nobody reads or presses what is in
/// it, and what moves there does so by itself.
fn pictures(window: &Window) -> Vec<Bounds<Pixels>> {
    let named = window.debug_bounds().iter();
    let own = named.filter(|(name, _)| name.starts_with(PICTURED));
    own.map(|(_, at)| *at).collect()
}

fn is_pictured(pictures: &[Bounds<Pixels>], own: &Bounds<Pixels>) -> bool {
    pictures.iter().any(|picture| holds(picture, own))
}

/// Whether the text at `own` is in one of them, of which it may show a part alone: it is known by where all of it lies.
fn is_written_in(pictures: &[Bounds<Pixels>], own: &Bounds<Pixels>) -> bool {
    pictures.iter().any(|picture| picture.intersects(own))
}

fn plain(bounds: Bounds<ScaledPixels>, scale: f32) -> Bounds<Pixels> {
    bounds.map(|side| px(side.as_f32() / scale))
}

/// The texts of the last frame, without what is noted among them.
fn texts(window: &Window) -> Vec<(String, Bounds<Pixels>)> {
    let mut all = window.drawn_texts();
    all.retain(|(text, _)| Mark::read(text).is_none());
    all
}

/// What the last frame showed, each in what it is in.
fn things(window: &Window) -> Vec<Thing> {
    let mut all: Vec<Thing> = Vec::new();
    let mut within: Vec<usize> = Vec::new();
    for (text, at) in window.drawn_texts() {
        let around = within.last().copied();
        let mut add = |what: What, path: u64, presses: bool, may: Vec<(Rule, String)>| {
            all.push(Thing {
                what,
                path,
                at,
                around,
                presses,
                may,
            });
            all.len() - 1
        };
        match Mark::read(&text) {
            None => drop(add(What::Text(text), 0, false, Vec::new())),
            Some(Mark::Ends) => drop(within.pop()),
            Some(Mark::Begins(own)) => {
                let what = match own.draws {
                    true => What::Drawing(own.key.unwrap_or_default()),
                    false => What::Part(own.key.unwrap_or_default()),
                };
                within.push(add(what, own.path, own.presses, own.may));
            }
        }
    }
    all
}

impl Drawn {
    pub fn of(window: &Window, pass: usize) -> Self {
        let menus = window.debug_bounds().keys();
        let menus = menus.filter_map(|name| name.strip_prefix(LIES_OVER).map(str::to_owned));
        let mut own = Self {
            pass,
            things: things(window),
            menus: menus.collect(),
            ..Self::default()
        };
        let pictures = pictures(window);
        let mut texts = texts(window);
        let mut drawn = FxHasher::default();
        texts.retain(|(text, at)| {
            let is_drawn = is_written_in(&pictures, at);
            if is_drawn {
                (
                    text,
                    at.origin.x.as_f32() as i64,
                    at.origin.y.as_f32() as i64,
                )
                    .hash(&mut drawn);
            }
            !is_drawn
        });
        let is_pictured_text = |thing: &Thing| {
            matches!(thing.what, What::Text(_)) && is_written_in(&pictures, &thing.at)
        };
        // It has nothing in it, so the others keep what they are in.
        for thing in own.things.iter_mut().filter(|own| is_pictured_text(own)) {
            thing.what = What::Part(String::new());
        }
        let (scene, scale) = (window.rendered_scene(), window.scale_factor());
        let mut hash = FxHasher::default();
        // How long something takes goes on by itself.
        let times: Vec<_> = texts
            .iter()
            .filter(|(text, _)| is_time(text))
            .map(|(_, at)| *at)
            .collect();
        let over = window.debug_bounds().iter();
        let over = over.filter(|(name, _)| name.starts_with(LIES_OVER));
        let hints = pointed(
            own.named()
                .map(|(name, thing)| (name, thing.at))
                .chain(over.map(|(name, at)| (name.as_str(), *at))),
        );
        let is_left_out = |bounds: &Bounds<ScaledPixels>, mask: &Bounds<ScaledPixels>| {
            let at = plain(*bounds, scale).center();
            let shown = plain(bounds.intersect(mask), scale);
            is_in(&times, at) || is_in(&hints, at) || is_pictured(&pictures, &shown)
        };
        for quad in &scene.quads {
            let shown = plain(quad.bounds.intersect(&quad.content_mask.bounds), scale);
            if is_pictured(&pictures, &shown) {
                let color = quad.background.as_solid().unwrap_or_default();
                let sides = [shown.left(), shown.top(), shown.right(), shown.bottom()];
                sides.map(|side| side.as_f32() as i64).hash(&mut drawn);
                [color.h, color.s, color.l, color.a]
                    .map(|part| (part * 512.) as i32)
                    .hash(&mut drawn);
            }
        }
        own.pictured = drawn.finish();
        let tells = std::env::var_os("RULES_TOLD").is_some_and(|told| told == "again");
        let mut made = Vec::new();
        let mut add = |bounds: &Bounds<ScaledPixels>, mask: &Bounds<ScaledPixels>, color: Hsla| {
            if tells {
                made.push(format!(
                    "{} in {} {color:?}",
                    told(&plain(*bounds, scale)),
                    told(&plain(*mask, scale))
                ));
            }
            for own in [bounds, mask] {
                let sides = [own.origin.x, own.origin.y, own.size.width, own.size.height];
                sides
                    .map(|side| (side.as_f32() * 8.).round() as i64)
                    .hash(&mut hash);
            }
            [color.h, color.s, color.l, color.a]
                .map(|part| (part * 512.) as i32)
                .hash(&mut hash);
        };
        // The place where one writes comes and goes by itself.
        let is_caret = |bounds: &Bounds<ScaledPixels>| {
            let own = plain(*bounds, scale).size;
            own.width < px(2.) && own.height > px(10.) && own.height < px(30.)
        };
        let quads = scene.quads.iter().filter(|own| {
            !is_left_out(&own.bounds, &own.content_mask.bounds) && !is_caret(&own.bounds)
        });
        for quad in quads {
            let ground = quad.background.as_solid().unwrap_or_default();
            add(&quad.bounds, &quad.content_mask.bounds, ground);
            add(&quad.bounds, &quad.content_mask.bounds, quad.border_color);
        }
        let mut tiles: Vec<String> = Vec::new();
        for sprite in scene
            .subpixel_sprites
            .iter()
            .filter(|own| !is_left_out(&own.bounds, &own.content_mask.bounds))
        {
            add(&sprite.bounds, &sprite.content_mask.bounds, sprite.color);
        }
        for sprite in scene
            .monochrome_sprites
            .iter()
            .filter(|own| !is_left_out(&own.bounds, &own.content_mask.bounds))
        {
            add(&sprite.bounds, &sprite.content_mask.bounds, sprite.color);
            tiles.push(format!("{:?}", sprite.tile.tile_id));
        }
        for sprite in &scene.polychrome_sprites {
            add(&sprite.bounds, &sprite.content_mask.bounds, Hsla::default());
        }
        let shades = scene.shadows.iter();
        for shade in shades.filter(|own| !is_left_out(&own.bounds, &own.content_mask.bounds)) {
            add(&shade.bounds, &shade.content_mask.bounds, shade.color);
        }
        for group in scene
            .group_opacities
            .iter()
            .filter(|own| !is_left_out(&own.bounds, &own.content_mask.bounds))
        {
            let shows = Hsla {
                a: group.opacity.unwrap_or(1.),
                ..Hsla::default()
            };
            add(&group.bounds, &group.content_mask.bounds, shows);
        }
        tiles.hash(&mut hash);
        scene.paths.len().hash(&mut hash);
        scene.underlines.len().hash(&mut hash);
        for (text, at) in texts
            .iter()
            .filter(|(text, at)| !is_time(text) && !is_in(&hints, at.center()))
        {
            text.hash(&mut hash);
            (at.origin.x.as_f32() as i64, at.origin.y.as_f32() as i64).hash(&mut hash);
        }
        own.alike = hash.finish();
        made.push(format!(
            "{} paths, {} lines",
            scene.paths.len(),
            scene.underlines.len()
        ));
        own.made = made;
        own.hints = hints;
        own
    }

    /// Whether `other` shows something else, whatever the pointer has shown meanwhile.
    pub fn is_unlike(&self, other: &Self) -> bool {
        match self.hints == other.hints {
            true => self.alike != other.alike,
            // What lies beneath that is not to be told.
            false => !super::films::changes(self, other).is_empty(),
        }
    }

    /// What is painted in one of two frames alone.
    pub fn differs(&self, other: &Self) -> Vec<String> {
        let beyond = |one: &Self, other: &Self, sign: &str| -> Vec<String> {
            let own = one.made.iter().filter(|line| !other.made.contains(line));
            own.map(|line| format!("{sign} {line}")).take(4).collect()
        };
        [beyond(self, other, "-"), beyond(other, self, "+")].concat()
    }

    /// Its elements that have a key, by that.
    pub fn named(&self) -> impl Iterator<Item = (&str, &Thing)> {
        self.things.iter().filter_map(|thing| match &thing.what {
            What::Part(key) if !key.is_empty() => Some((&**key, thing)),
            _ => None,
        })
    }

    pub fn keyed(&self, key: &str) -> Option<&Thing> {
        self.named().find(|(own, _)| *own == key).map(|own| own.1)
    }

    /// The thing `at` and all it is in, from the inside out.
    pub fn stands(&self, at: usize) -> impl Iterator<Item = &Thing> {
        std::iter::successors(Some(&self.things[at]), |own| {
            Some(&self.things[own.around?])
        })
    }

    /// The keys of what the thing `at` is in, from the inside out, and its own.
    pub fn within(&self, at: usize) -> Vec<String> {
        let keys = self.stands(at).filter_map(|own| match &own.what {
            What::Part(key) if !key.is_empty() => Some(super::tour::plain(key)),
            _ => None,
        });
        keys.collect()
    }

    /// The key of what the thing `at` is in, or none.
    pub fn home(&self, at: usize) -> Option<&str> {
        let mut around = self.stands(at).skip(1);
        around.find_map(|own| match &own.what {
            What::Part(key) if !key.is_empty() => Some(&**key),
            _ => None,
        })
    }

    /// The exceptions the thing `at` has, by itself and by what it is drawn in, and by nothing that only lies there.
    pub fn may(&self, at: usize) -> Vec<(Rule, String)> {
        let around = self.stands(at);
        around.flat_map(|own| own.may.iter().cloned()).collect()
    }

    /// Whether the thing `at` is in something that does what it says as it is pressed.
    pub fn is_pressed(&self, at: usize) -> bool {
        self.stands(at).any(|own| own.presses)
    }

    /// All that is in the thing `at`: what it is, and how far from the corner of that it lies.
    pub fn holds(&self, at: usize) -> Vec<(What, i64, i64)> {
        let corner = self.things[at].at.origin;
        let inside = (at + 1..self.things.len())
            .take_while(|own| {
                let mut around = self.things[*own].around;
                while around.is_some_and(|around| around > at) {
                    around = self.things[around.unwrap_or_default()].around;
                }
                around == Some(at)
            })
            .map(|own| &self.things[own]);
        let inside = inside.map(|own| {
            let by = own.at.origin - corner;
            (
                own.what.clone(),
                by.x.as_f32().round() as i64,
                by.y.as_f32().round() as i64,
            )
        });
        inside.collect()
    }
}

/// Whether `part` is something that is opened over the page.
fn is_over(part: &Part) -> bool {
    const OVER: [&str; 9] = [
        "over", "drawer", "menu", "offers", "viewer", "veil", "toast", "peek", "low",
    ];
    let classes = part.sign.split('[').next().unwrap_or_default();
    OVER.iter().any(|over| has_class(classes, over))
}

fn has_class(sign: &str, class: &str) -> bool {
    sign.split('.').skip(1).any(|own| own == class)
}

/// Whether `inner` lies in `outer`, but for a pixel.
pub fn holds(outer: &Bounds<Pixels>, inner: &Bounds<Pixels>) -> bool {
    let by = px(1.);
    inner.left() >= outer.left() - by
        && inner.top() >= outer.top() - by
        && inner.right() <= outer.right() + by
        && inner.bottom() <= outer.bottom() + by
}

/// How much two lie on one another, across and down: nothing where they do not.
pub fn shared(one: &Bounds<Pixels>, other: &Bounds<Pixels>) -> Size<Pixels> {
    let own = one.intersect(other);
    size(own.size.width.max(px(0.)), own.size.height.max(px(0.)))
}

pub fn told(bounds: &Bounds<Pixels>) -> String {
    let Bounds { origin, size } = bounds;
    let [x, y, wide, high] = [origin.x, origin.y, size.width, size.height].map(Pixels::as_f32);
    format!("{wide:.1} x {high:.1} at {x:.1}, {y:.1}")
}

/// A letter as it was painted.
#[derive(Clone, Copy, Debug)]
pub struct Letter {
    pub order: u32,
    pub bounds: Bounds<Pixels>,
    /// What shows of what is drawn there.
    pub mask: Bounds<Pixels>,
    pub color: Hsla,
}

impl Letter {
    pub fn is_in_sight(&self) -> bool {
        self.color.a > 0. && self.mask.contains(&self.bounds.center())
    }
}

/// When something is painted, by its order in the scene and what it is: of one order what fills comes first, then letters,
/// then pictures, and last where a fade begins or ends.
fn when(order: u32, kind: u32) -> u32 {
    order * 4 + kind
}

/// Where a fade began, and what was under a letter and with it there.
type Fade = (usize, ([f32; 3], [f32; 3]));

/// Something painted that others lie on, or what fades together with others.
#[derive(Clone, Copy, Debug)]
enum Ground {
    Fill([f32; 4]),
    /// Its colors are not known here, as those of a picture.
    Unknown,
    /// What fades together begins, and ends with how much of it shows. Those that lie on one another have numbers of
    /// their own.
    Fades(usize),
    Faded(usize, f32),
}

/// How a window stands.
pub struct Look {
    pub room: Size<Pixels>,
    pub parts: Vec<Part>,
    /// Where each part is among them, by its path.
    pub at: HashMap<u64, usize>,
    pub texts: Vec<(String, Bounds<Pixels>)>,
    pub letters: Vec<Letter>,
    grounds: Vec<(u32, Bounds<Pixels>, Ground)>,
    /// What kind of place it shows.
    pub at_a: &'static str,
    /// What lies over the page, the topmost last.
    pub over: Vec<String>,
    /// The menus of a text and of a field, which are of no sheet, by their names.
    pub menus: Vec<String>,
    /// Where the pointer is, which lights up what it is on.
    pub pointer: Point<Pixels>,
    /// Where something shows for the sake of the pointer.
    hints: Vec<Bounds<Pixels>>,
    /// The boxes that scroll, and whether they do across and down.
    scrollers: Vec<(Bounds<Pixels>, [bool; 2])>,
}

impl Look {
    pub fn of(window: &Window, parts: Vec<Part>, opened: Vec<String>, at_a: &'static str) -> Self {
        let (scene, scale) = (window.rendered_scene(), window.scale_factor());
        let letter = |order, bounds, mask, color| Letter {
            order: when(order, 1),
            bounds: plain(bounds, scale),
            mask: plain(mask, scale),
            color,
        };
        let mut letters: Vec<Letter> = Vec::new();
        for own in &scene.subpixel_sprites {
            letters.push(letter(
                own.order,
                own.bounds,
                own.content_mask.bounds,
                own.color,
            ));
        }
        let mono = scene.monochrome_sprites.iter();
        for own in mono.filter(|own| own.animation == SpriteAnimationId::NONE) {
            letters.push(letter(
                own.order,
                own.bounds,
                own.content_mask.bounds,
                own.color,
            ));
        }
        let mut grounds = Vec::new();
        for quad in &scene.quads {
            let shown = plain(quad.bounds.intersect(&quad.content_mask.bounds), scale);
            let fill = match quad.background.as_solid() {
                Some(color) if color.a <= 0. => continue,
                Some(color) => {
                    let Rgba { r, g, b, a } = color.into();
                    Ground::Fill([r, g, b, a])
                }
                None => Ground::Unknown,
            };
            grounds.push((when(quad.order, 0), shown, fill));
        }
        for own in &scene.polychrome_sprites {
            let shown = plain(own.bounds.intersect(&own.content_mask.bounds), scale);
            grounds.push((when(own.order, 2), shown, Ground::Unknown));
        }
        for own in &scene.group_opacities {
            let shown = plain(own.bounds.intersect(&own.content_mask.bounds), scale);
            let what = own.opacity.map_or(Ground::Fades(own.slot), |shows| {
                Ground::Faded(own.slot, shows)
            });
            grounds.push((when(own.order, 3), shown, what));
        }
        grounds.sort_by_key(|(order, ..)| *order);
        let at = parts
            .iter()
            .enumerate()
            .map(|(at, part)| (part.path, at))
            .collect();
        let named = window.debug_bounds().iter();
        let scrollers = named.filter_map(|(name, at)| {
            let axes = name.strip_prefix(SCROLLS)?.split(' ').next()?;
            Some((*at, [axes.contains('x'), axes.contains('y')]))
        });
        let scrollers = scrollers.collect();
        let pictures = pictures(window);
        letters.retain(|own| !is_in(&pictures, own.bounds.intersect(&own.mask).center()));
        let mut texts = texts(window);
        texts.retain(|(_, at)| !is_written_in(&pictures, at));
        let named = window.debug_bounds().iter();
        let menus = named.filter_map(|(name, _)| name.strip_prefix(LIES_OVER).map(str::to_owned));
        let drawn = things(window);
        let keyed = drawn.iter().filter_map(|own| match &own.what {
            What::Part(key) => Some((key.clone(), own.at)),
            _ => None,
        });
        let over = window.debug_bounds().iter();
        let over = over.map(|(name, at)| (name.clone(), *at));
        let hints = pointed(keyed.chain(over));
        Self {
            menus: menus.collect(),
            at_a,
            scrollers,
            room: window.viewport_size(),
            parts,
            at,
            texts,
            letters,
            grounds,
            over: opened,
            pointer: window.mouse_position(),
            hints,
        }
    }

    /// Whether `bounds` reach out of a box that scrolls there, across and down: their reader can bring the rest into
    /// sight.
    pub fn scrolls_on(&self, bounds: &Bounds<Pixels>) -> [bool; 2] {
        let mut both = [false; 2];
        for (own, axes) in &self.scrollers {
            let on = shared(own, bounds);
            if on.width > px(0.) && on.height > px(0.) {
                both[0] |= axes[0] && (bounds.left() < own.left() || bounds.right() > own.right());
                both[1] |= axes[1] && (bounds.top() < own.top() || bounds.bottom() > own.bottom());
            }
        }
        both
    }

    pub fn around(&self, part: &Part) -> Option<&Part> {
        Some(&self.parts[*self.at.get(&part.around?)?])
    }

    /// `part` and all it stands in, from the inside out.
    pub fn stands<'a>(&'a self, part: &'a Part) -> impl Iterator<Item = &'a Part> {
        std::iter::successors(Some(part), |own| self.around(own))
    }

    /// The exception to `rule` that `part` has, or one of those it stands in.
    pub fn excepted(&self, rule: Rule, part: &Part) -> Option<May> {
        self.stands(part)
            .flat_map(|own| &own.may)
            .find(|own| own.rule == rule)
            .copied()
    }

    /// What `part` is known by and all it stands in, from the inside out: the key of each, else its sign.
    pub fn within(&self, part: &Part) -> Vec<String> {
        let names = self.stands(part).map(|own| match &own.key {
            Some(key) => super::tour::plain(&key.to_string()),
            None => super::tour::kind(own),
        });
        names.collect()
    }

    /// What `part` is in that was opened over the page, the nearest of those, or nothing for one on the page itself:
    /// what is in one lies over all of the others.
    pub fn layer(&self, part: &Part) -> Option<u64> {
        self.stands(part)
            .find(|own| is_over(own))
            .map(|own| own.path)
    }

    /// The topmost element at `at` that one sees there or can press. One that only holds others is none, however large.
    pub fn holds(&self, at: Point<Pixels>) -> Option<&Part> {
        self.parts
            .iter()
            .rev()
            .find(|part| self.is_something_at(part, at))
    }

    /// The element a letter at `at` is seen in: nobody sees one that is not to be seen now, whatever lies beneath it.
    pub fn writes(&self, at: Point<Pixels>) -> Option<&Part> {
        let is_hidden = |part: &Part| {
            let mut around = self.stands(part);
            around.any(|own| own.looks.as_ref().is_some_and(|looks| looks.opacity <= 0.))
        };
        let mut all = self.parts.iter().rev();
        all.find(|part| self.is_something_at(part, at) && !is_hidden(part))
    }

    /// What is painted under a point before `order`, and with a letter of `color` there: both with all that comes over
    /// it after that. None where that is not known, as over a picture.
    pub fn grounds(
        &self,
        at: Point<Pixels>,
        order: u32,
        color: Hsla,
    ) -> Option<([f32; 3], [f32; 3])> {
        let Rgba { r, g, b, a } = color.into();
        let over = |under: [f32; 3], own: [f32; 4]| -> [f32; 3] {
            std::array::from_fn(|at| under[at] * (1. - own[3]) + own[at] * own[3])
        };
        let mut now = ([0.; 3], [0.; 3]);
        let mut fades: Vec<Fade> = Vec::new();
        let mut is_drawn = false;
        let mut is_known = true;
        let draw = |now: &mut ([f32; 3], [f32; 3]), is_drawn: &mut bool| {
            if !*is_drawn {
                now.1 = over(now.1, [r, g, b, a]);
                *is_drawn = true;
            }
        };
        for (own, bounds, what) in &self.grounds {
            if *own > order {
                draw(&mut now, &mut is_drawn);
            }
            if !bounds.contains(&at) {
                continue;
            }
            match what {
                Ground::Fill(fill) => {
                    now = (over(now.0, *fill), over(now.1, *fill));
                    is_known |= fill[3] >= 1.;
                }
                Ground::Unknown => is_known = false,
                Ground::Fades(slot) => fades.push((*slot, now)),
                Ground::Faded(slot, shows) => {
                    if let Some(at) = fades.iter().rposition(|(own, _)| own == slot) {
                        let (_, before) = fades.remove(at);
                        let mix = |was: [f32; 3], is: [f32; 3]| -> [f32; 3] {
                            std::array::from_fn(|at| was[at] + (is[at] - was[at]) * shows)
                        };
                        now = (mix(before.0, now.0), mix(before.1, now.1));
                    }
                }
            }
        }
        draw(&mut now, &mut is_drawn);
        is_known.then_some(now)
    }

    /// Where what lies over `letter` and is filled does.
    pub fn covers(&self, letter: &Letter) -> Option<Bounds<Pixels>> {
        let at = letter.bounds.center();
        let from = self
            .grounds
            .partition_point(|(order, ..)| *order <= letter.order);
        let mut over = self.grounds[from..].iter().filter(|(_, bounds, what)| {
            let fills = match what {
                Ground::Fill(fill) => fill[3] >= 0.5,
                Ground::Unknown => true,
                Ground::Fades(_) | Ground::Faded(..) => false,
            };
            fills && bounds.contains(&at)
        });
        over.next().map(|(_, bounds, _)| *bounds)
    }

    /// The element whose own ground lies at `bounds`.
    pub fn grounded(&self, bounds: &Bounds<Pixels>) -> Option<&Part> {
        let mut own = self.parts.iter().rev().filter(|part| is_box(part));
        own.find(|part| {
            let seen = part.bounds.map(|own| own.intersect(&part.shows));
            seen.is_some_and(|own| holds(&own, bounds) && holds(bounds, &own))
        })
    }

    pub fn is_pointed_out(&self, at: Point<Pixels>) -> bool {
        is_in(&self.hints, at)
    }

    /// Whether something beside what lies at `own` looks otherwise than in `other`.
    pub fn is_unlike(&self, other: &Self, own: &Bounds<Pixels>) -> bool {
        let own = own.dilate(px(2.));
        let shows = |look: &Self| {
            let beside = |at: &Bounds<Pixels>| !own.contains(&at.center());
            let sides = |at: &Bounds<Pixels>| {
                let sides = [at.left(), at.top(), at.right(), at.bottom()];
                sides.map(|side| (side.as_f32() * 4.).round() as i64)
            };
            let texts = look
                .texts
                .iter()
                .filter(|(text, at)| beside(at) && !is_time(text));
            let texts: Vec<_> = texts.map(|(text, at)| (text.clone(), sides(at))).collect();
            let grounds = look.grounds.iter().filter_map(|(_, at, what)| match what {
                Ground::Fill(fill) if beside(at) => {
                    Some((sides(at), fill.map(|part| (part * 255.).round() as i32)))
                }
                _ => None,
            });
            (texts, grounds.collect::<Vec<_>>())
        };
        shows(self) != shows(other)
    }

    /// Whether a press at `at` is one of the part `path`, and not of something that lies over it.
    pub fn is_reached(&self, at: Point<Pixels>, path: u64) -> bool {
        for part in self.parts.iter().rev() {
            if part.path == path {
                return true;
            }
            if self.is_something_at(part, at) {
                return self.stands(part).any(|own| own.path == path);
            }
        }
        false
    }

    fn is_something_at(&self, part: &Part, at: Point<Pixels>) -> bool {
        let is_there = part.bounds.is_some_and(|own| own.contains(&at)) && part.shows.contains(&at);
        is_there
            && (part.presses || part.points || part.draws || !part.text.is_empty() || is_box(part))
    }

    /// Where a layer that dims all of the window begins, in the order things are painted: what comes before is not to
    /// be read now.
    pub fn dimmed(&self) -> u32 {
        let all = Bounds::new(point(px(0.), px(0.)), self.room);
        let veils = self.grounds.iter().filter(|(_, bounds, what)| {
            let sheer = matches!(what, Ground::Fill(fill) if fill[3] > 0.1 && fill[3] < 1.);
            sheer && holds(bounds, &all)
        });
        veils.map(|(order, ..)| *order).max().unwrap_or(0)
    }
}

/// How `all` looks on a page of its own, in a window whose letters nobody draws.
pub fn look_of(
    all: impl Fn() -> Vec<crate::kit::El> + 'static,
    cx: &mut gpui_kit::TestAppContext,
) -> Look {
    use agent_studio_markup::rules::{seen, watch};
    use gpui_kit::IntoElement as _;
    let look: std::rc::Rc<std::cell::RefCell<Option<Look>>> = std::rc::Rc::default();
    let (_, cx) = crate::testing::stage(cx, move |_, cx| {
        crate::kit::page(cx).children(all()).into_any_element()
    });
    watch();
    let taken = look.clone();
    cx.update(|window, _| {
        window.observe_passes(move |window, _| {
            let parts = seen();
            if !parts.is_empty() {
                let look = Look::of(window, parts, Vec::new(), "a page");
                taken.borrow_mut().get_or_insert(look);
            }
            watch();
        });
        window.refresh();
    });
    cx.run_until_parked();
    look.take().expect("it was drawn")
}
