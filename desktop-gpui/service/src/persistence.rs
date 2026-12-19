//! One durable writer. Each checkpoint and change receipt is released
//! only after its own local revision reaches disk. Later arrivals never
//! replace the in-flight snapshot.
use super::*;
use application::{Controller, Notice};
use std::sync::mpsc;

struct Write {
    patch: Option<Patch>,
    drafts: Option<Drafts>,
    exiting: Option<mpsc::Sender<ResultOf<()>>>,
}

struct Submitted {
    patch: Option<Patch>,
    publish: Option<Patch>,
    draft: u64,
    acknowledge: Option<u64>,
}

pub(crate) struct Persistence {
    queue: Sender<Write>,
    busy: Option<Submitted>,
    ack: Option<u64>,
    pub saved: u64,
    pub failed: bool,
    pub next: Option<Instant>,
    draft: u64,
}

impl Persistence {
    pub fn start(
        client: &Client,
        events: &Sender<Notice>,
        revision: u64,
        draft: u64,
    ) -> ResultOf<Self> {
        let (queue, incoming) = async_channel::unbounded::<Write>();
        let client = client.clone();
        let events = events.clone();
        worker("writer", move || {
            let mut writer = PatchWriter::default();
            while let Ok(write) = incoming.recv_blocking() {
                let result = (|| {
                    if let Some(patch) = write.patch {
                        storage::save(&client, &mut writer, &patch)?;
                    }
                    if let Some(drafts) = write.drafts {
                        storage::call(
                            &client,
                            "save_drafts",
                            json!({"drafts":drafts.saved(millis())}),
                        )?;
                    }
                    Ok(())
                })();
                if let Some(tx) = write.exiting {
                    let _ = tx.send(result);
                    break;
                }
                if events.try_send(Notice::Written(result)).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self {
            queue,
            busy: None,
            ack: None,
            saved: revision,
            failed: false,
            next: None,
            draft,
        })
    }

    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }
}

impl Controller {
    pub fn schedule(&mut self, urgent: bool) {
        if self.persistence.busy() || self.persistence.failed {
            return;
        }
        let time = Instant::now()
            + if urgent {
                Duration::ZERO
            } else {
                Duration::from_millis(250)
            };
        let due = self.persistence.next.get_or_insert(time);
        *due = (*due).min(time);
    }

    pub fn received(&mut self, change: u64) -> ResultOf<()> {
        if change != 0 {
            self.persistence.ack = Some(change);
        }
        // The acknowledgement is required even when every incoming row
        // was already applied or superseded locally during the poll.
        self.schedule(true);
        Ok(())
    }

    pub fn write_if_due(&mut self, now: Instant) -> ResultOf<()> {
        let p = &mut self.persistence;
        if p.next.is_none_or(|time| time > now) || p.busy() {
            return Ok(());
        }
        p.next = None;
        let patch = self.store.patch();
        let draft = self.drafts.revision();
        let drafts = (draft != p.draft).then(|| self.drafts.clone());
        if patch.is_none() && drafts.is_none() {
            if let Some(id) = p.ack.take() {
                self.bridge.send(Command::SavedLocal(id))?;
            }
            return Ok(());
        }
        p.busy = Some(Submitted {
            publish: self.store.outgoing(),
            patch: patch.clone(),
            draft,
            acknowledge: p.ack.take(),
        });
        p.queue
            .try_send(Write {
                patch,
                drafts,
                exiting: None,
            })
            .map_err(|_| OFFLINE.into())
    }

    pub fn written(&mut self, result: ResultOf<()>) -> ResultOf<()> {
        let p = &mut self.persistence;
        let sent = p.busy.take().ok_or("Unexpected write receipt.")?;
        if result.is_err() {
            if !p.failed {
                eprintln!("Changes are not being saved. Retrying.");
            }
            p.failed = true;
            p.ack = p.ack.or(sent.acknowledge);
            p.next = Some(Instant::now() + Duration::from_secs(2));
            return Ok(());
        }
        p.failed = false;
        p.draft = sent.draft;
        if let Some(patch) = sent.patch {
            p.saved = patch.revision;
            self.store.saved(patch.revision);
            self.maintenance.record(&patch);
            self.flows.service.send(WorkflowAction::Sync(patch))?;
        }
        if let Some(outgoing) = sent.publish {
            self.bridge.send(Command::Publish(outgoing))?;
        }
        if let Some(id) = sent.acknowledge {
            self.bridge.send(Command::SavedLocal(id))?;
        }
        if p.ack.is_some() || self.store.unsaved() || self.drafts.revision() != p.draft {
            self.schedule(true);
        }
        self.reconcile()?;
        self.advance_comparisons()?;
        self.settle_requests()
    }

    /// The queue may still be flushing the previous revision. Send one
    /// final, idempotent disk checkpoint behind it, and wait for its receipt.
    pub fn drain(&self) -> ResultOf<()> {
        let (done, answer) = mpsc::channel();
        self.persistence
            .queue
            .try_send(Write {
                patch: self.store.patch(),
                drafts: (self.drafts.revision() != self.persistence.draft)
                    .then(|| self.drafts.clone()),
                exiting: Some(done),
            })
            .map_err(|_| OFFLINE)?;
        answer.recv().map_err(|_| OFFLINE)?
    }
}
