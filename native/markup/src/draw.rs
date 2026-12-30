//! Drawings: the icons, marks and small charts of the window, written as SVG, whose parts the sheet
//! colors as it does anything else. What one comes to is found once for each way it can stand, and
//! rasterized once for each size, as a mask where it is of one color.
use crate::{
    computed::{Computed, Ink, Round},
    css::{Declaration, Sheet},
    motion::{pulsing, tinted},
    names::Name,
    page::{Kinds, New, Page, Placed, place, within},
    paint::clipped,
    select::{Sign, States},
    split::words,
    value::{self, filled},
};
use gpui_kit::{
    App, Bounds, Corners, DevicePixels, Edges, Hsla, Pixels, RenderImage, Rgba, SharedString, Size,
    TimedTransformation, TransformationMatrix, Window, point, px, radians, size,
};
use rustc_hash::{FxHashMap, FxHasher};
use smallvec::SmallVec;
use std::{
    cell::RefCell,
    hash::{Hash, Hasher},
    rc::Rc,
    sync::Arc,
};
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path,
    PathBuilder, Pixmap, Point, Rect, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

/// How many pixels of a raster stand side by side in one of the display.
const FINE: f32 = 2.;

/// For which size a drawing is drawn that shows `times` as large as it is laid out: for the one it has where the
/// two are near, as those of a button that is pressed, and by steps where they are not, so that one that is
/// looked at more and more closely takes few. Its lines would tear or blur were it stretched.
fn drawn_for(times: f32) -> f32 {
    match times {
        0.8..1.25 => 1.,
        times => ((times.max(1e-3).log2() * 4.).round() / 4.).exp2(),
    }
}

/// An SVG taken apart.
#[derive(Debug)]
pub struct Drawing {
    id: u32,
    pub(crate) sign: Rc<Sign>,
    /// What its attributes ask of the sheet, which any rule outweighs.
    pub(crate) hinted: Rc<[Declaration]>,
    pub(crate) said: Vec<Declaration>,
    /// The stretch of its own it shows, if not as many units as it has pixels.
    pub(crate) view: Option<[f32; 4]>,
    fit: Fit,
    parts: Vec<Part>,
    shades: Vec<Shades>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fit {
    /// All of it shows, in the middle.
    Meet,
    /// It fills the whole box, whose sides cut it.
    Slice,
    /// It is stretched to the box.
    Stretch,
}

#[derive(Debug)]
struct Part {
    sign: Rc<Sign>,
    hinted: Vec<Declaration>,
    said: Vec<Declaration>,
    path: Option<Rc<Path>>,
    even_odd: bool,
    lays: Lays,
    inside: Vec<Part>,
}

/// How a part lies with what was drawn before it, which its `data-lays` says: over that, as any does, `under`
/// it, or it `cuts` that out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Lays {
    #[default]
    Over,
    Under,
    Cuts,
}

/// Colors along a line, by their name.
#[derive(Debug)]
struct Shades {
    name: Name,
    from: (f32, f32),
    to: (f32, f32),
    stops: Vec<(f32, Rc<str>)>,
}

#[derive(Clone, Debug)]
enum Shade {
    Plain(Hsla),
    /// By shares of the box of what it fills.
    Along {
        from: (f32, f32),
        to: (f32, f32),
        stops: Vec<(f32, Hsla)>,
    },
}

/// A part as it is drawn.
#[derive(Debug)]
struct Mark {
    path: Rc<Path>,
    fill: Option<(Shade, bool)>,
    stroke: Option<(Shade, Stroke)>,
    opacity: f32,
    /// Its line is as wide as it says however large the drawing is.
    fixed: bool,
    lays: Lays,
}

/// What a drawing comes to where it stands.
#[derive(Debug)]
pub struct Shown {
    marks: Vec<Mark>,
    /// The one color it is drawn in.
    one: Option<Hsla>,
    name: SharedString,
    pictures: RefCell<FxHashMap<[u32; 6], Arc<RenderImage>>>,
}

thread_local! {
    static KNOWN: RefCell<FxHashMap<Rc<str>, Rc<Drawing>>> = RefCell::default();
}

/// How many pictures of zoomed drawings are kept: more than one size of a graph shows at once.
const ZOOMED: usize = 96;

type Zoomed = (SharedString, [u32; 6], Arc<RenderImage>);

thread_local! {
    /// The pictures of drawings that were zoomed, the one drawn last at the end. A graph has its prints at
    /// another size with each step it is zoomed by, which would never end.
    static KEPT: RefCell<Vec<Zoomed>> = const { RefCell::new(Vec::new()) };
}

/// The picture `key` of the drawing `name`, which is zoomed: as it was drawn, or as `make` draws it.
fn zoomed(
    name: &SharedString,
    key: [u32; 6],
    make: impl FnOnce() -> Option<Arc<RenderImage>>,
    window: &mut Window,
) -> Option<Arc<RenderImage>> {
    let known = KEPT.with_borrow_mut(|kept| {
        let mut all = kept.iter().rev();
        let at = all.position(|(own, of, _)| (own, of) == (name, &key))?;
        let known = kept.remove(kept.len() - 1 - at);
        let picture = known.2.clone();
        kept.push(known);
        Some(picture)
    });
    if known.is_some() {
        return known;
    }
    let picture = make()?;
    let gone = KEPT.with_borrow_mut(|kept| {
        kept.push((name.clone(), key, picture.clone()));
        (kept.len() > ZOOMED).then(|| kept.remove(0).2)
    });
    if let Some(gone) = gone {
        let _ = window.drop_image(gone);
    }
    Some(picture)
}

/// The drawing an SVG writes. Each is read once.
pub fn drawing(text: &str) -> Rc<Drawing> {
    if let Some(known) = KNOWN.with_borrow(|known| known.get(text).cloned()) {
        return known;
    }
    let id = KNOWN.with_borrow(|known| known.len() as u32);
    let read = Rc::new(read(text, id));
    KNOWN.with_borrow_mut(|known| known.insert(text.into(), read.clone()));
    read
}

// ---------- read ----------
struct Tag<'a> {
    name: &'a str,
    attributes: Vec<(&'a str, &'a str)>,
    closes: bool,
    alone: bool,
}

/// The tags of `text`, one after another. What stands between them is no part of a drawing.
fn tags(text: &str) -> Vec<Tag<'_>> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(from) = rest.find('<') {
        let inside = &rest[from + 1..];
        let Some(to) = inside.find('>') else {
            break;
        };
        rest = &inside[to + 1..];
        let inside = &inside[..to];
        if inside.starts_with(['!', '?']) {
            continue;
        }
        let closes = inside.starts_with('/');
        let alone = inside.ends_with('/');
        let inside = inside.trim_matches('/').trim();
        let name = inside.split(char::is_whitespace).next().unwrap_or_default();
        let mut attributes = Vec::new();
        let mut left = inside[name.len()..].trim_start();
        while let Some((key, after)) = left.split_once('=') {
            let after = after.trim_start();
            let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
                break;
            };
            let Some(end) = after[1..].find(quote) else {
                break;
            };
            attributes.push((key.trim(), &after[1..1 + end]));
            left = after[end + 2..].trim_start();
        }
        found.push(Tag {
            name,
            attributes,
            closes,
            alone,
        });
    }
    found
}

impl<'a> Tag<'a> {
    fn get(&self, name: &str) -> Option<&'a str> {
        let mut all = self.attributes.iter();
        all.find(|(key, _)| *key == name).map(|(_, value)| *value)
    }

    fn number(&self, name: &str) -> f32 {
        self.get(name).and_then(share).unwrap_or(0.)
    }

    fn sign(&self) -> Rc<Sign> {
        let classes = self.get("class").unwrap_or_default();
        let told = |key: &&(&str, &str)| key.0.starts_with("aria-") || key.0.starts_with("data-");
        Rc::new(Sign {
            tag: Some(Name::of(self.name)),
            classes: classes.split_whitespace().map(Name::of).collect(),
            attributes: self
                .attributes
                .iter()
                .filter(told)
                .map(|(key, value)| (Name::of(key), Name::of(value)))
                .collect(),
        })
    }

    fn said(&self) -> Vec<Declaration> {
        self.get("style").map(Declaration::list).unwrap_or_default()
    }

    /// What it asks by attributes, which mean what the sheet's own words do.
    fn hinted(&self) -> Vec<Declaration> {
        let known = |(name, value): &(&str, &str)| match *name {
            "fill" | "stroke" | "stroke-width" | "stroke-linecap" | "stroke-linejoin"
            | "stroke-dasharray" | "opacity" | "vector-effect" => {
                Declaration::list(&format!("{name}: {value}"))
            }
            // Those of a shape are part of its outline.
            "width" | "height" if self.name == "svg" => {
                let unit = if value.ends_with('%') { "" } else { "px" };
                Declaration::list(&format!("{name}: {value}{unit}"))
            }
            _ => Vec::new(),
        };
        self.attributes.iter().flat_map(known).collect()
    }

    fn path(&self) -> Option<Path> {
        let mut path = PathBuilder::new();
        match self.name {
            "path" => {
                for segment in svgtypes::SimplifyingPathParser::from(self.get("d")?) {
                    use svgtypes::SimplePathSegment::*;
                    match segment.ok()? {
                        MoveTo { x, y } => path.move_to(x as f32, y as f32),
                        LineTo { x, y } => path.line_to(x as f32, y as f32),
                        CurveTo {
                            x1,
                            y1,
                            x2,
                            y2,
                            x,
                            y,
                        } => path.cubic_to(
                            x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
                        ),
                        Quadratic { x1, y1, x, y } => {
                            path.quad_to(x1 as f32, y1 as f32, x as f32, y as f32)
                        }
                        ClosePath => path.close(),
                    }
                }
            }
            "circle" | "ellipse" => {
                let [x, y] = ["cx", "cy"].map(|name| self.number(name));
                let (rx, ry) = match self.name {
                    "circle" => (self.number("r"), self.number("r")),
                    _ => (self.number("rx"), self.number("ry")),
                };
                path.push_oval(Rect::from_ltrb(x - rx, y - ry, x + rx, y + ry)?);
            }
            "rect" => {
                let [x, y, wide, high] = ["x", "y", "width", "height"].map(|at| self.number(at));
                let round = self.get("rx").or(self.get("ry")).and_then(share);
                let round = round.unwrap_or(0.).min(wide / 2.).min(high / 2.);
                rounded(&mut path, [x, y, x + wide, y + high], round)?;
            }
            "line" => {
                path.move_to(self.number("x1"), self.number("y1"));
                path.line_to(self.number("x2"), self.number("y2"));
            }
            "polyline" | "polygon" => {
                let points = self.get("points")?.replace(',', " ");
                let all: Vec<f32> = words(&points).into_iter().filter_map(share).collect();
                for (at, [x, y]) in all.as_chunks::<2>().0.iter().enumerate() {
                    match at {
                        0 => path.move_to(*x, *y),
                        _ => path.line_to(*x, *y),
                    }
                }
                if self.name == "polygon" {
                    path.close();
                }
            }
            _ => return None,
        }
        path.finish()
    }
}

/// A number, or a share written with a percent sign.
fn share(text: &str) -> Option<f32> {
    match text.trim().strip_suffix('%') {
        Some(share) => share.parse::<f32>().ok().map(|share| share / 100.),
        None => text.trim().trim_end_matches("px").parse().ok(),
    }
}

/// A box with round corners, begun and drawn as browsers do, clockwise from the top left.
fn rounded(path: &mut PathBuilder, [left, top, right, bottom]: [f32; 4], round: f32) -> Option<()> {
    if round <= 0. {
        path.push_rect(Rect::from_ltrb(left, top, right, bottom)?);
        return Some(());
    }
    // How far the handles of a quarter of a circle stand from its ends.
    let hold = round * (1. - 0.552_284_8);
    path.move_to(left + round, top);
    path.line_to(right - round, top);
    path.cubic_to(right - hold, top, right, top + hold, right, top + round);
    path.line_to(right, bottom - round);
    path.cubic_to(
        right,
        bottom - hold,
        right - hold,
        bottom,
        right - round,
        bottom,
    );
    path.line_to(left + round, bottom);
    path.cubic_to(
        left + hold,
        bottom,
        left,
        bottom - hold,
        left,
        bottom - round,
    );
    path.line_to(left, top + round);
    path.cubic_to(left, top + hold, left + hold, top, left + round, top);
    path.close();
    Some(())
}

fn read(text: &str, id: u32) -> Drawing {
    let mut drawing = Drawing {
        id,
        sign: Rc::new(Sign {
            tag: Some(Name::of("svg")),
            classes: SmallVec::new(),
            attributes: SmallVec::new(),
        }),
        hinted: Rc::new([]),
        said: Vec::new(),
        view: None,
        fit: Fit::Meet,
        parts: Vec::new(),
        shades: Vec::new(),
    };
    let mut open: Vec<Part> = Vec::new();
    for tag in tags(text) {
        match (tag.name, tag.closes) {
            ("svg", false) => {
                drawing.sign = tag.sign();
                drawing.hinted = tag.hinted().into();
                drawing.said = tag.said();
                let view = tag.get("viewBox").map(|text| text.replace(',', " "));
                let view = view.map(|text| words(&text).into_iter().filter_map(share).collect());
                drawing.view = view.and_then(|view: Vec<f32>| view.try_into().ok());
                drawing.fit = match tag.get("preserveAspectRatio") {
                    Some("none") => Fit::Stretch,
                    Some(text) if text.ends_with("slice") => Fit::Slice,
                    _ => Fit::Meet,
                };
            }
            ("svg" | "defs", _) => {}
            ("linearGradient", false) => {
                let at =
                    |name: &str, otherwise: f32| tag.get(name).and_then(share).unwrap_or(otherwise);
                drawing.shades.push(Shades {
                    name: Name::of(tag.get("id").unwrap_or_default()),
                    from: (at("x1", 0.), at("y1", 0.)),
                    to: (at("x2", 1.), at("y2", 0.)),
                    stops: Vec::new(),
                });
            }
            ("stop", false) => {
                let color = tag.get("stop-color").unwrap_or("black").into();
                if let Some(shades) = drawing.shades.last_mut() {
                    shades.stops.push((tag.number("offset"), color));
                }
            }
            ("linearGradient" | "stop", true) => {}
            (_, true) => {
                if let Some(part) = open.pop() {
                    let to = open.last_mut().map(|around| &mut around.inside);
                    to.unwrap_or(&mut drawing.parts).push(part);
                }
            }
            (_, false) => {
                let part = Part {
                    sign: tag.sign(),
                    hinted: tag.hinted(),
                    said: tag.said(),
                    path: tag.path().map(Rc::new),
                    even_odd: tag.get("fill-rule") == Some("evenodd"),
                    lays: match tag.get("data-lays") {
                        Some("under") => Lays::Under,
                        Some("cuts") => Lays::Cuts,
                        _ => Lays::Over,
                    },
                    inside: Vec::new(),
                };
                if tag.alone {
                    let to = open.last_mut().map(|around| &mut around.inside);
                    to.unwrap_or(&mut drawing.parts).push(part);
                } else {
                    open.push(part);
                }
            }
        }
    }
    drawing
}

// ---------- as it stands ----------
/// What was drawn, kept by the page it was drawn for: by how what it is in stands, and by what that comes
/// to, so that all that look alike are one picture.
#[derive(Default)]
pub struct Drawn {
    by: RefCell<FxHashMap<(u64, u32), Rc<Shown>>>,
    alike: RefCell<FxHashMap<(u64, u32), Rc<Shown>>>,
}

impl Drawn {
    pub fn clear(&self) {
        self.by.borrow_mut().clear();
        self.alike.borrow_mut().clear();
    }
}

/// A number for what `marks` look like. Those of `one` color share a mask, whichever that is.
fn looks(marks: &[Mark], one: bool) -> u64 {
    let mut hash = FxHasher::default();
    for mark in marks {
        (Rc::as_ptr(&mark.path) as usize).hash(&mut hash);
        mark.opacity.to_bits().hash(&mut hash);
        (mark.fixed, mark.lays).hash(&mut hash);
        let mut shade = |shade: &Shade| match shade {
            Shade::Plain(color) if one => color.a.to_bits().hash(&mut hash),
            shade => format!("{shade:?}").hash(&mut hash),
        };
        if let Some((fill, _)) = &mark.fill {
            shade(fill);
        }
        if let Some((line, _)) = &mark.stroke {
            shade(line);
        }
        let ways = (
            mark.fill.as_ref().map(|(_, even_odd)| *even_odd),
            mark.stroke
                .as_ref()
                .map(|(_, stroke)| format!("{stroke:?}")),
        );
        ways.hash(&mut hash);
    }
    hash.finish()
}

impl Drawing {
    /// What it comes to where `placed` stands.
    pub(crate) fn shown(
        &self,
        placed: &Rc<Placed>,
        window: &mut Window,
        cx: &mut App,
    ) -> Rc<Shown> {
        let key = (placed.key(), self.id);
        let all = cx.global::<Page>().known(placed.is_apart()).clone();
        let known = all.drawn.by.borrow().get(&key).cloned();
        if let Some(shown) = known {
            return shown;
        }
        let mut marks = Vec::new();
        // How much of the whole shows is the element's own to draw.
        self.gather(placed, &self.parts, 1., &mut marks, window, cx);
        let one = one_color(&marks);
        let alike = looks(&marks, one.is_some());
        let drawn = &all.drawn;
        // Those of one color are apart by it here, though they share their mask.
        let of = (made_of_color(alike, one), self.id);
        let shown = drawn.alike.borrow().get(&of).cloned();
        let shown = shown.unwrap_or_else(|| {
            let shown = Rc::new(Shown {
                one,
                marks,
                name: format!("drawing-{}-{alike:x}", self.id).into(),
                pictures: RefCell::default(),
            });
            drawn.alike.borrow_mut().insert(of, shown.clone());
            shown
        });
        let mut by = drawn.by.borrow_mut();
        if by.len() > 8_000 {
            by.clear();
        }
        by.insert(key, shown.clone());
        shown
    }

    fn gather(
        &self,
        around: &Rc<Placed>,
        parts: &[Part],
        opacity: f32,
        marks: &mut Vec<Mark>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut kinds = Kinds::new();
        for part in parts {
            match kinds.iter_mut().find(|(kind, _)| *kind == part.sign.tag) {
                Some((_, count)) => *count += 1,
                None => kinds.push((part.sign.tag, 1)),
            }
        }
        within(around, kinds, || {
            for part in parts {
                let placed = place(
                    New {
                        sign: &part.sign,
                        states: States::default(),
                        key: None,
                        empty: part.inside.is_empty(),
                        hinted: &part.hinted,
                        said: &part.said,
                        holds: &|_, _| 0,
                        apart: None,
                        touched: &mut |_, _, _, _| States::default(),
                    },
                    window,
                    cx,
                );
                let computed = placed.computed().clone();
                if computed.kind == crate::computed::Kind::None || !computed.letters.visible {
                    continue;
                }
                let opacity = opacity * computed.opacity;
                if let Some(path) = &part.path {
                    let mark = self.mark(path, part.even_odd, opacity, &computed);
                    marks.push(Mark {
                        lays: part.lays,
                        ..mark
                    });
                }
                self.gather(&placed, &part.inside, opacity, marks, window, cx);
            }
        });
    }

    fn mark(&self, path: &Rc<Path>, even_odd: bool, opacity: f32, computed: &Computed) -> Mark {
        let letters = &computed.letters;
        let shade = |ink: &Ink| match ink {
            Ink::None => None,
            Ink::Plain(color) => (color.a > 0.).then_some(Shade::Plain(*color)),
            Ink::Of(name) => {
                let shades = self.shades.iter().find(|shades| shades.name == *name)?;
                let stops = shades.stops.iter().filter_map(|(at, text)| {
                    let text = filled(text, &computed.own);
                    Some((*at, value::color(&text, letters.color)?))
                });
                Some(Shade::Along {
                    from: shades.from,
                    to: shades.to,
                    stops: stops.collect(),
                })
            }
        };
        let width = letters.stroke_width;
        let stroke = shade(&letters.stroke).filter(|_| width > 0.).map(|shade| {
            let dash = &letters.dash;
            // An odd count goes on with itself.
            let twice = if dash.len() % 2 == 1 { 2 } else { 1 };
            let dash = dash.repeat(twice);
            let stroke = Stroke {
                width,
                miter_limit: 4.,
                line_cap: match letters.round_cap {
                    true => LineCap::Round,
                    false => LineCap::Butt,
                },
                line_join: match letters.round_join {
                    true => LineJoin::Round,
                    false => LineJoin::Miter,
                },
                dash: StrokeDash::new(dash, letters.dash_from),
            };
            (shade, stroke)
        });
        Mark {
            path: path.clone(),
            fill: shade(&letters.fill).map(|shade| (shade, even_odd)),
            stroke,
            opacity,
            fixed: letters.fixed_stroke,
            lays: Lays::Over,
        }
    }
}

fn made_of_color(looks: u64, one: Option<Hsla>) -> u64 {
    let mut hash = FxHasher::default();
    looks.hash(&mut hash);
    if let Some(color) = one {
        [color.h, color.s, color.l]
            .map(f32::to_bits)
            .hash(&mut hash);
    }
    hash.finish()
}

/// The color all of `marks` are drawn in, if it is one.
fn one_color(marks: &[Mark]) -> Option<Hsla> {
    let mut one = None;
    for mark in marks {
        let strokes = mark.stroke.as_ref().map(|(shade, _)| shade);
        for shade in mark.fill.iter().map(|(shade, _)| shade).chain(strokes) {
            let Shade::Plain(color) = shade else {
                return None;
            };
            let own = Hsla { a: 1., ..*color };
            if *one.get_or_insert(own) != own {
                return None;
            }
        }
    }
    one
}

impl Shown {
    pub(crate) fn paint(&self, drawing: &Drawing, lies: Lies, window: &mut Window) {
        let Lies {
            bounds,
            corners,
            turned,
            cut,
            zoom,
        } = lies;
        if self.marks.is_empty() || bounds.size.width <= px(0.) && cut {
            return;
        }
        let scale = window.scale_factor();
        // Its size is told from where its sides lie in the window, which rounds it by a little more or less
        // as it moves: it stays the same picture then.
        let bounds = Bounds::new(
            bounds.origin,
            bounds
                .size
                .map(|side| px((side.as_f32() * 64.).round() / 64.)),
        );
        let laid = bounds.size.map(|side| side.as_f32());
        // What reaches past its box, in whole pixels of the display.
        let reach = match cut {
            true => [0.; 4],
            false => self
                .reach(drawing, laid, zoom)
                .map(|by| (by * scale).ceil().max(0.) / scale),
        };
        let [left, top, right, bottom] = reach;
        let area = Bounds::from_corners(
            point(bounds.left() - px(left), bounds.top() - px(top)),
            point(bounds.right() + px(right), bounds.bottom() + px(bottom)),
        );
        // What is turned is turned by the display's own pixels.
        let (display, fine) = match turned == 0. {
            true => (scale, drawn_for(window.painted_scale())),
            false => (scale, 1.),
        };
        let scale = display * fine;
        let raster = Raster {
            laid,
            scale,
            zoom,
            from: (left, top),
        };
        if let Some(color) = self.one {
            let middle = area.center();
            let turn = match turned == 0. {
                true => TransformationMatrix::unit(),
                false => TransformationMatrix::unit()
                    .translate(middle.scale(scale))
                    .rotate(radians(turned.to_radians()))
                    .translate(middle.scale(-scale)),
            };
            let (shown, moves) = (tinted(color), pulsing());
            if fine != 1. {
                let dots = area
                    .size
                    .map(|side| (side.as_f32() * scale * FINE).ceil().max(1.));
                let own = dots.map(|side| side as u32);
                let name = format!("{} {fine} {own:?}", self.name).into();
                let dots = dots.map(|side| DevicePixels(side as i32));
                let _ = window.paint_spread_mask(area, name, dots, moves, shown, &mut || {
                    let Some(pixels) = self.raster(drawing, &raster, own, Some(color)) else {
                        return vec![0; (own.width * own.height) as usize];
                    };
                    pixels.pixels().iter().map(|pixel| pixel.alpha()).collect()
                });
                return;
            }
            let name = self.name.clone();
            let _ = window.paint_mask(area, name, turn, moves, shown, &mut |size, _| {
                let size = size.map(|side| i32::from(side) as u32);
                let Some(pixels) = self.raster(drawing, &raster, size, Some(color)) else {
                    return vec![0; (size.width * size.height) as usize];
                };
                pixels.pixels().iter().map(|pixel| pixel.alpha()).collect()
            });
            return;
        }
        let whole = area
            .size
            .map(|side| (side.as_f32() * scale - 1. / 128.).ceil().max(1.) as u32);
        let bits = |length: f32| length.to_bits();
        let key = [
            whole.width,
            whole.height,
            bits(laid.width),
            bits(laid.height),
            bits(left),
            bits(top),
        ];
        let make = || {
            let fine = whole.map(|side| (side as f32 * FINE) as u32);
            let pixels = self.raster(drawing, &raster, fine, None)?;
            Some(Arc::new(coarse(&pixels, whole)))
        };
        let known = self.pictures.borrow().get(&key).cloned();
        let picture = match known {
            Some(picture) => Some(picture),
            None if zoom == 1. => {
                let picture = make();
                let mut pictures = self.pictures.borrow_mut();
                picture.inspect(|picture| _ = pictures.insert(key, picture.clone()))
            }
            None => zoomed(&self.name, key, make, window),
        };
        let Some(picture) = picture else { return };
        // From the pixel of the display nearest to its corner.
        let snapped = |length: Pixels| px((length.as_f32() * scale).round() / scale);
        let corner = point(snapped(area.left()), snapped(area.top()));
        let own = Bounds::new(
            corner,
            size(
                px(whole.width as f32 / scale),
                px(whole.height as f32 / scale),
            ),
        );
        let (seen, corners) = clipped(own, corners);
        let _ = window.paint_image(seen, own, corners, picture, 0, false);
    }

    /// How a drawing's own units lie in a box of `laid`.
    fn lies(drawing: &Drawing, laid: Size<f32>, zoom: f32) -> Transform {
        let Some([x, y, wide, high]) = drawing.view else {
            return Transform::from_scale(zoom, zoom);
        };
        let (across, down) = (laid.width / wide.max(1e-6), laid.height / high.max(1e-6));
        let (across, down) = match drawing.fit {
            Fit::Stretch => (across, down),
            Fit::Meet => (across.min(down), across.min(down)),
            Fit::Slice => (across.max(down), across.max(down)),
        };
        Transform::from_translate(-x, -y)
            .post_scale(across, down)
            .post_translate(
                (laid.width - wide * across) / 2.,
                (laid.height - high * down) / 2.,
            )
    }

    /// How far it reaches past the left, the top, the right and the foot of a box of `laid`.
    fn reach(&self, drawing: &Drawing, laid: Size<f32>, zoom: f32) -> [f32; 4] {
        let lies = Self::lies(drawing, laid, zoom);
        let mut reach = [0_f32; 4];
        for mark in &self.marks {
            let Some(path) = (*mark.path).clone().transform(lies) else {
                continue;
            };
            let bounds = path.bounds();
            let line = mark.stroke.as_ref().map_or(0., |(_, stroke)| {
                let by = if mark.fixed {
                    1.
                } else {
                    lies.sx.abs().max(lies.sy.abs())
                };
                stroke.width * by * 0.75
            });
            reach[0] = reach[0].max(line - bounds.left());
            reach[1] = reach[1].max(line - bounds.top());
            reach[2] = reach[2].max(bounds.right() + line - laid.width);
            reach[3] = reach[3].max(bounds.bottom() + line - laid.height);
        }
        reach
    }

    /// Its pixels, `FINE` in each of the display's.
    fn raster(
        &self,
        drawing: &Drawing,
        raster: &Raster,
        size: Size<u32>,
        one: Option<Hsla>,
    ) -> Option<Pixmap> {
        let mut pixels = Pixmap::new(size.width.max(1), size.height.max(1))?;
        let lies = Self::lies(drawing, raster.laid, raster.zoom);
        let to = Transform::from_translate(raster.from.0, raster.from.1)
            .post_scale(raster.scale * FINE, raster.scale * FINE);
        let whole = lies.post_concat(to);
        for mark in &self.marks {
            let (path, on) = match mark.fixed {
                true => (Rc::new((*mark.path).clone().transform(lies)?), to),
                false => (mark.path.clone(), whole),
            };
            let paint = |shade: &Shade| {
                let mut paint = Paint {
                    anti_alias: true,
                    blend_mode: match mark.lays {
                        Lays::Over => BlendMode::SourceOver,
                        Lays::Under => BlendMode::DestinationOver,
                        Lays::Cuts => BlendMode::DestinationOut,
                    },
                    ..Paint::default()
                };
                let color = |color: Hsla| {
                    let mut own = Rgba::from(color);
                    if one.is_some() {
                        (own.r, own.g, own.b) = (1., 1., 1.);
                    }
                    let alpha = (own.a * mark.opacity).clamp(0., 1.);
                    let channel = |value: f32| value.clamp(0., 1.);
                    Color::from_rgba(channel(own.r), channel(own.g), channel(own.b), alpha)
                        .unwrap_or(Color::TRANSPARENT)
                };
                match shade {
                    Shade::Plain(own) => paint.set_color(color(*own)),
                    Shade::Along { from, to, stops } => {
                        let bounds = path.bounds();
                        let at = |(x, y): (f32, f32)| {
                            Point::from_xy(
                                bounds.left() + bounds.width() * x,
                                bounds.top() + bounds.height() * y,
                            )
                        };
                        let stops = stops
                            .iter()
                            .map(|(at, own)| GradientStop::new(*at, color(*own)));
                        let shader = LinearGradient::new(
                            at(*from),
                            at(*to),
                            stops.collect(),
                            SpreadMode::Pad,
                            Transform::identity(),
                        );
                        paint.shader = shader.unwrap_or(Shader::SolidColor(Color::TRANSPARENT));
                    }
                }
                paint
            };
            if let Some((shade, even_odd)) = &mark.fill {
                let rule = match even_odd {
                    true => FillRule::EvenOdd,
                    false => FillRule::Winding,
                };
                pixels.fill_path(&path, &paint(shade), rule, on, None);
            }
            if let Some((shade, stroke)) = &mark.stroke {
                pixels.stroke_path(&path, &paint(shade), stroke, on, None);
            }
        }
        Some(pixels)
    }
}

/// Where and how a drawing is drawn: in a box with these corners, turned by so many degrees, cut by the
/// box or reaching past it, and what a unit of its own is in pixels where it has no other measure.
pub(crate) struct Lies {
    pub bounds: Bounds<Pixels>,
    pub corners: Corners<Pixels>,
    pub turned: f32,
    pub cut: bool,
    pub zoom: f32,
}

/// Draws a box of one color with round corners that pulses by itself: what does is a mask to the window.
pub(crate) fn pulsing_box(
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    color: Hsla,
    moves: TimedTransformation,
    window: &mut Window,
) {
    let scale = window.scale_factor();
    let round = [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ]
    .map(|radius| radius.as_f32() * scale * FINE);
    let key = format!("box-{round:?}");
    let still = TransformationMatrix::unit();
    let _ = window.paint_mask(
        bounds,
        key.into(),
        still,
        Some(moves),
        color,
        &mut |size, room| {
            let size = size.map(|side| i32::from(side) as u32);
            let mut mask = Vec::with_capacity((size.width * size.height) as usize);
            for y in 0..size.height {
                for x in 0..size.width {
                    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                    let (left, top) = (x * 2. < room.width, y * 2. < room.height);
                    let radius = match (left, top) {
                        (true, true) => round[0],
                        (false, true) => round[1],
                        (false, false) => round[2],
                        (true, false) => round[3],
                    };
                    // How far it lies from the sides nearest to it, and past the middle of their corner.
                    let aside = if left { x } else { room.width - x };
                    let above = if top { y } else { room.height - y };
                    let (dx, dy) = ((radius - aside).max(0.), (radius - above).max(0.));
                    let from_corner = radius - dx.hypot(dy);
                    let inside = match dx > 0. && dy > 0. {
                        true => from_corner,
                        false => aside.min(above),
                    };
                    mask.push(((inside + 0.5).clamp(0., 1.) * 255.).round() as u8);
                }
            }
            mask
        },
    );
}

/// Draws the round in the middle of a box, which may pulse by itself. The box stays where it is while the round
/// in it grows or shrinks, and with that every pixel it is drawn from.
pub(crate) fn round_within(
    bounds: Bounds<Pixels>,
    round: Round,
    color: Hsla,
    moves: Option<TimedTransformation>,
    window: &mut Window,
) {
    let [wide, high] = [bounds.size.width, bounds.size.height].map(|side| side.as_f32());
    let side = wide.hypot(high) / std::f32::consts::SQRT_2 * window.scale_factor();
    // By eighths of the display's pixels: one on its way takes few masks, which the next one has again.
    let radius = (round.across(side) / 2. * 8.).round() / 8. * FINE;
    let key = SharedString::from(format!("round-{radius}"));
    let still = TransformationMatrix::unit();
    let mut draw = |size: Size<gpui_kit::DevicePixels>, _: Size<f32>| {
        let size = size.map(|side| i32::from(side) as u32);
        let [middle, level] = [size.width, size.height].map(|side| side as f32 / 2.);
        let mut mask = Vec::with_capacity((size.width * size.height) as usize);
        for y in 0..size.height {
            for x in 0..size.width {
                let (aside, above) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - level);
                let covered = (radius + 0.5 - aside.hypot(above)).clamp(0., 1.);
                mask.push((covered * 255.).round() as u8);
            }
        }
        mask
    };
    let _ = window.paint_mask(bounds, key, still, moves, color, &mut draw);
}

/// The line of a turned box, in pixels of the display from the corner of that box on: its outline, and the
/// whole pixels it reaches.
struct TurnedLine {
    path: Path,
    from: (f32, f32),
    size: Size<f32>,
}

impl TurnedLine {
    /// That of a box of `laid` turned by so many degrees. As a browser has it, the box is as large as whole
    /// pixels and its line as wide, and both turn around the middle of what was laid out.
    fn new(laid: Size<f32>, widths: Edges<f32>, turned: f32) -> Option<Self> {
        let [wide, high] = [laid.width, laid.height].map(|side| (side + 0.5 + 1. / 256.).floor());
        let whole = widths.map(|width| match *width > 0. {
            true => width.floor().max(1.),
            false => 0.,
        });
        let mut path = PathBuilder::new();
        for (width, [left, top, right, bottom]) in [
            (whole.top, [0., 0., wide, whole.top]),
            (whole.right, [wide - whole.right, 0., wide, high]),
            (whole.bottom, [0., high - whole.bottom, wide, high]),
            (whole.left, [0., 0., whole.left, high]),
        ] {
            if width > 0. {
                path.push_rect(Rect::from_ltrb(left, top, right, bottom)?);
            }
        }
        let turn = Transform::from_rotate_at(turned, laid.width / 2., laid.height / 2.);
        let path = path.finish()?.transform(turn)?;
        let reach = path.bounds();
        let from = (reach.left().floor(), reach.top().floor());
        let size = size(
            reach.right().ceil() - from.0,
            reach.bottom().ceil() - from.1,
        );
        Some(Self { path, from, size })
    }

    /// How much of each pixel of a mask of `size` it covers, row by row, `FINE` of them in one of the display's.
    fn mask(&self, size: Size<u32>) -> Vec<u8> {
        let Some(mut mask) = Mask::new(size.width, size.height) else {
            return vec![0; (size.width * size.height) as usize];
        };
        let (left, top) = self.from;
        let to = Transform::from_translate(-left, -top).post_scale(FINE, FINE);
        mask.fill_path(&self.path, FillRule::Winding, true, to);
        mask.take()
    }
}

/// Draws the line of a box that is turned, as a check mark is two sides of one. The box begins at a whole pixel
/// of the display.
pub(crate) fn turned_line(
    bounds: Bounds<Pixels>,
    widths: Edges<Pixels>,
    turned: f32,
    color: Hsla,
    window: &mut Window,
) {
    let scale = window.scale_factor();
    // One size wherever it stands, as a drawing's.
    let laid = bounds
        .size
        .map(|side| (side.as_f32() * 64.).round() / 64. * scale);
    let widths = widths.map(|width| width.as_f32() * scale);
    let Some(own) = TurnedLine::new(laid, widths, turned) else {
        return;
    };
    let (left, top) = own.from;
    let from = point(px(left / scale), px(top / scale));
    let area = Bounds::new(bounds.origin + from, own.size.map(|side| px(side / scale)));
    let key = format!("turned-{turned}-{laid:?}-{widths:?}");
    let still = TransformationMatrix::unit();
    let mut draw = |size: Size<gpui_kit::DevicePixels>, _: Size<f32>| {
        own.mask(size.map(|side| i32::from(side) as u32))
    };
    let _ = window.paint_mask(area, key.into(), still, pulsing(), color, &mut draw);
}

/// Draws a dot of `radius` in the middle of every `piece` of a grid that covers `area` and has one begin
/// at `first`: a row of them is one mask, which a grid that is moved keeps.
pub(crate) fn dots(
    area: Bounds<Pixels>,
    piece: Size<Pixels>,
    first: gpui_kit::Point<Pixels>,
    radius: f32,
    color: Hsla,
    window: &mut Window,
) {
    if piece.width < px(2.) || piece.height < px(2.) {
        return;
    }
    // The last piece that begins before the area does, by whole pixels of the display.
    let scale = window.scale_factor();
    let before = |from: Pixels, begins: Pixels, long: Pixels| {
        let past = (begins - from).as_f32().rem_euclid(long.as_f32());
        px(((from.as_f32() + past - long.as_f32()) * scale).round() / scale)
    };
    let corner = gpui_kit::point(
        before(area.left(), first.x, piece.width),
        before(area.top(), first.y, piece.height),
    );
    let row = size(area.size.width + piece.width, piece.height);
    let [wide, high] = [piece.width, piece.height].map(|side| side.as_f32() * scale * FINE);
    let key = format!("dots-{wide}-{high}-{radius}");
    let round = radius * scale * FINE;
    let key = SharedString::from(key);
    let still = TransformationMatrix::unit();
    let mut draw = |size: Size<gpui_kit::DevicePixels>, _: Size<f32>| {
        let size = size.map(|side| i32::from(side) as u32);
        let mut mask = vec![0_u8; (size.width * size.height) as usize];
        // Each dot by how far its pixels lie from its middle.
        let (mut middle, down) = (wide / 2., high / 2.);
        while middle - round < size.width as f32 {
            let from = |middle: f32| (middle - round - 1.).max(0.) as u32;
            let to = |middle: f32, most: u32| ((middle + round + 2.) as u32).min(most);
            for y in from(down)..to(down, size.height) {
                for x in from(middle)..to(middle, size.width) {
                    let (dx, dy) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - down);
                    let covered = (round + 0.5 - dx.hypot(dy)).clamp(0., 1.);
                    mask[(y * size.width + x) as usize] = (covered * 255.).round() as u8;
                }
            }
            middle += wide;
        }
        mask
    };
    let mut top = corner.y;
    while top < area.bottom() {
        let own = Bounds::new(gpui_kit::point(corner.x, top), row);
        let _ = window.paint_mask(own, key.clone(), still, None, color, &mut draw);
        top += piece.height;
    }
}

/// Where a raster of a drawing lies: the box it was laid out in and what is left of that and above.
struct Raster {
    laid: Size<f32>,
    scale: f32,
    zoom: f32,
    from: (f32, f32),
}

/// The picture of the display's pixels that `fine` ones make, two by two.
fn coarse(fine: &Pixmap, size: Size<u32>) -> RenderImage {
    let (wide, high) = (size.width as usize, size.height as usize);
    let (from, across) = (fine.pixels(), fine.width() as usize);
    let mut bytes = Vec::with_capacity(wide * high * 4);
    for y in 0..high {
        for x in 0..wide {
            let mut sums = [0_u32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let pixel = from[(y * 2 + dy) * across + x * 2 + dx];
                sums[0] += u32::from(pixel.blue());
                sums[1] += u32::from(pixel.green());
                sums[2] += u32::from(pixel.red());
                sums[3] += u32::from(pixel.alpha());
            }
            let alpha = sums[3];
            // As GPUI takes pictures: blue first, each color as it is and not by how much of it shows.
            let own = |sum: u32| match alpha {
                0 => 0,
                alpha => ((sum * 255 + alpha / 2) / alpha).min(255) as u8,
            };
            bytes.extend([
                own(sums[0]),
                own(sums[1]),
                own(sums[2]),
                ((alpha + 2) / 4) as u8,
            ]);
        }
    }
    let buffer = image::ImageBuffer::from_raw(size.width, size.height, bytes);
    let frame = image::Frame::new(buffer.expect("as many bytes as the size says"));
    RenderImage::new(SmallVec::from_const([frame]))
}

impl Declaration {
    /// What a `style` attribute says.
    pub(crate) fn list(css: &str) -> Vec<Declaration> {
        let sheet = Sheet::new(&[&format!("x {{ {css} }}")]);
        debug_assert!(sheet.unread.is_empty(), "{:?}", sheet.unread);
        let rule = sheet.rules.first();
        rule.map(|rule| rule.block.to_vec()).unwrap_or_default()
    }
}

/// How wide and high a drawing is that the sheet leaves without a size.
pub(crate) fn sized(drawing: &Drawing, style: &mut gpui_kit::StyleRefinement) {
    let Some([_, _, wide, high]) = drawing.view else {
        return;
    };
    let auto =
        |length: &Option<gpui_kit::Length>| matches!(length, None | Some(gpui_kit::Length::Auto));
    if auto(&style.size.width) && auto(&style.size.height) {
        style.size.width = Some(gpui_kit::relative(1.).into());
    }
    if style.aspect_ratio.is_none() && high > 0. {
        style.aspect_ratio = Some(wide / high);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        el,
        motion::tests::{passes, window},
        svg,
    };
    use gpui_kit::TestAppContext;
    use std::cell::Cell;

    /// The same picture in the same size is one mask, in whatever color and wherever it stands: one that
    /// is rasterized for each place would flicker in as that comes into view.
    #[gpui_kit::test]
    fn a_picture_is_the_same_wherever_it_stands(cx: &mut TestAppContext) {
        const RING: &str = r#"<svg viewBox="0 0 8 8" fill="none" stroke="currentColor"><path d="M1 1h6v6h-6z"/></svg>"#;
        let names = Rc::new(RefCell::new(Vec::new()));
        let cx = window(
            || {
                let ring = |color: &str| el("p").style(format!("color: {color}")).child(svg(RING));
                let faint = el("p").style("stroke-width: 3").child(svg(RING));
                el("div")
                    .child(ring("#ff0000"))
                    .child(el("div").child(ring("#00ff00")))
                    .child(faint)
            },
            cx,
        );
        passes(cx, 0);
        cx.update(|_, cx| {
            let page = cx.global::<crate::Page>();
            let drawn = page.known(false).drawn.by.borrow();
            let shown = drawn.values();
            names
                .borrow_mut()
                .extend(shown.map(|shown| shown.name.clone()));
        });
        let mut names = names.take();
        assert_eq!(names.len(), 3);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 2, "{names:?}");
    }

    /// Two sides of a box are a check mark once it is turned: the short one goes down to the right, and the long
    /// one from there up.
    #[test]
    fn two_sides_of_a_turned_box_are_a_check_mark() {
        let two = Edges {
            right: 3.,
            bottom: 3.,
            ..Edges::default()
        };
        let line = TurnedLine::new(size(7.5, 11.25), two, 42.).expect("it has sides");
        assert_eq!((line.from, line.size), ((-3., 2.), size(14., 11.)));
        // Two by two its pixels are one of the display's. None is near to half covered.
        let mask = line.mask(size(28, 22));
        assert_eq!(mask.len(), 28 * 22);
        let sign = |x: usize, y: usize| {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)];
            let four = four.map(|(dx, dy)| u32::from(mask[(y * 2 + dy) * 28 + x * 2 + dx]));
            let covered = four.iter().sum::<u32>() / 4;
            if covered > 131 { '#' } else { '.' }
        };
        let rows: Vec<String> = (0..11)
            .map(|y| (0..14).map(|x| sign(x, y)).collect())
            .collect();
        assert_eq!(
            rows,
            [
                "..............",
                "..........###.",
                ".........####.",
                "..#......####.",
                ".###....####..",
                ".####..####...",
                "..########....",
                "...######.....",
                "....####......",
                ".....##.......",
                "..............",
            ],
            "{rows:#?}"
        );
    }

    /// Its line stands from a whole pixel of the display on, wherever the box is, and is one mask.
    #[gpui_kit::test]
    fn a_turned_line_is_the_same_wherever_it_stands(cx: &mut TestAppContext) {
        const MARK: &str = "display: block; width: 5px; height: 7.5px; border: solid #ff0000; \
            border-width: 0 2px 2px 0; rotate: 42deg";
        let place = Rc::new(Cell::new(0.));
        let own = place.clone();
        let cx = window(
            move || {
                let aside = format!("padding: {0}px 0 0 {0}px", own.get());
                el("div").style(aside).child(el("b").style(MARK))
            },
            cx,
        );
        gpui_kit::use_browser_layout();
        cx.update(|window, _| window.set_scale_factor(1.5));
        let mut tile = None;
        for (aside, corner) in [
            (20., 30.),
            (20.25, 30.),
            (20.4, 31.),
            (21., 32.),
            (113.7, 171.),
        ] {
            place.set(aside);
            passes(cx, 0);
            cx.update(|window, _| {
                let scene = window.rendered_scene();
                assert!(scene.quads.is_empty(), "it stands upright too");
                let marks = &scene.monochrome_sprites;
                assert_eq!(marks.len(), 1);
                let lies = marks[0].bounds.map(|side| side.as_f32());
                let lies = [
                    lies.origin.x,
                    lies.origin.y,
                    lies.size.width,
                    lies.size.height,
                ];
                assert_eq!(lies, [corner - 3., corner + 2., 14., 11.], "at {aside}");
                assert_eq!(marks[0].color, gpui_kit::red());
                assert_eq!(*tile.get_or_insert(marks[0].tile), marks[0].tile);
            });
        }
    }
}
