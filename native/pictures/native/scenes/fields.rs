use super::at;
use agent_studio_native::ui::{field, measured, stepper};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Window,
    base::input::InputState, div, px,
};

pub struct State {
    name: Entity<InputState>,
    empty: Entity<InputState>,
    invalid: Entity<InputState>,
    size: f64,
    share: f64,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |value: &'static str| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(value)
                    .placeholder("Search chats")
            })
        };
        Self {
            name: input("Agent Studio"),
            empty: input(""),
            invalid: input("not a color"),
            size: 13.,
            share: 100.,
        }
    }
}

pub fn draw(state: &Entity<State>, _: &mut Window, cx: &mut App) -> AnyElement {
    let now = state.read(cx);
    let (size, share) = (state.clone(), state.clone());
    let wide = |top: f32| at(24., top).w(px(280.));
    div()
        .child(wide(24.).child(field("name", "Name", &now.name)))
        .child(wide(80.).child(field("empty", "Search", &now.empty)))
        .child(wide(136.).child(field("invalid", "Color", &now.invalid).invalid(true)))
        .child(at(340., 24.).child(measured(
            "stepper",
            stepper("size", "Interface size", now.size, [11., 20.]).on_change(
                move |value, _, cx| {
                    size.update(cx, |state, cx| {
                        state.size = value;
                        cx.notify();
                    })
                },
            ),
        )))
        .child(
            at(340., 80.).child(measured(
                "unit",
                stepper("share", "Zoom", now.share, [50., 200.])
                    .unit("%")
                    .on_change(move |value, _, cx| {
                        share.update(cx, |state, cx| {
                            state.share = value;
                            cx.notify();
                        })
                    }),
            )),
        )
        .into_any_element()
}
