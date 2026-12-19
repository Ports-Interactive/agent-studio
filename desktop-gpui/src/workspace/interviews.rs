//! Bind one rendered form to one public receipt. Widget contents (including
//! private MCP fields) stay in the entity and never enter the domain model.
use super::*;
use interview::{Interview, Response, Target, Ticket};
use studio_domain::Message;

#[derive(Default)]
pub(super) struct Book {
    forms: HashMap<Key, Entry>,
    drafts: HashMap<String, Vec<Value>>,
}
#[derive(Eq, Hash, PartialEq, Clone)]
struct Key {
    chat: String,
    message: String,
    kind: &'static str,
    request: String,
}
struct Entry {
    form: Entity<Interview>,
    target: Target,
    revision: u64,
    state: String,
    origin: [Value; 3],
}

fn origin(receipt: &Value) -> [Value; 3] {
    ["runId", "mode", "serverName"].map(|k| receipt[k].clone())
}

// Ignore malformed updates before comparing revision numbers. An invalid
// relay event cannot evict the last readable draft or close a later one.
fn draft_question(q: &Value) -> bool {
    q["question"].is_string()
        && q.get("header").is_none_or(Value::is_string)
        && q.get("multiSelect").is_none_or(Value::is_boolean)
        && q.get("isSecret").is_none_or(|v| v == false)
        && q.get("options").is_none_or(|options| {
            options.as_array().is_some_and(|items| {
                items.iter().all(|item| {
                    item["label"].as_str().is_some_and(|s| !s.is_empty())
                        && item.get("description").is_none_or(Value::is_string)
                })
            })
        })
}

impl Book {
    pub(super) fn writing(&self, m: &Message) -> impl Iterator<Item = String> {
        m.run_id
            .as_ref()
            .and_then(|id| self.drafts.get(id))
            .into_iter()
            .flatten()
            .filter(|d| d["closed"] != true)
            .filter_map(|d| d["id"].as_str().map(|id| format!("claude:{id}")))
            .filter(|id| {
                !m.blocks
                    .iter()
                    .filter_map(|b| b.tool())
                    .any(|t| t["id"] == *id && t["status"] != "running")
            })
    }

    pub(super) fn replace_draft(&mut self, run: &str, id: &str) {
        let drafts = self.drafts.entry(run.to_owned()).or_default();
        if let Some(previous) = drafts.iter_mut().find(|d| d["id"] == id) {
            previous["revision"] = json!(
                previous["revision"]
                    .as_u64()
                    .unwrap_or_default()
                    .saturating_add(1)
            );
            previous["closed"] = json!(true);
            previous["questions"] = json!([]);
        } else {
            drafts.push(json!({"id":id,"revision":1,"questions":[],"closed":true}));
        }
    }
    pub(super) fn accept_draft(&mut self, run: &str, mut draft: Value) {
        let Some(id) = draft["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
        else {
            return;
        };
        let Some(rev) = draft["revision"].as_u64().filter(|v| *v > 0) else {
            return;
        };
        if draft.get("closed").is_some_and(|v| !v.is_boolean()) {
            return;
        }
        let Some(questions) = draft["questions"].as_array_mut() else {
            return;
        };
        for (i, q) in questions.iter_mut().enumerate() {
            if !draft_question(q) {
                return;
            }
            q["id"] = json!(format!("q{}", i + 1));
        }
        let drafts = self.drafts.entry(run.to_owned()).or_default();
        if let Some(prev) = drafts.iter_mut().find(|d| d["id"] == id) {
            if prev["closed"] != true && rev > prev["revision"].as_u64().unwrap_or_default() {
                *prev = draft;
            }
        } else {
            drafts.push(draft);
        }
    }
    pub(super) fn finish(&mut self, run: &str) {
        self.drafts.remove(run);
    }
}
impl Workspace {
    fn form_target(&self, chat: &str, m: &Message, receipt: &Value) -> Target {
        let Some(run) = m
            .run_id
            .as_deref()
            .filter(|_| m.running() && receipt["status"] == "pending")
        else {
            return Target::History;
        };
        let conn = m.settings.as_ref().and_then(|v| v.connection_id.as_deref());
        let Some(id) = conn.filter(|id| self.store.meta.fleet.connection(id).is_some()) else {
            return Target::History;
        };
        if self
            .running
            .get(run)
            .is_some_and(|task| task.stopping || task.connection != id)
            || self.local(id) && self.store.owner(run) != Some(chat)
            || self.store.get(chat).and_then(Conversation::active_run) != Some(run)
        {
            return Target::History;
        }
        Target::chat(chat, run, Some(id))
    }
    fn matches_form(&self, key: &Key, entry: &Entry) -> bool {
        let Some(m) = self
            .store
            .get(&key.chat)
            .and_then(Conversation::running)
            .filter(|m| m.id == key.message)
        else {
            return false;
        };
        if key.kind == "writing" {
            return m
                .run_id
                .as_deref()
                .and_then(|run| self.forms.drafts.get(run))
                .is_some_and(|list| {
                    list.iter()
                        .any(|v| v["id"] == key.request && v["closed"] != true)
                });
        }
        m.list(key.kind).iter().any(|r| {
            r["id"] == key.request
                && r["revision"] == entry.revision
                && r["status"] == entry.state
                && origin(r) == entry.origin
                && self.form_target(&key.chat, m, r) == entry.target
        })
    }
    fn valid_answer(&self, key: &Key, ticket: &Ticket) -> bool {
        if self.sync.closing || !self.ready || self.error.is_some() {
            return false;
        }
        let Some(entry) = self.forms.forms.get(key) else {
            return false;
        };
        key.chat == ticket.conversation_id
            && key.request == ticket.request_id
            && entry.revision == ticket.revision
            && entry.target
                == Target::chat(
                    &ticket.conversation_id,
                    &ticket.run_id,
                    ticket.connection_id.as_deref(),
                )
            && self.matches_form(key, entry)
    }
    fn panel_form(&self, id: &str) -> Option<&Entry> {
        self.form_for(&self.active, id)
    }
    fn form_for(&self, owner: &str, id: &str) -> Option<&Entry> {
        let message = self.store.get(owner)?.running()?;
        self.forms.forms.iter().find_map(|(key, e)| {
            (key.chat == owner
                && key.message == message.id
                && key.request == id
                && matches!(&e.target, Target::Chat { .. }))
            .then_some(e)
        })
    }
}

impl Studio {
    pub(super) fn expanded_form(&self, id: &str) -> Div {
        col()
            .w_full()
            .min_w_0()
            .when_some(self.ws().panel_form(id), |d, entry| {
                d.child(entry.form.clone())
            })
    }
    pub(super) fn hide_interviews(&mut self, cx: &mut Context<Self>) {
        let active = self.ws().active.clone();
        self.ws_mut().forms.forms.retain(|key, entry| {
            if key.chat != active {
                return true;
            }
            entry.form.update(cx, |v, cx| v.hide(cx));
            matches!(entry.target, Target::Chat { .. })
        });
    }
    pub(super) fn reconcile_interviews(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let stale = ws
            .forms
            .forms
            .iter()
            .filter(|(key, entry)| match &entry.target {
                Target::History => {
                    (ws.active != key.chat && !self.comparison_visible(&key.chat))
                        || ws.store.get(&key.chat).is_none()
                }
                _ => !ws.matches_form(key, entry),
            })
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        for key in stale {
            if let Some(old) = self.ws_mut().forms.forms.remove(&key) {
                old.form.update(cx, |form, cx| form.close(cx));
            }
        }
        if let Some(Panel::Question(id)) = &self.ws().panel
            && self.ws().panel_form(id).is_none()
        {
            self.dismiss_panel(w, cx);
        }
    }
    pub(super) fn worker_interview(
        &mut self,
        form: Entity<Interview>,
        response: &Response,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ticket = response.ticket();
        let record = self
            .ws()
            .store
            .get(&ticket.conversation_id)
            .and_then(Conversation::running)
            .filter(|m| m.run_id.as_ref() == Some(&ticket.run_id))
            .and_then(|m| {
                ["questions", "elicitations"].into_iter().find_map(|kind| {
                    let r = m.list(kind).iter().find(|r| {
                        r["id"] == ticket.request_id
                            && r["status"] == "pending"
                            && r["revision"] == ticket.revision
                    })?;
                    Some((
                        Key {
                            chat: ticket.conversation_id.clone(),
                            message: m.id.clone(),
                            kind,
                            request: ticket.request_id.clone(),
                        },
                        Entry {
                            form: form.clone(),
                            target: self.ws().form_target(&ticket.conversation_id, m, r),
                            revision: ticket.revision,
                            state: "pending".into(),
                            origin: origin(r),
                        },
                    ))
                })
            });
        if let Some((key, entry)) = record {
            self.ws_mut().forms.forms.insert(key.clone(), entry);
            self.deliver_answer(key, form, response, w, cx)
        } else {
            form.update(cx, |v, cx| v.close(cx));
        }
    }
    fn deliver_answer(
        &mut self,
        key: Key,
        form: Entity<Interview>,
        response: &Response,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ticket = response.ticket().clone();
        if !form.read(cx).current(&ticket) {
            return;
        }
        if !self.ws().valid_answer(&key, &ticket) {
            form.update(cx, |f, cx| f.close(cx));
            self.reconcile_interviews(w, cx);
            return;
        }
        let (command, args) = match response.destination() {
            interview::Destination::Request(method, args) => (method, args),
            interview::Destination::Page(url) => {
                let handle = form.downgrade();
                let finish = move |s: &mut Self,
                                   result: Result<(), String>,
                                   w: &mut Window,
                                   cx: &mut Context<Self>| {
                    if let Some(form) = handle.upgrade().filter(|f| f.read(cx).current(&ticket))
                        && s.ws().valid_answer(&key, &ticket)
                    {
                        form.update(cx, |f, cx| {
                            f.settle(&ticket, result.map(|_| Value::Null), w, cx)
                        });
                        cx.notify();
                    }
                };
                // Private::read checks scheme, host and user info against
                // the 1.x rules. Give the OS a normalized absolute URL.
                let Ok(url) = reqwest::Url::parse(url) else {
                    finish(self, Err("Invalid page.".into()), w, cx);
                    return;
                };
                #[cfg(target_family = "wasm")]
                {
                    // Keep the originating user gesture. noopener may give
                    // back a null window even on a successful handoff.
                    let result = web_sys::window()
                        .ok_or("Page unavailable.".to_string())
                        .and_then(|win| {
                            win.open_with_url_and_target_and_features(
                                url.as_str(),
                                "_blank",
                                "noopener,noreferrer",
                            )
                            .map(|_| ())
                            .map_err(|_| "Could not open page.".to_owned())
                        });
                    finish(self, result, w, cx);
                }
                #[cfg(not(target_family = "wasm"))]
                {
                    let intercept = self.ws().inspect.as_ref().map(probe::Probe::intercept_page);
                    cx.spawn_in(w, async move |weak, app| {
                        let result = app
                            .background_executor()
                            .spawn(async move {
                                intercept.unwrap_or_else(|| {
                                    open::that_detached(url.as_str())
                                        .map_err(|_| "Could not open page.".to_owned())
                                })
                            })
                            .await;
                        let _ = weak.update_in(app, |s, w, cx| finish(s, result, w, cx));
                    })
                    .detach();
                }
                return;
            }
        };
        let complete = matches!(
            response,
            Response::AnswerChat { .. } | Response::Elicitation { .. }
        );
        let handle = form.downgrade();
        self.request(command, args, w, cx, move |s, result, w, cx| {
            let Some(form) = handle.upgrade().filter(|f| f.read(cx).current(&ticket)) else {
                return;
            };
            if !s.ws().valid_answer(&key, &ticket) {
                form.update(cx, |f, cx| f.close(cx));
                return;
            }
            let accepted = result.is_ok() && complete;
            if accepted {
                s.allow_pages(&key.chat);
            }
            form.update(cx, |f, cx| f.settle(&ticket, result, w, cx));
            if accepted
                && s.ws().active == key.chat
                && s.ws().panel == Some(Panel::Question(key.request))
            {
                s.dismiss_panel(w, cx);
            }
            cx.notify();
        });
    }
    fn ensure_form(
        &mut self,
        owner: &str,
        m: &Message,
        kind: &'static str,
        receipt: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let id = receipt["id"].as_str()?.to_string();
        let ws = self.ws();
        let key = Key {
            chat: owner.into(),
            message: m.id.clone(),
            kind,
            request: id.clone(),
        };
        let target = if kind == "writing" {
            Target::Writing
        } else {
            ws.form_target(&key.chat, m, receipt)
        };
        let active = matches!(&target, Target::Chat { .. });
        let revision = receipt["revision"].as_u64().unwrap_or_default();
        let status = receipt["status"].as_str().unwrap_or_default();
        let form = if let Some(entry) = self.ws_mut().forms.forms.get_mut(&key) {
            if entry.target != target
                || entry.revision != revision
                || entry.state != status
                || entry.origin != origin(receipt)
            {
                entry.form.update(cx, |f, cx| {
                    f.set_request(target.clone(), receipt.clone(), w, cx)
                });
                entry.revision = revision;
                entry.target = target;
                entry.state = status.to_owned();
                entry.origin = origin(receipt);
            }
            entry.form.clone()
        } else {
            let motion = self.motion;
            let probe = self.ws().inspect.clone();
            let render_id = format!("approval-{}-{id}", m.id);
            let form = cx.new(|cx| {
                let mut form = Interview::new(target.clone(), receipt.clone(), w, cx)
                    .render_plan(move |text, w, _| {
                        messages::markdown(
                            render_id.clone(),
                            text.to_owned(),
                            Self::compact(w),
                            chat_px(15.).into(),
                            false,
                        )
                        .into_any_element()
                    })
                    .motion(motion);
                if let Some(probe) = probe {
                    form = form.inspect(move |key| probe.bounds(key.into()).into_any_element());
                }
                form
            });
            let owner = key.clone();
            cx.subscribe_in(&form, w, move |s, form, r: &Response, w, cx| {
                s.deliver_answer(owner.clone(), form.clone(), r, w, cx)
            })
            .detach();
            self.ws_mut().forms.forms.insert(
                key,
                Entry {
                    form: form.clone(),
                    target,
                    revision,
                    state: status.to_owned(),
                    origin: origin(receipt),
                },
            );
            form
        };
        if form.read(cx).hidden() {
            return None;
        }
        let expanded = self.ws().active == owner
            && self.ws().panel == Some(Panel::Question(id.clone()))
            && active;
        Some(col().w_full().min_w_0().when(!expanded, |d| d.child(form)))
    }
    pub(super) fn expand_interviews(
        &self,
        owner: &str,
        m: &Message,
        cx: &Context<Self>,
    ) -> Vec<Stateful<Div>> {
        if !m.running() {
            return Vec::new();
        }
        m.list("questions")
            .iter()
            .chain(m.list("elicitations"))
            .filter_map(|r| {
                let id = r["id"].as_str()?.to_owned();
                let entry = self.ws().form_for(owner, &id)?;
                let target = owner.to_owned();
                if !entry.form.read(cx).active()
                    || self.ws().panel == Some(Panel::Question(id.clone()))
                {
                    return None;
                }
                Some(self.symbol(
                    format!("answer-{id}"),
                    "Expand request",
                    "maximize-2",
                    cx,
                    move |s, w, cx| {
                        if s.ws().active != target && s.comparison_visible(&target) {
                            s.select_chat(&target, w, cx);
                        }
                        if s.ws().active == target {
                            s.show_panel(Panel::Question(id.clone()), w, cx)
                        }
                    },
                ))
            })
            .collect()
    }
    pub(super) fn interview_rows(
        &mut self,
        owner: &str,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let mut out = Vec::new();
        let Some(m) = self
            .ws()
            .store
            .get(owner)
            .and_then(|c| c.messages.get(index))
            .cloned()
        else {
            return out;
        };
        if m.role != domain::Role::Assistant {
            return out;
        }
        for q in m.list("questions") {
            if q["status"] == "answered" && !q["planApproval"].is_object() {
                continue;
            }
            out.extend(self.ensure_form(owner, &m, "questions", q, w, cx));
        }
        if m.running()
            && let Some(drafts) = m
                .run_id
                .as_ref()
                .and_then(|run| self.ws().forms.drafts.get(run))
                .cloned()
        {
            for draft in drafts.iter().filter(|d| d["closed"] != true) {
                let id = format!("claude:{}", draft["id"].as_str().unwrap_or_default());
                if m.blocks
                    .iter()
                    .filter_map(|b| b.tool())
                    .any(|t| t["id"] == id && t["status"] != "running")
                {
                    continue;
                }
                out.extend(self.ensure_form(owner, &m, "writing", draft, w, cx));
            }
        }
        for plan in m.list("proposedPlans") {
            if let Some(body) = plan["text"].as_str() {
                let id = format!("proposal-{}-{}", m.id, plan["id"]);
                let text = messages::markdown(
                    id.clone(),
                    body.to_string(),
                    Self::compact(w),
                    self.chat_size,
                    self.motion && m.running(),
                );
                out.push(
                    div()
                        .w_full()
                        .min_w_0()
                        .when_some(self.ws().inspect.as_ref(), |d, probe| {
                            d.relative().child(probe.bounds("proposed-plan".into()))
                        })
                        .child(interview::proposed_plan(
                            SharedString::from(id),
                            text,
                            plan["complete"] == true,
                            m.running(),
                            plan["truncated"] == true,
                        )),
                );
            }
        }
        if !m.list("proposedPlans").is_empty()
            && !self.ws().worker_for(owner, cx)
            && self
                .ws()
                .store
                .get(owner)
                .is_some_and(|c| c.implementable_plan(&m.id))
            && self.check_send(owner).is_ok()
        {
            let id = owner.to_owned();
            let reply = m.id.clone();
            out.push(
                row()
                    .flex_wrap()
                    .gap(zoom_px(10.))
                    .child(title("Implement this plan?", 13., palette().txt))
                    .child(self.pill(
                        "implement-plan",
                        "Yes, implement this plan",
                        true,
                        cx,
                        move |s, w, cx| {
                            if s.ws().worker_for(&id, cx)
                                || s.ws().active != id && !s.comparison_visible(&id)
                            {
                                return;
                            }
                            match s.check_send(&id).and_then(|_| {
                                s.ws_mut().store.implement_plan(&id, &reply, millis())
                            }) {
                                Ok(run) => s.start_send(run, false, w, cx),
                                Err(e) => s.warn(e, cx),
                            }
                        },
                    )),
            );
        }
        for r in m.list("elicitations") {
            out.extend(self.ensure_form(owner, &m, "elicitations", r, w, cx));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Book;
    use serde_json::json;

    #[test]
    fn malformed_drafts_cannot_poison_a_visible_question() {
        let mut forms = Book::default();
        let mut partial = json!({"id":"call","revision":1,
            "questions":[{"header":"Places","question":"Which","options":[],"multiSelect":false}]});
        forms.accept_draft("run", partial.clone());
        for (key, value) in [
            ("question", json!(null)),
            ("options", json!([{"label":""}])),
            ("options", json!([{"label":"Blue","description":[]} ])),
            ("header", json!(false)),
            ("multiSelect", json!(1)),
            ("isSecret", json!(true)),
        ] {
            let mut malformed = partial.clone();
            malformed["revision"] = json!(20);
            malformed["questions"][0][key] = value;
            forms.accept_draft("run", malformed);
            assert_eq!(forms.drafts["run"][0]["revision"], 1);
        }
        let mut malformed = partial.clone();
        malformed["closed"] = json!("false");
        malformed["revision"] = json!(10);
        forms.accept_draft("run", malformed);
        partial["revision"] = json!(2);
        partial["questions"][0]["question"] = json!("Which city?");
        forms.accept_draft("run", partial);
        assert_eq!(
            forms.drafts["run"][0]["questions"][0]["question"],
            "Which city?"
        );
    }

    #[test]
    fn question_drafts_are_ephemeral_ordered_and_run_scoped() {
        let mut forms = Book::default();
        let value = |revision| {
            json!({"id":"call","revision":revision,
            "questions":[{"question":"Choose"}]})
        };
        forms.accept_draft("a", value(2));
        forms.accept_draft("b", value(1));
        forms.accept_draft("a", value(1));
        assert_eq!(forms.drafts["a"][0]["revision"], 2);
        assert_eq!(forms.drafts["a"][0]["questions"][0]["id"], "q1");
        forms.replace_draft("a", "call");
        forms.accept_draft("a", value(4));
        assert_eq!(
            forms.drafts["a"][0],
            json!({"id":"call", "revision":3,
                "questions":[],"closed":true})
        );
        assert_eq!(forms.drafts["b"][0]["revision"], 1);
        forms.finish("a");
        assert!(!forms.drafts.contains_key("a"));
        forms.replace_draft("other", "call");
        forms.accept_draft("other", value(3));
        assert_eq!(forms.drafts["other"][0]["closed"], true);
    }
}
