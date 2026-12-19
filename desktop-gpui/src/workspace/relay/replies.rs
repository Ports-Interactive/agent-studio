//! Only the execution computer may settle a reply whose request disappeared.
//! The existing heartbeat drives the checks. With no detached work, this path
//! neither searches the workspace nor asks the relay for any jobs.
use super::*;

impl Workspace {
    pub(in crate::workspace) fn check_unclaimed(&mut self, stop: Option<&str>) {
        if !self.link.connected() || self.sync.closing {
            return;
        }
        if let Some(id) = stop
            && let Some(chat) = self.store.get(id)
        {
            self.link.unclaimed.observe(chat);
        }
        for check in self.link.unclaimed.due(
            &self.store,
            &self.environment,
            stop,
            Instant::now(),
            |run| self.running.contains_key(run),
        ) {
            if self.link.send(Command::CheckReply(check.clone())).is_err() {
                // If the bridge cannot take the request, no absence was confirmed.
                self.link.unclaimed.checked(
                    check,
                    false,
                    &mut self.store,
                    &self.environment,
                    Instant::now(),
                );
            }
        }
    }
}

impl Studio {
    pub(super) fn checked_reply(
        &mut self,
        check: domain::ReplyCheck,
        absent: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        let missing = absent
            && ws.link.connected()
            && !ws.sync.closing
            && !ws.running.contains_key(&check.key.run);
        let Some(key) = ws.link.unclaimed.checked(
            check,
            missing,
            &mut ws.store,
            &ws.environment,
            Instant::now(),
        ) else {
            return;
        };
        ws.forms.finish(&key.run);
        ws.writing.finished(&key.run);
        ws.link.stopping.remove(&key.run);
        if ws.active == key.chat {
            self.update_hint(w, cx);
            self.refresh_rows(false);
        }
        self.read_alerts(false, w, cx);
        self.observe_alerts(w, cx);
        self.finish_releases(&key.chat, w, cx);
        self.reconcile_interviews(w, cx);
        self.reconcile_queues(w, cx);
        self.flush(w, cx);
        self.after_save(
            w,
            cx,
            Box::new(move |s, saved, w, cx| {
                if saved.is_ok() && !s.ws().sync.closing {
                    s.advance_comparison(&key.chat, w, cx);
                }
            }),
        );
        cx.notify();
    }
}
