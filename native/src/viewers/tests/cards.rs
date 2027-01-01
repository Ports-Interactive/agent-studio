//! The cards of files as the reader works with them: models, sounds, videos, tables, visuals, and what
//! could not be read.
use super::*;

/// A chat whose one reply shows a file of `kind`.
pub(super) fn alone(name: &str, kind: &str) -> Vec<Value> {
    vec![reply(
        "only",
        "",
        vec![group("a", vec![file(0, name, kind)])],
    )]
}

/// What a page told of a model that is there.
pub(super) fn model_ready(clips: &[&str]) -> Told {
    Told::Said(json!({ "type": "model", "phase": "ready", "message": "", "clips": clips }))
}

#[gpui_kit::test]
fn a_model_is_one_page_in_the_chat_and_in_the_viewer(cx: &mut TestAppContext) {
    let (_, browsing, cx) = show(alone("figure.glb", "model/gltf-binary"), cx);
    let page = browsing.of("3D model figure.glb");
    page.load(cx);
    page.say(model_ready(&["Walk", "Run"]), cx);
    let last = |kind: &str| page.heard(kind).pop().unwrap_or_default();
    click("model-bar", "/play", cx);
    assert_eq!(last("playing")["playing"], false);
    click("model-bar", "/in", cx);
    assert_eq!(last("zoom")["factor"], 0.85);
    // The reader works with the card, and a wheel over the model zooms it.
    assert_eq!(last("engaged")["engaged"], true);
    click("model-bar", "/expand", cx);
    assert_eq!(name(cx), "figure.glb");
    assert_eq!(browsing.count(), 1, "its page went along, as it was");
    assert_eq!(last("engaged")["engaged"], true);
    page.say(Told::Said(json!({ "type": "escape" })), cx);
    assert!(!is_open(cx), "Escape in its page closes the viewer");
    assert_eq!(browsing.count(), 1);
}

/// The wheel zooms a model opened large from the start, though its page came after it was.
#[gpui_kit::test]
fn the_wheel_is_a_model_s_in_the_viewer_however_late_its_page_comes(cx: &mut TestAppContext) {
    let (_, browsing, cx) = show(alone("figure.glb", "model/gltf-binary"), cx);
    let page = browsing.of("3D model figure.glb");
    click("model-bar", "/expand", cx);
    page.load(cx);
    let page = page.heard("show")[0]["page"].clone();
    assert_eq!(page["chat"], false, "{page}");
}

#[gpui_kit::test]
fn the_wheel_is_a_model_s_until_a_press_elsewhere(cx: &mut TestAppContext) {
    let (_, browsing, cx) = show(alone("figure.glb", "model/gltf-binary"), cx);
    let page = browsing.of("3D model figure.glb");
    page.load(cx);
    page.say(model_ready(&[]), cx);
    let zooms = || page.heard("engaged").pop().unwrap_or_default()["engaged"] == true;
    assert!(!zooms(), "nobody works with it yet");
    click("model-bar/", "/in", cx);
    assert!(zooms());
    // A menu one of its controls opened is still the card's, wherever it lies.
    click("model-bar/", "/more", cx);
    assert!(zooms());
    crate::testing::click("menu/Flat", cx);
    assert_eq!(page.heard("lighting").pop().unwrap()["lighting"], "flat");
    assert!(zooms());
    press_at(point(px(800.), px(650.)), cx);
    assert!(!zooms());
}

#[gpui_kit::test]
fn the_models_of_a_comparison_share_one_camera_until_each_is_free(cx: &mut TestAppContext) {
    let kind = "model/gltf-binary";
    let mut compared = group(
        "c",
        vec![file(0, "one.glb", kind), file(1, "two.glb", kind)],
    );
    compared["compare"] = true.into();
    let (_, browsing, cx) = show(vec![reply("only", "", vec![compared])], cx);
    let [one, two] = ["one", "two"].map(|name| browsing.of(&format!("3D model {name}.glb")));
    for page in [&one, &two] {
        page.load(cx);
        page.say(model_ready(&[]), cx);
    }
    let camera = |x: f64| json!({ "position": [x, 0., 5.], "target": [0., 0., 0.] });
    let turned = |x: f64| Told::Said(json!({ "type": "camera", "camera": camera(x) }));
    let taken = |page: &crate::web::tests::Opened| -> Vec<Value> {
        let heard = page.heard("camera").into_iter();
        heard.map(|heard| heard["camera"].clone()).collect()
    };
    one.say(turned(1.), cx);
    assert_eq!((taken(&one), taken(&two)), (vec![], vec![camera(1.)]));
    crate::testing::click("tab/Free", cx);
    two.say(turned(2.), cx);
    assert_eq!((taken(&one).len(), taken(&two).len()), (0, 1));
    // The one the reader moved last leads.
    crate::testing::click("tab/Synced", cx);
    assert_eq!(taken(&one), [camera(2.)]);
}

#[gpui_kit::test]
fn sounds_play_one_at_a_time_and_go_where_the_keys_say(cx: &mut TestAppContext) {
    let sounds = vec![
        file(0, "one.wav", "audio/wav"),
        file(1, "two.wav", "audio/wav"),
    ];
    let (_, browsing, cx) = show(vec![reply("only", "", vec![group("a", sounds)])], cx);
    let (one, two) = (browsing.of("one.wav"), browsing.of("two.wav"));
    let says = |time: f64, playing: bool| {
        Told::Said(json!({
            "type": "media", "time": time, "length": 60, "playing": playing, "muted": false,
            "width": 0, "height": 0,
        }))
    };
    for page in [&one, &two] {
        page.load(cx);
        page.say(says(0., false), cx);
    }
    let last = |page: &crate::web::tests::Opened, kind: &str| page.heard(kind).pop();
    let plays = all("sound/", "/play", cx);
    crate::testing::click(&plays[0], cx);
    assert_eq!(last(&one, "playing").unwrap()["playing"], true);
    one.say(says(0., true), cx);
    crate::testing::click(&plays[1], cx);
    assert_eq!(last(&two, "playing").unwrap()["playing"], true);
    assert_eq!(
        last(&one, "playing").unwrap()["playing"],
        false,
        "one at a time"
    );
    two.say(says(20., true), cx);
    // From the line, whose keys the viewer leaves alone.
    keys("tab end", cx);
    assert_eq!(last(&two, "seek").unwrap()["time"], 60.);
    keys("home", cx);
    assert_eq!(last(&two, "seek").unwrap()["time"], 0.);
    keys("space", cx);
    assert_eq!(last(&two, "playing").unwrap()["playing"], false);
    let failed = json!({
        "type": "media", "time": 0, "length": 0, "playing": false, "muted": false,
        "error": "This file cannot be played here.",
    });
    one.say(Told::Said(failed), cx);
    click("sound/", "/retry", cx);
    assert_eq!(one.heard("retry").len(), 1);
}

/// What a call that is under way is to show stands where that will, and gives way to it.
#[gpui_kit::test]
fn what_is_still_made_has_a_card_of_its_own(cx: &mut TestAppContext) {
    let (_, _, cx) = show(vec![reply("only", "", Vec::new())], cx);
    let calls = std::cell::Cell::new(0);
    let call = |name: &str, more: Value| -> crate::model::Tool {
        calls.set(calls.get() + 1);
        let mut call = json!({
            "id": format!("call-{}", calls.get()), "revision": 1, "category": "tool", "name": name, "status": "running",
            "facts": [], "sources": [], "agents": [],
        });
        for (key, value) in more.as_object().unwrap() {
            call[key] = value.clone();
        }
        serde_json::from_value(call).unwrap()
    };
    let sends = |name: &str, files: Value, status: &str| {
        let input = json!({ "files": files }).to_string();
        call(name, json!({ "input": input, "status": status }))
    };
    let own = "mcp__agent_studio__send_files";
    let calls = [
        sends(own, json!(["C:\\shots\\after.png"]), "running"),
        sends(own, json!(["/a/one.png", "/a/two.JPG"]), "running"),
        sends(
            "mcp__agent_studio__compare_files",
            json!(["/a/one.glb", "/a/two.png"]),
            "running",
        ),
        call(
            "Generate image",
            json!({
                "operation": "generateImage", "facts": [{ "label": "Prompt", "value": "A lantern" }],
            }),
        ),
        // Those that are there show themselves, and a visual does as it is written.
        sends(own, json!(["/a/one.png"]), "complete"),
        call("mcp__agent_studio__visualize", json!({})),
        call("Read", json!({ "operation": "read" })),
    ];
    let (_, cx) = stage(cx, move |window, cx| {
        let of = of(&CHAT.into(), &"only".into(), cx).unwrap();
        let cards = calls.iter().filter_map(|call| coming(&of, call));
        let cards: Vec<_> = cards.collect();
        let cards: Vec<_> = cards.iter().map(|piece| (piece.draw)(window, cx)).collect();
        let page = cards
            .into_iter()
            .fold(crate::kit::page(cx), |page, card| page.put(card));
        page.into_any_element()
    });
    settle(cx);
    let told = crate::testing::reads(cx);
    let cards: Vec<_> = told
        .iter()
        .filter(|line| line.starts_with("Status"))
        .collect();
    assert_eq!(
        cards,
        [
            "Status after.png, Sending",
            "Status 2 pictures, Sending",
            "Status 2 files, Sending",
            "Status A lantern, Drawing",
        ]
    );
    assert_eq!(crate::testing::silent(cx), Vec::<String>::new());
}

/// Every control of a card is reached and pressed from the keyboard, and a menu gives it back.
#[gpui_kit::test]
fn the_cards_are_worked_with_from_the_keyboard(cx: &mut TestAppContext) {
    let files = vec![
        image(0, "photo.png"),
        file(1, "orders.csv", "text/csv"),
        file(2, "figure.glb", "model/gltf-binary"),
    ];
    let messages = vec![reply("only", "", vec![group("a", files)])];
    let (_, browsing, cx) = show_with(messages, answer_files, cx);
    let page = browsing.of("3D model figure.glb");
    page.load(cx);
    page.say(model_ready(&["Walk", "Run"]), cx);
    let at = |cx: &mut VisualTestContext| focused(cx).unwrap_or_default();
    keys("tab", cx);
    assert!(at(cx).ends_with("run/call-a/0/0/open"), "{}", at(cx));
    keys("enter", cx);
    assert_eq!(name(cx), "photo.png");
    keys("escape tab", cx);
    assert!(at(cx).starts_with("table/"), "{}", at(cx));
    keys("space", cx);
    assert_eq!(name(cx), "orders.csv");
    keys("escape", cx);
    for own in ["play", "out", "in", "more"] {
        while !at(cx).starts_with("model-bar/") || !at(cx).ends_with(&format!("/{own}")) {
            let before = at(cx);
            keys("tab", cx);
            assert_ne!(before, at(cx), "{own} is out of reach");
        }
    }
    // Its menu opens on the first entry, and the keyboard is back at its button afterwards.
    keys("enter", cx);
    assert!(cx.update(|_, cx| crate::kit::open_menu(cx).is_some()));
    keys("home down down enter", cx);
    assert_eq!(page.heard("clip").pop().unwrap()["clip"], 1);
    assert!(at(cx).ends_with("/more"), "{}", at(cx));
    keys("enter escape", cx);
    assert!(at(cx).ends_with("/more"), "{}", at(cx));
}

/// A chat whose one reply, run on another computer, shows a file of `kind`.
fn far(name: &str, kind: &str) -> Vec<Value> {
    let mut messages = alone(name, kind);
    messages[0]["settings"]["connectionId"] = "far".into();
    messages
}

#[gpui_kit::test]
fn a_video_of_another_computer_is_read_once_the_reader_asks_for_it(cx: &mut TestAppContext) {
    let (staged, browsing, cx) = show(far("clip.mov", "video/quicktime"), cx);
    let read = |staged: &Staged| staged.asked("ask_computer");
    assert!(read(&staged).is_empty(), "it may be large");
    staged.answers("ask_computer", |_| Err("The relay is away.".into()));
    click("play-video/", "", cx);
    assert_eq!(read(&staged)[0]["computer"], "there");
    assert_eq!(read(&staged)[0]["method"], "toolOutputFile");
    assert_eq!(browsing.count(), 0);
    staged.answers("ask_computer", |_| {
        Ok(json!({ "mediaType": "video/quicktime", "data": "AAAA", "bytes": 3 }))
    });
    click("retry-video/", "", cx);
    let page = browsing.of("clip.mov");
    page.load(cx);
    let shown = &page.heard("show")[0]["page"];
    let url = shown["url"].as_str().unwrap();
    assert!(
        url.starts_with("http://studio-app.localhost/lent/"),
        "{url}"
    );
    // It plays as soon as it is there.
    let ready = json!({
        "type": "media", "time": 0, "length": 9, "playing": false, "muted": false,
        "width": 640, "height": 360,
    });
    page.say(Told::Said(ready), cx);
    assert_eq!(page.heard("playing")[0]["playing"], true);
}

#[gpui_kit::test]
fn a_video_that_comes_out_of_sight_waits_for_its_reader(cx: &mut TestAppContext) {
    let (staged, browsing, cx) = show(far("clip.mov", "video/quicktime"), cx);
    staged.answers("ask_computer", |_| {
        Ok(json!({ "mediaType": "video/quicktime", "data": "AAAA", "bytes": 3 }))
    });
    // The same file, in a chat its reader scrolled on in: it gets ready beside the view.
    let video = cx.update(|_, cx| {
        let shown = shelf::all::<video::Video>(cx).pop().unwrap();
        let kept = shown.read(cx).kept.clone();
        cx.new(|_| video::Video::new(kept))
    });
    video.update(cx, |video, cx| video.play(cx));
    settle(cx);
    cx.update(|window, cx| {
        assert!(video.update(cx, |video, cx| video.get_ready(window, cx)));
    });
    let page = browsing.of("clip.mov");
    page.load(cx);
    let stands = json!({ "type": "media", "time": 0, "length": 9, "playing": false });
    page.say(Told::Said(stands), cx);
    assert!(page.heard("playing").is_empty(), "nobody sees it");
}

#[gpui_kit::test]
fn a_model_that_cannot_come_whole_is_turned_through_its_pictures(cx: &mut TestAppContext) {
    let views = |staged: &Staged| {
        staged.answers("ask_computer", |asked| match asked["method"].as_str() {
            Some("toolOutputModelViews") => {
                Ok(json!({ "views": (0..8).map(|_| picture(16, 16)).collect::<Vec<_>>() }))
            }
            _ => Err("It is too large for the way.".into()),
        });
    };
    let messages = far("figure.glb", "model/gltf-binary");
    let (_, browsing, cx) = show_with(messages, views, cx);
    assert_eq!(browsing.count(), 0, "nothing here draws it");
    let turn = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let model = shelf::all::<model::Model>(cx).pop().unwrap();
            model.read(cx).turntable().unwrap().turn()
        })
    };
    click("model-bar/", "/right", cx);
    assert_eq!(turn(cx), 1);
    click("model-bar/", "/left", cx);
    click("model-bar/", "/left", cx);
    assert_eq!(turn(cx), 7, "it goes round");
    // In the viewer the arrows turn it, and do not step to another file.
    click("model-bar/", "/expand", cx);
    press_at(point(px(450.), px(350.)), cx);
    keys("right right", cx);
    assert_eq!((turn(cx), name(cx)), (1, "figure.glb".into()));
    keys("escape", cx);
    assert!(!is_open(cx));
}

/// Answers for a workbook of two sheets, each of a thousand rows that say their number.
fn two_long_sheets(staged: &Staged) {
    staged.answers("read_tool_output_table", |asked| {
        let at = |name: &str| asked[name].as_u64().unwrap();
        let rows: Vec<Value> = (at("start")..(at("start") + at("count")).min(1000))
            .map(|row| json!([format!("{}.{row}", at("sheet")), "x"]))
            .collect();
        Ok(json!({
            "sheets": [
                { "name": "First", "rows": 1000, "columns": 2, "firstRow": 1 },
                { "name": "Second", "rows": 1000, "columns": 2, "firstRow": 1 },
            ],
            "lengths": [6, 1], "rows": rows,
        }))
    });
}

/// And each of its frames shows, as of a turn of the wheel.
#[gpui_kit::test]
fn a_drag_beyond_a_table_goes_on_choosing_until_it_is_let_go(cx: &mut TestAppContext) {
    let (_, _, cx) = show_with(alone("orders.xlsx", "text/csv"), two_long_sheets, cx);
    click("table/", "", cx);
    let grid = point(px(450.), px(400.));
    let below = grid + point(px(0.), px(2000.));
    cx.simulate_mouse_move(grid, None, Modifiers::default());
    cx.simulate_mouse_down(grid, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(below, MouseButton::Left, Modifiers::default());
    let chosen = |cx: &mut VisualTestContext| {
        keys("ctrl-c", cx);
        let copied = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
        copied.text().unwrap().lines().count()
    };
    let frames = |cx: &mut VisualTestContext| {
        [(); 4].map(|()| {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
            });
            cx.update(|window, _| window.is_in_motion())
        })
    };
    let before = chosen(cx);
    assert_eq!(frames(cx), [true; 4]);
    cx.simulate_mouse_up(below, MouseButton::Left, Modifiers::default());
    let after = chosen(cx);
    assert!(after > before + 20, "{before} rows, then {after}");
    settle(cx);
    assert_eq!(frames(cx), [false; 4]);
    assert_eq!(chosen(cx), after);
}

#[gpui_kit::test]
fn a_table_is_read_a_page_at_a_time_and_copied_as_a_spreadsheet_takes_it(cx: &mut TestAppContext) {
    let (staged, _, cx) = show_with(alone("orders.xlsx", "text/csv"), two_long_sheets, cx);
    let pages = |staged: &Staged| -> Vec<(u64, u64)> {
        let asked = staged.asked("read_tool_output_table");
        let page = |asked: &Value| {
            (
                asked["sheet"].as_u64().unwrap(),
                asked["start"].as_u64().unwrap() / 200,
            )
        };
        asked.iter().map(page).collect()
    };
    assert_eq!(pages(&staged), [(0, 0)], "its first rows are in one page");
    click("table/", "", cx);
    // Down to its end, and past the pages between.
    keys("tab tab", cx);
    let grid = point(px(450.), px(400.));
    press_at(grid, cx);
    keys("end", cx);
    assert_eq!(pages(&staged).last(), Some(&(0, 4)));
    keys("home", cx);
    crate::testing::click("tab/Second", cx);
    assert_eq!(pages(&staged).last(), Some(&(1, 0)));
    keys("tab", cx);
    press_at(grid, cx);
    keys("ctrl-a ctrl-c", cx);
    let copied = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
    let copied = copied.text().unwrap();
    assert_eq!(copied.lines().count(), 1000);
    assert_eq!(copied.lines().nth(999), Some("1.999\tx"));
}

#[gpui_kit::test]
fn what_could_not_be_read_is_read_again_on_retry(cx: &mut TestAppContext) {
    let gone = |staged: &Staged| {
        for kind in ["image", "table"] {
            staged.answers(&format!("read_tool_output_{kind}"), |_| Err("Gone.".into()));
        }
    };
    let files = vec![image(0, "photo.png"), file(0, "orders.csv", "text/csv")];
    let messages = vec![reply("only", "", vec![group("a", files)])];
    let (staged, _, cx) = show_with(messages, |_| {}, cx);
    let failed =
        |cx: &mut VisualTestContext| all("retry", "", cx).len() + all("only/", "/retry", cx).len();
    assert_eq!(failed(cx), 1, "the stage answers for the image alone");
    gone(&staged);
    click("retry-table/", "", cx);
    assert_eq!(failed(cx), 1);
    answer_files(&staged);
    click("retry-table/", "", cx);
    assert_eq!(failed(cx), 0);
}

#[gpui_kit::test]
fn a_visual_is_as_high_as_its_page_and_opens_beside_and_large(cx: &mut TestAppContext) {
    let mut message = reply("only", "<!-- visualize:v -->", Vec::new());
    message["visualizations"] = json!([
        { "id": "v", "revision": 1, "title": "Replies", "source": "<p>First</p>" },
    ]);
    let (_, browsing, cx) = show(vec![message], cx);
    let (_, cx) = stage(cx, move |window, cx| {
        let of = of(&CHAT.into(), &"only".into(), cx).unwrap();
        let piece = visual(&of, "v", cx).unwrap();
        assert!(visual(&of, "none", cx).is_none());
        div()
            .child((piece.draw)(window, cx))
            .child(format!("{}", piece.version))
            .into_any_element()
    });
    settle(cx);
    let page = browsing.of("<p>First</p>");
    page.load(cx);
    page.say(Told::Said(json!({ "type": "height", "height": 240 })), cx);
    click("only/visual/v", "/rotate-ccw", cx);
    assert_eq!(page.heard("show").len(), 1);
    browsing.load(cx);
    assert!(browsing.count() >= 1);
    // What the agent wrote shows in place of the page, until it is started again or put away.
    let wrote = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let drawn = cx.update(|window, _| window.drawn_texts());
        drawn.iter().any(|(text, _)| text.contains("<p>First</p>"))
    };
    assert!(!wrote(cx));
    click("only/visual/v", "/code", cx);
    assert!(wrote(cx));
    click("only/visual/v", "/rotate-ccw", cx);
    assert!(!wrote(cx));
}

#[gpui_kit::test]
fn an_image_no_computer_had_is_read_again_once_the_relay_is_reached(cx: &mut TestAppContext) {
    let (staged, _, cx) = show(vec![reply("only", "", Vec::new())], cx);
    let images = [Image {
        id: "image".into(),
        name: "photo.png".into(),
        media_type: "image/png".into(),
        hash: Some("hash".into()),
        ..Image::default()
    }];
    staged.answers("read_chat_image", |_| Err("It is not here.".into()));
    let (_, cx) = stage(cx, move |_, cx| {
        let own = crate::kit::page(cx).children(attached(&images, cx));
        own.into_any_element()
    });
    // The window looks for the other computers every few seconds.
    let looks = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(4));
        settle(cx);
        staged.asked("read_chat_image").len()
    };
    assert_eq!(looks(cx), 1, "nobody answers yet");
    let answers = |online: bool| {
        staged.answers("relay_devices", move |_| {
            let there = json!({ "environmentId": "there", "online": online });
            Ok(json!({ "peers": [there], "work": [] }))
        });
    };
    answers(true);
    assert_eq!(looks(cx), 2);
    answers(false);
    assert_eq!(looks(cx), 2, "the relay was there all along");
}
