//! The picture of a context over time beneath whatever the pointer has told on it: each kind in its color along all
//! replies and the lit one in full over that, what parts them, every compaction and where the chat compacts by itself.
//! It is a part of its own, which stays as it was drawn while the pointer goes over it.
use super::{
    graph::{Axis, HIGH, NEXT, Run, inks, runs},
    history::{History, KINDS, Kinds, whole},
};
use crate::{
    kit::{Child, el, sliding_but_for},
    look::HasLook,
    ui::made_of,
};
use gpui_kit::{
    App, Bounds, IntoElement, Path, PathBuilder, Pixels, Styled as _, Window, canvas, fill, point,
    px, size,
};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

/// How much of its color a kind has along a reply that is not lit, and along each once another kind is looked into.
const FAINT: f32 = 0.36;
const OTHER: [f32; 2] = [0.07, 0.16];
/// How long the lights take to be others.
const TURNS: Duration = Duration::from_millis(280);

/// The reply that is lit, and the kind that is looked into.
type Lights = (usize, Option<usize>);

/// How much of its color a kind has along a reply, by the kind that is looked into.
fn shows(kind: usize, into: Option<usize>, is_lit: bool) -> f32 {
    match into {
        Some(into) if into != kind => OTHER[usize::from(is_lit)],
        _ if is_lit => 1.,
        _ => FAINT,
    }
}

/// How much of a color goes over as much of it as `beneath`, for `to` of it to show.
fn over(to: f32, beneath: f32) -> f32 {
    ((to - beneath) / (1. - beneath).max(f32::EPSILON)).clamp(0., 1.)
}

/// One kind along some replies, by its lower line and its upper one.
type Line = Vec<(f32, Kinds)>;

/// A history where it stands in the window.
struct Drawn {
    of: Rc<History>,
    axis: Rc<Axis>,
    bounds: Bounds<Pixels>,
    room: f64,
    /// What was there along each reply, from one compaction to the next.
    lines: Vec<Vec<Line>>,
    /// Each kind along all of them. They are as many shapes however many replies there are.
    kinds: Vec<Option<Path>>,
    /// What parts them, and where the chat was compacted.
    seams: Option<Path>,
    marks: Option<Path>,
}

impl Drawn {
    fn new(of: &Rc<History>, axis: &Rc<Axis>, bounds: Bounds<Pixels>, room: f64) -> Self {
        let each = runs(of).into_iter().enumerate().map(|(reply, runs)| {
            let lines = runs.iter().map(|run| line(axis, reply, run));
            lines.collect::<Vec<_>>()
        });
        let mut own = Self {
            of: of.clone(),
            axis: axis.clone(),
            bounds,
            room,
            lines: each.collect(),
            kinds: Vec::new(),
            seams: None,
            marks: None,
        };
        own.kinds = (0..KINDS)
            .map(|kind| own.along(0..own.lines.len(), kind))
            .collect();
        own.seams = own.seams();
        own.marks = own.marks();
        own
    }

    fn y(&self, tokens: u64) -> f32 {
        let high = self.bounds.size.height.as_f32();
        high - (tokens as f64 / self.room.max(1.)) as f32 * high
    }

    fn place(&self, x: f32, y: f32) -> gpui_kit::Point<Pixels> {
        self.bounds.origin + point(px(x), px(y))
    }

    /// The runs of these replies in which there was any of `kind`.
    fn with(&self, replies: Range<usize>, kind: usize) -> impl Iterator<Item = &Line> {
        let lines = self.lines.get(replies).unwrap_or_default();
        let lines = lines.iter().flatten();
        lines.filter(move |line| line.iter().any(|(_, own)| own[kind] > 0))
    }

    /// What `kind` took along these replies.
    fn along(&self, replies: Range<usize>, kind: usize) -> Option<Path> {
        let mut path = PathBuilder::fill();
        let mut some = false;
        for line in self.with(replies, kind) {
            some = true;
            let upper = line.iter().map(|(x, own)| (*x, own[..=kind].iter().sum()));
            let lower = line.iter().map(|(x, own)| (*x, own[..kind].iter().sum()));
            for (at, (x, tokens)) in upper.chain(lower.rev()).enumerate() {
                let to = self.place(x, self.y(tokens));
                match at {
                    0 => path.move_to(to),
                    _ => path.line_to(to),
                }
            }
            path.close();
        }
        some.then(|| path.build().ok())?
    }

    /// The upper line of each kind, and where a reply ended or was compacted.
    fn seams(&self) -> Option<Path> {
        let mut path = PathBuilder::stroke(px(0.9));
        let all = 0..self.lines.len();
        for kind in 0..KINDS {
            for line in self.with(all.clone(), kind) {
                for (at, (x, own)) in line.iter().enumerate() {
                    let to = self.place(*x, self.y(own[..=kind].iter().sum()));
                    match at {
                        0 => path.move_to(to),
                        _ => path.line_to(to),
                    }
                }
            }
        }
        let foot = self.bounds.size.height.as_f32();
        for (x, own) in self.lines.iter().flatten().filter_map(|line| line.last()) {
            path.move_to(self.place(*x, self.y(whole(own))));
            path.line_to(self.place(*x, foot));
        }
        path.build()
            .ok()
            .filter(|_| self.lines.iter().any(|own| !own.is_empty()))
    }

    fn marks(&self) -> Option<Path> {
        let mut path = PathBuilder::stroke(px(1.5));
        let wide = self.bounds.size.width.as_f32();
        let replies = self.of.replies.iter().enumerate();
        let cuts = replies.flat_map(|(reply, own)| own.cuts.iter().map(move |cut| (reply, cut)));
        let mut some = false;
        for (reply, cut) in cuts {
            some = true;
            let x = self.axis.x(reply, cut.at).clamp(4.5, (wide - 4.5).max(4.5));
            let y = self.y(cut.from).max(8.);
            path.move_to(self.place(x - 3.5, y - 7.));
            path.line_to(self.place(x, y - 3.));
            path.line_to(self.place(x + 3.5, y - 7.));
        }
        some.then(|| path.build().ok())?
    }
}

/// Where a run of a reply goes: of more requests than it has pixels only some can be seen.
fn line(axis: &Axis, reply: usize, run: &Run) -> Line {
    let mut own: Line = Vec::with_capacity(run.len());
    for (at, (share, kinds)) in run.iter().enumerate() {
        let x = axis.x(reply, *share);
        let ends = at == 0 || at + 1 == run.len();
        if ends || own.last().is_none_or(|(last, _)| x - last > 0.7) {
            own.push((x, *kinds));
        }
    }
    own
}

/// What stays from one drawing to the next.
#[derive(Default)]
struct Kept {
    drawn: RefCell<Option<Rc<Drawn>>>,
    /// The lights before these, and since when they are others.
    before: Cell<Option<Lights>>,
    now: Cell<Option<Lights>>,
    turned: Cell<Option<Instant>>,
}

impl Kept {
    /// How far the lights are on their way to `now`, from what they were before.
    fn turns(&self, now: Lights, window: &mut Window, cx: &App) -> (f32, Lights) {
        let clock = cx.background_executor().now();
        if self.now.get() != Some(now) {
            self.before.set(self.now.get());
            self.now.set(Some(now));
            self.turned.set(Some(clock));
        }
        let from = self.before.get().unwrap_or(now);
        let since = self
            .turned
            .get()
            .map_or(TURNS, |turned| clock.saturating_duration_since(turned));
        if cx.reduce_motion() || since >= TURNS || from == now {
            return (1., now);
        }
        window.request_animation_frame();
        let along = since.as_secs_f32() / TURNS.as_secs_f32();
        // As `ease` has it, near enough.
        (1. - (1. - along).powi(3), from)
    }
}

/// What it is drawn from.
pub struct Plot {
    pub history: Rc<History>,
    pub axis: Rc<Axis>,
    pub lit: usize,
    pub into: Option<usize>,
    pub room: f64,
    pub wide: f32,
    pub limit: Option<(f64, bool)>,
    pub next: Option<(f64, f64)>,
}

impl Plot {
    /// The picture as a part of its own.
    pub fn part(self) -> Child {
        // Its axis goes by the history, by how wide it is and by whether anything comes next.
        let told = made_of((
            Rc::as_ptr(&self.history).addr(),
            (self.lit, self.into),
            format!("{:?}", (self.room, self.limit, self.next)),
        ));
        let (name, wide) = ("panel/context/plot", px(self.wide));
        sliding_but_for(
            name,
            "context/plot/part",
            wide,
            (told, &[]),
            move |window, cx| {
                let painted = self.painted(window, cx);
                let own = el("div").style(format!("height:{HIGH}px")).put(painted);
                own.into_any_element()
            },
        )
    }

    fn painted(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let kept = window.use_keyed_state("context/plot/kept", cx, |_, _| Rc::new(Kept::default()));
        let kept = kept.read(cx).clone();
        let look = cx.look();
        let (band, bg) = (look.surface_2.opacity(0.62), look.bg);
        let (muted, strong) = (look.text_muted, look.accent_strong);
        let inks = inks(window, cx);
        let now = (self.lit, self.into);
        let (along, before) = kept.turns(now, window, cx);
        let (axis, history) = (self.axis.clone(), self.history.clone());
        let (room, limit, next) = (self.room, self.limit, self.next);
        let paints = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
            let known = kept.drawn.borrow().clone();
            let known = known.filter(|own| {
                Rc::ptr_eq(&own.of, &history)
                    && own.axis == axis
                    && own.bounds == bounds
                    && own.room == room
            });
            let drawn = known.unwrap_or_else(|| {
                let own = Rc::new(Drawn::new(&history, &axis, bounds, room));
                kept.drawn.replace(Some(own.clone()));
                own
            });
            let (wide, high) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
            let y = |tokens: f64| high - (tokens / room.max(1.)) as f32 * high;
            let part = |left: f32, top: f32, wide: f32, tall: f32| {
                let corner = bounds.origin + point(px(left), px(top));
                Bounds::new(corner, size(px(wide.max(0.)), px(tall.max(0.))))
            };
            if let Some((from, wide)) = axis.places().get(now.0) {
                window.paint_quad(fill(part(*from, 0., *wide, high), band).corner_radii(px(4.)));
            }
            let mix = |from: f32, to: f32| from + (to - from) * along;
            for (kind, ink) in inks.into_iter().enumerate() {
                let is = |lights: Lights, reply: usize| shows(kind, lights.1, lights.0 == reply);
                let none = usize::MAX;
                let beneath = mix(is(before, none), is(now, none));
                if let Some(path) = &drawn.kinds[kind] {
                    window.paint_path(path.clone(), ink.opacity(beneath));
                }
                // The lit reply over that, and the one that was lit until now as it goes out.
                let gone = (before.0 != now.0).then_some(before.0);
                for reply in [Some(now.0), gone].into_iter().flatten() {
                    let shown = over(mix(is(before, reply), is(now, reply)), beneath);
                    let path = Some(shown).filter(|shown| *shown > 0.);
                    let path = path.and_then(|_| drawn.along(reply..reply + 1, kind));
                    if let Some(path) = path {
                        window.paint_path(path, ink.opacity(shown));
                    }
                }
            }
            if let Some(seams) = &drawn.seams {
                window.paint_path(seams.clone(), bg);
            }
            if let Some((_, left)) = next {
                let own = part(wide - NEXT, y(left), NEXT, high - y(left));
                window.paint_quad(fill(own, strong.opacity(0.9)));
            }
            if let Some(marks) = &drawn.marks {
                window.paint_path(marks.clone(), muted);
            }
            if let Some((limit, moves)) = limit {
                let color = if moves { strong } else { muted.opacity(0.7) };
                let top = y(limit) - 0.75;
                let mut from = 0.;
                while from < wide {
                    let long = 4_f32.min(wide - from);
                    window.paint_quad(fill(part(from, top, long, 1.5), color));
                    from += 7.;
                }
            }
        };
        canvas(|_, _, _| {}, paints).size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_that_is_looked_into_stands_out() {
        assert_eq!(shows(3, None, true), 1.);
        assert_eq!(shows(3, None, false), FAINT);
        assert_eq!(shows(3, Some(3), true), 1.);
        assert_eq!(
            (shows(4, Some(3), true), shows(4, Some(3), false)),
            (0.16, 0.07)
        );
    }

    #[test]
    fn a_light_over_what_is_faint_comes_to_what_it_would_be_alone() {
        for (to, beneath) in [(1., FAINT), (0.16, 0.07), (FAINT, FAINT), (0.5, 0.)] {
            let shown = beneath + over(to, beneath) * (1. - beneath);
            assert!((shown - to).abs() < 1e-6, "{to} over {beneath}: {shown}");
        }
        // Nothing takes any of it away.
        assert_eq!(over(0.1, 0.4), 0.);
    }
}
