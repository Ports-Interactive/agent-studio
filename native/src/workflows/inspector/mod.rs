//! WorkflowInspector.svelte: the settings of a step, at the right of its workflow's graph: its title and
//! the key its values are named by, what its kind does, what happens when it fails, and the values
//! its texts can name, which a press writes where the keyboard was.
mod fields;
mod kinds;
mod step;
mod times;
mod trigger;

use super::{
    form::{Kind, Last, line, named, row},
    page::{Editor, panel, side::Side, triggers},
    steps::{KINDS, node_ports, settings, step_icon},
};
use crate::{
    look::HasLook,
    model::HasModel,
    ui::{
        Button, Held, TextStyles, Touchable, icon, layered, measured, ringed, room_before,
        scroll_box,
    },
    workflows::page::runs::trigger_name,
};
use agent_studio_core::workflows::model::{
    Graph, Node, StartConfig, TriggerKind, config, is_node_key, trigger_of,
};
use fields::says;
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Render, Role, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::*, px,
};
use std::{collections::HashSet, rc::Rc};
use step::Step;

pub struct Inspector {
    editor: Entity<Editor>,
    last: Last,
    into: Point<Pixels>,
    _hears: [Subscription; 4],
}

impl Side for Inspector {
    fn begins(&mut self) -> &mut Point<Pixels> {
        &mut self.into
    }
}

/// What is wrong with the key of a step.
fn key_error(node: &Node, graph: &Graph) -> &'static str {
    if !is_node_key(&node.key) {
        return "Use lowercase letters, digits and _";
    }
    let mut others = graph.nodes.iter().filter(|other| other.id != node.id);
    match others.any(|other| other.key == node.key) {
        true => "Another step has this key",
        false => "",
    }
}

/// The values the texts of the step `node` can name.
fn values(node: &Node, graph: &Graph) -> Vec<String> {
    let starts = || graph.nodes.iter().filter(|node| node.kind == "start");
    let watched = |kind: TriggerKind| starts().any(|node| trigger_of(node) == kind);
    let mut known = HashSet::new();
    let inputs = starts().flat_map(|node| config::<StartConfig>(node, "start").inputs);
    let mut values: Vec<String> = inputs
        .map(|input| format!("input.{}", input.name))
        .filter(|input| known.insert(input.clone()))
        .collect();
    let mut add = |name: &str| values.push(name.to_owned());
    add("trigger.output");
    add("trigger.json");
    if watched(TriggerKind::Watch) {
        add("trigger.id");
        add("trigger.previous");
    }
    if watched(TriggerKind::Webhook) {
        add("trigger.headers");
    }
    add("previous.output");
    let others = graph.nodes.iter().filter(|other| other.id != node.id);
    for other in others.filter(|other| !matches!(other.kind.as_str(), "start" | "end")) {
        add(&format!("{}.output", other.key));
        if matches!(
            other.kind.as_str(),
            "agent" | "set" | "workflow" | "command"
        ) {
            add(&format!("{}.json", other.key));
        }
        if other.kind == "workflow" {
            add(&format!("{}.run", other.key));
        }
    }
    for name in ["item", "index", "run.title", "now"] {
        add(name);
    }
    values
}

impl Inspector {
    pub fn new(editor: &Entity<Editor>, cx: &mut Context<Self>) -> Self {
        let model = cx.model();
        let (flows, workspace) = (model.flows.clone(), model.workspace.clone());
        let accounts = model.accounts.clone();
        // It is drawn as it was while the graph beside it moves, but for what these tell.
        let hears = [
            cx.observe(editor, |_, _, cx| cx.notify()),
            cx.observe(&flows, |_, _, cx| cx.notify()),
            cx.observe(&workspace, |_, _, cx| cx.notify()),
            cx.observe(&accounts, |_, _, cx| cx.notify()),
        ];
        Self {
            editor: editor.clone(),
            last: Last::default(),
            into: Point::default(),
            _hears: hears,
        }
    }

    fn header(&self, node: &Node, only: bool, cx: &App) -> AnyElement {
        let look = cx.look();
        let kind = KINDS.iter().find(|kind| kind.id == node.kind);
        let name = match kind {
            Some(_) if node.kind == "start" => {
                format!("{} trigger", trigger_name(trigger_of(node)))
            }
            Some(kind) => kind.label.to_owned(),
            None => node.kind.clone(),
        };
        let (deletes, closes) = (self.editor.clone(), self.editor.clone());
        let id = SharedString::from(node.id.clone());
        let delete = (!only).then(|| {
            Button::icon("delete-step", icon("trash", 15.), "Delete this step")
                .hint("Delete step")
                .on_click(move |_, _, cx| {
                    let step = std::slice::from_ref(&id);
                    deletes.update(cx, |editor, cx| editor.remove(step, &[], cx));
                })
        });
        let close = Button::icon("close-step", icon("x", 16.), "Close step settings")
            .on_click(move |_, _, cx| closes.update(cx, |editor, cx| editor.select(None, cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .py(px(10.))
            .pl(px(14.))
            .pr(px(10.))
            .border_b_1()
            .border_color(look.border)
            .child(icon(step_icon(node), 15.).color(look.accent_text))
            .child(panel::heading(name, &look))
            .children(delete)
            .child(close)
            .into_any_element()
    }

    /// What it is called, and the key its values are named by.
    fn named(&self, step: &Step, node: &Node, wrong: &'static str, cx: &App) -> AnyElement {
        let (titles, keys) = (step.clone(), step.clone());
        let title = line(step.field_id("title of it"), "Title", node.title.clone()).on_type(
            move |typed, _, cx| {
                let typed = typed.to_string();
                titles.editor.update(cx, |editor, cx| {
                    editor.change_step(&titles.id, |node| node.title = typed, cx);
                });
            },
        );
        let key = line(step.field_id("key of it"), "Key", node.key.clone())
            .code()
            .wrong(wrong)
            .on_type(move |typed, _, cx| {
                let typed = typed.trim().to_owned();
                keys.editor.update(cx, |editor, cx| {
                    editor.change_step(&keys.id, |node| node.key = typed, cx);
                });
            });
        row([
            named("Title", title, cx).into_any_element(),
            named("Key", key, cx).into_any_element(),
        ])
        .into_any_element()
    }

    /// The values to write into its texts, colored as those are.
    fn values(
        &self,
        step: &Step,
        values: Vec<String>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let chips: Vec<AnyElement> = values
            .into_iter()
            .map(|value| {
                let color = match Kind::of(&value, &step.known) {
                    Kind::Run | Kind::Unknown => look.text_muted,
                    kind => kind.color(&look),
                };
                let words = SharedString::from(format!("{{{{{value}}}}}"));
                let held = Held::new(format!("value/{value}"), None, true, window, cx);
                let last = self.last.clone();
                let chip = div()
                    .id(held.id.clone())
                    .touches(&held.touch)
                    .track_focus(&held.focus)
                    .role(Role::Button)
                    .aria_label(words.clone())
                    .px(px(7.))
                    .py(px(2.))
                    .border_1()
                    .border_color(look.border)
                    .rounded(look.radius_sm)
                    .when(held.hovered(), |chip| chip.bg(look.hover))
                    .text_color(color)
                    .font(look.code.font(FontWeight(400.)))
                    .sized(look.text_2xs, &look)
                    .cursor_pointer()
                    // The text the keyboard is in keeps it.
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(move |_, window, cx| last.insert(&value, window, cx))
                    .child(words);
                ringed(chip, &held, look.radius_sm).into_any_element()
            })
            .collect();
        div()
            .id("values")
            .role(Role::Group)
            .aria_label("Values to insert")
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(4.))
            .pt(px(10.))
            .border_t_1()
            .border_color(look.border)
            .children(chips)
            .into_any_element()
    }
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let found = {
            let editor = self.editor.read(cx);
            editor.step().zip(editor.draft()).map(|(node, draft)| {
                let keys = draft.graph.nodes.iter().map(|node| node.key.clone());
                let only = node.kind == "start" && triggers(&draft.graph) < 2;
                let keys: HashSet<String> = keys.collect();
                let wrong = key_error(node, &draft.graph);
                (node.clone(), keys, only, wrong, values(node, &draft.graph))
            })
        };
        let Some((node, keys, only, wrong, values)) = found else {
            return div().into_any_element();
        };
        let is_known = KINDS.iter().any(|kind| kind.id == node.kind);
        let step = Step {
            editor: self.editor.clone(),
            id: node.id.clone().into(),
            kind: node.kind.clone().into(),
            config: Rc::new(settings(&node.kind, &node.config)),
            known: Rc::new(keys),
            last: self.last.clone(),
        };
        let mut fields = vec![self.named(&step, &node, wrong, cx)];
        if !is_known {
            let words = format!("This release cannot edit {} steps.", node.kind);
            fields.push(says("unknown kind", words, cx));
        } else if node.kind == "start" {
            fields.extend(trigger::fields(&step, cx));
        } else {
            fields.extend(kinds::fields(&step, cx));
        }
        if is_known && node_ports(&node.kind).contains(&"error") {
            fields.push(kinds::failure(&step, &node, cx));
        }
        if is_known && node.kind != "start" {
            fields.push(self.values(&step, values, window, cx));
        }
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(14.))
            .children(fields);
        // Another step's settings begin at their top.
        let scroll = SharedString::from(format!("step/{}", node.id));
        let whole = panel::boxed(&look)
            .child(self.header(&node, only, cx))
            .child(layered(
                scroll_box(scroll).flex_1().min_h(px(0.)).child(body),
            ));
        let panel = measured("step-settings", panel::panel("Step settings").child(whole));
        room_before(self.into).child(panel).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn graph() -> Graph {
        let nodes = json!([
            { "id": "start", "key": "start", "type": "start", "title": "",
              "position": { "x": 0, "y": 0 },
              "config": { "trigger": "manual", "inputs": [
                  { "name": "topic", "label": "", "default": "", "multiline": false }] } },
            { "id": "watch", "key": "watch", "type": "start", "title": "",
              "position": { "x": 0, "y": 0 }, "config": { "trigger": "watch" } },
            { "id": "draft", "key": "draft", "type": "agent", "title": "",
              "position": { "x": 0, "y": 0 }, "config": {} },
            { "id": "send", "key": "send", "type": "message", "title": "",
              "position": { "x": 0, "y": 0 }, "config": {} },
        ]);
        let nodes = nodes.as_array().unwrap().iter().map(|node| {
            let mut node = node.clone();
            for (name, value) in [
                ("onError", json!("stop")),
                ("retries", json!(0)),
                ("retryDelay", json!(0)),
                ("notes", json!("")),
            ] {
                node[name] = value;
            }
            serde_json::from_value::<Node>(node).unwrap()
        });
        Graph {
            nodes: nodes.collect(),
            edges: Vec::new(),
        }
    }

    #[test]
    fn a_text_can_name_what_comes_before_it() {
        let graph = graph();
        let values = values(&graph.nodes[3], &graph);
        assert_eq!(
            values,
            [
                "input.topic",
                "trigger.output",
                "trigger.json",
                "trigger.id",
                "trigger.previous",
                "previous.output",
                "draft.output",
                "draft.json",
                "item",
                "index",
                "run.title",
                "now"
            ]
        );
    }

    #[test]
    fn a_key_is_plain_and_its_own() {
        let mut graph = graph();
        assert_eq!(key_error(&graph.nodes[2], &graph), "");
        graph.nodes[2].key = "Draft it".into();
        assert_eq!(
            key_error(&graph.nodes[2], &graph),
            "Use lowercase letters, digits and _"
        );
        graph.nodes[2].key = "send".into();
        assert_eq!(
            key_error(&graph.nodes[2], &graph),
            "Another step has this key"
        );
    }
}
