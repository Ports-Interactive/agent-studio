//! A step's settings as its fields read and change them, and the settings several kinds of step have:
//! the agent that does it, the chat it writes to or reads, a screen and named values.
use super::fields::{entry, providers, remove, text};
use crate::{
    look::HasLook,
    model::{Provider, names::reasoning_name, next::PERSISTENT},
    ui::Choice,
    workflows::{
        form::{self, Last, group, line, named, pick, row, template},
        page::Editor,
        pickers, preferences,
        steps::settings,
    },
};
use agent_studio_core::{sends::places::Place, workflows::model::WORKFLOW_ACCOUNT};
use gpui_kit::{AnyElement, App, Entity, IntoElement, ParentElement, SharedString, Window};
use serde_json::{Map, Value};
use std::{collections::HashSet, rc::Rc};

type Config = Map<String, Value>;

/// The step whose settings show, with everything it leaves out filled in.
#[derive(Clone)]
pub struct Step {
    pub editor: Entity<Editor>,
    pub id: SharedString,
    pub kind: SharedString,
    pub config: Rc<Config>,
    /// The keys the workflow's steps have, which a text may name.
    pub known: Rc<HashSet<String>>,
    /// The text the keyboard was in last.
    pub last: Last,
}

/// A chat named by a value rather than chosen.
const FROM_VALUE: &str = "from-value";
const TRIGGERING: &str = "{{trigger.json.conversationId}}";

/// The place in a step's settings, or none.
pub fn place_of(value: Option<&Value>) -> Option<Place> {
    serde_json::from_value(value?.clone()).ok()
}

fn environment_of(place: &Place) -> SharedString {
    let own = place.execution_environment_id.as_ref();
    own.unwrap_or(&place.environment_id).clone().into()
}

fn written(place: &Place) -> Value {
    serde_json::to_value(place).unwrap_or_default()
}

impl Step {
    pub fn field_id(&self, field: &str) -> SharedString {
        format!("step/{}/{field}", self.id).into()
    }

    pub fn value(&self, field: &str) -> &Value {
        self.config.get(field).unwrap_or(&Value::Null)
    }

    pub fn text(&self, field: &str) -> SharedString {
        text(self.value(field))
    }

    pub fn is_on(&self, field: &str) -> bool {
        self.value(field).as_bool().unwrap_or_default()
    }

    /// Changes the settings as they are now, everything left out filled in.
    pub fn change(&self, change: impl FnOnce(&mut Config), cx: &mut App) {
        let kind = self.kind.clone();
        self.editor.update(cx, |editor, cx| {
            let fills = |node: &mut agent_studio_core::workflows::model::Node| {
                let mut config = settings(&kind, &node.config);
                change(&mut config);
                node.config = config;
            };
            editor.change_step(&self.id, fills, cx);
        });
    }

    pub fn set(&self, field: &str, value: impl Into<Value>, cx: &mut App) {
        let value = value.into();
        self.change(|config| _ = config.insert(field.to_owned(), value), cx);
    }

    /// Hears what a field of the step comes to hold.
    pub fn sets(
        &self,
        field: &'static str,
    ) -> impl Fn(&SharedString, &mut Window, &mut App) + 'static {
        let step = self.clone();
        move |value, _, cx| step.set(field, value.to_string(), cx)
    }

    /// A text of the step, whose values are colored.
    pub fn template(
        &self,
        field: &str,
        label: &str,
        value: impl Into<SharedString>,
    ) -> form::Template {
        template(
            self.field_id(field),
            label.to_owned(),
            value,
            &self.known,
            &self.last,
        )
    }

    /// The text setting `field`, `rows` lines high at least, under its name.
    pub fn writes(
        &self,
        label: &'static str,
        field: &'static str,
        rows: usize,
        placeholder: &'static str,
        cx: &App,
    ) -> AnyElement {
        let control = self
            .template(field, label, self.text(field))
            .rows(rows)
            .placeholder(placeholder)
            .on_type(self.sets(field));
        named(label, control, cx).into_any_element()
    }

    pub fn toggle(&self, label: &'static str, field: &'static str, cx: &App) -> AnyElement {
        let step = self.clone();
        let set = move |on: bool, _: &mut Window, cx: &mut App| step.set(field, on, cx);
        form::toggle(
            self.field_id(field),
            label,
            self.is_on(field),
            set,
            &cx.look(),
        )
        .into_any_element()
    }

    pub fn picks(
        &self,
        label: &'static str,
        field: &'static str,
        options: Vec<Choice>,
        cx: &App,
    ) -> AnyElement {
        let id = self.field_id(field);
        let control = pick(id, label, options, self.text(field), self.sets(field));
        named(label, control, cx).into_any_element()
    }

    /// Where an agent works, and which one: its computer and folder, account, model and reasoning.
    pub fn agent(&self, cx: &mut App) -> Vec<AnyElement> {
        let here = pickers::here(cx);
        let place = place_of(self.config.get("location"));
        let environment = place.as_ref().map_or(here.clone(), environment_of);
        let provider = Provider::of(&self.text("provider")).unwrap_or(Provider::Claude);
        let account = self.text("connectionId");
        let own = if account == WORKFLOW_ACCOUNT {
            ""
        } else {
            &*account
        };
        let models = pickers::models(provider, own, cx);
        let model = self.text("model");
        let chosen = models.iter().find(|known| known.id == model).cloned();

        let step = self.clone();
        let moves = move |id: &SharedString, _: &mut Window, cx: &mut App| {
            let target = pickers::place_on(id, cx).filter(|_| !id.is_empty());
            if target.is_none() && !id.is_empty() {
                return;
            }
            step.change(
                |config| {
                    let kept = place_of(config.get("location")).map(|place| place.path);
                    match target {
                        Some(target) => {
                            let path = kept.unwrap_or_default();
                            config.insert("location".into(), written(&Place { path, ..target }));
                        }
                        None => _ = config.remove("location"),
                    }
                    config.insert("connectionId".into(), "".into());
                },
                cx,
            );
        };
        let computer = pick(
            self.field_id("computer"),
            "Computer",
            pickers::computers_or("The computer that runs it", cx),
            place.as_ref().map(environment_of).unwrap_or_default(),
            moves,
        );
        let step = self.clone();
        let folder = line(
            self.field_id("folder"),
            "Folder",
            place
                .as_ref()
                .map(|place| place.path.clone())
                .unwrap_or_default(),
        )
        .placeholder("Standalone")
        .offers(pickers::folders(&environment, cx))
        .on_type(move |path, _, cx| {
            let here = pickers::here(cx);
            let standalone = pickers::place_on(&here, cx);
            step.change(
                |config| {
                    let target = place_of(config.get("location")).or(standalone);
                    if let Some(target) = target {
                        let path = path.to_string();
                        config.insert("location".into(), written(&Place { path, ..target }));
                    }
                },
                cx,
            );
        });

        let step = self.clone();
        let agents = pick(
            self.field_id("provider"),
            "Agent",
            providers(),
            provider.id(),
            move |id, _, cx| {
                let Some(provider) = Provider::of(id) else {
                    return;
                };
                let last = preferences::agent(Some(provider), cx);
                step.choose_agent(
                    vec![
                        ("provider", Some(provider.id().into())),
                        ("connectionId", Some("".into())),
                        ("model", Some(last.model.to_string().into())),
                        ("reasoning", Some(last.reasoning.to_string().into())),
                        ("persistent", None),
                    ],
                    cx,
                );
            },
        );
        let mut accounts = vec![
            Choice::new("", "Least used"),
            Choice::new(WORKFLOW_ACCOUNT, "Same as workflow chat"),
        ];
        accounts.extend(pickers::accounts(provider, &environment, cx));
        let step = self.clone();
        let accounts = pick(
            self.field_id("connectionId"),
            "Account",
            accounts,
            account,
            move |id, _, cx| {
                step.choose_agent(vec![("connectionId", Some(id.to_string().into()))], cx);
            },
        );

        let can_persist = self.kind == "agent" && provider == Provider::Codex;
        let persists = can_persist && self.is_on("persistent");
        let options = models
            .iter()
            .map(|model| Choice::new(model.id.clone(), model.name.clone()));
        let (step, known) = (self.clone(), models.clone());
        let picks_model = pick(
            self.field_id("model"),
            "Model",
            options.collect(),
            model,
            move |id, _, cx| {
                let next = known.iter().find(|model| model.id == *id);
                let levels = next
                    .map(|next| next.reasoning_levels.clone())
                    .unwrap_or_default();
                let now = step.text("reasoning");
                let reasoning = match levels.contains(&now) {
                    true => now,
                    false => preferences::highest(&levels),
                };
                let mut chosen = vec![
                    ("model", Some(id.to_string().into())),
                    ("reasoning", Some(reasoning.to_string().into())),
                ];
                if !next.is_some_and(|next| next.persistent) {
                    chosen.push(("persistent", None));
                }
                step.choose_agent(chosen, cx);
            },
        );
        let usual = || ["low", "medium", "high"].map(SharedString::from).to_vec();
        let levels = chosen.as_ref().map(|model| model.reasoning_levels.clone());
        let levels = levels.unwrap_or_else(usual);
        let mut stops = vec![Choice::new("", reasoning_name(""))];
        stops.extend(
            levels
                .iter()
                .map(|level| Choice::new(level.clone(), reasoning_name(level))),
        );
        if persists || can_persist && chosen.is_some_and(|model| model.persistent) {
            stops.push(Choice::new(PERSISTENT, "Persistent"));
        }
        let level = if persists {
            PERSISTENT.into()
        } else {
            self.text("reasoning")
        };
        let step = self.clone();
        let reasoning = pick(
            self.field_id("reasoning"),
            "Reasoning",
            stops,
            level,
            move |level, _, cx| {
                let chosen = match level == PERSISTENT {
                    true => vec![("persistent", Some(true.into()))],
                    false => vec![
                        ("reasoning", Some(level.to_string().into())),
                        ("persistent", None),
                    ],
                };
                step.choose_agent(chosen, cx);
            },
        );
        vec![
            named("Computer", computer, cx).into_any_element(),
            named("Folder", folder, cx).into_any_element(),
            row([
                named("Agent", agents, cx).into_any_element(),
                named("Account", accounts, cx).into_any_element(),
            ])
            .into_any_element(),
            row([
                named("Model", picks_model, cx).into_any_element(),
                named("Reasoning", reasoning, cx).into_any_element(),
            ])
            .into_any_element(),
        ]
    }

    /// The agent chosen here is the one new steps start with.
    fn choose_agent(&self, chosen: Vec<(&str, Option<Value>)>, cx: &mut App) {
        let mut agent = None;
        self.change(
            |config| {
                for (field, value) in chosen {
                    match value {
                        Some(value) => _ = config.insert(field.to_owned(), value),
                        None => _ = config.remove(field),
                    }
                }
                agent = Some(config.clone());
            },
            cx,
        );
        let Some(agent) = agent else { return };
        let of = |field: &str| agent.get(field).cloned().unwrap_or_else(|| "".into());
        let provider = Provider::of(of("provider").as_str().unwrap_or_default());
        let kept = serde_json::json!({
            "connectionId": of("connectionId"), "model": of("model"), "reasoning": of("reasoning"),
        });
        preferences::keep(provider.unwrap_or(Provider::Claude), kept, true, cx);
    }

    /// The chat a step writes to or reads: an earlier step's, or a chosen one.
    pub fn target(&self, cx: &App) -> Vec<AnyElement> {
        let named_by_value = self.text("conversationId").contains("{{");
        let is_chat = self.text("target") == "chat";
        let which = self.picks(
            "Chat",
            "target",
            form::choices([("step", "An earlier step’s chat"), ("chat", "A chat")]),
            cx,
        );
        let step = self.clone();
        let what = if is_chat {
            let mut chats = vec![Choice::new(FROM_VALUE, "From a value")];
            chats.extend(pickers::chats(cx));
            let chosen = match named_by_value {
                true => FROM_VALUE.into(),
                false => self.text("conversationId"),
            };
            let chats = pick(
                self.field_id("which"),
                "Which chat",
                chats,
                chosen,
                move |id, _, cx| {
                    let chat = if id == FROM_VALUE { TRIGGERING } else { id };
                    step.set("conversationId", chat, cx);
                },
            );
            named("Which", chats.placeholder("Choose a chat"), cx)
        } else {
            let steps = self.steps(cx);
            let steps = pick(
                self.field_id("step"),
                "Step",
                steps,
                self.text("step"),
                self.sets("step"),
            );
            named("Step", steps.placeholder("Choose a step"), cx)
        };
        let mut fields = vec![row([which, what.into_any_element()]).into_any_element()];
        if is_chat && named_by_value {
            fields.push(self.writes("Chat id", "conversationId", 1, TRIGGERING, cx));
        }
        fields
    }

    /// The other steps that have a chat.
    fn steps(&self, cx: &App) -> Vec<Choice> {
        let editor = self.editor.read(cx);
        let nodes = editor.draft().map(|draft| draft.graph.nodes.as_slice());
        let nodes = nodes.unwrap_or_default().iter();
        let others = nodes
            .filter(|node| self.id != node.id && matches!(node.kind.as_str(), "agent" | "screen"));
        others
            .map(|node| {
                let name = if node.title.is_empty() {
                    &node.key
                } else {
                    &node.title
                };
                Choice::new(node.key.clone(), name.clone())
            })
            .collect()
    }

    /// The computer and the screen of it a step works with.
    pub fn screen(&self, cx: &App) -> Vec<AnyElement> {
        let environment = self.text("environmentId");
        let step = self.clone();
        let computers = pick(
            self.field_id("environmentId"),
            "Computer",
            pickers::computers(cx),
            environment.clone(),
            move |id, _, cx| {
                step.change(
                    |config| {
                        config.insert("environmentId".into(), id.to_string().into());
                        config.insert("screenId".into(), "".into());
                    },
                    cx,
                );
            },
        );
        let screens = pick(
            self.field_id("screenId"),
            "Screen",
            pickers::screens(&environment, cx),
            self.text("screenId"),
            self.sets("screenId"),
        )
        .placeholder("Choose a screen")
        .empty("No screens on this computer");
        vec![
            named("Computer", computers.placeholder("Choose a computer"), cx).into_any_element(),
            named("Screen", screens, cx).into_any_element(),
        ]
    }

    /// Named values, each under its name with all of the width (`pairsEditor`).
    pub fn pairs(
        &self,
        label: &'static str,
        field: &'static str,
        key_label: &'static str,
        cx: &App,
    ) -> AnyElement {
        let pairs = self.value(field).as_object().cloned().unwrap_or_default();
        let entries = pairs.iter().map(|(key, value)| {
            let id = self.field_id(&format!("{field}/{key}"));
            let (step, was) = (self.clone(), key.clone());
            let name = line(format!("{id}/name"), key_label, key.clone())
                .placeholder(key_label)
                .code()
                .on_leave(move |name, _, cx| step.rename(field, &was, name, cx));
            let (step, gone) = (self.clone(), key.clone());
            let removes = remove(format!("{id}/remove"), key, move |cx| {
                step.change_pairs(field, |pairs| _ = pairs.remove(&gone), cx);
            });
            let (step, named) = (self.clone(), key.clone());
            let value = self
                .template(
                    &format!("{field}/{key}/value"),
                    &format!("Value of {key}"),
                    text(value),
                )
                .placeholder("Value")
                .on_type(move |typed, _, cx| {
                    let typed = typed.to_string();
                    step.change_pairs(
                        field,
                        |pairs| _ = pairs.insert(named.clone(), typed.into()),
                        cx,
                    );
                });
            entry(vec![name.into_any_element(), removes], value, cx)
        });
        let entries: Vec<AnyElement> = entries.collect();
        let step = self.clone();
        let add = form::add(
            self.field_id(&format!("{field}/add")),
            "Add",
            move |_, cx| {
                step.change_pairs(
                    field,
                    |pairs| {
                        let mut names = (2..).map(|n| format!("name{n}"));
                        let first = "name".to_owned();
                        let name = match pairs.contains_key(&first) {
                            true => names.find(|name| !pairs.contains_key(name)),
                            false => Some(first),
                        };
                        pairs.insert(name.unwrap_or_default(), "".into());
                    },
                    cx,
                );
            },
        );
        group(label).children(entries).child(add).into_any_element()
    }

    fn change_pairs(&self, field: &str, change: impl FnOnce(&mut Config), cx: &mut App) {
        self.change(
            |config| {
                let pairs = config
                    .entry(field.to_owned())
                    .or_insert_with(|| Map::new().into());
                if let Some(pairs) = pairs.as_object_mut() {
                    change(pairs);
                }
            },
            cx,
        );
    }

    /// Calls a pair otherwise, in its place among the others; one without a name goes.
    fn rename(&self, field: &str, was: &str, name: &str, cx: &mut App) {
        self.change_pairs(
            field,
            |pairs| {
                let before = std::mem::take(pairs);
                let named = before.into_iter().map(|(key, value)| match key == was {
                    true => (name.to_owned(), value),
                    false => (key, value),
                });
                pairs.extend(named.filter(|(key, _)| !key.is_empty()));
            },
            cx,
        );
    }
}
