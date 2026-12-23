//! What an entry of a run's history tells of its step and its chats: the line under its name and, once
//! it is opened, its texts. What a step made may be long, so all of it is read as it changes rather than
//! with each frame.
use super::{
    holds,
    texts::{Answer, Part, Reader},
};
use crate::workflows::{timeline::Entry, words::status_name};
use agent_studio_core::workflows::{
    js,
    model::{Activation, Output, Run, Stage},
};
use gpui_kit::SharedString;
use serde_json::Value;
use std::hash::{DefaultHasher, Hash, Hasher};

/// More letters than the line under an entry's name can show: of a longer one, no more is laid out.
const SHOWN: usize = 1000;

/// A text an opened entry shows, under a name where it has one.
pub struct Text {
    pub id: &'static str,
    pub name: Option<&'static str>,
    pub text: SharedString,
}

pub struct Reads {
    /// Whether the entry is opened, and shows more than its line.
    pub opened: bool,
    /// How it went, else the start of what it handed on.
    pub line: SharedString,
    pub texts: Vec<Text>,
    /// How the run it tells of stands, and what that came to.
    pub ran: Option<(&'static str, Text)>,
}

impl Reads {
    pub fn new(run: &Run, entry: &Entry, opened: bool, reader: &Reader) -> Self {
        let step = activation(run, entry);
        let mut reads = Self {
            opened,
            line: line(step, entry, reader),
            texts: Vec::new(),
            ran: None,
        };
        match step.filter(|_| opened) {
            Some(step) => reads.texts = of_step(step, reader),
            None if opened => {
                reads.texts = of_event(entry, reader);
                reads.ran = ran(run, entry);
            }
            None => {}
        }
        reads
    }
}

/// The step the entry `entry` is.
pub fn activation<'a>(run: &'a Run, entry: &Entry) -> Option<&'a Activation> {
    run.activations.get(entry.activation?)
}

/// A number that changes with what an entry tells of its chats, whose texts go on beside the run.
pub fn changes(run: &Run, entry: &Entry, opened: bool, reader: &Reader) -> u64 {
    let mut made = DefaultHasher::new();
    if let Some(chat) = entry.chat.as_deref().filter(|_| opened) {
        let part = entry.message.clone().map_or(Part::Task, Part::Reply);
        holds(chat, reader.cx).hash(&mut made);
        reader.mark(chat, part).hash(&mut made);
        reader.mark(chat, Part::Task).hash(&mut made);
    }
    if let Some(step) = activation(run, entry) {
        // Its own texts and values change with the run alone, unlike a reply it names.
        let outputs = [&step.input, &step.output].into_iter().flatten();
        for from in outputs.filter_map(|output| output.reply.as_ref()) {
            let part = Part::Reply(from.message_id.clone().into());
            reader.mark(&from.conversation_id, part).hash(&mut made);
        }
    }
    made.finish()
}

/// What a step was given or made as text: its own text, the reply it names, or its value.
fn output_text(output: Option<&Output>, reader: &Reader) -> String {
    let Some(output) = output else {
        return String::new();
    };
    if let Some(text) = &output.text {
        return text.clone();
    }
    if let Some(from) = &output.reply {
        let part = Part::Reply(from.message_id.clone().into());
        match reader.text(&from.conversation_id, part) {
            Answer::Text(text) => return text,
            Answer::Soon => return String::new(),
            Answer::None => {}
        }
    }
    let json = output.json.as_ref();
    json.map(js::pretty).unwrap_or_default()
}

fn line(step: Option<&Activation>, entry: &Entry, reader: &Reader) -> SharedString {
    if !entry.detail.is_empty() {
        // An error of several lines reads as one here, and as it is once the entry is opened.
        let words: Vec<&str> = entry.detail.split_whitespace().take(SHOWN).collect();
        return js::head(&words.join(" "), SHOWN).to_owned().into();
    }
    let done = step.filter(|step| step.status == Stage::Done);
    let output = done.and_then(|step| step.output.as_ref());
    let output =
        output.filter(|output| output.port.as_deref() != Some("error") && says_more(output));
    let text = output_text(output, reader);
    // A trigger without inputs hands over nothing worth a line.
    match js::first_line(&text) {
        "{}" | "[]" => SharedString::default(),
        line => js::head(line, SHOWN).to_owned().into(),
    }
}

/// Whether what a step handed on is more than a value that holds others, which written out begins
/// with its bracket alone.
fn says_more(output: &Output) -> bool {
    let holds = matches!(output.json, Some(Value::Object(_) | Value::Array(_)));
    output.text.is_some() || output.reply.is_some() || !holds
}

/// What a step was given and made.
fn of_step(step: &Activation, reader: &Reader) -> Vec<Text> {
    let made = step.output.as_ref();
    let made = made.filter(|_| step.status == Stage::Done);
    let text = |id, name, output| Text {
        id,
        name: Some(name),
        text: output_text(output, reader).into(),
    };
    vec![
        text("in", "Input", step.input.as_ref()),
        text("out", "Output", made),
    ]
}

/// What the run recorded, and the reply of the chat it is about, or until that answers what it was
/// asked to do.
fn of_event(entry: &Entry, reader: &Reader) -> Vec<Text> {
    let recorded = entry.text.clone().map(|text| Text {
        id: "text",
        name: None,
        text,
    });
    let chat = entry.chat.as_deref().filter(|chat| holds(chat, reader.cx));
    let said = chat.map(|chat| {
        let reply = entry.message.clone().map(Part::Reply);
        let reply = reply.map_or(Answer::None, |reply| reader.text(chat, reply));
        let (id, name, text) = match reply {
            Answer::Text(reply) => ("reply", "Reply", reply),
            Answer::Soon => ("reply", "Reply", String::new()),
            Answer::None => match reader.text(chat, Part::Task) {
                Answer::Text(task) => ("task", "Task", task),
                Answer::Soon | Answer::None => ("task", "Task", String::new()),
            },
        };
        Text {
            id,
            name: Some(name),
            text: text.into(),
        }
    });
    recorded.into_iter().chain(said).collect()
}

fn ran(run: &Run, entry: &Entry) -> Option<(&'static str, Text)> {
    let id = entry.run.as_ref()?;
    let child = run.children.iter().find(|child| *id == child.run_id)?;
    let came_to = Text {
        id: "child",
        name: None,
        text: child.output.clone().unwrap_or_default().into(),
    };
    Some((status_name(child.status), came_to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::{
        fixtures::{activation as step, node, run},
        history::texts::Texts,
    };
    use gpui_kit::TestAppContext;
    use serde_json::json;

    #[test]
    fn a_values_bracket_says_nothing_worth_a_line() {
        let output = |value: Value| serde_json::from_value::<Output>(value).unwrap();
        let held = json!({ "branch": "release" });
        assert!(!says_more(&output(json!({ "json": held }))));
        assert!(!says_more(&output(json!({ "json": ["a", "b"] }))));
        assert!(says_more(&output(
            json!({ "json": held, "text": "release" })
        )));
        assert!(says_more(&output(json!({ "json": 12 }))));
        assert!(says_more(&output(json!({ "port": "true" }))));
    }

    #[gpui_kit::test]
    fn an_entry_tells_its_texts_once_it_is_opened(cx: &mut TestAppContext) {
        let run = run(json!({
            "graph": { "nodes": [node("draft", "agent", 0., 0.)], "edges": [] },
            "activations": [step(1, "draft", "done", json!({
                "input": { "json": { "topic": "The toolbar" } },
                "output": { "text": "\n  Two files changed. \nMore" },
            }))],
        }));
        let entry = Entry {
            activation: Some(0),
            ..Entry::default()
        };
        let reads = |entry: &Entry, opened: bool, cx: &mut TestAppContext| {
            let texts = Texts::default();
            cx.update(|cx| Reads::new(&run, entry, opened, &Reader::new(&texts, cx)))
        };
        let closed = reads(&entry, false, cx);
        assert_eq!(closed.line, "Two files changed.");
        assert!(closed.texts.is_empty());
        let opened = reads(&entry, true, cx);
        let named: Vec<_> = opened.texts.iter().map(|text| text.name.unwrap()).collect();
        assert_eq!(named, ["Input", "Output"]);
        assert_eq!(opened.texts[0].text, "{\n  \"topic\": \"The toolbar\"\n}");
        assert_eq!(opened.texts[1].text, "\n  Two files changed. \nMore");
        // What the run recorded beside its steps shows as it was recorded.
        let entry = Entry {
            text: Some("Move it".into()),
            detail: "The laptop\n went away".into(),
            ..Entry::default()
        };
        let opened = reads(&entry, true, cx);
        assert_eq!(opened.line, "The laptop went away");
        assert_eq!(opened.texts[0].text, "Move it");
        assert!(opened.ran.is_none());
    }
}
