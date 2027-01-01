//! What comes to a chat that follows its end while nobody sees it, for its window is out of sight or another page
//! in its place: the first frame its reader sees again shows where that led, and nothing of the way there
//! (reported on 2026-12-27: "it still on the place I leaved there (scroll) then it slowly scroll to the bottom").
use super::{
    ends::saved,
    pressed::{passes, ran, running, said},
    *,
};
use crate::{chat::page, shell_tests};
use gpui_kit::WindowVisibility::{Hidden, Visible};

/// More steps than a view of the chat holds, after a word on them.
fn much(name: &str) -> Vec<Value> {
    let steps = (0..30).map(|step| ran(&format!("{name}-{step}")));
    [said(name)].into_iter().chain(steps).collect()
}

impl Shown<'_> {
    /// How long all of the chat is, as far as that is known.
    fn long(&mut self) -> f64 {
        self.column().with(|column| column.length())
    }
}

/// The window can be seen again, for which the system asks it for a frame, and that draws all of it.
fn comes_into_sight(cx: &mut VisualTestContext) {
    cx.simulate_visibility_change(Visible);
    cx.update(|window, _| window.refresh());
}

/// The column of the chat the window shows.
fn column(cx: &mut VisualTestContext) -> Handle {
    let page = cx.update(|_, cx| page::shown(cx).expect("a chat shows"));
    let messages = page.read_with(cx, |page, _| page.messages.clone().expect("it is one"));
    messages.read_with(cx, |messages, _| messages.handle().clone())
}

/// How far its end lies below the view, and whether it is on its way there.
fn stands(cx: &mut VisualTestContext) -> (f64, bool) {
    let handle = column(cx);
    let high = {
        use gpui_kit::base::ScrollbarHandle as _;
        f64::from(handle.viewport_bounds().size.height.as_f32())
    };
    handle.with(|column| {
        let left = column.length() - column.past() - high;
        (left, column.is_moving())
    })
}

#[track_caller]
fn is_at_its_end(cx: &mut VisualTestContext) {
    let (left, moves) = stands(cx);
    assert!(left.abs() < 2., "{left} short of its end");
    assert!(!moves, "it is on its way");
}

#[gpui_kit::test]
fn a_chat_is_at_its_end_as_its_window_comes_back(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    for name in ["first", "second"] {
        shown.cx.simulate_visibility_change(Hidden);
        // What is new in a reply shows every few seconds.
        shown.cx.executor().advance_clock(Duration::from_secs(20));
        shown.reports(&run, much(name));
        shown.cx.simulate_visibility_change(Visible);
        is_at_its_end(shown.cx);
        passes(400, shown.cx);
        is_at_its_end(shown.cx);
        // What comes from then on is gone along with as ever.
        passes(4000, shown.cx);
        shown.reports(&run, much(&format!("{name}-seen")));
        passes(200, shown.cx);
        let (left, moves) = stands(shown.cx);
        assert!(left > 100. && moves, "{left} short of its end");
        shown.comes_to_its_end("it came back");
    }
}

/// What came shows at once, though it would wait for some seconds before a reader who had just read what came
/// before it. So it does for one who had left as it waited already, and for one who was in another window beside.
#[gpui_kit::test]
fn what_waits_for_its_time_shows_as_its_reader_comes_back(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    for (at, (beside, waits)) in [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .enumerate()
    {
        // The first shows at once, and what comes within some seconds after it waits.
        passes(4000, shown.cx);
        shown.reports(&run, vec![said(&format!("read-{at}"))]);
        passes(100, shown.cx);
        let steps = much(&format!("unread-{at}"));
        if waits {
            shown.reports(&run, steps.clone());
            passes(100, shown.cx);
        }
        let before = shown.long();
        match beside {
            true => shown.cx.deactivate_window(),
            false => shown.cx.simulate_visibility_change(Hidden),
        }
        let while_away = Duration::from_millis(300);
        shown.cx.executor().advance_clock(while_away);
        if !waits {
            shown.reports(&run, steps);
        }
        if beside {
            passes(300, shown.cx);
            assert_eq!(shown.long(), before, "it waits in a window in sight");
            shown.cx.update(|window, _| window.activate_window());
        } else {
            comes_into_sight(shown.cx);
        }
        shown.cx.run_until_parked();
        let grew = shown.long() - before;
        assert!(grew > 600., "only {grew} of it came, {beside} and {waits}");
        is_at_its_end(shown.cx);
        passes(4000, shown.cx);
        is_at_its_end(shown.cx);
    }
}

/// Nothing came while the window was out of sight: what does just after waits for its time as ever.
#[gpui_kit::test]
fn what_comes_just_after_a_window_came_back_waits_for_its_time(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    passes(4000, shown.cx);
    shown.cx.simulate_visibility_change(Hidden);
    shown.cx.executor().advance_clock(Duration::from_secs(20));
    comes_into_sight(shown.cx);
    passes(100, shown.cx);
    let before = shown.long();
    shown.reports(&run, much("next"));
    passes(2000, shown.cx);
    assert_eq!(shown.long(), before, "it came at once");
    passes(1400, shown.cx);
    assert!(shown.long() > before + 600. && shown.moves(), "nor later");
}

/// A window that stays in sight beside another goes on, and is at its end as its reader comes back to it.
#[gpui_kit::test]
fn a_chat_is_at_its_end_as_its_window_is_gone_back_to(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    shown.cx.deactivate_window();
    passes(4000, shown.cx);
    shown.reports(&run, much("beside"));
    passes(200, shown.cx);
    let (left, moves) = stands(shown.cx);
    assert!(left > 100. && moves, "it goes on before who looks at it");
    shown.cx.update(|window, _| window.activate_window());
    shown.cx.run_until_parked();
    is_at_its_end(shown.cx);
}

/// The press that brings its window to the front, of which that is told after it, meets what it was meant for:
/// the chat stays under the pointer until it is let go of, and is at its end then.
#[gpui_kit::test]
fn a_press_that_goes_back_to_a_window_meets_what_it_was_meant_for(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    shown.cx.deactivate_window();
    passes(4000, shown.cx);
    shown.reports(&run, much("beside"));
    passes(200, shown.cx);
    let messages = shown.place("messages").expect("they show");
    let (left, none) = (MouseButton::Left, Modifiers::default());
    // Beside its text, where a press opens nothing.
    let on = point(messages.left() + px(4.), messages.center().y);
    shown.cx.simulate_mouse_down(on, left, none);
    let before = shown.rows();
    shown.cx.update(|window, _| window.activate_window());
    shown.cx.run_until_parked();
    passes(120, shown.cx);
    assert_eq!(shown.rows(), before, "it went on under the press");
    shown.cx.simulate_mouse_up(on, left, none);
    passes(40, shown.cx);
    is_at_its_end(shown.cx);
}

/// Whoever went up to read is there still.
#[gpui_kit::test]
fn a_reader_is_where_they_were_as_the_window_comes_back(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    shown.wheel(-900.);
    let read = shown.rows()[0].clone();
    shown.cx.simulate_visibility_change(Hidden);
    shown.cx.executor().advance_clock(Duration::from_secs(20));
    shown.reports(&run, much("unseen"));
    shown.cx.simulate_visibility_change(Visible);
    passes(400, shown.cx);
    assert_eq!(shown.rows()[0], read);
    assert!(!shown.follows());
}

/// What its reader closed at the end of a chat leaves its room there, which is there as they come back.
#[gpui_kit::test]
fn the_room_left_at_the_end_is_there_as_one_comes_back(cx: &mut TestAppContext) {
    leaves_room(false, cx);
}

/// So it is where a reply of it works meanwhile.
#[gpui_kit::test]
fn the_room_left_at_the_end_of_one_that_works_is_there_as_one_comes_back(cx: &mut TestAppContext) {
    leaves_room(true, cx);
}

fn leaves_room(works: bool, cx: &mut TestAppContext) {
    let mut chat = long("one", 6);
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.push(message("asks", "user", "Go on", json!({})));
    // With another below it the heading of its work is in sight at the end too.
    let did = saved(
        if works { 2 } else { 6 },
        "way",
        "It is nearly done.",
        "It is done.",
    );
    messages.push(message("does", "assistant", "", did));
    if works {
        messages.push(message("more", "user", "And on", json!({})));
        let mut own = saved(1, "way", "It is nearly done.", "");
        own["blocks"].as_array_mut().unwrap().truncate(1);
        own["status"] = "running".into();
        messages.push(message("works", "assistant", "", own));
    }
    let workspace = json!({ "conversations": [chat, long("two", 3)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.rests();
    click("does/work//history", shown.cx);
    shown.rests();
    shown.wheel(40_000.);
    shown.rests();
    click("does/work//history", shown.cx);
    shown.rests();
    let read = shown.rows();
    shown.go(Place::Chat("two".into()));
    shown.go(Place::Chat("one".into()));
    shown.rests();
    assert_eq!(shown.rows(), read);
}

/// How high the card of a table is is known once it was read. The chat waits for that before it shows for the first time,
/// and has it from the first frame as one comes back.
#[gpui_kit::test]
fn a_table_is_as_high_from_the_first(cx: &mut TestAppContext) {
    const READS: &str = "read_tool_output_table";
    let mut chat = long("one", 6);
    let messages = chat["messages"].as_array_mut().unwrap();
    messages.push(message("asks", "user", "Show it", json!({})));
    let file = json!({ "index": 0, "name": "tides.csv", "mediaType": "text/csv", "bytes": 90 });
    let sent = json!({ "id": "sent", "revision": 1, "runId": "run-shows", "toolId": "send",
        "files": [file] });
    let more = json!({ "sentFiles": [sent] });
    messages.push(message("shows", "assistant", "Here it is.", more));
    let table = json!({ "sheets": [{ "name": "Table", "rows": 2, "columns": 2, "firstRow": 1 }],
        "lengths": [7, 5], "rows": [["Station", "High"], ["Novo", "04:12"]] });
    let workspace = json!({ "conversations": [chat, long("two", 3)], "answers": { READS: table } });
    let mut shown = open(workspace, Place::Chat("two".into()), cx);
    let awaits = |shown: &mut Shown<'_>| {
        let workspace = shown.model().workspace;
        let chat = workspace.update(shown.cx, |own, cx| own.hold("one", cx));
        settle(shown.cx);
        let chat = chat.expect("the app has it");
        let awaits = shown.cx.update(|window, cx| {
            let view = crate::chat::View::of(window, cx);
            crate::chat::awaits(&chat, view, cx)
        });
        settle(shown.cx);
        awaits
    };
    shown.app.holds(READS);
    assert!(awaits(&mut shown) && awaits(&mut shown));
    shown.app.lets_go(READS);
    settle(shown.cx);
    assert!(!awaits(&mut shown));
    shown.go(Place::Chat("one".into()));
    shown.rests();
    let read = shown.rows();
    assert!(
        read.iter().any(|(key, _)| key.contains("/files/")),
        "{read:?}"
    );
    shown.go(Place::Chat("two".into()));
    passes(400, shown.cx);
    shown.app.holds(READS);
    shown.go(Place::Chat("one".into()));
    assert_eq!(shown.rows(), read);
}

/// Whether the window shows `text`.
fn says(text: &str, cx: &mut VisualTestContext) -> bool {
    let all = crate::testing::reads(cx);
    all.iter().any(|line| line.contains(text))
}

/// A question, and a reply that shows `count` tables after it.
fn shows_tables(count: usize) -> [Value; 2] {
    let file = |at: usize| json!({ "index": at, "name": format!("tides-{at}.csv"), "mediaType": "text/csv", "bytes": 90 });
    let files: Vec<Value> = (0..count).map(file).collect();
    let sent = json!({ "id": "sent", "revision": 1, "runId": "run-shows", "toolId": "send",
        "files": files });
    let more = json!({ "sentFiles": [sent] });
    [
        message("asks", "user", "Show them", json!({})),
        message("shows", "assistant", "Here they are.", more),
    ]
}

/// Goes from another chat to one of `messages`, whose tables have `rows` rows and are not read before they are let to.
/// Answers how many were asked for, and whether the chat shows by then.
fn goes_to_tables(
    messages: Vec<Value>,
    rows: usize,
    cx: &mut TestAppContext,
) -> (Staged, usize, bool, &mut VisualTestContext) {
    let mut chat = long("one", 0);
    chat["messages"] = messages.into();
    let row = |at: usize| json!([format!("Station {at}"), "04:12"]);
    let table = json!({ "sheets": [{ "name": "Table", "rows": rows, "columns": 2, "firstRow": 1 }],
        "lengths": [9, 5], "rows": (0..rows).map(row).collect::<Vec<_>>() });
    let more = json!({ "answers": { "read_tool_output_table": table } });
    let workspace = shell_tests::chats_of(vec![chat, long("two", 3)], more);
    let (staged, cx) = shell_tests::open(workspace, Place::Chat("two".into()), cx);
    staged.holds("read_tool_output_table");
    cx.update(|_, cx| shell_tests::go(Place::Chat("one".into()), cx));
    // Less than a chat waits for anything.
    passes(100, cx);
    let asked = staged.asked("read_tool_output_table").len();
    let shows =
        cx.update(|_, cx| *cx.model().nav.read(cx).on_screen() == Place::Chat("one".into()));
    (staged, asked, shows, cx)
}

/// Those further up are read as its reader comes to them, and keep no chat from showing.
#[gpui_kit::test]
fn a_chat_reads_no_table_that_is_out_of_sight_before_it_shows(cx: &mut TestAppContext) {
    let paragraphs: Vec<String> = (0..200).map(|at| format!("Paragraph {at}.")).collect();
    let mut messages = shows_tables(12).to_vec();
    messages.push(message("more", "user", "And now?", json!({})));
    messages.push(message(
        "long",
        "assistant",
        &paragraphs.join("\n\n"),
        json!({}),
    ));
    let (_, asked, shows, _) = goes_to_tables(messages, 9, cx);
    assert_eq!((asked, shows), (0, true));
}

/// Nor are all those of one reply, of which a few fill the window.
#[gpui_kit::test]
fn a_chat_reads_no_more_tables_than_show_before_it_shows(cx: &mut TestAppContext) {
    let (_, asked, shows, _) = goes_to_tables(shows_tables(40).to_vec(), 9, cx);
    assert!((3..=8).contains(&asked) && !shows, "{asked}, {shows}");
}

/// However many short messages stand below it.
#[gpui_kit::test]
fn a_chat_waits_for_a_table_that_is_in_sight_as_it_shows(cx: &mut TestAppContext) {
    let mut messages = shows_tables(1).to_vec();
    for at in 0..2 {
        messages.push(message(&format!("u{at}"), "user", "Good?", json!({})));
        messages.push(message(&format!("a{at}"), "assistant", "Good.", json!({})));
    }
    let (staged, asked, shows, cx) = goes_to_tables(messages, 9, cx);
    assert_eq!((asked, shows), (1, false));
    staged.lets_go("read_tool_output_table");
    settle(cx);
    assert!(says("Station 3", cx), "it has come whole");
}

/// Its card is as high from the first frame on as one comes back, whatever it has. That is all that was kept of it: a file
/// may have thousands of columns.
#[gpui_kit::test]
fn a_table_one_comes_back_to_has_its_room_and_then_its_rows(cx: &mut TestAppContext) {
    const READS: &str = "read_tool_output_table";
    let mut messages = shows_tables(1).to_vec();
    messages.push(message("u", "user", "Good?", json!({})));
    let (staged, _, _, cx) = goes_to_tables(messages, 2, cx);
    staged.lets_go(READS);
    settle(cx);
    let length = |cx: &mut VisualTestContext| column(cx).with(|column| column.length());
    let before = length(cx);
    assert!(says("04:12", cx));
    cx.update(|_, cx| shell_tests::go(Place::Chat("two".into()), cx));
    settle(cx);
    passes(4000, cx);
    staged.holds(READS);
    cx.update(|_, cx| shell_tests::go(Place::Chat("one".into()), cx));
    passes(400, cx);
    assert!(says("tides-0.csv, 1 row", cx) && !says("04:12", cx));
    assert_eq!(length(cx), before);
    staged.lets_go(READS);
    settle(cx);
    assert!(says("04:12", cx));
    assert_eq!(length(cx), before);
}

/// Most tables have more rows than their card shows: one that comes late stands where it was waited for.
#[gpui_kit::test]
fn a_table_that_comes_late_moves_nothing(cx: &mut TestAppContext) {
    let mut messages = shows_tables(1).to_vec();
    messages.push(message("u", "user", "Good?", json!({})));
    let (staged, _, _, cx) = goes_to_tables(messages, 9, cx);
    passes(400, cx);
    let length = |cx: &mut VisualTestContext| column(cx).with(|column| column.length());
    let before = length(cx);
    assert!(says("Loading", cx));
    staged.lets_go("read_tool_output_table");
    settle(cx);
    assert!(says("Station 3", cx));
    assert!(
        (length(cx) - before).abs() < 0.5,
        "{before}, {}",
        length(cx)
    );
}

/// A page keeps the chat before it, which goes on out of sight and shows again as one comes back.
#[gpui_kit::test]
fn a_chat_is_at_its_end_as_one_comes_back_from_a_page(cx: &mut TestAppContext) {
    const RUN: &str = "works";
    let mut chat = long("one", 20);
    let works = json!({ "status": "running", "runId": RUN, "blocks": [] });
    chat["messages"][39] = message("one-a19", "assistant", "", works);
    let live = json!([{ "runId": RUN, "conversationId": "one", "ended": false }]);
    let more = json!({ "answers": { "live_runs": live } });
    let workspace = shell_tests::chats_of(vec![chat], more);
    let one = Place::Chat("one".into());
    let (staged, cx) = shell_tests::open(workspace, one.clone(), cx);
    let goes = |to: Place, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
        cx.run_until_parked();
    };
    staged.says(RUN, vec![said("begins")]);
    settle(cx);
    is_at_its_end(cx);
    for (at, page) in [Place::Settings, Place::Now, Place::Usage]
        .into_iter()
        .enumerate()
    {
        goes(page, cx);
        settle(cx);
        staged.says(RUN, much(&format!("unseen-{at}")));
        settle(cx);
        cx.executor().advance_clock(Duration::from_secs(20));
        goes(one.clone(), cx);
        is_at_its_end(cx);
        passes(400, cx);
        is_at_its_end(cx);
    }
    // A press in it that ended on the page, of which it heard nothing, holds it no longer.
    passes(4000, cx);
    let messages = place("messages", cx).expect("they show");
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let on = point(messages.left() + px(4.), messages.center().y);
    cx.simulate_mouse_move(on, None, none);
    cx.simulate_mouse_down(on, left, none);
    goes(Place::Now, cx);
    settle(cx);
    cx.simulate_mouse_up(on, left, none);
    goes(one, cx);
    is_at_its_end(cx);
    // Nor does another button that goes down and comes up, with the pointer as still as it was.
    cx.simulate_mouse_down(on, MouseButton::Right, none);
    cx.simulate_mouse_up(on, MouseButton::Right, none);
    let before = column(cx).with(|column| column.length());
    staged.says(RUN, much("after"));
    passes(14_000, cx);
    let grew = column(cx).with(|column| column.length()) - before;
    assert!(grew > 600., "only {grew} of it shows");
    is_at_its_end(cx);
}
