//! What a chat shows as the work of its reply gives way to what that came to: the answer, from where it
//! begins (asked for on 2026-12-27: "instead of scrolling to the bottom of the agent reply, scroll it to the
//! top (since I'll read top to bottom)"), and for whoever reads elsewhere by then what they read.
use super::{
    pressed::{passes, ran},
    *,
};
use crate::look;
use gpui_kit::WindowVisibility::{Hidden, Visible};

/// How far below the top of the view an answer begins that is longer than that.
const BEGINS: f64 = 24.;
/// So many paragraphs are longer than the view, and so many are not.
const LONG: usize = 30;
const SHORT: usize = 4;

/// Some lines of an answer, each a paragraph.
pub(super) fn lines(count: usize) -> String {
    let line = |at: usize| format!("Line {at} of what it came to.");
    let lines: Vec<String> = (1..=count).map(line).collect();
    lines.join("\n\n")
}

/// The reply writes `text`, as the agents tell of all they write until their turn is over.
fn comments(revision: usize, text: &str) -> Value {
    json!({ "kind": "progress", "id": "last", "revision": revision, "text": text })
}

/// What a reply reports as its answer once its turn is over.
pub(super) fn answers(text: &str) -> Value {
    json!({ "kind": "text", "text": text })
}

/// What the app has saved of a reply that said `text` as `id` after its `steps`, and came to `answer`.
pub(super) fn saved(steps: usize, id: &str, text: &str, answer: &str) -> Value {
    let step = |at: usize| {
        let own = ran(&format!("step-{at}"));
        json!({ "type": "activity", "text": "", "tool": own["tool"] })
    };
    let said = json!({ "type": "activity", "text": text,
        "progress": { "id": id, "revision": 99_999 } });
    let mut blocks: Vec<Value> = (0..steps).map(step).collect();
    blocks.extend([said, json!({ "type": "markdown", "text": answer })]);
    json!({ "blocks": blocks })
}

/// How a reply comes to its end after it wrote its answer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    /// The answer shows as such for some frames first.
    Apart,
    /// All of it between two frames.
    AtOnce,
    /// Nobody has seen any of the answer before.
    Unseen,
}

/// A chat at its end whose reply has done so many `steps`, beside another chat. What it does shows at once.
fn at_work(steps: usize, cx: &mut TestAppContext) -> (Shown<'_>, String) {
    let workspace = json!({ "conversations": [long("one", 6), long("two", 3)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.cx.update(|_, cx| look::set("do.pace", "live", cx));
    let run = shown.works("Go on", steps);
    (shown, run)
}

impl Shown<'_> {
    /// Its user sends `text`, and the reply does so many `steps`.
    fn works(&mut self, text: &str, steps: usize) -> String {
        let run = self.send("one", text);
        let steps = (0..steps).map(|at| ran(&format!("step-{at}")));
        self.reports(&run, steps.collect());
        self.rests();
        assert!(self.follows() && self.left().abs() < 2.);
        run
    }

    /// The reply writes `text`, some paragraphs after others.
    fn streams(&mut self, run: &str, text: &str) {
        let parts: Vec<&str> = text.split("\n\n").collect();
        for count in (1..=parts.len()).step_by(6).chain([parts.len()]) {
            self.reports(run, vec![comments(count, &parts[..count].join("\n\n"))]);
            passes(120, self.cx);
        }
        self.rests();
    }

    /// The reply ends with `text` after its `steps`, which the app has saved by then.
    fn finishes(&mut self, run: &str, text: &str, steps: usize) {
        self.app.records(run, saved(steps, "last", text, text));
        self.app.ends(run, "complete");
        self.cx.run_until_parked();
    }

    /// The reply comes to `text` after its `steps`, and ends so.
    fn comes_to(&mut self, run: &str, text: &str, steps: usize, ends: Ends) {
        if ends != Ends::Unseen {
            self.streams(run, text);
        }
        self.reports(run, vec![comments(9_999, text), answers(text)]);
        if ends == Ends::Apart {
            passes(80, self.cx);
        }
        self.finishes(run, text, steps);
    }

    /// Where the first paragraph of the long answer lies that shows, or would above the view, by the one on top.
    /// Each is a row of its own, all but the first with the room above it.
    fn begins(&mut self) -> f64 {
        let (key, y) = self.rows()[0].clone();
        let at = key.rsplit(':').next().and_then(|at| at.parse().ok());
        let at: f64 = at.expect("a paragraph shows");
        y - (at * 35.06 - 7.)
    }

    /// The app has the chat "one" with these messages by now.
    fn takes(&mut self, messages: Vec<Value>) {
        let mut chat = self.app.chat("one").expect("the app has it");
        chat["messages"] = messages.into();
        self.app.answers("adopt_chats", move |_| {
            Ok(json!({ "chats": [{ "id": "one", "file": "f", "chat": chat, "kept": [] }] }))
        });
        let workspace = self.model().workspace;
        workspace.update(self.cx, |workspace, _| {
            workspace.read_again(&"one".into());
        });
        settle(self.cx);
    }

    /// How many messages the chat on screen has.
    fn messages(&mut self) -> usize {
        self.column().with(|column| column.len())
    }

    /// Where what its last reply came to begins below the top of the view, if that is on screen.
    fn answer(&mut self) -> Option<f64> {
        let rows = self.rows();
        let is_first = |(key, _): &&(SharedString, f64)| key.ends_with("/answer/text:0:0");
        // Those before had their names from the test.
        let mut own = rows.iter().filter(|(key, _)| !key.starts_with("one-"));
        own.rfind(is_first).map(|(_, y)| *y)
    }

    /// Where the step `at` of its work stands, if it is on screen.
    fn step(&mut self, at: usize) -> Option<f64> {
        let rows = self.rows();
        let name = format!("/call:step-{at}");
        let own = rows.iter().find(|(key, _)| key.ends_with(&name));
        own.map(|(_, y)| *y)
    }

    fn offers_the_end(&mut self) -> bool {
        self.place("jump-to-latest").is_some()
    }
}

/// The answer is read from its beginning, whether it was seen as it was written or comes all at once.
#[gpui_kit::test]
fn a_reply_that_ends_shows_its_answer_from_where_it_begins(cx: &mut TestAppContext) {
    let (mut shown, mut run) = at_work(6, cx);
    for ends in [Ends::Apart, Ends::AtOnce, Ends::Unseen] {
        shown.comes_to(&run, &lines(LONG), 6, ends);
        passes(8, shown.cx);
        // One that was read by then stays where it is, and the others are on their way.
        let first = shown.answer().expect("it shows");
        match ends {
            Ends::Unseen => assert!((100. ..478.).contains(&first), "{first}"),
            _ => assert_eq!(first, BEGINS, "{ends:?}"),
        }
        shown.rests();
        assert_eq!(shown.answer(), Some(BEGINS), "{ends:?}");
        assert!(shown.left() > 400. && shown.offers_the_end());
        // Its work is a line above it, which shows as well.
        let above = shown.rows()[0].clone();
        assert!(above.0.ends_with("/history") && above.1 > -4., "{above:?}");
        // What is sent then comes into view.
        run = shown.works("And on", 6);
        assert!(!shown.offers_the_end());
    }
}

/// So does that of one that ended while the window was out of sight, with the first frame its reader sees again.
#[gpui_kit::test]
fn a_reply_that_ended_out_of_sight_shows_its_answer_at_once(cx: &mut TestAppContext) {
    let (mut shown, mut run) = at_work(6, cx);
    for (count, ends) in [
        (LONG, Ends::Unseen),
        (LONG, Ends::AtOnce),
        (SHORT, Ends::Unseen),
    ] {
        shown.cx.simulate_visibility_change(Hidden);
        shown.comes_to(&run, &lines(count), 6, ends);
        shown.cx.simulate_visibility_change(Visible);
        assert!(!shown.moves(), "it is on its way");
        match count {
            LONG => assert_eq!(shown.answer(), Some(BEGINS), "{ends:?}"),
            _ => assert!(shown.left().abs() < 2., "{} short", shown.left()),
        }
        run = shown.works("And on", 6);
    }
}

/// One that shows whole does so at the end of the chat, which goes on from there.
#[gpui_kit::test]
fn a_reply_that_ends_with_a_few_words_shows_them_all(cx: &mut TestAppContext) {
    let (mut shown, mut run) = at_work(6, cx);
    for ends in [Ends::Apart, Ends::AtOnce, Ends::Unseen] {
        shown.comes_to(&run, &lines(SHORT), 6, ends);
        shown.rests();
        let (first, left) = (shown.answer().expect("it shows"), shown.left());
        assert!(first > BEGINS && left.abs() < 2., "{first}, {left} short");
        assert!(shown.follows() && !shown.offers_the_end());
        run = shown.works("And on", 6);
    }
}

/// Whoever reads on in the answer stays at the line they are at.
#[gpui_kit::test]
fn a_reply_that_ends_leaves_its_reader_in_the_answer(cx: &mut TestAppContext) {
    let (mut shown, run) = at_work(6, cx);
    let text = lines(LONG);
    shown.streams(&run, &text);
    shown.wheel(300.);
    let read = shown.rows()[0].1;
    assert!(read < -200. && !shown.follows());
    shown.reports(&run, vec![answers(&text)]);
    shown.finishes(&run, &text, 6);
    passes(200, shown.cx);
    let begins = shown.begins();
    assert!((begins - read).abs() < 4., "{read}, and then {begins}");
    // Nor is it any other line for whoever looks at another chat meanwhile.
    let run = shown.works("And on", 6);
    shown.streams(&run, &text);
    shown.wheel(300.);
    let read = shown.rows()[0].1;
    shown.go(Place::Chat("two".into()));
    shown.reports(&run, vec![answers(&text)]);
    shown.finishes(&run, &text, 6);
    shown.go(Place::Chat("one".into()));
    let begins = shown.begins();
    assert!((begins - read).abs() < 4., "{read}, and then {begins}");
    // So does whoever went down to its end as it was written.
    let run = shown.works("And on", 0);
    shown.streams(&run, &text);
    shown.wheel(40_000.);
    assert!(shown.follows());
    shown.reports(&run, vec![answers(&text)]);
    shown.finishes(&run, &text, 0);
    shown.rests();
    assert!(shown.follows() && shown.left().abs() < 2.);
}

/// Whoever is up in the work stays there as well, for which that stays open. For any other it folds.
#[gpui_kit::test]
fn a_reply_that_ends_leaves_its_reader_in_the_work(cx: &mut TestAppContext) {
    let (mut shown, mut run) = at_work(9, cx);
    for reads in [true, false] {
        if reads {
            shown.wheel(-60.);
        }
        let step = (0..9).find_map(|at| Some((at, shown.step(at)?)));
        let (step, read) = step.expect("one shows");
        shown.comes_to(&run, &lines(LONG), 9, Ends::Unseen);
        passes(200, shown.cx);
        match shown.step(step) {
            // The line that heads it by then would push it down.
            Some(now) if reads => assert!((now - read).abs() < 0.01, "{read}, then {now}"),
            now => assert!(!reads && now.is_none(), "{now:?} of {read}"),
        }
        assert_eq!(shown.follows(), !reads);
        shown.rests();
        if reads {
            run = shown.works("And on", 9);
        }
    }
    assert_eq!(shown.answer(), Some(BEGINS));
}

/// So it does for whoever left the chat there, and comes back to it since.
#[gpui_kit::test]
fn a_chat_left_in_the_work_is_come_back_to_there(cx: &mut TestAppContext) {
    let (mut shown, run) = at_work(2, cx);
    let says = lines(LONG).replace("came to", "found");
    let way = json!({ "kind": "progress", "id": "way", "revision": 1, "text": says });
    shown.reports(&run, vec![way]);
    shown.rests();
    shown.wheel(300.);
    assert!(!shown.follows());
    let read = shown.rows()[0].clone();
    assert!(
        read.0.contains("progress:way") && read.1 < -200.,
        "{read:?}"
    );
    shown.go(Place::Chat("two".into()));
    let text = lines(LONG);
    let mut own = saved(2, "last", &text, &text);
    let said =
        json!({ "type": "activity", "text": says, "progress": { "id": "way", "revision": 1 } });
    own["blocks"].as_array_mut().unwrap().insert(2, said);
    shown.reports(&run, vec![comments(9_999, &text), answers(&text)]);
    shown.app.records(&run, own);
    shown.app.ends(&run, "complete");
    shown.cx.run_until_parked();
    shown.go(Place::Chat("one".into()));
    assert_eq!(shown.rows()[0], read);
    assert!(!shown.follows());
}

/// So does whoever looks at a match of Find there. Once they are done with that the chat goes on to the answer.
#[gpui_kit::test]
fn a_reply_that_ends_leaves_its_reader_at_a_match(cx: &mut TestAppContext) {
    let (mut shown, run) = at_work(4, cx);
    let says = "The needle is found.";
    let way = json!({ "kind": "progress", "id": "way", "revision": 1, "text": says });
    shown.reports(&run, vec![way]);
    shown.rests();
    shown.look_for("needle");
    let found = |shown: &mut Shown<'_>| {
        let rows = shown.rows().into_iter();
        rows.rev().find(|(key, _)| key.contains("progress:way"))
    };
    let before = found(&mut shown);
    assert!(before.is_some() && shown.follows(), "{:?}", shown.rows());
    let text = lines(LONG);
    let mut own = saved(4, "last", &text, &text);
    let said =
        json!({ "type": "activity", "text": says, "progress": { "id": "way", "revision": 1 } });
    own["blocks"].as_array_mut().unwrap().insert(4, said);
    shown.reports(&run, vec![comments(9_999, &text), answers(&text)]);
    shown.app.records(&run, own);
    shown.app.ends(&run, "complete");
    shown.cx.run_until_parked();
    passes(400, shown.cx);
    assert_eq!(found(&mut shown), before);
    shown.press("escape");
    assert!(shown.finder().is_none());
    shown.rests();
    assert_eq!(shown.answer(), Some(BEGINS));
}

/// So does whoever looks at something it sent on the way, whether that stays in its work, as it does where the
/// agent wrote anything else before its answer, or follows the answer from then on.
#[gpui_kit::test]
fn a_reply_that_ends_leaves_its_reader_at_what_it_sent(cx: &mut TestAppContext) {
    let (mut shown, mut run) = at_work(2, cx);
    for stays in [false, true] {
        shown.looks_at_what_it_sent(&run, stays);
        let mut saw = false;
        for _ in 0..20 {
            shown.wheel(-300.);
            saw |= (0..6).any(|at| shown.step(at).is_some());
        }
        assert_eq!(saw, stays, "its work is open for no other reason");
        run = shown.works("And on", 2);
    }
}

impl Shown<'_> {
    /// Its reader is at files the reply `run` sent after two steps as it ends.
    fn looks_at_what_it_sent(&mut self, run: &str, stays: bool) {
        let mut sends = ran("send");
        sends["tool"]["id"] = "claude:toolu_send".into();
        sends["tool"]["name"] = "mcp__agent_studio__send_files".into();
        let file = |at: usize| json!({ "index": at, "name": format!("{at}.txt"), "mediaType": "text/plain", "bytes": 9 });
        let files: Vec<Value> = (0..40).map(file).collect();
        let group = json!({ "id": "sent", "revision": 1, "runId": run, "toolId": "toolu_send", "files": files });
        self.reports(
            run,
            vec![
                sends.clone(),
                json!({ "kind": "sentfiles", "sentFiles": group }),
            ],
        );
        let says =
            json!({ "kind": "progress", "id": "way", "revision": 1, "text": "Now the rest." });
        if stays {
            self.reports(run, vec![says.clone()]);
        }
        self.reports(run, (2..6).map(|at| ran(&format!("step-{at}"))).collect());
        self.rests();
        let at_files = |rows: &Vec<(SharedString, f64)>| {
            let mut keys = rows.iter().map(|(key, _)| key);
            keys.all(|key| key.contains("files/"))
        };
        let mut read = None;
        for _ in 0..40 {
            self.wheel(-60.);
            read = Some(self.rows()).filter(at_files);
            if read.is_some() {
                break;
            }
        }
        let read = read.unwrap_or_else(|| panic!("nothing but files: {:?}", self.rows()));
        let text = lines(LONG);
        let mut own = saved(6, "last", &text, &text);
        let blocks = own["blocks"].as_array_mut().unwrap();
        let said = json!({ "type": "activity", "text": says["text"],
        "progress": { "id": "way", "revision": 1 } });
        if stays {
            blocks.insert(2, said);
        }
        let sends = json!({ "type": "activity", "text": "", "tool": sends["tool"] });
        blocks.insert(2, sends);
        own["sentFiles"] = json!([group]);
        self.reports(run, vec![comments(9_999, &text), answers(&text)]);
        self.app.records(run, own);
        self.app.ends(run, "complete");
        self.cx.run_until_parked();
        passes(200, self.cx);
        assert_eq!(self.rows()[0], read[0]);
        assert!(!self.follows());
    }
}

/// What it told its user on the way stands above its answer, though it did nothing between the two.
#[gpui_kit::test]
fn a_reply_that_ends_shows_its_answer_below_what_it_told_on_the_way(cx: &mut TestAppContext) {
    let (mut shown, run) = at_work(2, cx);
    let at = "2026-12-22T12:00:00.000Z";
    let (told, text) = (lines(LONG).replace("came to", "found"), lines(LONG));
    let way =
        json!({ "kind": "progress", "id": "way", "revision": 1, "text": told, "interim": at });
    shown.reports(&run, vec![way.clone()]);
    shown.rests();
    let ends = |shown: &mut Shown<'_>, run: &str, answer: &str, plan: Option<&Value>| {
        let plans = plan
            .iter()
            .map(|plan| json!({ "kind": "proposedplan", "proposedPlan": plan }));
        let answer_too = (!answer.is_empty()).then(|| answers(answer));
        shown.reports(run, answer_too.into_iter().chain(plans).collect());
        let mut own = saved(2, "way", &told, answer);
        if answer.is_empty() {
            own["blocks"].as_array_mut().unwrap().pop();
        }
        own["interim"] = json!([{ "id": "way", "at": at }]);
        own["proposedPlans"] = plan.into_iter().cloned().collect();
        shown.app.records(run, own);
        shown.app.ends(run, "complete");
        shown.cx.run_until_parked();
        shown.rests();
    };
    ends(&mut shown, &run, &text, None);
    assert_eq!(shown.answer(), Some(BEGINS));
    let above = shown.rows()[0].0.clone();
    assert!(above.contains("/told/way/"), "{above}");
    // So is a plan it proposes instead.
    let run = shown.works("And a plan", 2);
    shown.reports(&run, vec![way.clone()]);
    shown.rests();
    let plan = json!({ "id": "plan", "revision": 1, "text": lines(LONG), "complete": true,
        "truncated": false });
    ends(&mut shown, &run, "", Some(&plan));
    let rows = shown.rows();
    let stands = rows.iter().find(|(key, _)| key.ends_with("/proposal/plan"));
    assert_eq!(stands.map(|(_, y)| *y), Some(BEGINS), "{rows:?}");
    // And what it told last is where it comes to nothing else.
    let run = shown.works("And no more", 2);
    shown.reports(&run, vec![way]);
    shown.rests();
    ends(&mut shown, &run, "", None);
    let rows = shown.rows();
    let stands = rows.iter().find(|(key, _)| key.contains("/told/way/"));
    assert_eq!(stands.map(|(_, y)| *y), Some(BEGINS), "{rows:?}");
}

/// The end of a reply can come with the next message and its reply, as from another computer. That is no reason
/// to pass what it came to, for whoever is there or comes back to the chat since.
#[gpui_kit::test]
fn a_reply_that_ended_shows_its_answer_though_the_next_came_with_that(cx: &mut TestAppContext) {
    shows_the_first(false, cx);
}

#[gpui_kit::test]
fn a_chat_one_comes_back_to_shows_the_first_answer_since(cx: &mut TestAppContext) {
    shows_the_first(true, cx);
}

/// The chat gets the end of a reply with the next one, while its reader is `away` or not.
fn shows_the_first(away: bool, cx: &mut TestAppContext) {
    let mut chat = long("one", 6);
    let mut works = saved(6, "way", "It is nearly done.", "");
    works["blocks"].as_array_mut().unwrap().truncate(6);
    works["status"] = "running".into();
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.push(message("asks", "user", "Go on", json!({})));
    messages.push(message("does", "assistant", "", works));
    let chats = json!({ "conversations": [chat, long("two", 3)] });
    let mut shown = open(chats, Place::Chat("one".into()), cx);
    shown.rests();
    assert!(shown.follows() && shown.left().abs() < 2.);
    let chat = shown.app.chat("one").expect("the app has it");
    let mut messages = chat["messages"].as_array().unwrap().clone();
    for (at, count) in [SHORT, LONG].into_iter().enumerate() {
        let text = lines(count);
        let last = messages.last_mut().unwrap();
        last["status"] = "complete".into();
        last["blocks"] = saved(6, "last", &text, &text)["blocks"].clone();
        messages.push(message(&format!("asks-{at}"), "user", "And on", json!({})));
        let mut next = saved(9, "way", "It is nearly done.", "");
        next["blocks"].as_array_mut().unwrap().truncate(9);
        next["status"] = "running".into();
        messages.push(message(&format!("does-{at}"), "assistant", "", next));
        if away {
            shown.go(Place::Chat("two".into()));
        }
        shown.takes(messages.clone());
        if away {
            shown.go(Place::Chat("one".into()));
        }
        assert_eq!(shown.messages(), messages.len());
        shown.rests();
        match count {
            LONG => assert_eq!(shown.answer(), Some(BEGINS)),
            _ => assert!(shown.left().abs() < 2., "{}", shown.left()),
        }
        assert_eq!(shown.follows(), count != LONG);
    }
}

/// A reply that a usage limit stopped came to nothing to go to, whatever it said by then: its chat goes on by itself
/// once it can, and shows that.
#[gpui_kit::test]
fn a_reply_that_something_stopped_is_followed_past(cx: &mut TestAppContext) {
    let mut chat = long("one", 6);
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.push(message("asks", "user", "Go on", json!({})));
    let mut stopped = saved(2, "last", &lines(LONG), &lines(LONG));
    stopped["status"] = "error".into();
    stopped["error"] = "The connection was lost.".into();
    messages.push(message("stopped", "assistant", "", stopped));
    let mut shown = open(
        json!({ "conversations": [chat] }),
        Place::Chat("one".into()),
        cx,
    );
    shown.rests();
    let chat = shown.app.chat("one").expect("the app has it");
    let mut messages = chat["messages"].as_array().unwrap().clone();
    messages.push(message("goes-on", "user", "Continue", json!({})));
    let mut next = saved(9, "way", "It goes on.", "");
    next["blocks"].as_array_mut().unwrap().truncate(9);
    next["status"] = "running".into();
    messages.push(message("does", "assistant", "", next));
    shown.takes(messages);
    shown.rests();
    assert!(
        shown.follows() && shown.left().abs() < 2.,
        "{}",
        shown.left()
    );
}

/// Whoever turns up right before the reply ends stays where they are, for which its work stays open though they were
/// at the end when a frame was drawn last.
#[gpui_kit::test]
fn whoever_turns_up_as_a_reply_ends_stays_in_the_work(cx: &mut TestAppContext) {
    let (mut shown, run) = at_work(2, cx);
    let comment =
        |id: &str, text: &str| json!({ "kind": "progress", "id": id, "revision": 1, "text": text });
    let found = lines(LONG).replace("came to", "found");
    let steps = (2..9).map(|at| ran(&format!("step-{at}")));
    let steps = [comment("way", &found)].into_iter().chain(steps);
    shown.reports(
        &run,
        steps.chain([comment("last", "It is done.")]).collect(),
    );
    shown.rests();
    assert!(shown.follows() && shown.left().abs() < 2.);
    let read = shown.step(5).expect("it shows");
    // The wheel turns, and nothing is drawn before the end comes.
    shown.column().with(|column| {
        column.turns_up();
        column.scroll_to(column.past() - 28.);
    });
    let mut own = saved(9, "last", "It is done.", "");
    let blocks = own["blocks"].as_array_mut().unwrap();
    blocks.pop();
    let said =
        json!({ "type": "activity", "text": found, "progress": { "id": "way", "revision": 1 } });
    blocks.insert(2, said);
    shown.app.records(&run, own);
    shown.app.ends(&run, "complete");
    shown.cx.run_until_parked();
    passes(100, shown.cx);
    let now = shown
        .step(5)
        .unwrap_or_else(|| panic!("it is gone: {:?}", shown.rows()));
    assert!((now - read - 28.).abs() < 1., "from {read} to {now}");
    assert!(!shown.follows());
}

/// One that failed can have been tried again elsewhere meanwhile, which leaves another reply in its place.
#[gpui_kit::test]
fn a_chat_one_comes_back_to_shows_an_answer_that_took_the_place_of_another(
    cx: &mut TestAppContext,
) {
    let mut chat = long("one", 6);
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.push(message("asks", "user", "Go on", json!({})));
    let failed = json!({ "status": "error", "error": "The connection was lost." });
    messages.push(message("failed", "assistant", "", failed));
    let chats = json!({ "conversations": [chat, long("two", 3)] });
    let mut shown = open(chats, Place::Chat("one".into()), cx);
    shown.rests();
    assert!(shown.follows());
    let chat = shown.app.chat("one").expect("the app has it");
    let mut messages = chat["messages"].as_array().unwrap().clone();
    messages.pop();
    messages.push(message("again", "assistant", &lines(LONG), json!({})));
    shown.go(Place::Chat("two".into()));
    shown.takes(messages);
    shown.go(Place::Chat("one".into()));
    shown.rests();
    assert_eq!(shown.answer(), Some(BEGINS));
}

/// What comes by itself after an answer, as a reply to a report does, leaves its reader with it.
#[gpui_kit::test]
fn what_comes_after_an_answer_leaves_its_reader_there(cx: &mut TestAppContext) {
    let (mut shown, run) = at_work(6, cx);
    shown.comes_to(&run, &lines(LONG), 6, Ends::AtOnce);
    shown.rests();
    let chat = shown.app.chat("one").expect("the app has it");
    let mut messages = chat["messages"].as_array().unwrap().clone();
    let more = |id: &str, role: &str| message(id, role, &lines(LONG), json!({}));
    messages.extend([more("one-report", "user"), more("one-told", "assistant")]);
    let count = messages.len();
    shown.takes(messages);
    assert_eq!(shown.messages(), count);
    shown.rests();
    assert_eq!(shown.answer(), Some(BEGINS));
    click("jump-to-latest", shown.cx);
    shown.rests();
    assert!(shown.follows() && shown.left().abs() < 2.);
}

/// A chat left at its end as its reply worked shows the answer from there once one comes back to it, by an
/// alert as well, and the place they left it at from then on.
#[gpui_kit::test]
fn a_chat_one_comes_back_to_shows_what_its_reply_came_to_since(cx: &mut TestAppContext) {
    let (mut shown, mut run) = at_work(6, cx);
    for alerted in [false, true] {
        shown.go(Place::Chat("two".into()));
        shown.comes_to(&run, &lines(LONG), 6, Ends::Unseen);
        if alerted {
            shown
                .cx
                .update(|_, cx| super::super::forget_place("one", cx));
        }
        shown.go(Place::Chat("one".into()));
        assert_eq!(shown.answer(), Some(BEGINS));
        assert!(!shown.follows());
        shown.wheel(200.);
        let read = shown.rows();
        shown.go(Place::Chat("two".into()));
        // Where nothing came since, a chat is as it was left.
        assert!(shown.follows());
        shown.go(Place::Chat("one".into()));
        assert_eq!(shown.rows(), read);
        run = shown.works("And on", 6);
    }
}
