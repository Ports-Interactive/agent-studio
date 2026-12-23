//! A chat that has no message yet (`.chat-empty`): who it is with and, where it makes a workflow, of
//! which kind.
use super::toolbar::Offered;
use crate::{
    look::HasLook,
    look::mix,
    model::HasModel,
    motion::{arriving, fading},
    ui::{
        Held, MarkSize, TextStyles, Touchable, account_mark_of, faded, icon, measured,
        provider_color, provider_glyph, ringed, spoken, spoken_heading,
    },
    workflows::{self, Preset},
};
use gpui_kit::{
    AnyElement, App, BoxShadow, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    base, div, point, prelude::*, px,
};
use std::rc::Rc;

/// How far it rises as it comes.
const RISES: f32 = 6.;

/// The mark of the account chosen, where the computer has several of its agent, or the agent's own.
fn mark(offered: &Offered, cx: &App) -> (AnyElement, SharedString) {
    let look = cx.look();
    let provider = offered.offers.settings.provider;
    let glyph = provider_glyph(provider);
    if let Some(agent) = offered.chosen()
        && let Some(color) = agent.color
    {
        let mark = account_mark_of(MarkSize::Large, glyph, color, cx);
        return (mark.into_any_element(), agent.name.clone());
    }
    let color = provider_color(provider);
    // The last lies on top, as the first does in CSS.
    let mut shadows = look.shadow_md.clone();
    shadows.push(BoxShadow {
        color: color.opacity(0.05),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(6.),
        inset: false,
    });
    let mark = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(52.))
        .rounded(look.radius_xl)
        .border_1()
        .border_color(color.opacity(0.24))
        .bg(color.opacity(0.11))
        .shadow(shadows)
        .text_color(mix(look.text, color, look.provider_ink_mix / 100.))
        .font(look.brand.font(gpui_kit::FontWeight(400.)))
        .text_size(px(30.))
        .leading(1.)
        .child(glyph);
    (mark.into_any_element(), provider.name().into())
}

pub fn welcome(offered: &Offered, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let (mark, name) = mark(offered, cx);
    let with = format!("A conversation with {name}");
    let next = cx.model().next.read(cx);
    let flow = next.scratch().filter(|_| next.chat(cx).is_none());
    let flow = flow.and_then(|scratch| scratch.flow.clone());
    let asks = match &flow {
        None => "What’s on your mind?",
        Some(flow) if flow.id.is_some() => "What should change?",
        Some(flow) if flow.mission => "What’s the goal?",
        Some(_) => "What should it do?",
    };
    let shown = arriving(
        &"welcome".into(),
        look.duration_slow,
        look.ease_out,
        window,
        cx,
    );
    // One that makes a workflow says which kind, and one of an earlier workflow changes that.
    let kind = flow
        .filter(|flow| flow.id.is_none())
        .map(|flow| flow.mission);
    let presets = kind.is_some_and(|mission| !mission).then(|| {
        div()
            .id("welcome/presets")
            .role(Role::Group)
            .aria_label("Start from")
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(6.))
            .mt(px(10.))
            .children(Preset::ALL.map(|preset| Ready { preset }))
    });
    let words = div()
        .flex()
        .flex_col()
        .items_center()
        .py(px(16.))
        .relative()
        // By whole pixels of the display from its place, as a browser moves a layer.
        .top(window.pixel_snap(px(RISES * (1. - shown))))
        .child(div().mb(px(20.)).child(measured("welcome/mark", mark)))
        // It stands on a line of the text around it, which is larger.
        .child(
            div()
                .h(look.line(look.text_md))
                .pt(look.baseline(look.text_md) - look.baseline(look.text_sm))
                .child(measured(
                    "welcome/with",
                    spoken("welcome/with", with.clone())
                        .sized(look.text_sm, &look)
                        .weight(500.)
                        .text_color(look.text_muted)
                        .child(with),
                )),
        )
        .child(measured(
            "welcome/asks",
            spoken_heading(asks)
                .w_full()
                .mt(px(8.))
                .text_size(look.text_3xl)
                .weight(600.)
                .leading(look.leading_tight)
                .letter_spacing(look.tracking_tighter, &look)
                .text_color(look.text)
                .text_center()
                .child(asks),
        ))
        .children(kind.map(|mission| Kinds { mission }))
        .children(presets);
    faded(measured("welcome", words), shown).into_any_element()
}

/// Which kind of workflow a new one is, a static or a dynamic one (`.workflow-kind`).
#[derive(IntoElement)]
struct Kinds {
    mission: bool,
}

impl RenderOnce for Kinds {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let kinds = [
            ("static", "Static", "workflow", false),
            ("dynamic", "Dynamic", "target", true),
        ];
        let held = kinds.map(|(id, ..)| {
            let id = SharedString::from(format!("welcome/{id}"));
            Held::new(id, None, true, window, cx)
        });
        let focuses: Rc<[FocusHandle; 2]> = Rc::new([held[0].focus.clone(), held[1].focus.clone()]);
        let mut choices = Vec::new();
        for ((_, name, mark, mission), held) in kinds.into_iter().zip(held) {
            let on = mission == self.mission;
            let color = if on || held.hovered() {
                look.text
            } else {
                look.text_muted
            };
            let color = fading(&held.id, "color", color, window, cx);
            let background = if on {
                look.surface_3
            } else {
                look.surface_3.opacity(0.)
            };
            let background = fading(&held.id, "background", background, window, cx);
            let marked = if on { look.accent_text } else { color };
            // The keyboard stops at the one chosen, and the arrows go between them.
            let focus = held.focus.clone().tab_stop(on);
            let choice = div()
                .id(held.id.clone())
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_selected(on)
                .track_focus(&focus)
                .touches(&held.touch)
                .flex()
                .items_center()
                .justify_center()
                .gap(px(7.))
                .min_h(px(30.))
                .px(px(14.))
                .py(px(4.))
                .rounded_full()
                .bg(background)
                .when(on, |this| this.shadow(look.shadow_sm.clone()))
                .text_color(color)
                .sized(look.text_sm, &look)
                .weight(500.)
                .cursor_pointer()
                .child(icon(mark, 15.).color(marked))
                .child(name)
                .on_click(move |_, _, cx| workflows::choose_kind(mission, cx));
            choices.push(ringed(choice, &held, look.radius_full));
        }
        let mission = self.mission;
        let group = div()
            .id("welcome/kind")
            .role(Role::RadioGroup)
            .aria_label("Create")
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if !["left", "right", "up", "down"].contains(&key) {
                    return;
                }
                cx.stop_propagation();
                workflows::choose_kind(!mission, cx);
                focuses[usize::from(!mission)].focus(window, cx);
            })
            .flex()
            .gap(px(2.))
            .mt(px(14.))
            .p(px(3.))
            .border_1()
            .border_color(look.border)
            .rounded_full()
            .bg(look.hover)
            .children(choices);
        measured("welcome/kind", group)
    }
}

/// A ready-made workflow to start from (`.workflow-presets button`).
#[derive(IntoElement)]
struct Ready {
    preset: Preset,
}

impl RenderOnce for Ready {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (name, preset) = (self.preset.name(), self.preset);
        let id = SharedString::from(format!("welcome/{name}"));
        let held = Held::new(id, None, true, window, cx);
        let (background, color) = match held.hovered() {
            true => (look.hover, look.text),
            false => (look.hover.opacity(0.), look.text_muted),
        };
        let background = fading(&held.id, "background", background, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(name)
            .flex()
            .items_center()
            .gap(px(6.))
            .min_h(px(28.))
            .px(px(12.))
            .py(px(3.))
            .border_1()
            .border_color(look.border)
            .rounded_full()
            .bg(background)
            .text_color(color)
            .sized(look.text_sm, &look)
            .cursor_pointer()
            .child(icon(preset.icon(), 14.).color(color))
            .child(name)
            .on_click(move |_, _, cx| workflows::start_preset(preset, cx).detach());
        ringed(button, &held, look.radius_full)
    }
}
