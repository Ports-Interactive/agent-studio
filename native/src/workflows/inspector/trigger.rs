//! What starts a workflow's runs (the Trigger step in WorkflowInspector.svelte): its kind, what that
//! kind watches for, what it does while a run goes on, and the days and hours it starts runs in.
use super::{
    fields::{command_fields, place_fields, providers, remove, says, text},
    step::{Step, place_of},
    times::{hours, new_schedule, schedules},
};
use crate::{
    format,
    look::HasLook,
    model::{HasModel, Provider},
    ui::{Button, Choice, Hinted, TextStyles, icon, selectable},
    workflows::{
        form::{self, group, line, named, note, number, pick, row, typed_number},
        page::runs::{TRIGGERS, kind_of, trigger_name},
        pickers,
        steps::{overlap_label, trigger_icon},
        words::chat_event,
    },
};
use agent_studio_core::workflows::model::{Overlap, TriggerKind, webhook_secret};
use gpui_kit::{
    AnyElement, App, ClipboardItem, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, Styled, Task, Window, div, px,
};
use serde_json::{Value, json};
use std::time::Duration;

/// How long a copied address says that it was.
const COPIED: Duration = Duration::from_millis(1500);

const EVENTS: [&str; 4] = ["completed", "failed", "stopped", "question"];
const ENDINGS: [(&str, &str); 3] = [
    ("completed", "Completes"),
    ("failed", "Fails"),
    ("stopped", "Is stopped"),
];

pub(super) fn list(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
}

pub(super) fn now(cx: &App) -> String {
    format::iso(cx.model().clock.read(cx).now())
}

/// `all` with `item` in it, or without it.
fn with(all: &Value, item: &str, on: bool) -> Value {
    let mut all = list(all);
    all.retain(|known| known != item);
    if on {
        all.push(item.into());
    }
    all.into()
}

impl Step {
    /// Changes one setting of the kind this trigger is.
    fn set_part(&self, part: &'static str, field: &'static str, value: Value, cx: &mut App) {
        self.change(
            |config| {
                let part = config.entry(part).or_insert_with(|| json!({}));
                if part.is_object() {
                    part[field] = value;
                }
            },
            cx,
        );
    }

    /// Hears what a field of one of the trigger's parts comes to hold.
    fn part(
        &self,
        part: &'static str,
        field: &'static str,
    ) -> impl Fn(&SharedString, &mut Window, &mut App) + 'static {
        let step = self.clone();
        move |value, _, cx| step.set_part(part, field, value.to_string().into(), cx)
    }

    fn part_flag(
        &self,
        label: &'static str,
        part: &'static str,
        field: &'static str,
        cx: &App,
    ) -> AnyElement {
        let step = self.clone();
        let on = self.value(part)[field].as_bool().unwrap_or_default();
        let set = move |on: bool, _: &mut Window, cx: &mut App| {
            step.set_part(part, field, on.into(), cx);
        };
        form::toggle(
            self.field_id(&format!("{part}/{field}")),
            label,
            on,
            set,
            &cx.look(),
        )
        .into_any_element()
    }

    fn part_pick(
        &self,
        label: &'static str,
        part: &'static str,
        field: &'static str,
        options: Vec<Choice>,
        cx: &App,
    ) -> AnyElement {
        let id = self.field_id(&format!("{part}/{field}"));
        let value = text(&self.value(part)[field]);
        let control = pick(id, label, options, value, self.part(part, field));
        named(label, control, cx).into_any_element()
    }

    /// Which of `items` a list of one of the trigger's parts holds.
    fn part_list(
        &self,
        part: &'static str,
        field: &'static str,
        items: Vec<(&'static str, &'static str)>,
        cx: &App,
    ) -> Vec<AnyElement> {
        let all = &self.value(part)[field];
        let boxes = items.into_iter().map(|(item, label)| {
            let step = self.clone();
            let on = list(all).iter().any(|known| known == item);
            let set = move |on: bool, _: &mut Window, cx: &mut App| {
                let all = with(&step.value(part)[field], item, on);
                step.set_part(part, field, all, cx);
            };
            let id = self.field_id(&format!("{part}/{field}/{item}"));
            form::toggle(id, label, on, set, &cx.look()).into_any_element()
        });
        boxes.collect()
    }

    /// Makes it a trigger of another kind. A title that still names the kind follows the new one.
    fn choose_trigger(&self, kind: TriggerKind, cx: &mut App) {
        let at = now(cx);
        self.change(
            |config| {
                config.insert("trigger".into(), kind.word().into());
                let secret = config
                    .get("webhook")
                    .map(|webhook| text(&webhook["secret"]));
                if kind == TriggerKind::Webhook && secret.is_none_or(|secret| secret.is_empty()) {
                    config.insert("webhook".into(), json!({ "secret": webhook_secret() }));
                }
                let scheduled = config
                    .get("schedules")
                    .is_some_and(|all| !list(all).is_empty());
                if kind == TriggerKind::Schedule && !scheduled {
                    config.insert("schedules".into(), json!([new_schedule(&at)]));
                }
            },
            cx,
        );
        self.editor.update(cx, |editor, cx| {
            let names = |node: &mut agent_studio_core::workflows::model::Node| {
                let title = node.title.as_str();
                let generic = matches!(title, "" | "Start" | "Trigger")
                    || TRIGGERS.iter().any(|kind| trigger_name(*kind) == title);
                if generic {
                    node.title = trigger_name(kind).into();
                }
            };
            editor.change_step(&self.id, names, cx);
        });
    }

    fn change_input(&self, at: usize, field: &str, value: Value, cx: &mut App) {
        self.change(
            |config| {
                let inputs = config.get_mut("inputs").and_then(Value::as_array_mut);
                if let Some(input) = inputs.and_then(|all| all.get_mut(at)) {
                    input[field] = value;
                }
            },
            cx,
        );
    }

    /// Takes the item at `at` of a list away, or adds one to it.
    pub(super) fn change_list(
        &self,
        field: &'static str,
        change: impl FnOnce(&mut Vec<Value>),
        cx: &mut App,
    ) {
        self.change(
            |config| {
                let all = config.entry(field).or_insert_with(|| json!([]));
                if let Some(all) = all.as_array_mut() {
                    change(all);
                }
            },
            cx,
        );
    }
}

/// The settings of a trigger.
pub fn fields(step: &Step, cx: &mut App) -> Vec<AnyElement> {
    let kind = kind_of(&step.text("trigger")).unwrap_or(TriggerKind::Manual);
    let options = TRIGGERS.iter().map(|kind| {
        Choice::new(kind.word(), trigger_name(*kind)).icon(icon(trigger_icon(*kind), 15.))
    });
    let chooses = step.clone();
    let which = pick(
        step.field_id("trigger"),
        "Trigger",
        options.collect(),
        kind.word(),
        move |id, _, cx| {
            if let Some(kind) = kind_of(id) {
                chooses.choose_trigger(kind, cx);
            }
        },
    )
    .icon(icon(trigger_icon(kind), 15.));
    let mut fields = vec![named("Starts when", which, cx).into_any_element()];
    fields.extend(match kind {
        TriggerKind::Manual => Vec::new(),
        TriggerKind::Schedule => Vec::new(),
        TriggerKind::Chat => chat(step, cx),
        TriggerKind::Workflow => workflow(step, cx),
        TriggerKind::Webhook => webhook(step, cx),
        TriggerKind::Computer => computer(step, cx),
        TriggerKind::Usage => usage(step, cx),
        TriggerKind::Watch => watch(step, cx),
    });
    if kind != TriggerKind::Manual {
        let overlaps = [Overlap::Parallel, Overlap::Skip, Overlap::Queue];
        let overlaps = overlaps.map(|overlap| Choice::new(overlap.word(), overlap_label(overlap)));
        fields.push(step.picks("While a run goes on", "overlap", overlaps.to_vec(), cx));
        fields.extend(hours(step, cx));
    }
    match kind {
        TriggerKind::Manual => fields.push(inputs(step)),
        TriggerKind::Schedule => fields.push(schedules(step, cx)),
        _ => {}
    }
    fields
}

fn any(name: &'static str, more: Vec<Choice>) -> Vec<Choice> {
    let mut all = vec![Choice::new("", name)];
    all.extend(more);
    all
}

fn chat(step: &Step, cx: &App) -> Vec<AnyElement> {
    let chat = step.value("chat");
    let events = EVENTS.map(|event| (event, chat_event(event))).to_vec();
    let environment = text(&chat["environmentId"]);
    let on = match environment.is_empty() {
        true => pickers::here(cx),
        false => environment,
    };
    let folder = line(step.field_id("chat/path"), "Folder", text(&chat["path"]))
        .placeholder("Any folder")
        .offers(pickers::folders(&on, cx))
        .on_type(step.part("chat", "path"));
    let title = line(
        step.field_id("chat/title"),
        "Title contains",
        text(&chat["title"]),
    )
    .placeholder("Any title")
    .on_type(step.part("chat", "title"));
    vec![
        group("In a chat")
            .children(step.part_list("chat", "events", events, cx))
            .into_any_element(),
        row([
            step.part_pick(
                "Computer",
                "chat",
                "environmentId",
                pickers::computers_or("Any computer", cx),
                cx,
            ),
            step.part_pick(
                "Agent",
                "chat",
                "provider",
                any("Any agent", providers()),
                cx,
            ),
        ])
        .into_any_element(),
        named("Folder", folder, cx).into_any_element(),
        named("Title contains", title, cx).into_any_element(),
        step.part_flag("Include chats workflows start", "chat", "workflowChats", cx),
    ]
}

fn workflow(step: &Step, cx: &App) -> Vec<AnyElement> {
    let workflows = any("Any other workflow", pickers::workflows(cx));
    vec![
        step.part_pick("Workflow", "workflow", "workflowId", workflows, cx),
        group("When its run")
            .children(step.part_list("workflow", "statuses", ENDINGS.to_vec(), cx))
            .into_any_element(),
    ]
}

/// Copies a webhook's address, and says for a moment that it did.
#[derive(IntoElement)]
struct CopyUrl {
    id: ElementId,
    url: SharedString,
}

impl RenderOnce for CopyUrl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let copied = window.use_keyed_state((self.id.clone(), "copied"), cx, |_, _| None);
        let says = match copied.read(cx) {
            Some(_) => "Copied",
            None => "Copy",
        };
        Button::icon(self.id, icon("copy", 14.), "Copy the webhook URL")
            .hint(says)
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(self.url.to_string()));
                copied.update(cx, |copied: &mut Option<Task<()>>, cx| {
                    let passed = cx.background_executor().timer(COPIED);
                    *copied = Some(cx.spawn(async move |copied, cx| {
                        passed.await;
                        let _ = copied.update(cx, |copied, cx| {
                            *copied = None;
                            cx.notify();
                        });
                    }));
                    cx.notify();
                });
            })
    }
}

fn webhook(step: &Step, cx: &mut App) -> Vec<AnyElement> {
    let look = cx.look();
    let webhook = step.value("webhook").clone();
    let workflow = step.editor.read(cx).id().clone();
    let url = pickers::webhook_url(&workflow, &step.id, &text(&webhook["secret"]), cx);
    let address = match url {
        Some(url) => {
            let renews = step.clone();
            let copy = CopyUrl {
                id: step.field_id("webhook/copy").into(),
                url: url.clone(),
            };
            let renew = Button::icon(
                step.field_id("webhook/renew"),
                icon("refresh-cw", 14.),
                "Make a new URL",
            )
            .hint("New URL")
            .on_click(move |_, _, cx| {
                renews.set_part("webhook", "secret", webhook_secret().into(), cx);
            });
            let shown = div()
                .id(step.field_id("webhook/whole"))
                .hint(url.clone())
                .flex_1()
                .px(px(8.))
                .py(px(6.))
                .border_1()
                .border_color(look.border)
                .rounded(look.radius_md)
                .bg(look.surface_2)
                .font(look.code.font(FontWeight(400.)))
                .sized(look.text_xs, &look)
                .one_line()
                .child(selectable(step.field_id("webhook/url"), url));
            let line = div()
                .flex()
                .items_center()
                .gap(px(4.))
                .min_w(px(0.))
                .child(shown)
                .child(copy)
                .child(renew);
            let words = "A POST starts a run with its body as {{trigger.json}}.";
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(line)
                .child(note("webhook-note", words, &look))
                .into_any_element()
        }
        None => says("webhook-note", "Webhooks need the relay to be updated.", cx),
    };
    let signing = line(
        step.field_id("webhook/signing"),
        "Signing secret",
        text(&webhook["signing"]),
    )
    .placeholder("None")
    .secret()
    .on_type(step.part("webhook", "signing"));
    vec![
        named("URL", address, cx).into_any_element(),
        named("Signing secret", signing, cx).into_any_element(),
    ]
}

fn computer(step: &Step, cx: &App) -> Vec<AnyElement> {
    let goes = form::choices([("online", "Online"), ("offline", "Offline")]);
    let computers = pickers::computers_or("Any computer", cx);
    vec![
        row([
            step.part_pick("Computer", "computer", "environmentId", computers, cx),
            step.part_pick("Goes", "computer", "event", goes, cx),
        ])
        .into_any_element(),
    ]
}

fn usage(step: &Step, cx: &App) -> Vec<AnyElement> {
    let mut accounts = vec![Choice::new("", "Any account")];
    for computer in pickers::computers(cx) {
        for agent in providers() {
            let provider = Provider::of(&agent.id).unwrap_or(Provider::Claude);
            let own = pickers::accounts(provider, &computer.id, cx).into_iter();
            let place = format!("{} · {}", agent.name, computer.name);
            accounts.extend(own.map(|account| account.detail(place.clone())));
        }
    }
    vec![step.part_pick("Account", "usage", "connectionId", accounts, cx)]
}

fn watch(step: &Step, cx: &mut App) -> Vec<AnyElement> {
    let watch = step.value("watch").clone();
    let id = step.field_id("watch");
    let moves = step.clone();
    let mut fields = place_fields(
        id.clone(),
        place_of(watch.get("location")),
        move |place, cx| {
            moves.change(
                |config| {
                    let Some(watch) = config.get_mut("watch").and_then(Value::as_object_mut) else {
                        return;
                    };
                    match place {
                        Some(place) => {
                            let place = serde_json::to_value(&place).unwrap_or_default();
                            watch.insert("location".into(), place);
                        }
                        None => _ = watch.remove("location"),
                    }
                },
                cx,
            );
        },
        cx,
    );
    let sets = step.clone();
    fields.extend(command_fields(
        &id,
        &watch,
        move |field, value, cx| sets.set_part("watch", field, value, cx),
        cx,
    ));
    let counts = step.clone();
    let every = line(
        format!("{id}/every"),
        "Every",
        number(watch["every"].as_f64().unwrap_or(1.)),
    )
    .counts(1.)
    .on_type(move |typed, _, cx| {
        let every = typed_number(typed).unwrap_or(1.).floor().max(1.) as u64;
        counts.set_part("watch", "every", every.into(), cx);
    });
    let units = form::choices([("minutes", "Minutes"), ("hours", "Hours")]);
    fields.push(
        row([
            named("Every", every, cx).into_any_element(),
            step.part_pick("Unit", "watch", "unit", units, cx),
        ])
        .into_any_element(),
    );
    let part = |label: &'static str, field: &'static str, placeholder: &'static str| {
        let step = step.clone();
        let control = line(format!("{id}/{field}"), label, text(&watch[field]))
            .placeholder(placeholder)
            .code()
            .on_type(move |typed, _, cx| {
                step.set_part("watch", field, typed.trim().to_owned().into(), cx);
            });
        named(label, control, cx).into_any_element()
    };
    let items = row([
        part("Item id", "id", "id"),
        part("Changes with", "version", "The whole item"),
    ]);
    fields.push(items.into_any_element());
    fields.push(step.part_flag(
        "Start runs for items already listed",
        "watch",
        "initial",
        cx,
    ));
    fields.extend(looked(step, cx));
    fields
}

/// What the trigger's last look on this computer found.
fn looked(step: &Step, cx: &App) -> Option<AnyElement> {
    let look = cx.look();
    let workflow = step.editor.read(cx).id();
    let last = cx.model().flows.read(cx).look(workflow, &step.id)?;
    let (words, failed) = match (&last.error, last.looking) {
        (_, true) => (
            last.waiting.clone().unwrap_or_else(|| "Looking…".into()),
            false,
        ),
        (Some(error), false) => (error.clone(), true),
        (None, false) => {
            let at = last.checked_at.as_deref().and_then(format::parse);
            let at = at.map(|at| format::time(at, format::Look::Time2));
            let at = at.unwrap_or_default();
            let count = last.items.unwrap_or_default();
            let items = if count == 1 { "item" } else { "items" };
            (format!("Looked at {at} · {count} {items}"), false)
        }
    };
    let words = note("looked", words, &look);
    Some(match failed {
        true => words.text_color(look.danger).into_any_element(),
        false => words.into_any_element(),
    })
}

/// What a run by hand is asked for.
fn inputs(step: &Step) -> AnyElement {
    let inputs = list(step.value("inputs"));
    let count = inputs.len();
    let rows = inputs.iter().enumerate().map(|(at, input)| {
        let id = step.field_id(&format!("inputs/{at}"));
        let (names, defaults, removes) = (step.clone(), step.clone(), step.clone());
        let name = line(format!("{id}/name"), "Name", text(&input["name"]))
            .placeholder("name")
            .code()
            .on_type(move |typed, _, cx| {
                names.change_input(at, "name", typed.trim().to_owned().into(), cx);
            });
        let default = line(format!("{id}/default"), "Default", text(&input["default"]))
            .placeholder("Default")
            .on_type(move |typed, _, cx| {
                defaults.change_input(at, "default", typed.to_string().into(), cx);
            });
        let gone = remove(format!("{id}/remove"), &text(&input["name"]), move |cx| {
            removes.change_list("inputs", |all| _ = all.remove(at), cx);
        });
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().min_w(px(0.)).child(name))
            .child(div().flex_1().min_w(px(0.)).child(default))
            .child(div().flex_none().child(gone))
            .into_any_element()
    });
    let rows: Vec<AnyElement> = rows.collect();
    let adds = step.clone();
    let add = form::add(step.field_id("inputs/add"), "Add input", move |_, cx| {
        let input = json!({
            "name": format!("input{}", count + 1), "label": "", "default": "", "multiline": false,
        });
        adds.change_list("inputs", |all| all.push(input), cx);
    });
    group("Inputs").children(rows).child(add).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_in_a_list_once_or_not_at_all() {
        let all = json!(["completed", "failed"]);
        assert_eq!(with(&all, "failed", true), json!(["completed", "failed"]));
        assert_eq!(with(&all, "completed", false), json!(["failed"]));
        assert_eq!(with(&Value::Null, "stopped", true), json!(["stopped"]));
    }
}
