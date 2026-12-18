use super::*;

impl Workspace {
    fn waiting(&self, id: &str) -> Option<(&str, &str, &Value)> {
        let message = self.selected()?.running()?;
        let run = message.run_id.as_deref()?;
        let task = self.running.get(run)?;
        if task.stopping {
            return None;
        }
        let waiting = message
            .list("questions")
            .iter()
            .find(|q| q["id"] == id && q["status"] == "pending")?;
        Some((run, &task.connection, waiting))
    }
}
impl Studio {
    pub(super) fn prepare_questions(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some((_, _, q)) = self.ws().waiting(id) else {
            return;
        };
        let Some(questions) = q["questions"].as_array().cloned() else {
            return;
        };
        for (i, question) in questions.iter().enumerate() {
            let key = format!("{id}-{i}");
            if self.ws().answer_fields.contains_key(&key) {
                continue;
            }
            let input = cx.new(|cx| InputState::new(w, cx));
            let owner = key.clone();
            let multi = question["multiSelect"] == true;
            cx.subscribe_in(&input, w, move |s, entity, event: &InputEvent, _, cx| {
                if !multi
                    && matches!(event, InputEvent::Change)
                    && !entity.read(cx).value().trim().is_empty()
                {
                    s.ws_mut().answers.remove(&owner);
                }
                cx.notify();
            })
            .detach();
            self.ws_mut().answer_fields.insert(key, input);
        }
    }
    fn answer_questions(&mut self, skip: bool, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(Panel::Question(id)) = ws.panel.clone() else {
            return;
        };
        let Some((run, conn, request)) = ws.waiting(&id) else {
            return;
        };
        let Some(questions) = request["questions"].as_array() else {
            return;
        };
        let pending = format!("answer-{id}");
        if ws.requests.contains_key(&pending) {
            return;
        }
        let count = questions.len();
        let mut answers = Vec::new();
        if !skip {
            for (index, q) in questions.iter().enumerate() {
                let key = format!("{id}-{index}");
                let mut values = ws.answers.get(&key).cloned().unwrap_or_default();
                if let Some(field) = ws.answer_fields.get(&key) {
                    let text = field.read(cx).value().trim().to_owned();
                    if !text.is_empty() && !values.contains(&text) {
                        values.push(text);
                    }
                }
                if values.is_empty() {
                    self.ws_mut().question_steps.insert(id, index);
                    self.ws_mut().warning = Some("Answer each question before submitting.".into());
                    return;
                }
                answers.push(json!({"id":q["id"],"values":values}));
            }
        }
        let payload = json!({"runId":run,"connectionId":conn,"answer":{"requestId":id,"answers":answers,"skipped":skip}});
        self.ws_mut().requests.insert(pending.clone(), id.clone());
        self.request("answer_question", payload, w, cx, move |s, r, w, cx| {
            s.ws_mut().requests.remove(&pending);
            if let Err(e) = r {
                s.warn(e, cx);
                return;
            }
            let ws = s.ws_mut();
            for i in 0..count {
                let key = format!("{id}-{i}");
                ws.answers.remove(&key);
                ws.answer_fields.remove(&key);
            }
            ws.question_steps.remove(&id);
            if ws.panel == Some(Panel::Question(id)) {
                ws.warning = None;
                s.dismiss_panel(w, cx);
            }
        });
    }
    pub(super) fn question_view(&self, id: &str, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let Some((_, _, request)) = ws.waiting(id) else {
            return label("This request has ended.", 13., p.muted);
        };
        let Some(questions) = request["questions"].as_array().filter(|q| !q.is_empty()) else {
            return label("No questions.", 13., p.muted);
        };
        let step = ws
            .question_steps
            .get(id)
            .copied()
            .unwrap_or(0)
            .min(questions.len() - 1);
        let q = &questions[step];
        let mut content = col().w_full().gap(zoom_px(9.));
        if let Some(e) = &ws.warning {
            content = content.child(label(e.clone(), 13., p.orange));
        }
        if questions.len() > 1 {
            let mut steps = row()
                .id("steps")
                .w_full()
                .gap(zoom_px(3.))
                .overflow_x_scroll();
            for i in 0..questions.len() {
                let id = id.to_owned();
                steps = steps.child(
                    self.action(
                        format!("step-{i}"),
                        format!("Question {}", i + 1),
                        cx,
                        move |s, _, _| {
                            s.ws_mut().question_steps.insert(id.clone(), i);
                        },
                    )
                    .size(control_px(30.))
                    .justify_center()
                    .when(i == step, |d| d.bg(rgba(p.active)))
                    .child(title(
                        (i + 1).to_string(),
                        13.,
                        if i == step { p.accent } else { p.sub },
                    )),
                );
            }
            content = content
                .child(label(
                    format!("{} of {}", step + 1, questions.len()),
                    12.,
                    p.muted,
                ))
                .child(steps);
        }
        let key = format!("{id}-{step}");
        let multiple = q["multiSelect"] == true;
        content = content
            .child(title(
                q["header"].as_str().unwrap_or_default().to_owned(),
                13.,
                p.muted,
            ))
            .child(label(
                q["question"].as_str().unwrap_or_default().to_owned(),
                14.,
                p.txt,
            ));
        for (i, choice) in q["options"].as_array().into_iter().flatten().enumerate() {
            let name = choice["label"].as_str().unwrap_or_default().to_owned();
            let checked = ws
                .answers
                .get(&key)
                .is_some_and(|list| list.contains(&name));
            let option = name.clone();
            let k = key.clone();
            let detail = choice["description"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            content = content.child(
                self.action(format!("answer-{i}"), name.clone(), cx, move |s, w, cx| {
                    let answers = s.ws_mut().answers.entry(k.clone()).or_default();
                    if !multiple {
                        answers.clear();
                    }
                    if answers.contains(&option) {
                        answers.retain(|v| v != &option);
                    } else {
                        answers.push(option.clone());
                    }
                    if !multiple && let Some(input) = s.ws().answer_fields.get(&k) {
                        input.update(cx, |f, cx| f.set_value("", w, cx));
                    }
                })
                .w_full()
                .gap(zoom_px(9.))
                .p(zoom_px(9.))
                .border_1()
                .border_color(rgb(if checked { p.accent } else { p.line }))
                .child(icon(
                    if multiple {
                        if checked { "square-check" } else { "square" }
                    } else if checked {
                        "circle-dot"
                    } else {
                        "circle"
                    },
                    15.,
                    if checked { p.accent } else { p.muted },
                ))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(title(name, 13., p.txt))
                        .when(!detail.is_empty(), |d| d.child(label(detail, 12., p.muted))),
                ),
            );
        }
        if let Some(field) = ws.answer_fields.get(&key) {
            content = content.child(self.input_box(field, "Other answer"));
        }
        let mut footer = row()
            .w_full()
            .gap(zoom_px(6.))
            .child(self.pill("skip", "Skip questions", false, cx, |s, w, cx| {
                s.answer_questions(true, w, cx)
            }))
            .child(fill_space());
        if step > 0 {
            let back = id.to_owned();
            footer = footer.child(self.pill("previous", "Back", false, cx, move |s, _, _| {
                s.ws_mut().question_steps.insert(back.clone(), step - 1);
            }));
        }
        if step + 1 < questions.len() {
            let next = id.to_owned();
            footer = footer.child(self.pill("forward", "Next", true, cx, move |s, _, _| {
                s.ws_mut().question_steps.insert(next.clone(), step + 1);
            }));
        } else {
            footer = footer.child(self.pill("submit-answers", "Submit", true, cx, |s, w, cx| {
                s.answer_questions(false, w, cx)
            }));
        }
        content.child(footer)
    }
}
