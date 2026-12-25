//! What each kind of step is set to, and what of it stands under More.
use super::{
    engine::engine,
    parts::{self, Drops, line, lines, named, num, plain, rows, script, sect, sect_with, seg},
    say::{say, value_pick},
    starts,
    step::{Config, Step, choices, free_name, place_of},
};
use crate::{
    kit::{Child, Choice, El, el, icon, opt, pick, rich, switch},
    sidebar::brand,
    workflows::{
        form::follows::Hears,
        graph::{
            TESTS, is_alone,
            values::{self, Field, FieldKind, fields_of, key_for, only_value, schema_of},
        },
        pickers,
        steps::settings,
    },
};
use agent_studio_core::{
    sends::places::Place,
    workflows::{
        js,
        templates::{condition_holds, loop_items, placeholders, render, value_text},
    },
};
use gpui_kit::{App, SharedString, Window};
use serde_json::{Value, json};
use std::{collections::HashSet, rc::Rc};

/// The settings of a step of its kind.
pub fn settings_of(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    match step.node.kind.as_str() {
        "start" => starts::draw(step, window, cx),
        "agent" => agent(step, window, cx),
        "message" => message(step, window, cx),
        "read" => read(step, window, cx),
        "ask" => ask(step, window, cx),
        "confirm" => confirm(step, window, cx),
        "notify" => notify(step, window, cx),
        "condition" => condition(step, window, cx),
        "loop" => goes_through(step, window, cx),
        "merge" => merge(step),
        "wait" => wait(step, window, cx),
        "set" => set(step, window, cx),
        "command" => command(step, window, cx),
        "screen" | "screenAction" | "screenData" => screen(step, window, cx),
        "workflow" => workflow(step, window, cx),
        "end" => end(step, window, cx),
        _ => Vec::new(),
    }
}

/// What of its settings stands under More.
pub fn more_of(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let mut one = |label: &'static str, field: &'static str, place: &'static str| {
        named(label, step.say(label, field, place, 1, window, cx))
    };
    match step.node.kind.as_str() {
        "start" => starts::more(step, window, cx),
        "agent" => {
            let mut more = vec![
                one("Name of its chat", "title", "As the step"),
                one("One chat for each", "chatKey", "{{trigger.id}}"),
            ];
            let told = step.say("Instructions", "instructions", "", 2, window, cx);
            more.push(named("Instructions for its chat", told));
            if step.is_on("json") {
                more.push(schema(step, window, cx));
            }
            more
        }
        "ask" | "confirm" => vec![one("Heading", "header", "")],
        "screen" => vec![one(
            "Its id, to change one there is",
            "screenId",
            "A new one",
        )],
        "workflow" if step.text("kind") == "dynamic" => {
            vec![one("Title", "title", "From its goal")]
        }
        "condition" | "loop" => {
            let field = by_hand_field(step);
            vec![by_hand(step, field, cx)]
        }
        _ => Vec::new(),
    }
}

/// What a step says that is a value, for one that is written out instead.
fn by_hand_field(step: &Step) -> &'static str {
    match step.node.kind.as_str() {
        "loop" => "items",
        _ => "left",
    }
}

/// Whether the text in `field` is written out rather than one value that is chosen.
fn is_by_hand(step: &Step, field: &str, cx: &App) -> bool {
    let own = step.text(field);
    let is_value = own.trim().is_empty() || only_value(&own).is_some();
    !is_value
        || step
            .side
            .read(cx)
            .is_open(&step.field_id(&format!("{field}/by-hand")))
}

fn by_hand(step: &Step, field: &'static str, cx: &App) -> El {
    let (side, id) = (
        step.side.clone(),
        step.field_id(&format!("{field}/by-hand")),
    );
    let own = step.text(field);
    let has_to = !own.trim().is_empty() && only_value(&own).is_none();
    let on = has_to || side.read(cx).is_open(&id);
    switch("Written out", None, on, !has_to, move |on, _, cx| {
        side.update(cx, |side, cx| side.open(&id, on, cx));
    })
}

// ---------- agents ----------
fn agent(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let prompt = step.say(
        "What it does",
        "prompt",
        "What should it do?",
        5,
        window,
        cx,
    );
    let fields = match step.is_on("json") {
        true => Some(answer_fields(step, window, cx)),
        false => None,
    };
    let gives = step.clone();
    let answer = seg(
        "Its answer",
        &step.is_on("json"),
        [(false, "As text"), (true, "In fields")],
        move |on, _, cx| {
            gives.change(
                |config| {
                    config.insert("json".into(), on.into());
                    let none = super::step::text(&config["schema"]).trim().is_empty();
                    if on && none {
                        let first = Field {
                            key: "done".into(),
                            name: "All done".into(),
                            kind: FieldKind::YesNo,
                        };
                        config.insert("schema".into(), schema_of(&[first]).into());
                    }
                },
                cx,
            );
        },
    );
    let mut all = vec![
        plain("prompt").child(prompt),
        sect("Who works, and where")
            .child(engine(step, cx))
            .child(step_place(step, cx)),
        sect("Its answer").child(answer).children(fields),
    ];
    // Each value of the key has a chat of its own, which it goes on in.
    if step.text("chatKey").trim().is_empty() {
        let again = [("new", "A new chat"), ("continue", "The same chat")];
        let again = step.seg("If the run comes by again", "chat", again);
        all.push(sect("If the run comes by again").child(again));
    }
    all
}

/// Where a step works, its account being one of that computer.
fn step_place(step: &Step, cx: &App) -> El {
    let own = step.clone();
    let has_agent = step.config.contains_key("connectionId");
    let at = place_of(step.config.get("location"));
    step.place(
        at,
        move |place, cx| {
            own.change(
                |config| {
                    let was = place_of(config.get("location"));
                    let on =
                        |place: &Option<Place>| place.as_ref().map(super::step::environment_of);
                    if has_agent && on(&was) != on(&place) {
                        config.insert("connectionId".into(), "".into());
                    }
                    put_place(config, place);
                },
                cx,
            );
        },
        cx,
    )
}

fn put_place(config: &mut Config, place: Option<Place>) {
    match place {
        Some(place) => {
            let place = serde_json::to_value(&place).unwrap_or_default();
            config.insert("location".into(), place);
        }
        None => _ = config.shift_remove("location"),
    }
}

/// The fields of an answer, each with its name and its kind. A schema that asks for more than those is
/// written by hand, under More.
fn answer_fields(step: &Step, window: &mut Window, cx: &mut App) -> El {
    let Some(fields) = fields_of(&step.text("schema")) else {
        let side = step.side.clone();
        return el("p.none").child("A schema of its own, under ").child(
            el("button.link").child("More").press(move |_, _, cx| {
                side.update(cx, |side, cx| side.open("w-more", true, cx));
            }),
        );
    };
    let fields = Rc::new(fields);
    let writes = |step: &Step, fields: Vec<Field>, cx: &mut App| {
        step.write(
            "schema",
            |config| _ = config.insert("schema".into(), schema_of(&fields).into()),
            cx,
        );
    };
    let drawn = fields.iter().enumerate().map(|(at, field)| {
        let id = step.field_id(&format!("schema/{at}"));
        let (own, all) = (step.clone(), fields.clone());
        // A field is called by its name, and what names it goes with it once one is done writing that.
        let typed = move |name: &SharedString, _: &mut Window, cx: &mut App| {
            let mut fields = (*all).clone();
            fields[at].name = name.to_string();
            writes(&own, fields, cx);
        };
        let (own, all) = (step.clone(), fields.clone());
        let left = move |name: &SharedString, _: &mut Window, cx: &mut App| {
            call_field(&own, &all, at, name, cx);
        };
        let hears = Hears {
            typed: Some(Rc::new(typed)),
            left: Some(Rc::new(left)),
            ..Hears::default()
        };
        let name = parts::text_of(id.clone(), &field.name, "Name", hears, window, cx);
        let name = crate::kit::field(&name, "Name of the field").key(id);
        let (own, all) = (step.clone(), fields.clone());
        let kinds = FieldKind::ALL
            .map(|kind| Choice::new(kind, kind.name()))
            .to_vec();
        let kind = pick("Kind", field.kind, kinds, move |kind, _, cx| {
            let mut fields = (*all).clone();
            fields[at].kind = kind;
            writes(&own, fields, cx);
        });
        let (own, all) = (step.clone(), fields.clone());
        let drop: Drops = Rc::new(move |cx| {
            let mut fields = (*all).clone();
            fields.remove(at);
            writes(&own, fields, cx);
        });
        (el("div").child(name).child(kind.draw().key("kind")), drop)
    });
    let drawn: Vec<_> = drawn.collect();
    let (own, all) = (step.clone(), fields.clone());
    rows("fields", drawn, "Field", move |_, cx| {
        let mut fields = (*all).clone();
        let taken: HashSet<String> = fields.iter().map(|field| field.key.clone()).collect();
        fields.push(Field {
            key: key_for("field", &taken),
            name: String::new(),
            kind: FieldKind::Text,
        });
        writes(&own, fields, cx);
    })
}

/// Has the key of a field that was just made be called as the field is, and what names it too.
fn call_field(step: &Step, fields: &[Field], at: usize, name: &str, cx: &mut App) {
    let mut fields = fields.to_vec();
    let Some(was) = fields.get(at).map(|field| field.key.clone()) else {
        return;
    };
    if name.trim().is_empty() || !was.starts_with("field") {
        return;
    }
    let others = fields.iter().filter(|field| field.key != was);
    let taken: HashSet<String> = others.map(|field| field.key.clone()).collect();
    let now = key_for(name, &taken);
    fields[at].name = name.to_owned();
    fields[at].key.clone_from(&now);
    step.write(
        "schema",
        |config| _ = config.insert("schema".into(), schema_of(&fields).into()),
        cx,
    );
    step.editor
        .update(cx, |editor, cx| editor.call_field(&step.id, &was, &now, cx));
}

fn schema(step: &Step, window: &mut Window, cx: &mut App) -> El {
    let writes = step.writes("schema");
    let own = script(
        step.field_id("schema"),
        "JSON Schema",
        &step.text("schema"),
        "{\"type\": \"object\", …}",
        "json",
        4,
        writes,
        window,
        cx,
    );
    named("JSON Schema", own)
}

fn message(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let chat = step.chat(window, cx);
    let text = step.say("Message", "text", "What should it say?", 4, window, cx);
    let how = [
        ("next", "As its next message"),
        ("steer", "Steer its reply"),
    ];
    vec![
        plain("message").children(chat).child(text),
        plain("how")
            .child(step.seg("How", "mode", how))
            .child(step.switch("Wait for its answer", "wait")),
    ]
}

fn read(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let what = [
        ("reply", "Last answer"),
        ("messages", "Last messages"),
        ("chat", "All of it"),
    ];
    let mut own = plain("read")
        .children(step.chat(window, cx))
        .child(step.seg("What", "what", what));
    if step.text("what") == "messages" {
        let last = count(step, "How many", "count", 1., window, cx);
        own = own.child(el("div.w-say-line").child("The last").child(last));
    }
    vec![own]
}

/// The number setting `field`, at least `low`.
fn count(
    step: &Step,
    label: &'static str,
    field: &'static str,
    low: f64,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let own = step.clone();
    let value = step.value(field).as_f64().unwrap_or(low);
    let put = move |value: f64, cx: &mut App| {
        own.write(
            field,
            |config| _ = config.insert(field.to_owned(), whole(value)),
            cx,
        );
    };
    num(step.field_id(field), label, value, low, put, window, cx)
}

/// A number as the store writes one, without a fraction it has not.
pub fn whole(value: f64) -> Value {
    match value.fract() == 0. && value.abs() < 9e15 {
        true => json!(value as i64),
        false => json!(value),
    }
}

// ---------- you ----------
/// `text` as it would read with the values of last time, those not known as their names.
fn filled(step: &Step, text: &str, cx: &App) -> String {
    let graph = step.graph();
    let mut whole = String::with_capacity(text.len());
    let mut from = 0;
    for (place, path) in placeholders(text) {
        whole.push_str(&text[from..place.start]);
        match step.last_text(path, cx) {
            Some(was) => whole.push_str(&was),
            None => whole.push_str(&values::named(&graph, path).name),
        }
        from = place.end;
    }
    whole.push_str(&text[from..]);
    whole
}

/// What it will look like where the user meets it.
fn as_seen(own: El) -> El {
    sect("As you will see it").child(el("div.w-shown").child(own))
}

fn ask(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let question = step.say(
        "Question",
        "question",
        "What do you want to know?",
        2,
        window,
        cx,
    );
    let all = step
        .value("choices")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let all: Vec<String> = all
        .iter()
        .map(|own| super::step::text(own).to_string())
        .collect();
    let drawn = all.iter().enumerate().map(|(at, choice)| {
        let own = step.clone();
        let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
            let typed = typed.to_string();
            own.write(
                &format!("choices/{at}"),
                |config| config["choices"][at] = typed.into(),
                cx,
            );
        };
        let id = step.field_id(&format!("choices/{at}"));
        let label = format!("Choice {}", at + 1);
        let choice = line(id, label, choice, "", typed, window, cx);
        (el("div").child(choice), drop_at(step, "choices", at))
    });
    let drawn: Vec<_> = drawn.collect();
    let own = step.clone();
    let list = rows("choices", drawn, "Choice", move |_, cx| {
        change_list(&own, "choices", |all| all.push("".into()), cx);
    });
    let several = step.is_on("multiple");
    let options = all.iter().filter(|own| !own.trim().is_empty()).map(|own| {
        let tick = el("i.tick").class_if(several, "box");
        el("div.w-opt")
            .child(tick)
            .child(el("span").child(own.clone()))
    });
    let options: Vec<El> = options.collect();
    let asks = filled(step, &step.text("question"), cx);
    let seen = el("div.ask")
        .child(el("p").children(rich(if asks.is_empty() { "…" } else { &asks })))
        .child(el("div.opts").children(options));
    vec![
        plain("question").child(question),
        sect("Choices")
            .child(list)
            .child(step.switch("Several at once", "multiple")),
        as_seen(seen),
    ]
}

/// Changes a list of the step's settings.
pub fn change_list(step: &Step, field: &str, change: impl FnOnce(&mut Vec<Value>), cx: &mut App) {
    step.change(
        |config| {
            let all = config.entry(field.to_owned()).or_insert_with(|| json!([]));
            if let Some(all) = all.as_array_mut() {
                change(all);
            }
        },
        cx,
    );
}

/// What takes the entry `at` of the list `field` away.
pub fn drop_at(step: &Step, field: &'static str, at: usize) -> Drops {
    let step = step.clone();
    Rc::new(move |cx| {
        change_list(
            &step,
            field,
            |all| {
                if at < all.len() {
                    all.remove(at);
                }
            },
            cx,
        );
    })
}

fn confirm(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let question = step.say("What to confirm", "question", "Go on?", 2, window, cx);
    let yes = step.say("Yes", "approve", "Approve", 1, window, cx);
    let no = step.say("No", "reject", "Reject", 1, window, cx);
    let or = |text: String, other: &str| {
        if text.trim().is_empty() {
            other.to_owned()
        } else {
            text
        }
    };
    let asks = or(filled(step, &step.text("question"), cx), "…");
    let (go, away) = (
        filled(step, &step.text("approve"), cx),
        filled(step, &step.text("reject"), cx),
    );
    let seen = el("div.ask").child(el("p").children(rich(&asks))).child(
        el("div.acts")
            .child(el("span.go").child(or(go, "Approve")))
            .child(el("span.soft").child(or(away, "Reject"))),
    );
    vec![
        plain("question").child(question),
        sect("Its two buttons").child(el("div.w-pair.even").child(yes).child(no)),
        as_seen(seen),
    ]
}

fn notify(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let title = step.say("Title", "title", "Title", 1, window, cx);
    let text = step.say("Text", "text", "Text", 2, window, cx);
    let shown = filled(step, &step.text("title"), cx);
    let shown = if shown.trim().is_empty() {
        step.draft.name.clone()
    } else {
        shown
    };
    let more = filled(step, &step.text("text"), cx);
    let words = el("span")
        .child(el("b").child(shown))
        .children((!more.trim().is_empty()).then(|| el("small").child(more)));
    vec![
        plain("notify").child(title).child(text),
        as_seen(el("div.w-alert").child(brand(16.)).child(words)),
    ]
}

// ---------- order ----------
/// The value in `field`: chosen, or written out where it is more than one.
fn value_of(
    step: &Step,
    field: &'static str,
    label: &'static str,
    place: &'static str,
    rows: usize,
    window: &mut Window,
    cx: &mut App,
) -> El {
    if is_by_hand(step, field, cx) {
        return step.say(label, field, place, rows, window, cx);
    }
    let own = step.clone();
    let puts = move |value: String, cx: &mut App| own.set(field, value, cx);
    value_pick(step.field_id(field), label, &step.text(field), step, puts)
}

fn condition(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let op = step.text("op");
    let left = value_of(step, "left", "What it looks at", "A value", 1, window, cx);
    let tests = TESTS
        .map(|(own, says)| Choice::new(SharedString::from(own), says))
        .to_vec();
    let test = step.picks("Compared how", "op", tests);
    let alone = is_alone(&op);
    let right = (!alone).then(|| step.say("Compared with", "right", "Value", 1, window, cx));
    // Whether capital letters count says nothing about a number.
    let letters = !alone && !matches!(&*op, "greater" | "less");
    let own = step.clone();
    let case = letters.then(|| {
        let on = !step.is_on("ignoreCase");
        switch("Capital letters count", None, on, true, move |on, _, cx| {
            own.set("ignoreCase", !on, cx);
        })
    });
    let own = plain("condition")
        .child(el("div.w-if").child(left).child(test).children(right))
        .children(case);
    vec![own].into_iter().chain(came(step, cx)).collect()
}

/// What the test makes of the values of last time.
fn came(step: &Step, cx: &App) -> Option<El> {
    let text = step.text("left");
    let known = placeholders(&text).any(|(_, path)| step.last_text(path, cx).is_some());
    if !known {
        return None;
    }
    let was = |field: &str| {
        render(&step.text(field), |path| {
            step.last_text(path, cx).map(Into::into)
        })
    };
    let (left, right) = (was("left"), was("right"));
    let holds = condition_holds(&step.text("op"), &left, &right, step.is_on("ignoreCase"));
    let shown = left
        .trim_end()
        .lines()
        .last()
        .unwrap_or_default()
        .trim()
        .to_owned();
    let shown = if shown.is_empty() {
        "Nothing".to_owned()
    } else {
        shown
    };
    let says = if holds {
        el("b.add").child("Yes")
    } else {
        el("b.del").child("No")
    };
    Some(
        sect("Last time").child(
            el("div.w-came")
                .child(el("code").child(shown))
                .child(icon("arrow-right", 14.))
                .child(says),
        ),
    )
}

/// The entries a loop would go through, as they show.
fn entries(value: Option<&Value>) -> Vec<String> {
    loop_items(value)
        .iter()
        .map(|own| js::first_line(&value_text(Some(own))).to_owned())
        .collect()
}

/// How many of them show at first.
const FEW: usize = 8;

fn goes_through(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let items = value_of(
        step,
        "items",
        "Goes through",
        "One entry a line",
        3,
        window,
        cx,
    );
    let text = step.text("items");
    let was = only_value(&text).map(|path| step.side.read(cx).last_value(path, cx));
    let list = match was {
        Some(was) => entries(was.as_ref()),
        None => {
            let whole = render(&text, |path| step.last_text(path, cx).map(Into::into));
            entries(Some(&whole.into()))
        }
    };
    let more = list.len().saturating_sub(FEW);
    let shown = list
        .iter()
        .take(FEW)
        .map(|own| el("span").child(own.clone()));
    let shown: Vec<El> = shown.collect();
    let shown = (!shown.is_empty()).then(|| {
        let more = (more > 0).then(|| el("small").child(format!("{more} more")));
        el("div.w-next").children(shown).children(more)
    });
    let own = step.clone();
    let once = seg(
        "At once",
        &step.is_on("parallel"),
        [(false, "One by one"), (true, "All")],
        move |all, _, cx| own.set("parallel", all, cx),
    );
    vec![
        sect("Goes through").child(items).children(shown),
        sect("At once").child(once),
    ]
}

fn merge(step: &Step) -> Vec<El> {
    let graph = step.graph();
    let leads = graph.edges.iter().filter(|edge| edge.target == *step.id);
    let named = leads.filter_map(|edge| graph.node(&edge.source));
    let named: Vec<El> = named
        .map(|node| el("span").child(node.name().to_owned()))
        .collect();
    let none = named
        .is_empty()
        .then(|| el("small").child("Nothing leads here."));
    vec![sect("Waits for").child(el("div.w-next").children(named).children(none))]
}

fn wait(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let how = step.seg(
        "How long",
        "mode",
        [("for", "For a while"), ("until", "Until a time")],
    );
    let own = plain("wait").child(how);
    if step.text("mode") == "until" {
        let until = step.say("Until", "until", "14:30, or a date and time", 1, window, cx);
        return vec![own.child(until)];
    }
    let units = [
        ("seconds", "seconds"),
        ("minutes", "minutes"),
        ("hours", "hours"),
        ("days", "days"),
    ];
    let units = units
        .map(|(own, name)| Choice::new(SharedString::from(own), name))
        .to_vec();
    let line = el("div.w-say-line")
        .child(count(step, "How long", "amount", 0., window, cx))
        .child(step.picks("Unit", "unit", units));
    vec![own.child(line)]
}

fn set(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let all = step.value("values").as_array().cloned().unwrap_or_default();
    let taken: Vec<String> = all
        .iter()
        .map(|own| super::step::text(&own["name"]).to_string())
        .collect();
    let drawn = all.iter().enumerate().map(|(at, value)| {
        let puts = |field: &'static str| {
            let own = step.clone();
            move |typed: &SharedString, _: &mut Window, cx: &mut App| {
                let typed = match field {
                    "name" => typed.trim().to_owned(),
                    _ => typed.to_string(),
                };
                own.write(
                    &format!("values/{at}/{field}"),
                    |config| config["values"][at][field] = typed.into(),
                    cx,
                );
            }
        };
        let id = step.field_id(&format!("values/{at}"));
        let called = super::step::text(&value["name"]);
        let name = line(
            format!("{id}/name"),
            "Name of the value",
            &called,
            "Name",
            puts("name"),
            window,
            cx,
        );
        let label = if called.is_empty() {
            "Value".into()
        } else {
            called
        };
        let text = say(
            format!("{id}/value"),
            label,
            super::step::text(&value["value"]),
            "Value",
            puts("value"),
        );
        let text = text.draw(step, window, cx);
        let own = step.clone();
        let is_data = value["json"].as_bool().unwrap_or_default();
        let kinds = vec![Choice::new(false, "Text"), Choice::new(true, "Data")];
        let kind = pick("Read as", is_data, kinds, move |on, _, cx| {
            own.change(|config| config["values"][at]["json"] = on.into(), cx);
        });
        let whole = el("div.w-ask")
            .child(name)
            .child(kind.draw().key("kind"))
            .child(text);
        (el("div").child(whole), drop_at(step, "values", at))
    });
    let drawn: Vec<_> = drawn.collect();
    let own = step.clone();
    let list = rows("values", drawn, "Value", move |_, cx| {
        let value = json!({ "name": free_name("value", &taken), "value": "", "json": false });
        change_list(&own, "values", |all| all.push(value), cx);
    });
    vec![plain("values").child(list)]
}

fn end(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let how = step.seg(
        "The run has",
        "status",
        [("completed", "Completed"), ("failed", "Failed")],
    );
    let gives = step.say(
        "What the run gives",
        "output",
        "What the run gives",
        2,
        window,
        cx,
    );
    vec![plain("end").child(how).child(gives)]
}

// ---------- computer ----------
/// How long a command may take, in seconds, by its name.
const LIMITS: [(u64, &str); 5] = [
    (0, "Never"),
    (300, "5 minutes"),
    (1800, "30 minutes"),
    (7200, "2 hours"),
    (86_400, "1 day"),
];

fn limit_name(seconds: u64) -> String {
    let known = LIMITS.iter().find(|(own, _)| *own == seconds);
    known.map_or_else(
        || crate::kit::time(seconds as f64),
        |(_, name)| (*name).to_owned(),
    )
}

/// The shell of a command and how long it may take.
pub fn shell_and_limit(
    config: &Value,
    sets: impl Fn(&'static str, Value, &mut App) + 'static,
) -> El {
    let sets = Rc::new(sets);
    let (shells, limits) = (sets.clone(), sets);
    let list = [("bash", "bash"), ("powershell", "PowerShell")];
    let list = list
        .map(|(own, name)| Choice::new(SharedString::from(own), name))
        .to_vec();
    let shell = pick(
        "Shell",
        super::step::text(&config["shell"]),
        list,
        move |own, _, cx| {
            shells("shell", own.to_string().into(), cx);
        },
    );
    let now = config["timeout"].as_u64().unwrap_or_default();
    let known = LIMITS.map(|(own, name)| Choice::new(own, name)).to_vec();
    let limit = pick("Stops after", now, known, move |own, _, cx| {
        limits("timeout", own.into(), cx);
    });
    let limit = limit.icon("timer").wide().unknown(limit_name(now));
    el("div.w-pair.even")
        .key("shell")
        .child(shell.icon("terminal").wide().draw().key("shell"))
        .child(limit.draw().key("limit"))
}

/// How long a command may take, to the second, for what the list has not.
pub fn limit_line(
    id: SharedString,
    seconds: u64,
    put: impl Fn(u64, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let put = move |own: f64, cx: &mut App| put(own.floor() as u64, cx);
    let own = num(id, "Seconds", seconds as f64, 0., put, window, cx);
    el("div.w-say-line")
        .child("Stops after")
        .child(own)
        .child("seconds, or never at 0")
}

fn command(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let shell = step.text("shell");
    let writes = step.writes("script");
    let code = script(
        step.field_id("script"),
        "Command",
        &step.text("script"),
        "npm test",
        if shell == "powershell" {
            "powershell"
        } else {
            "bash"
        },
        4,
        writes,
        window,
        cx,
    );
    let own = step.clone();
    let config = Value::Object((*step.config).clone());
    let how = shell_and_limit(&config, move |field, value, cx| own.set(field, value, cx));
    let has = step
        .config
        .get("params")
        .and_then(Value::as_object)
        .is_some_and(|own| !own.is_empty());
    let named = has.then(|| el("small").child("$PARAM_NAME"));
    let given = step.pairs("params", "Value", "VALUE", true, window, cx);
    vec![
        plain("command").child(code),
        sect("Where").child(step_place(step, cx)).child(how),
        sect_with("Values it can use", named.map(Into::into)).child(given),
    ]
}

/// Makes a step of a screen's of another kind, on the same screen.
fn turn(step: &Step, kind: &'static str, cx: &mut App) {
    let step = step.clone();
    let kept: Vec<(&str, Value)> = ["environmentId", "screenId"]
        .into_iter()
        .filter_map(|field| Some((field, step.config.get(field)?.clone())))
        .collect();
    step.editor.update(cx, |editor, cx| {
        editor.change_step(
            &step.id,
            |node| {
                node.kind = kind.into();
                node.config = settings(kind, &Config::new());
                for (field, value) in kept {
                    if node.config.contains_key(field) {
                        node.config.insert(field.into(), value);
                    }
                }
            },
            cx,
        );
    });
    if kind == "screen" {
        // One that is made starts with the agent chosen last.
        let mut node = (*step.node).clone();
        crate::workflows::page::start_with_agent(&mut node, cx);
        let agent: Vec<(String, Value)> = ["provider", "connectionId", "model", "reasoning"]
            .into_iter()
            .filter_map(|field| Some((field.to_owned(), node.config.get(field)?.clone())))
            .collect();
        step.editor.update(cx, |editor, cx| {
            editor.change_step(&step.id, |node| node.config.extend(agent), cx);
        });
    }
}

fn screen(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let kind = step.node.kind.clone();
    let now = match kind.as_str() {
        "screenAction" => "screenAction",
        "screenData" => "screenData",
        _ => "screen",
    };
    let own = step.clone();
    let does = seg(
        "What it does",
        &now,
        [
            ("screen", "Make it"),
            ("screenAction", "Press a button"),
            ("screenData", "Keep values"),
        ],
        move |kind, _, cx| turn(&own, kind, cx),
    );
    let whole = plain("screen").child(does);
    match now {
        "screenAction" => {
            let screen = step.screen(cx);
            let button = step.say(
                "Button",
                "action",
                "Its action, such as refresh",
                1,
                window,
                cx,
            );
            let given = step.pairs("params", "Value", "name", false, window, cx);
            vec![
                whole.children(screen).child(named("Button", button)),
                sect("What it is given").child(given),
            ]
        }
        "screenData" => {
            let screen = step.screen(cx);
            let op = step.seg("Do", "op", [("load", "Read one"), ("save", "Keep one")]);
            let key = step.say("Its name there", "key", "Its name there", 1, window, cx);
            let mut own = whole.children(screen).child(op).child(key);
            if step.text("op") == "save" {
                own = own
                    .child(step.say("What to keep", "value", "What to keep", 3, window, cx))
                    .child(step.switch("As data, not text", "json"));
            }
            vec![own]
        }
        _ => {
            let name = step.say("Name", "screenTitle", "Name", 1, window, cx);
            let shows = step.say(
                "What it shows",
                "spec",
                "What should it show?",
                4,
                window,
                cx,
            );
            let who = sect("Who makes it")
                .child(engine(step, cx))
                .child(step_place(step, cx));
            vec![whole.child(named("Name", name)).child(shows), who]
        }
    }
}

fn workflow(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let kinds = [("static", "A workflow"), ("dynamic", "A goal")];
    let which = step.seg("Runs", "kind", kinds);
    let waits = step.switch("Wait until it has ended", "wait");
    if step.text("kind") == "dynamic" {
        let goal = step.say("Goal", "goal", "What should be reached?", 4, window, cx);
        let leads = sect("Leads")
            .child(engine(step, cx))
            .child(step_place(step, cx));
        return vec![
            plain("workflow").child(which).child(goal).child(waits),
            leads,
        ];
    }
    let id = step.text("workflowId");
    let saved = choices(pickers::workflows(cx));
    let picks = pick("Workflow", id.clone(), saved, {
        let step = step.clone();
        move |id: SharedString, _, cx| step.set("workflowId", id.to_string(), cx)
    });
    let picks = picks.unknown("Which one?").draw();
    let mut own = plain("workflow")
        .child(which)
        .child(opt("Workflow", None, vec![picks.into()]).key("which"));
    // What it asks for, each with its own field, and whatever else is given it as an agent wrote it.
    let asks = step.side.update(cx, |side, cx| side.asks_of(&id, cx));
    let given = step
        .value("inputs")
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (name, label, first) in &asks {
        let (put, key) = (step.clone(), name.clone());
        let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
            let typed = typed.to_string();
            put.write(
                &format!("inputs/{key}"),
                |config| {
                    let all = config.entry("inputs").or_insert_with(|| json!({}));
                    all[&key] = typed.into();
                },
                cx,
            );
        };
        let value = given
            .get(name)
            .map_or_else(|| first.clone(), super::step::text);
        let field = say(
            step.field_id(&format!("inputs/{name}")),
            label.clone(),
            value,
            "",
            typed,
        );
        own = own.child(named(label.clone(), field.draw(step, window, cx)));
    }
    let own = own.child(waits);
    let other = given
        .keys()
        .any(|name| !asks.iter().any(|(own, ..)| own == name));
    let others = (other || asks.is_empty() && !id.is_empty()).then(|| {
        sect("What it is given").child(step.pairs("inputs", "Value", "name", false, window, cx))
    });
    vec![own].into_iter().chain(others).collect()
}

/// The notes and the key of a step, which every kind has.
pub fn of_every(step: &Step, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let notes = {
        let editor = step.editor.clone();
        let id = step.id.clone();
        let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
            let typed = typed.to_string();
            editor.update(cx, |editor, cx| {
                editor.write_step(&id, "notes", |node| node.notes = typed, cx);
            });
        };
        lines(
            step.field_id("notes"),
            "Notes",
            &step.node.notes,
            "",
            2,
            typed,
            window,
            cx,
        )
    };
    let (editor, id) = (step.editor.clone(), step.id.clone());
    let left = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
        let why = editor.update(cx, |editor, cx| editor.call_step(&id, typed.trim(), cx));
        if let Some(why) = why {
            crate::kit::tell(why, cx);
        }
    };
    let key = parts::line_left(
        step.field_id(&format!("key/{}", step.node.key)),
        "Key",
        &step.node.key,
        "",
        left,
        window,
        cx,
    );
    let key = (step.node.kind != "start").then(|| {
        opt(
            "Its key in texts",
            None,
            vec![key.class("mono").class("w-short").into()],
        )
        .key("key")
    });
    let mut all: Vec<Child> = key.into_iter().map(Into::into).collect();
    all.push(named("Notes", notes).into());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_written_without_a_fraction_it_has_not() {
        assert_eq!(whole(5.), json!(5));
        assert_eq!(whole(2.5), json!(2.5));
    }

    #[test]
    fn a_loop_shows_what_it_would_go_through() {
        assert_eq!(entries(Some(&json!(["a", 2]))), ["a", "2"]);
        assert_eq!(entries(Some(&json!("one\n\n two \n"))), ["one", "two"]);
        assert!(entries(None).is_empty());
    }

    #[test]
    fn how_long_a_command_may_take_is_said_whatever_it_is() {
        assert_eq!(limit_name(0), "Never");
        assert_eq!(limit_name(1800), "30 minutes");
        assert_eq!(limit_name(45), "45s");
    }
}
