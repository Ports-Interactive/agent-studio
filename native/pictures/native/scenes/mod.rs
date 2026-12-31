//! The whole window over a workspace, as the design's page shows its sample world (../../mock), and what
//! the checks in a window look at by itself: files, pictures, visuals and web pages.
mod screens;
pub mod viewers;
pub mod web;
mod workflows;

use crate::shot::Shot;
use agent_studio_native::{
    format, frame,
    look::{self, HasLook},
    model::{HasModel, Model, Place, staged::Staged},
    now::{self, News, Of},
    settings,
    shell::Shell,
    sidebar,
    ui::TextStyles,
};
use gpui_kit::{
    AnyElement, App, AppContext, Entity, Global, IntoElement, ParentElement, Render, Styled,
    Window, div, px,
};
use serde_json::{Value, json};

/// The app the scene plays, for the steps that have it tell something.
pub struct Staging(#[allow(dead_code, reason = "the speed check tells it nothing")] pub Staged);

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
    let given = workspace["answers"]["read_context"].clone();
    let (images, screens) = (workspace["images"].clone(), workspace["screens"].clone());
    let (feed, unread) = (workspace["feed"].clone(), workspace["unread"].clone());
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
    if screens["list"].is_array() {
        screens::answers(&staged, screens);
    }
    if told.is_object() {
        answers(told, given, &staged);
    }
    if shot.workspace.is_none() {
        return open(&shot.scene, cx);
    }
    staged.answers_for_others();
    // As the app does at its start.
    agent_studio_native::screens::begin(cx);
    let place = match shot.place.as_deref() {
        None => Place::NewChat,
        Some("settings") => Place::Settings,
        Some("usage") => Place::Usage,
        Some("now") => Place::Now,
        // A page of Usage or of Settings, as `usage/costs`.
        Some(place) => match place.split_once(['/', ':']) {
            Some(("usage", page)) => {
                frame::go_usage(page.to_owned(), cx);
                Place::Usage
            }
            Some(("settings", page)) => {
                frame::go_setting(page.to_owned(), cx);
                Place::Settings
            }
            Some(("workflow", id)) => {
                workflows::open(id.to_owned(), cx);
                Place::NewChat
            }
            // The page of a sub-agent, as `agent:<its chat>/<its id>`.
            Some(("agent", of)) => {
                let (chat, id) = of.split_once('/').unwrap_or((of, ""));
                Place::Agent {
                    chat: chat.to_owned().into(),
                    id: id.to_owned().into(),
                }
            }
            _ => Place::Chat(place.to_owned().into()),
        },
    };
    // As the app opens on a place: nobody was anywhere before.
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.turns(place, cx));
    let shell = cx.new(|cx| Shell::new(window, cx));
    let unread = serde_json::from_value(unread).unwrap_or_default();
    let watch = sidebar::pending_watch(cx);
    watch.update(cx, |watch, cx| watch.holds_unread(unread, cx));
    let news = feed.as_array().into_iter().flatten();
    let news = news.filter_map(|own| {
        Some(News {
            at: format::parse(own["at"].as_str()?)?,
            icon: own["icon"].as_str()?.to_owned().leak(),
            of: Of::Chat(own["chat"].as_str()?.to_owned().into()),
            says: own["says"].as_str()?.to_owned().into(),
        })
    });
    let news = news.collect();
    now::feed(cx).update(cx, |feed, cx| feed.hold(news, cx));
    let draw: Draw =
        Box::new(move |_, _| div().size_full().child(shell.clone()).into_any_element());
    Some(cx.new(|_| Scene(draw)))
}

/// Has the sample world answer what the message box asks its computers: their folders, the branches of
/// their repositories, an agent's commands beside what else it is `given`, and the files of a project.
fn answers(told: Value, given: Value, staged: &Staged) {
    let of = told.clone();
    staged.answers("list_folders", move |asked| {
        let path = asked["path"].as_str().unwrap_or_default();
        let environment = &of["folders"][asked["environmentId"].as_str().unwrap_or_default()];
        let first = if environment.get("C:").is_some() {
            "C:\\Projects"
        } else {
            "/home/me"
        };
        let first = if environment.get(first).is_some() {
            first
        } else {
            "/srv"
        };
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
        let mut given = given.as_object().cloned().unwrap_or_default();
        given.entry("entries").or_insert_with(|| json!([]));
        given.insert(
            "provider".into(),
            asked["provider"].as_str().unwrap_or("claude").into(),
        );
        given.insert("commands".into(), of["commands"].clone());
        Ok(Value::Object(given))
    });
    staged.answers("search_mentions", move |asked| {
        let query = asked["query"].as_str().unwrap_or_default().to_lowercase();
        let all = told["mentions"].as_array().cloned().unwrap_or_default();
        let holds = |own: &Value| {
            own["name"]
                .as_str()
                .is_some_and(|name| name.to_lowercase().contains(&query))
        };
        let found: Vec<Value> = all.into_iter().filter(holds).collect();
        Ok(json!({ "entries": found }))
    });
}

/// When a scene that names no time takes place: 2026-12-22, 15:00 UTC.
const NOW: format::Millis = 1_797_951_600_000;

pub fn open(name: &str, cx: &mut App) -> Option<Entity<Scene>> {
    let draw: Draw = match name {
        "media" | "photo" => {
            let state = viewers::State::new(name, cx);
            Box::new(move |window, cx| viewers::draw(&state, window, cx))
        }
        "swatches" => {
            let state = cx.new(web::Swatches::new);
            cx.set_global(web::Shown(state.clone()));
            Box::new(move |window, cx| web::draw_swatches(&state, window, cx))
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
        _ => return None,
    };
    Some(cx.new(|_| Scene(draw)))
}

pub fn none(cx: &mut App) -> Entity<Scene> {
    cx.new(|_| Scene(Box::new(|_, _| div().into_any_element())))
}

/// What a scene places with `position: absolute`.
pub fn at(left: f32, top: f32) -> gpui_kit::Div {
    div().absolute().left(px(left)).top(px(top))
}
