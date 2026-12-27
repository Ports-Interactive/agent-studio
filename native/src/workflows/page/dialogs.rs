//! The dialogs of workflows: what a new one is to do, what a run is asked for as it starts, and what asks
//! before a run stops or something is deleted.
use super::Editor;
use crate::{
    kit::{
        Child, Choice, El, area, cancel, danger, dialog, el, field, go, icon, open_dialog, opt,
        pick, shut_dialog, switch, tabs,
    },
    model::HasModel,
    sidebar,
    workflows::{
        self,
        beside::driver_fields,
        changes::StartRun,
        convert, convertible, going,
        graph::values,
        preferences,
        presets::Preset,
        steps::{settings, trigger_name},
    },
};
use agent_studio_core::workflows::model::{
    CommandKind, Definition, DriverChoice, Node, TriggerKind, trigger_of,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    KeyDownEvent, Render, SharedString, Subscription, Window,
    base::input::{InputState, TextareaState},
};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

// ---------- what asks before something ends ----------
/// What is about to end.
#[derive(Clone, Debug)]
pub enum Doomed {
    /// A run that goes on, whose replies stop too.
    Stops,
    /// A run and its history, with the chats it started.
    Run { chats: Vec<SharedString> },
    /// A workflow, whose runs stay, with its assistant's chat.
    Workflow { chat: Option<SharedString> },
}

const ENDS: &str = "flow-ends";

struct Ends {
    id: SharedString,
    title: SharedString,
    doomed: Doomed,
    /// The workflow in whose place the run shows, which shows again once that is gone.
    workflow: Option<SharedString>,
    /// Its chats go with it, unless the user keeps them.
    with_chats: bool,
    busy: bool,
    error: Option<SharedString>,
}

/// Asks before `id`, called `title`, ends as `doomed` says.
pub fn ask(
    id: SharedString,
    title: SharedString,
    doomed: Doomed,
    workflow: Option<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| Ends {
        id,
        title,
        doomed,
        workflow,
        with_chats: true,
        busy: false,
        error: None,
    });
    open_dialog(ENDS, view, window, cx);
}

impl Ends {
    fn chats(&self) -> Vec<SharedString> {
        match &self.doomed {
            Doomed::Stops => Vec::new(),
            Doomed::Run { chats } => chats.clone(),
            Doomed::Workflow { chat } => chat.iter().cloned().collect(),
        }
    }

    fn act(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (id, stops) = (self.id.clone(), matches!(self.doomed, Doomed::Stops));
        // Its chats leave the lists with it.
        let running = workflows::running(cx).into_iter().find(|run| run.id == id);
        let mut ends = running.map(|run| run.chats).unwrap_or_default();
        ends.push(id.clone());
        sidebar::acts_on(&ends, cx);
        let flows = cx.model().flows.clone();
        let done = flows.update(cx, |flows, cx| match stops {
            true => flows.command(&id, CommandKind::Stop, None, None, cx),
            false => flows.remove(&id, cx),
        });
        let chats = if self.with_chats {
            self.chats()
        } else {
            Vec::new()
        };
        let workflow = self.workflow.clone();
        cx.spawn(async move |dialog, cx| {
            if let Err(error) = done.await {
                let _ = dialog.update(cx, |dialog, cx| {
                    dialog.busy = false;
                    dialog.error = Some(error.into());
                    cx.notify();
                });
                return;
            }
            // The page of what is gone may be gone by now.
            cx.update(|cx| {
                shut_dialog(ENDS, cx);
                if stops {
                    return;
                }
                going::closed(&id, workflow.as_ref(), cx);
                if !chats.is_empty() {
                    sidebar::delete_chats(&chats, cx);
                }
            });
        })
        .detach();
    }
}

impl Render for Ends {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, text, yes) = match &self.doomed {
            Doomed::Stops => (
                "Stop this run?".to_owned(),
                "Replies it runs stop too.",
                "Stop",
            ),
            Doomed::Run { .. } if self.workflow.is_none() => (
                format!("Delete “{}”?", self.title),
                "What it did goes with it.",
                "Delete",
            ),
            Doomed::Run { .. } => (
                "Delete this run?".to_owned(),
                "What it did goes with it.",
                "Delete",
            ),
            Doomed::Workflow { .. } => (
                format!("Delete “{}”?", self.title),
                "Its runs and their chats stay.",
                "Delete",
            ),
        };
        let chats = self.chats().len();
        let also = match &self.doomed {
            Doomed::Run { .. } if chats == 1 => Some("Its chat too".to_owned()),
            Doomed::Run { .. } if chats > 1 => Some(format!("Its {chats} chats too")),
            Doomed::Workflow { chat: Some(_) } => Some("The chat that makes it too".to_owned()),
            _ => None,
        };
        let this = cx.entity();
        let also = also.map(|also| {
            let this = this.clone();
            switch(also, None, self.with_chats, !self.busy, move |on, _, cx| {
                this.update(cx, |own, cx| {
                    own.with_chats = on;
                    cx.notify();
                });
            })
        });
        let close = |_: &mut Window, cx: &mut App| shut_dialog(ENDS, cx);
        let yes = go(yes)
            .key("ends/yes")
            .class("danger")
            .disabled(self.busy)
            .press(move |_, _, cx| this.update(cx, |own, cx| own.act(cx)));
        dialog(ENDS, title)
            .size("small")
            .busy(self.busy)
            .on_close(close)
            .child(el("p").child(text))
            .children(also)
            .children(self.error.clone().map(danger))
            .foot(cancel("Cancel", close).key("ends/no"))
            .foot(yes)
            .draw(window, cx)
    }
}

// ---------- what a run is asked for ----------
const RUN: &str = "flow-run";

/// What a start asks for, as the user fills it in.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Input {
    name: String,
    label: String,
    default: String,
    multiline: bool,
}

enum Written {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
}

struct Starts {
    editor: Entity<Editor>,
    definition: Arc<Definition>,
    trigger: String,
    fields: Vec<(Input, Written)>,
    /// Where it runs, where the user chose that here.
    driver: DriverChoice,
    busy: bool,
    error: Option<SharedString>,
}

fn starts(definition: &Definition) -> impl Iterator<Item = &Node> {
    definition
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind == "start")
}

fn inputs_of(node: &Node) -> Vec<Input> {
    let settings = settings("start", &node.config);
    let inputs = settings.get("inputs").cloned().unwrap_or_default();
    serde_json::from_value(inputs).unwrap_or_default()
}

/// The start a run by hand begins at unless another is chosen.
fn first(definition: &Definition) -> Option<&Node> {
    let manual = starts(definition).find(|node| trigger_of(node) == TriggerKind::Manual);
    manual.or_else(|| starts(definition).next())
}

/// Starts a run by hand, once what it asks for was answered.
pub fn run(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) {
    let Some(definition) = editor.read(cx).draft().cloned() else {
        return;
    };
    let asks = first(&definition).is_some_and(|node| !inputs_of(node).is_empty());
    let several = starts(&definition)
        .filter(|node| trigger_of(node) == TriggerKind::Manual)
        .count()
        > 1;
    if !asks && !several {
        let started = editor.update(cx, |editor, cx| editor.start(StartRun::default(), cx));
        cx.spawn(async move |cx| {
            if let Err(error) = started.await {
                cx.update(|cx| crate::kit::tell(error, cx));
            }
        })
        .detach();
        return;
    }
    let editor = editor.clone();
    let view = cx.new(|cx| {
        let driver = editor.read(cx).driver(cx);
        let trigger = first(&definition)
            .map(|node| node.id.clone())
            .unwrap_or_default();
        let mut own = Starts {
            editor,
            definition,
            trigger,
            fields: Vec::new(),
            driver,
            busy: false,
            error: None,
        };
        own.ask(window, cx);
        own
    });
    open_dialog(RUN, view, window, cx);
}

impl Starts {
    /// Has a field for each question of the start that is chosen.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut nodes = starts(&self.definition);
        let inputs = nodes.find(|node| node.id == self.trigger).map(inputs_of);
        let fields = inputs.unwrap_or_default().into_iter().map(|input| {
            let first = SharedString::from(input.default.clone());
            let written = match input.multiline {
                true => Written::Lines(cx.new(|cx| {
                    let mut state = TextareaState::new(window, cx);
                    state.set_value(first, window, cx);
                    state
                })),
                false => Written::Line(cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    state.set_value(first, window, cx);
                    state
                })),
            };
            (input, written)
        });
        self.fields = fields.collect();
        cx.notify();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let inputs: BTreeMap<String, String> = self
            .fields
            .iter()
            .map(|(input, written)| {
                let text = match written {
                    Written::Line(state) => state.read(cx).value(),
                    Written::Lines(state) => state.read(cx).value(),
                };
                (input.name.clone(), text.to_string())
            })
            .collect();
        let start = StartRun {
            workflow: SharedString::default(),
            inputs,
            driver: Some(self.driver.clone()),
            trigger: Some(self.trigger.clone()),
        };
        let started = self.editor.update(cx, |editor, cx| editor.start(start, cx));
        cx.spawn(async move |dialog, cx| {
            let started = started.await;
            let _ = dialog.update(cx, |dialog, cx| match started {
                Ok(_) => shut_dialog(RUN, cx),
                Err(error) => {
                    dialog.busy = false;
                    dialog.error = Some(error.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn question(&self, at: usize, cx: &mut Context<Self>) -> El {
        let (input, written) = &self.fields[at];
        let label = match input.label.trim() {
            "" => values::spoken(&input.name),
            label => label.to_owned(),
        };
        let this = cx.entity();
        let own = match written {
            Written::Line(state) => {
                field(state, label.clone()).on_key_down(move |event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "enter" {
                        cx.stop_propagation();
                        this.update(cx, |own, cx| own.start(cx));
                    }
                })
            }
            Written::Lines(state) => area(state, label.clone(), 3),
        };
        let name = SharedString::from(input.name.clone());
        el("label.f")
            .key(name)
            .child(el("span").child(label))
            .child(own)
    }
}

impl Render for Starts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| shut_dialog(RUN, cx);
        let this = cx.entity();
        let list: Vec<Choice<String>> = starts(&self.definition)
            .map(|node| {
                Choice::new(node.id.clone(), node.name().to_owned())
                    .note(trigger_name(trigger_of(node)))
            })
            .collect();
        let own = this.clone();
        let at = (list.len() > 1).then(|| {
            let picks = pick(
                "Start at",
                self.trigger.clone(),
                list,
                move |id, window, cx| {
                    own.update(cx, |own, cx| {
                        own.trigger = id;
                        own.ask(window, cx);
                    });
                },
            );
            opt("Starts at", None, vec![picks.draw().into()]).key("at")
        });
        let fields: Vec<El> = (0..self.fields.len())
            .map(|at| self.question(at, cx))
            .collect();
        let own = this.clone();
        let places = driver_fields(&self.driver, cx, move |to, cx| {
            own.update(cx, |own, cx| {
                own.driver = to;
                cx.notify();
            });
        });
        let focus = self.fields.first().map(|(_, written)| match written {
            Written::Line(state) => state.focus_handle(cx),
            Written::Lines(state) => state.focus_handle(cx),
        });
        let yes = go("")
            .key("run/yes")
            .says("Run")
            .disabled(self.busy || self.driver.preferred.is_empty())
            .child(icon("play", 14.))
            .child("Run")
            .press(move |_, _, cx| this.update(cx, |own, cx| own.start(cx)));
        let whole = dialog(RUN, format!("Run “{}”", self.definition.name))
            .size("small")
            .busy(self.busy)
            .on_close(close)
            .children(at)
            .children(fields)
            .children(places)
            .children(self.error.clone().map(danger))
            .foot(cancel("Cancel", close).key("run/no"))
            .foot(yes);
        let whole = match &focus {
            Some(focus) => whole.first(focus),
            None => whole,
        };
        whole.draw(window, cx)
    }
}

// ---------- a new one ----------
const NEW: &str = "flow-new";

struct Making {
    /// The chat it is made of, or none for one that is new.
    chat: Option<SharedString>,
    can_pursue: bool,
    dynamic: bool,
    name: Entity<InputState>,
    text: Entity<TextareaState>,
    _hears: [Subscription; 2],
}

/// Asks what a new workflow is to do, or what one made of `chat` is called.
pub fn make(chat: Option<SharedString>, window: &mut Window, cx: &mut App) {
    let can = chat.as_ref().map(|chat| convertible(chat, cx));
    let can_pursue = match can {
        None => true,
        Some(Some(can)) if !can.busy => can.dynamic,
        Some(_) => return,
    };
    let title = chat
        .as_ref()
        .and_then(|chat| Some(cx.model().workspace.read(cx).row(chat)?.title.clone()));
    let dynamic = chat.is_none() && preferences::starts_dynamic(cx);
    let view = cx.new(|cx| {
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(title.unwrap_or_default(), window, cx);
            state
        });
        let text = cx.new(|cx| TextareaState::new(window, cx));
        Making {
            chat,
            can_pursue,
            dynamic,
            _hears: [
                cx.observe(&name, |_, _, cx| cx.notify()),
                cx.observe(&text, |_, _, cx| cx.notify()),
            ],
            name,
            text,
        }
    });
    open_dialog(NEW, view, window, cx);
}

impl Making {
    fn written(&self, cx: &App) -> SharedString {
        let text = match self.chat {
            Some(_) => self.name.read(cx).value(),
            None => self.text.read(cx).value(),
        };
        text.trim().to_owned().into()
    }

    fn make(&self, cx: &mut App) {
        let written = self.written(cx);
        if written.is_empty() {
            return;
        }
        shut_dialog(NEW, cx);
        match &self.chat {
            Some(chat) => convert(chat, &written, self.dynamic, cx),
            None => going::make(&written, self.dynamic, cx),
        }
    }
}

impl Render for Making {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| shut_dialog(NEW, cx);
        let this = cx.entity();
        let list = vec![
            (false, "The same steps each time".into(), None),
            (true, "A goal".into(), None),
        ];
        let kinds = self.can_pursue.then(|| {
            let this = this.clone();
            tabs("Kind", &self.dynamic, list, move |dynamic, _, cx| {
                this.update(cx, |own, cx| {
                    own.dynamic = dynamic;
                    cx.notify();
                });
            })
            .class("evenly")
        });
        let label = match (&self.chat, self.dynamic) {
            (Some(_), _) => "Name",
            (None, true) => "What is the goal?",
            (None, false) => "What should it do?",
        };
        let enters = this.clone();
        let (own, focus): (Child, _) = match self.chat {
            Some(_) => {
                let own =
                    field(&self.name, label).on_key_down(move |event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "enter" {
                            cx.stop_propagation();
                            enters.update(cx, |own, cx| own.make(cx));
                        }
                    });
                (own.into(), self.name.focus_handle(cx))
            }
            None => (
                area(&self.text, label, 3).into(),
                self.text.focus_handle(cx),
            ),
        };
        // One that is ready is made at once.
        let ready = (self.chat.is_none() && !self.dynamic).then(|| {
            let ready = Preset::ALL.map(|preset| {
                el("button.quiet.w-more")
                    .key(preset.name())
                    .child(icon(preset.icon(), 13.))
                    .child(preset.name())
                    .press(move |_, _, cx| {
                        shut_dialog(NEW, cx);
                        going::start_preset(preset, cx).detach();
                    })
            });
            el("div.w-ready")
                .child(el("small").child("Ready made"))
                .children(ready)
        });
        let title = match self.chat {
            Some(_) => "Make a workflow of this chat",
            None => "New workflow",
        };
        let yes = go("Make it")
            .key("make/yes")
            .disabled(self.written(cx).is_empty())
            .press(move |_, _, cx| this.update(cx, |own, cx| own.make(cx)));
        dialog(NEW, title)
            .size("small")
            .first(&focus)
            .on_close(close)
            .children(kinds)
            .child(el("label.f").child(el("span").child(label)).child(own))
            .children(ready)
            .foot(cancel("Cancel", close).key("make/no"))
            .foot(yes)
            .draw(window, cx)
    }
}
