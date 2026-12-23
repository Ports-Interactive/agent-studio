//! Manage computer: what this computer is called, and which computer its environments stand under.
use super::{
    forms::{close_dialog, form, labelled, open_dialog, text_row, text_state},
    standing::Standing,
};
use crate::{
    look::HasLook,
    model::{HasModel, fleet},
    ui::{
        Button, Choice, Kind, TextStyles, dialog, dialog_actions, dialog_error, disclosure,
        measured, picker,
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, base::input::InputState, div, px,
};
use std::rc::Rc;

pub struct ComputerDialog {
    name: Entity<InputState>,
    group: SharedString,
    open: bool,
    busy: bool,
    error: Option<SharedString>,
}

impl ComputerDialog {
    pub fn open(window: &mut Window, cx: &mut App) {
        let standing = Standing::of(cx);
        let own = standing
            .own_computer()
            .and_then(|id| standing.fleet.computer(id));
        let Some((name, group)) = own.map(|own| (own.name.clone(), own.id.clone())) else {
            return;
        };
        let dialog = cx.new(|cx| Self {
            name: text_state(name, Self::save, window, cx),
            group,
            open: false,
            busy: false,
            error: None,
        });
        open_dialog(dialog, cx);
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn save(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        let workspace = cx.model().workspace.read(cx);
        let here = workspace.installation().map(|here| here.id.clone());
        let Some(here) = here.filter(|_| !self.busy && !name.is_empty()) else {
            return;
        };
        (self.busy, self.error) = (true, None);
        let group = self.group.clone();
        let saved = workspace.keep_settings(move |raw| {
            fleet::group_computer(fleet::registry(raw), &here, &name, &group);
        });
        cx.spawn(async move |form, cx| {
            let saved = saved.await;
            let _ = form.update(cx, |form, cx| {
                form.busy = false;
                match saved {
                    Ok(()) => close_dialog(cx),
                    Err(error) => form.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn groups(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let standing = Standing::of(cx);
        let computers = standing.fleet.computers.iter();
        let choices = computers
            .map(|computer| Choice::new(computer.id.clone(), computer.name.clone()))
            .collect();
        let choose = cx.processor(|form: &mut Self, id: SharedString, _, cx| {
            form.group = id;
            cx.notify();
        });
        let name = "Group this environment under";
        let picker = picker("computer-group", name, Rc::new(choices), self.group.clone())
            .field()
            .disabled(self.busy)
            .on_change(move |id, window, cx| choose(id.clone(), window, cx));
        let row = labelled(name, picker, cx).mt(px(12.));
        let toggle = cx.processor(|form: &mut Self, open, _, cx| {
            form.open = open;
            cx.notify();
        });
        let details = disclosure(
            "group-environments",
            "Advanced: group environments",
            self.open,
        )
        .fits()
        .heading(|heading, cx| {
            let look = cx.look();
            let color = match heading.hovered {
                true => look.text,
                false => look.text_muted,
            };
            div()
                .flex()
                .sized(look.text_sm, &look)
                .weight(500.)
                .text_color(color)
                .child(heading.triangle(look.text_sm, color, &look))
                .child("Advanced: group environments")
        })
        .content(move |_, _| row)
        .on_change(toggle);
        // The room under the heading is the page's, open or not.
        let below = if self.open { 0. } else { 12. };
        div()
            .border_t_1()
            .border_color(look.border)
            .pt(px(14.))
            .pb(px(below))
            .child(details)
    }
}

impl Render for ComputerDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let named = "Computer name";
        let named = text_row("computer-name", named, named, &self.name, false, cx);
        let cancel = Button::new("manage-computer/cancel", "Cancel")
            .disabled(self.busy)
            .on_click(|_, _, cx| close_dialog(cx));
        let save = Button::new("manage-computer/save", "Save computer")
            .kind(Kind::Primary)
            .disabled(self.busy || self.typed(cx).is_empty())
            .on_click(cx.listener(|form, _, window, cx| form.save(window, cx)));
        let rows = form()
            .child(named)
            .child(self.groups(cx))
            .child(dialog_actions(cx).child(cancel).child(save));
        dialog("manage-computer", "Manage computer")
            .busy(self.busy)
            .on_close(|_, cx| close_dialog(cx))
            .children(self.error.clone().map(|error| dialog_error(error, cx)))
            .child(measured("manage-computer/form", rows))
    }
}
