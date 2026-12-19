use super::{wire::Frame, *};
use std::sync::Weak;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{Event, MessageEvent, Worker, WorkerOptions, WorkerType};

const UNAVAILABLE: &str = "Could not load usage reports.";
const BAD: &str = "Could not read the usage report.";
const STALE: &str = "Workspace changed.";

struct Transport {
    worker: Worker,
    replies: Receiver<Result<String, String>>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _error: Closure<dyn FnMut(Event)>,
}
impl Transport {
    fn open() -> Result<Self, String> {
        let options = WorkerOptions::new();
        options.set_type(WorkerType::Module);
        let worker =
            Worker::new_with_options("usage-worker.js", &options).map_err(|_| UNAVAILABLE)?;
        let (tx, replies) = async_channel::unbounded();
        let data = tx.clone();
        let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let _ = data.try_send(event.data().as_string().ok_or_else(|| BAD.to_owned()));
        });
        let error = Closure::<dyn FnMut(Event)>::new(move |_: Event| {
            let _ = tx.try_send(Err(UNAVAILABLE.into()));
            tx.close();
        });
        worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
        worker.set_onerror(Some(error.as_ref().unchecked_ref()));
        worker.set_onmessageerror(Some(error.as_ref().unchecked_ref()));
        Ok(Self {
            worker,
            replies,
            _message: message,
            _error: error,
        })
    }
    async fn exchange(&self, text: &str) -> Result<(Option<ReportEvent>, bool), String> {
        if self.replies.is_closed() {
            return Err(UNAVAILABLE.into());
        }
        self.worker
            .post_message(&text.into())
            .map_err(|_| UNAVAILABLE)?;
        let answer = self.replies.recv().await.map_err(|_| UNAVAILABLE)??;
        serde_json::from_str(&answer).map_err(|_| BAD.into())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.set_onerror(None);
        self.worker.set_onmessageerror(None);
        self.worker.terminate();
    }
}

// One batch in transit. The browser can paint and receive input between
// transfers, and a slow worker never accumulates a second copy of the backlog.
struct Batch<'a> {
    transport: &'a Transport,
    generation: &'a AtomicUsize,
    active: usize,
    input: Vec<u8>,
    started: f64,
}
impl<'a> Batch<'a> {
    fn new(transport: &'a Transport, generation: &'a AtomicUsize, active: usize) -> Self {
        Self {
            transport,
            generation,
            active,
            input: vec![b'['],
            started: js_sys::Date::now(),
        }
    }
    fn check(&self) -> Result<(), String> {
        if self.active != self.generation.load(Ordering::Acquire) {
            return Err(STALE.into());
        }
        Ok(())
    }
    fn add(&mut self, frame: Frame) -> Result<(), String> {
        if self.input.len() > 1 {
            self.input.push(b',');
        }
        serde_json::to_writer(&mut self.input, &frame).map_err(|_| BAD.into())
    }
    async fn flush(&mut self) -> Result<(Option<ReportEvent>, bool), String> {
        self.check()?;
        self.input.push(b']');
        let text = std::str::from_utf8(&self.input).map_err(|_| BAD)?;
        let answer = self.transport.exchange(text).await?;
        self.check()?;
        self.input.truncate(1);
        self.started = js_sys::Date::now();
        Ok(answer)
    }
    async fn pulse(&mut self) -> Result<(), String> {
        if self.input.len() >= 64 * 1024 || js_sys::Date::now() - self.started >= 4. {
            let (event, more) = self.flush().await?;
            if event.is_some() || more {
                return Err(BAD.into());
            }
        }
        Ok(())
    }
    async fn push(&mut self, frame: Frame) -> Result<(), String> {
        self.add(frame)?;
        self.pulse().await
    }
    async fn finish(&mut self, frame: Frame) -> Result<ReportEvent, String> {
        self.add(frame)?;
        let (event, mut more) = self.flush().await?;
        let mut event = event.ok_or(BAD)?;
        while more {
            self.add(Frame::Next)?;
            let (next, again) = self.flush().await?;
            event.join(next.ok_or(BAD)?)?;
            more = again;
        }
        Ok(event)
    }
}

#[derive(Default)]
struct Identity {
    chats: HashMap<String, Vec<Weak<Message>>>,
}
impl Identity {
    async fn edit(&mut self, batch: &mut Batch<'_>, chat: &Chat) -> Result<(), String> {
        batch
            .push(Frame::Chat {
                id: chat.id.clone(),
                settings: project::settings(&chat.settings),
            })
            .await?;
        let previous = self.chats.entry(chat.id.clone()).or_default();
        let mut count = 0usize;
        for message in &chat.messages {
            if message.role == Role::Assistant {
                let current = Arc::downgrade(message);
                if previous.get(count).is_none_or(|old| !old.ptr_eq(&current)) {
                    for frame in project::message(message, count, false) {
                        batch.push(frame).await?;
                    }
                    if count < previous.len() {
                        previous[count] = current;
                    } else {
                        previous.push(current);
                    }
                }
                count += 1;
            }
            batch.pulse().await?;
        }
        previous.truncate(count);
        batch.push(Frame::EndChat(count)).await
    }

    async fn process(
        &mut self,
        batch: &mut Batch<'_>,
        action: ReportAction,
    ) -> Result<ReportEvent, String> {
        match action {
            ReportAction::Sync {
                id,
                changed,
                order,
                fleet,
                live,
                now_ms,
            } => {
                for chat in changed {
                    self.edit(batch, &chat).await?;
                }
                let mut present = HashSet::new();
                for group in order.chunks(256) {
                    present.extend(group.iter().map(String::as_str));
                    batch.push(Frame::Order(group.to_vec())).await?;
                }
                self.chats.retain(|id, _| present.contains(id.as_str()));
                batch
                    .finish(Frame::Sync {
                        id,
                        fleet: Arc::new(project::fleet(&fleet)),
                        live: project::readings(live),
                        now_ms,
                    })
                    .await
            }
            ReportAction::Cost {
                id,
                choices,
                colors,
                plot_width,
            } => {
                batch
                    .finish(Frame::Cost {
                        id,
                        choices,
                        colors,
                        plot_width,
                    })
                    .await
            }
            ReportAction::Spend { id, chat } => {
                self.edit(batch, &chat).await?;
                batch
                    .finish(Frame::Spend {
                        id,
                        chat_id: chat.id.clone(),
                    })
                    .await
            }
            ReportAction::Inspect { id, chat, reply_id } => {
                // Keep the compact ledger incremental. Only the opened
                // reply supplies additional timing facts and tool records.
                self.edit(batch, &chat).await?;
                if let Some(item) = chat.messages.iter().find(|m| m.id == reply_id) {
                    batch.push(Frame::Time(None)).await?;
                    for frame in project::message(item, 0, true) {
                        batch.push(frame).await?;
                    }
                }
                batch
                    .finish(Frame::Inspect {
                        id,
                        chat_id: chat.id.clone(),
                        reply_id,
                    })
                    .await
            }
            ReportAction::Time { id, chat, reply_id } => {
                batch
                    .push(Frame::Time(
                        chat.location.as_ref().map(|loc| loc.path.clone()),
                    ))
                    .await?;
                let selected = scope(&chat.messages, reply_id.as_deref());
                for (i, item) in chat.messages.iter().enumerate() {
                    if selected.is_none_or(|(user, reply)| user == Some(i) || i == reply) {
                        for frame in project::message(item, i, true) {
                            batch.push(frame).await?;
                        }
                    }
                    batch.pulse().await?;
                }
                batch.finish(Frame::ReadTime(id)).await
            }
            ReportAction::Clear => unreachable!("handled before dispatch"),
        }
    }
}

pub(super) fn start(
    actions: Receiver<Request>,
    outbox: Sender<ReportEvent>,
    generation: Arc<AtomicUsize>,
) -> Result<(), String> {
    let transport = Transport::open()?;
    wasm_bindgen_futures::spawn_local(async move {
        let mut identity = Identity::default();
        let mut active = Some(0usize);
        while let Ok(request) = actions.recv().await {
            if outbox.is_closed() {
                break;
            }
            let current = || generation.load(Ordering::Acquire) == request.generation;
            if !current() {
                continue;
            }
            let id = match &request.action {
                ReportAction::Sync { id, .. }
                | ReportAction::Spend { id, .. }
                | ReportAction::Inspect { id, .. }
                | ReportAction::Cost { id, .. }
                | ReportAction::Time { id, .. } => *id,
                ReportAction::Clear => 0,
            };
            let mut batch = Batch::new(&transport, &generation, request.generation);
            if active != Some(request.generation) {
                identity = Identity::default();
                let reset = async {
                    batch.add(Frame::Clear)?;
                    batch.flush().await
                }
                .await;
                if reset.is_err() {
                    if current() {
                        let _ = outbox.try_send(ReportEvent::Error {
                            id,
                            message: UNAVAILABLE.into(),
                        });
                    }
                    continue;
                }
                active = Some(request.generation);
            }
            if matches!(request.action, ReportAction::Clear) {
                continue;
            }
            let event = match identity.process(&mut batch, request.action).await {
                Ok(event) => event,
                Err(message) => {
                    active = None;
                    ReportEvent::Error { id, message }
                }
            };
            if current() && outbox.try_send(event).is_err() {
                break;
            }
        }
    });
    Ok(())
}
