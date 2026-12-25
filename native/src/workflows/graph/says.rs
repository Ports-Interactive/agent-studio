//! What a card says of its step: what it is set to do, in words, with the values of other steps by
//! their names; and in a run what came of it, in the same place.
use super::{
    Chats,
    values::{self, Named},
};
use crate::{
    kit::{Child, El, el, folder_icon, print, rich},
    model::Provider,
    ui::ModelMark,
    workflows::words::{Names, WEEKDAYS, hours_label},
};
use agent_studio_core::workflows::{
    js,
    model::{
        AgentChoice, AgentConfig, AskConfig, ChatTarget, CommandConfig, ConditionConfig,
        ConfirmConfig, EndConfig, Every, Graph, LoopConfig, MessageConfig, Node, NotifyConfig,
        ReadConfig, Reads, Schedule, ScreenActionConfig, ScreenConfig, ScreenDataConfig,
        StartConfig, Target, TriggerKind, WaitConfig, WorkflowConfig, config, trigger_of,
    },
    templates::placeholders,
};
use gpui_kit::SharedString;
use serde_json::Value;

/// A piece of a text: words, a value by its name, or what that was.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Bit {
    Text(SharedString),
    Value(Named),
    Was(SharedString),
}

/// Who does a step, and in which folder.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Who {
    pub provider: Provider,
    pub model: SharedString,
    /// The folder's icon where one was chosen, and its name.
    pub folder: Option<(Option<SharedString>, SharedString)>,
}

/// A line or a block of a card.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// What is written in a step, a few lines of it.
    Text(Vec<Bit>),
    /// What a step without a text of its own is asked for.
    Missing(&'static str),
    Plain(SharedString),
    /// What an If looks at, or what a loop goes through.
    Test(Vec<Bit>),
    Code(SharedString),
    Small(SharedString),
    Pills(Vec<SharedString>),
    Who(Who),
    Goal(SharedString),
}

/// Answers what the value at a path was in a run.
pub type Was<'a> = &'a dyn Fn(&str) -> Option<String>;

/// What the texts of a graph are told with.
pub struct Telling<'a> {
    pub graph: &'a Graph,
    pub names: &'a dyn Names,
    /// In a run, what each value is by now.
    pub was: Option<Was<'a>>,
}

/// More letters than a card's lines can show: of a longer text, no more is laid out.
const SHOWN: usize = 600;

/// `text` in pieces, its values by their names or, in a run, as what they were.
pub fn bits(text: &str, telling: &Telling) -> Vec<Bit> {
    let text = js::head(text, SHOWN);
    let mut all = Vec::new();
    let words = |words: &str, all: &mut Vec<Bit>| {
        // Blank lines are left out where there are a few lines to show it in.
        let mut shown = String::with_capacity(words.len());
        for letter in words.chars().filter(|letter| *letter != '\r') {
            if letter != '\n' || !shown.ends_with('\n') {
                shown.push(letter);
            }
        }
        if !shown.is_empty() {
            all.push(Bit::Text(shown.into()));
        }
    };
    let mut from = 0;
    for (place, path) in placeholders(text) {
        words(&text[from..place.start], &mut all);
        all.push(match telling.was {
            Some(was) => {
                let was = was(path).map(|was| js::head(&was, SHOWN).to_owned());
                Bit::Was(was.unwrap_or_else(|| "…".into()).into())
            }
            None => Bit::Value(values::named(telling.graph, path)),
        });
        from = place.end;
    }
    words(&text[from..], &mut all);
    all
}

/// A text of a step, or what is asked for while nothing is written.
fn written(text: &str, missing: &'static str, telling: &Telling) -> Part {
    match text.trim().is_empty() {
        true => Part::Missing(missing),
        false => Part::Text(bits(text.trim(), telling)),
    }
}

/// Who `choice` is, by the names of the models and the folders.
pub fn choice_of(choice: &AgentChoice, names: &dyn Names) -> Who {
    let provider = Provider::of(&choice.provider).unwrap_or(Provider::Claude);
    Who {
        provider,
        model: names.model(provider, &choice.model),
        folder: choice
            .location
            .as_ref()
            .and_then(|place| names.folder(place)),
    }
}

/// The step or the chat a step writes to or reads.
fn chat_of(target: &ChatTarget, telling: &Telling) -> String {
    match target.target {
        Target::Step => {
            let nodes = telling.graph.nodes.iter();
            let step = { nodes }.find(|node| node.key == target.step);
            step.map_or_else(|| "a step".to_owned(), |node| node.name().to_owned())
        }
        Target::Chat if target.conversation_id.contains("{{") => "a chat".into(),
        Target::Chat => {
            let title = telling.names.chat(&target.conversation_id);
            title.unwrap_or_else(|| "a chat".into())
        }
    }
}

/// The words of the tests of an If.
pub const TESTS: [(&str, &str); 10] = [
    ("contains", "contains"),
    ("notContains", "does not contain"),
    ("equals", "is"),
    ("notEquals", "is not"),
    ("matches", "matches the pattern"),
    ("greater", "is more than"),
    ("less", "is less than"),
    ("empty", "is empty"),
    ("notEmpty", "is not empty"),
    ("true", "is yes"),
];

pub fn test_says(op: &str) -> &'static str {
    TESTS
        .iter()
        .find(|(own, _)| *own == op)
        .map_or("is", |(_, says)| says)
}

/// Whether a test looks at one value alone.
pub fn is_alone(op: &str) -> bool {
    matches!(op, "empty" | "notEmpty" | "true")
}

fn plural(count: u64, one: &str) -> String {
    match count {
        1 => one.to_owned(),
        count => format!("{count} {one}s"),
    }
}

/// A time of day without the zero before it: 7:00.
fn clock(at: &str) -> &str {
    match at.strip_prefix('0') {
        Some(rest) if !rest.starts_with(':') => rest,
        _ => at,
    }
}

/// When a schedule starts runs, in words.
pub fn schedule_says(schedule: &Schedule) -> String {
    let every = schedule.interval.max(1);
    match schedule.every {
        Every::Minutes => format!("Every {}", plural(every, "minute")),
        Every::Hours => format!("Every {}", plural(every, "hour")),
        Every::Days if every == 1 => format!("Every day at {}", clock(&schedule.at)),
        Every::Days => format!("Every {every} days at {}", clock(&schedule.at)),
        Every::Weeks => {
            let mut days = schedule.days.clone();
            // From Monday on.
            days.sort_unstable_by_key(|day| (day + 6) % 7);
            let named = match days.as_slice() {
                [1, 2, 3, 4, 5] => "weekday".to_owned(),
                [6, 0] => "weekend".to_owned(),
                [1, 2, 3, 4, 5, 6, 0] => "day".to_owned(),
                [] => "week".to_owned(),
                [day] => DAYS[usize::from(*day) % 7].to_owned(),
                days => {
                    let names = days.iter().map(|day| WEEKDAYS[usize::from(*day) % 7]);
                    names.collect::<Vec<_>>().join(", ")
                }
            };
            let weeks = match every {
                1 => String::new(),
                every => format!(", every {every} weeks"),
            };
            format!("Every {named} at {}{weeks}", clock(&schedule.at))
        }
    }
}

pub const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// What starts a workflow at the step `node`, in words.
pub fn starts(node: &Node, names: &dyn Names) -> String {
    let start: StartConfig = config(node, "start");
    let raw = crate::workflows::steps::settings("start", &node.config);
    let own = |part: &str, field: &str| raw[part][field].as_str().unwrap_or_default().to_owned();
    let computer = |id: &str| {
        let known = names.computer(id).filter(|_| !id.is_empty());
        known.unwrap_or_else(|| "a computer".into())
    };
    let kind = trigger_of(node);
    let says = match kind {
        TriggerKind::Manual => {
            let graph = Graph {
                nodes: vec![node.clone()],
                edges: Vec::new(),
            };
            let asks = values::inputs(&graph);
            if asks.is_empty() {
                return "When you press Run".into();
            }
            let asks = asks.iter().enumerate().map(|(at, (_, name))| match at {
                0 => name.clone(),
                _ => name.to_lowercase(),
            });
            return format!("Asks: {}", asks.collect::<Vec<_>>().join(", "));
        }
        TriggerKind::Schedule => {
            let on = start.schedules.iter().filter(|schedule| schedule.enabled);
            let on: Vec<String> = on.map(schedule_says).collect();
            match on.is_empty() {
                true => "No time is chosen".into(),
                false => on.join(", "),
            }
        }
        TriggerKind::Chat => {
            let events = start.chat.events.iter().map(|event| chat_event(event));
            let events: Vec<&str> = events.filter(|says| !says.is_empty()).collect();
            let events = match events.is_empty() {
                true => "does nothing you chose".to_owned(),
                false => events.join(" or "),
            };
            let folder = start
                .chat
                .path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default();
            let place = match folder {
                "" => String::new(),
                folder => format!("in {folder} "),
            };
            format!("When a chat {place}{events}")
        }
        TriggerKind::Workflow => {
            let id = &start.workflow.workflow_id;
            let name = names.workflow(id).filter(|_| !id.is_empty());
            let name = name.map_or_else(|| "a workflow".into(), |name| format!("“{name}”"));
            let ends = start
                .workflow
                .statuses
                .iter()
                .map(|status| match status.as_str() {
                    "completed" => "finished",
                    "stopped" => "stopped",
                    _ => "failed",
                });
            let ends: Vec<&str> = ends.collect();
            format!(
                "When {name} has {}",
                if ends.is_empty() {
                    "ended".into()
                } else {
                    ends.join(" or ")
                }
            )
        }
        TriggerKind::Webhook => "When its address is called".into(),
        TriggerKind::Computer => {
            let goes = match own("computer", "event").as_str() {
                "offline" => "goes away",
                _ => "is there again",
            };
            format!(
                "When {} {goes}",
                computer(&own("computer", "environmentId"))
            )
        }
        TriggerKind::Usage => {
            let account = names.account(&own("usage", "connectionId"));
            let account = account.unwrap_or_else(|| "an account".into());
            format!("When {account} has room again")
        }
        TriggerKind::Watch => {
            let script = &start.watch.script;
            let line = match only_command(script) {
                Some(line) => line,
                None if script.trim().is_empty() => "a command",
                None => "its script",
            };
            format!("When {line} prints something new")
        }
    };
    // One held to days and hours says so.
    match start.hours {
        Some(hours) => format!("{says}, {}", hours_label(&hours)),
        None => says,
    }
}

/// The command a script is, or none where it is more than that.
fn only_command(script: &str) -> Option<&str> {
    let comment = |line: &str| line.starts_with('#') || line.starts_with("//");
    let lines = script.lines().map(str::trim);
    let mut lines = lines.filter(|line| !line.is_empty() && !comment(line));
    let only = lines.next()?;
    lines.next().is_none().then_some(only)
}

fn chat_event(event: &str) -> &'static str {
    match event {
        "completed" => "has finished",
        "failed" => "has failed",
        "stopped" => "was stopped",
        "question" => "asks something",
        _ => "",
    }
}

/// How long a Wait step waits, in words.
fn waits(wait: &WaitConfig) -> String {
    match wait.mode.as_str() {
        "for" => {
            let one = wait.unit.trim_end_matches('s');
            match wait.amount == 1. {
                true => format!("For 1 {one}"),
                false => format!("For {} {}", js::number(wait.amount), wait.unit),
            }
        }
        _ => "Until ".to_owned() + clock(&wait.until),
    }
}

/// What the step `node` says of itself on its card.
pub fn says(node: &Node, telling: &Telling) -> Vec<Part> {
    let names = telling.names;
    let text = |text: &str, missing| written(text, missing, telling);
    match node.kind.as_str() {
        "start" => vec![Part::Plain(starts(node, names).into())],
        "agent" => {
            let own: AgentConfig = config(node, "agent");
            vec![
                text(&own.prompt, "What should it do?"),
                Part::Who(choice_of(&own.choice, names)),
            ]
        }
        "message" => {
            let own: MessageConfig = config(node, "message");
            let to = format!("To {}", chat_of(&own.chat, telling));
            vec![
                Part::Small(to.into()),
                text(&own.text, "What should it say?"),
            ]
        }
        "read" => {
            let own: ReadConfig = config(node, "read");
            let what = match own.what {
                Reads::Reply => "Its last answer".to_owned(),
                Reads::Messages => format!("The last {}", plural(own.count, "message")),
                Reads::Chat => "The whole chat".to_owned(),
            };
            vec![Part::Plain(
                format!("{what} from {}", chat_of(&own.chat, telling)).into(),
            )]
        }
        "ask" => {
            let own: AskConfig = config(node, "ask");
            let choices = own
                .choices
                .iter()
                .filter(|choice| !choice.trim().is_empty());
            let choices: Vec<SharedString> = choices.map(|own| own.clone().into()).collect();
            let mut parts = vec![text(&own.question, "What do you want to know?")];
            if !choices.is_empty() {
                parts.push(Part::Pills(choices));
            }
            parts
        }
        "confirm" => {
            let own: ConfirmConfig = config(node, "confirm");
            vec![text(&own.question, "What should be confirmed?")]
        }
        "notify" => {
            let own: NotifyConfig = config(node, "notify");
            let lines = [own.title.trim(), own.text.trim()].into_iter();
            let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
            vec![text(&lines.join("\n"), "What should it tell you?")]
        }
        "condition" => {
            let own: ConditionConfig = config(node, "condition");
            let mut line = bits(own.left.trim(), telling);
            if line.is_empty() {
                line.push(Bit::Was("…".into()));
            }
            line.push(Bit::Text(format!(" {} ", test_says(&own.op)).into()));
            if !is_alone(&own.op) {
                match own.right.trim() {
                    "" => line.push(Bit::Was("…".into())),
                    // What it is compared with stands out, its values as they are anywhere.
                    right => line.extend(bits(right, telling).into_iter().map(|bit| match bit {
                        Bit::Text(text) => Bit::Was(text),
                        bit => bit,
                    })),
                }
            }
            vec![Part::Test(line)]
        }
        "loop" => {
            let own: LoopConfig = config(node, "loop");
            if own.items.trim().is_empty() {
                return vec![Part::Missing("What should it go through?")];
            }
            let mut line = vec![Bit::Text("In ".into())];
            line.extend(bits(own.items.trim(), telling));
            let how = if own.parallel {
                ", all at once"
            } else {
                ", one by one"
            };
            line.push(Bit::Text(how.into()));
            vec![Part::Test(line)]
        }
        "merge" => vec![Part::Plain("Goes on once every branch is here".into())],
        "wait" => {
            let own: WaitConfig = config(node, "wait");
            if own.mode != "for" && own.until.contains("{{") {
                let mut line = vec![Bit::Text("Until ".into())];
                line.extend(bits(own.until.trim(), telling));
                return vec![Part::Test(line)];
            }
            vec![Part::Plain(waits(&own).into())]
        }
        "set" => {
            let values = node.config.get("values").and_then(Value::as_array);
            let names = values
                .into_iter()
                .flatten()
                .filter_map(|value| value["name"].as_str());
            let names: Vec<String> = names.map(values::spoken).collect();
            match names.is_empty() {
                true => vec![Part::Missing("Which values?")],
                false => vec![Part::Plain(names.join(", ").into())],
            }
        }
        "command" => {
            let own: CommandConfig = config(node, "command");
            let lines: Vec<&str> = own.script.trim().lines().take(3).collect();
            let mut parts = match lines.is_empty() {
                true => vec![Part::Missing("What should it run?")],
                false => vec![Part::Code(lines.join("\n").into())],
            };
            let place = own
                .location
                .as_ref()
                .map(|place| place.environment_id.as_str());
            let place = place
                .filter(|id| !names.is_here(id))
                .and_then(|id| names.computer(id));
            parts.extend(place.map(|name| Part::Small(name.into())));
            parts
        }
        "screen" => {
            let own: ScreenConfig = config(node, "screen");
            let name = match own.screen_title.trim() {
                "" => "a screen".to_owned(),
                title => format!("“{title}”"),
            };
            vec![Part::Plain(format!("Makes {name}").into())]
        }
        "screenAction" => {
            let own: ScreenActionConfig = config(node, "screenAction");
            let screen = names.screen(&own.environment_id, &own.screen_id);
            let screen = screen.map_or_else(|| "a screen".into(), |name| format!("“{name}”"));
            match own.action.trim() {
                "" => vec![Part::Plain(format!("Presses a button of {screen}").into())],
                action => vec![Part::Plain(
                    format!("Presses {} of {screen}", values::spoken(action)).into(),
                )],
            }
        }
        "screenData" => {
            let own: ScreenDataConfig = config(node, "screenData");
            let screen = names.screen(&own.environment_id, &own.screen_id);
            let screen = screen.map_or_else(|| "a screen".into(), |name| format!("“{name}”"));
            let key = match own.key.trim() {
                "" => "a value".to_owned(),
                key => key.to_owned(),
            };
            vec![Part::Plain(match own.op.as_str() {
                "save" => format!("Keeps {key} in {screen}").into(),
                _ => format!("Reads {key} from {screen}").into(),
            })]
        }
        "workflow" => {
            let own: WorkflowConfig = config(node, "workflow");
            if own.kind == "dynamic" {
                let title = own.title.trim();
                let goal = if title.is_empty() {
                    own.goal.trim()
                } else {
                    title
                };
                return vec![
                    text(goal, "What is its goal?"),
                    Part::Who(choice_of(&own.choice, names)),
                ];
            }
            let name = names
                .workflow(&own.workflow_id)
                .filter(|_| !own.workflow_id.is_empty());
            vec![name.map_or(Part::Missing("Which one?"), |name| Part::Plain(name.into()))]
        }
        "end" => {
            let own: EndConfig = config(node, "end");
            let failed = own.status == "failed";
            vec![Part::Plain(
                if failed { "Failed" } else { "Completed" }.into(),
            )]
        }
        kind => vec![
            Part::Missing("Not known here"),
            Part::Small(kind.to_owned().into()),
        ],
    }
}

/// What came of a step in a run, in the place of what it does. None where that says as much.
pub fn came(
    node: &Node,
    step: &agent_studio_core::workflows::model::Activation,
    values: &values::Values,
    telling: &Telling,
) -> Option<Vec<Part>> {
    let output = step.output.as_ref();
    let text = values.output(output);
    let port = output
        .and_then(|output| output.port.as_deref())
        .unwrap_or_default();
    let shown = |text: &str| -> Option<Vec<Part>> {
        let text = text.trim();
        let bits = vec![Bit::Text(
            js::head(text, SHOWN).replace("\n\n", "\n").into(),
        )];
        (!text.is_empty()).then(|| vec![Part::Text(bits)])
    };
    match node.kind.as_str() {
        "start" => {
            let given = values
                .run
                .inputs
                .values()
                .filter(|value| !value.trim().is_empty());
            let given: Vec<&str> = given.map(|value| value.trim()).collect();
            shown(&given.join(", "))
        }
        "agent" => {
            let who = says(node, telling).pop();
            shown(&text).map(|parts| parts.into_iter().chain(who).collect())
        }
        "message" | "read" | "workflow" => shown(&text),
        "command" | "screenAction" => {
            let lines: Vec<&str> = text.trim_end().lines().collect();
            let last = lines[lines.len().saturating_sub(2)..].join("\n");
            (!last.trim().is_empty()).then(|| vec![Part::Code(last.into())])
        }
        "condition" => {
            let own: ConditionConfig = config(node, "condition");
            let render = |text: &str| {
                let found =
                    agent_studio_core::workflows::templates::render(text, |path| values.at(path));
                js::first_line(found.trim_end()).to_owned()
            };
            let or = |text: String| {
                if text.is_empty() {
                    "Nothing".to_owned()
                } else {
                    text
                }
            };
            let mut line = vec![
                Bit::Was(or(render(&own.left)).into()),
                Bit::Text(format!(" {} ", test_says(&own.op)).into()),
            ];
            if !is_alone(&own.op) {
                line.push(Bit::Was(render(&own.right).into()));
            }
            Some(vec![Part::Test(line)])
        }
        "ask" => (!text.is_empty()).then(|| vec![Part::Test(vec![Bit::Was(text.into())])]),
        "confirm" => {
            let own: ConfirmConfig = config(node, "confirm");
            let said = match port {
                "rejected" => own.reject,
                _ => own.approve,
            };
            Some(vec![Part::Test(vec![Bit::Was(said.into())])])
        }
        "loop" => {
            let count = step.repeats.as_ref()?.items.len();
            let says = format!("{count} {}", if count == 1 { "entry" } else { "entries" });
            Some(vec![Part::Plain(says.into())])
        }
        _ => None,
    }
}

/// Who started a run, in a word.
pub fn started_by(kind: &str) -> &'static str {
    match kind {
        "manual" => "You",
        "schedule" => "The clock",
        "chat" => "A chat",
        "workflow" => "A workflow",
        "webhook" => "A web call",
        "computer" => "A computer",
        "usage" => "A limit",
        "watch" => "A command",
        _ => "By itself",
    }
}

// ---------- drawn ----------
/// A value as a small mark in its step's color.
pub fn mark(value: &Named) -> El {
    el("i.w-val")
        .class(value.family.class())
        .class_if(value.gone, "gone")
        .title(format!("{}: {}", value.from, value.name))
        .child(value.name.clone())
}

pub fn drawn(bits: &[Bit]) -> Vec<Child> {
    let bits = bits.iter().map(|bit| -> Child {
        match bit {
            Bit::Text(text) => text.clone().into(),
            // On a card it says no more as the pointer rests on it: the card is what is pressed.
            Bit::Value(value) => el("i.w-val")
                .class(value.family.class())
                .class_if(value.gone, "gone")
                .child(value.name.clone())
                .into(),
            Bit::Was(text) => el("b").child(text.clone()).into(),
        }
    });
    bits.collect()
}

pub fn who(who: &Who) -> El {
    let mark = ModelMark::of(who.provider, &who.model);
    let folder = who.folder.iter().flat_map(|(chosen, name)| -> [Child; 2] {
        [
            folder_icon(chosen.as_ref(), 13.).into(),
            el("span").child(name.clone()).into(),
        ]
    });
    el("span.w-who")
        .child(print(&mark, 15., None))
        .child(el("span").child(who.model.clone()))
        .children(folder)
}

impl Part {
    pub fn draw(&self) -> El {
        match self {
            Self::Text(bits) => el("p.w-text").children(drawn(bits)),
            Self::Missing(asks) => el("p.w-text").child(el("em").child(*asks)),
            Self::Plain(text) => el("p").child(text.clone()),
            Self::Test(bits) => el("p.w-test").children(drawn(bits)),
            // Each of its lines ends with the card's edge.
            Self::Code(code) => {
                let lines = code.lines().map(|line| el("span").child(line.to_owned()));
                el("pre.w-code").children(lines)
            }
            Self::Small(text) => el("small").child(text.clone()),
            Self::Pills(all) => {
                el("span.w-pills").children(all.iter().map(|own| el("i").child(own.clone())))
            }
            Self::Who(own) => who(own),
            Self::Goal(text) => el("p.w-goal").children(rich(text)),
        }
    }
}

/// What a chat a step is about says in a run's card while it works.
pub fn doing(chat: Option<&str>, chats: &dyn Chats) -> Option<Part> {
    let doing = chats.doing(chat?)?;
    Some(Part::Small(doing))
}
