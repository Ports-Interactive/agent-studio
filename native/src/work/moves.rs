//! How the rows of a reply that runs come, change and fold away (ToolActivity.svelte), and how what its
//! reader opens appears. Layout changes at once and the motion plays over it, by opacity and by where
//! a row is drawn alone, so that nothing measured moves. There is none where the system asks for less.
#[cfg(test)]
mod tests;

use super::lane::Lane;
use crate::{
    chat::Draw,
    look::{Curve, HasLook},
    motion::{EASE, EASE_IN_OUT, eased},
    ui::{Pass, cycle, faded},
};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, ParentElement, Pixels, Rgba, SharedString, Size, Styled,
    TimedTransformation, Transformation, Window, div, point, px, relative, svg,
};
use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// How far below its place a row comes from, and a label whose count changed.
const COMES: f32 = 6.;
const COUNTS: f32 = 4.;
/// How far one that folds away rises.
const RISES: f32 = 10.;
/// How soon after some folded the other rows are placed anew, for them to slide there.
const SOON: Duration = Duration::from_millis(100);
/// How often the band of light crosses a verb, in seconds, and the part of that it takes.
const SWEEPS: f64 = 2.4;
const CROSSES: f32 = 0.6;
/// How wide the band is, and the whole of the veil it is a gap in, beside the verb.
const BAND: f32 = 0.6;
const VEIL: f32 = 2. + BAND;

/// A row of a group while its reply runs: a call, what those that folded come to, or how many more
/// run than show.
#[derive(Clone)]
pub struct Row {
    /// Its piece's key.
    pub key: SharedString,
    /// What it shows goes by this name in its lane.
    pub name: SharedString,
    /// It sums up the calls that folded: the first of them turns into it in its place.
    pub sums: bool,
    pub draw: Draw,
}

/// A row that folded away, drawn where it was.
#[derive(Clone)]
struct Gone {
    began: Instant,
    top: Pixels,
    draw: Draw,
}

/// Where the rows of a group are, from its top.
#[derive(Default)]
struct Rows {
    /// Where the first of them was placed, and in which frame.
    top: Option<(u64, Pixels)>,
    places: HashMap<SharedString, Pixels>,
    /// Where they were as some folded, until each is placed again.
    before: Option<(Instant, HashMap<SharedString, Pixels>)>,
    /// Those on their way, and how far below their places they began.
    slides: HashMap<SharedString, (Instant, Pixels)>,
    gone: Vec<Gone>,
}

/// What something said last, and when it began to if it said something else before.
struct Said {
    says: u64,
    since: Option<Instant>,
}

/// What moves of a message's work.
#[derive(Default)]
pub struct Moves {
    /// Counts the frames: one begins as something is drawn after others were placed.
    frame: u64,
    placed: bool,
    groups: HashMap<SharedString, Rows>,
    /// When the rows came that came just now, by their keys.
    came: HashMap<SharedString, Instant>,
    /// What rows say, by their names and by what of it can change.
    said: HashMap<SharedString, HashMap<&'static str, Said>>,
}

impl Moves {
    /// The rows of a group are `rows` now and were `before`. New ones come, those that folded away
    /// fade where they were, and the others slide to where they are now.
    pub fn changed(&mut self, group: &SharedString, before: &[Row], rows: &[Row], now: Instant) {
        let long = Duration::from_secs(1);
        self.came
            .retain(|_, came| now.saturating_duration_since(*came) < long);
        let same = |row: &Row, was: &Row| was.key == row.key && was.sums == row.sums;
        for row in rows {
            if !before.iter().any(|was| same(row, was)) {
                self.came.insert(row.key.clone(), now);
            }
        }
        for was in before {
            if !rows.iter().any(|row| row.name == was.name) {
                self.said.remove(&was.name);
            }
        }
        let stays = |was: &&Row| rows.iter().any(|row| row.key == was.key);
        let mut folded = before.iter().filter(|was| !stays(was)).peekable();
        if folded.peek().is_none() {
            return;
        }
        let known = self.groups.entry(group.clone()).or_default();
        for was in folded {
            if let Some(top) = known.places.remove(&was.key) {
                known.gone.push(Gone {
                    began: now,
                    top,
                    draw: was.draw.clone(),
                });
            }
        }
        known.before = Some((now, known.places.clone()));
    }

    /// Something is drawn: when the row `key` came, if that was just now.
    fn drawn(&mut self, key: &SharedString) -> Option<Instant> {
        if std::mem::take(&mut self.placed) {
            self.frame += 1;
        }
        self.came.get(key).copied()
    }

    /// The rows of `group` that fade now where they were.
    fn gone(&mut self, group: &SharedString, long: Duration, now: Instant) -> Vec<Gone> {
        let Some(known) = self.groups.get_mut(group) else {
            return Vec::new();
        };
        known
            .gone
            .retain(|gone| now.saturating_duration_since(gone.began) < long);
        known.gone.clone()
    }

    /// The row `key` of `group` lies at `top`: how far below that it is drawn, on its way there from
    /// where it was as others folded, by `curve` in the time `over`. The `first` row is the group's
    /// top.
    fn place(
        &mut self,
        group: &SharedString,
        (key, first): (&SharedString, bool),
        top: Pixels,
        now: Instant,
        (over, curve): (Duration, Curve),
    ) -> Pixels {
        self.placed = true;
        let frame = self.frame;
        let rows = self.groups.entry(group.clone()).or_default();
        if first {
            rows.top = Some((frame, top));
        }
        // Beside a first row that is off the screen nothing is known of the others.
        let Some((_, start)) = rows.top.filter(|(of, _)| *of == frame) else {
            rows.places.remove(key);
            return px(0.);
        };
        let place = top - start;
        let was = match &mut rows.before {
            Some((folded, before)) if now.saturating_duration_since(*folded) < SOON => {
                before.remove(key)
            }
            _ => None,
        };
        if let Some(was) = was.filter(|was| (*was - place).abs() >= px(0.5)) {
            rows.slides.insert(key.clone(), (now, was - place));
        }
        let left = rows.slides.get(key).map_or(px(0.), |(began, from)| {
            let passed = now.saturating_duration_since(*began).as_secs_f32();
            *from * (1. - eased(curve, (passed / over.as_secs_f32()).min(1.)))
        });
        if left == px(0.) {
            rows.slides.remove(key);
        }
        rows.places.insert(key.clone(), place + left);
        left
    }

    /// When `what` of the row `name` began to say `says`, if it said something else before.
    fn since(
        &mut self,
        name: &SharedString,
        what: &'static str,
        says: u64,
        now: Instant,
    ) -> Option<Instant> {
        let known = self.said.entry(name.clone()).or_default();
        let known = known.entry(what).or_insert(Said { says, since: None });
        if known.says != says {
            *known = Said {
                says,
                since: Some(now),
            };
        }
        known.since
    }
}

/// How far along `curve` what began then is after `over`, all of the way where nothing moves. It has
/// the window drawn again until it is there.
fn along(began: Instant, over: Duration, curve: Curve, window: &mut Window, cx: &mut App) -> f32 {
    let now = cx.background_executor().now();
    let passed = now.saturating_duration_since(began);
    if cx.reduce_motion() || passed >= over {
        return 1.;
    }
    window.request_animation_frame();
    eased(curve, passed.as_secs_f32() / over.as_secs_f32())
}

/// A row of `group` while its reply runs. The `first` has those that folded away over it.
pub fn row(
    lane: &Rc<Lane>,
    group: &SharedString,
    row: &Row,
    first: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let (now, over) = (cx.background_executor().now(), look.duration_slow);
    let (came, gone) = {
        let moves = &mut lane.work.borrow_mut().moves;
        let gone = match first && !cx.reduce_motion() {
            true => moves.gone(group, over, now),
            false => Vec::new(),
        };
        (moves.drawn(&row.key), gone)
    };
    let shown = came.map_or(1., |came| along(came, over, look.ease_out, window, cx));
    let content = (row.draw)(window, cx);
    let gone: Vec<AnyElement> = gone
        .into_iter()
        .map(|gone| {
            window.request_animation_frame();
            let passed = now.saturating_duration_since(gone.began).as_secs_f32();
            // Svelte's `cubicOut`, whose square is its opacity.
            let left = (1. - passed / over.as_secs_f32()).powi(3);
            let drawn = faded((gone.draw)(window, cx), left * left);
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(gone.top - window.pixel_snap(px(RISES * (1. - left))))
                .child(drawn)
                .into_any_element()
        })
        .collect();
    let moved = Moved {
        opacity: shown,
        below: px(COMES * (1. - shown)),
        row: Some((lane.clone(), group.clone(), row.key.clone(), first)),
        ..Moved::new(content)
    };
    div()
        .relative()
        .w_full()
        .child(moved)
        .children(gone)
        .into_any_element()
}

/// What the reader `opened` then, or has not had open lately: it fades in below what opened it.
pub fn revealed(
    opened: Option<Instant>,
    content: AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(opened) = opened else {
        return content;
    };
    let over = cx.look().duration_fast;
    match along(opened, over, EASE, window, cx) {
        shown if shown >= 1. => content,
        shown => faded(content, shown).into_any_element(),
    }
}

/// How far `what` of the row `name` has come back since it began to say `says`.
fn turned(
    lane: &Lane,
    (name, what): (&SharedString, &'static str),
    says: u64,
    over: Duration,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let now = cx.background_executor().now();
    let since = {
        let moves = &mut lane.work.borrow_mut().moves;
        moves.since(name, what, says, now)
    };
    let curve = cx.look().ease_out;
    since.map_or(1., |since| along(since, over, curve, window, cx))
}

/// The words of a group's summary, which come back a little from below as they change.
pub fn counted(
    lane: &Lane,
    name: &SharedString,
    says: u64,
    words: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let over = cx.look().duration_slow;
    let shown = turned(lane, (name, "words"), says, over, window, cx);
    let moved = Moved {
        opacity: 0.35 + 0.65 * shown,
        below: px(COUNTS * (1. - shown)),
        ..Moved::new(words)
    };
    moved.into_any_element()
}

/// How a call stands, whose mark pops in as that changes, where `pops` says so.
pub fn popped(
    lane: &Lane,
    name: &SharedString,
    (stands, pops): (u64, bool),
    mark: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let over = cx.look().duration;
    let shown = turned(lane, (name, "stands"), stands, over, window, cx);
    if !pops {
        return mark.into_any_element();
    }
    let moved = Moved {
        opacity: shown,
        scale: 0.6 + 0.4 * shown,
        ..Moved::new(mark)
    };
    moved.into_any_element()
}

/// The `line` that says below a row what the latest `call` within it does, which comes as another
/// begins.
pub fn followed(
    lane: &Lane,
    name: &SharedString,
    call: Option<u64>,
    line: Option<impl IntoElement>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let (over, call) = (cx.look().duration, call.unwrap_or_default());
    let shown = turned(lane, (name, "within"), call, over, window, cx);
    let moved = Moved {
        opacity: shown,
        below: px(COMES * (1. - shown)),
        ..Moved::new(line?)
    };
    Some(moved.into_any_element())
}

/// How much of `ground` over `text` has that read as `quiet`.
fn veil(text: Hsla, quiet: Hsla, ground: Hsla) -> f32 {
    let [text, quiet, ground] = [text, quiet, ground].map(|color| {
        let Rgba { r, g, b, .. } = color.into();
        [r, g, b]
    });
    let (mut part, mut whole) = (0., 0.);
    for at in 0..3 {
        let way = ground[at] - text[at];
        part += (quiet[at] - text[at]) * way;
        whole += way * way;
    }
    if whole > 0. {
        (part / whole).clamp(0., 1.)
    } else {
        0.
    }
}

/// How far left of a verb as wide as `verb` its veil begins, as the gap in it crosses from left to
/// right and then rests past the end.
fn swept(passed: Duration, verb: Pixels) -> Pixels {
    let share = (cycle(passed, SWEEPS) / CROSSES).min(1.);
    verb * (1. + BAND) * (1. - eased(EASE_IN_OUT, share))
}

fn sweeps(passed: Duration, veil: Size<Pixels>) -> Transformation {
    let left = swept(passed, veil.width / VEIL);
    Transformation::translate(point(-left, px(0.)))
}

/// The verb of a call at work: a band of brighter text crosses it again and again. The words are as
/// bright as the band has them, under a veil of the `ground` they stand on with a gap in it, which the
/// window moves without drawing the chat again.
pub fn sheen(
    lane: &Lane,
    name: &SharedString,
    verb: SharedString,
    ground: Hsla,
    cx: &App,
) -> AnyElement {
    let look = cx.look();
    if cx.reduce_motion() {
        return div()
            .text_color(look.text_secondary)
            .child(verb)
            .into_any_element();
    }
    let now = cx.background_executor().now();
    let began = {
        let moves = &mut lane.work.borrow_mut().moves;
        let known = moves.said.entry(name.clone()).or_default();
        let known = known.entry("shines").or_insert(Said {
            says: 0,
            since: Some(now),
        });
        known.since.unwrap_or(now)
    };
    let veil = ground.opacity(veil(look.text, look.text_secondary, ground));
    let gap = svg()
        .path("marks/sheen.svg")
        .absolute()
        .top_0()
        .left_0()
        .w(relative(VEIL))
        .h_full()
        .text_color(veil)
        .with_timed_transformation(TimedTransformation::following(began, sweeps));
    div()
        .relative()
        .text_color(look.text)
        .child(verb)
        .child(div().absolute().inset_0().overflow_hidden().child(gap))
        .into_any_element()
}

/// Something drawn away from its place, or not all there yet, whose room stays as it is.
struct Moved {
    child: AnyElement,
    opacity: f32,
    scale: f32,
    /// How far below its place it is drawn.
    below: Pixels,
    /// The row it is, with its group and whether it is the first there: it slides as others fold.
    row: Option<(Rc<Lane>, SharedString, SharedString, bool)>,
}

impl Moved {
    fn new(child: impl IntoElement) -> Self {
        Self {
            child: child.into_any_element(),
            opacity: 1.,
            scale: 1.,
            below: px(0.),
            row: None,
        }
    }
}

impl Element for Moved {
    type RequestLayoutState = ();
    /// How far below its place it is drawn.
    type PrepaintState = Pixels;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Pass {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Pixels {
        let slides = self
            .row
            .as_ref()
            .map_or(px(0.), |(lane, group, key, first)| {
                let now = cx.background_executor().now();
                let moves = &mut lane.work.borrow_mut().moves;
                let look = cx.look();
                let way = (look.duration_slow, look.ease_out);
                moves.place(group, (key, *first), bounds.top(), now, way)
            });
        let slides = if cx.reduce_motion() { px(0.) } else { slides };
        if slides != px(0.) {
            window.request_animation_frame();
        }
        let below = self.below + slides;
        let offset = window.pixel_snap_point(point(px(0.), below));
        window.with_element_offset(offset, |window| self.child.prepaint(window, cx));
        below
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        mut bounds: Bounds<Pixels>,
        _: &mut (),
        below: &mut Pixels,
        window: &mut Window,
        cx: &mut App,
    ) {
        bounds.origin.y += *below;
        let (child, scale) = (&mut self.child, self.scale);
        window.with_group_opacity(self.opacity, bounds.dilate(px(8.)), |window| {
            if scale == 1. {
                return child.paint(window, cx);
            }
            window.with_scale(bounds.center(), scale, |window| child.paint(window, cx));
        });
    }
}
