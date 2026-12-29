//! What a user does with the web of memories: over the page itself, and over the web as it stands between two frames.
use super::{
    super::tests::{CALL, Desk, KEPT, item, look, many_files, open, used},
    *,
};
use crate::{
    frame,
    look::HasLook,
    model::{HasModel, Place},
    testing::{keys, place, places, reads},
    ui::{Measures, drawn},
};
use gpui_kit::{Modifiers, PlatformInput, TestAppContext, VisualTestContext, point};
use serde_json::{Value, json};

type At = gpui_kit::Point<Pixels>;

const LEFT: MouseButton = MouseButton::Left;

fn none() -> Modifiers {
    Modifiers::none()
}

/// The web that shows.
fn web(desk: &mut Desk) -> Entity<Web> {
    desk.cx.update(|_, cx| cx.global::<Last>().0.clone())
}

/// Where the dot of a memory is.
#[track_caller]
fn dot(desk: &mut Desk, name: &str) -> At {
    let own = place(&format!("web/dot/{name}"), desk.cx);
    own.unwrap_or_else(|| panic!("{name} is out of sight"))
        .center()
}

/// The dots in sight, each by its name.
fn dots(desk: &mut Desk) -> Vec<(String, At)> {
    let own = places("web/dot/", desk.cx).into_iter();
    own.map(|(name, own)| (name, own.center())).collect()
}

fn far(a: At, b: At) -> f32 {
    (a.x - b.x).as_f32().hypot((a.y - b.y).as_f32())
}

/// What the web says of itself, whose value is the names of all its memories.
fn told(desk: &mut Desk, names: &str) -> String {
    let mut read = reads(desk.cx).into_iter();
    let web = read.find(|line| line.ends_with(&format!(" {names}")));
    web.expect("the web is told of")
}

/// The files of `look` with `names` as memories of its first project beside its own, wind and tides.
fn with(mut all: Value, names: &[&str]) -> Value {
    let items = all["items"].as_array_mut().unwrap();
    for name in names {
        let path = format!("{KEPT}/{name}.md");
        items.push(item(&path, "memory", "look", 400, json!({ "project": 0 })));
    }
    all
}

/// Has those of `names` be memories of a project that has no other: each leads to the one after it.
fn chain(names: &[String], tokens: impl Fn(usize) -> u64) -> Value {
    let mut all = look();
    let items = all["items"].as_array_mut().unwrap();
    items.retain(|own| own["kind"] != "memory");
    let first = items.len();
    for (at, name) in names.iter().enumerate() {
        let next = (at + 1 < names.len()).then_some(first + at + 1);
        let more = json!({ "project": 0, "leads": next.into_iter().collect::<Vec<_>>() });
        let path = format!("{KEPT}/{name}.md");
        items.push(item(&path, "memory", "look", tokens(at), more));
    }
    all
}

/// So many frames of a display go by.
fn frames(desk: &mut Desk, count: usize) {
    for _ in 0..count {
        let frame = Duration::from_micros(16_667);
        desk.cx.executor().advance_clock(frame);
        desk.cx.update(|window, cx| window.simulate_next_frame(cx));
        desk.cx.run_until_parked();
    }
}

fn down(position: At) -> PlatformInput {
    PlatformInput::MouseDown(MouseDownEvent {
        position,
        button: LEFT,
        click_count: 1,
        ..MouseDownEvent::default()
    })
}

fn along(position: At) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position,
        pressed_button: Some(LEFT),
        ..MouseMoveEvent::default()
    })
}

fn up(position: At, button: MouseButton) -> PlatformInput {
    PlatformInput::MouseUp(MouseUpEvent {
        position,
        button,
        click_count: 1,
        ..MouseUpEvent::default()
    })
}

/// The memories as a web: one is told of as the pointer is on it and opens as it is pressed, and one that is taken
/// along has those come with it that it is joined to.
#[gpui_kit::test]
fn the_memories_are_a_web_whose_dots_are_taken_along(cx: &mut TestAppContext) {
    let mut all = with(look(), &["reef", "mole", "quay"]);
    all["items"][4]["leads"] = json!([5]);
    let mut desk = open(all, cx);
    desk.click("tab/Web");
    desk.is_told();
    desk.is_read("Web of 5 memories");
    let wind = dot(&mut desk, "wind");
    desk.cx.simulate_mouse_move(wind, None, none());
    desk.settles();
    for text in ["When the wind turns", "leads to 1"] {
        desk.is_read(text);
    }
    // It goes where the pointer takes it, and what it is joined to follows: the others make room at most.
    let was = ["tides", "reef"].map(|name| dot(&mut desk, name));
    let to = wind + point(px(150.), px(-60.));
    desk.cx.simulate_mouse_down(wind, LEFT, none());
    desk.cx.simulate_mouse_move(to, Some(LEFT), none());
    (0..3).for_each(|_| desk.settles());
    assert!(far(dot(&mut desk, "wind"), to) < 1.5);
    let [tides, reef] = ["tides", "reef"].map(|name| dot(&mut desk, name));
    let came = (
        far(was[0], to) - far(tides, to),
        far(was[1], to) - far(reef, to),
    );
    assert!(came.0 > 40. && came.0 > came.1 + 25., "{came:?}");
    // Let go of it goes back to the others by itself, and nothing opened. The pointer, which rests or hardly moves,
    // is on none any more.
    desk.cx.simulate_mouse_up(to, LEFT, none());
    desk.is_read("Web of 5 memories");
    desk.cx
        .simulate_mouse_move(to + point(px(1.), px(0.)), None, none());
    desk.is_read("leads to 1");
    (0..12).for_each(|_| desk.settles());
    assert!(far(dot(&mut desk, "wind"), to) > 40.);
    desk.is_read("Web of 5 memories");
    assert!(!desk.is_shown("context/side"));
    // A press opens it, with the web where it was.
    let wind = dot(&mut desk, "wind");
    desk.cx.simulate_click(wind, none());
    desk.settles();
    desk.is_read("It turns at noon");
    assert!(desk.is_shown("web/dot/wind"));
    desk.is_told();
    // The keyboard is back in the web as that closes. Its arrows begin with one that is joined to most and go from one
    // to the next, and Enter opens that.
    let on = |desk: &mut Desk| told(desk, "wind, tides, reef, mole, quay");
    desk.click("context/close");
    assert!(on(&mut desk).starts_with("Group Web of 5 memories"));
    keys("right", desk.cx);
    let first = on(&mut desk);
    let joined = ["Group wind, 800", "Group tides, 3.0K"];
    assert!(joined.iter().any(|own| first.starts_with(own)), "{first}");
    let ways = ["left", "right", "up", "down"];
    let moved = ways.into_iter().find(|way| {
        keys(way, desk.cx);
        on(&mut desk) != first
    });
    assert!(moved.is_some(), "{first}");
    keys("enter", desk.cx);
    desk.settles();
    assert!(desk.is_shown("context/side"));
}

/// The wheel looks closer, about where the pointer is; all of it is a press away, and a project by its name.
#[gpui_kit::test]
fn the_web_is_looked_at_closer_and_as_a_whole(cx: &mut TestAppContext) {
    let mut desk = open(many_files(60), cx);
    desk.click("tab/Web");
    let all = dots(&mut desk);
    assert_eq!(all.len(), 62);
    let web = place("web", desk.cx).unwrap();
    let is_in = |(_, at): &(String, At)| web.contains(at);
    assert!(all.iter().all(is_in));
    // It has the room the page has, which scrolls for nothing.
    let bars = places("thumb/down/", desk.cx);
    let beside = |(_, at): &&(String, Bounds<Pixels>)| at.left() > web.left();
    assert!(web.size.height > px(380.), "{web:?}");
    assert_eq!(bars.iter().find(beside), None);
    // Closer by the wheel: what the pointer is on stays there, and the page behind it does as well.
    let (name, at) = all[7].clone();
    let own = |desk: &mut Desk| dots(desk).into_iter().find(|own| own.0 == name);
    crate::testing::wheel(&name, -240., desk.cx);
    let now = own(&mut desk).expect("it stays in sight").1;
    assert!((now.x - at.x).abs() < px(2.) && (now.y - at.y).abs() < px(2.));
    assert!(
        dots(&mut desk).len() < all.len(),
        "what is far from it is out of sight"
    );
    assert_eq!(place("web", desk.cx).unwrap(), web);
    desk.click("web/all");
    assert_eq!(dots(&mut desk), all);
    desk.click("web/smaller");
    let wide = |all: &[(String, At)]| {
        let x = || all.iter().map(|(_, at)| at.x.as_f32());
        x().fold(f32::MIN, f32::max) - x().fold(f32::MAX, f32::min)
    };
    assert!((wide(&dots(&mut desk)) / wide(&all) - 0.8).abs() < 0.02);
    // The ground is taken along as well.
    let before = dots(&mut desk);
    let from = web.origin + point(px(12.), web.size.height - px(12.));
    desk.cx.simulate_mouse_down(from, LEFT, none());
    let to = from + point(px(40.), px(-30.));
    desk.cx.simulate_mouse_move(to, Some(LEFT), none());
    desk.cx.simulate_mouse_up(to, LEFT, none());
    desk.settles();
    let after = dots(&mut desk);
    assert_eq!(after[0].1 - before[0].1, point(px(40.), px(-30.)));
    desk.click("web/group/0");
    assert_eq!(dots(&mut desk).len(), 62);
    // Those that were read come to rest where they were as the page is told anew.
    let rests = dots(&mut desk);
    desk.has_version(&format!("{KEPT}/note-3.md"), "two");
    desk.waits(46);
    assert_eq!(dots(&mut desk), rests);
}

/// Prints how long a frame of a web takes that is as large as that of a computer much is done on: 2,300 memories in
/// sixteen projects, the largest of which lead to three others each.
#[gpui_kit::test]
#[ignore = "times the web of a computer with thousands of memories"]
fn a_web_of_thousands_is_drawn(cx: &mut TestAppContext) {
    const MANY: [usize; 16] = [
        490, 270, 1_300, 46, 43, 34, 29, 24, 24, 22, 7, 5, 4, 3, 2, 1,
    ];
    let mut all = look();
    let first = all["items"].as_array().unwrap().len();
    let plain = all["projects"][1].clone();
    let mut from = first;
    let mut projects: Vec<Value> = Vec::new();
    for (at, many) in MANY.into_iter().enumerate() {
        let mut own = plain.clone();
        own["name"] = format!("project-{at}").into();
        projects.push(own);
        let memories = (0..many).map(|nth| {
            // Those of the third are Codex's, which lead nowhere.
            let leads = (0..if at == 2 { 0 } else { 3 })
                .map(|link| from + (nth * 7 + link * 31 + 1) % many);
            let leads: Vec<usize> = leads.filter(|to| *to != from + nth).collect();
            let path = format!("C:/Users/me/.claude/projects/C--p{at}/memory/note-{nth}.md");
            let used = used(nth % 5, (nth % 40) as i64);
            let more = json!({ "project": at, "leads": leads, "used": used });
            item(&path, "memory", "look", 200 + nth as u64 * 3, more)
        });
        let memories: Vec<Value> = memories.collect();
        all["items"].as_array_mut().unwrap().extend(memories);
        from += many;
    }
    all["projects"] = projects.into();
    let mut desk = open(all, cx);
    let began = Instant::now();
    desk.click("tab/Web");
    desk.waits(1);
    desk.is_shown("web/dot/note-7");
    println!("until it shows: {:?}", began.elapsed());
    let frames: u32 = std::env::var("FRAMES").map_or(120, |own| own.parse().unwrap());
    let took = |desk: &mut Desk, what: &str, does: &dyn Fn(f32, &mut VisualTestContext)| {
        // What tells the tests where everything lies is no part of what it takes.
        desk.cx.update(|_, cx| cx.remove_global::<Measures>());
        drawn();
        let began = Instant::now();
        for at in 0..frames {
            does(at as f32 / frames as f32, desk.cx);
            // As much later as a display of 240 Hz has its next frame.
            desk.cx
                .executor()
                .advance_clock(Duration::from_micros(4_167));
            desk.cx.update(|window, cx| window.simulate_next_frame(cx));
            desk.cx.run_until_parked();
        }
        println!(
            "{what}: {:?} a frame, {:?}",
            began.elapsed() / frames,
            drawn()
        );
        desk.cx.update(|_, cx| cx.set_global(Measures::default()));
    };
    let web_at = place("web", desk.cx).unwrap();
    took(&mut desk, "drawn again", &|_, cx| {
        cx.update(|window, _| window.refresh())
    });
    took(&mut desk, "the pointer over it", &|at, cx| {
        let on = web_at.origin + point(web_at.size.width * at, web_at.size.height * 0.5);
        cx.simulate_mouse_move(on, None, none());
    });
    let all = places("web/dot/", desk.cx);
    // One in the middle, where the project with the most links stands.
    let near = all.iter().map(|(_, own)| own.center());
    let off = |at: &At| far(*at, web_at.center());
    let near = near.min_by(|a, b| off(a).total_cmp(&off(b))).unwrap();
    desk.cx.simulate_mouse_down(near, LEFT, none());
    took(&mut desk, "a dot taken along", &|at, cx| {
        let turn = at * std::f32::consts::TAU;
        let to = near + point(px(90. * turn.cos()), px(90. * turn.sin()));
        cx.simulate_mouse_move(to, Some(LEFT), none());
    });
    desk.cx.simulate_mouse_up(near, LEFT, none());
    took(&mut desk, "let go of", &|_, _| {});
    // One of the project with the most of them, which lead nowhere.
    let own = web(&mut desk);
    let (x, y) = desk.cx.update(|_, cx| {
        let web = own.read(cx);
        let groups = web.made.groups.iter().enumerate();
        let (most, group) = groups.max_by_key(|(_, group)| group.count).unwrap();
        assert_eq!(group.count, 1_300);
        let one = web.shown.iter().find(|dot| dot.group == most).unwrap();
        web.view().place(one.at)
    });
    let one = web_at.origin + point(px(x), px(y));
    desk.cx.simulate_mouse_down(one, LEFT, none());
    took(&mut desk, "one of 1,300 taken along", &|at, cx| {
        let turn = at * std::f32::consts::TAU;
        let to = one + point(px(60. * turn.cos()), px(60. * turn.sin()));
        cx.simulate_mouse_move(to, Some(LEFT), none());
    });
    desk.cx.simulate_mouse_up(one, LEFT, none());
}

/// Each Standalone chat has a folder of its own. What they wrote stands together, by what the sidebar calls them.
#[gpui_kit::test]
fn what_standalone_chats_wrote_stands_together(cx: &mut TestAppContext) {
    let mut all = look();
    let ids = [
        "0b74ab4a-e761-4963-aff0-18032d282ede",
        "1d0aa900-07c3-455a-b506-24d05310d91b",
    ];
    for id in ids {
        let projects = all["projects"].as_array_mut().unwrap();
        projects.push(
            json!({ "name": id, "path": format!("C:/data/standalone/{id}"),
            "there": true, "claude": used(1, 0), "codex": used(0, 0) }),
        );
        let project = json!({ "project": projects.len() - 1 });
        let path = format!("C:/Users/me/.claude/projects/C--data-standalone-{id}/memory/note.md");
        let items = all["items"].as_array_mut().unwrap();
        items.push(item(&path, "memory", "look", 100, project));
    }
    let mut desk = open(all, cx);
    desk.click("tab/Web");
    desk.is_read("Standalone, 2 memories");
    desk.click("tab/Map");
    desk.is_read("Standalone, 200, 2 files");
    desk.click("context/area/standalone");
    desk.is_read("note, 100");
}

/// What was there is pressed while others are on their way: the window still shows the frame before, and hears it.
#[gpui_kit::test]
fn what_is_gone_is_pressed_for_nothing(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("tab/Web");
    let (wind, own) = (dot(&mut desk, "wind"), web(&mut desk));
    desk.cx.update(|window, cx| {
        own.update(cx, |web, _| web.begins_anew());
        for event in [
            down(wind),
            along(wind + point(px(40.), px(9.))),
            up(wind, LEFT),
        ] {
            window.dispatch_event(event, cx);
        }
    });
    desk.settles();
    assert!(!desk.is_shown("context/side") && !desk.is_shown("web/dot/wind"));
}

/// The memories of two projects stand together once their chats are found to have none.
#[gpui_kit::test]
fn projects_that_are_one_by_now_are_drawn_as_one(cx: &mut TestAppContext) {
    let mut all = look();
    let items = all["items"].as_array_mut().unwrap();
    items.retain(|own| own["kind"] != "memory");
    for at in 0..2 {
        let path = format!("C:/Users/me/.claude/projects/C--p{at}/memory/note-{at}.md");
        items.push(item(&path, "memory", "look", 400, json!({ "project": at })));
    }
    let mut desk = open(all, cx);
    desk.click("tab/Web");
    desk.is_read("harbour, 1 memory");
    {
        let mut look = desk.look.lock().unwrap();
        let ids = [
            "0b74ab4a-e761-4963-aff0-18032d282ede",
            "1d0aa900-07c3-455a-b506-24d05310d91b",
        ];
        for (at, id) in ids.into_iter().enumerate() {
            look["projects"][at]["name"] = json!(id);
            look["projects"][at]["path"] = json!(format!("C:/data/standalone/{id}"));
        }
    }
    desk.waits(46);
    desk.is_read("Standalone, 2 memories");
    assert_eq!(dots(&mut desk).len(), 2);
}

/// One that is let go of between two frames goes back as any other does, rather than lie where it was put down.
#[gpui_kit::test]
fn a_dot_put_down_at_once_goes_back(cx: &mut TestAppContext) {
    let mut desk = open(with(look(), &["reef", "mole"]), cx);
    desk.click("tab/Web");
    let [wind, reef] = ["wind", "reef"].map(|name| dot(&mut desk, name));
    desk.cx.update(|window, cx| {
        for event in [down(wind), along(reef), up(reef, LEFT)] {
            window.dispatch_event(event, cx);
        }
    });
    frames(&mut desk, 400);
    let [wind, reef] = ["wind", "reef"].map(|name| dot(&mut desk, name));
    assert!(far(wind, reef) > 14., "{wind:?} on {reef:?}");
    assert!(!desk.is_shown("context/side"));
}

/// Whoever wants no motion sees none, and waits for none: where the dots go is worked out beside the window.
#[gpui_kit::test]
fn without_motion_the_dots_are_back_at_once(cx: &mut TestAppContext) {
    let mut desk = open(with(look(), &["reef", "mole"]), cx);
    desk.click("tab/Web");
    desk.cx.update(|_, cx| cx.set_reduce_motion(true));
    let (wind, own) = (dot(&mut desk, "wind"), web(&mut desk));
    let to = wind + point(px(140.), px(-50.));
    desk.cx.simulate_mouse_down(wind, LEFT, none());
    desk.cx.simulate_mouse_move(to, Some(LEFT), none());
    frames(&mut desk, 30);
    assert!(far(dot(&mut desk, "wind"), to) < 1.5);
    desk.cx.update(|window, cx| {
        window.dispatch_event(up(to, LEFT), cx);
        window.draw(cx).clear(cx);
        let web = own.read(cx);
        assert!(web.settles && !web.made.forces.rests());
    });
    desk.cx.run_until_parked();
    let rests = desk.cx.update(|_, cx| own.read(cx).made.forces.rests());
    assert!(rests && far(dot(&mut desk, "wind"), to) > 40.);
}

/// Another computer's web stands alone from the first moment on, though it has a file of the same path.
#[gpui_kit::test]
fn another_computer_has_a_web_of_its_own(cx: &mut TestAppContext) {
    let mut desk = open(with(look(), &["reef"]), cx);
    desk.click("tab/Web");
    let (own, other) = (web(&mut desk), with(look(), &["keel", "mast"]));
    assert_eq!(dots(&mut desk).len(), 3);
    desk.staged.holds(CALL);
    desk.click("tab/Ubuntu");
    assert!(desk.cx.update(|_, cx| own.read(cx).made.nodes.is_empty()));
    desk.staged.answers(CALL, move |_| Ok(other.clone()));
    desk.waits(46);
    let names: Vec<String> = dots(&mut desk).into_iter().map(|own| own.0).collect();
    assert_eq!(names.len(), 4, "{names:?}");
    assert!(names.contains(&"web/dot/keel".into()) && !names.contains(&"web/dot/reef".into()));
}

/// Whoever goes elsewhere with a dot in hand lets go of it, though the web hears of no button.
#[gpui_kit::test]
fn who_leaves_lets_go(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("tab/Web");
    let (wind, own) = (dot(&mut desk, "wind"), web(&mut desk));
    desk.cx.simulate_mouse_down(wind, LEFT, none());
    let to = wind + point(px(90.), px(0.));
    desk.cx.simulate_mouse_move(to, Some(LEFT), none());
    let holds = |desk: &mut Desk| desk.cx.update(|_, cx| own.read(cx).held.is_some());
    assert!(holds(&mut desk));
    // Another page of Usage is elsewhere too, and so is another view of this one.
    desk.cx.update(|_, cx| frame::go_usage("costs", cx));
    assert!(!holds(&mut desk));
    desk.cx.update(|_, cx| frame::go_usage("context", cx));
    let takes = |desk: &mut Desk| {
        let wind = dot(desk, "wind");
        desk.cx.simulate_mouse_down(wind, LEFT, none());
        let to = wind + point(px(40.), px(0.));
        desk.cx.simulate_mouse_move(to, Some(LEFT), none());
    };
    takes(&mut desk);
    assert!(holds(&mut desk));
    desk.cx.update(|_, cx| {
        let files = own.read(cx).files.clone();
        files.update(cx, |files, cx| {
            files.view = Shown::Map;
            cx.notify();
        });
    });
    assert!(!holds(&mut desk));
    desk.click("tab/Web");
    takes(&mut desk);
    desk.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("one".into()), cx));
    });
    assert!(!holds(&mut desk));
    assert!(!desk.is_shown("context/side"));
}

/// The computer whose memories showed is there no more: those of another take their place as that is drawn, though nobody
/// said anything of the files.
#[gpui_kit::test]
fn a_computer_that_is_gone_takes_its_web_along(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("tab/Web");
    let own = web(&mut desk);
    let at = desk.cx.update(|_, cx| own.read(cx).at.clone());
    desk.cx.update(|_, cx| {
        own.update(cx, |web, cx| {
            web.at = Some("gone".into());
            cx.notify();
        });
    });
    desk.settles();
    assert_eq!(desk.cx.update(|_, cx| own.read(cx).at.clone()), at);
    assert!(desk.is_shown("web/dot/wind"));
}

/// The memory in hand is deleted meanwhile: nothing is held any more, and the others are told of as ever.
#[gpui_kit::test]
fn a_dot_that_goes_from_the_hand_leaves_the_others_be(cx: &mut TestAppContext) {
    let mut desk = open(with(look(), &["reef", "mole"]), cx);
    desk.click("tab/Web");
    let reef = dot(&mut desk, "reef");
    desk.cx.simulate_mouse_down(reef, LEFT, none());
    let to = reef + point(px(70.), px(20.));
    desk.cx.simulate_mouse_move(to, Some(LEFT), none());
    {
        let mut look = desk.look.lock().unwrap();
        let items = look["items"].as_array_mut().unwrap();
        items.retain(|own| own["name"] != "reef");
    }
    desk.waits(46);
    desk.cx.simulate_mouse_up(to, LEFT, none());
    let wind = dot(&mut desk, "wind");
    desk.cx.simulate_mouse_move(wind, None, none());
    desk.settles();
    assert!(desk.is_shown("web/told"));
    desk.is_read("When the wind turns");
}

/// A memory that says less by now is a smaller dot at once.
#[gpui_kit::test]
fn a_dot_shrinks_with_its_memory(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("tab/Web");
    let large = |desk: &mut Desk| place("web/dot/tides", desk.cx).unwrap().size.width;
    let before = large(&mut desk);
    {
        let mut look = desk.look.lock().unwrap();
        let mut items = look["items"].as_array_mut().unwrap().iter_mut();
        let own = items.find(|own| own["name"] == "tides").unwrap();
        (own["tokens"], own["version"]) = (json!(20), json!("two"));
    }
    desk.waits(46);
    assert!(large(&mut desk) < before * 0.7);
}

/// A memory that says more by now has the room for it, and what was on its way when the files changed goes on.
#[gpui_kit::test]
fn dots_that_grow_make_room(cx: &mut TestAppContext) {
    let names = ["reef", "mole", "quay", "keel", "mast", "helm"];
    let mut desk = open(with(look(), &names), cx);
    desk.click("tab/Web");
    {
        let mut look = desk.look.lock().unwrap();
        for own in look["items"].as_array_mut().unwrap() {
            if own["kind"] == "memory" {
                (own["tokens"], own["version"]) = (json!(8_100), json!("two"));
            }
        }
    }
    desk.waits(46);
    frames(&mut desk, 300);
    let own = web(&mut desk);
    let (dots, rests) = desk.cx.update(|_, cx| {
        let forces = &own.read(cx).made.forces;
        (forces.dots.clone(), forces.rests())
    });
    assert!(rests);
    for (at, one) in dots.iter().enumerate() {
        for other in &dots[at + 1..] {
            let far = (one.at.0 - other.at.0).hypot(one.at.1 - other.at.1);
            assert!(far > one.radius + other.radius, "{one:?} on {other:?}");
        }
    }
}

/// Every memory can be come to by the keyboard, whichever lie beside one another.
#[gpui_kit::test]
fn the_keyboard_comes_to_every_memory(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..15).map(|at| format!("n{at}")).collect();
    let large = |at: usize| if [2, 4, 6].contains(&at) { 1_900 } else { 200 };
    let mut desk = open(chain(&names, large), cx);
    desk.click("tab/Web");
    let own = web(&mut desk);
    desk.cx
        .update(|window, cx| own.read(cx).focus.clone().focus(window, cx));
    let on = |desk: &mut Desk| {
        let line = told(desk, &names.join(", "));
        let line = line.trim_start_matches("Group ").to_owned();
        line.split(',').next().unwrap().to_owned()
    };
    let mut come: Vec<String> = Vec::new();
    for _ in &names {
        keys("pagedown", desk.cx);
        come.push(on(&mut desk));
    }
    let first = come[0].clone();
    keys("pagedown", desk.cx);
    assert_eq!(on(&mut desk), first, "it goes around");
    keys("pageup", desk.cx);
    assert_eq!(&on(&mut desk), come.last().unwrap());
    keys("home", desk.cx);
    assert_eq!(on(&mut desk), first);
    keys("end", desk.cx);
    assert_eq!(&on(&mut desk), come.last().unwrap());
    come.sort();
    let mut all = names.clone();
    all.sort();
    assert_eq!(come, all);
}

/// The name of a project is over its dots: a press on it is none on one of them.
#[gpui_kit::test]
fn a_name_is_pressed_and_no_dot_beneath_it(cx: &mut TestAppContext) {
    let mut desk = open(chain(&["alone".into()], |_| 8_000), cx);
    desk.click("tab/Web");
    desk.click("web/smaller");
    let name = place("web/group/0", desk.cx).unwrap();
    let own = dot(&mut desk, "alone");
    // Its lower edge is so near to the dot that the pointer would be on that.
    let at = point(own.x, name.bottom() - px(1.));
    desk.cx.simulate_click(at, none());
    desk.settles();
    assert!(!desk.is_shown("context/side"));
    let own = web(&mut desk);
    let view = desk.cx.update(|_, cx| own.read(cx).view().z);
    assert_eq!(view, CLOSE, "it is shown as large as one is at most");
}

/// What is held stays beneath the pointer, and only the button that took it lets go of it.
#[gpui_kit::test]
fn what_is_held_stays_in_hand(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("tab/Web");
    let own = web(&mut desk);
    let wind = dot(&mut desk, "wind");
    desk.cx.simulate_mouse_move(wind, None, none());
    desk.cx.simulate_mouse_down(wind, LEFT, none());
    let view = |desk: &mut Desk| desk.cx.update(|_, cx| own.read(cx).view());
    let was = view(&mut desk);
    keys("-", desk.cx);
    assert_eq!(view(&mut desk), was);
    desk.cx.simulate_mouse_up(wind, MouseButton::Right, none());
    desk.settles();
    assert!(!desk.is_shown("context/side"));
    desk.cx.simulate_mouse_up(wind, LEFT, none());
    desk.settles();
    assert!(desk.is_shown("context/side"));
}

/// Wherever a dot lies, what is told of it is in the room: beside it, or over or below it in a narrow one.
#[gpui_kit::test]
fn what_is_told_of_a_dot_is_in_the_room(cx: &mut TestAppContext) {
    for words in [3, 60, 600] {
        let mut all = look();
        let items = all["items"].as_array_mut().unwrap();
        let own = items.iter_mut().find(|own| own["name"] == "wind").unwrap();
        own["about"] = vec!["harbours"; words].join(" ").into();
        let mut desk = open(all, cx);
        desk.click("tab/Web");
        let own = web(&mut desk);
        desk.cx.update(|_, cx| {
            own.update(cx, |web, _| {
                for wide in [250., 320., 500., 900.] {
                    web.lies.size = gpui_kit::size(px(wide), px(400.));
                    for x in 0..=20 {
                        for y in [40., 200., 360.] {
                            let at = web.shown[0].at;
                            let x = wide * x as f32 / 20.;
                            web.view = Some(View {
                                x: x - at.0,
                                y: y - at.1,
                                z: 1.,
                            });
                            web.tip.set(None);
                            let tip = web.tip(0, 12.);
                            let ([left, top, right, foot], corner) = (tip.part, tip.corner);
                            assert!(left >= 0. && right <= wide, "{left} to {right} of {wide}");
                            assert!(top >= 0. && foot <= 400., "{top} to {foot}, {corner:?}");
                            // It is as wide as it can be, and beside its dot where that has the room.
                            let most = TOLD.min(wide - 2. * FREE);
                            assert!((right - left - most).abs() < 0.01, "{left} to {right}");
                            let (by, most) = (web.shown[0].radius + OFF, right - left);
                            let has_side = x + by + most <= wide || x - by - most >= 0.;
                            assert_eq!(corner.right.is_some(), has_side, "{wide} at {x}");
                        }
                    }
                }
            });
        });
    }
}

/// What is told of a dot may be long: no name is written where it lies, which is what its part of the room says.
#[gpui_kit::test]
fn what_is_told_of_a_dot_lies_where_nothing_else_is_written(cx: &mut TestAppContext) {
    for words in [1, 12, 60, 220, 2_000] {
        let mut all = look();
        let items = all["items"].as_array_mut().unwrap();
        let own = items.iter_mut().find(|own| own["name"] == "wind").unwrap();
        own["about"] = vec!["harbours"; words].join(" ").into();
        let mut desk = open(all, cx);
        desk.click("tab/Web");
        let wind = dot(&mut desk, "wind");
        desk.cx.simulate_mouse_move(wind, None, none());
        desk.settles();
        let (told, room) = (
            place("web/told", desk.cx).unwrap(),
            place("web", desk.cx).unwrap(),
        );
        let own = web(&mut desk);
        let (_, tip) = desk.cx.update(|_, cx| own.read(cx).tip.get()).unwrap();
        let [left, top, right, foot] = tip.part;
        let from = told.origin - room.origin;
        let to = from + point(told.size.width, told.size.height);
        let [x, y] = [from, to].map(|at| (at.x.as_f32(), at.y.as_f32()));
        let is_in = x.0 > left - 1. && y.0 < right + 1. && x.1 > top - 1. && y.1 < foot + 1.;
        assert!(
            is_in,
            "{words}: {x:?} to {y:?} in {:?}, {}",
            tip.part, tip.is_long
        );
        assert_eq!(tip.is_long, words > 200, "{words}");
        desk.cx
            .simulate_mouse_move(room.origin - point(px(9.), px(9.)), None, none());
    }
}

/// Whoever looks at a project keeps it in sight as the files are read again, however much another has by then.
#[gpui_kit::test]
fn a_project_stays_in_sight_as_another_changes(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..6).map(|at| format!("n{at}")).collect();
    let with = |many: usize| {
        let mut all = chain(&names, |_| 400);
        let items = all["items"].as_array_mut().unwrap();
        let first = items.len();
        for at in 0..many {
            let path = format!("C:/Users/me/.claude/projects/C--pier/memory/other-{at}.md");
            let leads: Vec<usize> = (0..at.min(4)).map(|to| first + to).collect();
            let more = json!({ "project": 1, "leads": leads });
            items.push(item(&path, "memory", "look", 300, more));
        }
        all
    };
    let mut desk = open(with(2), cx);
    desk.click("tab/Web");
    // Out of sight of the others.
    desk.click("web/group/0");
    let own = |desk: &mut Desk| {
        let own = dots(desk).into_iter();
        own.filter(|(name, _)| name.starts_with("web/dot/n"))
            .collect::<Vec<_>>()
    };
    let before = own(&mut desk);
    assert_eq!(before.len(), names.len());
    *desk.look.lock().unwrap() = with(40);
    desk.waits(46);
    assert_eq!(own(&mut desk), before);
    frames(&mut desk, 300);
    assert_eq!(own(&mut desk), before);
    desk.click("web/all");
    assert_eq!(dots(&mut desk).len(), 46);
}

/// Each of these is a project with one memory of that name.
fn alone(names: &[&str]) -> Value {
    let mut all = look();
    let plain = all["projects"][1].clone();
    let items = all["items"].as_array_mut().unwrap();
    items.retain(|own| own["kind"] != "memory");
    let mut projects = Vec::new();
    for (at, name) in names.iter().enumerate() {
        let mut own = plain.clone();
        own["name"] = format!("project-{at}").into();
        projects.push(own);
        let path = format!("C:/Users/me/.claude/projects/C--p{at}/memory/{name}.md");
        items.push(item(&path, "memory", "look", 400, json!({ "project": at })));
    }
    all["projects"] = projects.into();
    all
}

/// The files are read again, and what comes of that goes to rest.
fn reads_again(desk: &mut Desk, all: Value) {
    *desk.look.lock().unwrap() = all;
    desk.waits(46);
    frames(desk, 300);
}

/// A project stays what it was though none of its memories is called as before.
#[gpui_kit::test]
fn a_project_stays_in_sight_as_its_memory_is_called_otherwise(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..18).map(|at| format!("n{at}")).collect();
    let mut names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut desk = open(alone(&names), cx);
    desk.click("tab/Web");
    desk.click("web/group/2");
    let before = dot(&mut desk, "n2");
    names[2] = "called-otherwise";
    reads_again(&mut desk, alone(&names));
    let now = dot(&mut desk, "called-otherwise");
    assert!(far(now, before) < 40., "{now:?} was {before:?}");
}

/// The project that was brought close by its name is the one its reader looks at, though a dot of another lies nearer to
/// the middle of that.
#[gpui_kit::test]
fn what_was_brought_close_keeps_its_place(cx: &mut TestAppContext) {
    let with = |count: usize| {
        let mut all = alone(&["a", "b"]);
        let items = all["items"].as_array_mut().unwrap();
        for at in 0..18 {
            let path = format!("C:/Users/me/.claude/projects/C--p0/memory/more-{at}.md");
            items.push(item(&path, "memory", "look", 400, json!({ "project": 0 })));
        }
        for at in 0..count {
            let path = format!("C:/Users/me/.claude/projects/C--p1/memory/other-{at}.md");
            items.push(item(&path, "memory", "look", 400, json!({ "project": 1 })));
        }
        all
    };
    let mut desk = open(with(0), cx);
    desk.click("tab/Web");
    let own = web(&mut desk);
    // The other's only dot rests among those of the first, by its middle.
    desk.cx.update(|_, cx| {
        own.update(cx, |web, cx| {
            let first = web.shown.iter().filter(|dot| dot.group == 0);
            let [left, top, right, foot] = around(first).unwrap();
            let middle = ((left + right) / 2., (top + foot) / 2.);
            let at = web
                .made
                .forces
                .dots
                .iter()
                .position(|dot| dot.group == 1)
                .unwrap();
            web.made.forces.holds(at, middle);
            web.made.forces.lets_go();
            web.made.forces.rests_here();
            web.shown = Rc::new(web.made.forces.shown(1.));
            web.stands += 1;
            cx.notify();
        });
    });
    desk.click("web/group/0");
    let first = |desk: &mut Desk| {
        let own = dots(desk).into_iter();
        own.filter(|(name, _)| name.contains("more-"))
            .collect::<Vec<_>>()
    };
    let before = first(&mut desk);
    reads_again(&mut desk, with(15));
    let now = first(&mut desk);
    assert_eq!((before.len(), now.len()), (18, 18));
    for ((name, was), (_, now)) in before.iter().zip(now) {
        assert!(far(*was, now) < 1., "{name}: {was:?} and {now:?}");
    }
    // Whoever looks closer from there has what lies in the middle before them.
    desk.cx.update(|_, cx| {
        own.update(cx, |web, cx| {
            assert!(web.close.is_some());
            web.zooms(1.25, cx);
            assert!(web.close.is_none());
        });
    });
}

/// A web that is worked out for whoever looks at one project is so once more where they go to another meanwhile.
#[gpui_kit::test]
fn who_goes_to_another_project_meanwhile_has_that_keep_its_place(cx: &mut TestAppContext) {
    let mut desk = open(alone(&["a", "b"]), cx);
    desk.click("tab/Web");
    let own = web(&mut desk);
    for goes in [false, true] {
        let turn = desk.cx.update(|_, cx| {
            own.update(cx, |web, cx| {
                web.shows(1, cx);
                // Its files were read again, which lead to others.
                (web.of, web.made.links) = (None, Rc::new(vec![(0, 1)]));
                web.reads(cx);
                if goes {
                    web.shows(0, cx);
                }
                web.turn
            })
        });
        desk.cx.run_until_parked();
        let now = desk.cx.update(|_, cx| {
            let web = own.read(cx);
            (web.turn, web.made.links.len(), web.looked_at())
        });
        assert_eq!(now, (turn + u64::from(goes), 0, Some(usize::from(!goes))));
    }
}

/// The names of the projects answer nothing while something is taken over them.
#[gpui_kit::test]
fn a_name_does_not_light_up_beneath_what_is_taken_along(cx: &mut TestAppContext) {
    let mut desk = open(alone(&["a", "b"]), cx);
    desk.click("tab/Web");
    let (from, name) = (dot(&mut desk, "a"), place("web/group/1", desk.cx).unwrap());
    let is_lit = |desk: &mut Desk| {
        desk.cx.run_until_parked();
        desk.cx.update(|window, cx| {
            let (color, scale) = (cx.look().surface_3, window.scale_factor());
            let mut quads = window.rendered_scene().quads.iter();
            quads.any(|quad| {
                let lies = quad.bounds.map(|side| px(side.as_f32() / scale));
                name.contains(&lies.center()) && quad.background.as_solid() == Some(color)
            })
        })
    };
    desk.cx.simulate_mouse_move(name.center(), None, none());
    assert!(is_lit(&mut desk));
    desk.cx.simulate_mouse_move(from, None, none());
    // Also where it is gone over before the next frame.
    let own = web(&mut desk);
    desk.cx.update(|window, cx| {
        for event in [down(from), along(name.center())] {
            window.dispatch_event(event, cx);
        }
        // Nor does the keyboard bring another close meanwhile, from beneath the pointer.
        let view = own.read(cx).view;
        own.update(cx, |web, cx| web.shows(1, cx));
        assert!(own.read(cx).view == view && own.read(cx).close.is_none());
    });
    assert!(!is_lit(&mut desk));
    frames(&mut desk, 3);
    assert!(!is_lit(&mut desk));
    desk.cx.simulate_mouse_up(name.center(), LEFT, none());
    // It is gone back to by who lets go of that there.
    frames(&mut desk, 300);
    desk.cx.simulate_mouse_move(name.center(), None, none());
    assert!(is_lit(&mut desk));
}

/// A dot that stands out over the name of a project is what a press there is for.
#[gpui_kit::test]
fn a_dot_over_a_name_is_pressed_and_not_that(cx: &mut TestAppContext) {
    let mut desk = open(alone(&["a"]), cx);
    desk.click("tab/Web");
    let own = web(&mut desk);
    let (room, from) = (place("web", desk.cx).unwrap(), dot(&mut desk, "a"));
    // The ground is taken along until the name has no room but over the dot.
    let to = point(from.x, room.top() + px(20.));
    let ground = from + point(px(120.), px(90.));
    desk.cx.simulate_mouse_down(ground, LEFT, none());
    desk.cx
        .simulate_mouse_move(ground + (to - from), Some(LEFT), none());
    desk.cx
        .simulate_mouse_up(ground + (to - from), LEFT, none());
    frames(&mut desk, 3);
    let name = place("web/group/0", desk.cx).unwrap();
    let at = dot(&mut desk, "a");
    assert!(name.contains(&at), "{name:?} {at:?}");
    // The wheel tells of the dot where the name had the pointer.
    desk.cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(8.))),
        ..ScrollEvent::default()
    });
    desk.cx.run_until_parked();
    assert!(desk.cx.update(|_, cx| own.read(cx).near.is_some()));
    desk.cx.simulate_click(at, none());
    desk.settles();
    let told = desk.cx.update(|_, cx| {
        let web = own.read(cx);
        (web.opened(cx), web.close.clone())
    });
    assert_eq!(told, (Some(0), None));
    // Beside the dot, however near, the name is pressed that shows there, also before the next frame.
    let by = desk.cx.update(|_, cx| {
        let web = own.read(cx);
        web.shown[0].radius * web.view().z
    });
    let (at, name) = (dot(&mut desk, "a"), place("web/group/0", desk.cx).unwrap());
    let beside = point(at.x + px(by + 5.), name.top().max(at.y));
    assert!(name.contains(&beside), "{name:?} {beside:?}");
    desk.cx.simulate_mouse_move(at, None, none());
    desk.cx.run_until_parked();
    desk.cx.update(|window, cx| {
        let goes = MouseMoveEvent {
            position: beside,
            ..MouseMoveEvent::default()
        };
        for event in [
            PlatformInput::MouseMove(goes),
            down(beside),
            up(beside, LEFT),
        ] {
            window.dispatch_event(event, cx);
        }
    });
    desk.cx.run_until_parked();
    assert!(desk.cx.update(|_, cx| own.read(cx).close.is_some()));
}

/// What is before its reader is what keeps its place, also where that rests far from its own.
#[gpui_kit::test]
fn what_its_reader_looks_at_keeps_its_place(cx: &mut TestAppContext) {
    let with = |many: usize| {
        let mut all = alone(&["a", "b"]);
        let items = all["items"].as_array_mut().unwrap();
        for at in 0..many {
            let path = format!("C:/Users/me/.claude/projects/C--p0/memory/more-{at}.md");
            items.push(item(&path, "memory", "look", 400, json!({ "project": 0 })));
        }
        all
    };
    let mut desk = open(with(0), cx);
    desk.click("tab/Web");
    reads_again(&mut desk, with(18));
    let room = place("web", desk.cx).unwrap();
    let (own, to) = (dot(&mut desk, "b"), room.origin + point(px(60.), px(60.)));
    desk.cx.simulate_mouse_down(own, LEFT, none());
    desk.cx.simulate_mouse_move(to, Some(LEFT), none());
    desk.cx.simulate_mouse_up(to, LEFT, none());
    frames(&mut desk, 300);
    desk.click("web/group/1");
    let before = dot(&mut desk, "b");
    reads_again(&mut desk, with(60));
    let now = dot(&mut desk, "b");
    assert!(far(now, before) < 1., "{now:?} was {before:?}");
}

/// A dot that goes from beneath a pointer that rests is told of no more, also where it does not move by itself: all of
/// the web is shown, of which there is less by now.
#[gpui_kit::test]
fn a_dot_is_told_of_as_long_as_the_pointer_is_on_it(cx: &mut TestAppContext) {
    let mut desk = open(alone(&["a", "b"]), cx);
    desk.click("tab/Web");
    let own = dot(&mut desk, "a");
    desk.cx.simulate_mouse_move(own, None, none());
    desk.settles();
    assert!(desk.is_shown("web/told"));
    reads_again(&mut desk, alone(&["a"]));
    assert!(far(dot(&mut desk, "a"), own) > 20.);
    assert!(!desk.is_shown("web/told"));
}

/// What stands over the web comes and goes while something is held, which stays beneath a pointer that rests, and what
/// went from beneath one is told of no more.
#[gpui_kit::test]
fn what_is_held_stays_beneath_a_pointer_that_rests(cx: &mut TestAppContext) {
    let mut desk = open(with(look(), &["reef", "mole"]), cx);
    desk.click("tab/Web");
    let top = |desk: &mut Desk| place("web", desk.cx).unwrap().top();
    let was = top(&mut desk);
    // Its computer does not answer for a while, which stands over all else.
    let goes_away = |desk: &mut Desk| {
        desk.staged.holds(CALL);
        desk.waits(46);
        desk.staged.release(CALL, Err("It is away.".into()));
        desk.settles();
        desk.is_read("It is away.");
    };
    let wind = dot(&mut desk, "wind");
    desk.cx.simulate_mouse_move(wind, None, none());
    desk.settles();
    assert!(desk.is_shown("web/told"));
    goes_away(&mut desk);
    assert!(top(&mut desk) > was + px(20.));
    assert!(!desk.is_shown("web/told"));
    // As it comes back a dot is held.
    let wind = dot(&mut desk, "wind");
    let to = wind + point(px(70.), px(-20.));
    desk.cx.simulate_mouse_down(wind, LEFT, none());
    desk.cx.simulate_mouse_move(to, Some(LEFT), none());
    desk.staged.lets_go(CALL);
    desk.waits(46);
    assert_eq!(top(&mut desk), was);
    assert!(far(dot(&mut desk, "wind"), to) < 1.5);
    desk.cx.simulate_mouse_up(to, LEFT, none());
    frames(&mut desk, 300);
    // So is the ground.
    let from = place("web", desk.cx).unwrap().origin + point(px(12.), px(300.));
    desk.cx.simulate_mouse_down(from, LEFT, none());
    desk.cx
        .simulate_mouse_move(from + point(px(30.), px(-10.)), Some(LEFT), none());
    desk.settles();
    let before = dots(&mut desk);
    goes_away(&mut desk);
    assert!(top(&mut desk) > was + px(20.));
    for ((name, was), (_, now)) in before.iter().zip(dots(&mut desk)) {
        assert!(far(*was, now) < 0.5, "{name}: {was:?} and {now:?}");
    }
}

/// Once the web can be no smaller the wheel scrolls the page, which a low window needs.
#[gpui_kit::test]
fn the_wheel_is_the_pages_where_the_web_has_no_use_for_it(cx: &mut TestAppContext) {
    let mut desk = open(many_files(60), cx);
    desk.cx.simulate_resize(gpui_kit::size(px(1200.), px(420.)));
    desk.settles();
    desk.click("tab/Web");
    let before = place("web", desk.cx).unwrap();
    let position = before.origin + point(px(300.), px(60.));
    let turns = |desk: &mut Desk| {
        desk.cx.simulate_mouse_move(position, None, none());
        desk.cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-300.))),
            ..ScrollEvent::default()
        });
        desk.settles();
    };
    turns(&mut desk);
    assert_eq!(place("web", desk.cx).unwrap().top(), before.top());
    (0..8).for_each(|_| turns(&mut desk));
    let after = place("web", desk.cx).unwrap();
    assert!(
        after.top() < before.top() - px(20.),
        "{after:?} after {before:?}"
    );
}

/// While a dot is taken along nothing is drawn again but what moves, and the names of the projects stay where they are.
#[gpui_kit::test]
fn what_rests_is_not_drawn_again_as_a_dot_is_taken_along(cx: &mut TestAppContext) {
    let mut all = many_files(40);
    let items = all["items"].as_array_mut().unwrap();
    for at in 0..30 {
        let path = format!("C:/Users/me/.claude/projects/C--pier/memory/other-{at}.md");
        items.push(item(&path, "memory", "look", 300, json!({ "project": 1 })));
    }
    let mut desk = open(all, cx);
    desk.click("tab/Web");
    let names = |desk: &mut Desk| places("web/group/", desk.cx);
    let (own, other, heads) = (
        dot(&mut desk, "note-3"),
        dot(&mut desk, "other-9"),
        names(&mut desk),
    );
    assert_eq!(heads.len(), 2);
    desk.cx.simulate_mouse_move(own, None, none());
    desk.cx.simulate_mouse_down(own, LEFT, none());
    let to = |at: usize| own + point(px(6. * at as f32), px(-30.));
    // The first of them has its own group leave what rests.
    for at in 0..3 {
        desk.cx.simulate_mouse_move(to(at), Some(LEFT), none());
        frames(&mut desk, 1);
    }
    drawn();
    for at in 3..30 {
        desk.cx.simulate_mouse_move(to(at), Some(LEFT), none());
        frames(&mut desk, 1);
    }
    let parts = drawn();
    let of = |name: &str| parts.get(name).copied().unwrap_or_default();
    assert!(of("usage/context/web") >= 27, "{parts:?}");
    assert_eq!(of("usage/context/web/rests"), 0, "{parts:?}");
    assert_eq!(of("usage/context/web/names"), 0, "{parts:?}");
    assert_eq!(names(&mut desk), heads);
    assert_eq!(dot(&mut desk, "other-9"), other);
}

#[test]
fn a_view_shows_all_of_it_and_goes_closer_about_a_point() {
    let view = View::of([-100., -50., 100., 50.], (868., 400.), WHOLE);
    assert_eq!(view.z, WHOLE);
    assert_eq!(view.place((0., 0.)), (434., 200.));
    let wide = View::of([-1000., -50., 1000., 50.], (868., 400.), WHOLE);
    assert!((wide.z - 0.4).abs() < 1e-6);
    let about = (100., 90.);
    let before = view.back(about);
    let closer = view.zoomed(2., about);
    let after = closer.back(about);
    assert!((before.0 - after.0).abs() < 1e-3 && (before.1 - after.1).abs() < 1e-3);
    assert_eq!(closer.z, 3.);
    assert_eq!(view.zoomed(100., about).z, ZOOMS[1]);
}

#[test]
fn a_larger_memory_is_a_larger_dot() {
    assert!(radius_of(0) < radius_of(500) && radius_of(500) < radius_of(5_000));
    assert_eq!(radius_of(20_000), radius_of(900_000));
}
