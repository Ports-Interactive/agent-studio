//! Grouping is a local host action. The Viewer can manage eligible accounts
//! through that host but cannot claim a computer as its own.
use super::*;
use crate::controls::{Choice, Picked, Picker};
use domain::accounts::ComputerEdit;

pub(super) struct Selection {
    edit: ComputerEdit,
    choices: Vec<domain::Computer>,
    picker: Entity<Picker>,
    expanded: bool,
}

impl Workspace {
    pub(in crate::workspace) fn computer_details(&self) -> Result<ComputerEdit, String> {
        if cfg!(target_family = "wasm") {
            return Err("Manage this computer on its desktop.".into());
        }
        ComputerEdit::new(&self.store.meta.fleet, &self.environment)
    }
}

impl Studio {
    pub(in crate::workspace) fn setup_computer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let edit = match self.ws().computer_details() {
            Ok(state) => state,
            Err(error) => return self.account_error(error, cx),
        };
        let choices = self.ws().store.meta.fleet.computers.clone();
        let inspect = self.ws().inspect.clone();
        let picker = cx.new(|cx| {
            let mut picker = Picker::new("Group this environment under", w, cx).field(true);
            if let Some(probe) = inspect {
                picker = picker.inspect_options(move |_, choice| {
                    probe
                        .bounds(format!("group-target-{}", choice.id).into())
                        .into_any_element()
                });
            }
            picker.set_options(
                choices
                    .iter()
                    .map(|c| Choice::new(c.id.clone(), c.name.clone()))
                    .collect(),
                &edit.computer.id,
                cx,
            );
            picker
        });
        cx.subscribe_in(&picker, w, |s, picker, _: &Picked, _, cx| {
            if s.ws()
                .accounts
                .group
                .as_ref()
                .is_some_and(|g| g.picker == *picker)
            {
                s.ws_mut().accounts.error = None;
                cx.notify();
            }
        })
        .detach();
        self.ws_mut().accounts.group = Some(Selection {
            edit,
            choices,
            picker,
            expanded: false,
        });
    }
    pub(in crate::workspace) fn manage_computer(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let mut body = col()
            .w_full()
            .gap(zoom_px(12.))
            .when_some(ws.accounts.error.clone(), |d, e| {
                d.child(label(e, 12., p.alert))
            });
        let Some(ui) = &ws.accounts.group else {
            return body;
        };
        body = body.child(label("Computer name", 12., p.sub)).child(
            self.input_box(&ws.field, "Computer name")
                .relative()
                .when_some(ws.inspect.as_ref(), |d, probe| {
                    d.child(probe.bounds("computer-name".into()))
                }),
        );
        if ui.choices.len() > 1 {
            body = body.child(
                self.action("advanced-group", "Group environments", cx, |s, _, _| {
                    if let Some(ui) = &mut s.ws_mut().accounts.group {
                        ui.expanded = !ui.expanded;
                    }
                })
                .gap(zoom_px(6.))
                .min_h(control_px(32.))
                .child(icon(
                    if ui.expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    14.,
                    p.muted,
                ))
                .child(label("Advanced: group environments", 13., p.txt).min_w_0()),
            );
            if ui.expanded {
                body = body
                    .child(label("Group this environment under", 12., p.sub))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .child(ui.picker.clone())
                            .when_some(ws.inspect.as_ref(), |d, probe| {
                                d.child(probe.bounds("computer-group".into()))
                            }),
                    );
            }
        }
        body.child(
            row()
                .justify_end()
                .gap(zoom_px(8.))
                .flex_wrap()
                .child(self.pill("keep-computer", "Cancel", false, cx, Self::dismiss_panel))
                .child(self.pill(
                    "save-panel",
                    if ws.accounts.saving {
                        "Saving…"
                    } else {
                        "Save computer"
                    },
                    true,
                    cx,
                    Self::accept_panel,
                )),
        )
    }
    pub(in crate::workspace) fn save_computer(
        &mut self,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if ws.accounts.saving || cfg!(target_family = "wasm") {
            return;
        }
        let Some(ui) = &ws.accounts.group else { return };
        let Some(target) = ui
            .picker
            .read(cx)
            .selected()
            .and_then(|item| ui.choices.iter().find(|c| c.id == item.id.as_ref()))
        else {
            return self.account_error("Choose a computer.".into(), cx);
        };
        let change = match ui.edit.apply(
            &mut ws.store,
            &ws.environment,
            name,
            target,
            &domain::iso(millis()),
        ) {
            Ok(change) => change,
            Err(e) => return self.account_error(e, cx),
        };
        let generation = ws.accounts.generation;
        ws.accounts.saving = true;
        ws.accounts.error = None;
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                let ws = s.ws_mut();
                ws.accounts.saving = false;
                let current =
                    ws.panel == Some(Panel::Computer) && ws.accounts.generation == generation;
                if let Err(error) = result {
                    change.rollback(&mut ws.store);
                    if current {
                        s.account_error(error, cx)
                    } else {
                        s.warn(error, cx)
                    }
                    return;
                }
                if !change.current(&ws.store.meta.fleet) {
                    return s.warn(
                        "The computer changed while saving. Refresh Connections.",
                        cx,
                    );
                }
                change.drafts(&mut ws.drafts, &ws.store.meta.fleet, millis());
                change.scratch(&mut ws.fresh, &ws.store.meta.fleet);
                s.regroup_project_preferences(&change, cx);
                s.regroup_worktree_preferences(&change, cx);
                if current {
                    s.dismiss_panel(w, cx);
                }
                s.ws().workflow_catalog(cx);
                s.flush(w, cx);
                s.refresh_accounts(w, cx);
                cx.notify();
            }),
        );
    }
}
