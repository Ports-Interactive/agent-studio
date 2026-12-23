//! The page of a screen: with what its own page shows in the window, and in the states it has without
//! one.
use super::NOW;
use agent_studio_native::{
    look::HasLook,
    model::{HasModel, Model, Place},
    screens,
    ui::measured,
    web::Phase,
};
use futures::FutureExt;
use gpui_kit::{
    AnyElement, AnyView, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use serde_json::{Value, json};

/// A computer that is there and one that is not, whose screens answer by their ids.
fn stage(cx: &mut App) {
    let workspace = json!({
        "installation": { "id": "here", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "away", "name": "Laptop" }],
            "environments": [
                { "id": "here", "computerId": "pc", "name": "Windows", "platform": "windows" },
                { "id": "away", "computerId": "away", "name": "Linux", "platform": "linux" },
            ],
            "accounts": [], "connections": [],
        },
        "conversations": [],
    });
    let staged = Model::stage(workspace, NOW, cx);
    staged.answers_in_time("manage_screen", |asked| {
        let request = &asked["request"];
        let answer: Result<Value, String> = match (request["op"].as_str(), &request["id"]) {
            (Some("read"), id) if id == "opens" => {
                return futures::future::pending().boxed();
            }
            (Some("read"), id) if id == "builds" => Ok(json!({
                "id": "builds", "revision": 1, "title": "Build status", "environmentId": "here",
                "html": include_str!("../../samples/screen.html"),
            })),
            (Some("read"), _) => Err("This screen is no longer on this computer.".into()),
            _ => Ok(json!({ "screens": [], "groups": [], "values": {}, "jobs": [] })),
        };
        futures::future::ready(answer).boxed()
    });
}

fn page(environment: &'static str, id: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    screens::page(environment.into(), id.into(), window, cx)
}

pub struct State(Vec<(SharedString, AnyView)>);

/// Opens the screen of the scene `name`, or those of its states.
pub fn open(name: &str, window: &mut Window, cx: &mut App) -> State {
    stage(cx);
    if name == "screen" {
        let nav = cx.model().nav.clone();
        let place = Place::Screen {
            environment: "here".into(),
            id: "builds".into(),
        };
        nav.update(cx, |nav, cx| nav.go(place, cx));
        return State(vec![("screen".into(), page("here", "builds", window, cx))]);
    }
    screens::knows(
        json!({ "id": "offline", "revision": 1, "title": "Builds of every branch",
            "description": "What each of them prints", "environmentId": "away",
            "project": "/home/me/bluevox", "folder": "/home/me/bluevox" }),
        cx,
    );
    let states = [("away", "offline"), ("here", "fails"), ("here", "opens")];
    State(
        states
            .into_iter()
            .map(|(environment, id)| (id.into(), page(environment, id, window, cx)))
            .collect(),
    )
}

/// Whether the screen's own page shows what it holds.
pub fn is_shown(cx: &App) -> bool {
    screens::web_of("builds", cx).is_some_and(|web| *web.read(cx).phase() == Phase::Shown)
}

pub fn draw(state: &State, _: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let alone = state.0.len() == 1;
    let places = state.0.iter().map(|(name, page)| {
        let place = div()
            .flex()
            .flex_col()
            .bg(look.bg_sidebar)
            .child(page.clone());
        let place = if alone {
            place.h_full()
        } else {
            place.h(px(220.))
        };
        measured(name.clone(), place)
    });
    div().size_full().children(places).into_any_element()
}
