//! What starts a workflow: one of eight kinds, and what each of them asks for or looks at.
use super::{
    kinds::{change_list, drop_at, limit_line, shell_and_limit, whole},
    parts::{line, line_left, named, num, plain, rows, script, sect, seg, text_of},
    step::{Step, free_name, or_none, place_of, text},
    times,
};
use crate::{
    format,
    kit::{Choice, El, el, field, ib_of, icon, opt, pick, sure, switch},
    model::{HasModel, Provider},
    workflows::{
        form::follows::Hears,
        graph::values::{key_for, spoken},
        pickers,
        steps::{TRIGGERS, overlap_label, trigger_icon, trigger_name},
    },
};
use agent_studio_core::{
    sends::places::Place,
    workflows::model::{Node, Overlap, TriggerKind, trigger_of, webhook_secret},
};
use gpui_kit::{App, ClipboardItem, SharedString, Window};
use serde_json::{Value, json};
use std::rc::Rc;

fn list(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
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
    /// Changes one setting of the kind of start this is.
    fn set_part(&self, part: &'static str, field: &'static str, value: Value, cx: &mut App) {
        self.write(
            &format!("{part}/{field}"),
            |config| {
                let part = config.entry(part).or_insert_with(|| json!({}));
                if part.is_object() {
                    part[field] = value;
                }
            },
            cx,
        );
    }

    fn part_pick(
        &self,
        label: &'static str,
        part: &'static str,
        name: &'static str,
        list: Vec<Choice<SharedString>>,
    ) -> El {
        let step = self.clone();
        let sets = move |value: SharedString, _: &mut Window, cx: &mut App| {
            step.set_part(part, name, value.to_string().into(), cx);
        };
        let picks = pick(label, text(&self.value(part)[name]), list, sets);
        opt(label, None, vec![picks.unknown("Gone").draw().into()])
            .key(self.field_id(&format!("{part}/{name}")))
    }

    fn part_switch(&self, label: &'static str, part: &'static str, name: &'static str) -> El {
        let step = self.clone();
        let on = self.value(part)[name].as_bool().unwrap_or_default();
        switch(label, None, on, true, move |on, _, cx| {
            step.set_part(part, name, on.into(), cx)
        })
        .key(self.field_id(&format!("{part}/{name}")))
    }

    /// Which of `items` a list of one of its parts holds: any of them.
    fn part_list(
        &self,
        label: &'static str,
        part: &'static str,
        name: &'static str,
        items: &[(&'static str, &'static str)],
    ) -> El {
        let all = self.value(part)[name].clone();
        let buttons = items.iter().map(|(item, says)| {
            let on = list(&all).iter().any(|known| known == item);
            let (step, all, item) = (self.clone(), all.clone(), *item);
            el("button")
                .key(item)
                .pressed(on)
                .child(*says)
                .press(move |_, _, cx| {
                    step.set_part(part, name, with(&all, item, !on), cx);
                })
        });
        let buttons: Vec<El> = buttons.collect();
        el("div.w-hands")
            .key(label)
            .role("group")
            .says(label)
            .children(buttons)
    }

    fn part_line(
        &self,
        label: &'static str,
        part: &'static str,
        name: &'static str,
        place: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let step = self.clone();
        let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
            step.set_part(part, name, typed.trim().to_owned().into(), cx);
        };
        let id = self.field_id(&format!("{part}/{name}"));
        line(
            id,
            label,
            &text(&self.value(part)[name]),
            place,
            typed,
            window,
            cx,
        )
    }

    /// Makes it a start of another kind. A name that still says the kind follows the new one.
    fn choose_trigger(&self, kind: TriggerKind, cx: &mut App) {
        let at = times::now(cx);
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
                    config.insert("schedules".into(), json!([times::new_schedule(&at)]));
                }
            },
            cx,
        );
        self.editor.update(cx, |editor, cx| {
            let names = |node: &mut Node| {
                let title = node.title.as_str();
                let generic = matches!(title, "" | "Trigger" | "Manual trigger" | "Schedule")
                    || TRIGGERS.iter().any(|kind| trigger_name(*kind) == title);
                if generic {
                    node.title = "Start".into();
                }
            };
            editor.change_step(&self.id, names, cx);
        });
    }
}

/// The settings of a start.
pub fn draw(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let kind = trigger_of(&step.node);
    let kinds = TRIGGERS.map(|own| {
        let step = step.clone();
        el("button")
            .key(own.word())
            .role("radio")
            .ticked(own == kind)
            .child(icon(trigger_icon(own), 17.))
            .child(el("span").child(trigger_name(own)))
            .press(move |_, _, cx| step.choose_trigger(own, cx))
    });
    let kinds = el("div.w-starts")
        .key("starts")
        .role("radiogroup")
        .says("What starts it")
        .children(kinds);
    let own = match kind {
        TriggerKind::Manual => vec![asks(step, window, cx)],
        TriggerKind::Schedule => times::schedules(step, window, cx),
        TriggerKind::Chat => vec![chat(step, window, cx)],
        TriggerKind::Workflow => vec![workflow(step, cx)],
        TriggerKind::Webhook => webhook(step, window, cx),
        TriggerKind::Computer => vec![computer(step, cx)],
        TriggerKind::Usage => vec![usage(step, cx)],
        TriggerKind::Watch => watch(step, window, cx),
    };
    vec![kinds].into_iter().chain(own).collect()
}

/// What of a start stands under More.
pub fn more(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let kind = trigger_of(&step.node);
    if kind == TriggerKind::Manual {
        return keys(step, window, cx);
    }
    let mut all = match kind {
        TriggerKind::Schedule => times::weeks(step, window, cx),
        TriggerKind::Chat => {
            vec![step.part_switch("Chats workflows start too", "chat", "workflowChats")]
        }
        TriggerKind::Watch => watched(step, window, cx),
        _ => Vec::new(),
    };
    all.extend(times::hours(step, window, cx));
    let overlaps = [Overlap::Parallel, Overlap::Queue, Overlap::Skip];
    let overlaps = overlaps.map(|own| (own.word(), overlap_label(own)));
    let still = step.seg("If its last run still goes on", "overlap", overlaps);
    all.push(
        el("div")
            .key("overlap")
            .child(el("small").child("If its last run still goes on"))
            .child(still),
    );
    all
}

// ---------- by hand ----------
/// What a run by hand is asked for: a question each, with what it is filled in at first.
fn asks(step: &Step, window: &mut Window, cx: &mut App) -> El {
    let inputs = list(step.value("inputs"));
    let taken: Vec<String> = inputs
        .iter()
        .map(|own| text(&own["name"]).to_string())
        .collect();
    let drawn = inputs.iter().enumerate().map(|(at, input)| {
        let id = step.field_id(&format!("inputs/{at}"));
        let (key, label) = (text(&input["name"]), text(&input["label"]));
        let puts = |name: &'static str| {
            let own = step.clone();
            move |typed: &SharedString, _: &mut Window, cx: &mut App| {
                put_input(&own, at, name, typed.to_string().into(), cx);
            }
        };
        let shown = if label.is_empty() {
            spoken(&key)
        } else {
            label.to_string()
        };
        // A question that was just made is called in texts by what it asks.
        let (own, was, others) = (step.clone(), key.clone(), taken.clone());
        let left = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
            if was.starts_with("question") && !typed.trim().is_empty() {
                let others = others.iter().filter(|own| **own != was).cloned().collect();
                call_input(&own, at, &was, &key_for(typed, &others), cx);
            }
        };
        let hears = Hears {
            typed: Some(Rc::new(puts("label"))),
            left: Some(Rc::new(left)),
            ..Hears::default()
        };
        let label = if key.starts_with("question") && label.is_empty() {
            String::new()
        } else {
            shown
        };
        let name = format!("{id}/label");
        let asks = text_of(name.clone(), &label, "What it asks", hears, window, cx);
        let asks = field(&asks, "Question").key(SharedString::from(name));
        let long = input["multiline"].as_bool().unwrap_or_default();
        let kinds = vec![Choice::new(false, "Text"), Choice::new(true, "Long text")];
        let own = step.clone();
        let kind = pick("Kind", long, kinds, move |long, _, cx| {
            put_input(&own, at, "multiline", long.into(), cx);
        });
        let first = line(
            format!("{id}/first"),
            "Filled in at first",
            &text(&input["default"]),
            "Filled in at first",
            puts("default"),
            window,
            cx,
        );
        let whole = el("div.w-ask")
            .child(asks)
            .child(kind.draw().key("kind"))
            .child(first.class("w-first"));
        (el("div").child(whole), drop_at(step, "inputs", at))
    });
    let drawn: Vec<_> = drawn.collect();
    let own = step.clone();
    let list = rows("asks", drawn, "Question", move |_, cx| {
        let input = json!({
            "name": free_name("question", &taken), "label": "", "default": "", "multiline": false,
        });
        change_list(&own, "inputs", |all| all.push(input), cx);
    });
    sect("Asks for").child(list)
}

fn put_input(step: &Step, at: usize, name: &'static str, value: Value, cx: &mut App) {
    step.write(
        &format!("inputs/{at}/{name}"),
        |config| {
            let inputs = config.get_mut("inputs").and_then(Value::as_array_mut);
            if let Some(input) = inputs.and_then(|all| all.get_mut(at)) {
                input[name] = value;
            }
        },
        cx,
    );
}

/// Calls what a question is answered with otherwise, wherever a text names it too.
fn call_input(step: &Step, at: usize, was: &str, now: &str, cx: &mut App) {
    let fits = |own: &str| {
        own.starts_with(|own: char| own.is_ascii_alphabetic())
            && own
                .chars()
                .all(|own| own.is_ascii_alphanumeric() || own == '_')
            && own.len() <= 64
    };
    if was == now {
        return;
    }
    if !fits(now) {
        return crate::kit::tell("Letters, digits and _ alone.", cx);
    }
    let taken = list(step.value("inputs"));
    if taken
        .iter()
        .enumerate()
        .any(|(other, own)| other != at && text(&own["name"]) == now)
    {
        return crate::kit::tell("Another question has this key.", cx);
    }
    put_input(step, at, "name", now.into(), cx);
    step.editor
        .update(cx, |editor, cx| editor.call_input(was, now, cx));
}

/// How texts name what was asked for.
fn keys(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let inputs = list(step.value("inputs"));
    let drawn = inputs.iter().enumerate().map(|(at, input)| {
        let (key, label) = (text(&input["name"]), text(&input["label"]));
        let shown = if label.is_empty() {
            spoken(&key)
        } else {
            label.to_string()
        };
        let (own, was) = (step.clone(), key.clone());
        let left = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
            call_input(&own, at, &was, typed.trim(), cx);
        };
        let id = step.field_id(&format!("inputs/{at}/key/{key}"));
        let label = format!("Key of “{shown}”");
        let field = line_left(id, label.clone(), &key, "", left, window, cx);
        opt(
            label,
            None,
            vec![field.class("mono").class("w-short").into()],
        )
        .key(("key", at))
    });
    drawn.collect()
}

// ---------- by itself ----------
fn agents() -> Vec<Choice<SharedString>> {
    let mut all = vec![Choice::new(SharedString::default(), "Any agent")];
    all.extend(Provider::ALL.map(|own| Choice::new(SharedString::from(own.id()), own.name())));
    all
}

const EVENTS: [(&str, &str); 4] = [
    ("completed", "Has finished"),
    ("question", "Asks"),
    ("failed", "Has failed"),
    ("stopped", "Was stopped"),
];
const ENDINGS: [(&str, &str); 3] = [
    ("completed", "Has finished"),
    ("failed", "Has failed"),
    ("stopped", "Was stopped"),
];

fn chat(step: &Step, window: &mut Window, cx: &mut App) -> El {
    let own = step.value("chat").clone();
    let environment = text(&own["environmentId"]);
    let on = match environment.is_empty() {
        true => pickers::here(cx),
        false => environment,
    };
    // A folder chosen lately there, or any path that is written.
    let path = text(&own["path"]);
    let at = (!path.is_empty())
        .then(|| pickers::place_on(&on, cx))
        .flatten()
        .map(|place| Place {
            path: path.to_string(),
            ..place
        });
    let sets = step.clone();
    let moves: super::step::Moves = Rc::new(move |place, cx| {
        let path = place.map(|place| place.path).unwrap_or_default();
        sets.set_part("chat", "path", path.into(), cx);
    });
    let folder = super::step::folder_of("Any folder", at, on, moves, cx);
    let title = step.part_line("Its name contains", "chat", "title", "", window, cx);
    plain("chat")
        .child(step.part_list("What happens", "chat", "events", &EVENTS))
        .child(opt("In", None, vec![folder.into()]).key("folder"))
        .child(step.part_pick("With", "chat", "provider", agents()))
        .child(step.part_pick(
            "On",
            "chat",
            "environmentId",
            or_none("Any computer", pickers::computers(cx)),
        ))
        .child(named("Its name contains", title))
}

fn workflow(step: &Step, cx: &App) -> El {
    let own = step.editor.read(cx).id().clone();
    let others = pickers::workflows(cx)
        .into_iter()
        .filter(|other| other.id != own);
    let others = or_none("Any other", others.collect());
    plain("workflow")
        .child(step.part_pick("Workflow", "workflow", "workflowId", others))
        .child(step.part_list("What happens", "workflow", "statuses", &ENDINGS))
}

fn webhook(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let secret = text(&step.value("webhook")["secret"]);
    let workflow = step.editor.read(cx).id().clone();
    let address = match pickers::webhook_url(&workflow, &step.id, &secret, cx) {
        Some(url) => {
            let (copied, own) = (url.clone(), step.clone());
            let copy = ib_of("copy", 14., "Copy").press(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                crate::kit::tell("Copied.", cx);
            });
            let renew = ib_of("refresh-cw", 14., "A new one").press(move |_, window, cx| {
                let own = own.clone();
                sure("Make a new address?", "Make it")
                    .text("Whoever calls the old one is refused.")
                    .ask(
                        move |_, cx| {
                            own.set_part("webhook", "secret", webhook_secret().into(), cx);
                        },
                        window,
                        cx,
                    );
            });
            el("div.w-copy")
                .key("address")
                .child(el("code").title(url.clone()).child(url))
                .child(copy)
                .child(renew)
        }
        None => el("p.none").child("Web calls need a relay."),
    };
    // The secret with which a call is signed, as GitHub does it.
    let id = step.field_id("webhook/signing");
    let shown = step.side.read(cx).is_open(&id);
    let own = step.clone();
    let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
        own.set_part("webhook", "signing", typed.to_string().into(), cx);
    };
    let hears = Hears {
        typed: Some(Rc::new(typed)),
        ..Hears::default()
    };
    let signing = text(&step.value("webhook")["signing"]);
    let state = text_of(id.clone(), &signing, "None", hears, window, cx);
    let held = step.field_id("webhook/masked");
    let masked = window.use_keyed_state(held, cx, |_, _| None);
    if *masked.read(cx) != Some(!shown) {
        masked.update(cx, |masked, _| *masked = Some(!shown));
        state.update(cx, |state, cx| state.set_masked(!shown, window, cx));
    }
    let side = step.side.clone();
    let (glyph, name) = if shown {
        ("eye-off", "Hide")
    } else {
        ("eye", "Show")
    };
    let shows = ib_of(glyph, 14., name).key("show").press(move |_, _, cx| {
        side.update(cx, |side, cx| side.open(&id, !shown, cx));
    });
    let signing = el("div.w-copy")
        .key("signing")
        .child(el("code").child(crate::kit::typed(&state, "Secret it is signed with")))
        .child(shows);
    vec![
        sect("Address").child(address),
        sect("Secret it is signed with, as GitHub does it").child(signing),
    ]
}

fn computer(step: &Step, cx: &App) -> El {
    let own = step.clone();
    let event = text(&step.value("computer")["event"]);
    let list = [("online", "Is there again"), ("offline", "Goes away")];
    let list = list.map(|(own, name)| (SharedString::from(own), name));
    let what = seg("What happens", &event, list, move |event, _, cx| {
        own.set_part("computer", "event", event.to_string().into(), cx);
    });
    let computers = or_none("Any computer", pickers::computers(cx));
    plain("computer")
        .child(step.part_pick("Computer", "computer", "environmentId", computers))
        .child(what)
}

fn usage(step: &Step, cx: &App) -> El {
    let mut accounts = vec![Choice::new(SharedString::default(), "Any account")];
    let computers = pickers::computers(cx);
    for computer in &computers {
        for agent in Provider::ALL {
            let own = pickers::accounts(agent, &computer.id, cx).into_iter();
            let place = match computers.len() {
                1 => agent.name().to_owned(),
                _ => format!("{}, {}", agent.name(), computer.name),
            };
            accounts.extend(own.map(|own| Choice::new(own.id, own.name).note(place.clone())));
        }
    }
    plain("usage")
        .child(step.part_pick("Account", "usage", "connectionId", accounts))
        .child(el("p.none").child("Starts as a limit that was reached is back."))
}

fn watch(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let own = step.value("watch").clone();
    let id = step.field_id("watch");
    let shell = if text(&own["shell"]) == "powershell" {
        "powershell"
    } else {
        "bash"
    };
    let sets = step.clone();
    let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
        sets.set_part("watch", "script", typed.to_string().into(), cx);
    };
    let code = script(
        format!("{id}/script"),
        "Command",
        &text(&own["script"]),
        "gh pr list --json number,title",
        shell,
        2,
        typed,
        window,
        cx,
    );
    let sets = step.clone();
    let put = move |every: f64, cx: &mut App| {
        sets.set_part("watch", "every", whole(every.floor()), cx);
    };
    let every = own["every"].as_f64().unwrap_or(1.);
    let every = num(format!("{id}/every"), "Every", every, 1., put, window, cx);
    let units = [("minutes", "minutes"), ("hours", "hours")];
    let units = units
        .map(|(own, name)| Choice::new(SharedString::from(own), name))
        .to_vec();
    let sets = step.clone();
    let unit = pick(
        "Unit",
        text(&own["unit"]),
        units,
        move |unit: SharedString, _, cx| {
            sets.set_part("watch", "unit", unit.to_string().into(), cx);
        },
    );
    let moves = step.clone();
    let place = step.place(
        place_of(own.get("location")),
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
                        None => _ = watch.shift_remove("location"),
                    }
                },
                cx,
            );
        },
        cx,
    );
    let sets = step.clone();
    let how = shell_and_limit(&own, move |name, value, cx| {
        sets.set_part("watch", name, value, cx)
    });
    let line = el("div.w-say-line")
        .child("Every")
        .child(every)
        .child(unit.draw().key("unit"));
    let mut all = vec![
        sect("Command").child(code).child(line),
        sect("Where").child(place).child(how),
    ];
    all.extend(looked(step, cx));
    all
}

/// How what a command lists is told apart, and what it does at first.
fn watched(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let id = step.part_line(
        "What tells one entry from another",
        "watch",
        "id",
        "id",
        window,
        cx,
    );
    let version = step.part_line(
        "What tells that one changed",
        "watch",
        "version",
        "All of it",
        window,
        cx,
    );
    let own = step.clone();
    let seconds = step.value("watch")["timeout"].as_u64().unwrap_or_default();
    let limit = limit_line(
        step.field_id("watch/timeout"),
        seconds,
        move |to, cx| own.set_part("watch", "timeout", to.into(), cx),
        window,
        cx,
    );
    vec![
        named("What tells one entry from another", id.class("mono")),
        named("What tells that one changed", version.class("mono")),
        step.part_switch("Those listed already start runs too", "watch", "initial"),
        limit,
    ]
}

/// What its last look on this computer found.
fn looked(step: &Step, cx: &App) -> Option<El> {
    let workflow = step.editor.read(cx).id();
    let last = cx.model().flows.read(cx).look(workflow, &step.id)?;
    let time = last.checked_at.as_deref().and_then(format::parse);
    let time = time.map(agent_studio_core::workflows::js::clock);
    let whole =
        super::parts::sect_with("Last look", time.map(|time| el("small").child(time).into()));
    Some(whole.child(match (&last.error, last.looking) {
        (_, true) => {
            let waits = last.waiting.clone().unwrap_or_else(|| "Looks now.".into());
            el("p.none").child(waits)
        }
        (Some(error), false) => el("p.bad").child(error.clone()),
        (None, false) => {
            let count = last.items.unwrap_or_default() as usize;
            el("p.none").child(crate::kit::many(count, "entry", "entries"))
        }
    }))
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
