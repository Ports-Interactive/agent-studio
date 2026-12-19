//! Releasing work is a cache operation. A projection never publishes a revision,
//! advances a save acknowledgement, or holds the lifetime of an expanded chat.
use super::{Store, recorded};
use crate::{Block, Chat, Message, Properties, Role};
use std::sync::{Arc, Weak};

#[derive(Debug)]
pub struct StoredProjection {
    source: Weak<Chat>,
    light: Arc<Chat>,
    kept: Arc<Vec<String>>,
}

fn busy(chat: &Chat) -> bool {
    chat.messages.iter().any(|m| {
        m.running()
            || m.get("backgroundWait").is_number()
            || m.get("autoContinue").is_object() && m.get("autoContinue")["off"] != true
    }) || chat.get("rewind")["removed"]
        .as_array()
        .is_some_and(|rows| {
            rows.iter()
                .any(|m| m["status"] == "running" || m["backgroundWait"].is_number())
        })
}

impl StoredProjection {
    /// A native file is always complete after it has been committed. Build its
    /// projection on a worker when local edits retired the original one. A
    /// Viewer must only restore a projection its own replica supplied.
    #[cfg(any(test, not(target_family = "wasm")))]
    pub fn from_desktop(source: &Arc<Chat>) -> Option<Self> {
        let mut light = source.clone();
        let kept = project(&mut light)?;
        Some(Self {
            source: Arc::downgrade(source),
            light,
            kept,
        })
    }
    pub fn describes(&self, current: &Chat) -> bool {
        std::ptr::eq(self.source.as_ptr(), current)
    }
}

fn project(source: &mut Arc<Chat>) -> Option<Arc<Vec<String>>> {
    if busy(source) {
        return None;
    }
    let mut kept = Vec::new();
    let chat = Arc::make_mut(source);
    for m in &mut chat.messages {
        if m.role != Role::Assistant
            || (!m.extra.contains_key("fileChanges")
                && m.blocks
                    .iter()
                    .all(|b| matches!(b.as_ref(), Block::Markdown { .. })))
        {
            continue;
        }
        kept.push(m.id.clone());
        // A streaming snapshot, report or workflow may hold the original.
        // Never copy a large diff just to throw that copy away.
        let Message {
            id,
            role,
            blocks,
            status,
            created_at,
            settings,
            run_id,
            extra,
        } = &**m;
        *m = Arc::new(Message {
            id: id.clone(),
            role: *role,
            status: *status,
            created_at: created_at.clone(),
            settings: settings.clone(),
            run_id: run_id.clone(),
            blocks: blocks
                .iter()
                .filter(|b| matches!(b.as_ref(), Block::Markdown { .. }))
                .cloned()
                .collect(),
            extra: extra
                .iter()
                .filter(|(k, _)| k.as_str() != "fileChanges")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        });
    }
    recorded::release_removed(chat, &mut kept);
    (!kept.is_empty()).then(|| Arc::new(kept))
}

impl Store {
    /// Remember the exact projection and its restore IDs when attaching work.
    /// On the Viewer this retains locally authored rows and omits artifact
    /// sources only if the relay negotiated pages and supplied that projection.
    pub fn hydrate_tracked(&mut self, whole: Chat) -> Result<Option<StoredProjection>, String> {
        let id = whole.id.clone();
        let Some(kept) = self.kept.get(&id).cloned() else {
            return Ok(None);
        };
        let light = self.snapshot(&id).ok_or("Chat unavailable.")?;
        self.hydrate(whole)?;
        let current = &self.chats[&id];
        Ok((!busy(current)).then(|| StoredProjection {
            source: Arc::downgrade(current),
            light,
            kept,
        }))
    }

    pub fn can_release(&self, id: &str) -> bool {
        !self.unsaved_chat(id)
            && !self.is_light(id)
            && self.queue(id).next().is_none()
            && !self.live.values().any(|item| item.chat_id == id)
            && self.chats.contains_key(id)
    }

    /// Compare the exact object at installation. Even an already-saved edit,
    /// a remote replacement with the same revision or a deletion followed by
    /// an insertion of the same ID invalidates the weak reference.
    pub fn return_to_projection(&mut self, projection: StoredProjection) -> Option<Arc<Chat>> {
        let id = &projection.light.id;
        if !self.can_release(id) || !projection.describes(self.get(id)?) {
            return None;
        }
        self.kept.insert(id.to_string(), projection.kept);
        Some(std::mem::replace(self.chats.get_mut(id)?, projection.light))
    }

    /// Synchronous helper for callers already on a native worker.
    pub fn release_work(&mut self, id: &str) -> bool {
        if self.can_release(id)
            && let Some(kept) = project(self.chats.get_mut(id).expect("present"))
        {
            self.kept.insert(id.into(), kept);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests;
