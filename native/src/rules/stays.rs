//! Everything else stays where it is: while something arrives, changes or leaves by itself, all that it is not about
//! lies where it did, in every frame on the way. Each kind of news comes to each place the app names; what a press does
//! is its user's, and the tour looks at that.
//!
//! A chat goes along with what its own reply writes, all of what its reader has in sight as one. As that ends its work
//! folds (`.claude/rules/work-history.md`): what stands above it goes as one then, and its answer below it. Nothing of a chat
//! moves once they scrolled up. And whoever uses the list of chats has its lines where they are: one that comes while there is no
//! blank room has the others give way away from the pointer (`.claude/rules/sidebar.md`).
use super::{
    Breaks, Tally,
    films::{self, Moved},
    seen::{Drawn, Thing},
    stand::{Stand, USUAL},
    tour::{beginnings_of, each, is_at, plain},
    worlds::{Place, World, named},
};
use crate::{kit, model::HasModel, settings::Own};
use agent_studio_markup::rules::Rule;
use gpui_kit::Pixels;
use serde_json::{Value, json};
use std::{collections::HashSet, sync::LazyLock, time::Instant};

/// Something that comes by itself.
struct News {
    called: &'static str,
    /// The chat it is about.
    chat: Option<String>,
    comes: fn(&mut Stand, &Told),
}

/// A chat of the world whose reply runs, another whose reply does, and one that rests.
struct Told {
    chat: String,
    run: String,
    other: String,
    rests: Value,
}

fn tool(id: &str, more: Value) -> Value {
    let mut tool = json!({ "id": id, "revision": 1, "category": "tool", "name": "Bash", "operation": "command",
        "commandRun": true, "shell": "bash", "command": "npm test", "status": "running", "startMs": 10,
        "facts": [], "sources": [], "agents": [] });
    tool.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    json!({ "kind": "tool", "tool": tool })
}

/// Has the app hold `chat` so from now on, and tells the window, as the sync does.
fn synced(stand: &mut Stand, chat: Value) {
    let id = chat["id"].clone();
    stand.staged.holds_chat(chat);
    stand.app(|cx| {
        let changed = json!({ "chats": [id], "removed": [], "meta": false });
        cx.model().client.clone().tell("studio-sync", &changed, cx);
    });
}

/// Everything that can come, of a chat that works and of the app itself.
fn news(told: &Told) -> Vec<News> {
    let about = Some(told.chat.clone());
    type Comes = fn(&mut Stand, &Told);
    let of = |called: &'static str, comes: Comes| News {
        called,
        chat: about.clone(),
        comes,
    };
    let app = |called: &'static str, comes: Comes| News {
        called,
        chat: None,
        comes,
    };
    vec![
        of("a reply runs a command", |stand, told| {
            stand.staged.says(&told.run, vec![tool("news", json!({}))]);
        }),
        of("a reply finishes a step", |stand, told| {
            let done = json!({ "status": "complete", "elapsedMs": 125_000, "revision": 2 });
            stand.staged.says(&told.run, vec![tool("news", done)]);
        }),
        // It writes its answer once it has done its work: what comes after that is told before it.
        of("a reply writes", |stand, told| {
            stand.staged.says(
                &told.run,
                vec![json!({ "kind": "text", "text": "The wind is drawn now." })],
            );
        }),
        of(ENDS, |stand, told| stand.staged.ends(&told.run, "complete")),
        app("another reply fails", |stand, told| {
            stand.staged.fails(&told.other, "It broke.")
        }),
        app("another chat gets another name", |stand, told| {
            let mut chat = told.rests.clone();
            chat["title"] = "The harbour by night, with every light of it".into();
            synced(stand, chat);
        }),
        app("a chat comes from another device", |stand, told| {
            let mut chat = told.rests.clone();
            chat["id"] = "00000000-0000-4000-8000-0000000fffff".into();
            chat["title"] = "A chat of the phone".into();
            synced(stand, chat);
        }),
        app("a chat goes on another device", |stand, told| {
            let id = told.rests["id"].clone();
            stand.app(|cx| {
                let changed = json!({ "chats": [], "removed": [id], "meta": false });
                cx.model().client.clone().tell("studio-sync", &changed, cx);
            });
        }),
        app("something is told for a moment", |stand, _| {
            stand.app(|cx| kit::tell("Copied.", cx));
        }),
        app("another chat reserves the computer", |stand, told| {
            let state = json!({ "reservation": { "chat": told.chat, "purpose": "Frame times", "minutes": 5 },
                "waiting": [], "work": [] });
            stand.app(|cx| cx.model().client.clone().tell("studio-pc", &state, cx));
        }),
        app("an update is ready", |stand, _| {
            stand.app(|cx| {
                let own = crate::settings::own_window(cx).expect("it is played");
                let updates = Own::updates(&*own, cx);
                updates.update(cx, |status, cx| {
                    status.phase = crate::updates::Phase::Ready;
                    status.version = "2.1.1".parse().ok();
                    cx.notify();
                });
            });
        }),
        app("an hour goes by", |stand, _| {
            stand
                .cx
                .executor()
                .advance_clock(std::time::Duration::from_secs(3600));
        }),
    ]
}

/// The chat of `world` whose reply runs and whose title begins so, beside the one that does of `other`.
fn works(world: &World, title: &str, other: &str) -> Option<Told> {
    let chats = world.held()["conversations"].as_array()?;
    let of = |title: &str| {
        let mut named = chats.iter().filter(|chat| {
            chat["title"]
                .as_str()
                .is_some_and(|own| own.starts_with(title))
        });
        let chat = named.next()?;
        let messages = chat["messages"].as_array()?.iter();
        let run = messages.rev().find(|own| own["status"] == "running")?["runId"].as_str()?;
        Some((chat, run.to_owned()))
    };
    let ((chat, run), (_, other)) = (of(title)?, of(other)?);
    let is_plain = |chat: &&Value| {
        let messages = chat["messages"].as_array().into_iter().flatten();
        chat["archived"] != true
            && messages.clone().count() > 1
            && !messages.clone().any(|own| own["status"] == "running")
    };
    Some(Told {
        chat: chat["id"].as_str()?.to_owned(),
        run,
        other,
        rests: chats.iter().find(is_plain)?.clone(),
    })
}

/// What its reader does meanwhile, and whose reply the news is of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reads {
    /// Another chat's, or no chat shows.
    Another,
    /// The reply of the chat that shows, whose end they follow.
    AtItsEnd,
    /// The same, further up.
    FurtherUp,
    /// Another chat's, while the pointer is in the list of chats.
    TheList,
}

const ENDS: &str = "a reply ends";

/// The messages of the chat that shows.
const MESSAGES: &str = "messages";

/// The way back to the end of the chat, which tells how much came, and has room for that as it does.
const TO_THE_END: &str = "jump-to-latest";

/// How much room those of the rows that `came` take in the list of chats, each with what is between two rows.
fn room_of(frame: &Drawn, came: &HashSet<String>) -> Pixels {
    let rows = frame.named().filter(|(key, _)| is_row(key));
    // A row stands in a box of its own that has its name too.
    let mut rows: Vec<(&str, f32, f32)> = rows
        .map(|(key, own)| (key, own.at.top().as_f32(), own.at.bottom().as_f32()))
        .collect();
    rows.sort_by(|one, other| one.1.total_cmp(&other.1).then(one.0.cmp(other.0)));
    rows.dedup_by(|one, other| one.0 == other.0);
    let gaps = rows.windows(2).map(|two| two[1].1 - two[0].2);
    let gap = gaps.filter(|gap| *gap >= -0.5).fold(f32::MAX, f32::min);
    let gap = if gap == f32::MAX { 0. } else { gap };
    let own = rows.iter().filter(|(key, ..)| came.contains(*key));
    gpui_kit::px(own.map(|(_, top, bottom)| bottom - top + gap).sum())
}

/// Whether `key` is that of a row of the list, and of nothing in one.
fn is_row(key: &str) -> bool {
    let of = ["chat:", "draft:", "started:", "agent:"];
    of.iter().any(|own| key.starts_with(own)) && !key.contains('/')
}

/// What moved of all that is there before and after, with the pointer `at`. The work of the reply `folds` as it ends.
fn moved(was: &Drawn, is: &Drawn, reads: Reads, at: Pixels, folds: bool) -> Vec<Moved> {
    let mut found = films::moves(was, is);
    if reads == Reads::FurtherUp {
        let is_in_it = |own: &Moved| own.within.iter().any(|own| own == TO_THE_END);
        found.retain(|own| own.breaks.alike == TO_THE_END || !is_in_it(own));
    }
    if reads == Reads::TheList {
        let is_in_list = |own: &Moved| own.within.iter().any(|own| own == "list");
        let rows = |frame: &Drawn| -> HashSet<String> {
            let keys = frame.named().map(|(key, _)| key);
            let rows = keys.filter(|key| key.starts_with("chat:") && !key.contains('/'));
            rows.map(str::to_owned).collect()
        };
        let before = rows(was);
        let came: HashSet<String> = rows(is).difference(&before).cloned().collect();
        let room = room_of(is, &came).as_f32();
        found.retain(|own| {
            let (Some(from), Some([across, down])) = (own.was, own.by()) else {
                return true;
            };
            let gives_way = if from.center().y < at { -room } else { room };
            let gave_way = across.abs() <= 0.5 && (down - gives_way).abs() <= 0.5;
            !(is_in_list(own) && !came.is_empty() && gave_way)
        });
    }
    if reads != Reads::AtItsEnd {
        return found;
    }
    // The view goes along with the end of the chat, and all of it by as much as the most of it does.
    let is_message = |own: &Moved| own.within.iter().any(|own| own == MESSAGES);
    let mut ways: Vec<f32> = Vec::new();
    for _ in 0..if folds { 2 } else { 1 } {
        let left = |own: &&Moved| is_message(own) && !ways.iter().any(|way| own.goes_along(*way));
        let left: Vec<&Moved> = found.iter().filter(left).collect();
        let down = left.iter().filter_map(|own| Some(own.by()?[1]));
        let along = |way: &f32| left.iter().filter(|own| own.goes_along(*way)).count();
        ways.extend(down.max_by_key(along));
    }
    let Some(way) = ways.first().copied() else {
        return found;
    };
    // What stayed where it was did not go along either.
    let stayed = |frame: &Drawn| -> Vec<Thing> {
        let own = (0..frame.things.len()).filter(|at| {
            let mut around = frame.stands(*at).skip(1);
            around.any(|own| own.what == super::seen::What::Part(MESSAGES.to_owned()))
        });
        own.map(|at| frame.things[at].clone()).collect()
    };
    let is_along = |own: &Moved| ways.iter().any(|way| own.goes_along(*way));
    found.retain(|own| !(is_message(own) && is_along(own)));
    let (before, after) = (stayed(was), stayed(is));
    let texts = |all: &[Thing]| -> Vec<Thing> {
        let own = all.iter().filter(
            |own| matches!(&own.what, super::seen::What::Text(text) if !super::seen::is_time(text)),
        );
        own.cloned().collect()
    };
    let after = texts(&after);
    for own in texts(&before) {
        let is_there = |other: &&Thing| other.what == own.what && other.at == own.at;
        if let Some(there) = after.iter().find(is_there) {
            let what = format!("{:?} stays where it was as the rest goes along", there.what);
            found.push(Moved {
                was: Some(own.at),
                is: Some(there.at),
                may: Vec::new(),
                within: vec![MESSAGES.to_owned()],
                is_pressed: false,
                breaks: Breaks {
                    alike: "stays behind".into(),
                    what,
                    by: f64::from(way.abs()),
                },
            });
        }
    }
    found
}

pub fn tally() -> &'static Tally {
    static TALLY: LazyLock<Tally> = LazyLock::new(|| {
        let began = Instant::now();
        // The app follows the replies that run.
        let world = World::sample().with(|held| {
            let chats = held["conversations"].as_array().into_iter().flatten();
            let runs = chats.flat_map(|chat| {
                let messages = chat["messages"].as_array().into_iter().flatten();
                let runs = messages.filter(|own| own["status"] == "running" && own["runId"].is_string());
                runs.map(|own| json!({ "runId": own["runId"], "conversationId": chat["id"], "ended": false }))
            });
            let runs: Vec<Value> = runs.collect();
            held["answers"]["live_runs"] = runs.into();
        });
        // One works beside whatever shows, and one is the chat that shows where that is a place.
        let beside =
            works(&world, "Review", "Bring the readings").expect("chats of the sample world work");
        let shown =
            works(&world, "Show the wind", "Review").expect("the one the pictures show works");
        let mut all: Vec<(Place, &Told, Reads)> = Vec::new();
        let of = |place: &Place, says: &str| Place {
            name: format!("{}, {says}", place.name),
            ..place.clone()
        };
        let mut places = named(&world);
        // The one whose reply runs is none of those the app names first.
        if !places
            .iter()
            .any(|own| own.at.as_ref() == Some(&shown.chat))
        {
            let mut own = places[0].clone();
            (own.name, own.at) = (shown.chat.clone(), Some(shown.chat.clone()));
            places.push(own);
        }
        for place in beginnings_of(places) {
            all.push((place.clone(), &beside, Reads::Another));
            if place.at.is_none() {
                all.push((of(&place, "of the chat there"), &shown, Reads::Another));
            }
            if place.at.as_deref() == Some("now") {
                all.push((of(&place, "of the chat there"), &shown, Reads::Another));
                all.push((
                    of(&place, "with the pointer in the list"),
                    &beside,
                    Reads::TheList,
                ));
            }
            if place.at.as_ref() == Some(&shown.chat) {
                all.push((of(&place, "whose reply it is"), &shown, Reads::AtItsEnd));
                all.push((
                    of(&place, "whose reply it is, further up"),
                    &shown,
                    Reads::FurtherUp,
                ));
            }
        }
        let came = each(&all, |(place, told, reads)| {
            let mut stand = Stand::new(&place.world, place.at.as_deref(), None, USUAL);
            let mut tally = Tally::default();
            let second = std::time::Duration::from_secs(1);
            // What shows of a reply every few seconds is there by then.
            stand.cx.executor().advance_clock(second * 5);
            stand.rests();
            if *reads == Reads::FurtherUp {
                let at = stand.place(MESSAGES).expect("the chat shows its messages");
                stand.wheel(at.center(), -4.);
                stand.rests();
                assert!(
                    stand.place("jump-to-latest").is_some(),
                    "it is too short to scroll"
                );
            }
            let list = stand.place("list").filter(|_| *reads == Reads::TheList);
            assert!(*reads != Reads::TheList || list.is_some(), "no list shows");
            let at = list.map_or(gpui_kit::px(0.), |list| list.center().y);
            let mut before = stand.shows();
            for news in news(told) {
                is_at(&format!("{} as {}", place.name, news.called));
                let mut long = second * 5;
                if let Some(list) = list {
                    // One uses it for as long as the pointer moves there now and then.
                    let by = gpui_kit::point(gpui_kit::px(1.), gpui_kit::px(0.));
                    stand.points(list.center());
                    stand.points(list.center() + by);
                    stand.rests();
                    before = stand.shows();
                    long = second;
                }
                (news.comes)(&mut stand, told);
                stand.cx.executor().advance_clock(long);
                stand.rests();
                // Neither on the way there nor once it came.
                let mut last = None;
                for after in stand.film() {
                    // Most of an hour nothing changes.
                    if last.replace(after.alike) == Some(after.alike) {
                        continue;
                    }
                    // Nothing goes along with what is of another chat.
                    let reads = match news.chat {
                        None if *reads == Reads::AtItsEnd => Reads::Another,
                        _ => *reads,
                    };
                    let mut all = moved(&before, &after, reads, at, news.called == ENDS);
                    for own in &mut all {
                        own.breaks.alike = format!("{} {}", plain(news.called), own.breaks.alike);
                    }
                    let called = format!("{} as {}", place.name, news.called);
                    tally.holds_frames(Rule::Stays, &called, [&before, &after], all);
                }
                before = stand.shows();
            }
            tally
        });
        let mut tally = Tally::default();
        for ((place, ..), own) in all.iter().zip(came) {
            match own {
                Ok(own) => tally.joins(own),
                Err(why) => {
                    let what = format!("the news cannot come: {why}");
                    let own = Breaks {
                        alike: why,
                        what,
                        by: 0.,
                    };
                    tally.add(Rule::Stays, &place.name, own);
                }
            }
        }
        eprintln!(
            "The news took {:.1} s at {} places.",
            began.elapsed().as_secs_f64(),
            all.len()
        );
        super::tour::tells(|| "The news".into());
        tally
    });
    &TALLY
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::seen::What;
    use gpui_kit::{bounds, point, px, size};

    /// A chat that comes has the others give way by its own room, up or down, and none goes anywhere else for it.
    #[test]
    fn one_that_comes_moves_the_others_by_its_room_alone() {
        let list = |rows: &[(&str, f32, f32)]| {
            let thing = |what: &str, x: f32, y: f32, high: f32, around| Thing {
                what: What::Part(what.to_owned()),
                path: 0,
                at: bounds(point(px(x), px(y)), size(px(200.), px(high))),
                around,
                presses: false,
                may: Vec::new(),
            };
            let mut own = Drawn::default();
            own.things.push(thing("list", 0., 0., 600., None));
            let rows = rows.iter();
            own.things
                .extend(rows.map(|(key, x, y)| thing(key, *x, *y, 30., Some(0))));
            own
        };
        let was = list(&[("chat:a", 0., 100.), ("chat:b", 0., 132.)]);
        let found = |rows: &[(&str, f32, f32)]| {
            moved(&was, &list(rows), Reads::TheList, px(120.), false).len()
        };
        // Above the pointer one goes up, and below it down.
        assert_eq!(
            found(&[
                ("chat:a", 0., 68.),
                ("chat:new", 0., 100.),
                ("chat:b", 0., 132.)
            ]),
            0
        );
        assert_eq!(
            found(&[
                ("chat:a", 0., 100.),
                ("chat:new", 0., 132.),
                ("chat:b", 0., 164.)
            ]),
            0
        );
        // Across, further than that, the wrong way, and for nobody.
        assert_eq!(
            found(&[
                ("chat:a", 70., 100.),
                ("chat:new", 0., 132.),
                ("chat:b", 0., 164.)
            ]),
            1
        );
        assert_eq!(
            found(&[
                ("chat:a", 0., 100.),
                ("chat:new", 0., 132.),
                ("chat:b", 0., 200.)
            ]),
            1
        );
        assert_eq!(
            found(&[
                ("chat:a", 0., 132.),
                ("chat:new", 0., 100.),
                ("chat:b", 0., 164.)
            ]),
            1
        );
        assert_eq!(found(&[("chat:a", 0., 100.), ("chat:b", 0., 164.)]), 1);
    }
}
