use super::*;
use crate::{
    conversations::Turns, inventory::Inventory, persistence::Persistence, workflows::Workflows,
};

pub(crate) enum Notice {
    End,
    Lost,
    Native(String, Value),
    Written(ResultOf<()>),
    Detected(Box<inventory::Detection>),
    Event(String, Value),
    Finished(String, Answer),
}

pub(crate) struct Controller {
    pub client: Client,
    pub bridge: Bridge,
    pub events: Sender<Notice>,
    pub environment: String,
    pub ready: bool,
    pub store: Store,
    pub drafts: Drafts,
    pub persistence: Persistence,
    pub models: render::Models,
    pub inventory: Inventory,
    pub maintenance: maintenance::Maintenance,
    pub turns: Turns,
    pub sequences: comparisons::Sequences,
    pub flows: Workflows,
    pub unclaimed: UnclaimedReplies,
    pub reconnect: Option<Instant>,
}

pub(crate) fn run(service: Service) -> ResultOf<()> {
    let models = render::Models::new(&service);
    let client = service.client;
    let events = client.events();
    let record = storage::call(&client, "get_installation", json!({}))?;
    if record["server"] != true {
        return Err("Expected an unattended installation.".into());
    }
    let (mut store, index) = storage::read_workspace(&client)?;
    if index.warning().is_some() {
        // With nobody available to resolve missing rows, fail closed before
        // either a local save or a shared deletion can lose more history.
        return Err("Missing saved conversations.".into());
    }
    let environment = storage::install(&mut store, &record)?;
    let (active, missed) = storage::recover(&mut store, &client, &environment, true)?;
    let drafts = Drafts::open(storage::call(&client, "load_drafts", json!({}))?, millis())?;
    if let Some(patch) = store.patch() {
        storage::save(&client, &mut PatchWriter::default(), &patch)?;
        store.saved(patch.revision);
    }

    index.reconcile(&client, &store);
    let (tx, rx) = async_channel::unbounded();
    let incoming = tx.clone();
    worker("events", move || {
        for (name, value) in events {
            if incoming.try_send(Notice::Native(name, value)).is_err() {
                return;
            }
        }
        let _ = incoming.try_send(Notice::Lost);
    })?;
    if service.isolated {
        let input = tx.clone();
        // Only disposable local fixtures have this pipe. A real service has
        // no code path from stdin to a command or to a shutdown.
        worker("fixture", move || {
            let mut message = String::new();
            if std::io::stdin().read_line(&mut message).is_ok() && message.trim() == "stop" {
                let _ = input.try_send(Notice::End);
            }
        })?;
    }
    // Even in the fixture use the real service restoration, binding,
    // image and per-request authentication path, never Bridge::isolated.
    let (bridge, relay) = Bridge::desktop(client.clone(), environment.clone(), service.profile);
    let (workflows, jobs) =
        WorkflowService::desktop(client.clone(), environment.clone(), bridge.sessions());
    let seed = store.seed();
    let mut maintenance = maintenance::Maintenance::default();
    let sequences = comparisons::Sequences::load(&store.meta);
    maintenance.record(&seed);
    bridge.send(Command::Seed(seed.clone()))?;
    store.mark_published(seed.revision);
    workflows.send(WorkflowAction::Sync(seed))?;
    let persistence = Persistence::start(&client, &tx, store.revision(), drafts.revision())?;
    let mut app = Controller {
        client,
        bridge,
        events: tx,
        store,
        drafts,
        environment,
        persistence,
        models,
        ready: false,
        inventory: Inventory::default(),
        maintenance,
        turns: Turns::default(),
        sequences,
        flows: Workflows::new(workflows),
        unclaimed: UnclaimedReplies::default(),
        reconnect: None,
    };
    for id in active {
        app.attach(id)?;
    }
    for data in missed {
        app.incoming_peer(data)?;
    }
    app.advertise()?;
    app.bridge.send(Command::Restore)?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start the service supervisor.")?;
    let result = runtime.block_on(app.serve(rx, relay, jobs));
    let _ = app.flows.service.send(WorkflowAction::Shutdown);
    let _ = app.bridge.send(Command::Shutdown);
    app.drain()?;
    result
}

async fn terminate() -> ResultOf<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut stop = signal(SignalKind::terminate()).map_err(|_| OFFLINE)?;
        tokio::select! {
            value = stop.recv() => value.ok_or_else(|| OFFLINE.to_owned()),
            result = tokio::signal::ctrl_c() => result.map_err(|_| OFFLINE.to_owned()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c()
        .await
        .map_err(|_| OFFLINE.to_owned())
}

impl Controller {
    async fn serve(
        &mut self,
        events: Receiver<Notice>,
        relay: Receiver<BridgeEvent>,
        jobs: Receiver<WorkflowUpdate>,
    ) -> ResultOf<()> {
        let shutdown = terminate();
        tokio::pin!(shutdown);
        loop {
            let now = Instant::now();
            self.write_if_due(now)?;
            self.send_waiting(now)?;
            self.detect_if_due(now)?;
            self.maintain(now)?;
            if self.reconnect.is_some_and(|time| time <= now) {
                self.reconnect = None;
                self.bridge.send(Command::Restore)?;
            }
            let next = [
                self.inventory.next,
                self.maintenance.next,
                self.persistence.next,
                self.next_turn(),
                self.reconnect,
            ]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(now + CHECK_ACCOUNTS);
            tokio::select! {
                result = &mut shutdown => return result,
                event = events.recv() => match receive(event)? {
                    Notice::End => return Ok(()),
                    Notice::Lost => return Err(OFFLINE.into()),
                    Notice::Native(name, value) => self.native(&name, value)?,
                    Notice::Written(result) => self.written(result)?,
                    Notice::Detected(report) => self.detected(*report)?,
                    Notice::Event(run,event) => self.reply(&run,event)?,
                    Notice::Finished(run,result) => self.finished(&run,result)?,
                },
                event = relay.recv() => self.relay(receive(event)?)?,
                event = jobs.recv() => self.workflow(receive(event)?)?,
                _ = tokio::time::sleep_until(next.into()) => {},
            }
        }
    }

    fn native(&mut self, name: &str, value: Value) -> ResultOf<()> {
        match name {
            "studio-workflow-call" => self.flows.service.send(WorkflowAction::Tool(value))?,
            "studio-peer-reply" => self.incoming_peer(value)?,
            "studio-background-work" => self.later_work(value)?,
            "studio-sign-in" => self.refresh_accounts(),
            "studio-account-update" => self.account_update(value)?,
            _ => {}
        }
        Ok(())
    }

    fn relay(&mut self, event: BridgeEvent) -> ResultOf<()> {
        use BridgeEvent as E;
        match event {
            E::Connection {
                phase: Phase::Disconnected,
                ..
            } => {
                self.ready = false;
                self.maintenance.reset();
                self.sequences = comparisons::Sequences::load(&self.store.meta);
                self.unclaimed = UnclaimedReplies::default();
                // The bridge handles transient outages. A rejected or rotated
                // key needs a new restore attempt from the service file.
                self.reconnect = Some(Instant::now() + Duration::from_secs(10));
            }
            E::SyncStatus(status) => {
                self.sequences
                    .sync_status(status.remaining, status.fleet_conflict);
                let was_synced = self.maintenance.synced;
                self.maintenance.synced = status.synced_at.is_some()
                    && !status.fleet_conflict
                    && status.problem.is_none();
                if self.maintenance.synced && !was_synced {
                    self.sequences.live = true;
                    self.reconcile()?;
                    self.advance_comparisons()?;
                }
            }
            E::Ready { environment_id, .. } => {
                if environment_id != self.environment {
                    return Err("Unexpected installation.".into());
                }
                self.ready = true;
                self.reconnect = None;
                self.unclaimed = UnclaimedReplies::default();
                for chat in self.store.chats() {
                    self.unclaimed.observe(chat);
                }
                self.advertise()?;
            }
            E::Changes {
                changes_id,
                receipt,
                meta,
                upsert,
                remove,
                drafts,
                kept,
            } if self.ready => {
                let shared = meta.filter(|_| self.store.accepts_shared_meta());
                let before = self.store.meta.clone();
                let mut staged = self.drafts.clone();
                for edit in drafts {
                    staged.received(edit)?;
                }
                let finished = upsert
                    .iter()
                    .filter_map(|chat| self.sequences.transition(&self.store, chat))
                    .collect::<Vec<_>>();
                for chat in &upsert {
                    self.unclaimed.observe(chat);
                }
                self.store
                    .receive(shared.as_ref(), upsert, &remove, kept, true)?;
                receipt.applied(&self.store);
                self.maintenance.reconcile_reads(&self.store);
                for id in remove {
                    if self.store.get(&id).is_none() {
                        self.maintenance.remove(&id);
                        self.sequences.removed(&id);
                    }
                }
                if shared.is_some()
                    && before.get("comparisons") != self.store.meta.get("comparisons")
                {
                    self.sequences.update(&self.store.meta);
                }
                for (chat, run) in self.sequences.arrived(&self.store) {
                    self.comparison_done(&chat, &run);
                }
                for (chat, run) in finished {
                    if !self.sequences.hold_partial(&self.store, &chat, &run) {
                        self.comparison_done(&chat, &run);
                    }
                }
                self.drafts = staged;
                self.received(changes_id)?;
                if shared.is_some() && before.fleet != self.store.meta.fleet {
                    for id in self.inventory.recheck_owners(
                        &before.fleet,
                        &self.store.meta.fleet,
                        &self.environment,
                    ) {
                        self.maintenance.retire_login(&id);
                        self.flows.retire_login(&id)?;
                    }
                    self.advertise()?;
                    self.refresh_accounts();
                }
            }
            E::Published(rev) => self.store.mark_published(rev),
            E::Presence(computers) => {
                self.presence(computers)?;
                self.check_replies()?;
            }
            E::Follow { chat_id, run_id } => self.follow(chat_id, run_id)?,
            E::Offer {
                chat_id,
                run_id,
                turn,
            } => self.offer(chat_id, run_id, turn, None)?,
            E::RunEvent { run_id, event } => self.reply(&run_id, event)?,
            E::Finished { run_id, result } => self.finished(&run_id, result)?,
            E::ReplyChecked { check, absent } => {
                let confirmed = absent && self.ready && !self.turns.has(&check.key.run);
                if let Some(key) = self.unclaimed.checked(
                    check,
                    confirmed,
                    &mut self.store,
                    &self.environment,
                    Instant::now(),
                ) {
                    if self.sequences.live {
                        self.comparison_done(&key.chat, &key.run);
                    }
                    self.schedule(true);
                }
            }
            E::Response { id, result } => {
                if !self.maintenance.answered(&id, &result) {
                    self.answer(id, result)?;
                }
            }
            E::ModelViews { args, respond } => self.models.enqueue(args, respond),
            E::Error(_) => eprintln!("A remote operation failed."),
            _ => {}
        }
        Ok(())
    }

    fn check_replies(&mut self) -> ResultOf<()> {
        for check in
            self.unclaimed
                .due(&self.store, &self.environment, None, Instant::now(), |id| {
                    self.turns.has(id)
                })
        {
            self.bridge.send(Command::CheckReply(check))?;
        }
        Ok(())
    }
}
