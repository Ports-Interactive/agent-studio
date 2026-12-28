//! How soon what its user sends comes into view, whichever way it goes: to a chat that rests, to a reply that
//! works, or to one that only waits for its background work (asked for on 2026-12-27: "When sending a new message
//! can you scroll quickly rather than slowly (the rest keeps slow as now)"). All else comes as slowly as ever.
use super::{
    ends::{answers, lines, saved},
    pressed::{passes, ran},
    *,
};
use crate::{look, model::replies::Sends};

/// A chat at its end, what whose replies do shows at once.
fn at_its_end(cx: &mut TestAppContext) -> Shown<'_> {
    let workspace = json!({ "conversations": [long("one", 20)] });
    let shown = open(workspace, Place::Chat("one".into()), cx);
    shown.cx.update(|_, cx| look::set("do.pace", "live", cx));
    shown
}

/// What the running reply `run` takes that it was told.
fn told(run: &str, nth: u64) -> Value {
    json!({ "kind": "steering", "at": "2026-12-22T12:00:05.000Z", "steering": {
        "id": format!("00000000-0000-4000-8000-{nth:012}"), "text": "Look at the tests too",
        "runId": run, "sequence": nth,
    } })
}

impl Shown<'_> {
    /// How far the end of the chat still lies below the view, where what came is on its way there.
    #[track_caller]
    fn goes(&mut self, what: &str) -> f64 {
        let way = self.left();
        assert!(way > 40. && self.follows(), "{what}: {way} to go");
        way
    }

    #[track_caller]
    fn is_there_in_a_moment(&mut self, what: &str) {
        let way = self.goes(what);
        passes(300, self.cx);
        let left = self.left();
        assert!(left < way * 0.05, "{what}: {left} of {way} left");
        passes(200, self.cx);
        assert!(
            self.left().abs() < 2. && !self.moves(),
            "{what}: it goes on"
        );
    }

    #[track_caller]
    fn takes_its_time(&mut self, what: &str) {
        let way = self.goes(what);
        passes(300, self.cx);
        let left = self.left();
        assert!(left > way * 0.75, "{what}: {left} of {way} left");
        self.rests();
        assert!(self.follows() && self.left().abs() < 2.);
    }

    /// The reply of `run` does so many steps.
    fn does(&mut self, run: &str, steps: usize) {
        let steps = (0..steps).map(|at| ran(&format!("step-{at}")));
        self.reports(run, steps.collect());
    }

    /// The reply of `run` ends with a few words, having done so many steps.
    fn finishes_shortly(&mut self, run: &str, steps: usize) {
        let text = lines(2);
        self.reports(run, vec![answers(&text)]);
        self.app.records(run, saved(steps, "last", &text, &text));
        self.app.ends(run, "complete");
        settle(self.cx);
    }

    /// The reply of `run` says `text`, and only waits for its background work from then on.
    fn waits(&mut self, run: &str, text: &str) {
        let waits = json!({ "kind": "backgroundwait", "wait": 1 });
        self.reports(run, vec![answers(text), waits]);
        self.app.records(run, saved(0, "last", text, text));
        self.rests();
    }

    /// The user sends that reply a message, of which the message box tells.
    fn sends_to_it(&mut self) {
        let replies = self.model().replies;
        let chat = "one".into();
        replies.update(self.cx, |_, cx| cx.emit(Sends { chat }));
        self.cx.run_until_parked();
    }

    /// The reply of `run` gives way to a message, which the chat has with the reply to that from now on. The window
    /// hears of either first. The run of that reply.
    fn gives_way(&mut self, run: &str, ends_first: bool) -> String {
        let chat = self.app.chat("one").expect("the app has it");
        let count = chat["messages"].as_array().unwrap().len();
        let next = format!("00000000-0000-4000-8000-{count:012}");
        let ask = json!({
            "conversationId": "one", "runId": next, "message": user_message("And this"),
            "replyId": format!("00000000-0000-4000-9000-{count:012}"),
            "at": "2026-12-22T12:00:10.000Z",
        });
        let model = self.model();
        if ends_first {
            self.app.ends(run, "complete");
            passes(40, self.cx);
        }
        self.cx.update(|_, cx| {
            let ask = json!({ "ask": ask });
            let joins = model.client.call::<Value>("send_message", ask);
            cx.background_spawn(joins).detach();
        });
        self.cx.run_until_parked();
        self.cx.update(|_, cx| {
            let began = json!({ "conversationId": "one", "runId": next });
            model.client.tell("studio-reply", &began, cx);
        });
        self.cx.run_until_parked();
        if !ends_first {
            passes(40, self.cx);
            self.app.ends(run, "complete");
            self.cx.run_until_parked();
        }
        next
    }

    /// The app has these messages of the chat by now, which the window reads anew.
    fn reads_anew(&mut self, messages: Value) {
        let mut chat = self.app.chat("one").expect("the app has it");
        chat["messages"] = messages;
        self.app.answers("adopt_chats", move |_| {
            Ok(json!({ "chats": [{ "id": "one", "file": "f", "chat": chat, "kept": [] }] }))
        });
        let workspace = self.model().workspace;
        workspace.update(self.cx, |workspace, _| {
            workspace.read_again(&"one".into());
        });
        self.cx.run_until_parked();
    }

    /// Whether the last message its user wrote shows, all of it.
    fn shows_the_last(&mut self) -> bool {
        let chat = self.app.chat("one").expect("the app has it");
        let mut messages = chat["messages"].as_array().unwrap().iter().rev();
        let mine = messages.find(|message| message["role"] == "user").unwrap();
        let mine = format!("{}/mine", mine["id"].as_str().unwrap());
        let (Some(own), Some(all)) = (self.place(&mine), self.place("messages")) else {
            return false;
        };
        own.top() >= all.top() && own.bottom() <= all.bottom()
    }
}

/// From the end of the chat, a little above it and far up. What its reply does then is followed slowly, and so is
/// the way back that the button leads.
#[gpui_kit::test]
fn what_is_sent_comes_into_view_in_a_moment(cx: &mut TestAppContext) {
    let mut shown = at_its_end(cx);
    for by in [0., -300., -4000.] {
        if by < 0. {
            shown.wheel(by);
            assert!(!shown.follows());
        }
        let run = shown.send("one", "Go on");
        shown.is_there_in_a_moment("what was sent");
        assert!(shown.shows_the_last());
        shown.does(&run, 6);
        shown.takes_its_time("what its reply did");
        shown.finishes_shortly(&run, 6);
    }
    shown.wheel(-900.);
    let back = shown.place("jump-to-latest").expect("it is offered");
    let none = Modifiers::default();
    shown.cx.simulate_click(back.center(), none);
    shown.takes_its_time("the end that was asked for");
}

/// A reply that works takes what it is told a while later. Whoever went up to read since stays there.
#[gpui_kit::test]
fn what_a_reply_is_told_comes_into_view_in_a_moment(cx: &mut TestAppContext) {
    let mut shown = at_its_end(cx);
    // Nor does that wait for its turn, as what is new in the work of a reply does.
    shown.cx.update(|_, cx| look::set("do.pace", "calm", cx));
    let run = shown.send("one", "Go on");
    shown.rests();
    shown.reports(&run, vec![told(&run, 1)]);
    shown.is_there_in_a_moment("what it was told");
    shown.cx.update(|_, cx| look::set("do.pace", "live", cx));
    shown.does(&run, 9);
    shown.takes_its_time("what it did");
    shown.wheel(-600.);
    let read = shown.rows()[0].clone();
    shown.reports(&run, vec![told(&run, 2)]);
    passes(400, shown.cx);
    assert_eq!(shown.rows()[0], read);
    assert!(!shown.follows());
}

/// So it does where another computer runs that reply, whose chat is read anew then.
#[gpui_kit::test]
fn what_a_reply_elsewhere_is_told_comes_into_view_in_a_moment(cx: &mut TestAppContext) {
    let mut chat = long("one", 20);
    let works = json!({ "status": "running", "blocks": [] });
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.push(message("asks", "user", "Go on", json!({})));
    messages.push(message("works", "assistant", "", works));
    let mut messages = chat["messages"].clone();
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    assert!(shown.follows() && shown.left().abs() < 2.);
    let steer = told("run-works", 1)["steering"].clone();
    let reply = messages.as_array_mut().unwrap().last_mut().unwrap();
    reply["steering"] = json!([steer]);
    shown.reads_anew(messages);
    shown.is_there_in_a_moment("what it was told");
}

/// The work before it folds into a line. What shows of the chat stays where it is, over blank space, whether that
/// was at its end or on its way there.
#[gpui_kit::test]
fn what_a_reply_is_told_leaves_the_chat_in_place_as_its_work_folds(cx: &mut TestAppContext) {
    let mut shown = at_its_end(cx);
    for on_its_way in [false, true] {
        let run = shown.send("one", "Go on");
        shown.rests();
        shown.does(&run, 4);
        shown.rests();
        if on_its_way {
            shown.does(&run, 6);
            passes(120, shown.cx);
            assert!(shown.moves() && shown.left() > 30.);
        }
        let who = |shown: &mut Shown<'_>| {
            let rows = shown.rows().into_iter().rev();
            let mut own = rows.filter(|(key, _)| key.ends_with("/who"));
            own.next().expect("it shows").1
        };
        let before = who(&mut shown);
        shown.reports(&run, vec![told(&run, 1)]);
        for _ in 0..50 {
            let now = who(&mut shown);
            let stays = (now - before).abs() < 1.;
            assert!(stays, "from {before} to {now}, on its way: {on_its_way}");
            passes(8, shown.cx);
        }
        assert!(shown.rows().iter().any(|(key, _)| key.contains("/steer/")));
        assert!(shown.follows() && !shown.moves());
        shown.finishes_shortly(&run, 0);
    }
}

/// One that only waits gives way to it a moment later, before it ended or after, and its answer keeps nobody who
/// sent something: they are taken past that at once, from wherever they are.
#[gpui_kit::test]
fn what_goes_to_a_reply_that_waits_comes_into_view_in_a_moment(cx: &mut TestAppContext) {
    let mut shown = at_its_end(cx);
    let mut run = shown.send("one", "Go on");
    for (ends_first, up) in [(true, false), (false, false), (true, true), (false, true)] {
        shown.waits(&run, &lines(30));
        if up {
            shown.wheel(-300.);
        }
        shown.sends_to_it();
        passes(500, shown.cx);
        assert!(shown.left().abs() < 2. && shown.follows());
        passes(400, shown.cx);
        run = shown.gives_way(&run, ends_first);
        shown.is_there_in_a_moment("what was sent");
        assert!(shown.shows_the_last(), "it ended first: {ends_first}");
    }
}

/// Whoever turned up since stays there.
#[gpui_kit::test]
fn what_goes_to_a_reply_that_waits_brings_nobody_back(cx: &mut TestAppContext) {
    let mut shown = at_its_end(cx);
    let run = shown.send("one", "Go on");
    shown.waits(&run, &lines(2));
    shown.sends_to_it();
    shown.wheel(-700.);
    let read = shown.rows()[0].clone();
    shown.gives_way(&run, true);
    passes(500, shown.cx);
    assert_eq!(shown.rows()[0], read);
    assert!(!shown.follows());
}

/// What the app sends by itself comes as slowly as ever, and what its user sent hurries itself alone.
#[gpui_kit::test]
fn what_the_app_sends_by_itself_takes_its_time(cx: &mut TestAppContext) {
    let mut shown = at_its_end(cx);
    let mut run = shown.send("one", "Go on");
    for sends in [false, true, false] {
        shown.waits(&run, &lines(2));
        if sends {
            shown.sends_to_it();
        }
        passes(400, shown.cx);
        run = shown.gives_way(&run, true);
        match sends {
            true => shown.is_there_in_a_moment("what was sent"),
            false => shown.takes_its_time("what the app sent"),
        }
    }
}

/// A message that is tried again was there before and gets another reply, after which nothing is left to hurry.
#[gpui_kit::test]
fn what_is_tried_again_hurries_nothing_that_comes_later(cx: &mut TestAppContext) {
    let chat = long("one", 20);
    let mut messages = chat["messages"].as_array().unwrap().clone();
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.sends_to_it();
    messages.last_mut().unwrap()["id"] = json!("again");
    shown.reads_anew(json!(messages));
    passes(600, shown.cx);
    let works = json!({ "status": "running", "blocks": [] });
    messages.push(message("asks", "user", "Go on", json!({})));
    messages.push(message("works", "assistant", "", works));
    shown.reads_anew(json!(messages));
    shown.takes_its_time("what the app sent");
}

/// Where no motion is wanted it is there at once, also in a chat that does not go on by itself.
#[gpui_kit::test]
fn what_is_sent_is_there_at_once_where_nothing_moves(cx: &mut TestAppContext) {
    let mut shown = at_its_end(cx);
    shown.cx.update(|_, cx| look::set("motion", "off", cx));
    for follow in ["end", "off"] {
        shown.cx.update(|_, cx| look::set("do.follow", follow, cx));
        settle(shown.cx);
        let run = shown.send("one", "Go on");
        assert!(shown.left().abs() < 2. && !shown.moves(), "{follow}");
        assert!(shown.shows_the_last());
        shown.finishes_shortly(&run, 0);
    }
}
