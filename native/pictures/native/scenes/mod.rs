//! The scenes, each laid out as the page of its name in ../page/scenes.
mod administration;
mod bars;
mod buttons;
mod cards;
mod choices;
mod colors;
mod context;
mod fields;
mod history;
mod icons;
mod ink;
mod marks;
mod overlays;
mod panels;
mod pickers;
mod prose;
mod questions;
mod reservations;
mod resources;
mod screens;
mod scrolling;
mod template_fields;
mod text;
mod usage;
pub mod viewers;
pub mod web;
mod work;
mod workflows;

use crate::shot::Shot;
use agent_studio_native::{
    format,
    look::{self, HasLook},
    model::{HasModel, Model, Place, staged::Staged},
    settings,
    shell::Shell,
    ui::TextStyles,
};
use gpui_kit::{
    AnyElement, App, AppContext, Entity, Global, IntoElement, ParentElement, Render, Styled,
    Window, div, px,
};
use serde_json::{Value, json};

/// The app the scene plays, for the steps that have it tell something.
pub struct Staging(#[allow(dead_code, reason = "only pictures have such steps")] pub Staged);

impl Global for Staging {}

/// Whether everything the scene of a window loads shows there, for who pictures it.
pub struct Ready(pub fn(&App) -> bool);

impl Global for Ready {}

pub fn is_ready(cx: &App) -> bool {
    cx.try_global::<Ready>().is_none_or(|ready| (ready.0)(cx))
}

/// A scene's elements, drawn afresh with every frame.
pub type Draw = Box<dyn FnMut(&mut Window, &mut App) -> AnyElement>;

pub struct Scene(Draw);

impl Render for Scene {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        look::follow(window, cx);
        let look = cx.look();
        div()
            .size_full()
            .relative()
            .bg(look.bg)
            .interface_text(&look)
            .child((self.0)(window, cx))
    }
}

/// The scene of `shot`: the whole window over its workspace, or one of the scenes here.
pub fn of_shot(shot: &Shot, window: &mut Window, cx: &mut App) -> Option<Entity<Scene>> {
    let now = shot.now.as_deref().and_then(format::parse);
    let now = now.unwrap_or(NOW);
    let workspace = shot.workspace.clone().unwrap_or_else(|| json!({}));
    settings::Played::stand_in(&workspace["answers"], cx);
    let told = workspace["told"].clone();
    let images = workspace["images"].clone();
    let staged = Model::stage(workspace, now, cx);
    cx.set_global(Staging(staged.clone()));
    if images.is_object() {
        viewers::answers(&staged);
        staged.answers("read_chat_image", move |asked| {
            let name = asked["hash"]
                .as_str()
                .and_then(|hash| images[hash].as_str());
            let name = name.ok_or("The scene has no such image.")?;
            let file = std::fs::read(web::samples().join(format!("{name}.png")));
            Ok(json!(file.map_err(|error| error.to_string())?))
        });
    }
    if told.is_object() {
        answers(told, &staged);
    }
    if shot.workspace.is_none() {
        return open(&shot.scene, window, cx);
    }
    // As the app does at its start.
    agent_studio_native::screens::begin(cx);
    let place = match shot.place.as_deref() {
        None => Place::NewChat,
        Some("connections") => Place::Connections,
        Some("settings") => Place::Settings,
        Some("costs" | "usage") => Place::Usage,
        Some("now") => Place::Now,
        Some(place) => match place.strip_prefix("workflow:") {
            Some(id) => {
                workflows::open(id.to_owned(), cx);
                Place::NewChat
            }
            None => Place::Chat(place.to_owned().into()),
        },
    };
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| {
        nav.go(place, cx);
        nav.highlighted = shot.highlight.clone().map(Into::into);
    });
    let shell = cx.new(|cx| Shell::new(window, cx));
    let draw: Draw =
        Box::new(move |_, _| div().size_full().child(shell.clone()).into_any_element());
    Some(cx.new(|_| Scene(draw)))
}

/// Has the sample world answer what the message box asks its computers: their folders, the branches of
/// their repositories, an agent's commands and the files of a project.
fn answers(told: Value, staged: &Staged) {
    let of = told.clone();
    staged.answers("list_folders", move |asked| {
        let path = asked["path"].as_str().unwrap_or_default();
        let environment = &of["folders"][asked["environmentId"].as_str().unwrap_or_default()];
        let first = if environment.get("C:").is_some() { "C:\\Projects" } else { "/home/me" };
        let first = if environment.get(first).is_some() { first } else { "/srv" };
        let path = if path.is_empty() { first } else { path };
        let none = json!({ "path": path, "entries": [] });
        Ok(environment.get(path).cloned().unwrap_or(none))
    });
    let of = told.clone();
    staged.answers("manage_repository", move |asked| {
        let path = asked["request"]["path"].as_str().unwrap_or_default();
        Ok(of["repositories"][path].clone())
    });
    let of = told.clone();
    staged.answers("read_context", move |asked| {
        let provider = asked["provider"].as_str().unwrap_or("claude");
        Ok(json!({ "provider": provider, "entries": [], "commands": of["commands"] }))
    });
    staged.answers("search_mentions", move |asked| {
        let query = asked["query"].as_str().unwrap_or_default().to_lowercase();
        let all = told["mentions"].as_array().cloned().unwrap_or_default();
        let holds = |own: &Value| own["name"].as_str().is_some_and(|name| name.to_lowercase().contains(&query));
        let found: Vec<Value> = all.into_iter().filter(holds).collect();
        Ok(json!({ "entries": found }))
    });
}

/// When a scene that names no time takes place: 2026-12-22, 15:00 UTC.
const NOW: format::Millis = 1_797_951_600_000;

pub fn open(name: &str, window: &mut Window, cx: &mut App) -> Option<Entity<Scene>> {
    let draw: Draw = match name {
        "buttons" => Box::new(buttons::draw),
        "text" => Box::new(text::draw),
        "usage-panel" => {
            usage::stage(cx);
            Box::new(usage::panel)
        }
        "usage-lists" => {
            usage::stage(cx);
            usage::read_all(cx);
            Box::new(usage::lists)
        }
        "usage-time" | "usage-time-end" | "usage-time-short" => {
            usage::stage_time(cx);
            Box::new(usage::time)
        }
        "usage-time-card" => {
            usage::stage_time(cx);
            Box::new(usage::time_cards)
        }
        "choices" => {
            let state = cx.new(|_| choices::State::new());
            Box::new(move |window, cx| choices::draw(&state, window, cx))
        }
        "fields" => {
            let state = cx.new(|cx| fields::State::new(window, cx));
            Box::new(move |window, cx| fields::draw(&state, window, cx))
        }
        "template-fields" => Box::new(template_fields::draw),
        "pickers" => {
            let state = cx.new(|_| pickers::State::new());
            Box::new(move |window, cx| pickers::draw(&state, window, cx))
        }
        "marks" => {
            let state = cx.new(|_| "week".into());
            Box::new(move |window, cx| marks::draw(&state, window, cx))
        }
        "colors" => {
            let state = cx.new(|_| colors::State::new());
            Box::new(move |window, cx| colors::draw(&state, window, cx))
        }
        "overlays" => {
            let state = cx.new(|_| overlays::State::default());
            Box::new(move |window, cx| overlays::draw(&state, window, cx))
        }
        "scrolling" => {
            let state = cx.new(|cx| scrolling::State::new(window, cx));
            Box::new(move |window, cx| scrolling::draw(&state, window, cx))
        }
        "cards" => {
            let cards = cards::open(cx);
            Box::new(move |window, cx| cards::draw(&cards, window, cx))
        }
        "ink" => Box::new(ink::draw),
        "icons" => Box::new(icons::draw),
        "workflows-canvas" => {
            let canvases = workflows::canvases(window, cx);
            Box::new(move |_, cx| workflows::draw(&canvases, cx))
        }
        "questions" => {
            questions::open(cx);
            Box::new(questions::draw_questions)
        }
        "plans" => {
            questions::open_plans(cx);
            Box::new(questions::draw_plans)
        }
        "requests" => {
            questions::open_requests(cx);
            Box::new(questions::draw_requests)
        }
        "artifact" | "visual-large" | "claude-page" | "subagent" => {
            cx.set_global(Ready(panels::is_shown));
            let state = panels::open(name, window, cx);
            Box::new(move |window, cx| panels::draw(&state, window, cx))
        }
        "screen" | "screen-states" => {
            if name == "screen" {
                cx.set_global(Ready(screens::is_shown));
            }
            let state = screens::open(name, window, cx);
            Box::new(move |window, cx| screens::draw(&state, window, cx))
        }
        "pages" => {
            let state = panels::open(name, window, cx);
            Box::new(move |window, cx| panels::draw_cards(&state, window, cx))
        }
        "images" | "files" | "compared" | "viewer" | "media" | "broken" | "reading" | "far"
        | "photo" => {
            let state = viewers::State::new(name, cx);
            Box::new(move |window, cx| viewers::draw(&state, window, cx))
        }
        "visual" => {
            let state = viewers::State::new(name, cx);
            Box::new(move |window, cx| viewers::draw_visual(&state, window, cx))
        }
        "attached" => {
            let state = viewers::State::new(name, cx);
            Box::new(move |_, cx| viewers::draw_attached(&state, cx))
        }
        "work-footer" | "work-working" | "work-compactions" => {
            let replies: &[&str] = match name {
                "work-footer" => &["older", "finished"],
                "work-working" => &["working"],
                _ => &["compacted", "compacting", "idled", "uncompacted"],
            };
            let top = if name == "work-compactions" {
                20.
            } else {
                20.2
            };
            work::open(replies, cx);
            Box::new(move |window, cx| work::draw_footers(replies, top, window, cx))
        }
        "work-live" | "work-outcomes" | "work-history" | "work-ends" | "work-results" => {
            let replies: &[&str] = match name {
                "work-live" => &["live"],
                "work-outcomes" => &["outcomes"],
                "work-history" => &["ended"],
                "work-ends" => &["stopped", "failed", "limited"],
                _ => &["results"],
            };
            work::open(replies, cx);
            Box::new(move |window, cx| work::draw(replies, window, cx))
        }
        "reservation-holds" => reservations::cards("holds", 2, [740., 310.], cx),
        "reservation-actives" => reservations::cards("underWay", 3, [420., 390.], cx),
        "reservation-marks" => Box::new(reservations::marks),
        "reservation-gauge" => reservations::gauge(cx),
        "reservations-now" | "reservations-end" => reservations::window("now", cx),
        "reservations-past" => reservations::window("past", cx),
        "reservations-empty" => reservations::window("empty", cx),
        "bars" => bars::draw(cx),
        "resource-meters" => resources::meters(cx),
        "resources" => resources::window(cx),
        name if name.starts_with("context") => {
            context::open(name, cx);
            Box::new(context::draw)
        }
        "rewind" | "undo-files" | "undone-files" | "undo-checking" | "undo-failed"
        | "import-chats" | "import-reading" | "import-empty" => {
            history::open(name, cx);
            Box::new(history::draw)
        }
        "administration" => {
            administration::open(cx);
            Box::new(administration::draw)
        }
        "swatches" => {
            let state = cx.new(web::Swatches::new);
            cx.set_global(web::Shown(state.clone()));
            Box::new(move |_, cx| web::draw_swatches(&state, cx))
        }
        "stack" => {
            let state = cx.new(web::Stack::new);
            cx.set_global(web::Shown(state.clone()));
            Box::new(move |_, cx| web::draw_stack(&state, cx))
        }
        "chat" | "words" => {
            let state = cx.new(web::Chat::new);
            cx.set_global(web::Shown(state.clone()));
            let with_pages = name == "chat";
            Box::new(move |_, cx| web::draw_chat(&state, with_pages, cx))
        }
        "web" => {
            cx.set_global(Ready(web::is_shown));
            let state = cx.new(web::State::new);
            cx.set_global(web::Shown(state.clone()));
            Box::new(move |window, cx| web::draw(&state, window, cx))
        }
        name => prose::open(name, cx)?,
    };
    Some(cx.new(|_| Scene(draw)))
}

pub fn none(cx: &mut App) -> Entity<Scene> {
    cx.new(|_| Scene(Box::new(|_, _| div().into_any_element())))
}

/// What an area opened over the window, which the shell would lay there.
pub fn over(cx: &App) -> AnyElement {
    let over = cx.model().nav.read(cx).over();
    let over: Vec<_> = over.map(|(_, view)| view.clone()).collect();
    div().size_full().children(over).into_any_element()
}

/// What a page's scene places with `position: absolute`.
pub fn at(left: f32, top: f32) -> gpui_kit::Div {
    div().absolute().left(px(left)).top(px(top))
}

/// What a page's scene places with `position: absolute` and lays out in a row.
pub fn row(top: f32, gap: f32) -> gpui_kit::Div {
    div()
        .absolute()
        .left(px(24.))
        .top(px(top))
        .flex()
        .items_center()
        .gap(px(gap))
}
