//! The sidebar showing agents at work: a message on its way to another chat, and what stands still.
use super::*;
use std::time::Duration;

/// A message the first chat sent the second just now, or none.
fn messages(waits: bool, cx: &mut VisualTestContext) {
    let sent = format::parse(NOW).unwrap();
    let message = json!({ "id": 1, "from": "first", "to": "second", "sentAt": sent });
    let unread = if waits { json!([message]) } else { json!([]) };
    tell("studio-pc", json!({ "messages": unread }), cx);
    pass(20, cx);
}

/// Lets `ms` pass, a frame every twenty of them.
fn pass(ms: u64, cx: &mut VisualTestContext) {
    for _ in 0..ms.div_ceil(20) {
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
        });
        cx.run_until_parked();
    }
}

/// What the second chat's row says once a message for it is in.
const HAS_MAIL: &str = "Second chat, Message from First chat";

#[gpui_kit::test]
fn a_message_travels_to_its_reader_whose_envelope_waits_until_it_is_read(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    messages(true, cx);
    pass(200, cx);
    // The wire leads from the middle of the one row to that of the other, left of them.
    let (first, second) = (
        place("chat:first", cx).unwrap(),
        place("chat:second", cx).unwrap(),
    );
    let wire = place("wire/1", cx).expect("it is on its way");
    assert!(
        (wire.top() - first.center().y).abs() < px(1.),
        "{wire:?} {first:?}"
    );
    assert!(
        (wire.bottom() - second.center().y).abs() < px(1.),
        "{wire:?} {second:?}"
    );
    assert!(wire.left() < first.left());
    let spark = |cx: &mut VisualTestContext| place("wire/1/spark", cx).unwrap().center().y;
    let begins = spark(cx);
    assert_eq!(
        label("chat:second", cx),
        "Second chat",
        "its envelope waits for it"
    );
    pass(1200, cx);
    assert!(spark(cx) > begins + px(8.), "it leads the way");
    pass(1000, cx);
    assert_eq!(label("chat:second", cx), HAS_MAIL);
    pass(1600, cx);
    assert!(!has("wire/1", cx));
    messages(false, cx);
    assert_eq!(label("chat:second", cx), "Second chat", "its agent read it");
}

#[gpui_kit::test]
fn a_message_goes_to_the_heading_its_reader_is_folded_away_under(cx: &mut TestAppContext) {
    let elsewhere = json!({ "location": at_folder(TOOLS) });
    let chats = vec![
        chat("first", "First chat", "14:00", json!({})),
        chat("second", "Second chat", "13:00", elsewhere),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "first", cx);
    let tools = format!("folder:active/pc/{}", of_kind("folder:active/pc/", cx)[1]);
    testing::click(&tools, cx);
    assert!(!has("chat:second", cx));
    messages(true, cx);
    pass(200, cx);
    let (wire, tools) = (place("wire/1", cx).unwrap(), place(&tools, cx).unwrap());
    assert!(
        (wire.bottom() - tools.center().y).abs() < px(1.),
        "{wire:?} {tools:?}"
    );
}

#[gpui_kit::test]
fn nothing_travels_while_its_reader_has_it_so(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    for off in ["row.wire", "motion"] {
        let to: Value = if off == "motion" {
            "off".into()
        } else {
            false.into()
        };
        cx.update(|_, cx| look::set(off, to, cx));
        messages(true, cx);
        pass(40, cx);
        assert!(!has("wire/1", cx), "{off}");
        assert_eq!(
            label("chat:second", cx),
            HAS_MAIL,
            "its envelope shows at once"
        );
        messages(false, cx);
        pass(40, cx);
        assert_eq!(label("chat:second", cx), "Second chat");
        cx.update(|_, cx| look::undo(cx));
    }
}

#[gpui_kit::test]
fn what_moves_draws_only_itself_again(cx: &mut TestAppContext) {
    let compacting = json!({ "compactions": [{ "id": "c", "revision": 1, "status": "running",
        "trigger": "auto" }] });
    let chats = vec![
        running("busy", "Compacting", "14:50", compacting),
        chat("open", "Open chat", "14:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "open", cx);
    assert_eq!(label("chat:busy", cx), "Compacting, compacting");
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| super::super::list::drawn(cx));
    let sent = format::parse(NOW).unwrap();
    let message = json!({ "id": 7, "from": "busy", "to": "open", "sentAt": sent });
    tell("studio-pc", json!({ "messages": [message] }), cx);
    pass(200, cx);
    assert!(has("wire/7", cx));
    let before = drawn(cx);
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_millis(17));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    assert_eq!(
        drawn(cx),
        before,
        "the list is not drawn for a frame of a light or a wire"
    );
}
