use super::at;
use agent_studio_native::ui::{Choice, icon, picker};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement, SharedString, Styled, Window, div, px, rgb,
};
use std::rc::Rc;

pub struct State {
    model: SharedString,
    theme: SharedString,
    font: SharedString,
    level: SharedString,
}

impl State {
    pub fn new() -> Self {
        Self {
            model: "opus".into(),
            theme: "graphite".into(),
            font: "geist".into(),
            level: "high".into(),
        }
    }
}

fn named(names: &[&str]) -> Rc<Vec<Choice>> {
    let id = |name: &str| name.to_lowercase().replacen(' ', "-", 1);
    Rc::new(
        names
            .iter()
            .map(|name| Choice::new(id(name), name.to_string()))
            .collect(),
    )
}

type Part = fn(&mut State) -> &mut SharedString;

pub fn draw(state: &Entity<State>, _: &mut Window, cx: &mut App) -> AnyElement {
    let now = state.read(cx);
    let set = |part: Part| {
        let state = state.clone();
        move |id: &SharedString, _: &mut Window, cx: &mut App| {
            state.update(cx, |state, cx| {
                *part(state) = id.clone();
                cx.notify();
            })
        }
    };
    let claude = rgb(0xd97757).into();
    let models = Rc::new(vec![
        Choice::new("fable", "Fable 5.2")
            .detail("Most capable")
            .mark("A", claude),
        Choice::new("opus", "Opus 5.6")
            .detail("For complex work")
            .mark("A", claude),
        Choice::new("sonnet", "Sonnet 5.6").mark("A", claude),
        Choice::new("gpt", "Astra 6.3")
            .detail("Sign in again")
            .attention()
            .mark("C", rgb(0x8ab4f8).into()),
    ]);
    let themes = named(&["Graphite", "Midnight", "Forest"]);
    let fonts = named(&[
        "Geist",
        "Inter",
        "Fira Code",
        "JetBrains Mono",
        "Source Serif",
    ]);
    let levels = named(&["Low", "Medium", "High", "Extra high", "Max"]);
    let wide = |left: f32, top: f32| at(left, top).w(px(260.));
    div()
        .child(at(24., 24.).child(
            picker("model", "Model", models, now.model.clone()).on_change(set(|it| &mut it.model)),
        ))
        .child(
            wide(360., 24.).child(
                picker("theme", "Theme", themes.clone(), now.theme.clone())
                    .field()
                    .icon(icon("palette", 15.))
                    .on_change(set(|it| &mut it.theme)),
            ),
        )
        .child(
            at(160., 24.).child(
                picker("accent", "Mode", themes.clone(), "forest")
                    .accent(true)
                    .icon(icon("layers", 15.)),
            ),
        )
        .child(
            at(300., 24.).child(
                picker("icon", "Theme", themes.clone(), now.theme.clone())
                    .icon_only()
                    .icon(icon("palette", 16.))
                    .on_change(set(|it| &mut it.theme)),
            ),
        )
        .child(at(24., 76.).child(picker("off", "Theme", themes, now.theme.clone()).disabled(true)))
        .child(
            wide(360., 76.).child(
                picker("font", "Font", fonts, now.font.clone())
                    .field()
                    .searchable()
                    .on_change(set(|it| &mut it.font)),
            ),
        )
        .child(
            at(160., 76.).child(
                picker("reasoning", "Reasoning", levels, now.level.clone())
                    .slider()
                    .icon(icon("gauge", 15.))
                    .on_change(set(|it| &mut it.level)),
            ),
        )
        .into_any_element()
}
