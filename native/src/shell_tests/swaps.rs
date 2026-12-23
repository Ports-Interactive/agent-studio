//! From one place of the window to the next: the first frame that shows a place is what it comes to,
//! wherever that is known by then (docs/PERFORMANCE.md, The native window). Each frame drawn is noted,
//! and nothing that has a name, nor any letter or mark, may lie elsewhere, come or go in those after the
//! first.
use super::{chat, go, open, workspace};
use crate::{
    model::{HasModel, Place},
    panels::{self, Beside},
    testing::{click, settle},
};
use gpui_kit::{Bounds, Pixels, TestAppContext, VisualTestContext, Window};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    time::Duration,
};

/// How often the window may be drawn for one frame: once more for what its layout told, and once for
/// what that did.
const PASSES: usize = 3;

/// The window as it was drawn once.
struct Drawn {
    /// How often it was drawn for the same frame of the display by then: only the last of these shows.
    pass: usize,
    /// Where each part with a name lies.
    parts: BTreeMap<String, Bounds<Pixels>>,
    /// The letters and marks beside the sidebar, and where they lie, whatever their color.
    marks: BTreeMap<String, usize>,
}

impl Drawn {
    fn of(window: &Window, pass: usize) -> Self {
        let parts: BTreeMap<_, _> = window
            .debug_bounds()
            .iter()
            .map(|(name, place)| (name.clone(), *place))
            .collect();
        let shown = parts.iter().find(|(name, _)| name.starts_with("shown "));
        let left = shown.map_or(0., |(_, place)| place.left().as_f32()) * window.scale_factor();
        let scene = window.rendered_scene();
        let letters = scene.subpixel_sprites.iter();
        let letters = letters.map(|it| (it.bounds, &it.tile, it.content_mask));
        let signs = scene.monochrome_sprites.iter();
        let signs = signs.map(|it| (it.bounds, &it.tile, it.content_mask));
        let mut marks = BTreeMap::new();
        for (bounds, tile, mask) in letters.chain(signs) {
            if bounds.origin.x.as_f32() >= left {
                let mark = format!("{:?} at {:?} in {:?}", tile.tile_id, bounds, mask.bounds);
                *marks.entry(mark).or_default() += 1;
            }
        }
        Self { pass, parts, marks }
    }

    /// The place that shows.
    fn place(&self) -> Option<&str> {
        let mut names = self.parts.keys();
        names.find_map(|name| name.strip_prefix("shown "))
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

/// Lets the window draw what asks for it, for a quarter of a second of its own time.
fn frames(cx: &mut VisualTestContext) {
    for _ in 0..60 {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(4));
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

fn told(place: Option<&Bounds<Pixels>>) -> String {
    let Some(Bounds { origin, size }) = place else {
        return "nowhere".into();
    };
    let [x, y, width, height] =
        [origin.x, origin.y, size.width, size.height].map(|side| side.as_f32());
    format!("{width:.1} x {height:.1} at {x:.1}, {y:.1}")
}

/// What a new chat welcomes with rises into place, as 1.x's does.
const RISES: &str = "welcome";

/// What of `film` was not there at once: its parts by their names, and its letters and marks.
fn faults(film: &Film) -> Vec<String> {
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
    while shown
        .next_if(|drawn| drawn.place() != last.place())
        .is_some()
    {}
    let Some(first) = shown.next() else {
        return faults;
    };
    for (at, after) in shown.enumerate() {
        let names: BTreeSet<&String> = first.parts.keys().chain(after.parts.keys()).collect();
        for name in names {
            let (was, is) = (first.parts.get(name), after.parts.get(name));
            // The keyboard's ring comes with a frame of its own.
            let own = name.starts_with(RISES) || name.starts_with("focus on ");
            if was != is && !own && moved.insert(name.clone()) {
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
    let rises = last.parts.keys().any(|name| name.starts_with(RISES));
    if !rises && lost + new > 0 {
        faults.push(format!("{lost} letters and marks went, and {new} came"));
    }
    faults
}

/// The window, and what was wrong as it went somewhere.
struct Tour<'a> {
    film: Film,
    cx: &'a mut VisualTestContext,
    faults: Vec<String>,
}

impl<'a> Tour<'a> {
    fn new(cx: &'a mut VisualTestContext) -> Self {
        Self {
            film: film(cx),
            cx,
            faults: Vec::new(),
        }
    }

    /// Does something, and holds what the window shows of it to its first frame.
    fn does(&mut self, what: &str, act: impl FnOnce(&mut VisualTestContext)) {
        self.film.borrow_mut().clear();
        act(self.cx);
        frames(self.cx);
        let faults = faults(&self.film);
        if !faults.is_empty() {
            let count = faults.len();
            let some: Vec<String> = faults.into_iter().take(8).collect();
            let told = format!("{what}, {count} in all:\n    {}", some.join("\n    "));
            self.faults.push(told);
        }
    }

    fn goes(&mut self, place: &Place) {
        let what = format!("{place:?}");
        self.does(&what, |cx| {
            cx.update(|_, cx| go(place.clone(), cx));
        });
    }

    #[track_caller]
    fn ends(self) {
        let faults = self.faults;
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }
}

/// An answer with something of all that text is made of.
const ANSWER: &str = "## What changed\n\nThe window draws a place **whole** from its first frame on, \
    as `Shown::follow` has it, and what was there before stands until then:\n\n- a chat that is \
    still read\n- a page whose first answers are on their way\n\n| Place | Before | Now |\n\
    |---|---:|---:|\n| Settings | 7 | 1 |\n| Cost report | 6 | 1 |\n\n```rust\nfn follow(&mut self, \
    place: &Place) -> bool {\n    self.place.as_ref() != Some(place) // it stands\n}\n```\n\nIt is \
    read [off the window's thread](https://example.com/thread), a few milliseconds long.";

/// A fleet as large as some have it: thirty connections on three computers, and a long chat.
fn full() -> Value {
    let mut full = workspace("whole");
    let answers = workspace("settings")["answers"].take();
    for (name, answer) in answers.as_object().cloned().unwrap_or_default() {
        full["answers"][name] = answer;
    }
    let known = full["fleet"]["connections"][0].clone();
    let id = known["id"].as_str().unwrap().to_owned();
    let of = |part: &str| full["accounts"][part][&id].clone();
    let (status, usage) = (of("statuses"), of("usage"));
    let mut add = |part: &str, added: Value| {
        full["fleet"][part].as_array_mut().unwrap().push(added);
    };
    let ids = (0..24).map(|at| (at, format!("connection-{at}")));
    let ids: Vec<_> = ids
        .map(|(at, id)| (["claude", "codex"][at % 2], at, id))
        .collect();
    for (provider, at, id) in &ids {
        let account = format!("account-{at}");
        add(
            "accounts",
            json!({ "id": account, "name": format!("Account {at}"),
            "provider": provider, "purpose": "work" }),
        );
        add(
            "connections",
            json!({ "id": id, "environmentId": known["environmentId"],
            "accountId": account, "profile": "isolated" }),
        );
    }
    for (provider, _, id) in ids {
        let (mut status, mut usage) = (status.clone(), usage.clone());
        (status["id"], usage["provider"]) = (provider.into(), provider.into());
        full["accounts"]["statuses"][&id] = status;
        full["accounts"]["usage"][&id] = usage;
    }
    let mut long = chat("long", "12:00", json!({}));
    let turns = (0..20).flat_map(|turn| {
        let said = |id: &str, role: &str, text: &str| {
            json!({ "id": format!("long-{id}-{turn}"), "role": role, "status": "complete",
                "createdAt": "2026-12-22T12:00:00.000Z", "runId": format!("run-{turn}"),
                "modelName": "Opus 5.6", "settings": { "provider": "claude", "model": "opus" },
                "blocks": [{ "type": "markdown", "text": text }] })
        };
        [
            said("asked", "user", "And then?"),
            said("said", "assistant", ANSWER),
        ]
    });
    long["messages"] = turns.collect::<Vec<_>>().into();
    long["location"] = full["conversations"][0]["location"].clone();
    long["settings"]["connectionId"] = id.into();
    full["conversations"].as_array_mut().unwrap().push(long);
    full
}

#[gpui_kit::test]
fn a_place_shows_as_it_stays_from_its_first_frame(cx: &mut TestAppContext) {
    let full = full();
    let chats = full["conversations"].as_array().unwrap().iter();
    let chats = chats
        .take(6)
        .map(|chat| chat["id"].as_str().unwrap().to_owned());
    let chats: Vec<Place> = chats.map(|id| Place::Chat(id.into())).collect();
    let long = Place::Chat("long".into());
    let (_, cx) = open(full, Place::NewChat, cx);
    let pages = [Place::Connections, Place::Settings, Place::Costs];
    let mut tour = Tour::new(cx);
    // The first time, its account says which models it has, and how much of its limits is left.
    for place in chats.iter().chain([&long, &Place::Connections]) {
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
#[gpui_kit::test]
fn a_panel_opens_as_it_stays(cx: &mut TestAppContext) {
    let whole = workspace("whole");
    let chats = whole["conversations"].as_array().unwrap();
    let agent = chats.iter().find_map(|chat| {
        let messages = chat["messages"].as_array()?.iter();
        messages.rev().find_map(|message| {
            let mut blocks = message["blocks"].as_array()?.iter();
            let agent = blocks.find_map(|block| block["tool"]["agents"][0]["id"].as_str())?;
            let ids = [&chat["id"], &message["id"]].map(|id| id.as_str().unwrap().to_owned());
            Some((ids, agent.to_owned()))
        })
    });
    let ([chat, message], agent) = agent.expect("a chat has a sub-agent");
    let chat = gpui_kit::SharedString::from(chat);
    let (_, cx) = open(whole, Place::Chat(chat.clone()), cx);
    let mut tour = Tour::new(cx);
    for _ in 0..2 {
        let what = Beside::Subagent {
            message: message.clone().into(),
            agent: agent.clone().into(),
        };
        tour.does("a sub-agent opens", |cx| {
            cx.update(|_, cx| panels::open(&chat, what, cx));
        });
        tour.does("a sub-agent closes", |cx| {
            cx.update(|_, cx| panels::close(&chat, cx));
        });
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
    for mode in ["mode-workflow", "mode-agent", "mode-workflow"] {
        tour.does(mode, |cx| click(mode, cx));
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
