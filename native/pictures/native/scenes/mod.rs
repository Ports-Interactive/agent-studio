//! The scenes, each laid out as the page of its name in ../page/scenes.
mod buttons;
mod cards;
mod choices;
mod colors;
mod fields;
mod ink;
mod marks;
mod overlays;
mod pickers;
mod scrolling;
mod shell;
mod text;
pub mod web;

use agent_studio_native::{
    look::{self, HasLook},
    ui::TextStyles,
};
use gpui_kit::{
    AnyElement, App, AppContext, Entity, IntoElement, ParentElement, Render, Styled, Window, div,
    px,
};

/// A scene's elements, drawn afresh with every frame.
type Draw = Box<dyn FnMut(&mut Window, &mut App) -> AnyElement>;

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

pub fn open(name: &str, window: &mut Window, cx: &mut App) -> Option<Entity<Scene>> {
    let draw: Draw = match name {
        "buttons" => Box::new(buttons::draw),
        "text" => Box::new(text::draw),
        "choices" => {
            let state = cx.new(|_| choices::State::new());
            Box::new(move |window, cx| choices::draw(&state, window, cx))
        }
        "fields" => {
            let state = cx.new(|cx| fields::State::new(window, cx));
            Box::new(move |window, cx| fields::draw(&state, window, cx))
        }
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
        "shell" => {
            let shell = shell::open(cx);
            Box::new(move |_, _| div().size_full().child(shell.clone()).into_any_element())
        }
        "scrolling" => {
            let state = cx.new(|cx| scrolling::State::new(window, cx));
            Box::new(move |window, cx| scrolling::draw(&state, window, cx))
        }
        "cards" => {
            let settings = cards::open(cx);
            Box::new(move |window, cx| cards::draw(&settings, window, cx))
        }
        "ink" => Box::new(ink::draw),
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
