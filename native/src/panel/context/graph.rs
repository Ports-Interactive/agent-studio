//! The context along the chat's replies, as high as it was full (1B of the ways drawn on 2026-12-28): each kind in
//! its color, the lit reply in full and the others fainter, every compaction, where it compacts by itself, and
//! when what the pointer is on below was looked up. A press lights a reply.
use super::{
    history::{Along, History, KINDS, Kinds, NAMES, whole},
    plot,
};
use crate::{
    kit::{El, el, stands_as, tokens},
    look::HasLook,
    work::known::How,
};
use gpui_kit::{
    App, Bounds, Hsla, InteractiveElement as _, MouseMoveEvent, Pixels, Point, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, fill, point, px, size,
};
use std::{cell::Cell, rc::Rc};

/// How high it is, and how much of its width what a compaction would leave takes.
pub const HIGH: f32 = 210.;
pub const NEXT: f32 = 46.;
/// How narrow a reply is at least, where all of them have room for that: it is to be pressed.
const LEAST: f32 = 15.;
/// How near to a compaction the pointer is on that, and how small a kind is not told of there.
const NEAR: f32 = 5.;
const SMALL: u64 = 4_000;

// ── Where everything stands ─────────────────────────────────────────────

/// How far to the right each moment of a chat stands: a reply is as wide as the root of how often it asked its
/// model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Axis {
    /// Where each reply begins, and how wide it is.
    places: Vec<(f32, f32)>,
}

impl Axis {
    pub fn new(replies: &[Along], wide: f32) -> Self {
        let count = replies.len().max(1) as f32;
        let least = LEAST.min(wide / count);
        let free = wide - least * count;
        let root = |own: &Along| (own.requests as f32).sqrt();
        let roots: f32 = replies.iter().map(root).sum();
        let mut from = 0.;
        let places = replies.iter().map(|own| {
            let long = match roots > 0. {
                true => least + free * root(own) / roots,
                false => wide / count,
            };
            let place = (from, long);
            from += long;
            place
        });
        Self {
            places: places.collect(),
        }
    }

    pub fn x(&self, reply: usize, share: f64) -> f32 {
        let place = self.places.get(reply).or(self.places.last());
        place.map_or(0., |(from, wide)| from + wide * share as f32)
    }

    /// Which reply stands at `x`, and how far into it that is.
    pub fn at(&self, x: f32) -> Option<(usize, f64)> {
        let last = self.places.len().checked_sub(1)?;
        let after = self.places.partition_point(|(from, _)| *from <= x);
        let reply = after.saturating_sub(1).min(last);
        let (from, wide) = self.places[reply];
        let share = (x - from) / wide.max(f32::MIN_POSITIVE);
        Some((reply, f64::from(share.clamp(0., 1.))))
    }

    pub fn places(&self) -> &[(f32, f32)] {
        &self.places
    }
}

/// What was there from one compaction to the next: how much of each kind, by how far into its reply.
pub type Run = Vec<(f64, Kinds)>;

/// What was there along each reply, which goes on from where the one before it ended.
pub fn runs(history: &History) -> Vec<Vec<Run>> {
    let mut last: Option<Kinds> = None;
    let each = history.replies.iter().map(|reply| {
        let mut runs: Vec<Run> = Vec::new();
        let first = reply.points.first().map(|(.., kinds)| *kinds);
        let mut now: Run = Vec::from_iter(last.or(first).map(|kinds| (0., kinds)));
        let mut ends = |now: &mut Run, at: f64| {
            if let Some((_, kinds)) = now.last().copied() {
                now.push((at, kinds));
                runs.push(std::mem::take(now));
            }
        };
        let mut cuts = reply.cuts.iter().peekable();
        for (share, _, kinds) in &reply.points {
            while let Some(cut) = cuts.next_if(|cut| cut.at < *share) {
                ends(&mut now, cut.at);
                now.push((cut.at, *kinds));
            }
            now.push((*share, *kinds));
        }
        // One after its last request leaves nothing that is known until the next.
        for cut in cuts {
            ends(&mut now, cut.at);
        }
        let left = now.last().map(|(_, kinds)| *kinds);
        last = left.or(last.filter(|_| reply.cuts.is_empty()));
        ends(&mut now, 1.);
        runs
    });
    each.collect()
}

/// What was there at `share` of the reply at `reply`: at the point of it nearest to that.
fn nearest(runs: &[Vec<Run>], reply: usize, share: f64) -> Option<(f64, Kinds)> {
    let own = runs.get(reply)?;
    let run = own.iter().rev().find(|run| run[0].0 <= share);
    let points = run.or(own.first())?.iter();
    points
        .min_by(|a, b| (a.0 - share).abs().total_cmp(&(b.0 - share).abs()))
        .copied()
}

/// How full it was at a moment, which is what stands there and never what is to come.
fn upto(runs: &[Vec<Run>], reply: usize, share: f64) -> u64 {
    let Some(own) = runs.get(reply) else { return 0 };
    let run = own.iter().rev().find(|run| run[0].0 <= share);
    let points = run.or(own.first()).into_iter().flatten();
    let point = points.take_while(|(at, _)| *at <= share + 1e-9).last();
    let first = own.first().and_then(|run| run.first());
    point.or(first).map_or(0, |(_, kinds)| whole(kinds))
}

// ── What is told on it ──────────────────────────────────────────────────

/// The colors of the kinds as the sheets have them.
pub fn inks(window: &mut Window, cx: &mut App) -> [Hsla; KINDS] {
    const SIGNS: [&str; KINDS] = [
        "i.ct-ink.c-agent",
        "i.ct-ink.c-instructions",
        "i.ct-ink.c-skills",
        "i.ct-ink.c-memory",
        "i.ct-ink.c-files",
        "i.ct-ink.c-commands",
        "i.ct-ink.c-talk",
    ];
    SIGNS.map(|sign| stands_as(&[sign], window, cx).letters.color)
}

/// When something was looked up, and until when it stayed: a pin on the picture, and a line at its foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub kind: usize,
    pub reply: usize,
    /// What the reply did with it. None for what its model had anyway.
    pub how: Option<How>,
    pub from: f32,
    pub to: f32,
    /// How full it was then.
    pub full: u64,
}

pub struct Graph<'a> {
    pub history: &'a Rc<History>,
    /// The kinds are known, and not only how full it was.
    pub told: bool,
    pub lit: usize,
    /// The kind that is looked into.
    pub into: Option<usize>,
    /// How many tokens its height is.
    pub room: f64,
    pub wide: f32,
    /// Where it compacts by itself, and whether its reader can move that.
    pub limit: Option<(f64, bool)>,
    /// How full it is and what a compaction would leave, while that is looked at.
    pub next: Option<(f64, f64)>,
    pub pins: &'a dyn Fn(&Axis) -> Vec<Pin>,
}

impl Graph<'_> {
    /// How wide the replies are together: what comes next has its own room.
    pub fn axis(&self) -> Axis {
        let spare = if self.next.is_some() { NEXT } else { 0. };
        Axis::new(&self.history.replies, self.wide - spare)
    }

    pub fn draw(
        self,
        picks: impl Fn(usize, &mut App) + Clone + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let axis = Rc::new(self.axis());
        let over = window.use_keyed_state("context/graph/over", cx, |_, _| None::<Point<Pixels>>);
        let at = over.read(cx).filter(|_| self.next.is_none());
        let runs = at.map(|_| runs(self.history));
        let told = at
            .zip(runs.as_ref())
            .and_then(|(at, runs)| self.tells((at.x.as_f32(), at.y.as_f32()), &axis, runs));
        let line = told.as_ref().and_then(|told| told.line);
        let lies: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let (moves, leaves, own) = (over.clone(), over, lies.clone());
        let press = picks.clone();
        let placed = axis.clone();
        let beneath = plot::Plot {
            history: self.history.clone(),
            axis: axis.clone(),
            lit: self.lit,
            into: self.into,
            room: self.room,
            wide: self.wide,
            limit: self.limit,
            next: self.next,
        };
        let painted = self.painted(&axis, line, window, cx);
        let plot = el("div.ct-plot")
            .key("context/plot")
            .style(format!("height:{HIGH}px"))
            .role("img")
            .says("The context of this chat over time")
            .lies(move |bounds, _, _| own.set(bounds))
            .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                let to = Some(event.position - lies.get().origin);
                moves.update(cx, |over, cx| {
                    if *over != to {
                        *over = to;
                        cx.notify();
                    }
                });
            })
            .on_hover(move |on, _, cx| {
                if !on {
                    leaves.update(cx, |over, cx| {
                        *over = None;
                        cx.notify();
                    });
                }
            })
            .tab(false)
            .press(move |press_at, _, cx| {
                let wide = placed.places.last().map_or(0., |(from, wide)| from + wide);
                let along = press_at.along().unwrap_or(1.);
                if let Some((reply, _)) = placed.at(along * wide) {
                    press(reply, cx);
                }
            })
            .child(beneath.part())
            .put(painted);
        let next = self.next.map(|(_, left)| {
            let top = HIGH - (left / self.room.max(1.)) as f32 * HIGH - 20.;
            el("small.ct-then")
                .style(format!("top:{top}px;min-width:{NEXT}px"))
                .child(tokens(left))
        });
        let plot = plot.children(next).children(told.map(Tells::draw));
        let ruler = stands_as(&["div.ct-ruler", "button"], window, cx);
        // As wide as the number of the last of them is, by the letters of the ruler.
        let need = axis.places.len().to_string().len() as f32 * ruler.letters.size * 0.53 + 2.;
        el("div.ct-time")
            .child(plot)
            .child(self.ruler(&axis, need, picks))
    }

    /// Paints when what the pointer is on elsewhere was looked up, and a `line` where it is on the picture.
    fn painted(
        &self,
        axis: &Rc<Axis>,
        line: Option<f32>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl gpui_kit::IntoElement + use<> {
        let look = cx.look();
        let (secondary, text) = (look.text_secondary, look.text);
        let pins = (self.pins)(axis);
        let inks = inks(window, cx);
        let room = self.room;
        let paints = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
            let high = bounds.size.height.as_f32();
            let y = |tokens: f64| high - (tokens / room.max(1.)) as f32 * high;
            let part = |left: f32, top: f32, wide: f32, tall: f32| {
                let corner = bounds.origin + point(px(left), px(top));
                Bounds::new(corner, size(px(wide.max(0.)), px(tall.max(0.))))
            };
            for pin in &pins {
                let color = inks[pin.kind];
                let long = (pin.to - pin.from - 1.).max(1.);
                window.paint_quad(fill(part(pin.from, high - 4., long, 4.), color));
                if pin.how.is_none() {
                    continue;
                }
                let top = (y(pin.full as f64) - 4.).clamp(8., high - 26.);
                let stem = part(pin.from - 0.6, top, 1.2, high - 2. - top);
                window.paint_quad(fill(stem, text.opacity(0.85)));
                let wide = bounds.size.width.as_f32();
                let x = pin.from.clamp(5.5, (wide - 5.5).max(5.5));
                let head = part(x - 5.3, top - 5.3, 10.6, 10.6);
                let head = fill(head, color).corner_radii(px(5.3));
                window.paint_quad(head.border_widths(px(1.6)).border_color(text));
            }
            if let Some(line) = line {
                window.paint_quad(fill(part(line - 0.5, 0., 1., high), secondary));
            }
        };
        canvas(|_, _, _| {}, paints).absolute().inset_0()
    }

    /// What stands where the pointer is.
    fn tells(&self, (x, y): (f32, f32), axis: &Axis, runs: &[Vec<Run>]) -> Option<Tells> {
        let (reply, share) = axis.at(x)?;
        let cuts = self.history.replies.iter().enumerate();
        let cuts = cuts.flat_map(|(at, own)| own.cuts.iter().map(move |cut| (at, cut)));
        let near = cuts.map(|(at, cut)| ((axis.x(at, cut.at) - x).abs(), cut));
        let near = near.min_by(|a, b| a.0.total_cmp(&b.0));
        let place = (x, y, self.wide);
        if let Some((_, cut)) = near.filter(|(far, _)| *far < NEAR) {
            let from = (cut.from > 0).then(|| tokens(cut.from as f64));
            return Some(Tells {
                head: match (from, cut.to) {
                    (Some(from), Some(to)) => format!("{from} became {}", tokens(to as f64)),
                    (from, _) => from.unwrap_or("–".into()),
                },
                name: "Compacted".into(),
                rows: Vec::new(),
                line: None,
                place,
            });
        }
        let (at, kinds) = nearest(runs, reply, share)?;
        let mut rows: Vec<(usize, u64)> = kinds.into_iter().enumerate().collect();
        rows.retain(|(_, size)| self.told && *size > SMALL);
        rows.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
        rows.truncate(4);
        Some(Tells {
            head: tokens(whole(&kinds) as f64),
            name: format!("Reply {}", reply + 1),
            rows,
            line: Some(axis.x(reply, at)),
            place,
        })
    }

    /// The replies by their numbers, as many of them as have room.
    fn ruler(
        &self,
        axis: &Axis,
        need: f32,
        picks: impl Fn(usize, &mut App) + Clone + 'static,
    ) -> El {
        let numbers = numbered(axis, self.lit, self.wide, need).into_iter();
        let own = numbers.map(|(reply, left, long)| {
            let picks = picks.clone();
            let full = self.history.at_end_of(reply).map(whole);
            let full = full.map(|size| format!(", {}", tokens(size as f64)));
            let cuts = compactions(self.history, reply);
            el("button")
                .key(SharedString::from(format!("context/reply/{reply}")))
                .style(format!("left:{left}px;width:{long}px"))
                .says(format!(
                    "Reply {}{}{cuts}",
                    reply + 1,
                    full.unwrap_or_default()
                ))
                .pressed(reply == self.lit)
                .child((reply + 1).to_string())
                .press(move |_, _, cx| picks(reply, cx))
        });
        el("div.ct-ruler").children(own.collect::<Vec<_>>())
    }
}

/// What the compactions of a reply came to, for whoever is told of the picture rather than sees it.
pub fn compactions(history: &History, reply: usize) -> String {
    let cuts = history.replies.get(reply).map(|own| &own.cuts);
    let each = cuts.into_iter().flatten().map(|cut| {
        let from = tokens(cut.from as f64);
        match cut.to {
            _ if cut.from == 0 => ", compacted".into(),
            Some(to) => format!(", compacted from {from} to {}", tokens(to as f64)),
            None => format!(", compacted at {from}"),
        }
    });
    each.collect()
}

/// The replies whose numbers have room below a picture so `wide`, the one at `lit` among them, each with where its button
/// begins and how long that is: as its reply, or as long as a number needs.
fn numbered(axis: &Axis, lit: usize, wide: f32, need: f32) -> Vec<(usize, f32, f32)> {
    let count = axis.places.len();
    let middle = |reply: usize| {
        let (from, long) = axis.places[reply];
        (from + long / 2.).clamp(need / 2., (wide - need / 2.).max(need / 2.))
    };
    let kept = (lit < count).then(|| middle(lit));
    // Where the last number ends, and the last button.
    let (mut free, mut ends) = (0., 0.);
    let mut all = Vec::new();
    for (reply, (_, long)) in axis.places.iter().enumerate() {
        let at = middle(reply);
        let meets = kept.is_some_and(|kept| (kept - at).abs() < need) || at - need / 2. < free;
        if reply != lit && meets {
            continue;
        }
        free = at + need / 2.;
        let half = (long / 2.).min(at - ends).max(need / 2.);
        ends = at + half;
        all.push((reply, at - half, 2. * half));
    }
    all
}

/// How full it was at the moments of `marks`, each a reply and how far into that, for the pins on it.
pub fn fullness(history: &History, marks: &[(usize, f64)]) -> Vec<u64> {
    let runs = runs(history);
    let each = marks
        .iter()
        .map(|(reply, share)| upto(&runs, *reply, *share));
    each.collect()
}

/// What is told beside the pointer.
struct Tells {
    head: String,
    name: String,
    rows: Vec<(usize, u64)>,
    /// Where a line stands for that moment.
    line: Option<f32>,
    /// Where the pointer is, and how wide all of it.
    place: (f32, f32, f32),
}

impl Tells {
    fn draw(self) -> El {
        let (x, y, wide) = self.place;
        let tall = 34. + 18. * self.rows.len() as f32;
        let top = (y + 16.).min(HIGH - tall).max(2.);
        let side = match x > wide / 2. {
            true => format!("right:{}px", wide - x + 12.),
            false => format!("left:{}px", x + 12.),
        };
        let rows = self.rows.into_iter().map(|(kind, size)| {
            let (class, name, _) = NAMES[kind];
            el("span")
                .child(el("i").class(&format!("c-{class}")))
                .child(el("b").child(tokens(size as f64)))
                .child(name)
        });
        el("div.ct-tip")
            .key("context/graph/said")
            .style(format!("top:{top}px;{side}"))
            .child(el("span").child(el("b").child(self.head)).child(self.name))
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn history(replies: serde_json::Value) -> History {
        serde_json::from_value(json!({ "replies": replies })).unwrap()
    }

    fn talk(tokens: u64) -> serde_json::Value {
        json!([0, 0, 0, 0, 0, 0, tokens])
    }

    #[test]
    fn a_reply_is_as_wide_as_it_asked_often_and_never_too_narrow_to_press() {
        let of = |requests: &[usize]| {
            let own = requests.iter().map(|count| Along {
                requests: *count,
                ..Along::default()
            });
            own.collect::<Vec<_>>()
        };
        let axis = Axis::new(&of(&[100, 1, 0]), 145.);
        let wide: Vec<f32> = axis.places.iter().map(|(_, wide)| wide.round()).collect();
        assert_eq!(wide, [106., 24., 15.]);
        assert_eq!(axis.x(1, 0.), axis.places[0].1);
        let (reply, share) = axis.at(axis.x(1, 0.5)).unwrap();
        assert!(reply == 1 && (share - 0.5).abs() < 1e-3, "{reply} {share}");
        // Beyond its ends it is still one of them.
        assert_eq!(axis.at(-4.).map(|(at, _)| at), Some(0));
        assert_eq!(axis.at(900.), Some((2, 1.)));
        // More of them than there is room for share it.
        let axis = Axis::new(&of(&[1; 400]), 100.);
        assert!((axis.x(399, 1.) - 100.).abs() < 0.1);
        assert_eq!(Axis::new(&[], 100.).at(3.), None);
        let same = Axis::new(&of(&[0, 0]), 100.);
        assert_eq!(same.places, [(0., 50.), (50., 50.)]);
    }

    #[test]
    fn what_was_there_goes_on_from_reply_to_reply_until_it_was_compacted() {
        let own = history(json!([
            { "requests": 1, "points": [[0.5, 0, talk(10)]], "cuts": [] },
            { "requests": 0, "points": [], "cuts": [] },
            { "requests": 2, "points": [[0.25, 0, talk(30)], [0.75, 9, talk(5)]],
                "cuts": [{ "at": 0.5, "from": 40, "to": 5 }] },
            { "requests": 1, "points": [[0.5, 0, talk(8)]],
                "cuts": [{ "at": 1, "from": 9, "to": null }] },
            { "requests": 1, "points": [[0.5, 0, talk(3)]], "cuts": [] },
        ]));
        let told = runs(&own).into_iter().map(|runs| {
            let runs = runs.into_iter().map(|run| {
                let run = run.into_iter().map(|(at, kinds)| (at, whole(&kinds)));
                run.collect::<Vec<_>>()
            });
            runs.collect::<Vec<_>>()
        });
        assert_eq!(
            told.collect::<Vec<_>>(),
            [
                vec![vec![(0., 10), (0.5, 10), (1., 10)]],
                vec![vec![(0., 10), (1., 10)]],
                vec![
                    vec![(0., 10), (0.25, 30), (0.5, 30)],
                    vec![(0.5, 5), (0.75, 5), (1., 5)],
                ],
                vec![vec![(0., 5), (0.5, 8), (1., 8)]],
                // What the last compaction left nobody told until the next request.
                vec![vec![(0., 3), (0.5, 3), (1., 3)]],
            ]
        );
        let runs = runs(&own);
        assert_eq!(nearest(&runs, 2, 0.6).map(|own| own.0), Some(0.5));
        assert_eq!((upto(&runs, 2, 0.3), upto(&runs, 2, 0.6)), (30, 5));
        assert_eq!(upto(&runs, 9, 0.5), 0);
    }

    /// A number stands below its reply wherever it has room for itself, though the button before it is wider.
    #[test]
    fn replies_are_numbered_as_far_as_their_numbers_have_room() {
        let axis = |wide: &[f32]| {
            let mut from = 0.;
            let places = wide.iter().map(|wide| {
                let place = (from, *wide);
                from += wide;
                place
            });
            Axis {
                places: places.collect(),
            }
        };
        let told = |wide: &[f32], lit: usize| {
            let all: f32 = wide.iter().sum();
            let own = numbered(&axis(wide), lit, all, 13.6).into_iter();
            own.map(|(reply, ..)| reply).collect::<Vec<_>>()
        };
        assert_eq!(told(&[40., 60.], 1), [0, 1]);
        assert_eq!(told(&[40., 60., 30.], 0), [0, 1, 2]);
        // Its reply is narrower than a number, and beside it both of the others still have room for theirs.
        assert_eq!(told(&[30., 4., 30.], 0), [0, 1, 2]);
        // Of many that are narrower than their numbers some have none, and the lit one always has.
        let many = told(&[5.; 40], 21);
        assert!(
            many.contains(&21) && many.len() > 8 && many.len() < 16,
            "{many:?}"
        );
        let own = numbered(&axis(&[5.; 40]), 21, 200., 13.6);
        assert!(
            own.windows(2)
                .all(|pair| pair[0].1 + pair[0].2 <= pair[1].1 + 0.01)
        );
        let (_, left, long) = own.last().copied().unwrap();
        assert!(left + long <= 200.01);
        // Larger letters need more room.
        assert_eq!(numbered(&axis(&[20.; 6]), 0, 120., 25.).len(), 3);
        assert_eq!(numbered(&Axis::default(), 0, 100., 13.6), []);
    }
}
