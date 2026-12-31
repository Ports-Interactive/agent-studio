//! What the chat used as pages, by what each is for (2A of the ways drawn on 2026-12-28): one shows how its text
//! begins, whether the lit reply looked it up, wrote it or had it, and along the chat's replies which of them
//! did.
use super::{
    super::{Of, memory::File},
    used::{Files, Groups, Place, Used, icon_of, note},
};
use crate::{
    kit::{El, el, icon, stands_as, tokens},
    work::known::{How, Kind},
};
use gpui_kit::{
    App, Bounds, Hsla, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    canvas, fill, point, px, size,
};
use std::collections::HashSet;

/// How many of a place show until all are asked for, beside those of the lit reply.
const FEW: usize = 6;
/// How many stand in a line where the panel is as wide as it begins: the rows end with a whole one.
const ACROSS: usize = 3;
/// How wide the mark of a reply is at most with what parts it from the next, from how narrow on nobody tells two of
/// them apart, and how wide one that did something is all the same.
const TICKS: [f32; 3] = [11., 4., 2.4];

/// What a press and the pointer do with one of what the chat used.
pub trait Does: Clone + 'static {
    /// Opens it.
    fn opens(&self, thing: &SharedString, cx: &mut App);
    /// The pointer is on it, or on none any more.
    fn points(&self, thing: Option<SharedString>, cx: &mut App);
    /// Shows all of a place, or of the others of the chat.
    fn shows_all(&self, of: SharedString, cx: &mut App);
}

/// Something with where it lies.
struct Placed<'a> {
    used: Used<'a>,
    place: Place,
}

/// The places in their order: the chat's project, others, and what is for all of them.
fn places(all: &[Placed]) -> Vec<Place> {
    let mut own: Vec<Place> = Vec::new();
    for placed in all {
        if !own.contains(&placed.place) {
            own.push(placed.place.clone());
        }
    }
    let order = |place: &Place| match place {
        Place::Project(of, _) if of.is_empty() => 0,
        Place::Project(..) => 1,
        Place::Every => 2,
        Place::Plugin(_) => 3,
        Place::Agent(_) => 4,
    };
    own.sort_by_key(order);
    own
}

/// The replies of the chat as marks one after another, those in full color that did something with it. Where there are
/// many of them all others are one strip: every page has them, and a frame would have thousands to draw.
fn ticks(did: HashSet<usize>, count: usize, lit: usize, color: Hsla, rest: [Hsla; 2]) -> El {
    let [plain, ring] = rest;
    let paints = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let wide = bounds.size.width.as_f32();
        let [most, least, seen] = TICKS;
        let every = (wide / count.max(1) as f32).min(most);
        let gap = (every * 0.32).min(2.);
        let is_strip = every < least;
        let mark = |from: f32, long: f32, color: Hsla| {
            let from = bounds.origin + point(px(from), px(0.));
            fill(Bounds::new(from, size(px(long), px(4.))), color).corner_radii(px(2.))
        };
        if is_strip {
            window.paint_quad(mark(0., every * count as f32, plain));
        }
        for reply in 0..count {
            let (is_lit, did) = (reply == lit, did.contains(&reply));
            if is_strip && !did && !is_lit {
                continue;
            }
            let color = match did {
                true if is_lit => color,
                true => color.opacity(0.72),
                false => plain,
            };
            let long = (every - gap).max(if is_strip { seen } else { 0.6 });
            let own = mark(reply as f32 * every, long, color);
            if is_lit {
                let around = own.bounds.dilate(px(1.));
                window.paint_quad(fill(around, ring).corner_radii(px(3.)));
            }
            window.paint_quad(own);
        }
    };
    el("span.ct-ticks").put(canvas(|_, _, _| {}, paints).size_full())
}

/// What is told of one as the pointer rests on it, with what kept its file from being read.
pub fn hint(own: &Used, name: &str, file: Option<&File>) -> String {
    let size = file.and_then(|file| file.tokens).or(own.thing.tokens);
    let size = size.map(|size| format!("{} tokens", tokens(size as f64)));
    let error = file
        .and_then(|file| file.error.as_ref())
        .map(|own| own.to_string());
    let lines = [
        Some(name.to_owned()),
        size,
        Some(note(own).to_owned()),
        error,
    ];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// What the pages are drawn from.
pub struct Pages<'a> {
    pub of: &'a Of,
    pub groups: &'a Groups<'a>,
    pub files: &'a Files,
    pub count: usize,
    pub lit: usize,
    /// The places all of which shows.
    pub all: &'a HashSet<SharedString>,
}

/// What a place is told from the others by, in what is kept of them.
fn key_of(place: &Place) -> SharedString {
    match place {
        Place::Project(of, name) => format!("project {of} {name}").into(),
        place => place.name(),
    }
}

/// The pages under each place, the first of which ends with `last`.
pub fn draw(own: Pages, does: &impl Does, last: El, window: &mut Window, cx: &mut App) -> Vec<El> {
    let groups = own.groups;
    let all = groups.mine.iter().chain(&groups.rest).chain(&groups.given);
    let all: Vec<Placed> = all
        .map(|used| Placed {
            used: *used,
            place: own.files.place(own.of, used.thing, cx),
        })
        .collect();
    let plain = stands_as(&["i.ct-ink.ct-tick"], window, cx).letters.color;
    let ring = stands_as(&["i.ct-ink.ct-tick.now"], window, cx)
        .letters
        .color;
    let inks = super::graph::inks(window, cx);
    let mut last = Some(last);
    let mut out: Vec<El> = Vec::new();
    for place in places(&all) {
        let here: Vec<&Placed> = all.iter().filter(|own| own.place == place).collect();
        let key = key_of(&place);
        let mine = here.iter().filter(|own| own.used.how.is_some()).count();
        let few = FEW.max(mine + ACROSS);
        let few = few - few % ACROSS;
        let shown = match own.all.contains(&key) || here.len() <= few + 1 {
            true => here.len(),
            false => few,
        };
        let pages = here[..shown].iter().map(|placed| {
            let used = &placed.used;
            let thing = used.thing;
            let file = own.files.file(own.of, thing, cx);
            let kind = super::used::kind_of(thing);
            let (class, ..) = super::history::NAMES[kind];
            let (name, id) = (thing.name.clone(), thing.key.clone());
            let text = file.map(|file| file.begins()).unwrap_or_default();
            let glyph = match used.how {
                Some(How::Wrote) => "pencil",
                _ => icon_of(thing),
            };
            let did: HashSet<usize> = thing.marks.iter().map(|mark| mark.reply).collect();
            let (opens, on, off) = (does.clone(), does.clone(), id.clone());
            el("button.ct-page")
                .class(&format!("c-{class}"))
                .class_if(used.how.is_some(), "ct-lit")
                .class_if(used.how.is_none() && !used.has, "gone")
                .key(SharedString::from(format!("context/page/{id}")))
                .title(hint(used, &name, file))
                .says(format!("{name}, {}", note(used)))
                .aria_value(text.clone())
                .child(
                    el("span.ct-sheet")
                        .child(el("span.ct-tiny").child(text))
                        .child(
                            el("i.ct-fade")
                                .may_cover("It fades out a page that goes on below its sheet"),
                        )
                        .child(el("i.ct-badge").child(icon(glyph, 12.))),
                )
                .child(el("b").child(name))
                .child(ticks(did, own.count, own.lit, inks[kind], [plain, ring]))
                .on_hover(move |over, _, cx| on.points(over.then(|| off.clone()), cx))
                .press(move |_, _, cx| opens.opens(&id, cx))
        });
        let pages: Vec<El> = pages.collect();
        let count = memories(&here, &own, cx).map(|(used, all, path)| {
            el("small")
                .title(path)
                .child(format!("{used} of its {all} memories"))
        });
        let rest = here.len() - shown;
        let more = (rest > 0).then(|| {
            let (does, of) = (does.clone(), key.clone());
            el("button.quiet.ct-more")
                .key(SharedString::from(format!("context/more/{key}")))
                .child(format!("Show {rest} more"))
                .press(move |_, _, cx| does.shows_all(of.clone(), cx))
        });
        let last = last.take().map(|last| [el("span.gap"), last]);
        out.push(
            el("section.ct-place")
                .key(SharedString::from(format!("context/place/{key}")))
                .child(
                    el("h4")
                        .child(icon(place.icon(), 15.))
                        .child(el("span").child(place.name()))
                        .children(count)
                        .children(last.into_iter().flatten()),
                )
                .child(el("div.ct-pages").children(pages))
                .children(more),
        );
    }
    out
}

/// How many of the memories of a folder the chat used, how many it has and where that lies.
fn memories(here: &[&Placed], own: &Pages, cx: &App) -> Option<(usize, usize, SharedString)> {
    let memories = here
        .iter()
        .filter(|own| own.used.thing.kind == Kind::Memory);
    let used = memories.clone().filter(|own| own.used.thing.is_used());
    let mut all: Option<(usize, SharedString)> = None;
    let mut there = 0;
    for placed in used {
        let file = own.files.file(own.of, placed.used.thing, cx);
        let Some(file) = file.filter(|file| file.error.is_none()) else {
            continue;
        };
        there += 1;
        let folder = file.lies.as_ref().and_then(|path| {
            let at = path.rfind(['/', '\\'])?;
            Some(path[..at].to_owned())
        });
        // One may keep several folders of memories, as each of its sub-agents does: the largest is told of.
        let own = file
            .among
            .map(|count| (count, folder.unwrap_or_default().into()));
        if own.as_ref().map(|own| own.0) > all.as_ref().map(|all| all.0) {
            all = own;
        }
    }
    let (count, path) = all?;
    (there > 0).then_some((there.min(count), count, path))
}
