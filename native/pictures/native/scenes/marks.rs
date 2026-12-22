use super::at;
use agent_studio_native::{
    look::HasLook,
    ui::{
        Button, TabStyle, account_mark, connection_badge, error_banner, icon, measured, notice,
        provider_icon, spinner, tabs,
    },
};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement, SharedString, Styled, Window, div, px, rgb,
};

pub fn draw(state: &Entity<SharedString>, _: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let scope = state.read(cx).clone();
    let scopes = || {
        ["Day", "Week", "Month"]
            .map(|name| (name.to_lowercase().into(), name.into()))
            .to_vec()
    };
    let state = state.clone();
    let dismiss = Button::icon("dismiss", icon("x", 14.), "Dismiss").side(look.control_sm);
    let retry = Button::new("retry", "Try again");
    let claude = rgb(0xd97757).into();
    div()
        .child(at(0., 0.).w(px(560.)).child(measured(
            "notice",
            notice(
                "Fable 5.2 is new in the model list.",
                Some(dismiss.into_any_element()),
                cx,
            ),
        )))
        .child(at(0., 60.).w(px(560.)).child(measured(
            "error",
            error_banner("The relay did not answer.", Some(retry), cx),
        )))
        .child(at(24., 124.).child(measured(
            "connected",
            connection_badge("Connected", true, cx),
        )))
        .child(at(140., 124.).child(measured("offline", connection_badge("Offline", false, cx))))
        .child(at(240., 112.).child(measured("provider", provider_icon("A", claude, cx))))
        .child(at(300., 118.).child(measured(
            "account",
            account_mark("A", rgb(0xc4e88c).into(), cx),
        )))
        .child(at(350., 122.).child(measured("spinner", spinner(18., look.text, cx))))
        .child(at(24., 170.).child(measured(
            "tabs",
            tabs("tabs", "Scope", scopes(), scope).on_change(move |id, _, cx| {
                state.update(cx, |state, cx| {
                    *state = id.clone();
                    cx.notify();
                })
            }),
        )))
        .child(at(260., 170.).child(measured(
            "small",
            tabs("small", "Steps by", scopes(), "day").style(TabStyle::Small),
        )))
        .into_any_element()
}
