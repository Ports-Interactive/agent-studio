//! An incoming bridge job launches on the bridge exactly once. Follow and
//! Offer attach the local reducer to that job. Further calls from the queue,
//! workflow engine and maintenance scheduler go through the same launch path.
use super::*;
use application::{Controller, Notice};

struct Offer {
    chat: String,
    turn: Box<Takeover>,
    item: Option<String>,
    early: Vec<Event>,
}
struct Active {
    started: Instant,
    local: bool,
}
struct Start {
    run: Run,
    connection: Option<studio_domain::Connection>,
    revision: u64,
    deadline: Instant,
}
#[derive(Default)]
pub(crate) struct Turns {
    active: HashMap<String, Active>,
    waiting: Vec<Start>,
    offers: HashMap<String, Offer>,
    refused: HashMap<String, u64>,
    pub monitoring: HashSet<String>,
}
impl Turns {
    pub fn working(&self) -> bool {
        !self.active.is_empty()
    }
    pub fn has(&self, id: &str) -> bool {
        self.active.contains_key(id)
    }
    pub fn local_runs(&self) -> Vec<&str> {
        self.active
            .iter()
            .filter(|(_, run)| run.local)
            .map(|(id, _)| id.as_str())
            .collect()
    }
    pub fn offering(&self, chat: &str) -> bool {
        self.offers.values().any(|v| v.chat == chat)
    }
    fn track(&mut self, id: &str, local: bool) -> ResultOf<()> {
        if self.has(id) {
            return Err("This run already has a reader.".into());
        }
        self.active.insert(
            id.to_owned(),
            Active {
                started: Instant::now(),
                local,
            },
        );
        Ok(())
    }
}

impl Controller {
    pub fn hydrate(&mut self, id: &str) -> ResultOf<()> {
        if self.store.is_light(id) {
            let whole = storage::saved_chat(&self.client, id)?;
            self.store.hydrate(whole)?;
        }
        Ok(())
    }

    pub fn attach(&mut self, id: String) -> ResultOf<()> {
        self.turns.track(&id, true)?;
        let input = self.client.request("follow_run", json!({"runId":id}));
        let events = self.events.clone();
        worker("follow", move || {
            for reply in input {
                match reply {
                    Reply::Event(value) => {
                        if events.try_send(Notice::Event(id.clone(), value)).is_err() {
                            return;
                        }
                    }
                    Reply::Done(result) => {
                        let _ = events.try_send(Notice::Finished(id, result));
                        return;
                    }
                }
            }
            let _ = events.try_send(Notice::Finished(id, Err(OFFLINE.into())));
        })?;
        self.advertise()
    }

    pub fn incoming_peer(&mut self, data: Value) -> ResultOf<()> {
        let Ok(peer) = decode::<PeerReply>(data) else {
            return Ok(());
        };
        let id = peer.run_id.clone();
        self.hydrate(&peer.conversation_id)?;
        if matches!(
            self.store.adopt_peer(peer, &self.environment),
            Ok(Adoption::Follow)
        ) {
            self.schedule(true);
            self.attach(id)?;
        }
        Ok(())
    }

    pub fn later_work(&mut self, data: Value) -> ResultOf<()> {
        if data["kind"] == "snapshot" {
            if let (Some(id), Some(runs)) =
                (data["conversationId"].as_str(), data["runs"].as_array())
                && self.store.get(id).is_some()
            {
                self.maintenance
                    .background(self.store.get(id).expect("known chat"), &data["own"]);
                let active =
                    data["monitored"] == true || runs.iter().any(|r| r["kind"] == "monitor");
                let changed = if active {
                    self.turns.monitoring.insert(id.to_string())
                } else {
                    self.turns.monitoring.remove(id)
                };
                if changed {
                    self.advertise()?;
                }
            }
        } else if let Ok(work) = decode::<LaterWork>(data) {
            self.hydrate(&work.conversation_id)?;
            if self
                .store
                .later_work(work, &self.environment)
                .is_ok_and(|v| v.persisted())
            {
                self.schedule(true);
            }
        }
        Ok(())
    }

    pub fn follow(&mut self, chat: String, run: String) -> ResultOf<()> {
        if self.turns.has(&run) {
            return Ok(());
        }
        self.hydrate(&chat)?;
        if self.store.follow(&chat, &run).is_ok() {
            self.turns.track(&run, true)?;
            self.advertise()?;
        }
        Ok(())
    }

    pub fn offer(
        &mut self,
        chat: String,
        run: String,
        turn: Box<Takeover>,
        item: Option<String>,
    ) -> ResultOf<()> {
        if self.turns.has(&run) || self.turns.offering(&chat) {
            return Ok(());
        }
        self.hydrate(&chat)?;
        let Some(connection) = turn.messages[1]
            .settings
            .as_ref()
            .and_then(|s| s.connection_id.as_deref())
        else {
            return Ok(());
        };
        if !self.local(connection) {
            return Ok(());
        }
        self.turns.track(&run, true)?;
        self.turns.offers.insert(
            run,
            Offer {
                chat,
                turn,
                item,
                early: Vec::new(),
            },
        );
        self.advertise()
    }

    pub fn reply(&mut self, id: &str, value: Value) -> ResultOf<()> {
        let Ok(event) = Event::from_wire(value) else {
            eprintln!("The host sent an unsupported reply event.");
            return Ok(());
        };
        if let Some(offer) = self.turns.offers.get_mut(id) {
            if !matches!(event, Event::Takeover) {
                offer.early.push(event);
                return Ok(());
            }
            let Offer {
                chat,
                turn,
                item,
                early,
            } = self.turns.offers.remove(id).expect("present offer");
            let joined = match self.store.join_takeover(&chat, id, &turn, item.as_deref()) {
                Ok(true) => true,
                Ok(false) => self.store.follow(&chat, id).is_ok(),
                Err(_) => false,
            };
            if joined {
                self.turns.refused.remove(&turn.run_id);
                for event in early {
                    self.store.apply(id, event);
                }
                self.schedule(true);
            }
            return Ok(());
        }
        let urgent = matches!(
            &event,
            Event::Question { .. }
                | Event::Elicitation { .. }
                | Event::ProposedPlan { .. }
                | Event::BackgroundWait { .. }
        );
        if self.store.apply(id, event).persisted() {
            self.schedule(urgent);
        }
        Ok(())
    }

    pub fn finished(&mut self, id: &str, answer: Answer) -> ResultOf<()> {
        self.close_turn(id, answer, true)
    }

    fn close_turn(&mut self, id: &str, answer: Answer, dispatched: bool) -> ResultOf<()> {
        let Some(task) = self.turns.active.remove(id) else {
            return Ok(());
        };
        self.turns.refused.remove(id);
        if let Some(offer) = self.turns.offers.remove(id) {
            self.turns
                .refused
                .insert(offer.turn.run_id, offer.turn.wait);
        } else {
            let (status, error) = match &answer {
                Ok(v) if v == "complete" => (Status::Complete, None),
                Ok(v) if v == "cancelled" => (Status::Cancelled, None),
                Ok(v) if v == "error" => (Status::Error, None),
                Ok(_) => (Status::Error, Some("Unknown reply outcome.")),
                Err(e) => (Status::Error, Some(e.as_str())),
            };
            if let Some(chat) = self.store.finish_message(
                id,
                status,
                error,
                Some(task.started.elapsed().as_millis() as u64),
                millis(),
            ) {
                if status == Status::Error && task.local {
                    self.plan_limit(&chat);
                }
                if dispatched {
                    self.comparison_done(&chat, id);
                }
            }
        }
        self.schedule(true);
        self.advertise()?;
        self.reconcile()
    }

    pub fn enqueue(&mut self, run: Run) -> ResultOf<()> {
        self.turns
            .track(&run.run_id, self.local(&run.connection_id))?;
        self.turns.waiting.push(Start {
            connection: self
                .store
                .meta
                .fleet
                .connection(&run.connection_id)
                .cloned(),
            run,
            revision: self.store.revision(),
            deadline: Instant::now() + Duration::from_secs(10),
        });
        self.schedule(true);
        self.advertise()
    }

    pub fn next_turn(&self) -> Option<Instant> {
        self.turns.waiting.iter().map(|s| s.deadline).min()
    }

    /// Remove each launch from the queue before dispatch. Neither a late
    /// write acknowledgement nor a reconnect can repeat this submission.
    pub fn send_waiting(&mut self, now: Instant) -> ResultOf<()> {
        for entry in std::mem::take(&mut self.turns.waiting) {
            if entry.revision > self.persistence.saved
                && entry.deadline > now
                && !self.persistence.failed
            {
                self.turns.waiting.push(entry);
                continue;
            }
            let run = entry.run;
            let id = run.run_id.clone();
            let result = if self.persistence.failed {
                Err("The new reply could not be saved.".into())
            } else if self.store.owner(&id) != Some(run.chat.id.as_str()) {
                Err("The conversation changed before the reply started.".into())
            } else if entry.connection.as_ref()
                != self.store.meta.fleet.connection(&run.connection_id)
            {
                Err("The account changed before the reply started.".into())
            } else if self.turns.active.get(&id).is_some_and(|task| task.local)
                && (!self.local(&run.connection_id)
                    || !self.authenticated(&run.connection_id)
                    || run.environment_id != self.environment)
            {
                Err("The local account changed before the reply started.".into())
            } else {
                self.bridge.send(Command::Run(run))
            };
            if let Err(message) = result {
                self.close_turn(&id, Err(message), false)?;
            }
        }
        Ok(())
    }

    fn ready_chat(&self, id: &str) -> bool {
        self.store
            .get(id)
            .and_then(|c| c.settings.connection_id.as_deref())
            .is_some_and(|conn| self.local(conn) && self.authenticated(conn))
    }

    pub fn reconcile(&mut self) -> ResultOf<()> {
        if !self.ready
            || !self.maintenance.synced
            || self.persistence.failed
            || self.persistence.busy()
            || self.store.unsaved()
            || self
                .store
                .meta
                .queued_messages
                .as_ref()
                .is_none_or(Vec::is_empty)
        {
            return Ok(());
        }
        let mut actions = loop {
            let next = self.store.queue_actions(|chat| {
                if self.turns.offering(&chat.id) {
                    return QueueOwner::None;
                }
                QueueOwner::for_chat(
                    &self.store.meta.fleet,
                    chat,
                    &self.environment,
                    true,
                    |_| None,
                )
            });
            if next.load.is_empty() {
                break next;
            }
            for id in next.load {
                self.hydrate(&id)?;
            }
        };
        if !actions.hold.is_empty() {
            self.store.hold_items(&actions.hold);
            self.schedule(true);
        }
        for (id, item) in actions.takeover {
            if !self.ready_chat(&id)
                || self
                    .store
                    .get(&id)
                    .and_then(Chat::waiting_turn)
                    .is_none_or(|(old, wait)| self.turns.refused.get(old) == Some(&wait))
            {
                continue;
            }
            let Ok(run) = self
                .store
                .propose_takeover(&id, &item, RunOptions::default(), millis())
            else {
                continue;
            };
            let key = run.run_id.clone();
            let Some(turn) = run.options.takeover.clone() else {
                continue;
            };
            self.offer(id, key.clone(), turn, Some(item))?;
            if self.turns.offers.contains_key(&key)
                && let Err(e) = self.bridge.send(Command::Run(run))
            {
                self.finished(&key, Err(e))?;
            }
        }
        for (id, item) in actions.send.drain(..) {
            if !self.ready_chat(&id) {
                continue;
            }
            if let Ok(run) = self.store.start_queued(&item, millis()) {
                self.enqueue(run)?;
            }
        }
        Ok(())
    }
}
