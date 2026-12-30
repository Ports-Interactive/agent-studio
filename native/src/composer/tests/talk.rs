//! The box on the page of a sub-agent: what is written goes straight to one at work whose CLI brings it that,
//! and for any other to the agent of its chat, saying which one it is about.
use super::{super::images::Source, *};
use crate::composer::images::tests::png;

const RUN: &str = "at-work";

/// A sub-agent as its chat's reply records it: one of Codex's has no id but that.
fn agent(id: &str, name: &str, status: &str, more: Value) -> Value {
    let mut agent = json!({ "id": id, "agentId": format!("agent-{id}"), "name": name,
        "status": status, "model": "claude-haiku-4-5", "reasoning": "high", "startMs": 1_000 });
    let more = more.as_object().cloned().unwrap_or_default();
    agent.as_object_mut().unwrap().extend(more);
    agent
}

fn wind(status: &str, more: Value) -> Value {
    agent("wind", "Wind at night", status, more)
}

/// The call that holds the sub-agents of a reply.
fn crew(provider: &str, agents: Value, revision: u64) -> Value {
    json!({ "id": format!("{provider}:agents"), "name": "Sub-agents", "category": "agent",
        "revision": revision, "status": "running", "agents": agents })
}

fn activity(tool: Value) -> Value {
    json!({ "type": "activity", "text": "", "tool": tool })
}

/// A chat called Tides, whose last reply started these sub-agents.
fn tides(settings: Value, status: &str, mut agents: Value) -> Value {
    let provider = settings["provider"].as_str().unwrap().to_owned();
    if provider == "codex" {
        for agent in agents.as_array_mut().unwrap() {
            agent.as_object_mut().unwrap().remove("agentId");
        }
    }
    let blocks = json!([activity(crew(&provider, agents, 1))]);
    let reply = json!({ "status": status, "runId": RUN, "blocks": blocks });
    chat(ONE, "Tides", settings, reply)
}

fn of(id: &str) -> Place {
    Place::Agent {
        chat: ONE.into(),
        id: id.to_owned().into(),
    }
}

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

/// The page of the sub-agent wind, whose chat's reply runs.
fn at_work<'a>(settings: Value, more: Value, cx: &'a mut TestAppContext) -> Stand<'a> {
    let agents = json!([
        wind("running", more),
        agent("rocks", "Rocks", "complete", json!({}))
    ]);
    let chats = vec![
        tides(settings, "running", agents),
        chat(TWO, "Other", claude(), json!({})),
    ];
    let answers = |app: &Staged| {
        for name in ["tell_sub_agent", "take_back_told", "stop_background_work"] {
            app.answers(name, |_| Ok(Value::Null));
        }
        app.answers("store_chat_image", |given| Ok(given.clone()));
        app.answers("read_chat_image", |_| Ok(json!(png(4, 4, 40))));
    };
    open_with(workspace(chats), of("wind"), answers, cx)
}

fn unread(id: &str, text: &str) -> Value {
    json!({ "id": id, "text": text, "at": "2026-12-22T11:59:00.000Z" })
}

/// The images of what was sent with one.
fn a_picture() -> Value {
    json!([{ "id": "p", "name": "map.png", "mediaType": "image/png", "hash": "f".repeat(64),
        "bytes": 40 }])
}

impl Stand<'_> {
    /// How many images are attached.
    fn pictures(&mut self) -> usize {
        let parts = crate::testing::places("attached/", self.cx).into_iter();
        parts.filter(|(name, _)| name.ends_with("/remove")).count()
    }

    /// Its chat's reply reports the sub-agent anew.
    fn records(&mut self, wind: Value, revision: u64) {
        let agents = json!([wind, agent("rocks", "Rocks", "complete", json!({}))]);
        let tool = crew("claude", agents, revision);
        self.app
            .says(RUN, vec![json!({ "kind": "tool", "tool": tool })]);
        settle(self.cx);
    }

    /// What waits over the text.
    fn waiting(&mut self) -> Vec<String> {
        let read = crate::testing::reads(self.cx).into_iter();
        let lines = read.filter_map(|line| Some(line.strip_prefix("ListItem ")?.to_owned()));
        lines.collect()
    }

    fn hint(&mut self) -> &'static str {
        self.composer
            .read_with(self.cx, |composer, cx| composer.placeholder(cx))
    }

    fn told_to_it(&self) -> Vec<Value> {
        self.app.asked("tell_sub_agent")
    }

    /// Attaches a picture, as from a page.
    fn attaches(&mut self) {
        let picture = Source::Pasted(gpui_kit::ImageFormat::Png, png(4, 4, 40));
        self.composer
            .update(self.cx, |composer, cx| composer.attach(vec![picture], cx));
        settle(self.cx);
    }
}

#[gpui_kit::test]
fn words_go_straight_to_one_at_work(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    assert_eq!(stand.hint(), "Message this sub-agent");
    stand.fill("What of the gusts?");
    assert_eq!(stand.button(), ("Send", true));
    stand.press("enter");
    let told = &stand.told_to_it()[0];
    assert_eq!(told["conversationId"], ONE);
    assert_eq!(told["connectionId"], CLAUDE);
    assert_eq!(told["agent"], "agent-wind");
    assert_eq!(told["words"]["text"], "What of the gusts?");
    let id = told["words"]["id"].as_str().unwrap().to_owned();
    assert_eq!(stand.text(), "");
    assert!(stand.app.asked("steer_run").is_empty() && stand.sent().is_empty());
    // They wait over the text until it read them.
    assert!(stand.waiting().is_empty());
    let mut own = unread(&id, "What of the gusts?");
    stand.records(wind("running", json!({ "told": [own] })), 2);
    assert_eq!(stand.waiting(), ["After this step: What of the gusts?"]);
    own = unread(&id, "What of the gusts?");
    (own["after"], own["said"]) = (0.into(), 0.into());
    stand.records(wind("running", json!({ "told": [own] })), 3);
    assert!(stand.waiting().is_empty());
}

/// Nothing written is lost where it could not go, and sent again it goes as the same words.
#[gpui_kit::test]
fn what_did_not_arrive_stays_in_the_box(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    let why = "This sub-agent no longer runs.";
    stand
        .app
        .answers("tell_sub_agent", move |_| Err(why.to_owned()));
    stand.fill("What of the gusts?");
    stand.press("enter");
    assert_eq!(stand.text(), "What of the gusts?");
    assert_eq!(stand.notice().as_deref(), Some(why));
    stand.app.holds("tell_sub_agent");
    stand.click("send");
    let told = stand.told_to_it();
    assert_eq!(told[0]["words"]["id"], told[1]["words"]["id"]);
    assert_eq!(stand.notice(), None);
    // What is written on meanwhile stays, and waits for the answer.
    assert_eq!(stand.button(), ("Send", false));
    stand.fill("And of the calm?");
    stand.press("enter");
    assert_eq!(stand.told_to_it().len(), 2);
    stand.app.release("tell_sub_agent", Ok(Value::Null));
    settle(stand.cx);
    assert_eq!(stand.text(), "And of the calm?");
    stand.press("enter");
    let told = stand.told_to_it();
    assert_ne!(told[1]["words"]["id"], told[2]["words"]["id"]);
    // Left meanwhile, its box holds nothing once they arrived.
    stand.chat(TWO);
    stand.app.release("tell_sub_agent", Ok(Value::Null));
    settle(stand.cx);
    stand.go(of("wind"));
    assert_eq!(stand.text(), "");
}

#[gpui_kit::test]
fn what_it_has_not_read_comes_back_into_the_box(cx: &mut TestAppContext) {
    let told = json!([
        unread("a", "What of the gusts?"),
        unread("b", "And of the calm?")
    ]);
    let mut stand = at_work(claude(), json!({ "told": told }), cx);
    let both = [
        "After this step: What of the gusts?",
        "After this step: And of the calm?",
    ];
    assert_eq!(stand.waiting(), both);
    stand.fill("Look at the coast.");
    stand.click("told/a/back");
    let taken = &stand.app.asked("take_back_told")[0];
    let asked = json!({ "conversationId": ONE, "connectionId": CLAUDE, "runId": RUN,
        "agent": "agent-wind", "id": "a" });
    assert_eq!(*taken, asked);
    assert_eq!(stand.text(), "What of the gusts?\n\nLook at the coast.");
    stand.records(
        wind(
            "running",
            json!({ "told": [unread("b", "And of the calm?")] }),
        ),
        2,
    );
    assert_eq!(stand.waiting(), both[1..]);
    // The up key takes the last back into an empty box alone.
    stand.click("message");
    stand.press("up");
    assert_eq!(stand.app.asked("take_back_told").len(), 1);
    // One it read meanwhile is not written twice.
    stand.fill("");
    let why = "It has read this already.";
    stand
        .app
        .answers("take_back_told", move |_| Err(why.to_owned()));
    stand.press("up");
    assert_eq!(stand.app.asked("take_back_told")[1]["id"], "b");
    assert_eq!(
        (stand.text(), stand.notice().as_deref()),
        (String::new(), Some(why))
    );
}

#[gpui_kit::test]
fn the_button_ends_it_while_nothing_is_written(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    assert_eq!(stand.button(), ("Stop", true));
    let why = "Claude did not take it.";
    stand
        .app
        .answers("stop_background_work", move |_| Err(why.to_owned()));
    stand.click("send");
    assert_eq!(stand.told().as_deref(), Some(why));
    assert_eq!(stand.button(), ("Stop", true));
    stand
        .app
        .answers("stop_background_work", |_| Ok(Value::Null));
    stand.click("send");
    let asked = &stand.app.asked("stop_background_work")[1];
    assert_eq!(
        (&asked["conversationId"], &asked["id"]),
        (&json!(ONE), &json!("agent-wind"))
    );
    assert_eq!(stand.button(), ("Stop", false));
    // Its chat's reply goes on.
    assert!(stand.app.asked("cancel_run").is_empty());
    stand.records(wind("cancelled", json!({ "elapsedMs": 9_000 })), 2);
    assert_eq!(stand.button(), ("Send", false));
    assert_eq!(stand.hint(), "Wake it up through its chat");
    // Woken up again it can be ended again.
    stand.records(wind("running", json!({})), 3);
    settle(stand.cx);
    assert_eq!(stand.button(), ("Stop", true));
}

/// One that is over is written to in its chat, which says whom that is about. What its chat's own box holds
/// stays there.
#[gpui_kit::test]
fn what_is_for_one_that_is_over_goes_to_its_chat(cx: &mut TestAppContext) {
    let over = wind("complete", json!({ "result": "Calm." }));
    let chats = vec![tides(claude(), "complete", json!([over]))];
    let mut stand = open(workspace(chats), at(ONE), cx);
    stand.fill("Unsent in the chat");
    stand.go(of("wind"));
    assert_eq!(stand.hint(), "Wake it up through its chat");
    assert_eq!(
        (stand.text(), stand.button()),
        (String::new(), ("Send", false))
    );
    stand.fill("/look once more");
    assert_eq!(stand.options(), None);
    stand.press("enter");
    let sent = &stand.sent()[0];
    let about = json!({ "id": "wind", "name": "Wind at night", "agentId": "agent-wind" });
    assert_eq!(sent["message"]["about"], about);
    assert_eq!(sent["message"]["blocks"][0]["text"], "/look once more");
    assert_eq!((stand.text(), stand.place()), (String::new(), of("wind")));
    assert!(stand.told_to_it().is_empty());
    // It is with its chat until that wrote to it.
    assert_eq!(stand.waiting(), ["With its chat: /look once more"]);
    stand.chat(ONE);
    assert_eq!(stand.text(), "Unsent in the chat");
}

/// A reply that runs in its chat takes it at once, and says when it passed it on.
#[gpui_kit::test]
fn a_reply_of_its_chat_passes_it_on(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    stand.go(of("rocks"));
    assert_eq!(stand.hint(), "Wake it up through its chat");
    // The one at work ends by its own button, and this one has nothing to end.
    assert_eq!(stand.button(), ("Send", false));
    stand.fill("Look at the basalt too.");
    stand.press("enter");
    let input = &stand.app.asked("steer_run")[0]["input"];
    let about = json!({ "id": "rocks", "name": "Rocks", "agentId": "agent-rocks" });
    assert_eq!(input["about"], about);
    assert_eq!((stand.text(), stand.queued().len()), (String::new(), 0));
    let steering = json!({ "kind": "steering", "steering": { "id": input["id"], "runId": RUN,
        "sequence": 1, "text": "Look at the basalt too." }, "about": about });
    stand.app.says(RUN, vec![steering]);
    settle(stand.cx);
    let waits = ["With its chat: Look at the basalt too."];
    assert_eq!(stand.waiting(), waits);
    let writes = |to: &str, id: &str| {
        let tool = json!({ "id": id, "category": "tool", "revision": 1, "name": "SendMessage",
            "operation": "sendMessage", "status": "complete", "detail": "Basalt too",
            "facts": [{ "label": "Sub-agent", "value": to }] });
        json!({ "kind": "tool", "tool": tool })
    };
    // One for another is not this one's.
    stand.app.says(RUN, vec![writes("agent-wind", "one")]);
    settle(stand.cx);
    assert_eq!(stand.waiting(), waits);
    stand.app.says(RUN, vec![writes("agent-rocks", "two")]);
    settle(stand.cx);
    assert!(stand.waiting().is_empty());
}

/// Pictures reach no running reply of Claude's: they wait for the next one, and both boxes say so.
#[gpui_kit::test]
fn what_the_reply_cannot_take_waits_behind_it(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    stand.go(of("rocks"));
    stand.attaches();
    stand.fill("As here");
    stand.press("enter");
    let queued = stand.app.settings()["queuedMessages"][0].clone();
    assert_eq!(queued["about"]["name"], "Rocks");
    assert_eq!(queued["images"].as_array().unwrap().len(), 1);
    assert_eq!(stand.text(), "");
    assert!(stand.app.asked("steer_run").is_empty());
    assert_eq!(stand.waiting(), ["With its chat: As here (1 image)"]);
    // Another one's page has nothing of it.
    stand.go(of("wind"));
    assert!(stand.waiting().is_empty());
    stand.chat(ONE);
    assert_eq!(stand.waiting(), ["After this reply (About Rocks): As here"]);
    // The reply stopped, it comes back on the page it was written on.
    stand.ends(ONE, "cancelled");
    let held = {
        let mut queued = queued.clone();
        queued["held"] = true.into();
        queued
    };
    let id = SharedString::from(queued["id"].as_str().unwrap().to_owned());
    stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.change_settings(
                |raw| {
                    super::super::queue::hold(
                        crate::model::settings::list_of(raw, "queuedMessages"),
                        &[id],
                    )
                },
                cx,
            );
        });
    });
    settle(stand.cx);
    assert_eq!(stand.app.settings()["queuedMessages"][0], held);
    assert_eq!((stand.text(), stand.waiting().len()), (String::new(), 1));
    stand.go(of("rocks"));
    assert_eq!((stand.text(), stand.queued().len()), ("As here".into(), 0));
    assert!(stand.shows("attached"));
}

/// Codex brings its sub-agents nothing of their user's, and ends none of them alone.
#[gpui_kit::test]
fn one_of_codex_is_reached_through_its_chat(cx: &mut TestAppContext) {
    let mut stand = at_work(codex(), json!({}), cx);
    assert_eq!(stand.hint(), "Message it through its chat");
    assert_eq!(stand.button(), ("Send", false));
    stand.fill("What of the gusts?");
    stand.press("enter");
    assert!(stand.told_to_it().is_empty());
    let steered = stand.app.asked("steer_run");
    // Its agent hears by what Codex knows it, for several may have one name.
    assert_eq!(steered[0]["input"]["about"]["agentId"], "wind");
    // A reply keeps nothing it was told that begins with a slash, so that waits for its end.
    stand.fill("/tmp/log has it");
    stand.press("enter");
    assert_eq!(stand.app.asked("steer_run").len(), 1);
    let queued = &stand.app.settings()["queuedMessages"][0];
    assert_eq!(
        (&queued["text"], &queued["about"]["id"]),
        (&json!("/tmp/log has it"), &json!("wind"))
    );
    assert_eq!(stand.waiting(), ["With its chat: /tmp/log has it"]);
    // Nor what begins with a mark nobody sees, as some programs copy one along.
    stand.fill("\u{feff}/tmp/log has it");
    stand.press("enter");
    assert_eq!(stand.app.asked("steer_run").len(), 1);
    assert_eq!(stand.waiting().len(), 2);
}

/// The same words for another are another message, also where the answer to the first was lost.
#[gpui_kit::test]
fn two_of_codex_told_the_same_are_told_it_each(cx: &mut TestAppContext) {
    let mut stand = at_work(codex(), json!({}), cx);
    stand
        .app
        .answers("steer_run", |_| Err("The connection was lost.".into()));
    stand.fill("Stop");
    stand.press("enter");
    stand.press("enter");
    stand.go(of("rocks"));
    stand.fill("Stop");
    stand.press("enter");
    // Back at the first it is still that one's, whatever went to another since, and arrived.
    stand.app.answers("steer_run", |_| Ok(Value::Null));
    stand.press("enter");
    assert_eq!(stand.text(), "");
    stand.go(of("wind"));
    stand.press("enter");
    let asked = stand.app.asked("steer_run");
    let ids: Vec<_> = asked.iter().map(|own| &own["input"]["id"]).collect();
    let same = [ids[0], ids[0], ids[2], ids[2], ids[0]];
    assert_eq!(ids, same, "each goes again as the one it was");
    assert_ne!(ids[0], ids[2]);
    // It arrived by then, so that once more is another message.
    stand.fill("Stop");
    stand.press("enter");
    let last = stand.app.asked("steer_run").pop().unwrap();
    assert!(!ids.contains(&&last["input"]["id"]));
}

/// A chat and its fork have their sub-agents by the same names, and neither knows what the other was told.
#[gpui_kit::test]
fn one_of_a_fork_is_told_what_is_its_own(cx: &mut TestAppContext) {
    let agents = || json!([wind("running", json!({}))]);
    let mut fork = tides(codex(), "running", agents());
    fork["id"] = TWO.into();
    fork["messages"][1]["runId"] = "fork".into();
    let chats = vec![tides(codex(), "running", agents()), fork];
    let lost = |app: &Staged| app.answers("steer_run", |_| Err("The connection was lost.".into()));
    let mut stand = open_with(workspace(chats), of("wind"), lost, cx);
    stand.fill("Stop");
    stand.press("enter");
    stand.app.answers("steer_run", |_| Ok(Value::Null));
    stand.go(Place::Agent {
        chat: TWO.into(),
        id: "wind".into(),
    });
    stand.fill("Stop");
    stand.press("enter");
    stand.go(of("wind"));
    stand.press("enter");
    let asked = stand.app.asked("steer_run");
    let went = asked.iter().map(|own| (&own["runId"], &own["input"]["id"]));
    let [first, other, again] = went.collect::<Vec<_>>()[..] else {
        panic!("{asked:?}");
    };
    assert_eq!((first.0, other.0), (&json!(RUN), &json!("fork")));
    assert_eq!(first, again);
    assert_ne!(first.1, other.1);
}

/// Each box has its own words on their way, and none of them goes twice.
#[gpui_kit::test]
fn each_box_sends_its_own_words_once(cx: &mut TestAppContext) {
    let agents = json!([
        wind("running", json!({})),
        agent("rocks", "Rocks", "running", json!({}))
    ]);
    let chats = vec![tides(claude(), "running", agents)];
    let mut stand = open_with(
        workspace(chats),
        of("wind"),
        |app| app.holds("tell_sub_agent"),
        cx,
    );
    for id in ["wind", "rocks"] {
        stand.go(of(id));
        stand.fill("Stop");
        stand.press("enter");
    }
    // Back at the first, its words are still on their way.
    stand.go(of("wind"));
    assert_eq!(
        (stand.text(), stand.button()),
        ("Stop".into(), ("Send", false))
    );
    stand.press("enter");
    let told = stand.told_to_it();
    assert_eq!(
        (told.len(), &told[0]["agent"], &told[1]["agent"]),
        (2, &json!("agent-wind"), &json!("agent-rocks"))
    );
    // One that is lost goes again as the same, whatever went from another box since.
    stand
        .app
        .release("tell_sub_agent", Err("The connection was lost.".into()));
    settle(stand.cx);
    assert_eq!(stand.text(), "Stop");
    stand.press("enter");
    let again = &stand.told_to_it()[2]["words"]["id"];
    assert_eq!(*again, told[0]["words"]["id"]);
    assert_ne!(*again, told[1]["words"]["id"]);
    stand.app.release("tell_sub_agent", Ok(Value::Null));
    settle(stand.cx);
    stand.go(of("rocks"));
    assert_eq!(stand.text(), "");
}

/// What comes back is in the box, and saved there, before its computer lets go of it, so that no lost answer takes it.
#[gpui_kit::test]
fn what_comes_back_is_never_only_on_its_way(cx: &mut TestAppContext) {
    let mut told = unread("a", "What of the gusts?");
    told["images"] = a_picture();
    let mut stand = at_work(claude(), json!({ "told": [told] }), cx);
    stand.app.holds("save_drafts");
    stand.click("told/a/back");
    assert_eq!(stand.text(), "What of the gusts?");
    assert!(
        stand.app.asked("take_back_told").is_empty(),
        "it is yet to be saved"
    );
    stand
        .app
        .answers("take_back_told", |_| Err("The connection was lost.".into()));
    stand.app.release("save_drafts", Ok(Value::Null));
    settle(stand.cx);
    assert_eq!(stand.app.asked("take_back_told").len(), 1);
    let lost = Some("The connection was lost.");
    assert_eq!(
        (stand.text(), stand.notice().as_deref()),
        ("What of the gusts?".into(), lost)
    );
    // Asked once more it is there once, also where the answer that was lost had taken it back.
    let gone = "This was taken back already.";
    stand
        .app
        .answers("take_back_told", move |_| Err(gone.to_owned()));
    stand.click("told/a/back");
    while stand.app.asked("take_back_told").len() < 2 {
        stand.app.release("save_drafts", Ok(Value::Null));
        settle(stand.cx);
    }
    assert_eq!(
        (stand.text(), stand.notice(), stand.pictures()),
        ("What of the gusts?".into(), None, 1)
    );
}

/// Words that are taken back before their sender heard that they arrived are their user's again, whichever answer
/// comes first.
#[gpui_kit::test]
fn what_is_taken_back_on_its_way_stays(cx: &mut TestAppContext) {
    let (sent, back) = ("tell_sub_agent", "take_back_told");
    let read = || Err("It has read this already.".to_owned());
    let ok = || Ok(Value::Null);
    for (order, stays) in [
        ([(back, ok()), (sent, ok())], "Stop"),
        ([(sent, ok()), (back, ok())], "Stop"),
        ([(sent, ok()), (back, read())], ""),
        ([(back, read()), (sent, ok())], ""),
    ] {
        let cx = &mut TestAppContext::single();
        let mut stand = at_work(claude(), json!({}), cx);
        stand.app.holds(sent);
        stand.app.holds(back);
        stand.fill("Stop");
        stand.press("enter");
        let id = stand.told_to_it()[0]["words"]["id"].clone();
        let id = id.as_str().unwrap().to_owned();
        stand.records(wind("running", json!({ "told": [unread(&id, "Stop")] })), 2);
        stand.click(&format!("told/{id}/back"));
        assert_eq!(stand.text(), "Stop");
        for (name, answer) in order {
            stand.app.release(name, answer);
            settle(stand.cx);
        }
        assert_eq!(stand.text(), stays);
        assert_eq!(
            stand.button().0,
            if stays.is_empty() { "Stop" } else { "Send" }
        );
    }
    let _ = cx;
}

/// It may be known that they were read before it is known that they do not come back.
#[gpui_kit::test]
fn what_was_read_goes_nowhere_while_it_comes_back(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({ "told": [unread("a", "red")] }), cx);
    stand.app.holds("take_back_told");
    stand.click("told/a/back");
    let mut own = unread("a", "red");
    (own["after"], own["said"]) = (0.into(), 0.into());
    stand.records(wind("running", json!({ "told": [own] })), 2);
    assert!(stand.waiting().is_empty());
    assert_eq!(stand.button(), ("Send", false));
    stand.press("enter");
    assert!(stand.told_to_it().is_empty());
    // What is written for another goes meanwhile.
    stand.go(of("rocks"));
    stand.fill("Look at the basalt too.");
    assert_eq!(stand.button(), ("Send", true));
    stand.go(of("wind"));
    let read = Err("It has read this already.".into());
    stand.app.release("take_back_told", read);
    settle(stand.cx);
    assert_eq!(stand.text(), "");
}

/// Of two that come back at once each is taken out again alone, wherever it stands by then.
#[gpui_kit::test]
fn each_of_two_leaves_by_itself(cx: &mut TestAppContext) {
    let told = json!([unread("a", "red"), unread("b", "blue\n\nand green")]);
    let mut stand = at_work(claude(), json!({ "told": told }), cx);
    // What its user wrote that says the same is not it, a line of theirs or a paragraph.
    let own = "written\nred\nblue\n\nred";
    stand.fill(own);
    stand.app.holds("take_back_told");
    stand.click("told/b/back");
    stand.click("told/a/back");
    let all = format!("red\n\nblue\n\nand green\n\n{own}");
    assert_eq!(stand.text(), all);
    let read = || Err("It has read this already.".into());
    stand.app.release("take_back_told", read());
    settle(stand.cx);
    assert_eq!(stand.text(), format!("red\n\n{own}"));
    let went_on = format!("red today\n\n{own}");
    stand.fill(&went_on);
    stand.app.release("take_back_told", read());
    settle(stand.cx);
    assert_eq!(stand.text(), went_on);
}

/// What was read, or somebody else took back, is taken out of the box again, and what was written there since stays.
#[gpui_kit::test]
fn what_did_not_come_back_is_no_draft(cx: &mut TestAppContext) {
    for why in ["It has read this already.", "This was taken back already."] {
        let cx = &mut TestAppContext::single();
        let told = json!([unread("a", "red")]);
        let mut stand = at_work(claude(), json!({ "told": told }), cx);
        // A word that has it is not it.
        stand.fill("hundred");
        stand.app.holds("take_back_told");
        stand.click("told/a/back");
        assert_eq!(stand.text(), "red\n\nhundred");
        // Nothing of it goes while that is open.
        assert_eq!(stand.button(), ("Send", false));
        stand.press("enter");
        assert!(stand.told_to_it().is_empty());
        stand.fill("red\n\nhundred and one");
        stand.app.release("take_back_told", Err(why.into()));
        settle(stand.cx);
        assert_eq!(
            (stand.text(), stand.notice().as_deref()),
            ("hundred and one".into(), Some(why))
        );
        assert_eq!(stand.button(), ("Send", true));
    }
    let _ = cx;
}

/// So are its pictures, and whoever left its page hears of it all the same. What its user went on with stays.
#[gpui_kit::test]
fn what_did_not_come_back_leaves_nothing_behind(cx: &mut TestAppContext) {
    let read = "It has read this already.";
    let (mut own, mut seen) = (unread("a", "red"), unread("c", ""));
    own["images"] = a_picture();
    seen["images"] = a_picture();
    let told = json!([own, unread("b", "blue"), seen]);
    let mut stand = at_work(claude(), json!({ "told": told }), cx);
    stand.app.holds("take_back_told");
    stand.click("told/a/back");
    assert_eq!(stand.pictures(), 1);
    stand.chat(TWO);
    stand.app.release("take_back_told", Err(read.into()));
    settle(stand.cx);
    assert_eq!(
        (stand.told().as_deref(), stand.notice()),
        (Some(read), None)
    );
    stand.go(of("wind"));
    assert_eq!((stand.text(), stand.pictures()), (String::new(), 0));
    stand.click("told/b/back");
    stand.fill("blue as the sea");
    stand.app.release("take_back_told", Err(read.into()));
    settle(stand.cx);
    assert_eq!(stand.text(), "blue as the sea");
    // One without a word leaves what is written, and a picture of the same name that its user attached.
    stand.attaches();
    stand.click("told/c/back");
    assert_eq!(stand.pictures(), 2);
    stand.app.release("take_back_told", Err(read.into()));
    settle(stand.cx);
    let left = (stand.text(), stand.pictures());
    assert_eq!(left, ("blue as the sea".into(), 1));
}

/// What is in the box only in part, since its user took something out meanwhile, comes back whole.
#[gpui_kit::test]
fn what_is_not_all_there_comes_back(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    let lost = "The connection was lost.";
    stand
        .app
        .answers("tell_sub_agent", move |_| Err(lost.to_owned()));
    for shade in [40, 90, 140] {
        let picture = Source::Pasted(gpui_kit::ImageFormat::Png, png(4, 4, shade));
        stand.composer.update(stand.cx, |composer, cx| {
            composer.attach(vec![picture], cx);
        });
        settle(stand.cx);
    }
    stand.fill("As here");
    stand.press("enter");
    let mut words = stand.told_to_it()[0]["words"].clone();
    words["at"] = "2026-12-22T11:59:00.000Z".into();
    let picture = words["images"][1]["id"].as_str().unwrap().to_owned();
    stand.click(&format!("attached/{picture}/remove"));
    assert_eq!(stand.pictures(), 2);
    // It had arrived all the same.
    let id = words["id"].as_str().unwrap().to_owned();
    stand.records(wind("running", json!({ "told": [words] })), 2);
    stand.click(&format!("told/{id}/back"));
    let own = stand.composer.read_with(stand.cx, |composer, _| {
        let images = composer.content.images.iter();
        images
            .map(|own| (own.id.to_string(), own.hash.to_string()))
            .collect::<Vec<_>>()
    });
    // In the order they had, and those that were there as they are.
    let sent = |at: usize, name: &str| words["images"][at][name].as_str().unwrap().to_owned();
    let hashes: Vec<_> = own.iter().map(|(_, hash)| hash.clone()).collect();
    assert_eq!(hashes, [0, 1, 2].map(|at| sent(at, "hash")));
    assert_eq!((&own[0].0, &own[2].0), (&sent(0, "id"), &sent(2, "id")));
    assert_eq!(stand.text(), "As here");
    assert_eq!(stand.app.asked("take_back_told").len(), 1);
}

/// What was taken back, though nobody heard so, and goes once more leaves the box as anything does that arrived.
#[gpui_kit::test]
fn what_goes_again_after_all_leaves_the_box(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    let lost = || Err("The connection was lost.".to_owned());
    stand.app.answers("tell_sub_agent", move |_| lost());
    stand.app.answers("take_back_told", move |_| lost());
    // A space at its end stays in the box, and is no part of the words.
    stand.fill("Stop ");
    stand.press("enter");
    let id = stand.told_to_it()[0]["words"]["id"].clone();
    let own = unread(id.as_str().unwrap(), "Stop");
    stand.records(wind("running", json!({ "told": [own] })), 2);
    stand.click(&format!("told/{}/back", id.as_str().unwrap()));
    assert_eq!(stand.text().trim(), "Stop", "it is there once");
    // It goes once more without an answer, and comes back again: its computer let go of it long ago, and it is
    // nowhere but here.
    stand.press("enter");
    let gone = "This was taken back already.";
    stand
        .app
        .answers("take_back_told", move |_| Err(gone.to_owned()));
    stand.click(&format!("told/{}/back", id.as_str().unwrap()));
    assert_eq!((stand.text(), stand.notice()), ("Stop".into(), None));
    stand.app.answers("tell_sub_agent", |_| Ok(Value::Null));
    stand.press("enter");
    assert_eq!(stand.told_to_it().len(), 3);
    assert_eq!(stand.text(), "");
}

/// A moment after the start the box is yet to be read: nothing comes into it that could not be saved there.
#[gpui_kit::test]
fn nothing_comes_back_into_a_box_that_is_yet_to_be_read(cx: &mut TestAppContext) {
    let agents = json!([wind("running", json!({ "told": [unread("a", "red")] }))]);
    let answers = |app: &Staged| {
        app.holds("load_drafts");
        app.answers("take_back_told", |_| Ok(Value::Null));
    };
    let chats = vec![tides(claude(), "running", agents)];
    let mut stand = open_with(workspace(chats), of("wind"), answers, cx);
    stand.click("told/a/back");
    assert_eq!(stand.text(), "");
    assert!(stand.app.asked("take_back_told").is_empty());
    stand.app.goes_on("load_drafts");
    settle(stand.cx);
    stand.click("told/a/back");
    assert_eq!(stand.text(), "red");
    assert_eq!(stand.app.asked("take_back_told").len(), 1);
}

/// Nothing lets go of what the box cannot have whole, or could not save.
#[gpui_kit::test]
fn what_the_box_cannot_keep_stays_where_it_is(cx: &mut TestAppContext) {
    let mut seen = unread("b", "As here");
    seen["images"] = a_picture();
    let told = json!([unread("a", "What of the gusts?"), seen]);
    let mut stand = at_work(claude(), json!({ "told": told }), cx);
    let lost = "The disk is full.";
    stand.app.answers("save_drafts", move |_| Err(lost.into()));
    stand.click("told/a/back");
    assert_eq!(stand.text(), "What of the gusts?");
    assert!(stand.app.asked("take_back_told").is_empty());
    assert_eq!(stand.waiting().len(), 2);
    stand.app.answers("save_drafts", |_| Ok(Value::Null));
    // Another text that has the same letters is not it. Nobody was asked for it yet, so that somebody else had it
    // back meanwhile takes it out again.
    stand.fill("What of the gusts? And the calm?");
    let gone = "This was taken back already.";
    stand
        .app
        .answers("take_back_told", move |_| Err(gone.to_owned()));
    stand.click("told/a/back");
    let left = (stand.text(), stand.notice());
    let stays = "What of the gusts? And the calm?".to_owned();
    assert_eq!(left, (stays, Some(gone.to_owned())));
    assert_eq!(stand.app.asked("take_back_told").len(), 1);
    stand.fill("");
    stand
        .app
        .answers("read_chat_image", |_| Err("It is gone.".into()));
    stand.click("told/b/back");
    let says = "1 image of the message could not be read.";
    assert_eq!(
        (stand.text(), stand.notice().as_deref()),
        (String::new(), Some(says))
    );
    assert_eq!(stand.app.asked("take_back_told").len(), 1);
}

/// Whether the box was saved says the save that has the words, and none before it whose pictures took longer.
#[gpui_kit::test]
fn what_an_earlier_save_came_to_says_nothing_of_a_later_one(cx: &mut TestAppContext) {
    let full = || Err::<Value, _>("The disk is full.".to_owned());
    for kept in [false, true] {
        let cx = &mut TestAppContext::single();
        let told = json!([unread("a", "What of the gusts?")]);
        let mut stand = at_work(claude(), json!({ "told": told }), cx);
        stand.app.holds("store_chat_image");
        stand.attaches();
        stand.cx.update(|_, cx| {
            let drafts = crate::composer::drafts::Drafts::of(cx);
            drafts.update(cx, |drafts, cx| drop(drafts.save(cx)));
        });
        settle(stand.cx);
        let picture = stand.app.asked("store_chat_image")[0].clone();
        assert!(picture["hash"].is_string(), "{picture}");
        let own = stand.composer.read_with(stand.cx, |composer, _| {
            composer.content.images[0].id.to_string()
        });
        stand.click(&format!("attached/{own}/remove"));
        let answer = move |_: &Value| if kept { Ok(Value::Null) } else { full() };
        stand.app.answers("save_drafts", answer);
        stand.click("told/a/back");
        assert!(stand.app.asked("take_back_told").is_empty());
        // The other way around it is of the picture.
        let earlier = if kept { full() } else { Ok(picture) };
        stand.app.release("store_chat_image", earlier);
        settle(stand.cx);
        let asked = stand.app.asked("take_back_told").len();
        assert_eq!(asked, usize::from(kept));
        assert_eq!(stand.text(), "What of the gusts?");
    }
    let _ = cx;
}

/// What was taken back and is written again is another message, though the answer to the first was lost.
#[gpui_kit::test]
fn what_was_taken_back_goes_again_as_another(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    let lost = "The connection was lost.";
    stand
        .app
        .answers("tell_sub_agent", move |_| Err(lost.to_owned()));
    stand.fill("Stop");
    stand.press("enter");
    let id = stand.told_to_it()[0]["words"]["id"].clone();
    // It had arrived, as its record says a moment later.
    let words = unread(id.as_str().unwrap(), "Stop");
    stand.records(wind("running", json!({ "told": [words] })), 2);
    stand.click(&format!("told/{}/back", id.as_str().unwrap()));
    assert_eq!(stand.text(), "Stop", "it is there once");
    assert_eq!(stand.app.asked("take_back_told")[0]["id"], id);
    stand.records(wind("running", json!({})), 3);
    stand.app.answers("tell_sub_agent", |_| Ok(Value::Null));
    stand.press("enter");
    assert_ne!(stand.told_to_it()[1]["words"]["id"], id);
    assert_eq!(stand.text(), "");
}

/// What goes to its chat stays the draft of its own box until that is saved there, and none of its chat's.
#[gpui_kit::test]
fn what_is_on_its_way_is_kept_as_its_own(cx: &mut TestAppContext) {
    let over = wind("complete", json!({ "result": "Calm." }));
    let chats = vec![tides(claude(), "complete", json!([over]))];
    let mut stand = open_with(
        workspace(chats),
        of("wind"),
        |app| app.holds("send_message"),
        cx,
    );
    stand.fill("Look once more");
    stand.press("enter");
    assert_eq!(
        (stand.text(), stand.saved()),
        (String::new(), vec!["Look once more".to_owned()])
    );
    let kept = stand.app.asked("save_drafts").pop().unwrap();
    let key = format!("agent:{ONE}/wind");
    assert_eq!(kept["drafts"]["drafts"][0]["key"], key);
}

/// What one never read before it was woken again can still be taken back, from the reply that has it.
#[gpui_kit::test]
fn what_an_earlier_reply_left_unread_comes_back_too(cx: &mut TestAppContext) {
    let mut chat = tides(
        claude(),
        "running",
        json!([wind(
            "running",
            json!({ "told": [unread("b", "And of the calm?")] })
        )]),
    );
    let over = wind(
        "cancelled",
        json!({ "told": [unread("a", "What of the gusts?")] }),
    );
    let before = json!({ "status": "cancelled", "runId": "before",
        "blocks": [activity(crew("claude", json!([over]), 1))], "settings": claude() });
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.insert(1, message("before", "assistant", "", before));
    messages.insert(2, message("again", "user", "Go on", json!({})));
    let answers = |app: &Staged| app.answers("take_back_told", |_| Ok(Value::Null));
    let mut stand = open_with(workspace(vec![chat]), of("wind"), answers, cx);
    assert_eq!(
        stand.waiting(),
        [
            "Not read: What of the gusts?",
            "After this step: And of the calm?"
        ]
    );
    stand.click("told/a/back");
    assert_eq!(stand.app.asked("take_back_told")[0]["runId"], "before");
    assert_eq!(stand.text(), "What of the gusts?");
}

/// What waits in its chat comes back into the box it was written in, whoever shows then: that of the sub-agent, and
/// never that of its chat, whose agent would take it for its own.
#[gpui_kit::test]
fn what_waits_in_its_chat_comes_back_to_its_page(cx: &mut TestAppContext) {
    let queued = |id: &str, held: bool, images: Value| {
        json!({ "id": id, "conversationId": ONE, "text": format!("From {id}"), "from": HERE, "held": held,
            "at": "2026-12-22T09:00:01.000Z", "images": images,
            "about": { "id": "rocks", "name": "Rocks", "agentId": "agent-rocks" } })
    };
    let agents = json!([
        wind("running", json!({})),
        agent("rocks", "Rocks", "complete", json!({}))
    ]);
    let mut all = workspace(vec![tides(claude(), "running", agents)]);
    all["queuedMessages"] = json!([queued("q1", false, json!([]))]);
    let mut stand = open(all.clone(), at(ONE), cx);
    stand.fill("Unsent in the chat");
    // The up key takes back what is the chat's own alone.
    stand.fill("");
    stand.click("message");
    stand.press("up");
    assert_eq!((stand.text(), stand.queued().len()), (String::new(), 1));
    stand.fill("Unsent in the chat");
    stand.click("queued/q1/back");
    assert_eq!(
        (stand.place(), stand.text()),
        (of("rocks"), "From q1".into())
    );
    assert!(stand.queued().is_empty());
    stand.chat(ONE);
    assert_eq!(stand.text(), "Unsent in the chat");
}

/// One whose pictures are still read as its page is left comes back there all the same.
#[gpui_kit::test]
fn what_comes_back_by_itself_finds_its_box(cx: &mut TestAppContext) {
    let picture = json!([{ "id": "p", "name": "map.png", "mediaType": "image/png", "hash": "f".repeat(64), "bytes": 40 }]);
    let agents = json!([agent("rocks", "Rocks", "complete", json!({}))]);
    let mut all = workspace(vec![tides(claude(), "cancelled", agents)]);
    all["queuedMessages"] = json!([{ "id": "q", "conversationId": ONE, "text": "As here", "from": HERE, "held": true,
        "at": "2026-12-22T09:00:01.000Z", "images": picture,
        "about": { "id": "rocks", "name": "Rocks", "agentId": "agent-rocks" } }]);
    let mut stand = open_with(all, at(ONE), |app| app.holds("read_chat_image"), cx);
    assert_eq!(
        stand.queued().len(),
        1,
        "it is no message of the chat's own"
    );
    stand.go(of("rocks"));
    stand.chat(ONE);
    stand
        .app
        .release("read_chat_image", Ok(json!(png(4, 4, 40))));
    settle(stand.cx);
    assert_eq!((stand.text(), stand.queued().len()), (String::new(), 0));
    stand.go(of("rocks"));
    assert_eq!(stand.text(), "As here");
}

/// The page of a sub-agent that is over, whose chat the laptop runs: its app says so much of itself, and the
/// chat's reply stands so.
fn on_the_laptop<'a>(says: Value, status: &str, cx: &'a mut TestAppContext) -> Stand<'a> {
    let agents = json!([agent("rocks", "Rocks", "complete", json!({}))]);
    let blocks = json!([activity(crew("codex", agents, 1))]);
    let reply = json!({ "blocks": blocks, "status": status, "runId": RUN });
    let mut all = with_laptop(vec![on_laptop(ONE, reply)]);
    let laptop = &mut all["accounts"]["presence"][0];
    let says = says.as_object().unwrap().clone();
    laptop.as_object_mut().unwrap().extend(says);
    all["answers"]["relay_resume"] = "https://relay.example".into();
    all["answers"]["relay_sync"] = json!({ "left": 0 });
    let stand = open(all, of("rocks"), cx);
    stand.cx.update(|_, cx| crate::composer::follow_queues(cx));
    settle(stand.cx);
    stand
}

/// A computer whose app knows no sub-agents would give what is written to one to its chat's agent as its own, so
/// nothing goes there.
#[gpui_kit::test]
fn nothing_goes_to_a_computer_that_would_mistake_it(cx: &mut TestAppContext) {
    let tells = |stand: &mut Stand| {
        let read = crate::testing::reads(stand.cx).into_iter();
        let mut lines = read.filter(|line| line.contains("Update Agent Studio"));
        lines.next()
    };
    let mut stand = on_the_laptop(json!({}), "complete", cx);
    stand.fill("Look once more");
    assert_eq!(stand.button(), ("Send", false));
    let why = "Update Agent Studio on Laptop to write to its sub-agents.";
    assert!(tells(&mut stand).unwrap().contains(why));
    stand.press("enter");
    assert!(stand.sent().is_empty() && stand.queued().is_empty());
    assert_eq!(stand.text(), "Look once more");
    // Its chat takes what is its own as ever.
    stand.chat(ONE);
    stand.fill("Go on");
    assert_eq!(stand.button(), ("Send", true));
    assert_eq!(tells(&mut stand), None);
    // Nor does it go behind a reply of one that is offline, for it to take as it comes back.
    for status in ["complete", "running"] {
        let cx = &mut TestAppContext::single();
        let mut away = on_the_laptop(json!({ "online": false }), status, cx);
        away.fill("Look once more");
        assert_eq!(away.button(), ("Send", false), "{status}");
        away.press("enter");
        assert_eq!(away.text(), "Look once more");
        assert!(away.queued().is_empty() && away.app.asked("steer_run").is_empty());
        assert_eq!(tells(&mut away), None, "that it is offline is told");
    }
}

/// Nor does what failed there before, as one tries that again.
#[gpui_kit::test]
fn trying_again_goes_nowhere_it_would_be_mistaken(cx: &mut TestAppContext) {
    for (knows, sent) in [(false, 0), (true, 1)] {
        let cx = &mut TestAppContext::single();
        let mut failed = on_laptop(ONE, json!({ "status": "error", "error": "No" }));
        failed["messages"][0]["about"] = json!({ "id": "rocks", "name": "Rocks" });
        let mut all = with_laptop(vec![failed]);
        all["accounts"]["presence"][0]["subAgents"] = knows.into();
        all["answers"]["relay_resume"] = "https://relay.example".into();
        all["answers"]["relay_sync"] = json!({ "left": 0 });
        let mut stand = open(all, at(ONE), cx);
        stand.cx.update(|_, cx| crate::composer::follow_queues(cx));
        settle(stand.cx);
        stand
            .cx
            .update(|_, cx| crate::composer::retry(&ONE.into(), cx));
        settle(stand.cx);
        assert_eq!(stand.sent().len(), sent, "{knows}");
        let why = "Update Agent Studio on Laptop to write to its sub-agents.";
        assert_eq!(stand.told().as_deref() == Some(why), !knows);
    }
    let _ = cx;
}

/// One that knows them takes it.
#[gpui_kit::test]
fn a_computer_that_knows_sub_agents_takes_what_is_for_one(cx: &mut TestAppContext) {
    let mut stand = on_the_laptop(json!({ "subAgents": true }), "complete", cx);
    stand.fill("Look once more");
    assert_eq!(stand.button(), ("Send", true));
    let read = crate::testing::reads(stand.cx);
    assert!(!read.iter().any(|line| line.contains("Update Agent Studio")));
}

/// Each has a box of its own, on this device, and what is attached to it goes along.
#[gpui_kit::test]
fn each_keeps_what_is_written_to_it(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    stand.fill("For the wind");
    stand.go(of("rocks"));
    assert_eq!(stand.text(), "");
    stand.fill("For the rocks");
    stand.chat(ONE);
    assert_eq!(stand.text(), "");
    stand.fill("For the chat");
    stand.go(of("wind"));
    assert_eq!(stand.text(), "For the wind");
    stand.go(of("rocks"));
    assert_eq!(stand.text(), "For the rocks");
    assert_eq!(
        stand.saved(),
        ["For the chat", "For the rocks", "For the wind"]
    );
    stand.attaches();
    stand.go(of("wind"));
    assert!(!stand.shows("attached"));
    stand.attaches();
    stand.press("enter");
    let told = &stand.told_to_it()[0]["words"];
    assert_eq!(told["images"].as_array().unwrap().len(), 1);
    assert!(!stand.shows("attached"));
    // They go with their chat.
    stand.go(Place::Now);
    stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.remove_chats(&[ONE.into()], cx)
        });
    });
    assert_eq!(stand.saved(), Vec::<String>::new());
}

/// A sub-agent takes no command, reads no mention, and does as the agent of its chat has it.
#[gpui_kit::test]
fn it_takes_words_and_pictures_and_nothing_else(cx: &mut TestAppContext) {
    let mut stand = at_work(claude(), json!({}), cx);
    // Of the buttons its user has beside + it has those there is something for.
    stand.cx.update(|_, cx| {
        crate::look::change(cx, |own| {
            let all = [
                "templates",
                "plus",
                "mode",
                "attach",
                "fast",
                "compare",
                "branch",
            ];
            own.tools = all.map(Into::into).to_vec();
        });
    });
    settle(stand.cx);
    for (tool, there) in [
        ("plus", true),
        ("templates", true),
        ("attach", true),
        ("mode", false),
        ("fast", false),
        ("compare", false),
        ("branch", false),
        ("steer", false),
    ] {
        assert_eq!(stand.shows(tool), there, "{tool}");
    }
    stand.click("message");
    stand.types("/");
    assert_eq!(stand.options(), None);
    stand.fill("@src");
    assert_eq!(stand.options(), None);
    stand.click("message");
    stand.press("shift-tab");
    assert!(
        !stand
            .cx
            .update(|_, cx| cx.model().next.read(cx).settings(cx).plans())
    );
    stand.click("plus");
    let entries = crate::testing::places("menu/", stand.cx);
    let entries: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(entries, ["menu/Images", "menu/Templates"]);
    stand.press("escape");
    // Who answers there is its chat's to choose.
    stand.cx.update(|_, cx| crate::composer::pick_account(cx));
    settle(stand.cx);
    let open = stand.cx.update(|_, cx| crate::kit::open_menu(cx).is_some());
    assert!(!open);
}

/// Until its chat told of it nothing goes to it, and its box holds what was written there all the same.
#[gpui_kit::test]
fn its_box_is_there_before_its_chat_is_read(cx: &mut TestAppContext) {
    let whole = tides(claude(), "complete", json!([wind("complete", json!({}))]));
    let others = ["c0", "c1", "c2", "c3", "c4"].map(|id| chat(id, "Other", claude(), json!({})));
    let chats = [others.to_vec(), vec![whole]].concat();
    let draft = |key: String, text: &str| {
        json!({ "key": key, "text": text,
        "updatedAt": 1_790_000_000_000_i64 })
    };
    let drafts = json!({ "version": 1, "drafts": [draft(format!("agent:{ONE}/wind"), "For the wind"),
        draft("chat:c0".into(), "For the other")] });
    let answers = |app: &Staged| app.answers("load_drafts", move |_| Ok(drafts.clone()));
    let mut stand = open_with(workspace(chats), at("c0"), answers, cx);
    assert_eq!(stand.text(), "For the other");
    // The window holds the few whole that were shown last.
    stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let shown = workspace.held("c0").unwrap();
            workspace.shown(&shown, cx);
            assert!(workspace.held(ONE).is_none());
        });
    });
    stand.app.holds("adopt_chats");
    stand.go(of("wind"));
    assert_eq!(
        (stand.text(), stand.hint()),
        ("For the wind".into(), "Message")
    );
    assert_eq!(stand.button(), ("Send", false));
    stand.press("enter");
    assert!(stand.told_to_it().is_empty() && stand.sent().is_empty());
    stand.app.goes_on("adopt_chats");
    settle(stand.cx);
    assert_eq!(
        (stand.hint(), stand.button()),
        ("Wake it up through its chat", ("Send", true))
    );
}

/// One that ends as its user writes keeps the words, which go through its chat from then on.
#[gpui_kit::test]
fn one_that_ends_meanwhile_leaves_what_is_written(cx: &mut TestAppContext) {
    let told = json!([unread("a", "What of the gusts?")]);
    let mut stand = at_work(claude(), json!({ "told": told }), cx);
    stand.fill("Look at the coast.");
    stand.records(
        wind("complete", json!({ "result": "Calm.", "told": told })),
        2,
    );
    assert_eq!(stand.text(), "Look at the coast.");
    assert_eq!(stand.hint(), "Wake it up through its chat");
    // What it never read says so, and can still be taken back.
    assert_eq!(stand.waiting(), ["Not read: What of the gusts?"]);
    stand.click("told/a/back");
    assert_eq!(stand.text(), "What of the gusts?\n\nLook at the coast.");
    stand.press("enter");
    let steered = &stand.app.asked("steer_run")[0]["input"];
    assert_eq!(steered["text"], "What of the gusts?\n\nLook at the coast.");
}
