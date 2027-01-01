//! The picture of the page Time: what the time went to along the weeks, a line for each cause on top of the one below
//! it (2B of the ways drawn on 2026-12-31), or a column for each week in the same place. It is drawn as a chat's
//! context over time (`panel/context`): the period before in the same colors, fainter, one week lit as it is pressed,
//! and what stands at the pointer told beside that.
use super::{
    choices::{Figure, Group, Per},
    report::{Moment, Piece, Report, Sum, least},
    words,
};
use crate::{
    format::{self, Look, Millis},
    kit::{Child, El, el, many, sliding_but_for, stands_as},
    look::{HasLook, Tokens},
    motion::Turns,
    ui::made_of,
    usage::cost::{clock::HOUR, period::Unit},
};
use gpui_kit::{
    App, Bounds, ContentMask, DispatchPhase, Entity, HitboxBehavior, Hsla, IntoElement,
    MouseMoveEvent, Path, PathBuilder, Pixels, Point, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, fill, point, px, size,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

/// How high it is, and how much of that is above the highest, for its number.
pub const HIGH: f32 = 178.;
const ABOVE: f32 = 20.;
/// How much of its color has what is not lit, and what lies below a line.
const FAINT: f32 = 0.36;
const SHADE: f32 = 0.2;
const LINE: f32 = 1.75;
/// How wide a column is at most, and how much of its piece it takes.
const COLUMN: f32 = 34.;
const OF_PIECE: f32 = 0.66;
/// How long the lights take to be others, as in the picture of a context.
const TURNS: Duration = Duration::from_millis(280);
/// How far from a moment the pointer is at most, in pixels, where the next one is nearer than that.
const REACH: f32 = 8.;
/// How wide a piece of the ruler is at least that has no room for its name.
const LEAST: f32 = 2.;
/// How many days ago something was at most to be told without its year.
const THIS_YEAR: Millis = 300 * 24 * HOUR;

/// The color of a group, as the page has it.
fn ink(group: Group, look: &Tokens) -> Hsla {
    match group {
        Group::Model => look.time_model,
        Group::Reading => look.time_reading,
        Group::Work => look.time_work,
        Group::Hold => look.time_hold,
        Group::Rest => look.time_overhead,
        Group::Unknown => look.chart_rest,
        Group::One => look.text_muted,
    }
}

/// The same for the sheets.
pub fn class(group: Group) -> &'static str {
    match group {
        Group::Model => "tm-model",
        Group::Reading => "tm-reading",
        Group::Work => "tm-work",
        Group::Hold => "tm-hold",
        Group::Rest => "tm-rest",
        Group::Unknown => "tm-unknown",
        Group::One => "tm-one",
    }
}

/// What the picture shows.
#[derive(Clone)]
pub struct Picture {
    pub report: Rc<Report>,
    /// Which of all reports that is.
    pub nth: usize,
    /// The one color that shows.
    pub alone: Option<Group>,
    pub columns: bool,
    /// The piece that is lit.
    pub lit: Option<usize>,
    pub wide: f32,
}

// ── Where everything stands ─────────────────────────────────────────────

impl Picture {
    /// Its colors, the lowest first.
    fn groups(&self) -> Vec<Group> {
        match (self.alone, self.report.asked.figure) {
            (Some(alone), _) => vec![alone],
            (None, figure) if figure.has_causes() => Group::CAUSES.into(),
            (None, Figure::Typical) => vec![Group::One],
            _ => vec![Group::Hold],
        }
    }

    fn pieces(&self) -> &[Piece] {
        &self.report.pieces
    }

    /// From when to when it goes.
    fn span(&self) -> (Millis, Millis) {
        let pieces = self.pieces();
        let from = pieces.first().map_or(0, |first| first.span.from);
        (
            from,
            pieces
                .last()
                .map_or(from, |last| last.span.to)
                .max(from + 1),
        )
    }

    fn x(&self, at: Millis) -> f32 {
        let (from, to) = self.span();
        let along = (at - from) as f64 / (to - from) as f64;
        along.clamp(0., 1.) as f32 * self.wide
    }

    /// Where a piece begins, and how wide it is.
    fn lies(&self, at: usize) -> (f32, f32) {
        let span = self.pieces()[at].span;
        let (from, to) = (self.x(span.from), self.x(span.to));
        (from, to - from)
    }

    /// How long one moment is from the next.
    fn apart(&self) -> Millis {
        match self.report.unit {
            Unit::Hour => HOUR,
            _ => 24 * HOUR,
        }
    }

    /// How far that is.
    fn step(&self) -> f32 {
        let (from, to) = self.span();
        (self.apart() as f64 / (to - from) as f64) as f32 * self.wide
    }

    fn piece_at(&self, x: f32) -> usize {
        let pieces = 0..self.pieces().len();
        let after = pieces.filter(|at| self.lies(*at).0 <= x).count();
        after.saturating_sub(1)
    }

    /// What it shows at its highest, its level among that.
    fn most(&self) -> f64 {
        let picture = self.report.picture(self.alone);
        let shown: f64 = match self.columns {
            true => picture
                .pieces
                .iter()
                .flatten()
                .map(Sum::all)
                .fold(0., f64::max),
            false => {
                let all = picture.runs.iter().flatten();
                all.map(|moment| moment.sum.all()).fold(0., f64::max)
            }
        };
        let level = self.report.period.of(self.alone);
        let level = match self.report.asked.figure.is_of_one() {
            true => level.now.unwrap_or(0.).max(level.was.unwrap_or(0.)),
            false => 0.,
        };
        shown.max(level).max(1.)
    }

    fn y(&self, seconds: f64, most: f64) -> f32 {
        HIGH - (seconds / most) as f32 * (HIGH - ABOVE)
    }

    /// How much of its color a piece has while the one at `lit` is lit.
    fn strength(&self, at: usize, lit: Option<usize>) -> f32 {
        let full = match lit {
            Some(lit) => lit == at,
            None => !self.pieces()[at].before,
        };
        if full { 1. } else { FAINT }
    }
}

// ── What is painted ─────────────────────────────────────────────────────

/// What is painted of a picture where it stands in the window.
struct Drawn {
    bounds: Bounds<Pixels>,
    bands: Vec<(Group, Path)>,
    edges: Vec<(Group, Path)>,
    /// The parts of each column, by the piece it is of.
    bars: Vec<(usize, Group, Bounds<Pixels>)>,
}

impl Drawn {
    fn new(of: &Picture, bounds: Bounds<Pixels>) -> Self {
        let mut own = Self {
            bounds,
            bands: Vec::new(),
            edges: Vec::new(),
            bars: Vec::new(),
        };
        match of.columns {
            true => own.columns(of),
            false => own.lines(of),
        }
        own
    }

    fn place(&self, x: f32, y: f32) -> Point<Pixels> {
        self.bounds.origin + point(px(x), px(y))
    }

    fn lines(&mut self, of: &Picture) {
        let (picture, most) = (of.report.picture(of.alone), of.most());
        let groups = of.groups();
        for (at, group) in groups.iter().enumerate() {
            let below = |sum: &Sum, count: usize| -> f64 {
                groups[..count].iter().map(|group| sum.of(*group)).sum()
            };
            let (mut band, mut edge) = (PathBuilder::fill(), PathBuilder::stroke(px(LINE)));
            let (mut has_band, mut has_edge) = (false, false);
            for run in &picture.runs {
                if run.iter().all(|moment| moment.sum.of(*group) <= 0.) {
                    continue;
                }
                let line = along(of, run);
                let upper = line
                    .iter()
                    .map(|(x, sum)| (*x, of.y(below(sum, at + 1), most)));
                let lower = line.iter().map(|(x, sum)| (*x, of.y(below(sum, at), most)));
                for (at, (x, y)) in upper.clone().chain(lower.clone().rev()).enumerate() {
                    match at {
                        0 => band.move_to(self.place(x, y)),
                        _ => band.line_to(self.place(x, y)),
                    }
                }
                band.close();
                has_band = true;
                // Where it is too low to be seen it has no line, which would lie on that of the one below it.
                let mut goes_on = false;
                for ((x, top), (_, foot)) in upper.zip(lower) {
                    let seen = foot - top >= 1.;
                    match (seen, goes_on) {
                        (true, true) => edge.line_to(self.place(x, top)),
                        (true, false) => edge.move_to(self.place(x, top)),
                        (false, _) => {}
                    }
                    has_edge |= seen && goes_on;
                    goes_on = seen;
                }
            }
            let band = has_band.then(|| band.build().ok()).flatten();
            self.bands.extend(band.map(|band| (*group, band)));
            let edge = has_edge.then(|| edge.build().ok()).flatten();
            self.edges.extend(edge.map(|edge| (*group, edge)));
        }
    }

    fn columns(&mut self, of: &Picture) {
        let (picture, most) = (of.report.picture(of.alone), of.most());
        for (at, sum) in picture.pieces.iter().enumerate() {
            let Some(sum) = sum else { continue };
            let (from, slot) = of.lies(at);
            let wide = (slot * OF_PIECE).min(COLUMN);
            let left = from + (slot - wide) / 2.;
            let mut below = 0.;
            for group in of.groups() {
                let (foot, top) = (of.y(below, most), of.y(below + sum.of(group), most));
                below += sum.of(group);
                // What parts it from the next is taken off it, so that all of them are as high as they came to.
                let high = foot - top - 1.5;
                if high < 0.5 {
                    continue;
                }
                let part = Bounds::new(self.place(left, top), size(px(wide), px(high)));
                self.bars.push((at, group, part));
            }
        }
    }

    /// Paints it with each piece as strong as `shown` has it.
    fn paint(&self, of: &Picture, shown: &[f32], look: &Tokens, window: &mut Window) {
        for (at, group, part) in &self.bars {
            let color = ink(*group, look).opacity(shown[*at]);
            window.paint_quad(fill(*part, color).corner_radii(px(2.)));
        }
        let mut at = 0;
        while at < shown.len() && !self.bands.is_empty() {
            let strength = shown[at];
            let same = shown[at..].iter().take_while(|own| **own == strength);
            let next = at + same.count();
            let (from, _) = of.lies(at);
            let (last, wide) = of.lies(next - 1);
            let corner = self.bounds.origin + point(px(from), px(0.));
            let high = self.bounds.size.height;
            let bounds = Bounds::new(corner, size(px(last + wide - from), high));
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for (group, band) in &self.bands {
                    let color = ink(*group, look).opacity(SHADE * strength);
                    window.paint_path(band.clone(), color);
                }
                for (group, edge) in &self.edges {
                    window.paint_path(edge.clone(), ink(*group, look).opacity(strength));
                }
            });
            at = next;
        }
    }
}

/// Where a run goes: of more moments than it has pixels only some can be seen, and one by itself is as long as it is
/// from the moment before.
fn along<'a>(of: &Picture, run: &'a [Moment]) -> Vec<(f32, &'a Sum)> {
    if let [only] = run {
        let to = of.x(only.at).max(3.);
        let from = of.x(only.at - of.apart()).min(to - 3.);
        return vec![(from, &only.sum), (to, &only.sum)];
    }
    let mut line: Vec<(f32, &Sum)> = Vec::with_capacity(run.len());
    for (at, moment) in run.iter().enumerate() {
        let x = of.x(moment.at);
        let ends = at == 0 || at + 1 == run.len();
        if ends || line.last().is_none_or(|(last, _)| x - last > 0.7) {
            line.push((x, &moment.sum));
        }
    }
    line
}

/// What stays from one drawing to the next.
#[derive(Default)]
struct Kept {
    drawn: RefCell<Option<(u64, Rc<Drawn>)>>,
    /// Which piece is lit.
    lights: Turns<Option<usize>>,
}

impl Picture {
    /// A number for what it is drawn from, but for what is lit.
    fn told(&self) -> u64 {
        made_of((self.nth, self.alone, self.columns, self.wide.to_bits()))
    }

    /// The picture as a part of its own, which stays as it was drawn while the pointer goes over it.
    fn part(&self) -> Child {
        let own = self.clone();
        let told = (made_of((self.told(), self.lit)), &[][..]);
        let wide = px(self.wide);
        let draw = move |window: &mut Window, cx: &mut App| {
            let painted = own.painted(window, cx);
            let whole = el("div").style(format!("height:{HIGH}px")).put(painted);
            whole.into_any_element()
        };
        sliding_but_for("usage/time/plot", "time/plot/part", wide, told, draw)
    }

    fn painted(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let kept = window.use_keyed_state("time/plot/kept", cx, |_, _| Rc::new(Kept::default()));
        let kept = kept.read(cx).clone();
        let look = cx.look();
        let (along, before) = kept.lights.to(self.lit, TURNS, window, cx);
        let (of, told) = (self.clone(), self.told());
        let paints = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
            let known = kept.drawn.borrow().clone();
            let known = known.filter(|(own, drawn)| *own == told && drawn.bounds == bounds);
            let drawn = known.map(|(_, drawn)| drawn).unwrap_or_else(|| {
                let own = Rc::new(Drawn::new(&of, bounds));
                kept.drawn.replace(Some((told, own.clone())));
                own
            });
            if let Some(lit) = of.lit {
                let (from, wide) = of.lies(lit);
                let corner = bounds.origin + point(px(from), px(0.));
                let band = Bounds::new(corner, size(px(wide), bounds.size.height));
                let color = look.surface_2.opacity(0.62 * along);
                window.paint_quad(fill(band, color).corner_radii(px(4.)));
            }
            let pieces = 0..of.pieces().len();
            let shown = pieces.map(|at| {
                let (from, to) = (of.strength(at, before), of.strength(at, of.lit));
                from + (to - from) * along
            });
            let shown: Vec<f32> = shown.collect();
            drawn.paint(&of, &shown, &look, window);
            // With a piece lit, that one is what the picture is about.
            if of.lit.is_none() {
                of.levels(bounds, &look, window);
            }
        };
        canvas(|_, _, _| {}, paints).size_full()
    }

    /// What the period and the one before it came to, through all of each.
    fn levels(&self, bounds: Bounds<Pixels>, look: &Tokens, window: &mut Window) {
        if !self.report.asked.figure.is_of_one() {
            return;
        }
        let most = self.most();
        let level = self.report.period.of(self.alone);
        let turn = self.report.turn.map_or(0., |turn| self.x(turn));
        let before = (0., turn, level.was, look.text_muted);
        let now = (turn, self.wide, level.now, look.text);
        for (from, to, level, color) in [before, now] {
            let Some(level) = level.filter(|_| to > from) else {
                continue;
            };
            let top = self.y(level, most) - 0.6;
            let mut from = from;
            while from < to {
                let long = 5_f32.min(to - from);
                let corner = bounds.origin + point(px(from), px(top));
                window.paint_quad(fill(Bounds::new(corner, size(px(long), px(1.25))), color));
                from += 9.;
            }
        }
    }
}

// ── What answers ────────────────────────────────────────────────────────

/// Where the pointer is on the picture.
type Over = Option<Point<Pixels>>;

/// Tells `over` where the pointer goes on what it fills.
fn hears(over: Entity<Over>) -> impl IntoElement {
    let paints = move |_, area: gpui_kit::Hitbox, window: &mut Window, _: &mut App| {
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            // A page that scrolls has it elsewhere before it is laid out there.
            let at = event.position - area.current_bounds(window).origin;
            let to = area.is_hovered(window).then_some(at);
            over.update(cx, |over, cx| {
                if *over != to {
                    *over = to;
                    cx.notify();
                }
            });
        });
    };
    let lies = |bounds, window: &mut Window, _: &mut App| {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    };
    canvas(lies, paints).absolute().inset_0()
}

impl Picture {
    /// The picture with its ruler, and what the pointer is told. `lights` is told when the piece begins that was
    /// pressed.
    pub fn draw(
        self,
        lights: impl Fn(Millis, &mut App) + Clone + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let over = window.use_keyed_state("time/plot/over", cx, |_, _| Over::None);
        let at = *over.read(cx);
        let tells = at.and_then(|at| self.tells(at.x.as_f32(), at.y.as_f32()));
        let leaves = over.clone();
        let (pressed, press) = (self.clone(), lights.clone());
        let figure = self.report.asked.figure.name(self.report.asked.per);
        let line = tells.as_ref().and_then(|tells| tells.line);
        let line = line.map(|x| el("i.tm-pointer").style(format!("left:{x}px")));
        let plot = el("div.ct-plot.tm-plot")
            .key(SharedString::from(format!("time/plot/{}", self.looks())))
            .style(format!("height:{HIGH}px"))
            .role("img")
            .says(format!("{figure} over time"))
            .on_hover(move |on, _, cx| {
                if !on {
                    leaves.update(cx, |over, cx| {
                        *over = None;
                        cx.notify();
                    });
                }
            })
            .tab(false)
            .press(move |own, _, cx| {
                let x = own.along().unwrap_or(1.) * pressed.wide;
                if let Some(piece) = pressed.pieces().get(pressed.piece_at(x)) {
                    press(piece.span.from, cx);
                }
            })
            .child(self.part())
            .put(hears(over))
            .children(self.counts(window, cx))
            .children(line)
            .children(tells.map(|tells| {
                let letters = stands_as(&["div.ct-tip", "span"], window, cx);
                tells.draw(letters.letters.size)
            }));
        el("div.ct-time")
            .key("time/over-time")
            .child(plot)
            .child(self.ruler(lights, window, cx))
    }

    /// What it is another picture by, which comes up anew.
    fn looks(&self) -> u64 {
        let asked = &self.report.asked;
        made_of((
            asked.range,
            asked.figure,
            asked.per,
            self.alone,
            self.columns,
        ))
    }

    /// What each column came to, above it, while they have room for that, or what is lit.
    fn counts(&self, window: &mut Window, cx: &mut App) -> Vec<El> {
        let picture = self.report.picture(self.alone);
        if !self.columns {
            let lit = self.lit.and_then(|at| Some((at, picture.pieces[at]?)));
            return lit
                .map(|(at, sum)| {
                    let (from, wide) = self.lies(at);
                    el("small.tm-count.on")
                        .style(format!("left:{from}px;width:{wide}px;top:2px"))
                        .child(el("span").child(words::brief(sum.all())))
                })
                .into_iter()
                .collect();
        }
        let most = self.most();
        let sums = picture.pieces.iter().enumerate();
        let sums = sums.filter_map(|(at, sum)| Some((at, words::brief((*sum)?.all()), (*sum)?)));
        let letters = stands_as(&["div.tm-plot", "small.tm-count"], window, cx)
            .letters
            .size;
        let longest = sums
            .clone()
            .map(|(_, count, _)| count.len())
            .max()
            .unwrap_or(0);
        let need = longest as f32 * letters * 0.56 + 4.;
        let has_room = (0..picture.pieces.len()).all(|at| self.lies(at).1 >= need);
        if !has_room {
            return Vec::new();
        }
        sums.map(|(at, count, sum)| {
            let (from, wide) = self.lies(at);
            let top = self.y(sum.all(), most) - 18.;
            el("small.tm-count")
                .class_if(self.lit == Some(at), "on")
                .class_if(self.strength(at, self.lit) < 1., "faint")
                .style(format!("left:{from}px;width:{wide}px;top:{top}px"))
                .child(el("span").child(count))
        })
        .collect()
    }

    /// The pieces, each of which is lit as it is pressed, with the names of as many as have room for that. A name is
    /// pressed for its own piece, also where it lies over the next ones: those are pressed in the picture.
    fn ruler(
        &self,
        lights: impl Fn(Millis, &mut App) + Clone + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let pieces = self.pieces();
        let letters = stands_as(&["div.ct-ruler", "button"], window, cx)
            .letters
            .size;
        let longest = pieces.iter().map(|piece| piece.mark.chars().count()).max();
        let need = longest.unwrap_or(0) as f32 * letters * 0.56 + 10.;
        let narrowest = (0..pieces.len())
            .map(|at| self.lies(at).1)
            .fold(f32::MAX, f32::min);
        // One that is named is as wide as its name, for which those beside it share what is left: each of them can still be
        // pressed, also beside the first and the last, whose names stand within the picture.
        let every = match need <= narrowest {
            true => 1,
            false => {
                let others = (1.5 * need - narrowest / 2. - LEAST) / (narrowest - LEAST).max(1.);
                others.ceil().max(2.) as usize
            }
        };
        let picture = self.report.picture(self.alone);
        let last = pieces.len().saturating_sub(1);
        let is_named = |at: &usize| (last - at).is_multiple_of(every);
        let named = |at: usize| {
            let (from, slot) = self.lies(at);
            let wide = slot.max(need);
            let left = (from + (slot - wide) / 2.).clamp(0., (self.wide - wide).max(0.));
            (left, wide)
        };
        let lies = |at: usize| {
            if is_named(&at) {
                return named(at);
            }
            let before = (0..at).rev().find(is_named);
            let after = (at + 1..=last).find(is_named).unwrap_or(last);
            let (first, from) = match before {
                Some(before) => {
                    let (left, wide) = named(before);
                    (before + 1, left + wide)
                }
                None => (0, self.lies(0).0),
            };
            let each = ((named(after).0 - from) / (after - first) as f32).max(1.);
            (from + each * (at - first) as f32, each)
        };
        let own = pieces.iter().enumerate().map(|(at, piece)| {
            let ((left, wide), named) = (lies(at), is_named(&at));
            let came = picture.pieces[at].map(|sum| format!(", {}", words::brief(sum.all())));
            let (lights, begins) = (lights.clone(), piece.span.from);
            el("button")
                .key(SharedString::from(format!("time/piece/{at}")))
                .style(format!("left:{left}px;width:{wide}px"))
                .title(match self.lit == Some(at) {
                    true => "Show all of it".into(),
                    false => format!("Only {}", piece.title),
                })
                .says(format!("{}{}", piece.title, came.unwrap_or_default()))
                .pressed(self.lit == Some(at))
                .class_if(!named, "bare")
                .children(named.then(|| piece.mark.clone()))
                .press(move |_, _, cx| lights(begins, cx))
        });
        el("div.ct-ruler.tm-ruler").children(own.collect::<Vec<_>>())
    }

    /// What stands where the pointer is.
    fn tells(&self, x: f32, y: f32) -> Option<Tells> {
        let asked = &self.report.asked;
        let picture = self.report.picture(self.alone);
        let (sum, when, line) = match self.columns {
            true => {
                let at = self.piece_at(x);
                let piece = self.pieces().get(at)?;
                let so_far = if piece.open { ", so far" } else { "" };
                let when = format!("{}{so_far}", piece.title);
                ((*picture.pieces.get(at)?)?, when, None)
            }
            false => {
                let far = |moment: &&Moment| (self.x(moment.at) - x).abs();
                let all = picture.runs.iter().flatten();
                let own = all.min_by(|one, other| far(one).total_cmp(&far(other)))?;
                // Where none is for long there is nothing to tell.
                if far(&own) > self.step().max(REACH) {
                    return None;
                }
                (own.sum, self.when(own.at), Some(self.x(own.at)))
            }
        };
        let all = sum.all();
        let mut rows: Vec<(Group, f64)> = match asked.figure.has_causes() {
            true => self
                .groups()
                .into_iter()
                .map(|group| (group, sum.of(group)))
                .collect(),
            false => Vec::new(),
        };
        let least = least(rows.iter().map(|(_, own)| *own));
        rows.retain(|(_, own)| *own >= least);
        rows.sort_by(|one, other| other.1.total_cmp(&one.1));
        let of = match (asked.figure.is_of_one(), asked.per) {
            (true, Per::Chat) => many(sum.count, "chat", "chats"),
            _ => many(sum.count, "reply", "replies"),
        };
        Some(Tells {
            all: words::brief(all),
            when,
            rows,
            of,
            line,
            place: (x, y, self.wide),
        })
    }

    /// What of the time counts for a line at `at`.
    fn when(&self, at: Millis) -> String {
        if self.report.unit != Unit::Hour {
            // The end of a day is the beginning of the next.
            let look = match self.span().1 - at > THIS_YEAR {
                true => Look::Date,
                false => Look::MonthDay,
            };
            return format!("the week up to {}", format::time(at - 1, look));
        }
        let hour = format::time(at, Look::Hour);
        let was = self.report.turn.is_some_and(|turn| at <= turn);
        format!(
            "the day up to {hour}{}",
            if was { " yesterday" } else { "" }
        )
    }
}

/// What is told beside the pointer.
struct Tells {
    all: String,
    when: String,
    rows: Vec<(Group, f64)>,
    of: String,
    /// Where a line stands for that moment.
    line: Option<f32>,
    /// Where the pointer is, and how wide all of it.
    place: (f32, f32, f32),
}

impl Tells {
    /// How wide it comes out in letters that large, near enough to stand whole within the picture.
    fn wide(&self, letters: f32) -> f32 {
        let head = self.all.len() + self.when.chars().count() + 1;
        let rows = self.rows.iter();
        let rows = rows.map(|(group, took)| words::brief(*took).len() + group.name().len() + 4);
        rows.fold(head, usize::max) as f32 * letters * 0.56 + 24.
    }

    fn draw(self, letters: f32) -> El {
        let (x, y, wide) = self.place;
        let tall = 52. + 18. * self.rows.len() as f32;
        let top = (y + 16.).min(HIGH - tall).max(2.);
        // Beside the pointer, as far as the picture reaches.
        let room = (wide - self.wide(letters)).max(0.);
        let side = match x > wide / 2. {
            true => format!("right:{}px", (wide - x + 12.).min(room)),
            false => format!("left:{}px", (x + 12.).min(room)),
        };
        let rows = self.rows.into_iter().map(|(group, took)| {
            el("span")
                .child(el("i").class(class(group)))
                .child(el("b").child(words::brief(took)))
                .child(group.name())
        });
        el("div.ct-tip")
            .key("time/told")
            .style(format!("top:{top}px;{side}"))
            .child(el("span").child(el("b").child(self.all)).child(self.when))
            .children(rows)
            .child(el("span").child(self.of))
    }
}
