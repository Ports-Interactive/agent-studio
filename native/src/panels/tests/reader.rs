//! What a reader does with what is beside a chat: a sub-agent's conversation, an artifact's viewer, the
//! cards that open them, and the panel's width.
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
    let opens = |id: &str, window: &mut Window_| {
        let what = agent(id);
        window
            .cx
            .update(|_, cx| crate::panels::open(&"first".into(), what, cx));
        settle(window.cx);
    };
    let is_marked = |id: &str, window: &mut Window_| {
        let what = agent(id);
        window.cx.update(|_, cx| is_open("first", &what, cx))
    };
    window.click("write");
    opens("reader", &mut window);
    assert!(window.is_docked(AGENT));
    for text in [
        "Explore the auth flow",
        "Completed",
        "Sonnet 5.5",
        "Reasoning High",
        "Sub-agent",
        "0 calls",
        "Find where sessions are created.",
    ] {
        window.is_read(text);
    }
    assert!(is_marked("reader", &mut window));
    // Another shows in the same panel, and says who delegated it and that nothing came of it.
    opens("checker", &mut window);
    window.is_read("Verify the expiry");
    window.is_read("Delegated by Explore the auth flow");
    window.is_read("No result was reported for this sub-agent.");
    assert!(!is_marked("reader", &mut window));
    assert!(is_marked("checker", &mut window));
    let closes = window.cx.update(|window, cx| {
        let shown = SidePanels::of(cx).read(cx).shown(cx).1.unwrap();
        shown.what.read(cx).close.is_focused(window)
    });
    assert!(closes, "the keyboard stays on what closes the panel");
    // Escape closes it from within, and the keyboard goes back to where it was.
    window.cx.update(|window, cx| {
        let sides = SidePanels::of(cx);
        let close = sides
            .read(cx)
            .shown(cx)
            .1
            .unwrap()
            .what
            .read(cx)
            .close
            .clone();
        close.focus(window, cx);
    });
    keys("escape", window.cx);
    assert!(!window.is_shown(AGENT));
    keys("tab shift-tab", window.cx);
    assert_eq!(focused(window.cx).as_deref(), Some("write"));
}

/// The × gives the keyboard back as Escape does, whichever panel it closes.
#[gpui_kit::test]
fn closing_a_docked_panel_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let mut window = open(agents(), cx);
    let on = |window: &mut Window_| window.cx.update(|window, cx| window.focused(cx));
    window.click("write");
    let write = on(&mut window);
    assert!(write.is_some());
    window
        .cx
        .update(|_, cx| crate::panels::open(&"first".into(), agent("reader"), cx));
    settle(window.cx);
    window.click("subagent-panel/close");
    assert!(!window.is_shown(AGENT));
    assert_eq!(on(&mut window), write);
    let run = window.ask("first");
    window.says(&run, vec![show("counter", 1, "Counter")]);
    window.click("artifact-viewer/close");
    assert!(!window.is_shown(VIEWER));
    assert_eq!(on(&mut window), write);
    // One that goes out of sight with its chat takes the keyboard of no other.
    window
        .cx
        .update(|_, cx| crate::panels::open(&"first".into(), agent("reader"), cx));
    settle(window.cx);
    window.goes_to("second");
    assert_ne!(on(&mut window), write);
}

/// A conversation opens again where its reader left it, after its × too.
#[gpui_kit::test]
fn a_conversation_closed_opens_again_where_it_was(cx: &mut TestAppContext) {
    let mut messages = agents();
    let own = &mut messages[0]["blocks"][0]["tool"]["agents"];
    for agent in own.as_array_mut().unwrap() {
        agent["result"] = "Read it to its end.\n\n".repeat(120).into();
    }
    let mut window = open(messages, cx);
    let opens = |id: &str, window: &mut Window_| {
        let what = agent(id);
        window
            .cx
            .update(|_, cx| crate::panels::open(&"first".into(), what, cx));
        settle(window.cx);
    };
    let place = |window: &mut Window_| {
        window.cx.update(|_, cx| {
            let sides = SidePanels::of(cx);
            let shown = sides.read(cx).shown(cx).1.unwrap();
            shown.what.read(cx).place()
        })
    };
    opens("reader", &mut window);
    let top = place(&mut window);
    crate::testing::wheel(AGENT, 900., window.cx);
    let left = place(&mut window);
    assert_ne!(left, top);
    window.click("subagent-panel/close");
    opens("reader", &mut window);
    assert_eq!(place(&mut window), left);
    // Another has a place of its own.
    opens("checker", &mut window);
    assert_ne!(place(&mut window), left);
    opens("reader", &mut window);
    assert_eq!(place(&mut window), left);
}

#[gpui_kit::test]
fn one_panel_at_a_time_is_beside_the_chat(cx: &mut TestAppContext) {
    let mut window = open(agents(), cx);
    window
        .cx
        .update(|_, cx| crate::panels::open(&"first".into(), agent("reader"), cx));
    let run = window.ask("first");
    window.says(&run, vec![show("counter", 1, "Counter")]);
    assert!(window.is_docked(VIEWER));
    assert!(!window.is_shown(AGENT));
    window
        .cx
        .update(|_, cx| crate::panels::open(&"first".into(), agent("reader"), cx));
    settle(window.cx);
    assert!(window.is_docked(AGENT));
    assert!(!window.is_shown(VIEWER));
    // The reader put the page away: its next version leaves the sub-agent there.
    window.says(&run, vec![show("counter", 2, "Counter")]);
    assert!(window.is_docked(AGENT));
    // A drawer holds the keyboard, as anything over the window does.
    window.is_wide(1000.);
    assert!(window.is_large(AGENT));
    window.click("subagent-panel/close");
    assert!(!window.is_shown(AGENT));
}

#[gpui_kit::test]
fn a_viewer_shows_the_page_or_its_source_and_saves_it(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![show("counter", 1, "Counter: 1/2")]);
    window.browsing.load(window.cx);
    let web = window.browsing.of(&page_of("counter", 1));
    assert_eq!(web.heard("show").len(), 1);
    // The arrows go along the two tabs from the keyboard.
    window.click("artifact-viewer/view/preview");
    keys("right", window.cx);
    assert_eq!(
        focused(window.cx).as_deref(),
        Some("artifact-viewer/view/source")
    );
    window.is_read("Artifact source");
    keys("home", window.cx);
    window.is_read("Artifact preview");
    // Restarted, the page begins again.
    window.click("artifact-viewer/restart");
    let shows = window.browsing.of(&page_of("counter", 1));
    shows.load(window.cx);
    assert!(!shows.heard("show").is_empty());
    let staged = window.staged.clone();
    staged.answers("save_artifact", |_| Err("The disk is full.".into()));
    window.click("artifact-viewer/download");
    window.is_read("Download failed: The disk is full.");
    staged.answers("save_artifact", |_| {
        Ok(json!("C:/Downloads/Counter 12.html"))
    });
    window.click("artifact-viewer/download");
    window.is_read("Saved to Downloads.");
    let asked = staged.asked("save_artifact");
    assert_eq!(asked[1]["filename"], "Counter 12.html");
    assert_eq!(asked[1]["source"], page_of("counter", 1));
    assert_eq!(asked[1]["language"], "html");
}

/// The pages of a reply open from their cards.
#[gpui_kit::test]
fn cards_open_what_they_name(cx: &mut TestAppContext) {
    let answer = "```svg\n<svg/>\n```";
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
        "Report claude.ai",
        "Open Report in browser",
        "Builds Open screen",
        "SVG artifact 1 Open SVG",
        "Open SVG artifact 1 in side panel",
    ] {
        window.is_read(name);
    }
    let card = |id: &str, part: &str| format!("reply/pages/{id}/{part}");
    window.click(&card(REPORT, "browser"));
    assert_eq!(window.cx.opened_url(), Some(address(REPORT)));
    // From the keyboard, a card has it back once what it opened closes.
    window.click(&card("reply:0:0", "open"));
    assert!(window.is_large(VIEWER));
    keys("escape", window.cx);
    assert!(!window.is_shown(VIEWER));
    keys("enter", window.cx);
    assert!(window.is_large(VIEWER));
    keys("escape", window.cx);
    window.click(&card("reply:0:0", "side"));
    assert!(window.is_docked(VIEWER));
    window.click(&card(REPORT, "open"));
    assert!(window.is_docked(PAGE));
    window.click(&card("screen", "open"));
    window.cx.update(|_, cx| {
        let place = cx.model().nav.read(cx).place().clone();
        let screen = Place::Screen {
            environment: "here".into(),
            id: "screen".into(),
        };
        assert_eq!(place, screen);
    });
}

/// The gap between the chat and its panel resizes the panel, which keeps its width on this device.
#[gpui_kit::test]
fn a_panel_is_resized_from_the_gap_beside_it(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![show("counter", 1, "Counter")]);
    let wide = |window: &mut Window_| -> Pixels { place(VIEWER, window.cx).unwrap().size.width };
    // 42% of the room the two have.
    assert_eq!(wide(&mut window), px(583.));
    let gap = place("artifact-viewer/divider", window.cx).unwrap();
    assert_eq!(gap.size.width, px(12.));
    let from = gap.center();
    let drag = |window: &mut Window_, by: f32| {
        let to = from + point(px(by), px(0.));
        let none = Modifiers::default();
        window.cx.simulate_mouse_down(from, MouseButton::Left, none);
        settle(window.cx);
        window
            .cx
            .simulate_mouse_move(to, Some(MouseButton::Left), none);
        settle(window.cx);
        to
    };
    let to = drag(&mut window, -60.);
    assert_eq!(wide(&mut window), px(643.));
    let none = Modifiers::default();
    window.cx.simulate_mouse_up(to, MouseButton::Left, none);
    settle(window.cx);
    let kept = |window: &mut Window_| {
        window.cx.update(|_, cx| {
            let device = cx.model().device.read(cx);
            let kept = device.get("agent-studio.artifact-panel-width");
            kept.map(str::to_owned)
        })
    };
    assert_eq!(kept(&mut window).as_deref(), Some("643"));
    // The keyboard is in the gap now: the arrows move it, Home and End go as far as it can.
    keys("left", window.cx);
    assert_eq!(wide(&mut window), px(653.));
    keys("shift-right", window.cx);
    assert_eq!(wide(&mut window), px(603.));
    keys("home", window.cx);
    assert_eq!(wide(&mut window), px(360.));
    keys("end", window.cx);
    assert_eq!(wide(&mut window), px(968.));
    keys("enter", window.cx);
    assert_eq!(wide(&mut window), px(583.));
    assert_eq!(kept(&mut window), None);
    // Escape takes a drag back.
    drag(&mut window, -60.);
    keys("escape", window.cx);
    assert_eq!(wide(&mut window), px(583.));
}

/// A rewind closes the chat's artifact, and its sub-agent goes with the reply that held it.
#[gpui_kit::test]
fn what_a_rewind_takes_back_closes(cx: &mut TestAppContext) {
    let mut window = open(agents(), cx);
    window
        .cx
        .update(|_, cx| crate::panels::open(&"first".into(), agent("reader"), cx));
    settle(window.cx);
    assert!(window.is_docked(AGENT));
    window.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        let held = workspace.update(cx, |workspace, cx| workspace.hold("first", cx).unwrap());
        held.update(cx, |chat, cx| {
            chat.messages.clear();
            cx.notify();
        });
    });
    settle(window.cx);
    assert!(!window.is_shown(AGENT));
    let run = window.ask("first");
    window.says(&run, vec![show("counter", 1, "Counter")]);
    assert!(window.is_docked(VIEWER));
    window.cx.update(|_, cx| rewound(&"first".into(), cx));
    settle(window.cx);
    assert!(!window.is_shown(VIEWER));
}
