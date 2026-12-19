use super::*;
use studio_workflow::{OVERLAPS, TRIGGERS};

#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;
#[cfg(target_family = "wasm")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=studioHost,js_name=copy_theme,catch)]
    fn clipboard_write(text: &str) -> Result<js_sys::Promise, JsValue>;
}
fn copy_url(value: &str, cx: &mut Context<Workflows>) {
    #[cfg(not(target_family = "wasm"))]
    {
        cx.write_to_clipboard(ClipboardItem::new_string(value.to_owned()));
        cx.emit(Event::Flash("Copied".into()));
    }
    #[cfg(target_family = "wasm")]
    {
        // Ask while the click is active, and observe immediate browser
        // rejections before yielding control to GPUI.
        let result = clipboard_write(value).map(wasm_bindgen_futures::JsFuture::from);
        cx.spawn(async move |weak, cx| {
            let copied = match result {
                Ok(pending) => pending.await.is_ok(),
                Err(_) => false,
            };
            let note = if copied {
                "Copied"
            } else {
                "Could not copy URL."
            };
            let _ = weak.update(cx, |_, cx| cx.emit(Event::Flash(note.into())));
        })
        .detach();
    }
}
impl Step<'_> {
    fn days(&self, form: &Form<'_, '_>, key: &str) -> Div {
        let selected = values(self.prop(key));
        let p = palette();
        let mut days = row().w_full().flex_wrap().gap(zoom_px(3.));
        for (i, name) in labels::DAYS.iter().enumerate() {
            let active = selected.iter().any(|v| v.as_u64() == Some(i as u64));
            let toggle = Set::Toggle(key.into(), i.to_string());
            let id = SharedString::from(format!("{key}-{i}"));
            days = days.child(
                command(
                    id,
                    *name,
                    if active {
                        ButtonKind::Secondary
                    } else {
                        ButtonKind::Quiet
                    },
                )
                .role(Role::CheckBox)
                .children(if key == "hours/days" {
                    form.marks.item("active-day", i)
                } else {
                    None
                })
                .aria_toggled(if active {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .min_w(ui_px(34.))
                .flex_1()
                .min_h(control_px(if touch_controls() { 40. } else { 30. }))
                .rounded(radius(6.))
                .when(active, |d| {
                    d.bg(rgb(p.fill)).border_color(rgb(p.accent_strong))
                })
                .child(label(
                    *name,
                    12.,
                    if active { p.accent_text } else { p.muted },
                ))
                .on_click(form.cx.listener(move |s, _, w, cx| {
                    s.edit_step(toggle.clone(), (!active).into(), w, cx)
                })),
            );
        }
        days
    }
    fn hours(&self, form: &mut Form<'_, '_>) -> Div {
        let active = self.c["hours"].is_object();
        let mut area = stack()
            .child(self.pick(form, "overlap", "While a run goes on", OVERLAPS))
            .child(form.pick(
                Set::Active,
                "Active",
                if active { "hours" } else { "always" },
                choices(&[("always", "Always"), ("hours", "Days and hours")]),
            ));
        if active {
            let cfg = &self.c["hours"];
            let from = form.text(
                Set::field("hours/from"),
                Text::new("From", string(&cfg["from"])).hint("08:00"),
            );
            let to = form.text(
                Set::field("hours/to"),
                Text::new("To", string(&cfg["to"])).hint("20:00"),
            );
            area = area
                .child(self.days(form, "hours/days"))
                .child(split(from, to))
                .child(label(
                    string(&cfg["timezone"]).to_owned(),
                    12.,
                    palette().muted,
                ));
        }
        area
    }
    fn schedules(&self, form: &mut Form<'_, '_>) -> Div {
        let mut area = stack();
        for (index, schedule) in values(&self.c["schedules"]).iter().enumerate() {
            let key = |name: &str| format!("schedules/{index}/{name}");
            let number = self.number(form, &key("interval"), "Every");
            let units = self.pick(
                form,
                &key("every"),
                "Unit",
                &[
                    ("minutes", "Minutes"),
                    ("hours", "Hours"),
                    ("days", "Days"),
                    ("weeks", "Weeks"),
                ],
            );
            let mut block = card()
                .child(
                    row()
                        .gap(zoom_px(5.))
                        .child(self.check(form, &key("enabled"), "Enabled"))
                        .child(fill_space())
                        .child(discard(form, Set::Remove("schedules", index), "schedule")),
                )
                .child(split(number, units));
            if matches!(string(&schedule["every"]), "days" | "weeks") {
                block = block.child(form.text(
                    Set::field(key("at")),
                    Text::new("At", string(&schedule["at"])).hint("09:00"),
                ));
            }
            if schedule["every"] == "weeks" {
                block = block.child(self.days(form, &key("days")))
            }
            area = area.child(block.child(label(
                string(&schedule["timezone"]).to_owned(),
                12.,
                palette().muted,
            )));
        }
        group(
            "Schedules",
            area.child(add(form, Set::Add("schedules"), "Add schedule")),
        )
    }
    fn inputs(&self, form: &mut Form<'_, '_>) -> Div {
        let mut body = stack();
        for (index, input) in values(&self.c["inputs"]).iter().enumerate() {
            let key = |name: &str| Set::field(format!("inputs/{index}/{name}"));
            let name = string(&input["name"]);
            let remove = discard(form, Set::Remove("inputs", index), name);
            let keybox = form.text(key("name"), Text::new("Name", name).mono().hint("name"));
            let label = form.text(key("label"), Text::new("Label", string(&input["label"])));
            let multiline = input["multiline"] == true;
            let default = form.text(
                key("default"),
                Text::new("Default", string(&input["default"])).rows(if multiline { 3 } else { 1 }),
            );
            let toggle = form.check(key("multiline"), "Multiple lines", multiline);
            body = body.child(
                card()
                    .child(split(keybox, label))
                    .child(default)
                    .child(row().child(toggle).child(fill_space()).child(remove)),
            );
        }
        group(
            "Inputs",
            body.child(add(form, Set::Add("inputs"), "Add input")),
        )
    }
    fn chat(&self, form: &mut Form<'_, '_>) -> Div {
        let c = &self.c["chat"];
        let mut events = col().gap(zoom_px(4.));
        for event in ["completed", "failed", "stopped", "question"] {
            events = events.child(form.check(
                Set::Toggle("chat/events".into(), event.into()),
                labels::event_label(event),
                values(&c["events"]).iter().any(|v| v == event),
            ));
        }
        let env = string(&c["environmentId"]);
        let machine = form.pick(
            Set::field("chat/environmentId"),
            "Computer",
            env,
            self.machines(Some("Any computer")),
        );
        let mut providers = vec![Choice::new("", "Any agent")];
        providers.extend(choices_provider());
        let agent = form.pick(
            Set::field("chat/provider"),
            "Agent",
            string(&c["provider"]),
            providers,
        );
        stack()
            .child(group("In a chat", events))
            .child(split(machine, agent))
            .child(self.folder(
                form,
                "chat",
                nonempty(env, &self.catalog.here),
                string(&c["path"]),
                "Any folder",
            ))
            .child(form.text(
                Set::field("chat/title"),
                Text::new("Title contains", string(&c["title"])).hint("Any title"),
            ))
            .child(self.check(form, "chat/workflowChats", "Include chats workflows start"))
    }
    fn workflow(&self, form: &mut Form<'_, '_>) -> Div {
        let c = &self.c["workflow"];
        let mut workflows = vec![Choice::new("", "Any other workflow")];
        workflows.extend(self.workflows());
        let mut statuses = col().gap(zoom_px(4.));
        for (status, name) in [
            ("completed", "Completes"),
            ("failed", "Fails"),
            ("stopped", "Stops"),
        ] {
            statuses = statuses.child(form.check(
                Set::Toggle("workflow/statuses".into(), status.into()),
                name,
                values(&c["statuses"]).iter().any(|v| v == status),
            ));
        }
        stack()
            .child(form.pick(
                Set::field("workflow/workflowId"),
                "Workflow",
                string(&c["workflowId"]),
                workflows,
            ))
            .child(group("When its run", statuses))
    }
    fn webhook(&self, form: &mut Form<'_, '_>) -> Div {
        let p = palette();
        let cfg = &self.c["webhook"];
        let secret = string(&cfg["secret"]);
        let mut area = stack();
        if let Some(base) = self
            .catalog
            .webhook_base
            .as_deref()
            .filter(|s| !s.is_empty())
        {
            let endpoint = format!(
                "{}/v1/hooks/{}/{}",
                base.trim_end_matches('/'),
                self.draft.id,
                self.node.id
            );
            let display = if secret.is_empty() {
                "No URL".into()
            } else {
                format!("{endpoint}/••••••••")
            };
            let copy = glyph_button("copy-webhook", "Copy the webhook URL", "copy")
                .children(form.marks.at("copy-webhook"));
            let url = format!("{endpoint}/{secret}");
            let copy = if secret.is_empty() {
                inert(copy)
            } else {
                copy.on_click(form.cx.listener(move |_, _, _, cx| copy_url(&url, cx)))
            };
            let reset = glyph_button("new-webhook", "New URL", "rotate-ccw")
                .children(form.marks.at("new-webhook"))
                .on_click(
                    form.cx
                        .listener(|s, _, w, cx| s.edit_step(Set::Secret, true.into(), w, cx)),
                );
            let line = row()
                .w_full()
                .gap(zoom_px(5.))
                .child(
                    label(display, 12., p.txt)
                        .min_w_0()
                        .font_family(code_font())
                        .flex_1()
                        .truncate(),
                )
                .child(copy)
                .child(reset);
            area = area.child(group("URL", line));
        } else {
            area = area.child(label("Webhooks need an updated relay.", 13., p.muted));
        }
        area.child(
            form.text(
                Set::field("webhook/signing"),
                Text::new("Signing secret", string(&cfg["signing"]))
                    .hint("None")
                    .masked(),
            ),
        )
    }
    fn watch(&self, form: &mut Form<'_, '_>) -> Div {
        let c = &self.c["watch"];
        let every = self.number(form, "watch/every", "Every");
        let units = self.pick(
            form,
            "watch/unit",
            "Unit",
            &[("minutes", "Minutes"), ("hours", "Hours")],
        );
        let item = form.text(
            Set::field("watch/id"),
            Text::new("Item id", string(&c["id"])).hint("id"),
        );
        let version = form.text(
            Set::field("watch/version"),
            Text::new("Changes with", string(&c["version"])).hint("The whole item"),
        );
        let mut area = stack()
            .child(self.place(form, "watch"))
            .child(self.script(form, "watch/"))
            .child(split(every, units))
            .child(split(item, version))
            .child(self.check(form, "watch/initial", "Start runs for items already listed"));
        if let Some(status) = self
            .registry
            .index
            .watches
            .get(&format!("{}:{}", self.draft.id, self.node.id))
        {
            let text = if status.looking {
                status.waiting.clone().unwrap_or_else(|| "Looking…".into())
            } else if let Some(error) = &status.error {
                error.clone()
            } else {
                let checked = labels::local_time(
                    status.checked_at.as_deref().unwrap_or_default(),
                    millis(),
                    self.catalog.timezone(),
                );
                format!(
                    "Looked at {checked} · {}",
                    labels::count(status.items.unwrap_or_default() as usize, "item")
                )
            };
            area = area.child(label(
                text,
                12.,
                if status.error.is_some() {
                    palette().alert
                } else {
                    palette().muted
                },
            ));
        }
        area
    }
    pub(super) fn trigger(&self, form: &mut Form<'_, '_>) -> Div {
        let trigger = trigger_of(self.node);
        let options = TRIGGERS
            .iter()
            .map(|&(id, label)| Choice::new(id, label).icon(glyph(&format!("trigger:{id}"))))
            .collect();
        let mut area = stack().child(form.pick(Set::Trigger, "Starts when", trigger, options));
        let details = match trigger {
            "schedule" => self.schedules(form),
            "chat" => self.chat(form),
            "workflow" => self.workflow(form),
            "webhook" => self.webhook(form),
            "computer" => split(
                form.pick(
                    Set::field("computer/environmentId"),
                    "Computer",
                    string(&self.c["computer"]["environmentId"]),
                    self.machines(Some("Any computer")),
                ),
                self.pick(
                    form,
                    "computer/event",
                    "Goes",
                    &[("online", "Online"), ("offline", "Offline")],
                ),
            ),
            "usage" => {
                let mut accounts = vec![Choice::new("", "Any account")];
                accounts.extend(self.catalog.accounts.iter().map(|a| {
                    Choice::new(a.id.clone(), a.name.clone()).detail(labels::join([
                        self.catalog.computer_name(&a.environment),
                        a.provider.as_str(),
                    ]))
                }));
                form.pick(
                    Set::field("usage/connectionId"),
                    "Account",
                    string(&self.c["usage"]["connectionId"]),
                    accounts,
                )
            }
            "watch" => self.watch(form),
            _ => self.inputs(form),
        };
        area = area.child(details);
        if trigger != "manual" {
            area = area.child(rule()).child(self.hours(form));
        }
        area
    }
}
