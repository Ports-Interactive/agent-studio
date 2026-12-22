use super::at;
use agent_studio_native::ui::{Segment, checkbox, measured, segmented, value_slider};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement, SharedString, Styled, Window, div, hsla,
    px,
};

pub struct State {
    checked: [bool; 4],
    width: SharedString,
    mode: SharedString,
    contrast: f64,
    hue: f64,
}

impl State {
    pub fn new() -> Self {
        Self {
            checked: [true, false, true, false],
            width: "normal".into(),
            mode: "light".into(),
            contrast: 30.,
            hue: 210.,
        }
    }
}

pub fn draw(state: &Entity<State>, _: &mut Window, cx: &mut App) -> AnyElement {
    let now = state.read(cx);
    let names = ["on", "off", "on-disabled", "off-disabled"];
    let labels = [
        "Keep running in the tray",
        "Start with Windows",
        "Desktop alerts",
        "Chime",
    ];
    let boxes = (0..4).map(|row| {
        let state = state.clone();
        let made = checkbox(names[row], labels[row], now.checked[row])
            .disabled(row > 1)
            .on_change(move |checked, _, cx| {
                state.update(cx, |state, cx| {
                    state.checked[row] = checked;
                    cx.notify();
                })
            });
        at(24., 24. + 32. * row as f32).child(made)
    });
    let width = state.clone();
    let mode = state.clone();
    let contrast = state.clone();
    let hue = state.clone();
    div()
        .children(boxes)
        .child(
            at(280., 24.).child(measured(
                "segmented",
                segmented(
                    "segmented",
                    "Chat width",
                    vec![
                        Segment::new("narrow", "Narrow"),
                        Segment::new("normal", "Normal"),
                        Segment::new("wide", "Wide"),
                    ],
                    now.width.clone(),
                )
                .on_change(move |id, _, cx| {
                    width.update(cx, |state, cx| {
                        state.width = id.clone();
                        cx.notify();
                    })
                }),
            )),
        )
        .child(
            at(280., 76.).child(measured(
                "icons",
                segmented(
                    "icons",
                    "Mode",
                    vec![
                        Segment::new("dark", "Dark").icon("moon"),
                        Segment::new("light", "Light").icon("sun"),
                    ],
                    now.mode.clone(),
                )
                .on_change(move |id, _, cx| {
                    mode.update(cx, |state, cx| {
                        state.mode = id.clone();
                        cx.notify();
                    })
                }),
            )),
        )
        .child(
            at(280., 124.).w(px(240.)).flex().child(measured(
                "slider",
                value_slider(
                    "slider",
                    "Contrast",
                    now.contrast,
                    [-100., 100., 5.],
                    format!("{}%", now.contrast),
                )
                .on_change(move |value, _, cx| {
                    contrast.update(cx, |state, cx| {
                        state.contrast = value;
                        cx.notify();
                    })
                }),
            )),
        )
        .child(
            at(280., 164.).w(px(240.)).flex().child(measured(
                "hue",
                value_slider(
                    "hue",
                    "Hue",
                    now.hue,
                    [0., 360., 1.],
                    format!("{}°", now.hue),
                )
                .hue(hsla(now.hue as f32 / 360., 1., 0.5, 1.))
                .on_change(move |value, _, cx| {
                    hue.update(cx, |state, cx| {
                        state.hue = value;
                        cx.notify();
                    })
                }),
            )),
        )
        .into_any_element()
}
