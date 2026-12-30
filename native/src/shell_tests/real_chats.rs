//! The whole window over a copy of the app's data made for the check, which `REAL_CHATS` names:
//! every chat opens and draws at both its ends. The app behind it reads and saves in the copy and
//! runs nothing: no reply, no sync, no workflow.
use super::NoPages;
use crate::{
    chat::search_held,
    client::Client,
    look,
    model::{HasModel, Model, Place, Reading},
    shell::Shell,
    ui, web,
    work::within,
};
use agent_studio_core::{App as Core, device_settings, manage_states};
use gpui_kit::{
    AppContext as _, Entity, SharedString, TestAppContext, VisualTestContext, base::Root, bounds,
    point, px, size,
};
use std::{
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

/// What is asked of the app: the workspace alone. Nothing looks at an account, whose profile the app
/// would make here with links into the user's own, runs a CLI, or reaches the relay.
const CALLS: &[&str] = &[
    "adopt_chats",
    "change_workspace",
    "get_installation",
    "open_workspace",
    "read_chat_image",
    "read_saved_chats",
    "read_workspace_chats",
];

/// What drawing the whole window over a chat may take in milliseconds, in the middle and at most: some
/// five times what it takes (2.4 and 4.9 ms on 2026-12-23), so that a busy computer passes and what
/// grows with a chat's length does not. How long a chat that comes holds the window's thread tells
/// `open-largest` of scripts/native-speed.mjs: here that thread does what others do in the app too.
const BUDGETS: [f64; 2] = [12., 30.];

/// Lets the app's own threads answer until `done`, and says how long that took.
#[track_caller]
fn until(cx: &mut VisualTestContext, mut done: impl FnMut(&mut VisualTestContext) -> bool) -> f64 {
    let began = Instant::now();
    loop {
        cx.run_until_parked();
        if done(cx) {
            return began.elapsed().as_secs_f64() * 1000.;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "it never came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Draws the window anew and says how long that took, in milliseconds.
fn frame(cx: &mut VisualTestContext) -> f64 {
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
        window.refresh();
        let began = Instant::now();
        let _ = window.draw(cx);
        began.elapsed().as_secs_f64() * 1000.
    })
}

/// The middle, the slowest twentieth and the slowest of some times.
fn of(mut times: Vec<f64>) -> [f64; 3] {
    times.sort_by(f64::total_cmp);
    [0.5, 0.95, 1.].map(|share| times[((times.len() - 1) as f64 * share) as usize])
}

fn told([middle, twentieth, slowest]: [f64; 3]) -> String {
    format!("{middle:.1} / {twentieth:.1} / {slowest:.1} ms")
}

/// The window over the copy `REAL_CHATS` names, once its chats are there, and how long that took.
fn over_real_chats(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, Vec<SharedString>, &mut VisualTestContext) {
    cx.executor().allow_parking();
    let folder = std::env::var("REAL_CHATS").expect("REAL_CHATS names a copy of the app's data");
    let core = Core::headless(&PathBuf::from(folder));
    manage_states(&core);
    let kept = device_settings::kept(&core).unwrap_or_default();
    cx.update(|cx| {
        look::init(&kept, None, cx);
        ui::init(cx);
        web::init_with(Rc::new(NoPages), cx);
        let client = Client::connect(&core, cx).only(CALLS);
        let model = Model::new(client, kept, cx);
        cx.set_global(model);
    });
    let mut made = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(window, cx));
        made = Some(shell.clone());
        Root::new(shell, window, cx)
    });
    cx.simulate_resize(size(px(1380.), px(900.)));
    let model = cx.update(|_, cx| cx.model().clone());
    model
        .workspace
        .update(cx, |workspace, cx| workspace.open(cx));
    let opened = until(cx, |cx| {
        model
            .workspace
            .read_with(cx, |workspace, _| workspace.is_ready())
    });
    let chats: Vec<SharedString> = model.workspace.read_with(cx, |workspace, _| {
        workspace.rows().map(|row| row.id.clone()).collect()
    });
    println!("{} chats read in {opened:.0} ms", chats.len());
    (made.expect("it was made"), chats, cx)
}

#[gpui_kit::test]
#[ignore = "opens every chat of a copy of the user's, which REAL_CHATS names"]
fn every_chat_opens(cx: &mut TestAppContext) {
    let (_, chats, cx) = over_real_chats(cx);
    let model = cx.update(|_, cx| cx.model().clone());
    let only: usize =
        std::env::var("REAL_COUNT").map_or(usize::MAX, |count| count.parse().unwrap());
    let (mut whole, mut first, mut again) = (Vec::new(), Vec::new(), Vec::new());
    let mut slowest = (0., SharedString::default());
    for id in chats.iter().take(only) {
        model
            .nav
            .update(cx, |nav, cx| nav.go(Place::Chat(id.clone()), cx));
        first.push(frame(cx));
        let held = model
            .workspace
            .update(cx, |workspace, cx| workspace.hold(id, cx));
        let held = held.expect("the workspace has it");
        let read = until(cx, |cx| {
            held.read_with(cx, |chat, _| chat.reading != Reading::Reading)
        });
        held.read_with(cx, |chat, _| assert_eq!(chat.reading, Reading::Whole));
        whole.push(read);
        let drawn = frame(cx);
        if drawn > slowest.0 {
            slowest = (drawn, id.clone());
        }
        again.push(drawn);
    }
    println!("middle / slowest twentieth / slowest:");
    let (first, again) = (of(first), of(again));
    println!("  first frame          {}", told(first));
    println!("  read whole           {}", told(of(whole)));
    println!("  frame with its work  {}", told(again));
    println!("  slowest chat         {}", slowest.1);
    let [middle, slowest] = BUDGETS;
    for ([half, _, most], what) in [(first, "first"), (again, "whole")] {
        assert!(
            half <= middle,
            "half the {what} frames take over {middle} ms"
        );
        assert!(most <= slowest, "a {what} frame takes over {slowest} ms");
    }
}

/// Every sub-agent of the copy opens on its page, and how long the window takes for that.
#[gpui_kit::test]
#[ignore = "opens every sub-agent of a copy of the user's chats, which REAL_CHATS names"]
fn every_sub_agent_opens(cx: &mut TestAppContext) {
    let (_, chats, cx) = over_real_chats(cx);
    let model = cx.update(|_, cx| cx.model().clone());
    let (mut count, mut first, mut again) = (0, Vec::new(), Vec::new());
    let mut slowest = (0., String::new());
    for chat in chats {
        let held = model
            .workspace
            .update(cx, |workspace, cx| workspace.hold(&chat, cx));
        let held = held.expect("the workspace has it");
        until(cx, |cx| {
            held.read_with(cx, |chat, _| chat.reading != Reading::Reading)
        });
        let agents = held.read_with(cx, |chat, _| within::all(chat));
        for agent in agents {
            count += 1;
            let place = Place::Agent {
                chat: chat.clone(),
                id: agent.id.clone(),
            };
            model.nav.update(cx, |nav, cx| nav.go(place, cx));
            first.push(frame(cx));
            cx.run_until_parked();
            let drawn = frame(cx);
            again.push(drawn);
            if drawn > slowest.0 {
                slowest = (drawn, format!("{chat} {}", agent.id));
            }
            let texts = cx.update(|window, _| window.drawn_texts());
            let says = |text: &str| texts.iter().any(|(own, _)| own.contains(text));
            let named = format!("{chat} {}", agent.id);
            assert!(says("Sub-agent"), "{named} does not say what it is");
            assert!(!says("no longer in its chat"), "{named} is gone");
            // The page shows something of it: what it said, did or came to, or that it works.
            let page = bounds(point(px(290.), px(135.)), size(px(600.), px(560.)));
            let shows = texts.iter().filter(|(_, at)| page.contains(&at.center()));
            assert!(shows.count() > 0, "{named} shows nothing");
        }
    }
    let (first, again) = (of(first), of(again));
    println!("{count} sub-agents, middle / slowest twentieth / slowest:");
    println!("  first frame          {}", told(first));
    println!("  frame with its work  {}", told(again));
    println!("  slowest              {}", slowest.1);
}

/// Looks for a word most messages have in the longest chats, and says how long the window's thread was
/// held for it at a time, and all of it took.
#[gpui_kit::test]
#[ignore = "searches the longest chats of a copy of the user's, which REAL_CHATS names"]
fn the_longest_chats_are_searched(cx: &mut TestAppContext) {
    let (shell, mut chats, cx) = over_real_chats(cx);
    let model = cx.update(|_, cx| cx.model().clone());
    let long = |id: &SharedString, cx: &mut VisualTestContext| {
        let workspace = &model.workspace;
        workspace.read_with(cx, |workspace, _| workspace.row(id).unwrap().messages)
    };
    chats.sort_by_cached_key(|id| std::cmp::Reverse(long(id, cx)));
    println!("messages: matches, all of it, held at most, frame that shows one");
    for id in chats.iter().take(12) {
        let nav = &model.nav;
        nav.update(cx, |nav, cx| nav.go(Place::Chat(id.clone()), cx));
        let workspace = &model.workspace;
        let held = workspace.update(cx, |workspace, cx| workspace.hold(id, cx));
        let held = held.expect("the workspace has it");
        until(cx, |cx| {
            held.read_with(cx, |chat, _| chat.reading == Reading::Whole)
        });
        frame(cx);
        cx.simulate_keystrokes("ctrl-f");
        search_held();
        cx.simulate_keystrokes("ctrl-a t h e");
        let searched = |cx: &mut VisualTestContext| {
            let page = shell.read_with(cx, |shell, cx| shell.chat(cx).clone());
            page.read_with(cx, |page, cx| page.searched(cx))
        };
        let took = until(cx, |cx| {
            cx.executor().advance_clock(Duration::from_millis(4));
            searched(cx).is_some()
        });
        let held = search_held().into_values().max().unwrap_or_default();
        let held = held.as_secs_f64() * 1000.;
        let first = frame(cx);
        cx.simulate_keystrokes("shift-f3");
        let shows = frame(cx).max(first);
        let (_, all) = searched(cx).unwrap_or_default();
        let messages = long(id, cx);
        println!("  {messages:5}: {all:6}, {took:6.0} ms, {held:5.1} ms, {shows:5.1} ms");
        cx.simulate_keystrokes("escape");
    }
}
