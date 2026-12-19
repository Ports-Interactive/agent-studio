use super::*;

fn level(id: &str) -> &str {
    match id {
        "" => "Default",
        "none" => "None",
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" => "Extra high",
        "max" => "Max",
        "ultra" => "Ultra",
        other => other,
    }
}
impl Step<'_> {
    fn agent(&self, form: &mut Form<'_, '_>) -> Div {
        let c = &self.c;
        let env = nonempty(
            string(&c["location"]["executionEnvironmentId"]),
            nonempty(string(&c["location"]["environmentId"]), &self.catalog.here),
        );
        let provider = nonempty(string(&c["provider"]), "claude");
        let account = string(&c["connectionId"]);
        let place = self.place(form, "agent");
        let providers = form.pick(Set::Provider, "Agent", provider, choices_provider());
        let mut accounts = choices(&[("", "Least used"), ("workflow", "Same as workflow chat")]);
        for account in self
            .catalog
            .accounts
            .iter()
            .filter(|a| a.provider == provider && a.environment == env)
        {
            let mut choice = Choice::new(account.id.clone(), account.name.clone());
            if let Some(tint) = &account.color
                && let Ok(rgb) = u32::from_str_radix(tint.trim_start_matches('#'), 16)
            {
                choice = choice.color(rgb)
            }
            accounts.push(choice);
        }
        let account_picker = form.pick(Set::Account, "Account", account, accounts);
        let models = self
            .catalog
            .models_for(provider, if account == "workflow" { "" } else { account });
        let selected = string(&c["model"]);
        let chosen = models.iter().find(|m| m.id == selected);
        let mut items = models
            .iter()
            .map(|m| Choice::new(m.id.clone(), m.name.clone()))
            .collect::<Vec<_>>();
        if items.is_empty() {
            items.push(Choice::new("", "CLI default"))
        }
        if !selected.is_empty() && chosen.is_none() {
            items.push(Choice::new(selected.to_owned(), selected.to_owned()));
        }
        let model = form.pick(Set::Model, "Model", selected, items);
        let offer = self.node.kind == "agent" && provider == "codex";
        let persistent = offer && c["persistent"] == true;
        let levels = chosen.map_or_else(
            || vec!["low", "medium", "high"],
            |m| m.levels.iter().map(String::as_str).collect(),
        );
        let mut options = std::iter::once("")
            .chain(levels)
            .map(|id| Choice::new(id.to_string(), level(id).to_string()))
            .collect::<Vec<_>>();
        if offer && (persistent || chosen.is_some_and(|m| m.persistent)) {
            options.push(Choice::new("persistent", "Persistent"))
        }
        let current = if persistent {
            "persistent"
        } else {
            string(&c["reasoning"])
        };
        let reasoning = form.pick(Set::Reasoning, "Reasoning", current, options);
        stack()
            .child(place)
            .child(split(providers, account_picker))
            .child(split(model, reasoning))
    }
    fn target(&self, form: &mut Form<'_, '_>) -> Div {
        let c = &self.c;
        let chat = self.pick(
            form,
            "target",
            "Chat",
            &[("step", "An earlier step’s chat"), ("chat", "A chat")],
        );
        if c["target"] == "chat" {
            let selected = string(&c["conversationId"]);
            let mut options = vec![Choice::new("from-value", "From a value")];
            options.extend(
                self.catalog
                    .chats
                    .iter()
                    .filter(|(id, c)| !c.hidden && !self.registry.hides_chat(id))
                    .map(|(id, c)| Choice::new(id.clone(), c.title.clone())),
            );
            let template = selected.contains("{{");
            let which = form.pick(
                Set::Chat,
                "Which chat",
                if template { "from-value" } else { selected },
                options,
            );
            let mut area = stack().child(split(chat, which));
            if template {
                area = area.child(self.text(
                    form,
                    "conversationId",
                    "Chat id",
                    1,
                    "{{trigger.json.conversationId}}",
                ));
            }
            area
        } else {
            let nodes = self
                .draft
                .body
                .graph
                .nodes
                .iter()
                .filter(|n| n.id != self.node.id && matches!(n.kind.as_str(), "agent" | "screen"))
                .map(|n| Choice::new(n.key.clone(), nonempty(&n.title, &n.key).to_owned()))
                .collect();
            let step = form.pick(Set::field("step"), "Step", string(&c["step"]), nodes);
            split(chat, step)
        }
    }
    fn screen(&self, form: &mut Form<'_, '_>) -> Div {
        let env = string(&self.c["environmentId"]);
        let where_on = form.pick(Set::ScreenComputer, "Computer", env, self.machines(None));
        let screens = self
            .catalog
            .screens
            .get(env)
            .into_iter()
            .flatten()
            .map(|(key, name)| Choice::new(key.clone(), name.clone()))
            .collect();
        let screen = form.pick(
            Set::field("screenId"),
            "Screen",
            string(&self.c["screenId"]),
            screens,
        );
        stack().child(where_on).child(screen)
    }
    fn pairs(
        &self,
        form: &mut Form<'_, '_>,
        name: &str,
        field: &'static str,
        key_label: &str,
    ) -> Div {
        let mut body = stack();
        if let Some(map) = self.c[field].as_object() {
            for (key, raw) in map {
                let line = form.text(
                    Set::PairName(field, key.clone()),
                    Text::new(key_label, key).mono().hint(key_label),
                );
                let remove = discard(form, Set::RemovePair(field, key.clone()), key);
                let text = form.text(
                    Set::Pair(field, key.clone()),
                    Text::new(&format!("Value of {key}"), string(raw))
                        .hint("Value")
                        .template(),
                );
                body = body.child(
                    card()
                        .child(
                            row()
                                .gap(zoom_px(7.))
                                .child(div().flex_1().min_w_0().child(line))
                                .child(remove),
                        )
                        .child(text),
                )
            }
        }
        group(name, body.child(add(form, Set::AddPair(field), "Add")))
    }
    fn entries(&self, form: &mut Form<'_, '_>) -> Div {
        let mut body = stack();
        for (index, entry) in values(&self.c["values"]).iter().enumerate() {
            let name = string(&entry["name"]);
            let key = form.text(
                Set::field(format!("values/{index}/name")),
                Text::new("Name", name).mono().hint("name"),
            );
            let json = self.check(form, &format!("values/{index}/json"), "JSON");
            let remove = discard(form, Set::Remove("values", index), name);
            let hint = if entry["json"] == true {
                r#"{"key": "{{previous.output}}"}"#
            } else {
                "{{previous.output}}"
            };
            let value = self.text(
                form,
                &format!("values/{index}/value"),
                &format!("Value of {name}"),
                3,
                hint,
            );
            let line = row()
                .items_end()
                .gap(zoom_px(8.))
                .child(div().min_w_0().flex_1().child(key))
                .child(json.flex_none())
                .child(remove);
            body = body.child(card().child(line).child(value));
        }
        group(
            "Values",
            body.child(add(form, Set::Add("values"), "Add value")),
        )
    }
    pub(super) fn fields(&self, form: &mut Form<'_, '_>) -> Div {
        let c = &self.c;
        let area = stack();
        match self.node.kind.as_str() {
            "agent" => {
                let mut area = area
                    .child(self.agent(form))
                    .child(self.text(form, "prompt", "Prompt", 6, "What the agent should do"))
                    .child(self.text(form, "title", "Chat title", 1, ""))
                    .child(self.text(form, "chatKey", "One chat per", 1, "{{trigger.id}}"));
                if string(&c["chatKey"]).trim().is_empty() {
                    area = area.child(self.pick(
                        form,
                        "chat",
                        "When it runs again",
                        &[
                            ("continue", "Continue its chat"),
                            ("new", "Start a new chat"),
                        ],
                    ));
                }
                area = area.child(self.check(form, "json", "Reply with JSON"));
                if c["json"] == true {
                    area = area.child(self.text(
                        form,
                        "schema",
                        "JSON Schema",
                        4,
                        r#"{"type": "object", …}"#,
                    ));
                }
                area.child(self.text(form, "instructions", "Chat instructions", 3, ""))
            }
            "screen" => area
                .child(self.agent(form))
                .child(self.text(form, "screenTitle", "Screen title", 1, ""))
                .child(self.text(form, "spec", "What it shows and does", 6, ""))
                .child(self.text(
                    form,
                    "screenId",
                    "Screen to update",
                    1,
                    "A screen id, or empty for a new one",
                )),
            "message" => area
                .child(self.target(form))
                .child(self.text(form, "text", "Message", 5, ""))
                .child(self.pick(
                    form,
                    "mode",
                    "Send as",
                    &[
                        ("next", "Its next message"),
                        ("steer", "A steer of its reply"),
                    ],
                ))
                .child(self.check(form, "wait", "Wait for its reply")),
            "read" => {
                let mut area = area.child(self.target(form)).child(self.pick(
                    form,
                    "what",
                    "Read",
                    &[
                        ("reply", "Latest reply"),
                        ("messages", "Last messages"),
                        ("chat", "Whole chat"),
                    ],
                ));
                if c["what"] == "messages" {
                    area = area.child(self.number(form, "count", "How many"));
                }
                area
            }
            "condition" => {
                let mut area = area
                    .child(self.text(form, "left", "Value", 2, "{{review.output}}"))
                    .child(self.pick(
                        form,
                        "op",
                        "Condition",
                        &[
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
                        ],
                    ));
                if !matches!(string(&c["op"]), "empty" | "notEmpty" | "true") {
                    area = area.child(self.text(form, "right", "Compare with", 2, ""));
                }
                area.child(self.check(form, "ignoreCase", "Ignore case"))
            }
            "loop" => area
                .child(self.text(
                    form,
                    "items",
                    "Items",
                    3,
                    "{{list.json.items}}, or one item per line",
                ))
                .child(self.check(form, "parallel", "Run all items at once")),
            "wait" => {
                let area = area.child(self.pick(
                    form,
                    "mode",
                    "Wait",
                    &[("for", "For a time"), ("until", "Until a time")],
                ));
                if c["mode"] == "until" {
                    area.child(self.text(form, "until", "Until", 1, "14:30, or a date and time"))
                } else {
                    let time = self.number(form, "amount", "Amount");
                    let unit = self.pick(
                        form,
                        "unit",
                        "Unit",
                        &[
                            ("seconds", "Seconds"),
                            ("minutes", "Minutes"),
                            ("hours", "Hours"),
                            ("days", "Days"),
                        ],
                    );
                    area.child(split(time, unit))
                }
            }
            "ask" => {
                let items = values(&c["choices"])
                    .iter()
                    .map(string)
                    .collect::<Vec<_>>()
                    .join("\n");
                area.child(self.text(form, "header", "Heading", 1, ""))
                    .child(self.text(form, "question", "Question", 3, ""))
                    .child(form.text(
                        Set::field("choices"),
                        Text::new("Choices", &items).rows(3).hint("One per line"),
                    ))
                    .child(self.check(form, "multiple", "Allow several"))
            }
            "confirm" => area
                .child(self.text(form, "header", "Heading", 1, ""))
                .child(self.text(form, "question", "What to confirm", 3, ""))
                .child(split(
                    self.text(form, "approve", "Approve button", 1, ""),
                    self.text(form, "reject", "Reject button", 1, ""),
                )),
            "notify" => area
                .child(self.text(form, "title", "Title", 1, ""))
                .child(self.text(form, "text", "Text", 3, "")),
            "set" => area.child(self.entries(form)),
            "command" => area
                .child(self.place(form, "command"))
                .child(self.script(form, ""))
                .child(self.pairs(form, "Values as PARAM_<NAME>", "params", "name")),
            "screenAction" => area
                .child(self.screen(form))
                .child(self.text(form, "action", "Action", 1, "action_name"))
                .child(self.pairs(form, "Parameters", "params", "Name")),
            "screenData" => {
                let mut area = area
                    .child(self.screen(form))
                    .child(self.pick(
                        form,
                        "op",
                        "Do",
                        &[("load", "Load a value"), ("save", "Save a value")],
                    ))
                    .child(self.text(form, "key", "Key", 1, ""));
                if c["op"] == "save" {
                    area = area
                        .child(self.text(form, "value", "Value", 3, ""))
                        .child(self.check(form, "json", "Parse as JSON"));
                }
                area
            }
            "workflow" => {
                let area = area.child(self.pick(
                    form,
                    "kind",
                    "Runs",
                    &[
                        ("static", "A saved workflow"),
                        ("dynamic", "A dynamic workflow"),
                    ],
                ));
                let area = if c["kind"] == "dynamic" {
                    area.child(self.text(form, "goal", "Goal", 5, "What it should achieve"))
                        .child(self.text(form, "title", "Title", 1, "From its goal"))
                        .child(group("Orchestrator", self.agent(form)))
                } else {
                    area.child(form.pick(
                        Set::field("workflowId"),
                        "Workflow",
                        string(&c["workflowId"]),
                        self.workflows(),
                    ))
                    .child(self.pairs(form, "Inputs", "inputs", "Input"))
                };
                area.child(self.check(form, "wait", "Wait for it to end"))
            }
            "end" => area
                .child(self.text(form, "output", "Output", 4, "{{report.output}}"))
                .child(self.pick(
                    form,
                    "status",
                    "Ends as",
                    &[("completed", "Completed"), ("failed", "Failed")],
                )),
            _ => area,
        }
    }
}
