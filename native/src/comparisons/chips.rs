//! CompareRuns.svelte: the runs a new chat will send, over its text. Each is a choice of the Agent,
//! Model and Reasoning pickers, run as many times as its count, the same one included.
use super::{
    draft::{Choice, Comparing},
    names::{Account, named},
};
use crate::{
    look::HasLook,
    model::HasModel,
    motion::fading,
    ui::{
        DISABLED, Held, Hinted, MarkShape, TextStyles, Tick, Touchable, account_dot, faded, icon,
        measured, model_mark, part, ringed, tick,
    },
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, Role, SharedString, Styled, Window,
    base, div, prelude::*, px,
};

pub(super) fn chips(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let draft = Comparing::draft(cx)?.clone();
    let look = cx.look();
    let disabled = Comparing::is_preparing(cx);
    let choices: Vec<AnyElement> = draft
        .choices
        .iter()
        .map(|choice| chosen(choice, disabled, window, cx))
        .collect();
    let next = adds(disabled, window, cx);
    let total = draft.total();
    let runs = if total == 1 { "run" } else { "runs" };
    let count = div()
        .flex_none()
        .font_features(look.interface.with(&[("tnum", 1)]))
        .text_color(if total < 2 {
            look.warning
        } else {
            look.text_muted
        })
        .child(format!("{total} {runs}"));
    let whole = div()
        .id("compare-runs")
        .role(Role::Group)
        .aria_label("Runs")
        .flex()
        .flex_col()
        .gap(px(6.))
        .pt(px(8.))
        .px(px(10.))
        .pb(px(6.))
        .border_b_1()
        .border_color(look.border)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(choices)
                .child(next),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .sized(look.text_xs, &look)
                .text_color(look.text_muted)
                .child(one_at_a_time(draft.one_at_a_time, disabled, window, cx))
                .child(measured("compare-total", count)),
        );
    Some(measured("compare-runs", whole).into_any_element())
}

/// The dot of an account, whose name is said once the pointer rests on what it stands beside.
fn dot(account: &Account) -> impl IntoElement + use<> {
    div()
        .id("account")
        .role(Role::Image)
        .aria_label(account.name.clone())
        .flex_none()
        .mr(px(5.))
        .child(account_dot(account.color))
}

/// A run that will go, with how many times it does.
fn chosen(choice: &Choice, disabled: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let run = named(&choice.settings, None, cx);
    let look = cx.look();
    let id = ElementId::from(SharedString::from(format!("run-{}", choice.id)));
    let steps = |name: &'static str, count: usize, window: &mut Window, cx: &mut App| {
        let (mark, says) = match name {
            "fewer" => ("minus", "fewer"),
            _ => ("plus", "more"),
        };
        let says = SharedString::from(format!("One run {says} of {}", run.label));
        let id = choice.id.clone();
        let button = part(&ElementId::from("run"), format!("{id}-{name}"));
        let does = move |cx: &mut App| Comparing::count(&id, count, cx);
        step(button, mark, says, disabled, does, window, cx)
    };
    let fewer = steps("fewer", choice.count - 1, window, cx);
    let more = steps("more", choice.count + 1, window, cx);
    let label = div()
        .id(part(&id, "label"))
        .one_line()
        .child(run.label.clone())
        .when_some(run.account.as_ref(), |label, account| {
            label.hint(account.name.clone())
        });
    let chip = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w(px(0.))
        .max_w_full()
        .h(look.control_sm)
        .pl(px(8.))
        .pr(px(4.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_md)
        .bg(look.surface_1)
        .sized(look.text_xs, &look)
        .child(model_mark(run.mark, MarkShape::Chip))
        .child(label)
        .children(run.account.as_ref().map(dot))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .font_features(look.interface.with(&[("tnum", 1)]))
                .text_color(look.text_secondary)
                .child(fewer)
                .child(format!("×{}", choice.count))
                .child(more),
        );
    measured(format!("run-{}", run.label), chip).into_any_element()
}

/// One of the two buttons beside a run's count.
fn step(
    id: ElementId,
    mark: &'static str,
    says: SharedString,
    disabled: bool,
    does: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(id, None, !disabled, window, cx);
    let (background, color) = match held.hovered() {
        true => (look.hover, look.text),
        false => (look.hover.opacity(0.), look.text_muted),
    };
    let background = fading(&held.id, "background", background, window, cx);
    let color = fading(&held.id, "color", color, window, cx);
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .disabled(disabled)
        .touches(&held.touch)
        .accessibility_label(says)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(look.control_px(20.))
        .rounded(look.radius_sm)
        .bg(background)
        .map(|button| match disabled {
            true => button.cursor_not_allowed(),
            false => button.cursor_pointer(),
        })
        .on_click(move |_, _, cx| does(cx))
        .child(icon(mark, 12.).color(color));
    let button = ringed(button, &held, look.radius_sm);
    faded(button, if disabled { DISABLED } else { 1. }).into_any_element()
}

/// Adds what the pickers hold now, which it names.
fn adds(disabled: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let settings = cx.model().next.read(cx).settings(cx);
    let run = named(&settings, None, cx);
    let look = cx.look();
    let held = Held::new("compare-add", None, !disabled, window, cx);
    let (background, border, color) = match held.hovered() {
        true => (look.hover, look.border_hover, look.text),
        false => (look.hover.opacity(0.), look.border, look.text_secondary),
    };
    let background = fading(&held.id, "background", background, window, cx);
    let border = fading(&held.id, "border", border, window, cx);
    let color = fading(&held.id, "color", color, window, cx);
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .disabled(disabled)
        .touches(&held.touch)
        .accessibility_label(run.label.clone())
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w(px(0.))
        .max_w_full()
        .h(look.control_sm)
        .px(px(8.))
        .border_1()
        .border_dashed()
        .border_color(border)
        .rounded(look.radius_md)
        .bg(background)
        .text_color(color)
        .sized(look.text_xs, &look)
        .map(|button| match disabled {
            true => button.cursor_not_allowed(),
            false => button.cursor_pointer(),
        })
        .on_click(|_, _, cx| Comparing::add(cx))
        .child(icon("plus", 13.).color(color))
        .child(model_mark(run.mark, MarkShape::Chip))
        .child(div().one_line().child(run.label));
    let button = ringed(button, &held, look.radius_md);
    faded(button, if disabled { DISABLED } else { 1. }).into_any_element()
}

/// The room a browser leaves around a checkbox that nothing gives any: above, after, below, before.
const AROUND: [f32; 4] = [3., 3., 3., 4.];

/// Each run starts once the one before it ends.
fn one_at_a_time(on: bool, disabled: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let label = Held::new("one-at-a-time", None, !disabled, window, cx);
    let held = Held::new(part(&label.id, "box"), None, !disabled, window, cx);
    let [top, right, bottom, left] = AROUND.map(px);
    let mark = tick(Tick::Check, on, &label, disabled).small();
    let drawn = base::Checkbox::new(held.id.clone())
        .checked(on)
        .disabled(disabled)
        .track_focus(&held.focus)
        .accessibility_label("One at a time")
        .on_change(|state, _, _, cx| {
            Comparing::sequence(state == base::CheckboxState::Checked, cx);
        })
        .child(mark);
    let whole = div()
        .id(label.id)
        .touches(&label.touch)
        // Space alone sets a page's checkbox.
        .capture_key_down(|event, window, _| {
            if event.keystroke.key == "enter" {
                window.prevent_default();
            }
        })
        .flex()
        .items_center()
        .gap(px(6.))
        .when(!disabled, |label| {
            label
                .cursor_pointer()
                .on_click(move |_, _, cx| Comparing::sequence(!on, cx))
        })
        .child(
            div()
                .mt(top)
                .mr(right)
                .mb(bottom)
                .ml(left)
                .child(ringed(drawn, &held, px(2.))),
        )
        .child("One at a time");
    measured("one-at-a-time", whole).into_any_element()
}
