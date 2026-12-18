//! Confirmation, run parameters, computer failover and note editing.
use super::*;
use fields::{Form, Scope, Text};
use labels::{list, nonempty, string};
use studio_workflow::{TRIGGERS, trigger_of};

pub(super) enum Dialog {
    Start {
        trigger: String,
        values: BTreeMap<String, String>,
        driver: RunDriverChoice,
    },
    DraftDriver(RunDriverChoice),
    RunDriver(RunDriverChoice),
    Stop,
    Remove {
        chats: Vec<String>,
        also: bool,
        revision: u64,
        run: bool,
    },
    Note {
        id: Option<String>,
        title: String,
        text: String,
    },
    EraseNote(String),
}

fn continuing(catalog: &Catalog, driver: &RunDriverChoice) -> Vec<String> {
    if !driver.elsewhere {
        return vec![];
    }
    if let Some(list) = &driver.continue_on {
        return list
            .iter()
            .filter(|&id| id != &driver.preferred)
            .cloned()
            .collect();
    }
    catalog
        .drivers()
        .filter(|m| m.id != driver.preferred)
        .map(|m| m.id.clone())
        .collect()
}
pub(super) fn adjust(catalog: &Catalog, driver: &mut RunDriverChoice, key: Edit, value: &Value) {
    let mut list = continuing(catalog, driver);
    match key {
        Edit::Driver => {
            let preferred = string(value);
            if preferred.is_empty() {
                return;
            }
            let all = catalog
                .drivers()
                .filter(|m| m.id != driver.preferred)
                .count()
                == list.len();
            list.retain(|id| id != preferred);
            if all && !driver.preferred.is_empty() && driver.preferred != preferred {
                list.push(driver.preferred.clone())
            }
            driver.preferred = preferred.into();
        }
        Edit::Continue(id) => {
            list.retain(|v| v != &id);
            if value == true && driver.preferred != id {
                list.push(id);
            }
        }
        _ => return,
    }
    driver.elsewhere = true;
    driver.continue_on = Some(list);
}
pub(super) fn driver_summary(catalog: &Catalog, driver: &RunDriverChoice) -> String {
    let name = |id: &str| nonempty(catalog.computer_name(id), "Another computer").to_string();
    let preferred = name(&driver.preferred);
    let others = catalog
        .drivers()
        .filter(|m| m.id != driver.preferred)
        .count();
    if others == 0 {
        return preferred;
    }
    let list = continuing(catalog, driver);
    if list.is_empty() {
        return format!("{preferred} only");
    }
    if list.len() == others {
        return format!("{preferred}, then any");
    }
    format!(
        "{preferred}, then {}",
        list.iter()
            .map(|id| name(id))
            .collect::<Vec<_>>()
            .join(", ")
    )
}
pub(super) fn drivers(form: &mut Form<'_, '_>, catalog: &Catalog, driver: &RunDriverChoice) -> Div {
    let options = catalog
        .drivers()
        .map(|m| {
            let choice = Choice::new(m.id.clone(), m.name.clone()).icon(if m.server {
                "server"
            } else {
                "laptop"
            });
            if !m.online {
                choice.detail("Offline")
            } else if m.server {
                choice.detail("Server")
            } else {
                choice
            }
        })
        .collect();
    let mut area = col()
        .min_w_0()
        .w_full()
        .gap(zoom_px(10.))
        .flex_none()
        .child(form.pick(Edit::Driver, "Runs on", &driver.preferred, options));
    let list = continuing(catalog, driver);
    let mut items = col().min_w_0().gap(zoom_px(3.));
    let mut any = false;
    for m in catalog.drivers().filter(|m| m.id != driver.preferred) {
        any = true;
        items = items.child(
            form.check(Edit::Continue(m.id.clone()), &m.name, list.contains(&m.id))
                .when(m.server, |d| d.child(icon("server", 13., palette().sub)))
                .when(!m.online, |d| {
                    d.child(label("Offline", 12., palette().muted))
                }),
        );
    }
    if any {
        area = area.child(fields::group("Continue on while it is offline", items))
    }
    area
}
fn start_driver(catalog: &Catalog, def: &WorkflowDefinition) -> RunDriverChoice {
    RunDriverChoice {
        preferred: catalog.default_driver.clone(),
        elsewhere: def.elsewhere,
        continue_on: def.continue_on.clone(),
    }
}
fn triggers(d: &WorkflowDefinition) -> impl Iterator<Item = &WorkflowNode> {
    d.graph.nodes.iter().filter(|n| n.kind == "start")
}
fn trigger_id(d: &WorkflowDefinition) -> Option<String> {
    triggers(d)
        .find(|n| trigger_of(n) == "manual")
        .or_else(|| triggers(d).next())
        .map(|n| n.id.clone())
}
fn arguments(node: &WorkflowNode, values: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    list(&node.config["inputs"])
        .iter()
        .map(|input| {
            let key = string(&input["name"]);
            let value = values
                .get(key)
                .cloned()
                .unwrap_or_else(|| string(&input["default"]).to_owned());
            (key.to_owned(), value)
        })
        .collect()
}
impl Workflows {
    pub fn dialog_visible(&self) -> bool {
        self.modal.is_some()
    }
    pub(super) fn dialog(&mut self, dialog: Dialog, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            return;
        }
        self.fields.dismiss(cx);
        self.list.update(cx, |p, cx| p.dismiss(cx));
        self.error.clear();
        self.modal = Some(dialog);
        self.modal_fields = Fields::default();
        self.modal_scroll = ScrollHandle::new();
        self.return_focus = w.focused(cx);
        self.modal_focus.focus(w, cx);
        cx.notify();
    }
    pub(super) fn close_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal_busy.is_some() {
            return;
        }
        self.modal_fields.dismiss(cx);
        self.modal = None;
        self.modal_fields = Fields::default();
        if let Some(handle) = self.return_focus.take() {
            handle.focus(w, cx)
        }
        cx.notify();
    }
    pub(super) fn remove_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (mut chats, revision, run) = if let Some(d) = self.drafts.get(&self.page.id) {
            if d.saving() || d.dirty {
                self.save(&self.page.id.clone(), cx);
                self.error = "Wait for the workflow to save.".into();
                cx.notify();
                return;
            }
            (
                d.body
                    .assistant
                    .iter()
                    .map(|a| a.conversation_id.clone())
                    .collect::<Vec<_>>(),
                d.revision,
                false,
            )
        } else if let Some(data) = &self.data {
            if data.run.active() {
                return;
            }
            let chats = data
                .run
                .agents
                .iter()
                .filter(|a| data.run.owns(a))
                .map(|a| a.conversation_id.clone())
                .collect();
            (chats, data.open.doc.revision, true)
        } else {
            return;
        };
        chats.sort_unstable();
        chats.dedup();
        self.dialog(
            Dialog::Remove {
                chats,
                revision,
                also: true,
                run,
            },
            w,
            cx,
        );
    }
    pub(super) fn start(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let id = self.page.id.clone();
        let Some(draft) = self.drafts.get(&id) else {
            return;
        };
        if self.issues.iter().any(|i| i.blocking) || self.starting() {
            return;
        }
        if draft.dirty || draft.saving() {
            self.run_after_save = Some(id.clone());
            self.save(&id, cx);
            return;
        }
        let Some(trigger) = trigger_id(&draft.body) else {
            return;
        };
        let driver = start_driver(&self.catalog, &draft.body);
        if draft
            .node(&trigger)
            .is_some_and(|n| list(&n.config["inputs"]).is_empty())
            && triggers(&draft.body).count() == 1
            && self.catalog.drivers().count() <= 1
            && !driver.preferred.is_empty()
        {
            self.launch(trigger, BTreeMap::new(), driver, cx);
        } else {
            self.dialog(
                Dialog::Start {
                    driver,
                    trigger,
                    values: BTreeMap::new(),
                },
                w,
                cx,
            )
        }
    }
    pub(super) fn starting(&self) -> bool {
        self.pending
            .values()
            .flatten()
            .any(|op| matches!(op, Pending::Start))
    }
    fn launch(
        &mut self,
        trigger: String,
        values: BTreeMap<String, String>,
        driver: RunDriverChoice,
        cx: &mut Context<Self>,
    ) {
        if self.starting() || driver.preferred.is_empty() {
            return;
        }
        let Some(node) = self
            .drafts
            .get(&self.page.id)
            .and_then(|d| d.node(&trigger))
            .filter(|n| n.kind == "start")
        else {
            self.error = "Choose a trigger.".into();
            cx.notify();
            return;
        };
        let inputs = arguments(node, &values);
        let id = new_id();
        if self.modal.is_some() {
            self.modal_busy = Some(id.clone());
        }
        self.issue(
            id.clone(),
            WorkflowAction::Start {
                id,
                definition_id: self.page.id.clone(),
                driver,
                inputs,
                trigger: Some(trigger),
            },
            Pending::Start,
            cx,
        );
    }
    pub(super) fn edit_dialog(&mut self, key: Edit, value: Value, cx: &mut Context<Self>) {
        if self.modal_busy.is_some() {
            return;
        }
        let Some(dialog) = self.modal.as_mut() else {
            return;
        };
        match (dialog, key) {
            (Dialog::Start { trigger, .. }, Edit::Trigger) => *trigger = string(&value).into(),
            (Dialog::Start { values, .. }, Edit::Argument(key)) => {
                values.insert(key, string(&value).into());
            }
            (
                Dialog::Start { driver, .. }
                | Dialog::DraftDriver(driver)
                | Dialog::RunDriver(driver),
                key,
            ) => adjust(&self.catalog, driver, key, &value),
            (Dialog::Note { title, .. }, Edit::Title) => *title = string(&value).into(),
            (Dialog::Note { text, .. }, Edit::Body) => *text = string(&value).into(),
            (Dialog::Remove { also, .. }, Edit::AlsoChats) => *also = value == true,
            _ => return,
        }
        cx.notify();
    }
    pub(super) fn command(
        &mut self,
        kind: &str,
        activation_id: Option<String>,
        driver: Option<RunDriverChoice>,
        cx: &mut Context<Self>,
    ) {
        let id = self.page.id.clone();
        self.issue(
            id.clone(),
            WorkflowAction::Command {
                id,
                kind: kind.into(),
                activation_id,
                driver,
            },
            Pending::Command,
            cx,
        )
    }
    pub(super) fn confirm(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal_busy.is_some() || self.modal_fields.open(cx) {
            return;
        }
        let Some(dialog) = &self.modal else {
            return;
        };
        let id = self.page.id.clone();
        match dialog {
            Dialog::Start {
                trigger,
                values,
                driver,
            } => self.launch(trigger.clone(), values.clone(), driver.clone(), cx),
            Dialog::DraftDriver(driver) => {
                if driver.preferred.is_empty() {
                    return;
                }
                self.page.driver = Some(driver.clone());
                let mut draft = Kind::Dynamic.scratch(None);
                draft["driver"] = json!(driver);
                cx.emit(Event::DraftChanged(draft));
                self.close_dialog(w, cx);
                self.redraw(false, cx);
            }
            Dialog::RunDriver(driver) => {
                if driver.preferred.is_empty() {
                    return;
                }
                self.modal_busy = Some(id);
                self.command("driver", None, Some(driver.clone()), cx);
            }
            Dialog::Stop => {
                self.modal_busy = Some(id);
                self.command("stop", None, None, cx);
            }
            Dialog::Remove {
                chats,
                also,
                revision,
                ..
            } => {
                let remove = if *also { chats.clone() } else { vec![] };
                self.modal_busy = Some(id.clone());
                self.issue(
                    id.clone(),
                    WorkflowAction::Remove {
                        id,
                        expected: *revision,
                    },
                    Pending::Remove(remove),
                    cx,
                )
            }
            Dialog::Note {
                id: note_id,
                title,
                text,
            } => {
                if text.trim().is_empty() {
                    return;
                }
                self.modal_busy = Some(id.clone());
                self.issue(
                    id.clone(),
                    WorkflowAction::Note {
                        id,
                        note_id: note_id.clone(),
                        title: title.clone(),
                        text: text.clone(),
                        deleted: false,
                    },
                    Pending::Note,
                    cx,
                )
            }
            Dialog::EraseNote(note_id) => {
                self.modal_busy = Some(id.clone());
                self.issue(
                    id.clone(),
                    WorkflowAction::Note {
                        id,
                        note_id: Some(note_id.clone()),
                        title: String::new(),
                        text: String::new(),
                        deleted: true,
                    },
                    Pending::Note,
                    cx,
                )
            }
        }
    }
    pub(super) fn draw_dialog(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.modal.as_ref()?;
        let bounds = w.viewport_size();
        let p = palette();
        let busy = self.modal_busy.is_some();
        let mut danger = false;
        let mut ready = !busy;
        let mut body = col().gap(zoom_px(14.)).w_full().min_w_0().pb(zoom_px(4.));
        let name = self.current().map_or("", |s| &s.title);
        let name = name.to_owned();
        let mut form = self.modal_fields.form(Scope::Dialog, &self.marks, w, cx);
        let (heading, action) = match dialog {
            Dialog::Start {
                trigger,
                values,
                driver,
            } => {
                let draft = self.drafts.get(&self.page.id)?;
                let options = triggers(&draft.body)
                    .map(|n| {
                        let kind = trigger_of(n);
                        let detail = TRIGGERS
                            .iter()
                            .find(|(id, _)| id == &kind)
                            .map_or("", |p| p.1);
                        Choice::new(n.id.clone(), nonempty(&n.title, &n.key).to_owned())
                            .detail(detail)
                            .icon(glyph(&format!("trigger:{kind}")))
                    })
                    .collect::<Vec<_>>();
                if options.len() > 1 {
                    body = body.child(form.pick(Edit::Trigger, "Start at", trigger, options));
                }
                let chosen = draft.node(trigger).filter(|n| n.kind == "start");
                if let Some(n) = chosen {
                    for input in list(&n.config["inputs"]) {
                        let key = string(&input["name"]);
                        let title = nonempty(string(&input["label"]), key);
                        let value = values
                            .get(key)
                            .map_or_else(|| string(&input["default"]), String::as_str);
                        body = body.child(form.text(
                            Edit::Argument(key.to_owned()),
                            Text::new(title, value).rows(if input["multiline"] == true {
                                4
                            } else {
                                1
                            }),
                        ));
                    }
                }
                body = body.child(drivers(&mut form, &self.catalog, driver));
                ready &= chosen.is_some()
                    && !driver.preferred.is_empty()
                    && !self.issues.iter().any(|i| i.blocking);
                (
                    format!("Run {}", draft.body.name),
                    if busy { "Starting…" } else { "Run" },
                )
            }
            Dialog::RunDriver(driver) | Dialog::DraftDriver(driver) => {
                body = body.child(drivers(&mut form, &self.catalog, driver));
                ready &= !driver.preferred.is_empty();
                ("Where it runs".into(), "Save")
            }
            Dialog::Stop => {
                danger = true;
                body = body.child(label(
                    format!("Stop {name}? Its running replies stop too."),
                    14.,
                    p.txt,
                ));
                ("Stop run".into(), "Stop run")
            }
            Dialog::Remove {
                chats, also, run, ..
            } => {
                danger = true;
                let question = if *run {
                    format!("Delete the run {name} and its history?")
                } else {
                    format!("Delete {name}? Its runs stay.")
                };
                body = body.child(label(question, 14., p.txt));
                if !chats.is_empty() {
                    let caption = if *run {
                        format!("Also delete its {}", labels::count(chats.len(), "chat"))
                    } else {
                        "Also delete its chat".into()
                    };
                    body = body.child(form.check(Edit::AlsoChats, &caption, *also));
                }
                (
                    if *run {
                        "Delete run"
                    } else {
                        "Delete workflow"
                    }
                    .into(),
                    "Delete",
                )
            }
            Dialog::Note { id, title, text } => {
                body = body
                    .child(form.text(Edit::Title, Text::new("Title", title)))
                    .child(form.text(Edit::Body, Text::new("Note", text).rows(6)));
                ready &= !text.trim().is_empty();
                (
                    if id.is_some() {
                        "Edit note"
                    } else {
                        "New note"
                    }
                    .into(),
                    "Save",
                )
            }
            Dialog::EraseNote(_) => {
                danger = true;
                body = body.child(label("Delete this note?", 14., p.txt));
                ("Delete note".into(), "Delete")
            }
        };
        drop(form);
        if !self.error.is_empty() {
            body = body.child(
                label(self.error.clone(), 13., p.alert)
                    .id("workflow-dialog-error")
                    .role(Role::Alert),
            )
        }
        let submit = text_button(
            "workflow-ok",
            action,
            if danger {
                ButtonKind::Danger
            } else {
                ButtonKind::Primary
            },
        )
        .children(self.marks.at("confirm"));
        let cancel = text_button("workflow-cancel", "Cancel", ButtonKind::Secondary)
            .children(self.marks.at("cancel"));
        let close = glyph_button("close-workflow-dialog", "Close", "x");
        let frame = col()
            .id("workflow-dialog")
            .role(Role::Dialog)
            .aria_label(heading.clone())
            .occlude()
            .tab_group()
            .track_focus(&self.modal_focus)
            .tab_stop(false)
            .bg(rgb(p.sheet))
            .rounded(radius(14.))
            .shadow_lg()
            .border_1()
            .border_color(rgb(p.strong))
            .w((bounds.width - zoom_px(28.)).min(ui_px(480.)).max(px(1.)))
            .max_h((bounds.height - zoom_px(28.)).max(px(1.)))
            .p(zoom_px(18.))
            .gap(zoom_px(16.))
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" && !s.modal_fields.open(cx) {
                    s.close_dialog(w, cx);
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }))
            .child(
                row()
                    .flex_none()
                    .gap(zoom_px(8.))
                    .child(title(heading, 16., p.txt).flex_1().min_w_0().truncate())
                    .child(if busy {
                        inert(close)
                    } else {
                        close.on_click(cx.listener(|s, _, w, cx| s.close_dialog(w, cx)))
                    }),
            )
            .child(
                div()
                    .relative()
                    .min_h_0()
                    .flex_shrink(1.)
                    .w_full()
                    .child(
                        div()
                            .id("workflow-dialog-body")
                            .max_h((bounds.height - zoom_px(172.)).max(px(1.)))
                            .track_scroll(&self.modal_scroll)
                            .overflow_y_scroll()
                            .pr(zoom_px(5.))
                            .child(body),
                    )
                    .child(base::Scrollbar::vertical(&self.modal_scroll)),
            )
            .child(
                row()
                    .flex_none()
                    .justify_end()
                    .gap(zoom_px(8.))
                    .child(if busy {
                        inert(cancel)
                    } else {
                        cancel.on_click(cx.listener(|s, _, w, cx| s.close_dialog(w, cx)))
                    })
                    .child(if ready {
                        submit.on_click(cx.listener(|s, _, w, cx| s.confirm(w, cx)))
                    } else {
                        inert(submit)
                    }),
            );
        let backdrop = div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(token_rgba("backdrop")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    if !s.modal_fields.open(cx) {
                        s.close_dialog(w, cx)
                    }
                    cx.stop_propagation()
                }),
            );
        let overlay = center()
            .w(bounds.width)
            .h(bounds.height)
            .child(backdrop)
            .child(frame);
        Some(
            deferred(anchored().position(point(px(0.), px(0.))).child(overlay))
                .with_priority(1)
                .into_any_element(),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::super::{Catalog, Edit, Machine};
    use super::{adjust, arguments, continuing, start_driver, trigger_id};
    use serde_json::json;
    use std::collections::BTreeMap;
    use studio_workflow::{Point, RunDriverChoice, new_definition, new_node};
    #[test]
    fn continuation_keeps_an_explicit_allowlist_when_primary_changes() {
        let catalog = Catalog {
            computers: ["a", "b", "c"]
                .into_iter()
                .map(|s| Machine {
                    driver: true,
                    id: s.into(),
                    ..Machine::default()
                })
                .collect(),
            ..Catalog::default()
        };
        let mut driver = RunDriverChoice {
            preferred: "a".into(),
            ..Default::default()
        };
        assert_eq!(continuing(&catalog, &driver), ["b", "c"]);
        adjust(&catalog, &mut driver, Edit::Driver, &json!("b"));
        assert_eq!(continuing(&catalog, &driver), ["c", "a"]);
        adjust(
            &catalog,
            &mut driver,
            Edit::Continue("a".into()),
            &json!(false),
        );
        adjust(&catalog, &mut driver, Edit::Driver, &json!("c"));
        assert!(continuing(&catalog, &driver).is_empty());
        assert_eq!(driver.continue_on, Some(vec![]));
    }
    #[test]
    fn initial_manual_trigger_only_includes_its_own_inputs_with_defaults() {
        let mut def = new_definition("Tasks", json!({"kind":"user"}), 0).unwrap();
        def.runs_on = "timer".into();
        def.elsewhere = false;
        def.graph.nodes[0].config["trigger"] = "watch".into();
        let mut next = new_node("start", Point::default(), &def.graph).unwrap();
        next.config["inputs"] =
            json!([{"name":"msg","default":"Hello"},{"name":"dest","default":"local"}]);
        def.graph.nodes.push(next.clone());
        assert_eq!(trigger_id(&def), Some(next.id.clone()));
        let fields = arguments(
            &next,
            &BTreeMap::from([("msg".into(), "".into()), ("other".into(), "x".into())]),
        );
        assert_eq!(
            fields,
            BTreeMap::from([("msg".into(), "".into()), ("dest".into(), "local".into())])
        );
        let driver = start_driver(
            &Catalog {
                default_driver: "manual".into(),
                ..Catalog::default()
            },
            &def,
        );
        assert_eq!(driver.preferred, "manual");
        assert!(!driver.elsewhere);
    }
}
