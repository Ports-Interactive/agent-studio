//! The whole window over a workspace, as the design's page shows its sample world (../../mock), and what
//! the checks in a window look at by itself: files, pictures, visuals and web pages.
mod screens;
pub mod viewers;
pub mod web;
mod workflows;
pub mod world;

use crate::shot::Shot;
use agent_studio_native::{
    format,
    look::{self, HasLook},
    model::staged::Staged,
    shell::Shell,
    ui::TextStyles,
};
use gpui_kit::{
    AnyElement, App, AppContext, Entity, Global, IntoElement, ParentElement, Render, Styled,
    Window, div, px,
};
use serde_json::json;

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
    let images = workspace["images"].clone();
    let (feed, unread) = (workspace["feed"].clone(), workspace["unread"].clone());
    let staged = world::stage(workspace, now, cx);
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
    if shot.workspace.is_none() {
        return open(&shot.scene, cx);
    }
    staged.answers_for_others();
    // As the app does at its start.
    agent_studio_native::screens::begin(cx);
    world::opens_at(shot.place.as_deref(), cx);
    let shell = cx.new(|cx| Shell::new(window, cx));
    world::tells(unread, &feed, cx);
    let draw: Draw =
        Box::new(move |_, _| div().size_full().child(shell.clone()).into_any_element());
    Some(cx.new(|_| Scene(draw)))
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
