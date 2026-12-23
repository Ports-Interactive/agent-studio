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

#[gpui_kit::test]
fn a_message_travels_to_its_reader_whose_envelope_waits_until_it_is_read(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    messages(true, cx);
    pass(200, cx);
    assert!(has("wire", cx), "it is on its way");
    assert!(!has("chat:second/mail", cx), "its envelope waits for it");
    assert_eq!(
        label("chat:second", cx),
        "Second chat, message from first chat"
    );
    pass(2000, cx);
    assert!(!has("wire", cx));
    assert!(has("chat:second/mail", cx));
    messages(false, cx);
    pass(600, cx);
    assert!(!has("chat:second/mail", cx), "its agent read it");
    assert_eq!(label("chat:second", cx), "Second chat");
}

#[gpui_kit::test]
fn nothing_travels_while_the_sidebar_stands_still(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    cx.update(|_, cx| look::change(cx, false, |look| look.sidebar_motion = false));
    messages(true, cx);
    pass(40, cx);
    assert!(!has("wire", cx));
    assert!(has("chat:second/mail", cx), "its envelope shows at once");
    messages(false, cx);
    pass(40, cx);
    assert!(!has("chat:second/mail", cx));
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
    assert_eq!(label("chat:busy", cx), "Compacting, compacting context");
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| super::super::list::drawn(cx));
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
        "the list is not drawn for a frame of a mark"
    );
}
