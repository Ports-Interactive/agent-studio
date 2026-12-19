//! Definition settings and the schema-aware step inspector.
use super::*;
use fields::{Form, Text, group, head_color};
use labels::{list as values, nonempty, string};
use studio_workflow::{node_config, node_key_valid, node_spec, trigger_of};
mod edit;
mod start;
mod steps;
use StepEdit as Set;
pub(super) use edit::StepEdit;

fn split(a: impl IntoElement, b: impl IntoElement) -> Div {
    row()
        .w_full()
        .items_start()
        .gap(zoom_px(9.))
        .min_w_0()
        .flex_none()
        .child(div().min_w_0().flex_1().child(a))
        .child(div().min_w_0().flex_1().child(b))
}
fn stack() -> Div {
    col().w_full().min_w_0().gap(zoom_px(12.)).flex_none()
}
fn card() -> Div {
    stack()
        .rounded(radius(8.))
        .border_1()
        .border_color(rgb(palette().line))
        .bg(rgb(palette().layer))
        .p(zoom_px(10.))
}
fn choices(items: &[(&str, &str)]) -> Vec<Choice> {
    items
        .iter()
        .map(|(id, label)| Choice::new(id.to_string(), label.to_string()))
        .collect()
}
fn choices_provider() -> Vec<Choice> {
    choices(&[
        ("claude", "Claude"),
        ("codex", "Codex"),
        ("gemini", "Gemini"),
    ])
}
fn add(form: &Form<'_, '_>, key: Set, label: &'static str) -> Stateful<Div> {
    command(
        SharedString::from(format!("workflow-add-{key:?}")),
        label,
        ButtonKind::Quiet,
    )
    .gap(zoom_px(6.))
    .px(zoom_px(7.))
    .min_h(controls::button_height())
    .self_start()
    .child(icon("plus", 14., palette().sub))
    .child(label)
    .on_click(
        form.cx
            .listener(move |s, _, w, cx| s.edit_step(key.clone(), true.into(), w, cx)),
    )
}
fn discard(form: &Form<'_, '_>, key: Set, name: &str) -> Stateful<Div> {
    glyph_button(
        SharedString::from(format!("workflow-remove-{key:?}")),
        format!("Remove {name}"),
        "x",
    )
    .on_click(
        form.cx
            .listener(move |s, _, w, cx| s.edit_step(key.clone(), true.into(), w, cx)),
    )
}
struct Step<'a> {
    draft: &'a Draft,
    node: &'a WorkflowNode,
    c: Value,
    catalog: &'a Catalog,
    registry: &'a Registry,
}
impl Step<'_> {
    fn prop<'a>(&'a self, path: &str) -> &'a Value {
        if let Some((prefix, key)) = path.rsplit_once('/') {
            return &self
                .c
                .pointer(&format!("/{prefix}"))
                .unwrap_or(&Value::Null)[key];
        }
        &self.c[path]
    }
    fn text(
        &self,
        form: &mut Form<'_, '_>,
        key: &str,
        label: &str,
        rows: usize,
        hint: &str,
    ) -> Div {
        let t = Text::new(label, string(self.prop(key)))
            .template()
            .rows(rows)
            .hint(hint);
        form.text(Set::field(key), if key == "schema" { t.mono() } else { t })
    }
    fn pick(&self, form: &mut Form<'_, '_>, key: &str, label: &str, items: &[(&str, &str)]) -> Div {
        form.pick(
            Set::field(key),
            label,
            string(self.prop(key)),
            choices(items),
        )
    }
    fn check(&self, form: &Form<'_, '_>, key: &str, label: &str) -> Stateful<Div> {
        form.check(Set::field(key), label, self.prop(key) == true)
    }
    fn number(&self, form: &mut Form<'_, '_>, key: &str, label: &str) -> Div {
        let text = self
            .prop(key)
            .as_number()
            .map(ToString::to_string)
            .unwrap_or_default();
        form.text(Set::field(key), Text::new(label, &text))
    }
    fn machines(&self, fallback: Option<&'static str>) -> Vec<Choice> {
        fallback
            .into_iter()
            .map(|label| Choice::new("", label))
            .chain(self.catalog.computers.iter().map(|m| {
                let item = Choice::new(m.id.clone(), m.name.clone()).icon(if m.server {
                    "server"
                } else {
                    "laptop"
                });
                if m.online {
                    item
                } else {
                    item.detail("Offline")
                }
            }))
            .collect()
    }
    fn workflows(&self) -> Vec<Choice> {
        let mut items = self
            .registry
            .index
            .summaries
            .values()
            .filter(|s| s.kind == "definition" && s.id != self.draft.id)
            .map(|s| Choice::new(s.id.clone(), s.title.clone()).icon("workflow"))
            .collect::<Vec<_>>();
        items.sort_by_key(|c| c.name.to_lowercase());
        items
    }
    fn folder(
        &self,
        form: &mut Form<'_, '_>,
        part: &'static str,
        env: &str,
        path: &str,
        hint: &str,
    ) -> Div {
        let text = form.text(Set::Path(part), Text::new("Folder", path).hint(hint));
        let Some(items) = self.catalog.folders.get(env).filter(|v| !v.is_empty()) else {
            return text;
        };
        let paths = items
            .iter()
            .map(|path| Choice::new(path.clone(), path.clone()).icon("folder"))
            .collect();
        let pick = form.pick(Set::Folder(part), "Recent folders", path, paths);
        split(text, pick)
    }
    fn place(&self, form: &mut Form<'_, '_>, part: &'static str) -> Div {
        let c = if part == "watch" {
            &self.c["watch"]
        } else {
            &self.c
        };
        let location = &c["location"];
        let env = nonempty(
            string(&location["executionEnvironmentId"]),
            string(&location["environmentId"]),
        );
        let computer = form.pick(
            Set::Place(part),
            "Computer",
            env,
            self.machines(Some("The computer that runs it")),
        );
        let hint = if part == "agent" {
            "Standalone"
        } else {
            "Home folder"
        };
        let folder = self.folder(
            form,
            part,
            nonempty(env, &self.catalog.here),
            string(&location["path"]),
            hint,
        );
        stack().child(computer).child(folder)
    }
    fn script(&self, form: &mut Form<'_, '_>, prefix: &str) -> Div {
        let key = |key: &str| format!("{prefix}{key}");
        let shell = self.pick(
            form,
            &key("shell"),
            "Shell",
            &[("bash", "Bash"), ("powershell", "PowerShell")],
        );
        let script = form.text(
            Set::field(key("script")),
            Text::new("Script", string(self.prop(&key("script"))))
                .rows(7)
                .mono(),
        );
        let seconds = self.prop(&key("timeout")).as_u64().unwrap_or_default();
        let text = if seconds == 0 {
            String::new()
        } else {
            seconds.to_string()
        };
        stack().child(shell).child(script).child(form.text(
            Set::field(key("timeout")),
            Text::new("Time limit in seconds", &text).hint("None"),
        ))
    }
    fn suggestions(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut paths = vec![];
        let nodes = &self.draft.body.graph.nodes;
        for node in nodes.iter().filter(|n| n.kind == "start") {
            for input in values(&node.config["inputs"]) {
                let path = format!("input.{}", string(&input["name"]));
                if seen.insert(path.clone()) {
                    paths.push(path);
                }
            }
        }
        paths.extend(["trigger.output".to_string(), "trigger.json".to_string()]);
        if nodes
            .iter()
            .any(|n| n.kind == "start" && trigger_of(n) == "watch")
        {
            paths.extend(["trigger.id".into(), "trigger.previous".into()]);
        }
        if nodes
            .iter()
            .any(|n| n.kind == "start" && trigger_of(n) == "webhook")
        {
            paths.push("trigger.headers".into())
        }
        paths.push("previous.output".into());
        for node in nodes
            .iter()
            .filter(|n| n.id != self.node.id && !matches!(n.kind.as_str(), "start" | "end"))
        {
            paths.push(format!("{}.output", node.key));
            if matches!(node.kind.as_str(), "agent" | "set" | "workflow" | "command") {
                paths.push(format!("{}.json", node.key))
            }
            if node.kind == "workflow" {
                paths.push(format!("{}.run", node.key))
            }
        }
        paths.extend([
            "item".into(),
            "index".into(),
            "run.title".into(),
            "now".into(),
        ]);
        paths
    }
    fn insertable(&self, form: &Form<'_, '_>) -> Div {
        let p = palette();
        let mut chips = row().w_full().flex_wrap().gap(zoom_px(5.));
        for (i, path) in self.suggestions().into_iter().enumerate() {
            let color = head_color(&path, &form.known).unwrap_or(p.alert);
            let chip = command(
                ("insert-value", i),
                format!("Insert {path}"),
                ButtonKind::Quiet,
            )
            .min_h(control_px(if touch_controls() { 34. } else { 20. }))
            .px(zoom_px(7.))
            .rounded(radius(6.))
            .border_1()
            .border_color(rgb(p.line))
            .text_size(code_px(11.))
            .line_height(code_px(14.))
            .font_family(code_font())
            .text_color(rgb(color))
            .child(format!("{{{{{path}}}}}"))
            .children(form.marks.item("insert", i))
            .on_mouse_down(MouseButton::Left, |_, w, cx| {
                w.prevent_default();
                cx.stop_propagation()
            })
            .on_click(
                form.cx
                    .listener(move |s, _, w, cx| s.insert_value(&path, w, cx)),
            );
            chips = chips.child(chip)
        }
        chips
    }
    fn body(&self, form: &mut Form<'_, '_>) -> Div {
        let n = self.node;
        form.known = self
            .draft
            .body
            .graph
            .nodes
            .iter()
            .map(|n| n.key.clone())
            .collect();
        let key_error = if !node_key_valid(&n.key) {
            "Use lowercase letters, digits and _"
        } else if self
            .draft
            .body
            .graph
            .nodes
            .iter()
            .any(|m| m.id != n.id && m.key == n.key)
        {
            "Another step has this key"
        } else {
            ""
        };
        let name = form.text(Set::Title, Text::new("Title", &n.title));
        let key = form.text(
            Set::Key,
            Text::new("Key", &n.key)
                .mono()
                .invalid(!key_error.is_empty()),
        );
        let body = stack()
            .child(split(name, key))
            .when(!key_error.is_empty(), |d| {
                d.child(label(key_error, 12., palette().alert))
            });
        let Some(spec) = node_spec(&n.kind) else {
            return body.child(label("Unknown step type.", 13., palette().alert));
        };
        if n.kind == "start" {
            return body.child(self.trigger(form));
        }
        let mut body = body.child(self.fields(form));
        if spec.ports.contains(&"error") {
            let failure = form.pick(
                Set::OnError,
                "If it fails",
                &n.on_error,
                choices(&[("stop", "Stop the workflow"), ("continue", "Continue")]),
            );
            let retries = form.text(Set::Retries, Text::new("Retries", &n.retries.to_string()));
            let delay = form.text(
                Set::RetryDelay,
                Text::new("Wait (s)", &n.retry_delay.to_string()),
            );
            body = body
                .child(rule())
                .child(failure)
                .child(split(retries, delay));
        }
        body.child(rule()).child(self.insertable(form))
    }
}
pub(super) fn render(
    form: &mut Form<'_, '_>,
    draft: &Draft,
    pane: &Pane,
    catalog: &Catalog,
    registry: &Registry,
    issues: &[GraphIssue],
    scroll: &ScrollHandle,
) -> Option<AnyElement> {
    let p = palette();
    let head = row()
        .w_full()
        .px(zoom_px(13.))
        .py(zoom_px(8.))
        .gap(zoom_px(7.))
        .flex_none();
    let (header, body, name) = match pane {
        Pane::Definition => {
            let d = &draft.body;
            let header = head
                .child(title("Workflow", 14., p.txt))
                .child(fill_space());
            let desc = form.text(
                Edit::Description,
                Text::new("Description", &d.description).rows(4),
            );
            let drivers = dialog::drivers(form, catalog, &catalog.driver_for(Some(d)));
            let mut body = stack().child(desc).child(drivers).child(form.check(
                Edit::Automatic,
                "Automatic runs",
                d.automatic != Some(false),
            ));
            for (i, issue) in issues.iter().enumerate() {
                let color = if issue.blocking { p.alert } else { p.orange };
                let line = row()
                    .w_full()
                    .items_start()
                    .gap(zoom_px(7.))
                    .child(icon("circle-alert", 14., color))
                    .child(label(issue.message.clone(), 12., color).flex_1().min_w_0());
                body = body.child(if let Some(id) = &issue.node_id {
                    let key = id.clone();
                    command(
                        ("workflow-issue", i),
                        issue.message.clone(),
                        ButtonKind::Quiet,
                    )
                    .child(line)
                    .on_click(form.cx.listener(move |s, _, _, cx| {
                        s.panel(Pane::Step(key.clone()), cx);
                        s.surface
                            .update(cx, |surface, cx| surface.highlight(Some(&key), true, cx));
                    }))
                    .into_any_element()
                } else {
                    line.into_any_element()
                });
            }
            body = body.child(rule()).child(
                command("delete-workflow", "Delete workflow", ButtonKind::Quiet)
                    .self_start()
                    .gap(zoom_px(6.))
                    .min_h(controls::button_height())
                    .child(icon("trash", 15., p.alert))
                    .child(label("Delete workflow", 13., p.alert))
                    .on_click(form.cx.listener(|s, _, w, cx| s.remove_dialog(w, cx))),
            );
            (header, body, "workflow")
        }
        Pane::Step(id) => {
            let node = draft.node(id)?;
            let step = Step {
                draft,
                node,
                c: node_config(&node.kind, &node.config).unwrap_or_else(|_| node.config.clone()),
                catalog,
                registry,
            };
            let mut header = head
                .child(icon(glyph(&labels::icon_key(node)), 16., p.sub))
                .child(title(
                    node_spec(&node.kind).map_or("Step", |s| s.label),
                    14.,
                    p.txt,
                ))
                .child(fill_space());
            if draft.can_remove(id) {
                let key = id.clone();
                header = header.child(
                    glyph_button("delete-step", "Delete this step", "trash").on_click(
                        form.cx.listener(move |s, _, w, cx| {
                            s.canvas_action(
                                surface::Action::Delete {
                                    nodes: vec![key.clone()],
                                    edges: vec![],
                                },
                                w,
                                cx,
                            )
                        }),
                    ),
                );
            }
            (header, step.body(form), "step")
        }
        _ => return None,
    };
    let close = glyph_button(
        "close-workflow-inspector",
        format!("Close {name} settings"),
        "x",
    )
    .children(form.marks.at("close-settings"))
    .on_click(form.cx.listener(|s, _, _, cx| s.panel(Pane::Closed, cx)));
    let frame = col()
        .id("workflow-inspector")
        .role(Role::Group)
        .aria_label(format!(
            "{} settings",
            if name == "workflow" {
                "Workflow"
            } else {
                "Step"
            }
        ))
        .min_w_0()
        .min_h_0()
        .size_full()
        .overflow_hidden()
        .bg(rgb(p.sheet))
        .rounded(radius(11.))
        .border_1()
        .border_color(rgb(p.line))
        .child(header.child(close))
        .child(rule())
        .child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .w_full()
                .child(
                    div()
                        .id("workflow-fields")
                        .size_full()
                        .track_scroll(scroll)
                        .overflow_y_scroll()
                        .child(body.p(zoom_px(14.))),
                )
                .child(base::Scrollbar::vertical(scroll)),
        );
    Some(frame.into_any_element())
}
