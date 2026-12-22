use super::at;
use agent_studio_native::{look::colors::Rgb, ui::color_picker};
use gpui_kit::{AnyElement, App, Entity, IntoElement, ParentElement, Styled, Window, div, px};

pub struct State {
    accent: Rgb,
    text: Rgb,
}

fn color(text: &str) -> Rgb {
    Rgb::parse(text).expect("a color")
}

impl State {
    pub fn new() -> Self {
        Self {
            accent: color("#c4e88c"),
            text: color("#e8a33d"),
        }
    }
}

pub fn draw(state: &Entity<State>, _: &mut Window, cx: &mut App) -> AnyElement {
    let now = state.read(cx);
    let suggestions = ["#c4e88c", "#8ab4f8", "#f28b82", "#fdd663", "#c58af9"];
    let suggestions = suggestions
        .into_iter()
        .enumerate()
        .map(|(at, text)| (format!("Suggestion {}", at + 1).into(), color(text)))
        .collect();
    let (accent, text) = (state.clone(), state.clone());
    div()
        .child(
            at(24., 24.).w(px(200.)).child(
                color_picker("accent", "Accent", now.accent)
                    .suggestions(suggestions)
                    .on_reset(|_, _| {})
                    .on_change(move |hex, _, cx| {
                        accent.update(cx, |state, cx| {
                            state.accent = color(hex);
                            cx.notify();
                        })
                    }),
            ),
        )
        .child(
            at(300., 24.).w(px(200.)).child(
                color_picker("compact", "Warning", now.text)
                    .compact()
                    .on_change(move |hex, _, cx| {
                        text.update(cx, |state, cx| {
                            state.text = color(hex);
                            cx.notify();
                        })
                    }),
            ),
        )
        .into_any_element()
}
