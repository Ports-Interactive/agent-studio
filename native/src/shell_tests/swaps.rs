//! From one place of the window to the next: the first frame that shows a place is what it comes to,
//! wherever that is known by then (docs/standards/performance.md). Each frame drawn is noted,
//! and nothing that has a name, nor any letter or mark, may lie elsewhere, come or go in those after the
//! first. Nor may anything with a name in those before it, in which the place before stands with what is
//! beside it. What may all the same says so where it is drawn (`rules/`): `may_move`, or `may_come_later`.
use super::{go, open, workspace};
use crate::{
    model::{HasModel, Place},
    rules::seen::{Excepts, OPENS},
    testing::{place, settle},
    ui::SCROLLS,
    usage::many_files,
    web::tests::Browsing,
};
use gpui_kit::{
    Bounds, Global, Modifiers, Pixels, TestAppContext, VisualTestContext, Window, point, px,
};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    time::Duration,
};

/// How often the window may be drawn for one frame: once more for what its layout told, and once for
/// what that did.
const PASSES: usize = 2;

/// The window as it was drawn once.
struct Drawn {
    /// How often it was drawn for the same frame of the display by then: only the last of these shows.
    pass: usize,
    /// Where each part with a name lies.
    parts: BTreeMap<String, Bounds<Pixels>>,
    /// The words, letters and marks beside the sidebar, and where they lie, whatever their color.
    marks: BTreeMap<String, usize>,
    /// Where something may move or come later.
    excepts: Vec<Excepts>,
}

impl Drawn {
    fn of(window: &Window, pass: usize) -> Self {
        let (mut parts, mut excepts) = (BTreeMap::new(), Vec::new());
        // Which boxes scroll is noted for the owner's rules alone.
        let named = window
            .debug_bounds()
            .iter()
            .filter(|(name, _)| !name.starts_with(SCROLLS));
        for (name, place) in named {
            match Excepts::read(name, place) {
                Some(own) => excepts.push(own),
                None => {
                    parts.insert(name.clone(), *place);
                }
            }
        }
        let may = |place: &Bounds<Pixels>| excepts.iter().any(|own| own.is_of(&OPENS, place));
        let scale = window.scale_factor();
        let shown = parts.iter().find(|(name, _)| name.starts_with("shown "));
        let left = shown.map_or(0., |(_, place)| place.left().as_f32()) * window.scale_factor();
        let scene = window.rendered_scene();
        let letters = scene.subpixel_sprites.iter();
        let letters = letters.map(|it| (it.bounds, &it.tile, it.content_mask));
        let signs = scene.monochrome_sprites.iter();
        let signs = signs.map(|it| (it.bounds, &it.tile, it.content_mask));
        let mut marks = BTreeMap::new();
        for (bounds, tile, mask) in letters.chain(signs) {
            let place = bounds.map(|side| px(side.as_f32() / scale));
            if bounds.origin.x.as_f32() >= left && !may(&place) {
                let mark = format!("{:?} at {:?} in {:?}", tile.tile_id, bounds, mask.bounds);
                *marks.entry(mark).or_default() += 1;
            }
        }
        // The tests' own text system draws no letter.
        for (text, bounds) in window.drawn_texts() {
            if bounds.origin.x.as_f32() * scale >= left && !may(&bounds) {
                *marks.entry(format!("{text:?} at {bounds:?}")).or_default() += 1;
            }
        }
        Self {
            pass,
            parts,
            marks,
            excepts,
        }
    }

    /// The place that shows.
    fn place(&self) -> Option<&str> {
        let mut names = self.parts.keys();
        names.find_map(|name| name.strip_prefix("shown "))
    }

    /// Where the parts of that place lie, and those of what is beside it: all but the sidebar and the tabs,
    /// which go by the next place already.
    fn seen(&self) -> BTreeMap<&str, &Bounds<Pixels>> {
        let parts = self.parts.iter().map(|(name, place)| (&**name, place));
        let shown = parts.clone().find(|(name, _)| name.starts_with("shown "));
        let Some(corner) = shown.map(|(_, place)| place.origin) else {
            return BTreeMap::new();
        };
        let within = |place: &Bounds<Pixels>| {
            place.left() >= corner.x - px(1.) && place.top() >= corner.y - px(1.)
        };
        parts
            .filter(|(_, place)| within(place) && !self.may_move(place))
            .collect()
    }

    fn may_move(&self, place: &Bounds<Pixels>) -> bool {
        self.excepts.iter().any(|own| own.is_of(&OPENS, place))
    }
}

type Film = Rc<RefCell<Vec<Drawn>>>;

/// Everything the window draws from now on.
fn film(cx: &mut VisualTestContext) -> Film {
    let film = Film::default();
    let drawn = film.clone();
    cx.update(|window, _| {
        window.observe_passes(move |window, pass| {
            drawn.borrow_mut().push(Drawn::of(window, pass));
        });
    });
    film
}

/// Lets the window draw what asks for it, for a frame of its own time.
pub(super) fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(4));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    cx.update(|window, cx| {
        let Some(pages) = cx.try_global::<Pages>() else {
            return;
        };
        let blank = pages.browsing.blank(window);
        cx.global_mut::<Pages>().blank.extend(blank);
    });
}

/// The web pages of the window, and those of which it showed an empty box between two of its frames.
struct Pages {
    browsing: Browsing,
    blank: BTreeSet<String>,
}

impl Global for Pages {}

/// As many as show a quarter of a second.
pub(super) fn frames(cx: &mut VisualTestContext) {
    for _ in 0..60 {
        frame(cx);
    }
}

fn told(place: Option<&Bounds<Pixels>>) -> String {
    let Some(Bounds { origin, size }) = place else {
        return "nowhere".into();
    };
    let [x, y, width, height] =
        [origin.x, origin.y, size.width, size.height].map(|side| side.as_f32());
    format!("{width:.1} x {height:.1} at {x:.1}, {y:.1}")
}

/// What of `film` was not there at once: its parts by their names, and its letters and marks. And what of the
/// place that showed `before` did not stay until the next one came.
fn faults(film: &Film, before: Option<&Drawn>) -> Vec<String> {
    let film = film.borrow();
    let mut shown = film
        .iter()
        .enumerate()
        .filter(|(at, _)| film.get(at + 1).is_none_or(|next| next.pass == 1))
        .map(|(_, drawn)| drawn)
        .peekable();
    let Some(last) = film.last() else {
        return Vec::new();
    };
    let mut faults = Vec::new();
    let mut moved = BTreeSet::new();
    let most = film.iter().map(|drawn| drawn.pass).max().unwrap_or(0);
    if most > PASSES {
        faults.push(format!("a frame was drawn {most} times before it showed"));
    }
    // What was there before stands until the place that is gone to can be seen.
    while let Some(stands) = shown.next_if(|drawn| drawn.place() != last.place()) {
        let Some(before) = before.filter(|before| before.place() == stands.place()) else {
            continue;
        };
        let (was, is) = (before.seen(), stands.seen());
        for name in was.keys().chain(is.keys()) {
            let (was, is) = (was.get(name).copied(), is.get(name).copied());
            if was != is && moved.insert(format!("{name} that stands")) {
                faults.push(format!(
                    "{name} stands: {} while the next place is read, {} before",
                    told(is),
                    told(was)
                ));
            }
        }
    }
    let Some(first) = shown.next() else {
        return faults;
    };
    for (at, after) in shown.enumerate() {
        let names: BTreeSet<&String> = first.parts.keys().chain(after.parts.keys()).collect();
        for name in names {
            let (was, is) = (first.parts.get(name), after.parts.get(name));
            let may = |frame: &Drawn, place: Option<&Bounds<Pixels>>| {
                place.is_some_and(|place| frame.may_move(place))
            };
            let may = may(first, was) || may(after, is);
            if was != is && !may && moved.insert(name.clone()) {
                let at = at + 2;
                faults.push(format!(
                    "{name}: {} by frame {at}, {} at first",
                    told(is),
                    told(was)
                ));
            }
        }
    }
    let beyond = |a: &Drawn, b: &Drawn| -> usize {
        let left = |(mark, count): (&String, &usize)| {
            count.saturating_sub(b.marks.get(mark).copied().unwrap_or(0))
        };
        a.marks.iter().map(left).sum()
    };
    let (lost, new) = (beyond(first, last), beyond(last, first));
    if lost + new > 0 {
        let names = |a: &Drawn, b: &Drawn| -> Vec<String> {
            let only = a.marks.keys().filter(|mark| !b.marks.contains_key(*mark));
            only.take(4).cloned().collect()
        };
        faults.push(format!(
            "{lost} letters and marks went, and {new} came: {:?} for {:?}",
            names(last, first),
            names(first, last)
        ));
    }
    faults
}

/// The window, and what was wrong as it went somewhere.
pub(super) struct Tour<'a> {
    film: Film,
    pub browsing: Browsing,
    pub cx: &'a mut VisualTestContext,
    pub faults: Vec<String>,
}

impl<'a> Tour<'a> {
    pub fn new(cx: &'a mut VisualTestContext) -> Self {
        let browsing = cx.update(|_, cx| Browsing::stand_in(cx));
        let pages = Pages {
            browsing: browsing.clone(),
            blank: BTreeSet::new(),
        };
        cx.update(|_, cx| cx.set_global(pages));
        Self {
            film: film(cx),
            browsing,
            cx,
            faults: Vec::new(),
        }
    }

    /// Does something, and holds what the window shows of it to its first frame.
    pub fn does(&mut self, what: &str, act: impl FnOnce(&mut VisualTestContext)) {
        let before = self.film.borrow_mut().drain(..).next_back();
        act(self.cx);
        frames(self.cx);
        let mut faults = faults(&self.film, before.as_ref());
        let blank = self
            .cx
            .update(|_, cx| std::mem::take(&mut cx.global_mut::<Pages>().blank));
        faults.extend(blank.into_iter().map(|page| format!("{page} went blank")));
        if !faults.is_empty() {
            let count = faults.len();
            let some: Vec<String> = faults.into_iter().take(8).collect();
            let told = format!("{what}, {count} in all:\n    {}", some.join("\n    "));
            self.faults.push(told);
        }
    }

    pub fn goes(&mut self, place: &Place) {
        let what = format!("{place:?}");
        self.does(&what, |cx| {
            cx.update(|_, cx| go(place.clone(), cx));
        });
    }

    #[track_caller]
    pub fn ends(self) {
        let faults = self.faults;
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }
}

#[gpui_kit::test]
fn a_place_shows_as_it_stays_from_its_first_frame(cx: &mut TestAppContext) {
    let full = workspace("full");
    let chats = full["conversations"].as_array().unwrap().iter();
    let chats = chats
        .take(6)
        .map(|chat| chat["id"].as_str().unwrap().to_owned());
    let chats: Vec<Place> = chats.map(|id| Place::Chat(id.into())).collect();
    let long = Place::Chat("long".into());
    let (_, cx) = open(full, Place::NewChat, cx);
    let pages = [Place::Now, Place::Settings, Place::Usage];
    let mut tour = Tour::new(cx);
    // The first time, its account says which models it has, and how much of its limits is left.
    for place in chats.iter().chain([&long, &Place::Now]) {
        tour.goes(place);
    }
    tour.faults.clear();
    // The others show whole the first time as well.
    for page in &pages[1..] {
        tour.goes(page);
    }
    // From each page to another and to a chat, and from one chat to the next.
    for (at, page) in pages.iter().enumerate() {
        for next in [
            &chats[at],
            page,
            &pages[(at + 1) % 3],
            &Place::NewChat,
            page,
            &long,
        ] {
            tour.goes(next);
        }
    }
    for place in chats
        .iter()
        .chain([&Place::NewChat, &chats[0], &long, &chats[1]])
    {
        tour.goes(place);
    }
    tour.ends();
}

/// One reads and shows what a panel holds as the panel opens.
/// So does what a computer's agents are told, which its page asks for as it is first gone to.
#[gpui_kit::test]
fn what_agents_are_told_shows_as_it_stays(cx: &mut TestAppContext) {
    let full = workspace("full");
    let chat = full["conversations"][0]["id"].as_str().unwrap().to_owned();
    let chat = Place::Chat(chat.into());
    let (staged, cx) = open(full, Place::NewChat, cx);
    staged.answers("manage_context_files", |_| Ok(many_files(300)));
    cx.update(|_, cx| {
        let frame = cx.model().frame.clone();
        frame.update(cx, |frame, _| frame.usage = "context".into());
    });
    let mut tour = Tour::new(cx);
    tour.goes(&chat);
    tour.faults.clear();
    for place in [
        &Place::Usage,
        &chat,
        &Place::Usage,
        &Place::Now,
        &Place::Usage,
    ] {
        tour.goes(place);
    }
    tour.ends();
}

/// The page of a sub-agent takes the place of its chat, and gives it back, as another chat would.
#[gpui_kit::test]
fn a_sub_agent_shows_as_it_stays(cx: &mut TestAppContext) {
    let full = workspace("full");
    let chats = full["conversations"].as_array().unwrap();
    let agent = chats.iter().find_map(|chat| {
        let messages = chat["messages"].as_array()?.iter();
        messages.rev().find_map(|message| {
            let mut blocks = message["blocks"].as_array()?.iter();
            let agent = blocks.find_map(|block| block["tool"]["agents"][0]["id"].as_str())?;
            Some((chat["id"].as_str()?.to_owned(), agent.to_owned()))
        })
    });
    let (chat, agent) = agent.expect("a chat has a sub-agent");
    let chat = gpui_kit::SharedString::from(chat);
    let agent = Place::Agent {
        chat: chat.clone(),
        id: agent.into(),
    };
    let chat = Place::Chat(chat);
    let (_, cx) = open(full, chat.clone(), cx);
    let mut tour = Tour::new(cx);
    tour.goes(&agent);
    tour.goes(&chat);
    tour.faults.clear();
    for place in [&agent, &chat, &Place::Now, &agent, &Place::Settings, &agent] {
        tour.goes(place);
    }
    tour.ends();
}

#[gpui_kit::test]
fn a_workflow_shows_as_it_stays(cx: &mut TestAppContext) {
    let flows = workspace("workflows");
    let ids = |values: &Value, kind: Option<&str>| -> Vec<String> {
        let values = values.as_array().unwrap().iter();
        let values = values.filter(|value| kind.is_none() || value["kind"].as_str() == kind);
        values
            .map(|value| value["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let docs = &flows["answers"]["workflow_store"]["docs"];
    let (made, runs) = (ids(docs, Some("definition")), ids(docs, Some("run")));
    let chat = ids(&flows["conversations"], None).pop().unwrap();
    let (_, cx) = open(flows, Place::Chat(chat.clone().into()), cx);
    let chat = Place::Chat(chat.into());
    let flow = |id: &str| Place::Workflow(id.to_owned().into());
    let places = [&flow(&made[0]), &flow(&runs[0]), &chat, &flow(&made[1])];
    let mut tour = Tour::new(cx);
    for place in places {
        tour.goes(place);
    }
    tour.faults.clear();
    for place in places
        .into_iter()
        .chain([&Place::Settings, &flow(&runs[3]), &Place::NewChat])
    {
        tour.goes(place);
    }
    for list in ["list/flows", "list/chats", "list/flows"] {
        tour.does(list, |cx| {
            // The pointer does not rest there, for what its button is called would show.
            let at = place(list, cx).expect("it has a button").center();
            cx.simulate_click(at, Modifiers::default());
            cx.simulate_mouse_move(point(px(900.), px(400.)), None, Modifiers::default());
        });
    }
    tour.ends();
}

#[gpui_kit::test]
fn a_screen_shows_as_it_stays(cx: &mut TestAppContext) {
    let screens = workspace("screens");
    let of = |id: &Value, part: &str| id[part].as_str().unwrap().to_owned();
    let screen = &screens["answers"]["manage_screen"];
    let screen = Place::Screen {
        environment: of(screen, "environmentId").into(),
        id: of(screen, "id").into(),
    };
    let chat = Place::Chat(of(&screens["conversations"][0], "id").into());
    let (_, cx) = open(screens, chat.clone(), cx);
    settle(cx);
    let mut tour = Tour::new(cx);
    tour.goes(&screen);
    tour.faults.clear();
    for place in [&chat, &screen, &Place::Settings, &screen, &chat] {
        tour.goes(place);
    }
    let place = tour
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, chat);
    tour.ends();
}
