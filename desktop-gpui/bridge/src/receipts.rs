//! A delivered upsert can still be in the editor's queue, or be skipped
//! because a local save or stream owns that row. Keep only those predecessors
//! until the editor applies an update or publishes against them.
use crate::{Action, Envelope};
use async_channel::{Sender, WeakSender};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Weak},
};
use studio_domain::{Chat, Store};

#[derive(Default)]
pub struct Receipt(Option<Delivery>);

struct Delivery {
    generation: usize,
    send: WeakSender<Envelope>,
    stamp: u64,
    rows: Vec<(String, Option<Weak<Chat>>)>,
}

pub(crate) struct Report {
    stamp: u64,
    accepted: Vec<(String, bool)>,
}

impl Receipt {
    /// Call immediately after Store::receive. The store retains the same Arc
    /// only for rows it actually applied. This is independent of the later
    /// disk acknowledgement, which covers incoming and local writes together.
    pub fn applied(mut self, store: &Store) {
        self.finish(Some(store));
    }

    fn finish(&mut self, store: Option<&Store>) {
        let Some(delivery) = self.0.take() else {
            return;
        };
        let Some(send) = delivery.send.upgrade() else {
            return;
        };
        let accepted = delivery
            .rows
            .into_iter()
            .map(|(id, row)| {
                let applied = store.is_none_or(|store| match row {
                    None => store.get(&id).is_none(),
                    Some(row) => store
                        .snapshot(&id)
                        .is_some_and(|current| row.as_ptr() == Arc::as_ptr(&current)),
                });
                (id, applied)
            })
            .collect();
        let _ = send.try_send(Envelope {
            generation: delivery.generation,
            action: Action::Observed(Report {
                stamp: delivery.stamp,
                accepted,
            }),
        });
    }
}

impl Drop for Receipt {
    fn drop(&mut self) {
        // Abandoned and rejected transactions must not pin drafts or chats.
        self.finish(None);
    }
}

pub(crate) struct Pending<T> {
    stamp: u64,
    rows: HashMap<String, VecDeque<(u64, T)>>,
}

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Self {
            stamp: 0,
            rows: HashMap::new(),
        }
    }
}

impl<T> Pending<T> {
    pub fn issue(
        &mut self,
        generation: usize,
        send: &Sender<Envelope>,
        previous: BTreeMap<String, T>,
        upsert: &[Arc<Chat>],
        remove: &[String],
    ) -> Receipt {
        if previous.is_empty() && self.rows.is_empty() {
            return Receipt::default();
        }
        self.stamp += 1;
        for (id, before) in previous {
            self.rows
                .entry(id)
                .or_default()
                .push_back((self.stamp, before));
        }
        let mut rows = Vec::new();
        for row in upsert {
            if self.rows.contains_key(&row.id) {
                rows.push((row.id.clone(), Some(Arc::downgrade(row))));
            }
        }
        for id in remove {
            if self.rows.contains_key(id) {
                rows.push((id.clone(), None));
            }
        }
        if rows.is_empty() {
            return Receipt::default();
        }
        Receipt(Some(Delivery {
            generation,
            send: send.downgrade(),
            stamp: self.stamp,
            rows,
        }))
    }

    pub fn observed(&mut self, report: Report) {
        for (id, accepted) in report.accepted {
            let Some(queue) = self.rows.get_mut(&id) else {
                continue;
            };
            // A second incoming revision may already have gone out. Drop
            // only rows at or before this receipt. Repeated skipped updates
            // still share the first version seen by the editor.
            let mut earliest = None;
            while queue
                .front()
                .is_some_and(|(stamp, _)| *stamp <= report.stamp)
            {
                let (_, before) = queue.pop_front().unwrap();
                if !accepted && earliest.is_none() {
                    earliest = Some(before);
                }
            }
            if let Some(before) = earliest {
                queue.push_front((report.stamp, before));
            } else if queue.is_empty() {
                self.rows.remove(&id);
            }
        }
    }

    pub fn take(&mut self, id: &str) -> Option<T> {
        self.rows.remove(id)?.pop_front().map(|(_, before)| before)
    }
}

#[cfg(test)]
mod tests;
