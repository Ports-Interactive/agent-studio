//! A foreground reply can end as another idle process request is in flight.
//! The queue and previous reply stay authoritative until the host confirms.
use super::*;
use domain::Takeover;

#[derive(Default)]
pub(in crate::workspace) struct Handoffs {
    offers: HashMap<String, Offer>,
    refused: HashMap<String, u64>,
}

struct Offer {
    chat: String,
    item: Option<String>,
    turn: Box<Takeover>,
    early: Vec<RunEvent>,
}

impl Handoffs {
    pub(in crate::workspace) fn active(&self, id: &str) -> bool {
        self.offers.values().any(|p| p.chat == id)
    }

    pub(in crate::workspace) fn sending(&self, item: &str) -> bool {
        self.offers
            .values()
            .any(|p| p.item.as_deref() == Some(item))
    }

    #[cfg(not(target_family = "wasm"))]
    pub(in crate::workspace) fn estimate(&mut self, run: &str, estimate: u64) -> bool {
        if let Some(offer) = self.offers.get_mut(run) {
            Arc::make_mut(&mut offer.turn.messages[1])
                .extra
                .insert("promptTokensEstimate".into(), json!(estimate));
            return true;
        }
        false
    }
}

impl Workspace {
    pub(in crate::workspace) fn offer_handoff(
        &mut self,
        chat: String,
        run: String,
        turn: Box<Takeover>,
        item: Option<String>,
    ) -> Result<(), String> {
        let connection = turn.messages[1]
            .settings
            .as_ref()
            .and_then(|m| m.connection_id.as_ref())
            .ok_or("Missing connection.")?
            .clone();
        if self.running.contains_key(&run) || self.handoffs.active(&chat) {
            return Err("Already taking over this reply.".into());
        }
        let remote = !self.local(&connection);
        self.running.insert(
            run.clone(),
            Task {
                started: Instant::now(),
                stopping: false,
                connection,
                remote,
            },
        );
        self.handoffs.offers.insert(
            run,
            Offer {
                chat,
                item,
                turn,
                early: Vec::new(),
            },
        );
        Ok(())
    }

    pub(in crate::workspace) fn can_take_over(&self, id: &str) -> bool {
        self.store
            .get(id)
            .and_then(Conversation::waiting_turn)
            .is_some_and(|(old, wait)| {
                self.handoffs.refused.get(old) != Some(&wait)
                    && !self.handoffs.active(id)
                    && self.running.get(old).is_none_or(|old| !old.stopping)
                    && !self.steering_pending(old)
            })
    }
}

impl Studio {
    pub(super) fn try_handoff(
        &mut self,
        chat: String,
        item: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if !ws.can_take_over(&chat) || self.check_send(&chat).is_err() || !ws.queue_connected(&chat)
        {
            return;
        }
        let options = ws.flow_options(&chat, cx);
        let prepared = match ws.store.propose_takeover(&chat, &item, options, millis()) {
            Ok(run) => run,
            Err(e) => return self.warn(e, cx),
        };
        let id = prepared.run_id.clone();
        let turn = prepared
            .options
            .takeover
            .clone()
            .expect("prepared takeover");
        if let Err(e) =
            self.ws_mut()
                .offer_handoff(chat.clone(), id.clone(), turn, Some(item.clone()))
        {
            return self.warn(e, cx);
        }
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                let ws = s.ws();
                let Some(offer) = ws.handoffs.offers.get(&id) else {
                    return;
                };
                let same = ws.store.get(&chat).is_some_and(|c| {
                    c.waiting_turn() == Some((&offer.turn.run_id, offer.turn.wait))
                        && c.settings == prepared.chat.settings
                        && c.location == prepared.chat.location
                        && ws
                            .store
                            .queue(&chat)
                            .any(|q| q.id == item && ws.queue_owner(c).sends(q))
                });
                if result.is_err() || !same || ws.sync.closing {
                    let ws = s.ws_mut();
                    ws.running.remove(&id);
                    ws.handoffs.offers.remove(&id);
                    if result.is_ok() && !ws.sync.closing {
                        s.reconcile_queues(w, cx);
                    }
                    return;
                }
                s.dispatch(id, Some(prepared), w, cx);
            }),
        );
        cx.notify();
    }

    pub(in crate::workspace) fn handoff_event(
        &mut self,
        id: &str,
        event: RunEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<RunEvent> {
        let ws = self.ws_mut();
        let Some(pending) = ws.handoffs.offers.get_mut(id) else {
            return Some(event);
        };
        if !matches!(event, RunEvent::Takeover) {
            pending.early.push(event);
            return None;
        }
        let Offer {
            chat,
            turn,
            item,
            early,
        } = ws.handoffs.offers.remove(id).expect("offer");
        let joined = ws.store.join_takeover(&chat, id, &turn, item.as_deref());
        let result = match joined {
            Ok(true) => Ok(()),
            Ok(false) if ws.store.get(&chat).and_then(Conversation::active_run) == Some(id) => {
                ws.store.follow(&chat, id)
            }
            Ok(false) => {
                ws.running.remove(id);
                return None;
            }
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            ws.running.remove(id);
            self.warn(e, cx);
            return None;
        }
        ws.handoffs.refused.remove(&turn.run_id);
        ws.track_limit(&chat);
        #[cfg(not(target_family = "wasm"))]
        ws.advertise();
        self.allow_pages(&chat);
        if self.ws().active == chat {
            self.history = false;
            self.refresh_rows(true);
            self.update_hint(w, cx);
        }
        for event in early {
            self.apply_event(id, event, w, cx);
        }
        self.flush(w, cx);
        None
    }

    pub(in crate::workspace) fn handoff_ended(
        &mut self,
        id: &str,
        result: &Reply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ws = self.ws_mut();
        ws.handoffs.refused.remove(id);
        let Some(offer) = ws.handoffs.offers.remove(id) else {
            return false;
        };
        ws.running.remove(id);
        if ws.store.get(&offer.chat).and_then(Conversation::active_run) == Some(&offer.turn.run_id)
        {
            ws.handoffs
                .refused
                .insert(offer.turn.run_id, offer.turn.wait);
        }
        if let Err(error) = result
            && ws.active == offer.chat
            && error.contains("new CLI process")
        {
            self.warn(error.to_owned(), cx);
        }
        // If the old turn already completed, send normally. Otherwise
        // this exact stretch stays refused, even if the queue changes.
        self.reconcile_queues(w, cx);
        cx.notify();
        true
    }
}
