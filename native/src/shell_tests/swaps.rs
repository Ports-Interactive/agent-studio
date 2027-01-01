//! From one place of the window to the next: the first frame that shows a place is what it comes to,
//! wherever that is known by then (docs/standards/performance.md). Each frame drawn is noted,
//! and nothing that has a name, nor any letter or mark, may lie elsewhere, come or go in those after the
//! first. Nor may anything with a name in those before it, in which the place before stands with what is
//! beside it. What may all the same says so where it is drawn (`rules/`): `may_come_later`, and `may_move` for what stands.
use super::{go, open, workspace};
use crate::{
    customize,
    look::arranged::List,
    model::{HasModel, Place},
    rules::seen::{self, What},
    testing::settle,
    usage::many_files,
    web::tests::Browsing,
};
use agent_studio_markup::rules::{Rule, name_parts};
use gpui_kit::{Bounds, Global, Pixels, TestAppContext, VisualTestContext, Window, px};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    time::Duration,
};

/// How often the window may be drawn for one frame: once more for what its layout told, and once for
/// what that did.
const PASSES: usize = 2;

thread_local! {
    /// The part whose letters and marks come one after another on purpose, if any is there.
    static COMES: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// The list of Settings, which slides into the place of the chats.
const SLIDES: &str = "settings/side";

/// The window as it was drawn once, and the part in it whose own comes one after another.
struct Drawn(seen::Drawn, Option<&'static str>);

/// The things of a frame, each by what it is called and where it lies, that are no exception to a rule.
type Shows = BTreeMap<String, Bounds<Pixels>>;

impl Drawn {
    fn of(window: &Window, pass: usize) -> Self {
        Self(seen::Drawn::of(window, pass), COMES.get())
    }

    /// Whether the thing `at` is in what moves into its place, or comes one after another.
    fn comes(&self, at: usize) -> bool {
        let is_one = |key: &str| key == SLIDES || Some(key) == self.1;
        let mut around = self.0.stands(at);
        around.any(|own| matches!(&own.what, What::Part(key) if is_one(key)))
    }

    fn pass(&self) -> usize {
        self.0.pass
    }

    /// The place that shows, and where.
    fn shown(&self) -> Option<(&str, Bounds<Pixels>)> {
        let mut named = self.0.named();
        named.find_map(|(name, thing)| Some((name.strip_prefix("shown ")?, thing.at)))
    }

    fn place(&self) -> Option<&str> {
        self.shown().map(|(name, _)| name)
    }

    /// Where each part with a name lies, but for what may break `rule`.
    fn parts(&self, rule: Rule) -> Shows {
        let may = |at: usize| self.0.may(at).iter().any(|(own, _)| *own == rule);
        let all = self.0.things.iter().enumerate();
        let all = all.filter_map(|(at, thing)| match &thing.what {
            What::Part(key) if !key.is_empty() && !may(at) && !self.comes(at) => {
                Some((format!("{key} {}", thing.path), thing.at))
            }
            _ => None,
        });
        all.collect()
    }

    /// The words and drawings beside the sidebar and where they lie, whatever their color, but for those that may come
    /// later.
    fn marks(&self) -> BTreeMap<String, usize> {
        let left = self.shown().map_or(px(0.), |(_, at)| at.left());
        let may = |at: usize| self.0.may(at).iter().any(|(own, _)| *own == Rule::Whole);
        let mut marks = BTreeMap::new();
        for (at, thing) in self.0.things.iter().enumerate() {
            let says = match &thing.what {
                What::Text(text) => format!("{text:?}"),
                What::Drawing(_) => "a drawing".to_owned(),
                What::Part(_) => continue,
            };
            if thing.at.left() >= left && !may(at) && !self.comes(at) {
                *marks
                    .entry(format!("{says} at {:?}", thing.at))
                    .or_default() += 1;
            }
        }
        marks
    }

    /// Where the parts of that place lie, and those of what is beside it: all but the sidebar and the tabs,
    /// which go by the next place already.
    fn seen(&self) -> Shows {
        let Some(corner) = self.shown().map(|(_, at)| at.origin) else {
            return Shows::new();
        };
        let mut parts = self.parts(Rule::Stays);
        parts.retain(|_, at| at.left() >= corner.x - px(1.) && at.top() >= corner.y - px(1.));
        parts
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
        .filter(|(at, _)| film.get(at + 1).is_none_or(|next| next.pass() == 1))
        .map(|(_, drawn)| drawn)
        .peekable();
    let Some(last) = film.last() else {
        return Vec::new();
    };
    let mut faults = Vec::new();
    let mut moved = BTreeSet::new();
    let most = film.iter().map(Drawn::pass).max().unwrap_or(0);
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
            let (was, is) = (was.get(name), is.get(name));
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
    let began = first.parts(Rule::Whole);
    for (at, after) in shown.enumerate() {
        let after = after.parts(Rule::Whole);
        let names: BTreeSet<&String> = began.keys().chain(after.keys()).collect();
        for name in names {
            let (was, is) = (began.get(name), after.get(name));
            if was != is && moved.insert(name.clone()) {
                let at = at + 2;
                faults.push(format!(
                    "{name}: {} by frame {at}, {} at first",
                    told(is),
                    told(was)
                ));
            }
        }
    }
    type Marks = BTreeMap<String, usize>;
    let (at_first, at_last) = (first.marks(), last.marks());
    let beyond = |a: &Marks, b: &Marks| -> usize {
        let left = |(mark, count): (&String, &usize)| {
            count.saturating_sub(b.get(mark).copied().unwrap_or(0))
        };
        a.iter().map(left).sum()
    };
    let (lost, new) = (beyond(&at_first, &at_last), beyond(&at_last, &at_first));
    if lost + new > 0 {
        let names = |a: &Marks, b: &Marks| -> Vec<String> {
            let only = a.keys().filter(|mark| !b.contains_key(*mark));
            only.take(4).cloned().collect()
        };
        faults.push(format!(
            "{lost} words and drawings went, and {new} came: {:?} for {:?}",
            names(&at_last, &at_first),
            names(&at_first, &at_last)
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
        // From here on each frame says of what each thing in it is.
        name_parts(true);
        cx.update(|window, _| window.refresh());
        settle(cx);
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

/// A part of the window that is customized takes the room of a chat, and what one can choose of it that of the side panel
/// beside it: both stand from the first frame on, and so does the chat once its reader is back.
#[gpui_kit::test]
fn what_is_customized_shows_as_it_stays(cx: &mut TestAppContext) {
    let full = workspace("full");
    let chat = full["conversations"][0]["id"].as_str().unwrap().to_owned();
    let chat = Place::Chat(chat.into());
    let (_, cx) = open(full, chat.clone(), cx);
    let mut tour = Tour::new(cx);
    // At first its templates show. They are drawn one with each frame, so that nothing waits for all of them, and nothing
    // but them comes so.
    COMES.set(Some("customize/body"));
    tour.does("templates", |cx| {
        cx.update(|_, cx| crate::frame::customize("row", cx));
    });
    COMES.set(None);
    let customizes = |part: &'static str, tour: &mut Tour| {
        tour.does(part, |cx| {
            cx.update(|window, cx| customize::opens_at(part, "", window, cx));
        });
    };
    tour.goes(&chat);
    for part in ["row", "composer", "do", "window"] {
        customizes(part, &mut tour);
        tour.goes(&chat);
    }
    // From one part to the next, and to another page of Settings.
    for part in ["row", "do", "header"] {
        customizes(part, &mut tour);
    }
    for page in ["agents", "look", "accounts"] {
        tour.does(page, |cx| {
            cx.update(|_, cx| crate::frame::go_setting(page, cx));
        });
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
    let mut tour = Tour::new(cx);
    tour.goes(&chat);
    tour.faults.clear();
    tour.does("its page", |cx| {
        cx.update(|_, cx| crate::frame::go_usage("context", cx));
    });
    for place in [&chat, &Place::Usage, &Place::Now, &Place::Usage] {
        tour.goes(place);
    }
    tour.ends();
}

/// How long chats take is worked out beside the window, which waits for that as it goes there.
#[gpui_kit::test]
fn how_long_chats_take_shows_as_it_stays(cx: &mut TestAppContext) {
    let world = workspace("world");
    let [one, other] = [0, 1].map(|at| {
        let id = world["conversations"][at]["id"].as_str().unwrap();
        Place::Chat(id.to_owned().into())
    });
    let (_, cx) = open(world, Place::NewChat, cx);
    let mut tour = Tour::new(cx);
    tour.goes(&one);
    tour.goes(&other);
    tour.faults.clear();
    tour.does("its page", |cx| {
        cx.update(|_, cx| crate::frame::go_usage("time", cx));
    });
    for place in [&one, &Place::Usage, &other, &Place::Usage] {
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
    for list in [List::Flows, List::Chats, List::Flows] {
        // Without its button, whose own look under the pointer would be frames of the list before.
        tour.does(&format!("{list:?}"), |cx| {
            cx.update(|_, cx| crate::sidebar::show_list(list, cx));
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
