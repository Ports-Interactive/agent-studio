//! What a reader does with what is beside a chat: a sub-agent's conversation, a page an agent made, and
//! the cards that open them.
use super::*;

fn agents() -> Value {
    let message = |id: &str, text: &str| json!({ "id": id, "text": text, "complete": true });
    json!([{
        "id": "reply", "role": "assistant", "status": "complete", "createdAt": "",
        "runId": "00000000-0000-4000-8000-0000000000c1",
        "blocks": [{ "type": "activity", "text": "Sub-agents", "tool": {
            "id": "claude:agents", "name": "Sub-agents", "category": "agent", "revision": 1,
            "status": "complete", "agents": [
                { "id": "reader", "name": "Explore the auth flow", "status": "complete",
                    "model": "claude-sonnet-5-5", "reasoning": "high",
                    "task": "Find where sessions are created.",
                    "messages": [message("m1", "Looking for it.")],
                    "result": "Sessions live in session.ts." },
                { "id": "checker", "name": "Verify the expiry", "status": "complete",
                    "parentId": "reader", "task": "Confirm the timeout." },
            ],
        } }],
    }])
}

fn agent(id: &str) -> Beside {
    Beside::Subagent {
        message: "reply".into(),
        agent: id.to_owned().into(),
    }
}

#[gpui_kit::test]
fn a_sub_agents_conversation_opens_beside_its_chat(cx: &mut TestAppContext) {
    let mut window = open(agents(), cx);
    let is_marked = |id: &str, window: &mut Desk| {
        let what = agent(id);
        window.cx.update(|_, cx| is_open("first", &what, cx))
    };
    window.opens(agent("reader"));
    for text in [
        "Explore the auth flow",
        "Sonnet 5.5",
        "Find where sessions are created.",
    ] {
        window.is_seen(text);
    }
    window.is_seen("Sessions live in session.ts.");
    window.is_told("a sub-agent's conversation");
    assert!(is_marked("reader", &mut window));
    // Another shows in the same place, and says who delegated it and that nothing came of it.
    window.opens(agent("checker"));
    window.is_seen("Verify the expiry");
    window.is_seen("Explore the auth flow");
    window.is_told("one that said nothing");
    assert!(!is_marked("reader", &mut window));
    assert!(is_marked("checker", &mut window));
    window.click("panel/back");
    assert!(!is_marked("checker", &mut window));
}

/// A conversation opens again where its reader left it, after others too.
#[gpui_kit::test]
fn a_conversation_opens_again_where_it_was(cx: &mut TestAppContext) {
    let mut messages = agents();
    let own = &mut messages[0]["blocks"][0]["tool"]["agents"];
    for agent in own.as_array_mut().unwrap() {
        agent["result"] = "Read it to its end.\n\n".repeat(120).into();
    }
    let mut window = open(messages, cx);
    let place = |window: &mut Desk| {
        window.cx.update(|_, cx| {
            let chat = SharedString::from("first");
            let at = cx
                .model()
                .frame
                .read(cx)
                .panel(&chat, cx)
                .at
                .expect("one is open");
            let sides = SidePanels::of(cx);
            match sides.update(cx, |sides, cx| sides.viewer(&chat, &at, cx)) {
                Some(Viewer::Agent(viewer)) => viewer.read(cx).place(),
                _ => panic!("no sub-agent is open"),
            }
        })
    };
    window.opens(agent("reader"));
    let top = place(&mut window);
    crate::testing::wheel("panel", 900., window.cx);
    let left = place(&mut window);
    assert_ne!(left, top);
    window.click("panel/back");
    window.opens(agent("reader"));
    assert_eq!(place(&mut window), left);
    // Another has a place of its own.
    window.opens(agent("checker"));
    assert_ne!(place(&mut window), left);
    window.opens(agent("reader"));
    assert_eq!(place(&mut window), left);
}

#[gpui_kit::test]
fn a_viewer_shows_the_page_or_its_source_and_saves_it(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![show_("counter", 1, "Counter: 1/2")]);
    window.browsing.load(window.cx);
    let web = window.browsing.of(&page_of("counter", 1));
    assert_eq!(web.heard("show").len(), 1);
    window.is_told("a page");
    window.click("tab/Source");
    window.is_read("Source of Counter: 1/2");
    window.is_told("the source of a page");
    window.click("tab/Preview");
    // Loaded again, the page begins anew.
    window.click("page/again");
    let shows = window.browsing.of(&page_of("counter", 1));
    shows.load(window.cx);
    assert!(!shows.heard("show").is_empty());
    let staged = window.staged.clone();
    staged.answers("save_artifact", |_| Err("The disk is full.".into()));
    window.click("page/save");
    window.is_seen("The disk is full.");
    staged.answers("save_artifact", |_| {
        Ok(json!("C:/Downloads/Counter 12.html"))
    });
    window.click("page/save");
    window.is_seen("Saved to Downloads");
    let asked = staged.asked("save_artifact");
    assert_eq!(asked[1]["filename"], "Counter 12.html");
    assert_eq!(asked[1]["source"], page_of("counter", 1));
    assert_eq!(asked[1]["language"], "html");
}

/// An older version of a page is looked at from its bar.
#[gpui_kit::test]
fn an_older_version_is_looked_at(cx: &mut TestAppContext) {
    let page = |revision: u64| {
        json!([{ "id": "notes", "revision": revision, "title": "Notes", "language": "html",
            "source": page_of("notes", revision) }])
    };
    let reply = |id: &str, revision: u64| {
        json!({ "id": id, "role": "assistant", "status": "complete", "createdAt": "",
            "runId": format!("run-{id}"), "blocks": [], "artifacts": page(revision) })
    };
    let mut window = open(json!([reply("one", 1), reply("two", 2)]), cx);
    window.opens(Beside::Artifact {
        message: "two".into(),
        id: "notes".into(),
    });
    window.is_seen("Version 2");
    window.click("page/version");
    window.is_told("the versions of a page");
    keys("end enter", window.cx);
    window.is_seen("Version 1");
    window.browsing.load(window.cx);
    window.browsing.of(&page_of("notes", 1));
}

/// The pages of a reply open from their cards.
#[gpui_kit::test]
fn cards_open_what_they_name(cx: &mut TestAppContext) {
    // Html it only explains is code there, and a page from beneath the answer.
    let answer = "```svg\n<svg/>\n```\n\nUse flexbox:\n\n```html\n<div>Hi</div>\n```";
    let messages = json!([{
        "id": "reply", "role": "assistant", "status": "complete", "createdAt": "",
        "blocks": [{ "type": "markdown", "text": answer }],
        "publishedArtifacts": [{ "id": REPORT, "revision": 1, "url": address(REPORT),
            "title": "Report" }],
        "screens": [{ "id": "screen", "revision": 1, "title": "Builds",
            "environmentId": "here" }],
    }]);
    let mut window = open(messages, cx);
    for name in [
        "Report Page",
        "Builds Screen",
        "SVG artifact 1 Drawing",
        "HTML artifact 2 Page",
    ] {
        window.is_read(name);
    }
    window.click("reply/written/reply:0:0");
    window.shows("SVG artifact 1");
    window.click(&format!("reply/page/{REPORT}"));
    window.shows("Report");
    window.click("page/browser");
    assert_eq!(window.cx.opened_url(), Some(address(REPORT)));
    window.click("reply/screen/screen");
    window.cx.update(|_, cx| {
        let place = cx.model().nav.read(cx).place().clone();
        let screen = Place::Screen {
            environment: "here".into(),
            id: "screen".into(),
        };
        assert_eq!(place, screen);
    });
}

/// What a rewind takes back closes: the chat's page, and a sub-agent with the reply that held it.
#[gpui_kit::test]
fn what_a_rewind_takes_back_closes(cx: &mut TestAppContext) {
    let mut window = open(agents(), cx);
    window.opens(agent("reader"));
    window.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        let held = workspace.update(cx, |workspace, cx| workspace.hold("first", cx).unwrap());
        held.update(cx, |chat, cx| {
            chat.messages.clear();
            cx.notify();
        });
    });
    settle(window.cx);
    assert!(!window.reads("Explore the auth flow"));
    window.is_seen("This agent is gone.");
    window.click("panel/back");
    let run = window.ask("first");
    window.says(&run, vec![show_("counter", 1, "Counter")]);
    window.shows("Counter");
    window.cx.update(|_, cx| rewound(&"first".into(), cx));
    settle(window.cx);
    window.shows(None);
}
