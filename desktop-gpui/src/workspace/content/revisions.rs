//! A revision can hide two independent previews on a narrow window. Keep
//! the original pane state until the workspace confirms its save.
use super::*;

pub(in crate::workspace) struct HiddenArtifact {
    pending: Option<String>,
    pane: Option<Pane>,
    modal: Option<Pane>,
}

fn artifact(p: &Pane) -> bool {
    matches!(
        p.doc.data,
        Content::Artifact { .. } | Content::Published { .. }
    )
}

impl Viewers {
    pub(in crate::workspace) fn hide_for_revision(&mut self, chat: &str) -> HiddenArtifact {
        let pending = self.pending.remove(chat);
        let pane = if self.panes.get(chat).is_some_and(artifact) {
            self.panes.remove(chat)
        } else {
            None
        };
        let modal = if self
            .modal
            .as_ref()
            .is_some_and(|p| p.doc.key.chat == chat && artifact(p))
        {
            self.modal.take()
        } else {
            None
        };
        for p in pane.iter().chain(&modal) {
            self.leave(&p.doc.key);
        }
        HiddenArtifact {
            pending,
            pane,
            modal,
        }
    }
    pub(in crate::workspace) fn restore_for_revision(
        &mut self,
        chat: &str,
        active: bool,
        hidden: HiddenArtifact,
    ) {
        if let Some(p) = hidden.pane {
            self.panes.entry(chat.to_string()).or_insert(p);
        }
        if active {
            if let Some(p) = hidden.modal {
                self.modal.get_or_insert(p);
            }
            if let Some(value) = hidden.pending {
                self.pending.entry(chat.to_string()).or_insert(value);
            }
        }
    }
}
