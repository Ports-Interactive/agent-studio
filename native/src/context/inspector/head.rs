//! What stands above the lists of Model context: where the agent runs and as whom, the instruction
//! files that are large or cut, the chat's own instructions, the tabs and what filters the shown one.
use super::{Inspector, TABS, Tab};
use crate::{
    context::{
        parts::{quiet, summary, text_button, trouble},
        sizes::{self, Warning},
    },
    format,
    look::HasLook,
    model::{ChatSettings, HasModel, names},
    motion::{EASE, fading, moving},
    ui::{
        Button, CodeStyles, Held, Hinted, TextStyles, Touchable, aloud, disclosure, field,
        hairline, icon, measured, ringed, scroll_box, selectable, spoken,
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, base::input::InputState, div,
    prelude::*, px,
};

impl Inspector {
    fn settings(&self, cx: &App) -> ChatSettings {
        cx.model().next.read(cx).settings(cx)
    }

    /// The model it is asked for, as its catalog names it.
    pub(super) fn model_name(&self, cx: &App) -> SharedString {
        let selection = &self.selection;
        let accounts = cx.model().accounts.read(cx);
        let listed = accounts.listed(selection.provider, selection.connection.as_ref());
        let listed = listed.map_or(&[][..], Vec::as_slice);
        names::selected_model_name(&selection.model, listed)
    }

    /// Where the agent runs, and as whom.
    fn place(&self, cx: &App) -> impl IntoElement + use<> {
        let look = cx.look();
        let model = cx.model();
        let fleet = &model.workspace.read(cx).settings().fleet;
        let connection = self.selection.connection.as_deref();
        let account = connection.and_then(|id| fleet.account_of(id));
        let account = account.map_or("Existing CLI login", |account| &account.name);
        let computer = model.next.read(cx).computer(cx);
        let views = fleet.computer_views();
        let computer = views.iter().find(|view| view.id == computer);
        let computer = computer.map_or("This computer", |view| &view.name);
        let inventory = self.inventory.as_deref();
        let location = self.selection.location.as_ref();
        let folder = match (inventory, location) {
            (Some(inventory), _) => inventory.folder.clone(),
            (None, Some(location)) => location.path.clone(),
            _ => "Isolated conversation folder".into(),
        };
        let execution = match inventory {
            Some(inventory) => inventory.execution.clone(),
            None => self.selection.provider.name().into(),
        };
        let code = |id: &'static str, text: SharedString| {
            div()
                .min_w(px(0.))
                .code(look.text_xs, &look)
                .text_color(look.text_secondary)
                .child(selectable(id, text))
        };
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .px(px(12.))
            .py(px(10.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.hover)
            .sized(look.text_sm, &look)
            .child(
                div()
                    .weight(600.)
                    .child(selectable("context/on", format!("{computer} · {account}"))),
            )
            .child(
                div()
                    .text_color(look.text_muted)
                    .child(selectable("context/execution", execution)),
            )
            .child(code("context/folder", folder).w_full())
            .children(inventory.map(|inventory| {
                // The path stands on the line of the words before it.
                let small = look.code.baseline(look.text_xs, look.scale);
                let lower = look.baseline(look.text_sm) - small;
                div()
                    .flex()
                    .w_full()
                    .text_color(look.text_muted)
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .child(aloud("Profile:\u{a0}")),
                    )
                    .child(
                        code("context/profile", inventory.profile.clone())
                            .flex_1()
                            .pt(lower.max(px(0.))),
                    )
            }))
    }

    /// The instruction files that are large, or that the agent reads only part of.
    fn warning(&self, warnings: Vec<Warning>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let cut = warnings.iter().any(|warning| warning.cut.is_some());
        let large = warnings.iter().any(|warning| warning.cut.is_none());
        let (color, background, border) = match cut {
            true => (look.danger, look.danger_soft, look.danger_border),
            false => (look.warning, look.warning_soft, look.warning_border),
        };
        let (title, told) = match cut {
            true => (
                "Instruction files cut",
                "What is past a limit never reaches the model.",
            ),
            false => (
                "Large instruction files",
                "Sent with every request, they fill the model's context.",
            ),
        };
        let lines = warnings.iter().map(|warning| {
            let tokens = format::compact(sizes::tokens(warning.chars));
            let size = format!("{} · ≈{tokens} tokens", format::bytes(warning.bytes));
            let cut = warning.cut.map(|cut| cut.text());
            let says = match &cut {
                Some(cut) => format!("{}, {size}, {cut}", warning.name),
                None => format!("{}, {size}", warning.name),
            };
            spoken(warning.key.clone(), says)
                .hint(warning.path.clone())
                .flex()
                .flex_wrap()
                .gap_x(px(8.))
                .gap_y(px(2.))
                .text_color(look.text_secondary)
                .child(
                    div()
                        .code(look.text_sm, &look)
                        .text_color(look.text)
                        .child(warning.name.clone()),
                )
                .child(size)
                .children(cut.map(|cut| div().text_color(look.danger).child(cut)))
        });
        let lines: Vec<_> = lines.collect();
        let dismissed = warnings;
        measured(
            "context/warning",
            div()
                .flex_none()
                .mt(px(12.))
                .px(px(12.))
                .py(px(10.))
                .border_1()
                .border_color(border)
                .rounded(look.radius_lg)
                .bg(background)
                .sized(look.text_sm, &look)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icon("triangle-alert", 16.).color(color))
                        .child(div().weight(600.).child(aloud(title)))
                        .when(large, |this| {
                            let dismiss = text_button("context/dismiss", "Dismiss").on_click(
                                cx.listener(move |_, _, _, cx| {
                                    sizes::dismiss(&dismissed, cx);
                                    cx.notify();
                                }),
                            );
                            this.child(div().ml_auto().child(dismiss))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .mt(px(6.))
                        .pl(px(24.))
                        .children(lines),
                )
                .child(quiet(aloud(told), look.text_xs, cx).mt(px(4.)).ml(px(24.))),
        )
    }

    /// The instructions of the chat itself, which its settings hold.
    fn own_instructions(&self, text: SharedString, cx: &mut Context<Self>) -> impl IntoElement {
        let name = "Conversation instructions";
        let toggle = cx.processor(|inspector: &mut Self, open, _, cx| {
            inspector.own_open = open;
            cx.notify();
        });
        div().flex_none().mt(px(14.)).child(
            disclosure("context/own", name, self.own_open)
                .heading(move |heading, cx| summary(heading, name, cx))
                .content(move |_, cx| {
                    let look = cx.look();
                    let text = div()
                        .p(px(12.))
                        .text_size(look.text_sm)
                        .leading(look.leading_normal)
                        .child(selectable("context/own-text", text));
                    scroll_box("context/own-box")
                        .mt(px(8.))
                        .max_h(px(180.))
                        .border_1()
                        .border_color(look.border)
                        .rounded(look.radius_md)
                        .bg(look.code_bg)
                        .overflow_hidden()
                        .child(text)
                })
                .on_change(toggle),
        )
    }

    /// One of the tabs, a button as each of 1.x's is.
    fn tab(
        &self,
        (tab, name, mark): (Tab, &'static str, &'static str),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let held = Held::new(
            SharedString::from(format!("context/tab/{name}")),
            None,
            true,
            window,
            cx,
        );
        let chosen = self.tab == tab;
        let color = if chosen || held.hovered() {
            look.text
        } else {
            look.text_muted
        };
        let color = fading(&held.id, "color", color, window, cx);
        let shown = if chosen { 1. } else { 0. };
        let shown = moving(
            &held.id,
            "line",
            shown,
            look.duration_fast,
            EASE,
            window,
            cx,
        );
        let count = match tab {
            Tab::Of(kind) => Some(match &self.inventory {
                Some(inventory) => inventory.of(kind).count().to_string(),
                None => "—".into(),
            }),
            _ => None,
        };
        let says = match &count {
            Some(count) => format!("{name} {count}"),
            None => name.into(),
        };
        let button = gpui_kit::base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(says)
            .aria_toggled(chosen.into())
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(6.))
            .mb(px(-1.))
            .px(px(10.))
            .pt(px(9.))
            .pb(px(10.))
            .border_b_2()
            .border_color(look.accent_strong.opacity(shown))
            .sized(look.text_sm, &look)
            .weight(500.)
            .text_color(color)
            .child(icon(mark, 15.).color(color))
            .child(name)
            .children(count.map(|count| {
                div()
                    .min_w(look.text_px(18.))
                    .px(px(5.))
                    .rounded(look.radius_full)
                    .bg(look.hover)
                    .text_color(look.text_muted)
                    .text_size(look.text_2xs)
                    .line_height(look.text_px(16.))
                    .font_features(look.interface.with(&[("tnum", 1)]))
                    .text_center()
                    .child(count)
            }))
            .on_click(cx.listener(move |inspector, _, window, cx| {
                inspector.choose(tab, window, cx);
            }));
        ringed(button, &held, px(0.))
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let search = self.search_state(window, cx);
        let again = Button::icon(
            "context/again",
            icon("refresh-cw", 15.).spins(self.loading),
            "Refresh model context",
        )
        .disabled(self.loading)
        .on_click(cx.listener(|inspector, _, _, cx| inspector.read(cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .mt(px(14.))
            .mb(px(4.))
            .child(icon("search", 15.).color(look.text_muted))
            .child(field("context/filter", "Filter context sources", &search))
            .child(again)
    }

    pub(super) fn search_state(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let search = self.search.get_or_insert_with(|| {
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter by name, path, or scope…"))
        });
        search.clone()
    }

    /// Everything above the list.
    pub(super) fn head(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let inventory = self.inventory.as_deref();
        let warnings = inventory.map(|found| sizes::shown(found, &self.selection, cx));
        let warnings = warnings.filter(|warnings| !warnings.is_empty());
        let own = self.settings(cx).instructions.clone();
        let tabs: Vec<_> = TABS
            .into_iter()
            .map(|tab| self.tab(tab, window, cx))
            .collect();
        let shows_prompt = self.tab == Tab::Prompt;
        let error = self.error.clone().filter(|_| !shows_prompt);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .child(measured("context/place", self.place(cx)))
            .children(warnings.map(|warnings| self.warning(warnings, cx)))
            .when(!own.trim().is_empty(), |this| {
                this.child(self.own_instructions(own, cx))
            })
            .child(
                // The line of the chosen tab covers the one below them all.
                div()
                    .id("context/tabs")
                    .aria_label("Context categories")
                    .relative()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(2.))
                    .mt(px(16.))
                    .pb(hairline(&look))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .border_b_1()
                            .border_color(look.border),
                    )
                    .children(tabs),
            )
            .when(!shows_prompt, |this| this.child(self.search(window, cx)))
            .children(error.map(|error| trouble("context/error", error, cx)))
    }
}
