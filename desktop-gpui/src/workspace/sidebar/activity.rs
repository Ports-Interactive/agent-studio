//! Sidebar model and activity presentation. A busy comparison has one
//! representative reply, but all its members contribute monitors and mail.
use super::*;
use motion::Mark;
use studio_capacity::RowState;
use studio_domain::replies::{format_model_name, reply_model_name};
use studio_usage as quota;

// Stream updates change the content of an existing reply, not the order or
// running membership of messages. Store::edit, start, finish, removals and
// incoming sync advance navigation_revision. Keep only indices for rows we
// actually draw so a blinking status never scans every historical message.
#[derive(Default)]
pub(super) struct Replies(std::cell::RefCell<Cache>);
#[derive(Default)]
struct Cache {
    revision: u64,
    rows: HashMap<String, Positions>,
}
#[derive(Default)]
struct Positions {
    running: Vec<usize>,
    latest: Option<usize>,
}
pub(super) struct Reply<'a> {
    pub(super) chat: &'a Conversation,
    pub(super) live: Option<&'a domain::Message>,
    latest: Option<&'a domain::Message>,
    plan: Option<crate::history::PlanProgress<'a>>,
}
impl Positions {
    fn new(chat: &Conversation) -> Self {
        let mut ids = Self::default();
        for (i, m) in chat.messages.iter().enumerate().rev() {
            if m.running() {
                ids.running.push(i);
            }
            if ids.latest.is_none() && m.role == domain::Role::Assistant && m.settings.is_some() {
                ids.latest = Some(i);
            }
        }
        ids
    }
    fn read<'a>(&self, chat: &'a Conversation) -> Reply<'a> {
        let mut live = self
            .running
            .iter()
            .filter_map(|&i| chat.messages.get(i).map(Arc::as_ref))
            .filter(|m| m.running());
        Reply {
            chat,
            live: live.clone().next(),
            latest: self
                .latest
                .and_then(|i| chat.messages.get(i))
                .map(Arc::as_ref),
            plan: live.find_map(|m| crate::history::plan_progress(m).filter(|p| p.total > 0)),
        }
    }
}
impl Replies {
    pub(super) fn read<'a>(&self, revision: u64, chat: &'a Conversation) -> Reply<'a> {
        let mut cache = self.0.borrow_mut();
        if cache.revision != revision {
            cache.revision = revision;
            cache.rows.clear();
        }
        if let Some(row) = cache.rows.get(&chat.id) {
            return row.read(chat);
        }
        let row = Positions::new(chat);
        let reply = row.read(chat);
        cache.rows.insert(chat.id.clone(), row);
        reply
    }
}

pub(super) struct Uses<'a> {
    model: String,
    provider: Provider,
    connection: Option<&'a str>,
}

impl<'a> Uses<'a> {
    pub(super) fn of(summary: &Reply<'a>) -> Self {
        let settings = &summary.chat.settings;
        if let Some(m) = summary.live
            && let Some(run) = &m.settings
        {
            return Self {
                model: reply_model_name(m),
                provider: run.provider,
                connection: run
                    .connection_id
                    .as_deref()
                    .or(settings.connection_id.as_deref()),
            };
        }
        let same = summary.latest.filter(|m| {
            m.settings
                .as_ref()
                .is_some_and(|s| s.provider == settings.provider && s.model == settings.model)
        });
        Self {
            model: same.map_or_else(|| format_model_name(&settings.model), reply_model_name),
            provider: settings.provider,
            connection: settings.connection_id.as_deref(),
        }
    }
    pub(super) fn describe(&self, ws: &Workspace) -> String {
        self.connection
            .and_then(|id| ws.store.meta.fleet.owner(id))
            .map_or_else(
                || self.model.clone(),
                |a| format!("{} · {}", self.model, a.name),
            )
    }
    pub(super) fn draw(self, ws: &Workspace, description: String) -> Stateful<Div> {
        let color = self.connection.and_then(|id| ws.row_color(id));
        model_mark(&self.model, self.provider.id(), color, MarkShape::Sidebar)
            .id("chat-uses")
            .absolute()
            .left(control_px(7.) - zoom_px(1.))
            .tooltip(move |w, cx| Tooltip::new(description.clone()).build(w, cx))
    }
}

#[derive(Default)]
struct Monitoring {
    running: usize,
    acting: bool,
}
impl Monitoring {
    fn add(&mut self, local: Option<&Value>, elsewhere: bool) {
        if let Some(work) = local {
            self.acting |= work["monitored"] == true;
            if let Some(rows) = work["runs"].as_array() {
                self.running += rows.iter().filter(|run| run["kind"] == "monitor").count();
            }
        } else if elsewhere {
            self.running += 1;
        }
    }
    fn note(&self) -> Option<String> {
        match self.running {
            0 if self.acting => Some("Acting on its monitor".into()),
            0 => None,
            1 => Some("Monitor still running".into()),
            n => Some(format!("{n} monitors still running")),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Glyph {
    Compact,
    Snooze,
    Limit,
    Monitor,
    Broker,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tail {
    Question,
    Rest,
    Time,
}
fn layout(s: RowState, broker: bool, live: bool) -> (Option<Glyph>, Option<Tail>) {
    if s.asking {
        return (None, Some(Tail::Question));
    }
    let glyph = if s.compacting {
        Some(Glyph::Compact)
    } else if s.snoozed {
        Some(Glyph::Snooze)
    } else if s.limited {
        Some(Glyph::Limit)
    } else if broker {
        Some(Glyph::Broker)
    } else if s.monitored {
        Some(Glyph::Monitor)
    } else {
        None
    };
    let tail = if glyph.is_none() && s.resting {
        Some(Tail::Rest)
    } else {
        live.then_some(Tail::Time)
    };
    (glyph, tail)
}

#[derive(Default)]
pub(super) struct Activity {
    pub(super) notes: Vec<String>,
    parts: Vec<AnyElement>,
    pub(super) tick: Option<u64>,
}

impl Activity {
    pub(super) fn attach(self, button: Stateful<Div>) -> Stateful<Div> {
        button.children(self.parts)
    }

    pub(super) fn read(
        s: &Studio,
        summary: &Reply<'_>,
        ids: &[&str],
        active: bool,
        cx: &Context<Studio>,
    ) -> Self {
        let ws = s.ws();
        let now = millis();
        let chat = summary.chat;
        let live = summary.live;
        let mut watches = Monitoring::default();
        if live.is_none() {
            for id in ids {
                watches.add(
                    ws.work.background.get(*id),
                    ws.alerts.reports.keeper(id, now).is_some(),
                );
            }
        }
        let monitor = watches.note();
        let snoozed = ws.store.snooze(&chat.id, 0).is_some();
        let until = live.and_then(|m| m.get("resting")["until"].as_i64());
        let state = RowState {
            asking: live.is_some_and(studio_alerts::awaiting_answer),
            // A /compact command labels the reply immediately. Its sidebar
            // glyph starts with the provider's first running marker.
            compacting: live.is_some_and(|m| {
                m.list("compactions")
                    .iter()
                    .any(|c| c["status"] == "running")
            }),
            snoozed: live.is_none() && snoozed,
            limited: live.is_none() && quota::at_limit(chat, now),
            monitored: monitor.is_some(),
            resting: until.is_some(),
        };
        let mut a = Self::default();
        let plan = summary.plan.as_ref();
        if let Some(p) = plan {
            a.notes.push(if p.count > p.complete {
                format!("Plan step {} of {}", p.count, p.total)
            } else {
                format!("{} of {} plan steps complete", p.complete, p.total)
            });
        }
        let unseen =
            ids.iter().any(|id| ws.alerts.tracker.unseen(id)) && !state.limited && !state.monitored;
        if unseen && live.is_none() {
            a.notes.push("New reply".into())
        }
        a.notes.extend(monitor);
        if snoozed {
            a.notes.push("Snoozed".into())
        }
        if state.limited {
            a.notes.extend(quota::limit_notes(chat, now));
        }
        if state.compacting {
            a.notes.push("Compacting context".into())
        }
        if unseen && live.is_some() {
            a.notes.push("New message".into())
        }
        if state.resting {
            a.notes.push(crate::history::resting(until, now as i64));
        }
        if state.asking {
            a.notes.push("Waiting for an answer".into())
        }

        let pc = s.capacity_status(ids, state, cx);
        let (glyph, tail) = layout(state, pc.mark.is_some(), live.is_some());
        if let Some(probe) = &ws.inspect {
            let (count, total) = plan
                .as_ref()
                .map_or((0, 0), |plan| (plan.count, plan.total));
            let code = match glyph {
                None => "none",
                Some(Glyph::Compact) => "compact",
                Some(Glyph::Monitor) => "monitor",
                Some(Glyph::Limit) => "limit",
                Some(Glyph::Snooze) => "snooze",
                Some(Glyph::Broker) => "pc",
            };
            let label = match tail {
                None => "none",
                Some(Tail::Question) => "question",
                Some(Tail::Time) => "timer",
                Some(Tail::Rest) => "rest",
            };
            a.parts.push(
                probe
                    .bounds(
                        format!(
                            "nav-status/{}/{code}/{label}/{count}/{total}/{}",
                            chat.id, unseen as u8
                        )
                        .into(),
                    )
                    .into_any_element(),
            );
        }
        a.parts.extend(pc.mail);
        a.notes.extend(pc.notes);
        let p = palette();

        let quiet = if active { p.muted } else { p.dim };
        match glyph {
            Some(Glyph::Broker) => a.parts.extend(pc.mark),
            Some(Glyph::Compact) => a.parts.push(Mark::Compact.draw(s, &chat.id, cx)),
            Some(Glyph::Monitor) => a.parts.push(Mark::Monitor.draw(s, &chat.id, cx)),
            Some(Glyph::Snooze) => a
                .parts
                .push(icon("alarm-clock", 14., quiet).into_any_element()),
            Some(Glyph::Limit) => {
                let left = chat
                    .messages
                    .last()
                    .and_then(|m| quota::limit_wait(m, Some(chat.settings.provider)))
                    .map_or(100, |w| quota::limit_left(&w, now));
                a.parts.push(rows::limit_mark(left, 14.).into_any_element());
                a.tick = Some(60_000);
            }
            None => {}
        }
        // A tick must not move its neighbouring glyphs when 1 becomes 2.
        static DIGITS: std::sync::LazyLock<FontFeatures> =
            std::sync::LazyLock::new(|| FontFeatures(Arc::new([("tnum".into(), 1)].into())));
        let number = |text: String, color| {
            label(text, 11., color)
                .font_features(DIGITS.clone())
                .font_weight(FontWeight::MEDIUM)
                .flex_none()
                .into_any_element()
        };
        if let Some(pn) = plan {
            a.parts
                .push(number(format!("{}/{}", pn.count, pn.total), p.muted));
        }
        match tail {
            Some(Tail::Question) => a.parts.push(Mark::Question.draw(s, &chat.id, cx)),
            Some(Tail::Rest) => a.parts.push(icon("moon", 14., quiet).into_any_element()),
            Some(Tail::Time) => {
                if let Some(at) = live.and_then(|m| domain::timestamp(&m.created_at)) {
                    a.parts.push(number(
                        crate::history::elapsed(now.saturating_sub(at)),
                        p.accent_text,
                    ));
                    a.tick = Some(1_000);
                } else {
                    a.parts.push(Mark::Spinner.draw(s, &chat.id, cx));
                }
            }
            None => {}
        }
        if unseen {
            a.parts.push(
                center()
                    .flex_none()
                    .size(control_px(14.))
                    .rounded_full()
                    .bg(rgba(token_rgba("success-soft")))
                    .child(div().size(control_px(8.)).rounded_full().bg(rgb(p.green)))
                    .into_any_element(),
            );
        }
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn streaming_plans_read_new_content_without_retaining_or_rescanning_the_chat() {
        let mut chat = Conversation::new(Settings::default(), None, 1);
        for i in 1..=2500 {
            let mut m = domain::Message::reply(Settings::default(), i);
            m.status = Status::Complete;
            chat.messages.push(Arc::new(m));
        }
        chat.messages
            .push(Arc::new(domain::Message::reply(Settings::default(), 2501)));
        let cache = Replies::default();
        let a = cache.read(7, &chat);
        assert!(a.live.is_some() && a.plan.is_none());
        let m =
            Arc::get_mut(chat.messages.last_mut().unwrap()).expect("sidebar kept a message alive");
        m.extra.insert(
            "plan".into(),
            json!({"steps":[{"status":"running"},{"status":"pending"}]}),
        );
        let b = cache.read(7, &chat);
        let progress = b.plan.unwrap();
        assert_eq!((progress.count, progress.total), (1, 2));
        let m = Arc::get_mut(chat.messages.last_mut().unwrap()).unwrap();
        m.status = Status::Complete;
        let done = cache.read(8, &chat);
        assert!(done.live.is_none() && done.plan.is_none());
        chat.messages
            .push(Arc::new(domain::Message::reply(Settings::default(), 2502)));
        assert_eq!(
            cache.read(9, &chat).live.unwrap().id,
            chat.messages.last().unwrap().id
        );
    }

    #[test]
    fn preserves_reported_alias_and_running_account_until_reply_ends() {
        let next = Settings {
            provider: Provider::Claude,
            model: "opus".into(),
            connection_id: Some("next".into()),
            ..Default::default()
        };
        let current = Settings {
            connection_id: Some("before".into()),
            ..next.clone()
        };
        let mut chat = Conversation::new(next, None, 1);
        let mut reply = domain::Message::reply(current, 2);
        reply.extra.insert("modelName".into(), json!("Opus 5.5"));
        chat.messages.push(Arc::new(reply));
        let at = Uses::of(&Positions::new(&chat).read(&chat));
        assert_eq!(at.connection, Some("before"));
        assert_eq!(at.model, "Opus 5.5");
        Arc::make_mut(&mut chat.messages[0]).status = Status::Complete;
        chat.messages
            .push(Arc::new(domain::Message::user("next question".into(), 3)));
        let at = Uses::of(&Positions::new(&chat).read(&chat));
        assert_eq!(at.connection, Some("next"));
        assert_eq!(at.model, "Opus 5.5");
        chat.settings.model = "sonnet".into();
        assert_eq!(
            Uses::of(&Positions::new(&chat).read(&chat)).model,
            format_model_name("sonnet")
        );
        chat.messages
            .push(Arc::new(domain::Message::reply(Settings::default(), 4)));
        assert_eq!(
            Uses::of(&Positions::new(&chat).read(&chat)).connection,
            Some("next")
        );
    }

    #[test]
    fn comparison_sums_owned_and_remote_watches_without_duplication() {
        let mut w = Monitoring::default();
        w.add(
            Some(&json!({"runs":[{"kind":"command"}],"monitored":true})),
            true,
        );
        assert_eq!(w.note().unwrap(), "Acting on its monitor");
        w.add(None, true);
        assert_eq!(w.note().unwrap(), "Monitor still running");
        w.add(
            Some(&json!({"runs":[{"kind":"monitor"},{"kind":"command"},{"kind":"monitor"}]})),
            true,
        );
        assert_eq!(w.note().unwrap(), "3 monitors still running");
    }

    #[test]
    fn a_row_has_at_most_one_activity_before_its_plan_and_tail() {
        let mut state = RowState::default();
        assert_eq!(layout(state, false, false), (None, None));
        assert_eq!(layout(state, false, true), (None, Some(Tail::Time)));
        state.resting = true;
        assert_eq!(layout(state, false, true), (None, Some(Tail::Rest)));
        assert_eq!(
            layout(state, true, true),
            (Some(Glyph::Broker), Some(Tail::Time))
        );
        state.compacting = true;
        assert_eq!(
            layout(state, false, true),
            (Some(Glyph::Compact), Some(Tail::Time))
        );
        state.asking = true;
        assert_eq!(layout(state, false, true), (None, Some(Tail::Question)));
        let mut idle = RowState {
            monitored: true,
            ..Default::default()
        };
        assert_eq!(layout(idle, false, false), (Some(Glyph::Monitor), None));
        assert_eq!(layout(idle, true, false), (Some(Glyph::Broker), None));
        idle.limited = true;
        assert_eq!(layout(idle, false, false), (Some(Glyph::Limit), None));
        idle.snoozed = true;
        assert_eq!(layout(idle, false, false), (Some(Glyph::Snooze), None));
    }
}
