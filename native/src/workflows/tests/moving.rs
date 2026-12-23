//! What a frame draws, and how long it takes, while a graph moves with everything open beside it.
use super::*;
use crate::ui::Measures;
use gpui_kit::point;
use std::time::{Duration, Instant};

/// What a frame takes at most here, on a busy computer too: the app has 4.2 ms at 240 Hz, and takes a part
/// of what this build does.
const MOST: Duration = Duration::from_millis(40);

/// The cards in sight, by their names.
fn cards(shown: &mut Shown) -> BTreeMap<String, Bounds<Pixels>> {
    shown.place("");
    shown.cx.update(|_, cx| {
        let places = cx.global::<Measures>().0.iter();
        let cards = places.filter(|(name, _)| name.starts_with("card/"));
        cards.map(|(name, at)| (name.to_string(), *at)).collect()
    })
}

/// Moves the graph for a while with the wheel's button, which takes it wherever it goes down, and says
/// how long the middle one of its frames took: what the pointer changes and all of the window drawn for
/// it.
fn drags(shown: &mut Shown, name: &str) -> Duration {
    let graph = shown.place(name).expect("a graph shows");
    let before = cards(shown);
    // At its left, where a step's settings do not lie over it when it is narrow.
    let from = point(graph.left() + px(40.), graph.center().y);
    let none = Modifiers::default();
    let held = MouseButton::Middle;
    shown.cx.simulate_mouse_move(from, None, none);
    shown.cx.simulate_mouse_down(from, held, none);
    let mut took = Vec::new();
    let mut by = point(px(0.), px(0.));
    for frame in 0..80 {
        by = point(px(frame as f32 * 1.5), px(-(frame as f32)));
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
        for side in ["step-settings", "workflow-settings", "history"] {
            assert!(!laid.contains_key(side), "{side} is laid out again");
        }
    });
    shown.cx.simulate_mouse_up(from + by, held, none);
    settle(shown.cx);
    // The whole graph went along.
    let after = cards(shown);
    let mut both = before.iter().filter_map(|(name, was)| {
        let is = after.get(name)?;
        Some((name, is.origin - was.origin))
    });
    let went = |moved: gpui_kit::Point<Pixels>| (moved - by).magnitude() < 2.;
    assert!(both.clone().count() > 0, "a card stays in sight");
    if let Some((card, moved)) = both.find(|(_, moved)| !went(*moved)) {
        panic!("{card} went by {moved:?}, and the pointer by {by:?}");
    }
    took.sort();
    took[took.len() / 2]
}

/// The pictures' workspace with a workflow of `count` steps too, ten beside each other in a row.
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
    let alone = drags(&mut shown, "Workflow steps");
    shown.click("card/draft");
    let settings = drags(&mut shown, "Workflow steps");
    shown.click("chat");
    let both = drags(&mut shown, "Workflow steps");
    shown.go("Make the sound effects, running");
    let mission = drags(&mut shown, "Dynamic workflow graph");
    println!(
        "a frame takes {alone:?} alone, {settings:?} with a step's settings, {both:?} with the chat too, {mission:?} for a dynamic one"
    );
    let most = [alone, settings, both, mission].into_iter().max().unwrap();
    assert!(most < MOST, "{most:?}");
}

#[gpui_kit::test]
fn a_graph_of_hundreds_moves_beside_the_settings_of_a_step(cx: &mut TestAppContext) {
    let mut shown = open(with_steps(300), cx);
    shown.go("Hundreds");
    let alone = drags(&mut shown, "Workflow steps");
    shown.click("settings");
    let own = drags(&mut shown, "Workflow steps");
    let middle = shown.place("Workflow steps").unwrap().center();
    let near = |at: &Bounds<Pixels>| (at.center() - middle).magnitude();
    let nearest = cards(&mut shown).into_iter();
    let nearest = nearest.min_by(|(_, a), (_, b)| near(a).total_cmp(&near(b)));
    shown.click(&nearest.expect("a card shows").0);
    assert!(shown.has("value/s299.output"), "it can name every other");
    let step = drags(&mut shown, "Workflow steps");
    println!(
        "of 300 steps, a frame takes {alone:?} alone, {own:?} with its settings, {step:?} with a step's"
    );
    let most = alone.max(own).max(step);
    assert!(most < MOST, "{most:?}");
}
