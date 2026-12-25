//! A step as the panel sets it up: what it is set to with everything it leaves out filled in, how that is
//! changed, and what several kinds of step choose: a place, a chat, a screen and named values.
use super::{
    Side,
    parts::{self, Drops, line_left, rows},
    say::say,
};
use crate::{
    kit::{Child, Choice, El, el, field, item, menu, opt, pick, switch},
    model::folder_icons,
    workflows::{form::follows::Hears, graph::values, page::Editor, pickers, steps::settings},
};
use agent_studio_core::{
    sends::places::Place,
    workflows::model::{Definition, Graph, Node},
};
use gpui_kit::{App, Entity, SharedString, Window};
use serde_json::{Map, Value, json};
use std::{rc::Rc, sync::Arc};

pub type Config = Map<String, Value>;

/// A chat that is said by a value rather than chosen.
const FROM_VALUE: &str = "{{trigger.json.conversationId}}";

#[derive(Clone)]
pub struct Step {
    pub side: Entity<Side>,
    pub editor: Entity<Editor>,
    pub id: SharedString,
    pub node: Rc<Node>,
    pub config: Rc<Config>,
    pub draft: Arc<Definition>,
    graph: Arc<Graph>,
}

/// The place in a step's settings, or none.
pub fn place_of(value: Option<&Value>) -> Option<Place> {
    serde_json::from_value(value?.clone()).ok()
}

/// The environment a step at `place` runs in.
pub fn environment_of(place: &Place) -> SharedString {
    let own = place.execution_environment_id.as_ref();
    own.unwrap_or(&place.environment_id).clone().into()
}

pub fn text(value: &Value) -> SharedString {
    value.as_str().unwrap_or_default().to_owned().into()
}

/// The choices of a picker of today's as the kit has them.
pub fn choices(list: Vec<crate::ui::Choice>) -> Vec<Choice<SharedString>> {
    let list = list.into_iter().map(|own| match own.detail {
        Some(note) => Choice::new(own.id, own.name).note(note),
        None => Choice::new(own.id, own.name),
    });
    list.collect()
}

/// The same after one that stands for none of them.
pub fn or_none(name: &'static str, list: Vec<crate::ui::Choice>) -> Vec<Choice<SharedString>> {
    let mut all = vec![Choice::new(SharedString::default(), name)];
    all.extend(choices(list));
    all
}

impl Step {
    /// The step `id` of what `editor` shows.
    pub fn of(side: &Entity<Side>, editor: &Entity<Editor>, id: &str, cx: &App) -> Option<Self> {
        let own = editor.read(cx);
        let node = own.node(id)?;
        let config = settings(&node.kind, &node.config);
        Some(Self {
            side: side.clone(),
            editor: editor.clone(),
            id: node.id.clone().into(),
            node: Rc::new(node.clone()),
            config: Rc::new(config),
            draft: own.draft()?.clone(),
            graph: own.graph().clone(),
        })
    }

    pub fn graph(&self) -> Arc<Graph> {
        self.graph.clone()
    }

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

    /// What the value at `path` was last time, as text.
    pub fn last_text(&self, path: &str, cx: &App) -> Option<String> {
        self.side.read(cx).last_text(path, cx)
    }

    // ---------- how it is changed ----------
    /// Changes the settings as they are now, everything left out filled in.
    pub fn change(&self, change: impl FnOnce(&mut Config), cx: &mut App) {
        let kind = self.node.kind.clone();
        self.editor.update(cx, |editor, cx| {
            let fills = |node: &mut Node| {
                let mut config = settings(&kind, &node.config);
                change(&mut config);
                node.config = config;
            };
            editor.change_step(&self.id, fills, cx);
        });
    }

    /// The same with something written in `field`, whose letters are one step of Undo.
    pub fn write(&self, field: &str, change: impl FnOnce(&mut Config), cx: &mut App) {
        let kind = self.node.kind.clone();
        self.editor.update(cx, |editor, cx| {
            let fills = |node: &mut Node| {
                let mut config = settings(&kind, &node.config);
                change(&mut config);
                node.config = config;
            };
            editor.write_step(&self.id, field, fills, cx);
        });
    }

    pub fn set(&self, field: &str, value: impl Into<Value>, cx: &mut App) {
        let value = value.into();
        self.change(|config| _ = config.insert(field.to_owned(), value), cx);
    }

    /// Hears what is written in a field of the step.
    pub fn writes(
        &self,
        field: &'static str,
    ) -> impl Fn(&SharedString, &mut Window, &mut App) + 'static {
        let step = self.clone();
        move |value, _, cx| {
            let value = value.to_string();
            step.write(
                field,
                |config| _ = config.insert(field.to_owned(), value.into()),
                cx,
            );
        }
    }

    // ---------- its fields ----------
    /// The text setting `field`, whose values are marks: one line of them, or `rows`.
    pub fn say(
        &self,
        label: &'static str,
        field: &'static str,
        place: &'static str,
        rows: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let own = say(
            self.field_id(field),
            label,
            self.text(field),
            place,
            self.writes(field),
        );
        own.rows(rows).draw(self, window, cx)
    }

    pub fn switch(&self, name: &'static str, field: &'static str) -> El {
        let step = self.clone();
        let set = move |on: bool, _: &mut Window, cx: &mut App| step.set(field, on, cx);
        switch(name, None, self.is_on(field), true, set).key(self.field_id(field))
    }

    /// The setting `field`, one of `list`.
    pub fn picks(
        &self,
        label: &'static str,
        field: &'static str,
        list: Vec<Choice<SharedString>>,
    ) -> El {
        let step = self.clone();
        let sets = move |value: SharedString, _: &mut Window, cx: &mut App| {
            step.set(field, value.to_string(), cx);
        };
        pick(label, self.text(field), list, sets)
            .draw()
            .key(self.field_id(field))
    }

    /// The setting `field`, one of a few side by side.
    pub fn seg(
        &self,
        label: &'static str,
        field: &'static str,
        list: impl IntoIterator<Item = (&'static str, &'static str)>,
    ) -> El {
        let step = self.clone();
        let list = list
            .into_iter()
            .map(|(own, name)| (SharedString::from(own), name));
        parts::seg(label, &self.text(field), list, move |value, _, cx| {
            step.set(field, value.to_string(), cx);
        })
    }

    // ---------- where, and whose chat ----------
    /// The computer and the folder it works in, side by side. `at` is where, and `moves` hears another
    /// place, or none for the computer that runs the workflow with no folder.
    pub fn place(
        &self,
        at: Option<Place>,
        moves: impl Fn(Option<Place>, &mut App) + 'static,
        cx: &App,
    ) -> El {
        let moves = Rc::new(moves);
        let here = pickers::here(cx);
        let environment = at.as_ref().map(environment_of);
        let (kept, chosen) = (at.clone(), moves.clone());
        let computers = or_none("Where it runs", pickers::computers(cx));
        let computer = pick(
            "Computer",
            environment.clone().unwrap_or_default(),
            computers,
            move |id: SharedString, _, cx| {
                let target = pickers::place_on(&id, cx).filter(|_| !id.is_empty());
                if target.is_none() && !id.is_empty() {
                    return;
                }
                let path = kept
                    .as_ref()
                    .map(|place| place.path.clone())
                    .unwrap_or_default();
                chosen(target.map(|target| Place { path, ..target }), cx);
            },
        );
        let computer = computer.icon("monitor").wide().unknown("Another computer");
        let on = environment.unwrap_or(here);
        let folder = folder_of("No folder", at, on, moves, cx);
        el("div.w-pair.even")
            .key("place")
            .child(computer.draw().key(self.field_id("computer")))
            .child(folder.key(self.field_id("folder")))
    }

    /// The chat a step writes to or reads: that of a step before it, one of the user's, or one a value
    /// says.
    pub fn chat(&self, window: &mut Window, cx: &mut App) -> Vec<Child> {
        let own = self.text("conversationId");
        let is_chat = self.text("target") == "chat";
        let by_value = is_chat && own.contains("{{");
        let steps = self.with_chats();
        let mut list: Vec<Choice<(bool, SharedString)>> = steps
            .into_iter()
            .map(|(key, name)| Choice::new((false, key), name))
            .collect();
        let from: SharedString = match by_value {
            true => own.clone(),
            false => FROM_VALUE.into(),
        };
        list.push(Choice::new((true, from), "One a value says"));
        let chats = pickers::chats(cx).into_iter();
        list.extend(chats.map(|own| Choice::new((true, own.id), own.name).note("Chat")));
        let value = match is_chat {
            true => (true, own.clone()),
            false => (false, self.text("step")),
        };
        let step = self.clone();
        let sets = move |(chat, id): (bool, SharedString), _: &mut Window, cx: &mut App| {
            step.change(
                |config| {
                    config.insert("target".into(), if chat { "chat" } else { "step" }.into());
                    let field = if chat { "conversationId" } else { "step" };
                    config.insert(field.into(), id.to_string().into());
                },
                cx,
            );
        };
        let picks = pick("Chat", value, list, sets).unknown("Which one?");
        let mut all: Vec<Child> = vec![
            opt("Chat of", None, vec![picks.draw().into()])
                .key("chat-of")
                .into(),
        ];
        if by_value {
            all.push(
                self.say("The chat", "conversationId", "Its id", 1, window, cx)
                    .into(),
            );
        }
        all
    }

    /// The steps that have a chat, those before this one if there are any, by their keys.
    fn with_chats(&self) -> Vec<(SharedString, SharedString)> {
        let has = |node: &&Node| self.id != node.id && node.agent_like();
        let before = values::before(&self.graph, &self.id)
            .into_iter()
            .filter(has);
        let mut steps: Vec<&Node> = before.collect();
        if steps.is_empty() {
            steps = self.graph.nodes.iter().filter(has).collect();
        }
        // One that is chosen already stays to be seen.
        let now = self.text("step");
        let chosen = self
            .graph
            .nodes
            .iter()
            .filter(has)
            .find(|node| now == node.key);
        if let Some(chosen) = chosen
            && !steps.iter().any(|node| node.id == chosen.id)
        {
            steps.push(chosen);
        }
        let named = steps.into_iter();
        named
            .map(|node| (node.key.clone().into(), node.name().to_owned().into()))
            .collect()
    }

    /// The computer and the screen of it a step works with.
    pub fn screen(&self, cx: &App) -> Vec<Child> {
        let environment = self.text("environmentId");
        let step = self.clone();
        let computers = pick(
            "Computer",
            environment.clone(),
            choices(pickers::computers(cx)),
            move |id: SharedString, _, cx| {
                step.change(
                    |config| {
                        config.insert("environmentId".into(), id.to_string().into());
                        config.insert("screenId".into(), "".into());
                    },
                    cx,
                );
            },
        );
        let screens = pickers::screens(&environment, cx);
        let none = screens.is_empty();
        let step = self.clone();
        let screens = pick(
            "Screen",
            self.text("screenId"),
            choices(screens),
            move |id: SharedString, _, cx| step.set("screenId", id.to_string(), cx),
        );
        let says = if none { "None there" } else { "Which one?" };
        vec![
            opt(
                "Computer",
                None,
                vec![computers.unknown("Which one?").draw().into()],
            )
            .key("computer")
            .into(),
            opt(
                "Screen",
                None,
                vec![screens.unknown(says).off(none).draw().into()],
            )
            .key("screen")
            .into(),
        ]
    }

    // ---------- named values ----------
    /// Named values, each under its name. `names` says what a name is made of.
    #[allow(clippy::too_many_arguments)]
    pub fn pairs(
        &self,
        field: &'static str,
        label: &'static str,
        first: &'static str,
        dollar: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let pairs = self.value(field).as_object().cloned().unwrap_or_default();
        let taken: Vec<String> = pairs.keys().cloned().collect();
        let drawn = pairs.iter().enumerate().map(|(at, (key, value))| {
            let id = self.field_id(&format!("{field}/{at}"));
            let (step, was) = (self.clone(), key.clone());
            let name = line_left(
                format!("{id}/name"),
                "Name",
                key,
                "Name",
                move |name, _, cx| step.rename(field, &was, name, dollar, cx),
                window,
                cx,
            );
            let (step, named) = (self.clone(), key.clone());
            let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
                let typed = typed.to_string();
                step.write(
                    &format!("{field}/{named}"),
                    |config| {
                        if let Some(pairs) = pairs_of(config, field) {
                            pairs.insert(named.clone(), typed.into());
                        }
                    },
                    cx,
                );
            };
            let value = say(
                format!("{id}/value"),
                key.clone(),
                text(value),
                "Value",
                typed,
            );
            let value = value.draw(self, window, cx);
            let (step, gone) = (self.clone(), key.clone());
            let drop: Drops = Rc::new(move |cx| {
                step.change(
                    |config| {
                        if let Some(pairs) = pairs_of(config, field) {
                            pairs.shift_remove(&gone);
                        }
                    },
                    cx,
                );
            });
            let before = dollar.then(|| el("span.w-dollar").child("$"));
            let name = name.class_if(dollar, "mono");
            let own = el("div.w-ask").child(name).child(value);
            (el("div").children(before).child(own), drop)
        });
        let drawn: Vec<_> = drawn.collect();
        let step = self.clone();
        rows(field, drawn, label, move |_, cx| {
            let name = free_name(first, &taken);
            step.change(
                |config| {
                    if let Some(pairs) = pairs_of(config, field) {
                        pairs.insert(name, "".into());
                    }
                },
                cx,
            );
        })
    }

    /// Calls a pair otherwise, in its place among the others. One without a name goes.
    fn rename(&self, field: &str, was: &str, name: &str, large: bool, cx: &mut App) {
        let name = match large {
            true => variable(name),
            false => name.trim().to_owned(),
        };
        self.change(
            |config| {
                let Some(pairs) = pairs_of(config, field) else {
                    return;
                };
                let before = std::mem::take(pairs);
                let named = before.into_iter().map(|(key, value)| match key == was {
                    true => (name.clone(), value),
                    false => (key, value),
                });
                pairs.extend(named.filter(|(key, _)| !key.is_empty()));
            },
            cx,
        );
    }
}

fn pairs_of<'a>(config: &'a mut Config, field: &str) -> Option<&'a mut Config> {
    let pairs = config.entry(field.to_owned()).or_insert_with(|| json!({}));
    pairs.as_object_mut()
}

/// `first`, or with a number behind it where that is taken.
pub fn free_name(first: &str, taken: &[String]) -> String {
    let is_free = |name: &String| !taken.contains(name);
    let first = first.to_owned();
    if is_free(&first) {
        return first;
    }
    let mut more = (2..).map(|count| format!("{first}{count}"));
    more.find(is_free).unwrap_or(first)
}

/// `name` as a script can call a variable.
fn variable(name: &str) -> String {
    let letters = name.trim().chars();
    letters
        .map(|own| {
            if own.is_ascii_alphanumeric() || own == '_' {
                own
            } else {
                '_'
            }
        })
        .collect()
}

/// Takes the folder that was chosen, or none.
pub type Moves = Rc<dyn Fn(Option<Place>, &mut App)>;
/// Takes a folder by its path.
type Puts = Rc<dyn Fn(String, &mut App)>;

/// What chooses a folder of the computer `on`: one that was chosen there lately, `none`, or one whose path
/// is written in the menu's field.
pub fn folder_of(
    none: &'static str,
    at: Option<Place>,
    on: SharedString,
    moves: Moves,
    cx: &App,
) -> El {
    let path = at
        .as_ref()
        .map(|place| place.path.clone())
        .unwrap_or_default();
    let shown = at
        .as_ref()
        .filter(|place| !place.path.is_empty())
        .map(folder_shows(cx));
    let (glyph, name) = shown.unwrap_or_else(|| (crate::kit::icon("folder", 14.), none.into()));
    let puts: Puts = Rc::new(move |path, cx| {
        let standalone = pickers::place_on(&pickers::here(cx), cx);
        if let Some(target) = at.clone().or(standalone) {
            moves(Some(Place { path, ..target }), cx);
        }
    });
    el("button.soft.pick.wide")
        .attr("aria-haspopup", "menu")
        .says(format!("Folder: {name}"))
        .title(path.clone())
        .child(glyph)
        .child(el("span").child(name))
        .child(crate::kit::icon("chevron-down", 13.))
        .press(move |press, window, cx| {
            let (path, on, puts) = (path.clone(), on.clone(), puts.clone());
            let sent = puts.clone();
            let holds = move |window: &mut Window, cx: &mut App| -> Vec<Child> {
                let folders = pickers::folders(&on, cx);
                let known = folders
                    .iter()
                    .map(|own| own.to_string())
                    .chain([String::new()]);
                let entries = known.map(|own| {
                    let place = place_at(&on, &own, cx);
                    let shown = place
                        .as_ref()
                        .filter(|_| !own.is_empty())
                        .map(folder_shows(cx));
                    let (glyph, name) =
                        shown.unwrap_or_else(|| (crate::kit::icon("folder", 16.), none.into()));
                    let puts = puts.clone();
                    let entry = item(name).before(glyph).on(own == path).title(own.clone());
                    entry.press(move |_, cx| puts(own.clone(), cx))
                });
                let entries: Vec<Child> = entries.map(Into::into).collect();
                let sent = sent.clone();
                let hears = Hears {
                    left: Some(Rc::new(
                        move |typed: &SharedString, _: &mut Window, cx: &mut App| {
                            sent(typed.trim().to_owned(), cx);
                        },
                    )),
                    sent: Some(Rc::new(|window: &mut Window, cx: &mut App| {
                        crate::kit::close_menu(window, cx);
                    })),
                    ..Hears::default()
                };
                let typed = parts::text_of("folder/path", &path, "Its path", hears, window, cx);
                let list = el("div.menu-list")
                    .role("listbox")
                    .says("Folder")
                    .children(entries);
                vec![
                    field(&typed, "Path of the folder")
                        .class("menu-find")
                        .into(),
                    crate::kit::scrolled("folders", list, window, cx).into(),
                ]
            };
            menu("folder", press)
                .label("Folder")
                .calm()
                .open(holds, window, cx);
        })
}

fn place_at(environment: &str, path: &str, cx: &App) -> Option<Place> {
    let place = pickers::place_on(environment, cx)?;
    Some(Place {
        path: path.to_owned(),
        ..place
    })
}

/// How a folder shows: its icon and its name.
fn folder_shows(cx: &App) -> impl Fn(&Place) -> (El, SharedString) + '_ {
    use crate::model::HasModel;
    let settings = cx.model().workspace.read(cx).settings();
    let icons = folder_icons::FolderIcons::new(&settings.folder_icons);
    move |place| {
        let location = crate::workflows::live::location(place);
        let name = crate::model::places::folder_name(&location.path).to_owned();
        (
            crate::kit::folder_icon(icons.of(&location), 14.),
            name.into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_free_or_gets_a_number() {
        let taken = ["VALUE".to_owned(), "VALUE2".to_owned()];
        assert_eq!(free_name("name", &taken), "name");
        assert_eq!(free_name("VALUE", &taken), "VALUE3");
        assert_eq!(variable(" my value-1 "), "my_value_1");
    }
}
