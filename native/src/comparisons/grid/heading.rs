//! The heading of a run's column: its model and account, how it stands, Pick and Open chat, what it
//! came to, and its branch.
use super::{Column, Grid};
use crate::{
    comparisons::{
        draft::Comparing,
        numbers::{Numbers, Standing, spent},
    },
    format,
    look::HasLook,
    model::{HasModel, Status},
    motion::{EASE, fading, moving},
    ui::{
        Button, Held, Hinted, Kind, MarkShape, TextStyles, Touchable, account_dot, faded, icon,
        model_mark, part, ringed, spinner,
    },
};
use gpui_kit::{
    AnyElement, App, BoxShadow, Context, ElementId, FontWeight, HighlightStyle, IntoElement,
    ParentElement, Role, SharedString, Styled, StyledText, Window, base, div, point, prelude::*,
    px,
};

impl Grid {
    /// What a run is and came to, above its messages.
    pub(super) fn run_header(
        &self,
        at: usize,
        column: &Column,
        standing: Standing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let look = cx.look();
        let id = column.run.conversation_id.clone();
        let label = column.named.label.clone();
        let title = match column.repeat {
            None => StyledText::new(label.clone()),
            Some(repeat) => {
                let text = format!("{label} #{repeat}");
                let quiet = HighlightStyle {
                    color: Some(look.text_muted),
                    font_weight: Some(FontWeight(500.)),
                    ..HighlightStyle::default()
                };
                let number = label.len()..text.len();
                StyledText::new(text).with_highlights([(number, quiet)])
            }
        };
        let account = column.named.account.as_ref().map(|account| {
            div()
                .id("account")
                .role(Role::Image)
                .aria_label(account.name.clone())
                .hint(account.name.clone())
                .flex_none()
                .mr(px(5.))
                .child(account_dot(account.color))
        });
        let name = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.))
            .child(model_mark(column.named.mark.clone(), MarkShape::Pill))
            .child(
                div()
                    .id("run-name")
                    .hint(label)
                    .one_line()
                    .sized(look.text_sm, &look)
                    .weight(600.)
                    .child(title),
            )
            .children(account);
        let color = match standing {
            Standing::Is(Status::Running) => look.accent_text,
            Standing::Is(Status::Error) => look.danger,
            _ => look.text_muted,
        };
        let turns = standing == Standing::Is(Status::Running);
        let status = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .mr_auto()
            .sized(look.text_xs, &look)
            .text_color(color)
            .children(turns.then(|| spinner(13., color, cx)))
            .child(standing.name());
        let picked = column.picked;
        let grid = cx.weak_entity();
        let picks = id.clone();
        let pick = pick(
            at,
            picked,
            standing == Standing::Waiting,
            move |cx| {
                let _ = grid.update(cx, |grid, cx| {
                    grid.pick((!picked).then_some(&picks), cx);
                });
            },
            window,
            cx,
        );
        let opens = id.clone();
        let open = column.chat.is_some().then(|| {
            Button::new(SharedString::from(format!("run-{at}/open")), "Open chat")
                .kind(Kind::Text)
                .on_click(move |_, _, cx| Comparing::open_run(&opens, cx))
        });
        let controls = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(status)
            .child(pick)
            .children(open);
        let branch = column.run.branch.clone().map(|branch| {
            div()
                .id("run-branch")
                .hint(branch.clone())
                .flex()
                .items_center()
                .gap(px(5.))
                .min_w(px(0.))
                .font(look.code.font(FontWeight(400.)))
                .text_size(look.text_2xs)
                .leading(look.leading_normal)
                .text_color(look.text_faint)
                .child(icon("git-branch", 12.).color(look.text_faint))
                .child(div().one_line().child(branch))
        });
        let edge = BoxShadow {
            color: look.accent,
            offset: point(px(0.), px(2.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(look.border)
            .bg(look.bg)
            .when(picked, |this| {
                this.child(div().absolute().inset_0().shadow(vec![edge]))
            })
            .child(name)
            .child(controls)
            .children(self.metrics(column, cx))
            .children(branch)
    }

    /// Its time, tokens, cost and files, four of one width.
    fn metrics(&self, column: &Column, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let chat = column.chat.as_ref()?;
        let runs = chat.read(cx).running().is_some();
        // Only what still runs is drawn again as time passes.
        let now = if runs { cx.clock() } else { 0 };
        let time = format::reply_time(spent(&chat.read(cx).messages, now));
        let numbers = self.runs.get(&column.run.conversation_id)?.numbers;
        let said = |of: fn(&Numbers) -> String| numbers.as_ref().map(of).unwrap_or_default();
        let parts = [
            ("Time", time),
            ("Tokens", said(Numbers::tokens)),
            ("Cost", said(Numbers::cost)),
            ("Files", said(Numbers::files)),
        ];
        let metric = |(name, value): (&'static str, String)| {
            div()
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .sized(look.text_2xs, &look)
                        .text_color(look.text_faint)
                        .child(name),
                )
                .child(
                    div()
                        .one_line()
                        .min_h(look.line(look.text_sm))
                        .font_features(look.interface.with(&[("tnum", 1)]))
                        .sized(look.text_sm, &look)
                        .text_color(look.text)
                        .child(value),
                )
        };
        let metrics = div().flex().gap(px(8.)).children(parts.map(metric));
        Some(metrics.into_any_element())
    }
}

/// Marks a run as the one the user prefers, and pressed again no longer does.
fn pick(
    at: usize,
    picked: bool,
    disabled: bool,
    does: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let id = ElementId::from(SharedString::from(format!("run-{at}")));
    let held = Held::new(part(&id, "pick"), None, !disabled, window, cx);
    let clear = look.hover.opacity(0.);
    let (background, border) = match (held.hovered(), picked) {
        (true, _) => (look.hover, look.border_hover),
        (false, true) => (look.accent_soft, look.accent_border),
        (false, false) => (clear, look.border_strong),
    };
    let color = match (picked, held.hovered()) {
        (true, _) => look.accent_text,
        (false, true) => look.text,
        (false, false) => look.text_secondary,
    };
    let background = fading(&held.id, "background", background, window, cx);
    let border = fading(&held.id, "border", border, window, cx);
    let color = fading(&held.id, "color", color, window, cx);
    let opacity = if disabled { 0.5 } else { 1. };
    let opacity = moving(
        &held.id,
        "opacity",
        opacity,
        look.duration_fast,
        EASE,
        window,
        cx,
    );
    let label = if picked { "Picked" } else { "Pick" };
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .disabled(disabled)
        .touches(&held.touch)
        .accessibility_label(label)
        .aria_toggled(picked.into())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(look.control_sm)
        .px(px(10.))
        .border_1()
        .border_color(border)
        .rounded(look.radius_md)
        .bg(background)
        .sized(look.text_xs, &look)
        .text_color(color)
        .when(!disabled, |button| button.cursor_pointer())
        .on_click(move |_, _, cx| does(cx))
        .child(icon("check", 14.).color(color))
        .child(label);
    faded(ringed(button, &held, look.radius_md), opacity).into_any_element()
}
