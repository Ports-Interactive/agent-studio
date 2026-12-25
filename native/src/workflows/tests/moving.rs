//! What a frame draws, and how long it takes, while a graph moves with everything open beside it.
use super::*;
use crate::ui::Measures;
use gpui_kit::point;
use std::time::{Duration, Instant};

/// What a frame takes at most here, on a busy computer too: the app has 4.2 ms at 240 Hz, and takes a part
/// of what this build does.
const MOST: Duration = Duration::from_millis(40);

/// What the panel holds, by the names of its parts.
const BESIDE: [&str; 5] = ["about", "prompt", "Its answer", "Tasks", "facts"];

/// The cards in sight, by their names.
fn cards(shown: &mut Shown) -> BTreeMap<String, Bounds<Pixels>> {
    let cards = crate::testing::places("card/", shown.cx);
    cards.into_iter().collect()
}

/// Moves the graph for a while with the pointer, and says how long the middle one of its frames took: what
/// the pointer changes and all of the window drawn for it.
fn drags(shown: &mut Shown, name: &str) -> Duration {
    let graph = shown.place(name).expect("a graph shows");
    let held_beside: Vec<&str> = BESIDE.into_iter().filter(|part| shown.has(part)).collect();
    let before = cards(shown);
    let from = point(graph.left() + px(12.), graph.bottom() - px(90.));
    let none = Modifiers::default();
    let held = MouseButton::Middle;
    shown.cx.simulate_mouse_move(from, None, none);
    shown.cx.simulate_mouse_down(from, held, none);
    let mut took = Vec::new();
    let mut by = point(px(0.), px(0.));
    for frame in 0..80 {
        by = point(px(0.), px(-(frame as f32) * 1.5));
        if frame == 40 {
            shown
                .cx
                .update(|_, cx| cx.global_mut::<Measures>().0.clear());
        }
        let began = Instant::now();
        shown.cx.simulate_mouse_move(from + by, Some(held), none);
        took.push(began.elapsed());
    }
    // What lies beside it stands still meanwhile, and is not laid out again.
    shown.cx.update(|_, cx| {
        let laid = &cx.global::<Measures>().0;
        assert!(laid.contains_key(name), "the graph is drawn");
        for part in &held_beside {
            assert!(!laid.contains_key(*part), "{part} is laid out again");
        }
    });
    shown.cx.simulate_mouse_up(from + by, held, none);
    settle(shown.cx);
    // All that is in sight went along, as far as there is more of the graph to see.
    let after = cards(shown);
    let went = before
        .iter()
        .filter_map(|(name, was)| Some(after.get(name)?.origin - was.origin));
    let went: Vec<_> = went.collect();
    assert!(!went.is_empty(), "a card stays in sight");
    let first = went[0];
    assert!(
        went.iter().all(|own| (*own - first).magnitude() < 2.),
        "{went:?}"
    );
    took.sort();
    took[took.len() / 2]
}

/// The pictures' workspace with a workflow of `count` steps too, one after another in ten rows.
fn with_steps(count: usize) -> Value {
    workspace(|workspace| {
        let docs = &mut workspace["answers"]["workflow_store"]["docs"];
        let docs = docs.as_array_mut().unwrap();
        let known = docs
            .iter()
            .find(|doc| doc["title"] == "Every step" && doc["kind"] == "definition");
        let mut long = known.expect("it is there").clone();
        let id = "00000000-0000-4000-8000-000000000300";
        (long["id"], long["title"]) = (id.into(), "Hundreds".into());
        let step = |at: usize| {
            let (kind, config) = match at {
                0 => ("start", json!({})),
                _ => (
                    "agent",
                    json!({ "prompt": "Go on from {{previous.output}}." }),
                ),
            };
            json!({
                "id": format!("s{at}"), "key": format!("s{at}"), "type": kind,
                "title": format!("Step {at}"), "config": config,
                "position": { "x": (at % 10) as f64 * 290., "y": (at / 10) as f64 * 170. },
            })
        };
        let edge = |at: usize| {
            let from = at.saturating_sub(10);
            json!({
                "id": format!("e{at}"), "source": format!("s{from}"), "sourcePort": "out",
                "target": format!("s{at}"),
            })
        };
        let body = long["body"].as_object_mut().unwrap();
        body.remove("assistant");
        body.insert("name".into(), "Hundreds".into());
        let nodes: Vec<Value> = (0..count).map(step).collect();
        let edges: Vec<Value> = (1..count).map(edge).collect();
        body.insert("graph".into(), json!({ "nodes": nodes, "edges": edges }));
        docs.push(long);
    })
}

#[gpui_kit::test]
fn a_graph_moves_with_everything_open_beside_it(cx: &mut TestAppContext) {
    let mut shown = show("Ship a change", cx);
    let whole = drags(&mut shown, "The graph");
    shown.click("card/draft");
    let step = drags(&mut shown, "The graph");
    shown.presses("Chat");
    let chat = drags(&mut shown, "The graph");
    shown.go("Make the sound effects, running");
    let goal = drags(&mut shown, "What the run did");
    println!(
        "a frame takes {whole:?} beside the workflow, {step:?} beside a step, {chat:?} beside its chat, {goal:?} for one with a goal"
    );
    let most = [whole, step, chat, goal].into_iter().max().unwrap();
    assert!(most < MOST, "{most:?}");
}

#[gpui_kit::test]
fn a_graph_of_hundreds_moves_beside_the_settings_of_a_step(cx: &mut TestAppContext) {
    let mut shown = open(with_steps(300), cx);
    shown.go("Hundreds");
    let whole = drags(&mut shown, "The graph");
    let middle = shown.place("The graph").unwrap().center();
    let near = |at: &Bounds<Pixels>| (at.center() - middle).magnitude();
    let nearest = cards(&mut shown).into_iter();
    let nearest = nearest.min_by(|(_, a), (_, b)| near(a).total_cmp(&near(b)));
    shown.click(&nearest.expect("a card shows").0);
    let step = drags(&mut shown, "The graph");
    println!("of 300 steps, a frame takes {whole:?} beside the workflow, {step:?} beside a step");
    let most = whole.max(step);
    // All of its steps are in sight at once.
    assert!(most < MOST * 3, "{most:?}");
}

/// One far too wide to be read whole opens where it begins, at a size that reads. All of it shows once that
/// is asked for, as boxes one can press, and its first step again with the next press.
#[gpui_kit::test]
fn a_wide_graph_opens_where_it_begins(cx: &mut TestAppContext) {
    let wide = workspace(|workspace| {
        let docs = &mut workspace["answers"]["workflow_store"]["docs"];
        let docs = docs.as_array_mut().unwrap();
        let known = docs
            .iter()
            .find(|doc| doc["title"] == "Every step" && doc["kind"] == "definition");
        let mut wide = known.expect("it is there").clone();
        let id = "00000000-0000-4000-8000-000000000301";
        (wide["id"], wide["title"]) = (id.into(), "Wide".into());
        let node = |id: String, kind: &str| {
            json!({ "id": id, "key": id, "type": kind, "title": id, "config": {},
                "position": { "x": 0, "y": 0 } })
        };
        let lanes = 30;
        let mut nodes = vec![node("begin".into(), "start")];
        nodes.extend((0..lanes).map(|at| node(format!("lane{at}"), "agent")));
        let edges = (0..lanes).map(|at| {
            json!({ "id": format!("e{at}"), "source": "begin", "sourcePort": "out", "target": format!("lane{at}") })
        });
        let edges: Vec<Value> = edges.collect();
        let body = wide["body"].as_object_mut().unwrap();
        body.remove("assistant");
        body.insert("name".into(), "Wide".into());
        body.insert("graph".into(), json!({ "nodes": nodes, "edges": edges }));
        docs.push(wide);
    });
    let mut shown = open(wide, cx);
    shown.go("Wide");
    let graph = shown.place("The graph").unwrap();
    let first = shown.place("card/begin").unwrap();
    assert!(
        (first.center().x - graph.center().x).abs() < px(2.),
        "{first:?} in {graph:?}"
    );
    assert!(
        (first.size.width - px(232. * 0.6)).abs() < px(1.),
        "{first:?}"
    );
    assert!(shown.shows("60%"));
    shown.click("graph/all");
    for card in ["card/lane0", "card/lane29"] {
        let at = shown.place(card).unwrap();
        assert!(
            graph.contains(&at.center()),
            "{card} at {at:?} in {graph:?}"
        );
    }
    shown.click("card/lane29");
    assert!(shown.beside("Try it"), "its settings show");
    shown.click("graph/all");
    assert!(shown.shows("60%"));
}

/// Opens each workflow of a copy of an app's store, moves it and zooms it, and says how long that takes:
/// `REAL_FLOWS=<copy of the app's data>/workflows cargo test --lib workflows_of_a_copy -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore = "opens the workflows of a copy of the user's, which REAL_FLOWS names"]
fn workflows_of_a_copy_open_move_and_zoom(cx: &mut TestAppContext) {
    let folder =
        std::env::var("REAL_FLOWS").expect("REAL_FLOWS names a copy of an app's workflows");
    let mut names = Vec::new();
    let real = workspace(|workspace| {
        let docs = &mut workspace["answers"]["workflow_store"]["docs"];
        let docs = docs.as_array_mut().unwrap();
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.starts_with("doc-") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let mut doc: Value = serde_json::from_str(&text).unwrap();
            let steps = doc["body"]["graph"]["nodes"].as_array().map_or(0, Vec::len);
            if steps > 2 {
                doc["title"] = doc["body"]["name"].clone();
                names.push((steps, doc["title"].as_str().unwrap().to_owned()));
                docs.push(doc);
            }
        }
    });
    let mut shown = open(real, cx);
    names.sort();
    for (steps, name) in names {
        let began = Instant::now();
        shown.go(&name);
        let opened = began.elapsed();
        let moved = drags(&mut shown, "The graph");
        let mut zoomed = Vec::new();
        for button in [
            "graph/larger",
            "graph/smaller",
            "graph/smaller",
            "graph/larger",
        ] {
            let began = Instant::now();
            shown.click(button);
            zoomed.push(began.elapsed());
        }
        let began = Instant::now();
        shown.click("graph/all");
        let all = began.elapsed();
        println!(
            "{steps} steps: opens in {opened:?}, a frame of it moved {moved:?}, zoomed {zoomed:?}, all of it {all:?}"
        );
    }
}
