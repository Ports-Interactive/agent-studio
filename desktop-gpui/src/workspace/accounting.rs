//! One ordered report stream per workspace. All expensive attribution and
//! time-series work is owned by studio-usage, on a thread or Web Worker.
use super::*;
use crate::reports::{Event as UiEvent, Page as ReportPage, Reports};
use studio_usage::{
    LimitUseEstimate, ReportAction as Job, ReportEvent as ResultEvent, ReportWorker,
};

#[derive(Default)]
struct SpendReading {
    source: std::sync::Weak<Conversation>,
    ticket: Option<u64>,
    sent: Option<u64>,
    estimates: std::sync::Weak<Vec<studio_usage::LimitUse>>,
    totals: Vec<studio_usage::LimitTotal>,
    result: Option<Result<studio_usage::ChatSpend, String>>,
}

impl SpendReading {
    fn close(&mut self) {
        self.sent = None;
        self.estimates = Default::default();
        self.totals.clear();
        self.source = std::sync::Weak::new();
        self.result = None;
        // Retain only the in-flight id. A late worker answer belongs to
        // this prior selection, including if the chat id is later reused.
    }

    fn select(&mut self, source: &Arc<Conversation>) -> bool {
        if self.source.as_ptr() == Arc::as_ptr(source) {
            return false;
        }
        self.source = Default::default();
        self.result = None;
        if self.ticket.is_some() {
            return false;
        }
        self.source = Arc::downgrade(source);
        true
    }

    fn settle(&mut self, ticket: u64, answer: Result<studio_usage::ChatSpend, String>) {
        if self.ticket == Some(ticket) {
            self.ticket = None;
            if self.source.strong_count() > 0 {
                self.result = Some(answer);
            }
        }
    }
}

impl Workspace {
    pub(super) fn inspect_spend(&mut self) {
        let visible = self.ready
            && self.page == Page::Chats
            && matches!(
                self.panel,
                Some(Panel::Usage | Panel::ResetCredit { usage: true, .. })
            )
            && matches!(self.settings().provider, Provider::Claude | Provider::Codex);
        let Some(r) = self.reports.as_mut() else {
            return;
        };
        if !visible {
            r.spend.close();
            return;
        }
        let Some(chat) = self.store.snapshot(&self.active) else {
            r.spend.close();
            return;
        };
        // Reuse the per-window totals until the worker publishes a change.
        let uses = r.estimates.by_chat.get(&self.active);
        if let Some(source) = uses {
            if r.spend.estimates.as_ptr() != Arc::as_ptr(source) {
                r.spend.totals = studio_usage::limit_totals(source);
                r.spend.estimates = Arc::downgrade(source);
            }
        } else {
            r.spend.estimates = Default::default();
            r.spend.totals.clear();
        }
        // Once per coalesced ledger revision while streaming, then once
        // more on completion. No repeated scans on animation frames.
        if r.pending && r.queued.contains(&chat.id) && r.spend.sent == Some(r.sent) {
            return;
        }
        if !r.spend.select(&chat) {
            return;
        }
        r.spend.sent = Some(r.sent);
        r.revision += 1;
        let id = r.revision;
        r.spend.ticket = Some(id);
        if let Err(error) = r.worker.send(Job::Spend { id, chat }) {
            r.spend.settle(id, Err(error));
        }
    }

    pub(super) fn spend_limits(&self) -> &[studio_usage::LimitTotal] {
        self.reports
            .as_ref()
            .map_or(&[], |r| r.spend.totals.as_slice())
    }

    pub(super) fn spend(&self) -> Option<Result<&studio_usage::ChatSpend, &str>> {
        let r = self.reports.as_ref()?;
        let chat = self.store.get(&self.active)?;
        if !std::ptr::eq(r.spend.source.as_ptr(), chat) {
            return None;
        }
        r.spend
            .result
            .as_ref()
            .map(|v| v.as_ref().map_err(|e| e.as_str()))
    }
}

struct Reading {
    source: std::sync::Weak<domain::Message>,
    ticket: u64,
    result: Option<Result<studio_usage::Receipt, String>>,
}

pub(super) struct Accounting {
    spend: SpendReading,
    receipts: HashMap<String, HashMap<String, Reading>>,
    awaiting: HashMap<u64, (String, String)>,
    pub(super) view: Entity<Reports>,
    worker: ReportWorker,
    revision: u64,
    queued: HashSet<String>,
    pending: bool,
    sent: u64,
    pub(super) estimates: LimitUseEstimate,
    time: Option<String>,
    waiting: Option<(String, Option<String>)>,
}
impl Accounting {
    pub(super) fn holds_chat(&self, id: &str) -> bool {
        self.time.as_deref() == Some(id)
            || self.waiting.as_ref().is_some_and(|(key, _)| key == id)
            || self.queued.contains(id)
            || self.awaiting.values().any(|(key, _)| key == id)
    }
    fn settle(&mut self, id: u64, result: Result<studio_usage::Receipt, String>) {
        if let Some((chat, reply)) = self.awaiting.remove(&id)
            && let Some(record) = self.receipts.get_mut(&chat).and_then(|m| m.get_mut(&reply))
            && record.ticket == id
        {
            record.result = Some(result);
        }
    }
    pub(super) fn reading(
        &self,
        chat: &str,
        message: &str,
    ) -> Option<Result<&studio_usage::Receipt, &str>> {
        self.receipts
            .get(chat)?
            .get(message)?
            .result
            .as_ref()
            .map(|r| r.as_ref().map_err(String::as_str))
    }
}
impl Workspace {
    pub(super) fn clear_receipts(&mut self, id: &str) {
        if let Some(r) = &mut self.reports {
            r.receipts.remove(id);
            r.awaiting.retain(|_, (chat, _)| chat != id);
        }
    }
    pub(super) fn inspect_reply(&mut self, owner: &str, index: usize, cx: &App) {
        let Some(r) = self.reports.as_mut() else {
            return;
        };
        let Some(chat) = self.store.get(owner) else {
            return;
        };
        let Some(m) = chat.messages.get(index) else {
            return;
        };
        if m.role != domain::Role::Assistant || m.running() {
            return;
        }
        if !self.work.history.read(cx).usage_open(&chat.id, &m.id) {
            if let Some(items) = r.receipts.get_mut(&chat.id)
                && let Some(entry) = items.remove(&m.id)
            {
                r.awaiting.remove(&entry.ticket);
            }
            return;
        }
        if r.receipts
            .get(&chat.id)
            .and_then(|items| items.get(&m.id))
            .is_some_and(|r| r.source.as_ptr() == Arc::as_ptr(m))
        {
            return;
        }
        let Some(snapshot) = self.store.snapshot(&chat.id) else {
            return;
        };
        r.revision += 1;
        let id = r.revision;
        let entry = Reading {
            ticket: id,
            source: Arc::downgrade(m),
            result: None,
        };
        r.receipts
            .entry(chat.id.clone())
            .or_default()
            .insert(m.id.clone(), entry);
        r.awaiting.insert(id, (chat.id.clone(), m.id.clone()));
        if let Err(e) = r.worker.send(Job::Inspect {
            id,
            chat: snapshot,
            reply_id: m.id.clone(),
        }) {
            r.settle(id, Err(e));
        }
    }

    pub(super) fn time_overlay(&self) -> bool {
        self.reports.as_ref().is_some_and(|r| r.time.is_some())
    }
    fn submit_reports(&mut self) -> Result<(), String> {
        let Some(r) = self.reports.as_mut() else {
            return Ok(());
        };
        r.revision += 1;
        let changed = r
            .queued
            .drain()
            .filter_map(|id| self.store.snapshot(&id))
            .collect();
        r.pending = false;
        r.worker.send(Job::Sync {
            id: r.revision,
            changed,
            order: self.store.order().to_vec(),
            fleet: Arc::new(self.store.meta.fleet.clone()),
            live: self.usage.readings.raw().values().cloned().collect(),
            now_ms: millis(),
        })?;
        r.sent = r.revision;
        Ok(())
    }
    /// Coalesce successive saves of a streaming reply. Do not drop LimitChanges
    /// received while waiting, including deltas from earlier sync revisions.
    pub(super) fn report_changes(&mut self, items: &[Arc<Conversation>], cx: &mut Context<Studio>) {
        let Some(r) = self.reports.as_mut() else {
            return;
        };
        for c in items {
            r.queued.insert(c.id.clone());
            if r.time.as_deref() == Some(c.id.as_str())
                && let Some(chat) = self.store.snapshot(&c.id)
            {
                r.view.update(cx, |v, cx| v.update_chat(chat, cx))
            }
        }
        if r.pending {
            return;
        }
        r.pending = true;
        let id = r.view.entity_id();
        let sent = r.sent;
        cx.spawn(async move |weak, app| {
            app.background_executor()
                .timer(Duration::from_millis(280))
                .await;
            let _ = weak.update(app, |s, cx| {
                if s.ws()
                    .reports
                    .as_ref()
                    .is_some_and(|r| r.view.entity_id() == id && r.pending && r.sent == sent)
                    && let Err(e) = s.ws_mut().submit_reports()
                {
                    s.warn(e, cx)
                }
                s.ws_mut().settle_work(cx);
            });
        })
        .detach();
    }
}

impl Studio {
    pub(super) fn start_reports(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (worker, out) = match ReportWorker::new() {
            Ok(v) => v,
            Err(e) => return self.warn(e, cx),
        };
        let probe = self.ws().inspect.clone();
        let view = cx.new(|cx| {
            let v = Reports::new(w, cx);
            if let Some(mark) = probe {
                v.inspect(move |id| mark.bounds(id.into()).into_any_element(), cx)
            } else {
                v
            }
        });
        let instance = view.entity_id();
        cx.subscribe_in(&view, w, move |s, _, event: &UiEvent, w, cx| {
            if s.ws()
                .reports
                .as_ref()
                .is_some_and(|r| r.view.entity_id() == instance)
            {
                s.report_request(event.clone(), w, cx)
            }
        })
        .detach();
        let queued = self.ws().store.order().iter().cloned().collect();
        self.ws_mut().reports = Some(Accounting {
            spend: Default::default(),
            receipts: Default::default(),
            awaiting: Default::default(),
            view,
            worker,
            queued,
            revision: 0,
            pending: false,
            sent: 0,
            estimates: Default::default(),
            time: None,
            waiting: None,
        });
        if let Err(e) = self.ws_mut().submit_reports() {
            self.warn(e, cx)
        }
        cx.spawn(async move |weak, app| {
            while let Ok(event) = out.recv().await {
                let keep = weak.update(app, |s, cx| {
                    let active = s.ws().active.clone();
                    let Some(r) = s
                        .ws_mut()
                        .reports
                        .as_mut()
                        .filter(|r| r.view.entity_id() == instance)
                    else {
                        return false;
                    };
                    let resized = match &event {
                        ResultEvent::Receipt { id, .. } | ResultEvent::Error { id, .. } => {
                            r.awaiting.get(id).is_some_and(|(chat, _)| *chat == active)
                        }
                        _ => false,
                    };
                    match event {
                        ResultEvent::Limits { id, changes } => {
                            changes.apply(&mut r.estimates);
                            if id == r.sent {
                                r.view.update(cx, |v, cx| v.refresh(cx))
                            }
                        }
                        ResultEvent::Spend { id, spend } => r.spend.settle(id, Ok(spend)),
                        ResultEvent::Error { id, message } if r.spend.ticket == Some(id) => {
                            r.spend.settle(id, Err(message))
                        }
                        ResultEvent::Receipt { id, receipt } => r.settle(id, Ok(receipt)),
                        ResultEvent::Error { id, message } if r.awaiting.contains_key(&id) => {
                            r.settle(id, Err(message))
                        }
                        ResultEvent::Error { id, message } if id < 1 << 63 => s.warn(message, cx),
                        event => r.view.update(cx, |v, cx| v.accept(event, cx)),
                    }
                    s.ws_mut().settle_work(cx);
                    if resized {
                        s.hold_reading_position();
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
    fn report_request(&mut self, event: UiEvent, w: &mut Window, cx: &mut Context<Self>) {
        let (id, job) = match event {
            UiEvent::Closed => {
                if let Some(r) = &mut self.ws_mut().reports {
                    r.time = None;
                    r.waiting = None;
                }
                if self.ws().page == Page::Cost {
                    self.visit(Page::Chats, w, cx)
                }
                cx.notify();
                return;
            }
            UiEvent::Flash(text) => {
                self.warn(text, cx);
                return;
            }
            UiEvent::Cost {
                id,
                choices,
                plot_width,
            } => {
                let colors = self
                    .ws()
                    .store
                    .meta
                    .list("accountColors")
                    .iter()
                    .filter_map(|v| {
                        Some((
                            v["accountId"].as_str()?.to_string(),
                            v["color"].as_str()?.to_string(),
                        ))
                    })
                    .collect();
                (
                    id,
                    Job::Cost {
                        id,
                        choices,
                        colors,
                        plot_width,
                    },
                )
            }
            UiEvent::Time { id, chat, reply_id } => (id, Job::Time { id, chat, reply_id }),
        };
        if let Some(r) = &self.ws().reports
            && let Err(message) = r.worker.send(job)
        {
            r.view
                .update(cx, |v, cx| v.accept(ResultEvent::Error { id, message }, cx))
        }
    }
    pub(super) fn exit_reports(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(r) = &mut self.ws_mut().reports {
            r.waiting = None;
            r.time = None;
            if r.view.read(cx).page() != ReportPage::Closed {
                r.view.update(cx, |v, cx| v.close(w, cx));
            }
        }
    }
    pub(super) fn show_costs(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().reports.is_none() {
            return self.warn("Report worker unavailable.", cx);
        }
        if let Err(e) = self.ws_mut().submit_reports() {
            return self.warn(e, cx);
        }
        self.ws()
            .reports
            .as_ref()
            .unwrap()
            .view
            .update(cx, |v, cx| v.show_cost(w, cx));
    }
    pub(super) fn time_ready(
        &mut self,
        id: &str,
        loaded: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = &mut self.ws_mut().reports else {
            return;
        };
        if r.waiting.as_ref().is_some_and(|(key, _)| key == id)
            && let Some((_, reply)) = r.waiting.take()
            && loaded
        {
            self.show_times(id, reply, w, cx)
        }
    }
    pub(super) fn show_times(
        &mut self,
        id: &str,
        reply: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (self.ws().active != id && !self.comparison_visible(id)) || self.ws().page != Page::Chats
        {
            return;
        }
        let Some(chat) = self.ws().store.snapshot(id) else {
            return;
        };
        if reply
            .as_ref()
            .is_some_and(|key| !chat.messages.iter().any(|m| m.id == *key))
        {
            return;
        }
        let light = self.ws().store.is_light(id);
        let Some(r) = &mut self.ws_mut().reports else {
            return self.warn("Report worker unavailable.", cx);
        };
        if light {
            r.waiting = Some((id.into(), reply));
            return self.hydrate(id.into(), cx);
        }
        r.time = Some(id.into());
        r.view.update(cx, |v, cx| v.show_time(chat, reply, w, cx));
        self.stop_scroll();
        cx.notify();
    }
    pub(super) fn cost_view(&self, cx: &Context<Self>) -> Div {
        let mut body = col().size_full().min_h_0().child(
            row()
                .w_full()
                .flex_none()
                .px(zoom_px(14.))
                .pt(zoom_px(6.))
                .justify_end()
                .child(
                    self.symbol("exit-cost", "Close cost report", "x", cx, |s, w, cx| {
                        s.visit(Page::Chats, w, cx)
                    }),
                ),
        );
        if let Some(report) = &self.ws().reports {
            body = body.child(col().w_full().min_h_0().flex_1().child(report.view.clone()))
        }
        body
    }
}

#[cfg(test)]
mod spend_fixtures {
    use super::{Arc, Conversation, SpendReading};
    use studio_domain::Settings;
    use studio_usage::ChatSpend;

    #[test]
    fn repeated_id_after_selection_change_does_not_accept_an_old_spend() {
        let source = Arc::new(Conversation::new(Settings::default(), None, 1));
        let replacement = Arc::new((*source).clone());
        let mut reading = SpendReading::default();
        assert!(reading.select(&source));
        assert!(!reading.select(&source));
        reading.ticket = Some(1);
        assert!(!reading.select(&replacement));
        reading.settle(1, Ok(ChatSpend::default()));
        assert!(reading.result.is_none());
        assert!(reading.select(&replacement));
        reading.ticket = Some(2);
        reading.settle(1, Err("old failure".into()));
        assert!(reading.result.is_none());
        reading.settle(
            2,
            Ok(ChatSpend {
                input: Some(300),
                ..Default::default()
            }),
        );
        assert_eq!(
            reading.result.as_ref().unwrap().as_ref().unwrap().input,
            Some(300)
        );
        assert!(!reading.select(&replacement));
        reading.close();
        assert!(reading.result.is_none());
        assert!(reading.select(&source));
        reading.ticket = Some(3);
        reading.close();
        reading.settle(3, Err("dismissed".into()));
        assert!(reading.result.is_none());
    }
}
