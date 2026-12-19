//! An unsent image belongs to its scratch folder and account for this
//! session only. No image bytes, references or empty placeholders enter
//! the durable draft stream. Reconcile the pair only on draft/media events.
use super::*;

impl Workspace {
    pub(in crate::workspace) fn follow_image_defaults(
        &mut self,
        update: domain::compaction::Update,
    ) {
        for draft in self.writing.image_drafts.values_mut() {
            if let Some(scratch) = &mut draft.scratch {
                update.follow(scratch);
            }
        }
    }
    pub(in crate::workspace) fn sync_image_scratch(&mut self, key: &str) {
        let Some(id) = key.strip_prefix("scratch:") else {
            return;
        };
        let keep = self
            .attachments
            .get(key)
            .is_some_and(|imgs| !imgs.is_empty())
            || self.uploads.get(key).is_some_and(|&n| n != 0);
        let images = &mut self.writing.image_drafts;
        if !keep {
            if images.remove(key).is_some() {
                self.nav_index.clear()
            }
            return;
        }
        if id != self.active || self.store.get(id).is_some() {
            // Navigation captured the place before a background upload
            // started reporting results. The new chat must never own it.
            return;
        }
        if images.get(key).and_then(|d| d.scratch.as_ref()) == Some(&self.fresh) {
            return;
        }
        images.insert(
            key.to_owned(),
            domain::Draft {
                key: key.to_owned(),
                text: String::new(),
                updated_at: millis(),
                scratch: Some(self.fresh.clone()),
                shared: None,
                extra: domain::Fields::new(),
            },
        );
        self.nav_index.clear();
    }
    pub(in crate::workspace) fn scratch_draft(&self, key: &str) -> Option<&domain::Draft> {
        self.drafts
            .get(key)
            .or_else(|| self.writing.image_drafts.get(key))
    }
    pub(in crate::workspace) fn unsent_scratches(&self) -> impl Iterator<Item = &domain::Draft> {
        self.drafts.scratches().chain(
            self.writing
                .image_drafts
                .values()
                .filter(|d| self.drafts.get(&d.key).is_none()),
        )
    }
    pub(in crate::workspace) fn scratch_title(&self, draft: &domain::Draft) -> String {
        let title = draft.title();
        if title.is_empty() && self.writing.image_drafts.contains_key(&draft.key) {
            "Image conversation".into()
        } else {
            title
        }
    }
}

impl Studio {
    pub(in crate::workspace) fn discard_draft(
        &mut self,
        id: &str,
        stamp: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = format!("scratch:{id}");
        let ws = self.ws_mut();
        if ws.store.get(id).is_some()
            || ws.scratch_draft(&key).is_none_or(|d| d.updated_at != stamp)
        {
            self.warn("The draft changed. Open it again before discarding.", cx);
            return;
        }
        let pending = ws.uploads.remove(&key).is_some();
        ws.attachments.remove(&key);
        ws.drafts.set(&key, String::new(), None, millis());
        ws.sync_image_scratch(&key);
        if ws.active == id {
            // Preserve folder, model and account choices. If an image read
            // is still running, retire the key so its completion cannot
            // take a slot from a later upload in this composer.
            if pending {
                ws.active = new_id();
                self.session = self.session.wrapping_add(1);
            }
            self.set_composer(String::new(), w, cx);
        }
    }
}
