//! What the reader comes to next gets ready beside the view.
use super::*;
use crate::web::tests::Browsing;

/// A chat of `turns` answers, of which those at `plays` show a video each, `more` to a message.
fn videos(turns: usize, plays: &[usize], more: usize) -> Value {
    let mut chat = long("films", turns);
    for at in plays {
        let files: Vec<Value> = (0..more)
            .map(|index| {
                json!({
                    "index": index, "name": format!("{at}-{index}.mp4"), "mediaType": "video/mp4",
                    "bytes": 2048, "width": 1920, "height": 1080,
                })
            })
            .collect();
        let reply = &mut chat["messages"][at * 2 + 1];
        reply["laterSentFiles"] = json!([{
            "id": "shown", "revision": 1, "runId": reply["runId"], "toolId": format!("call-{at}"),
            "files": files,
        }]);
    }
    let here = json!({ "id": "here", "computerId": "here", "name": "here", "platform": "windows" });
    json!({
        "version": 3, "conversations": [chat], "installation": here,
        "fleet": {
            "computers": [{ "id": "here", "name": "here" }], "environments": [here],
            "accounts": [], "connections": [],
        },
    })
}

/// The videos that have a view, in the order they opened.
fn ready(browsing: &Browsing) -> Vec<String> {
    let shown = browsing.shown();
    shown
        .into_iter()
        .filter(|name| name.ends_with(".mp4"))
        .collect()
}

#[gpui_kit::test]
fn the_nearest_videos_get_ready_once_the_chat_lies_still(cx: &mut TestAppContext) {
    let browsing = cx.update(Browsing::stand_in);
    let films = videos(24, &[2, 10, 21, 22], 1);
    let mut shown = open(films, Place::Chat("films".into()), cx);
    // The chat opened at its end, and the two last ones lie right above it.
    assert_eq!(ready(&browsing), ["22-0.mp4", "21-0.mp4"]);
    browsing.load(shown.cx);
    // Nothing gets ready while it scrolls, however near it is.
    let column = shown.column();
    let cx = shown.cx;
    let messages = place("messages", cx).expect("they show").center();
    let first = || column.with(|column| column.on_screen().start);
    while first() > 23 {
        cx.simulate_event(ScrollEvent {
            position: messages,
            delta: ScrollDelta::Pixels(point(px(0.), px(100.))),
            ..ScrollEvent::default()
        });
        cx.executor().advance_clock(Duration::from_millis(60));
        cx.run_until_parked();
    }
    let is_ready = || ready(&browsing).contains(&"10-0.mp4".into());
    assert!(!is_ready(), "the chat moves");
    settle(cx);
    assert!(is_ready());
}

#[gpui_kit::test]
fn of_many_in_one_reply_those_beside_the_view_do(cx: &mut TestAppContext) {
    let browsing = cx.update(Browsing::stand_in);
    let films = videos(6, &[5], 9);
    let Shown {
        page: _page, cx, ..
    } = open(films, Place::Chat("films".into()), cx);
    settle(cx);
    let mut films = ready(&browsing);
    films.sort();
    // The last ones are on screen, and the two above them come next.
    let on_screen = films.len() - 2;
    assert!(on_screen >= 1 && films.len() < 9, "{films:?}");
    let last: Vec<String> = (9 - films.len()..9)
        .map(|at| format!("5-{at}.mp4"))
        .collect();
    assert_eq!(films, last);
}
