//! Everything else stays where it is: while something arrives, changes or leaves by itself, all that it is not about
//! lies where it did. Each kind of news comes to each place the app names; what a press does is its user's, and the
//! tour looks at that.
use super::{
    Breaks, Tally, films,
    seen::{Drawn, holds},
    stand::{Stand, USUAL},
    tour::{beginnings_of, each, is_at, plain},
    worlds::{Place, World, named},
};
use crate::{kit, model::HasModel, settings::Own};
use agent_studio_markup::rules::Rule;
use serde_json::{Value, json};
use std::{sync::LazyLock, time::Instant};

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
        of("a reply writes", |stand, told| {
            stand.staged.says(
                &told.run,
                vec![json!({ "kind": "text", "text": "The wind is drawn now." })],
            );
        }),
        of("a reply runs a command", |stand, told| {
            stand.staged.says(&told.run, vec![tool("news", json!({}))]);
        }),
        of("a reply finishes a step", |stand, told| {
            let done = json!({ "status": "complete", "elapsedMs": 125_000, "revision": 2 });
            stand.staged.says(&told.run, vec![tool("news", done)]);
        }),
        of("a reply ends", |stand, told| {
            stand.staged.ends(&told.run, "complete")
        }),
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

/// What moved of all that is there before and after, but for what the news is about.
fn moved(
    was: &Drawn,
    is: &Drawn,
    about: bool,
) -> Vec<(gpui_kit::Bounds<gpui_kit::Pixels>, Breaks)> {
    let messages = [was, is].map(|frame| {
        let mut own = frame
            .named
            .iter()
            .filter(|(name, _)| name.split(' ').next() == Some("messages"));
        own.next().map(|(_, at)| *at)
    });
    let mut found = films::moves(was, is);
    // A chat goes along with what its own reply does.
    found.retain(|(at, _)| !(about && messages.iter().flatten().any(|own| holds(own, at))));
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
        let mut all: Vec<(Place, &Told)> = Vec::new();
        for place in beginnings_of(named(&world)) {
            all.push((place.clone(), &beside));
            all.push((
                Place {
                    name: format!("{}, of the chat there", place.name),
                    ..place
                },
                &shown,
            ));
        }
        all.retain(|(place, told)| {
            told.chat == beside.chat
                || place
                    .at
                    .as_deref()
                    .is_none_or(|at| at == shown.chat || at == "now")
        });
        let came = each(&all, |(place, told)| {
            let mut stand = Stand::new(&place.world, place.at.as_deref(), None, USUAL);
            let mut tally = Tally::default();
            let second = std::time::Duration::from_secs(1);
            // What shows of a reply every few seconds is there by then.
            stand.cx.executor().advance_clock(second * 5);
            stand.rests();
            let mut before = stand.shows();
            for news in news(told) {
                is_at(&format!("{} as {}", place.name, news.called));
                (news.comes)(&mut stand, told);
                stand.cx.executor().advance_clock(second * 5);
                stand.rests();
                let film = stand.film();
                let of_place = news.chat.is_some() && news.chat == place.at;
                // Neither on the way there nor once it came.
                for after in [film.first(), film.last()].into_iter().flatten() {
                    let breaks = moved(&before, after, of_place)
                        .into_iter()
                        .map(|(at, own)| {
                            let what = format!("as {}: {}", news.called, own.what);
                            (
                                at,
                                Breaks {
                                    alike: format!("{} {}", plain(news.called), own.alike),
                                    what,
                                },
                            )
                        });
                    let called = format!("{} as {}", place.name, news.called);
                    tally.holds_frames(Rule::Stays, &called, [&before, after], breaks.collect());
                }
                before = stand.shows();
            }
            tally
        });
        let mut tally = Tally::default();
        for ((place, _), own) in all.iter().zip(came) {
            match own {
                Ok(own) => tally.joins(own),
                Err(why) => {
                    let what = format!("the news cannot come: {why}");
                    tally.add(Rule::Stays, &place.name, Breaks { alike: why, what });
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
