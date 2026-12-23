//! CliUpdates.svelte: whether the app keeps this computer's CLIs up to date, and what the last check of
//! each installation came to (model/cli_updates.rs).
use super::parts::{actions, alert, paragraph, then};
use crate::{
    look::HasLook,
    model::{
        CliUpdates as Held, HasModel,
        cli_updates::{CliUpdate, Phase, UPDATED, cli_name},
    },
    ui::{Button, TextStyles, card, checkbox, code_on_line, on_line, spoken_item},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    Role, SharedString, StatefulInteractiveElement, Styled, Task, Window, div, px,
};

pub(super) struct CliUpdates {
    held: Entity<Held>,
    busy: bool,
    error: Option<SharedString>,
}

impl CliUpdates {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        let held = cx.model().cli_updates.clone();
        cx.new(|_| Self {
            held,
            busy: false,
            error: None,
        })
    }

    fn act(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Held, &mut Context<Held>) -> Task<Result<(), String>>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let done = self.held.update(cx, action);
        then(cx, done, |card, done, _| {
            card.busy = false;
            card.error = done.err().map(Into::into);
        });
        cx.notify();
    }

    /// What the last check of an installation came to.
    fn installation(update: &CliUpdate, cx: &App) -> impl IntoElement + use<> {
        let look = cx.look();
        let place = cx.model().workspace.read(cx);
        let place = place.settings().fleet.environment(&update.environment_id);
        let place = place.map_or("This computer".into(), |place| place.name.clone());
        let version = update.version.clone().unwrap_or("Version unknown".into());
        let (name, summary) = (cli_name(update.provider), update.summary());
        let says = format!("{name} {place} {version} {summary}");
        let name = div().text_color(look.text).weight(500.).child(name);
        let beside = |text: SharedString| div().text_color(look.text_secondary).child(text);
        spoken_item(SharedString::from(says.clone()), says)
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(px(10.))
            .gap_y(px(4.))
            .px(px(12.))
            .py(px(10.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.surface_2)
            .child(on_line(name, look.text_md, &look))
            .child(on_line(beside(place), look.text_sm, &look))
            .child(code_on_line(beside(version), look.text_sm, &look))
            .child(
                div()
                    .w_full()
                    .sized(look.text_sm, &look)
                    .text_color(look.text_muted)
                    .child(summary),
            )
    }
}

impl Render for CliUpdates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let card = card("square-terminal", "CLI updates");
        let error = self.error.clone();
        let Some(updates) = self.held.read(cx).updates().cloned() else {
            return card.children(error.map(|error| alert(error, cx)));
        };
        let switches = UPDATED.map(|provider| {
            let name = format!("Update {} automatically", cli_name(provider));
            let change = cx.processor(move |card: &mut Self, automatic, _, cx| {
                card.act(cx, |held, cx| held.set_automatic(provider, automatic, cx));
            });
            let on = updates.automatic.of(provider);
            let id = SharedString::from(format!("update-{}", provider.id()));
            checkbox(id, name, on).disabled(self.busy).on_change(change)
        });
        let switches = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.))
            .children(switches);
        let statuses = &updates.statuses;
        let checked = if statuses.is_empty() {
            let none = paragraph("Not checked yet.", cx).text_size(look.text_sm);
            none.into_any_element()
        } else {
            let installations = statuses.iter().map(|update| Self::installation(update, cx));
            div()
                .id("installations")
                .role(Role::List)
                .aria_label("CLI installations")
                .flex()
                .flex_col()
                .gap(px(8.))
                .mt(px(14.))
                .children(installations.collect::<Vec<_>>())
                .into_any_element()
        };
        let checking = statuses
            .iter()
            .any(|update| update.phase == Phase::Checking);
        let working = self.busy || checking;
        let label = if working {
            "Checking…"
        } else {
            "Check for updates"
        };
        let check = Button::new("check-clis", label)
            .disabled(working)
            .on_click(cx.listener(|card, _, _, cx| card.act(cx, |held, cx| held.check(cx))));
        card.child(switches)
            .children(updates.notice.map(|notice| paragraph(notice, cx)))
            .child(checked)
            .child(actions(14.).child(check))
            .children(error.map(|error| alert(error, cx)))
    }
}
