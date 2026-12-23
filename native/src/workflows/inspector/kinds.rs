//! The settings of each kind of step but a trigger (WorkflowInspector.svelte), and what a step does when
//! it fails.
use super::{
    fields::{command_fields, entry, place_fields, remove},
    step::{Step, place_of},
};
use crate::{
    look::HasLook,
    ui::{Hinted, checkbox},
    workflows::form::{self, area, choices, group, line, named, number, pick, row, typed_number},
};
use agent_studio_core::workflows::model::{Node, OnError};
use gpui_kit::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window,
    div, px,
};
use serde_json::{Value, json};

/// The tests of a Condition step.
const TESTS: [(&str, &str); 10] = [
    ("contains", "Contains"),
    ("notContains", "Does not contain"),
    ("equals", "Equals"),
    ("notEquals", "Does not equal"),
    ("matches", "Matches pattern"),
    ("greater", "Is greater than"),
    ("less", "Is less than"),
    ("empty", "Is empty"),
    ("notEmpty", "Is not empty"),
    ("true", "Is true"),
];

/// The settings of a step of its kind.
pub fn fields(step: &Step, cx: &mut App) -> Vec<AnyElement> {
    match &*step.kind {
        "agent" => agent(step, cx),
        "screen" => screen(step, cx),
        "message" => message(step, cx),
        "read" => read(step, cx),
        "condition" => condition(step, cx),
        "loop" => vec![
            step.writes(
                "Items",
                "items",
                3,
                "{{list.json.items}}, or one item per line",
                cx,
            ),
            step.toggle("Run all items at once", "parallel", cx),
        ],
        "wait" => wait(step, cx),
        "ask" => ask(step, cx),
        "confirm" => vec![
            step.writes("Heading", "header", 1, "", cx),
            step.writes("What to confirm", "question", 3, "", cx),
            row([
                step.writes("Approve button", "approve", 1, "", cx),
                step.writes("Reject button", "reject", 1, "", cx),
            ])
            .into_any_element(),
        ],
        "notify" => vec![
            step.writes("Title", "title", 1, "", cx),
            step.writes("Text", "text", 3, "", cx),
        ],
        "set" => vec![values(step, cx)],
        "command" => command(step, cx),
        "screenAction" => {
            let mut fields = step.screen(cx);
            fields.push(step.writes("Action", "action", 1, "action_name", cx));
            fields.push(step.pairs("Parameters", "params", "Name", cx));
            fields
        }
        "screenData" => screen_data(step, cx),
        "workflow" => workflow(step, cx),
        "end" => vec![
            step.writes("Output", "output", 4, "{{report.output}}", cx),
            step.picks(
                "Ends as",
                "status",
                choices([("completed", "Completed"), ("failed", "Failed")]),
                cx,
            ),
        ],
        _ => Vec::new(),
    }
}

fn agent(step: &Step, cx: &mut App) -> Vec<AnyElement> {
    let mut fields = step.agent(cx);
    fields.push(step.writes("Prompt", "prompt", 6, "What the agent should do", cx));
    fields.push(step.writes("Chat title", "title", 1, "", cx));
    fields.push(step.writes("One chat per", "chatKey", 1, "{{trigger.id}}", cx));
    if step.text("chatKey").trim().is_empty() {
        let again = choices([
            ("continue", "Continue its chat"),
            ("new", "Start a new chat"),
        ]);
        fields.push(step.picks("When it runs again", "chat", again, cx));
    }
    fields.push(step.toggle("Reply with JSON", "json", cx));
    if step.is_on("json") {
        let schema = step
            .template("schema", "JSON Schema", step.text("schema"))
            .rows(4)
            .placeholder("{\"type\": \"object\", …}")
            .code()
            .on_type(step.sets("schema"));
        fields.push(named("JSON Schema", schema, cx).into_any_element());
    }
    fields.push(step.writes("Chat instructions", "instructions", 3, "", cx));
    fields
}

fn screen(step: &Step, cx: &mut App) -> Vec<AnyElement> {
    let mut fields = step.agent(cx);
    fields.push(step.writes("Screen title", "screenTitle", 1, "", cx));
    fields.push(step.writes("What it shows and does", "spec", 6, "", cx));
    let id = "A screen id, or empty for a new one";
    fields.push(step.writes("Screen to update", "screenId", 1, id, cx));
    fields
}

fn message(step: &Step, cx: &App) -> Vec<AnyElement> {
    let mut fields = step.target(cx);
    fields.push(step.writes("Message", "text", 5, "", cx));
    let modes = choices([
        ("next", "Its next message"),
        ("steer", "A steer of its reply"),
    ]);
    fields.push(step.picks("Send as", "mode", modes, cx));
    fields.push(step.toggle("Wait for its reply", "wait", cx));
    fields
}

fn read(step: &Step, cx: &App) -> Vec<AnyElement> {
    let mut fields = step.target(cx);
    let what = choices([
        ("reply", "Latest reply"),
        ("messages", "Last messages"),
        ("chat", "Whole chat"),
    ]);
    fields.push(step.picks("Read", "what", what, cx));
    if step.text("what") == "messages" {
        fields.push(count(step, "Messages", "count", 1., cx));
    }
    fields
}

/// A number of at least `least`.
fn count(
    step: &Step,
    label: &'static str,
    field: &'static str,
    least: f64,
    cx: &App,
) -> AnyElement {
    let control = counted(step, label, field, least);
    named(label, control, cx).into_any_element()
}

fn counted(step: &Step, label: &'static str, field: &'static str, least: f64) -> form::Line {
    let sets = step.clone();
    let value = step.value(field).as_f64().unwrap_or(least);
    line(step.field_id(field), label, number(value))
        .counts(least)
        .on_type(move |typed, _, cx| {
            let typed = typed_number(typed).unwrap_or(least).max(least);
            sets.set(field, whole(typed), cx);
        })
}

/// A number as the store writes one, without a fraction it does not have.
fn whole(value: f64) -> Value {
    if value.fract() == 0. && value.abs() < 9e15 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn condition(step: &Step, cx: &App) -> Vec<AnyElement> {
    let mut fields = vec![
        step.writes("Value", "left", 2, "{{review.output}}", cx),
        step.picks("Test", "op", choices(TESTS), cx),
    ];
    if !matches!(&*step.text("op"), "empty" | "notEmpty" | "true") {
        fields.push(step.writes("Compared with", "right", 2, "", cx));
    }
    fields.push(step.toggle("Ignore case", "ignoreCase", cx));
    fields
}

fn wait(step: &Step, cx: &App) -> Vec<AnyElement> {
    let modes = choices([("for", "For a time"), ("until", "Until a time")]);
    let mut fields = vec![step.picks("Wait", "mode", modes, cx)];
    if step.text("mode") == "until" {
        fields.push(step.writes("Until", "until", 1, "14:30, or a date and time", cx));
        return fields;
    }
    let units = choices([
        ("seconds", "Seconds"),
        ("minutes", "Minutes"),
        ("hours", "Hours"),
        ("days", "Days"),
    ]);
    let unit = pick(
        step.field_id("unit"),
        "Unit",
        units,
        step.text("unit"),
        step.sets("unit"),
    );
    let amount = counted(step, "Amount", "amount", 0.);
    fields.push(row([amount.into_any_element(), unit.into_any_element()]).into_any_element());
    fields
}

fn ask(step: &Step, cx: &App) -> Vec<AnyElement> {
    let choices = step
        .value("choices")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let choices: Vec<&str> = choices.iter().filter_map(Value::as_str).collect();
    let sets = step.clone();
    let list = area(step.field_id("choices"), "Choices", choices.join("\n"))
        .rows(3)
        .placeholder("One per line")
        .on_type(move |typed, _, cx| {
            let choices: Vec<&str> = typed.split('\n').collect();
            sets.set("choices", json!(choices), cx);
        });
    vec![
        step.writes("Heading", "header", 1, "", cx),
        step.writes("Question", "question", 3, "", cx),
        named("Choices", list, cx).into_any_element(),
        step.toggle("Allow several", "multiple", cx),
    ]
}

/// The values a Set step hands on, each under its name.
fn values(step: &Step, cx: &App) -> AnyElement {
    let look = cx.look();
    let all = step.value("values").as_array().cloned().unwrap_or_default();
    let count = all.len();
    let change = |step: &Step, at: usize, field: &'static str, value: Value, cx: &mut App| {
        let mut all = step.value("values").as_array().cloned().unwrap_or_default();
        if let Some(entry) = all.get_mut(at) {
            entry[field] = value;
        }
        step.set("values", all, cx);
    };
    let entries = all.iter().enumerate().map(|(at, value)| {
        let name = value["name"].as_str().unwrap_or_default().to_owned();
        let is_json = value["json"].as_bool().unwrap_or_default();
        let id = step.field_id(&format!("values/{at}"));
        let (names, parses, removes, writes) =
            (step.clone(), step.clone(), step.clone(), step.clone());
        let named = line(format!("{id}/name"), "Name", name.clone())
            .placeholder("name")
            .code()
            .on_type(move |typed, _, cx| {
                change(&names, at, "name", typed.trim().to_owned().into(), cx);
            });
        let parse = checkbox(SharedString::from(format!("{id}/json")), "JSON", is_json)
            .text(look.text_xs)
            .apart(px(6.))
            .colored(look.text_secondary)
            .on_change(move |on: bool, _: &mut Window, cx: &mut App| {
                change(&parses, at, "json", on.into(), cx)
            });
        let parse = div()
            .id(SharedString::from(format!("{id}/parses")))
            .hint("Parse as JSON")
            .child(parse);
        let gone = remove(format!("{id}/remove"), &name, move |cx| {
            let mut all = removes
                .value("values")
                .as_array()
                .cloned()
                .unwrap_or_default();
            all.remove(at);
            removes.set("values", all, cx);
        });
        let placeholder = match is_json {
            true => "{\"key\": \"{{previous.output}}\"}",
            false => "{{previous.output}}",
        };
        let written = value["value"].as_str().unwrap_or_default().to_owned();
        let text = step
            .template(
                &format!("values/{at}/value"),
                &format!("Value of {name}"),
                written,
            )
            .rows(2)
            .placeholder(placeholder)
            .on_type(move |typed, _, cx| {
                change(&writes, at, "value", typed.to_string().into(), cx);
            });
        let text = if is_json { text.code() } else { text };
        let head = vec![named.into_any_element(), parse.into_any_element(), gone];
        entry(head, text, cx)
    });
    let entries: Vec<AnyElement> = entries.collect();
    let adds = step.clone();
    let add = form::add(step.field_id("values/add"), "Add value", move |_, cx| {
        let mut all = adds.value("values").as_array().cloned().unwrap_or_default();
        all.push(json!({ "name": format!("value{}", count + 1), "value": "", "json": false }));
        adds.set("values", all, cx);
    });
    group("Values")
        .children(entries)
        .child(add)
        .into_any_element()
}

fn command(step: &Step, cx: &App) -> Vec<AnyElement> {
    let moves = step.clone();
    let mut fields = place_fields(
        step.field_id("place"),
        place_of(step.config.get("location")),
        move |place, cx| {
            moves.change(
                |config| match place {
                    Some(place) => {
                        let place = serde_json::to_value(&place).unwrap_or_default();
                        config.insert("location".into(), place);
                    }
                    None => _ = config.remove("location"),
                },
                cx,
            );
        },
        cx,
    );
    let sets = step.clone();
    let own = Value::Object((*step.config).clone());
    fields.extend(command_fields(
        &step.field_id("command"),
        &own,
        move |field, value, cx| sets.set(field, value, cx),
        cx,
    ));
    fields.push(step.pairs("Values as PARAM_<NAME>", "params", "name", cx));
    fields
}

fn screen_data(step: &Step, cx: &App) -> Vec<AnyElement> {
    let mut fields = step.screen(cx);
    let does = choices([("load", "Load a value"), ("save", "Save a value")]);
    fields.push(step.picks("Do", "op", does, cx));
    fields.push(step.writes("Key", "key", 1, "", cx));
    if step.text("op") == "save" {
        fields.push(step.writes("Value", "value", 3, "", cx));
        fields.push(step.toggle("Parse as JSON", "json", cx));
    }
    fields
}

fn workflow(step: &Step, cx: &mut App) -> Vec<AnyElement> {
    let kinds = choices([
        ("static", "A saved workflow"),
        ("dynamic", "A dynamic workflow"),
    ]);
    let mut fields = vec![step.picks("Runs", "kind", kinds, cx)];
    if step.text("kind") == "dynamic" {
        fields.push(step.writes("Goal", "goal", 5, "What it should achieve", cx));
        fields.push(step.writes("Title", "title", 1, "From its goal", cx));
        let agent = step.agent(cx);
        fields.push(group("Orchestrator").children(agent).into_any_element());
    } else {
        let workflows = crate::workflows::pickers::workflows(cx);
        fields.push(step.picks("Workflow", "workflowId", workflows, cx));
        fields.push(step.pairs("Inputs", "inputs", "Input", cx));
    }
    fields.push(step.toggle("Wait for it to end", "wait", cx));
    fields
}

/// What a step does when it fails: whether its workflow goes on, and how often it is tried again.
pub fn failure(step: &Step, node: &Node, cx: &App) -> AnyElement {
    let look = cx.look();
    let change = |step: &Step, change: fn(&mut Node, f64), value: f64, cx: &mut App| {
        step.editor.update(cx, |editor, cx| {
            editor.change_step(&step.id, |node| change(node, value), cx);
        });
    };
    let goes_on = step.clone();
    let does = pick(
        step.field_id("onError"),
        "If it fails",
        choices([("stop", "Stop the workflow"), ("continue", "Continue")]),
        node.on_error.word(),
        move |value, _, cx| {
            let goes_on_after = if value == "continue" { 1. } else { 0. };
            let set = |node: &mut Node, after: f64| {
                node.on_error = if after > 0. {
                    OnError::Continue
                } else {
                    OnError::Stop
                };
            };
            change(&goes_on, set, goes_on_after, cx);
        },
    );
    let (tries, waits) = (step.clone(), step.clone());
    let retries = line(
        step.field_id("retries"),
        "Retries",
        number(node.retries as f64),
    )
    .counts(0.)
    .on_type(move |typed, _, cx| {
        let set = |node: &mut Node, times: f64| node.retries = times as _;
        change(
            &tries,
            set,
            typed_number(typed).unwrap_or(0.).floor().max(0.),
            cx,
        );
    });
    let delay = line(
        step.field_id("retryDelay"),
        "Wait (s)",
        number(node.retry_delay),
    )
    .counts(0.)
    .on_type(move |typed, _, cx| {
        let set = |node: &mut Node, seconds: f64| node.retry_delay = seconds;
        change(&waits, set, typed_number(typed).unwrap_or(0.).max(0.), cx);
    });
    let share = |label: &'static str, control: form::Line| {
        div()
            .flex_1()
            .min_w(px(0.))
            .child(named(label, control, cx))
    };
    // The choice takes the row's free room, and a row of its own once its name would be cut.
    let line = div()
        .flex()
        .flex_wrap()
        .items_end()
        .gap(px(8.))
        .child(
            div()
                .flex_grow(1e6)
                .flex_shrink(1.)
                .flex_basis(look.text_px(130.))
                .min_w(px(0.))
                .child(does),
        )
        .child(
            div()
                .flex()
                .flex_grow(1.)
                .flex_shrink(1.)
                .flex_basis(look.text_px(160.))
                .min_w(px(0.))
                .gap(px(8.))
                .child(share("Retries", retries))
                .child(share("Wait (s)", delay)),
        );
    group("If it fails").child(line).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_written_without_a_fraction_it_has_not() {
        assert_eq!(whole(5.), json!(5));
        assert_eq!(whole(2.5), json!(2.5));
    }
}
