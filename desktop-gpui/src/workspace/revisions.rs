//! History operations use immutable snapshots. Host reads, transcript conversion,
//! image decoding and edits run off the window thread. Only an acknowledged
//! revision can retire the CLI that still knows the previous history.
use super::*;
use crate::revisions::{RevisionEvent as Event, Revisions};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use studio_revisions::{
    self as history, Composer, FileAction, FileTarget, Job, Listing, Placement, Source,
};

#[cfg(not(target_family = "wasm"))]
mod device;

const STALE: &str = "The conversation changed. Try again.";
const BUSY: &str = "Wait for the current operation to finish.";

enum Operation {
    Fork(Option<String>),
    Rewind,
    Revise(Option<String>),
    Files(Option<String>),
}

struct Pending {
    chat: String,
    operation: Operation,
}

struct Prepared {
    epoch: Option<u64>,
    source: Arc<Conversation>,
    next: Arc<Conversation>,
    input: Option<Submission>,
    missing: usize,
}

struct Rollback {
    before: Composer,
    placed: Composer,
    placement: Option<Placement>,
    artifact: content::HiddenArtifact,
}

pub(super) struct Bridge {
    pub(super) view: Entity<Revisions>,
    #[cfg(not(target_family = "wasm"))]
    device: Option<Arc<studio_host::DeviceHistory>>,
    pending: Option<Pending>,
    waiting: Option<Prepared>,
    rewind_source: std::sync::Weak<Conversation>,
    busy: Option<String>,
    placements: HashMap<String, Placement>,
    navigation: u64,
}

impl Bridge {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn changing(&self, cx: &App) -> bool {
        self.busy.is_some()
            || self.waiting.is_some()
            || self.pending.is_some()
            || self.view.read(cx).visible()
    }

    pub(super) fn new(
        w: &mut Window,
        cx: &mut Context<Studio>,
        probe: Option<probe::Probe>,
    ) -> Self {
        let view = cx.new(|cx| {
            let view = Revisions::new(w, cx);
            if let Some(probe) = probe {
                view.with_probe(move |id| probe.bounds(id.into()).into_any_element())
            } else {
                view
            }
        });
        let instance = view.entity_id();
        cx.subscribe_in(&view, w, move |s, _, e: &Event, w, cx| {
            if s.ws().revisions.view.entity_id() == instance && s.ws().ready && !s.ws().sync.closing
            {
                s.revision_event(e, w, cx);
            }
        })
        .detach();
        cx.observe(&view, move |s, _, cx| {
            if s.ws().revisions.view.entity_id() == instance {
                #[cfg(not(target_family = "wasm"))]
                if !s.ws().revisions.view.read(cx).device() {
                    s.ws_mut().revisions.device = None;
                }
                cx.notify()
            }
        })
        .detach();
        Self {
            view,
            #[cfg(not(target_family = "wasm"))]
            device: None,
            pending: None,
            waiting: None,
            rewind_source: Default::default(),
            busy: None,
            placements: HashMap::new(),
            navigation: 0,
        }
    }
    pub(super) fn locked(&self, id: &str) -> bool {
        self.busy.as_deref() == Some(id) || self.pending.as_ref().is_some_and(|p| p.chat == id)
    }
}

impl Workspace {
    pub(super) fn can_revise(&self, chat: &Conversation) -> bool {
        self.ready
            && !self.sync.closing
            && self.active == chat.id
            && chat.running().is_none()
            && !self.revisions.locked(&chat.id)
            && !self.repos.locked(&chat.id)
            && !self.uploads.contains_key(&self.key())
            && self.store.queue(&chat.id).next().is_none()
    }
    fn revision_snapshot(&self, id: &str) -> Result<Arc<Conversation>, String> {
        if !self.ready || self.sync.closing || self.active != id || self.store.is_light(id) {
            return Err(STALE.into());
        }
        let source = self.store.snapshot(id).ok_or(STALE)?;
        if source.running().is_some() || self.store.queue(id).next().is_some() {
            return Err("Wait for the reply and queued messages to finish.".into());
        }
        if self.repos.locked(id) || self.uploads.contains_key(&self.key()) {
            return Err(BUSY.into());
        }
        Ok(source)
    }
    fn current_revision(&self, source: &Arc<Conversation>) -> bool {
        self.revision_snapshot(&source.id)
            .is_ok_and(|chat| Arc::ptr_eq(source, &chat))
    }
    fn revision_draft(&self, id: &str) -> Composer {
        let key = format!("chat:{id}");
        Composer::read(
            self.drafts.text(&key).to_string(),
            self.attachments.get(&key).cloned().unwrap_or_default(),
            self.drafts.get(&key).map(|d| &d.extra),
        )
    }
}
impl Studio {
    pub(super) fn undone_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let ws = self.ws();
        let chat = ws.selected().filter(|c| c.get("rewind").is_object())?;
        let p = palette();
        Some(
            row()
                .w_full()
                .gap(zoom_px(6.))
                .flex_wrap()
                .child(icon("rewind", 15., p.sub))
                .child(label("Conversation rewound. Files unchanged.", 12., p.sub))
                .child(self.history_action(
                    "undo-rewind".into(),
                    "Undo rewind",
                    "undo-2",
                    !ws.can_revise(chat),
                    cx,
                    Self::undo_rewind,
                )),
        )
    }
    pub(super) fn history_action(
        &self,
        id: String,
        name: &'static str,
        glyph: &'static str,
        disabled: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        self.history_button((id, name, glyph), disabled, false, cx, action)
    }
    fn history_button(
        &self,
        item: (String, &'static str, &'static str),
        disabled: bool,
        short: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let (id, name, glyph) = item;
        let p = palette();
        let button = if disabled {
            row()
                .id(SharedString::from(id))
                .role(gpui_kit::Role::Button)
                .aria_label(name)
                .aria_disabled(true)
                .opacity(0.5)
                .flex_none()
        } else {
            self.action(id, name, cx, action)
        };
        if short {
            return button
                .justify_center()
                .size(crate::history::reply_button_side(short))
                .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
                .child(icon(glyph, 14., p.muted));
        }
        button
            .min_h(control_px(25.))
            .px(zoom_px(2.))
            .gap(zoom_px(5.))
            .child(icon(glyph, 13., p.muted))
            .child(label(name, 11., p.muted).font_weight(FontWeight::MEDIUM))
    }
    pub(super) fn reply_actions(
        &self,
        chat: &Conversation,
        m: &domain::Message,
        footer: Option<Div>,
        cx: &Context<Self>,
    ) -> Div {
        let ws = self.ws();
        // Reuse the wrapping status row on a short desktop so each
        // operation keeps its keyboard position and its full hit area.
        let short = footer.is_some();
        let mut actions = footer.unwrap_or_else(|| {
            row()
                .w_full()
                .flex_wrap()
                .gap_x(zoom_px(14.))
                .gap_y(zoom_px(4.))
        });
        if m.flag("filesUndone") {
            actions = actions.child(label("File edits undone", 12., palette().muted));
        } else if let Some(run) = m.run_id.clone()
            && m.get("fileChanges")["edits"]
                .as_array()
                .is_some_and(|edits| !edits.is_empty())
        {
            actions = actions.child(self.history_button(
                (format!("undo-edits-{}", m.id), "Undo edits", "undo-2"),
                !ws.can_revise(chat),
                short,
                cx,
                move |s, w, cx| s.undo_files_for(&run, w, cx),
            ));
        }
        let reply = m.id.clone();
        let disabled = ws.revisions.locked(&chat.id)
            || ws.repos.locked(&chat.id)
            || ws.uploads.contains_key(&ws.key());
        actions = actions.child(self.history_button(
            (format!("fork-{}", m.id), "Fork from here", "git-fork"),
            disabled,
            short,
            cx,
            move |s, w, cx| s.fork_chat(Some(&reply), w, cx),
        ));
        if self.can_retry_reply(&m.id, cx) && m.get("workflowDefinition").is_null() {
            actions = actions.child(self.history_button(
                ("retry-reply".into(), "Retry", "rotate-ccw"),
                false,
                short,
                cx,
                Self::retry_reply,
            ));
        }
        actions
    }
    fn revision_work<T: Send + 'static>(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let instance = self.ws().revisions.view.entity_id();
        cx.spawn_in(w, async move |weak, app| {
            let result = app.background_executor().spawn(async move { work() }).await;
            let _ = weak.update_in(app, |s, w, cx| {
                if s.ws().revisions.view.entity_id() == instance
                    && s.ws().ready
                    && !s.ws().sync.closing
                {
                    done(s, result, w, cx)
                }
            });
        })
        .detach();
    }

    pub(super) fn sync_revisions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.ready || ws.sync.closing {
            return;
        }
        if !ws.revisions.placements.is_empty()
            && ws.revisions.navigation != ws.store.navigation_revision()
        {
            ws.revisions.navigation = ws.store.navigation_revision();
            ws.revisions.placements.retain(|id, _| {
                ws.store
                    .get(id)
                    .is_some_and(|c| c.get("rewind").is_object())
            });
        }
        if ws
            .revisions
            .pending
            .as_ref()
            .is_some_and(|p| !ws.loading.contains(&p.chat))
            && let Some(p) = ws.revisions.pending.take()
        {
            if ws.store.is_light(&p.chat) {
                self.warn("Could not load the full conversation.", cx)
            } else {
                self.start_revision(p, w, cx)
            }
        }
        if let Some(p) = self.ws_mut().revisions.waiting.take() {
            self.finish_revision(p, w, cx)
        }
    }
    pub(crate) fn can_fork(&self, reply: Option<&str>) -> bool {
        self.ws().selected().is_some_and(|chat| {
            if reply.is_none() {
                chat.messages
                    .iter()
                    .rev()
                    .any(|m| m.role == domain::Role::Assistant && m.status != Status::Running)
            } else {
                history::fork_point(chat, reply).is_some()
            }
        })
    }
    pub(crate) fn fork_chat(
        &mut self,
        reply: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.ws().active.clone();
        self.fork_conversation(&id, reply, w, cx)
    }
    pub(crate) fn fork_conversation(
        &mut self,
        chat: &str,
        reply: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_revision(
            chat.to_string(),
            Operation::Fork(reply.map(str::to_owned)),
            w,
            cx,
        )
    }
    pub(crate) fn open_rewind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_revision(self.ws().active.clone(), Operation::Rewind, w, cx)
    }
    pub(crate) fn rewind_here(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_revision(
            self.ws().active.clone(),
            Operation::Revise(Some(id.to_string())),
            w,
            cx,
        )
    }
    pub(crate) fn undo_rewind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_revision(self.ws().active.clone(), Operation::Revise(None), w, cx)
    }
    pub(crate) fn open_undo_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_revision(self.ws().active.clone(), Operation::Files(None), w, cx)
    }
    pub(crate) fn undo_files_for(&mut self, run: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_revision(
            self.ws().active.clone(),
            Operation::Files(Some(run.to_owned())),
            w,
            cx,
        )
    }
    fn begin_revision(
        &mut self,
        chat: String,
        operation: Operation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if !ws.ready || ws.sync.closing || ws.store.get(&chat).is_none() {
            return self.warn("Open a conversation first.", cx);
        }
        if ws.revisions.busy.is_some()
            || ws.revisions.pending.is_some()
            || ws.revisions.view.read(cx).visible()
            || ws.repos.locked(&chat)
        {
            return self.warn(BUSY, cx);
        }
        let pending = Pending { chat, operation };
        if ws.store.is_light(&pending.chat) {
            self.hydrate(pending.chat.clone(), cx);
            if self.ws().loading.contains(&pending.chat) {
                self.ws_mut().revisions.pending = Some(pending);
                cx.notify()
            }
        } else {
            self.start_revision(pending, w, cx)
        }
    }
    fn start_revision(&mut self, p: Pending, w: &mut Window, cx: &mut Context<Self>) {
        let id = p.chat;
        if let Operation::Fork(reply) = p.operation {
            return self.duplicate_history(&id, reply, w, cx);
        }
        let source = match self.ws().revision_snapshot(&id) {
            Ok(c) => c,
            Err(e) => return self.warn(e, cx),
        };
        let view = self.ws().revisions.view.clone();
        match p.operation {
            Operation::Fork(_) => unreachable!(),
            Operation::Rewind => {
                self.ws_mut().revisions.busy = Some(id.clone());
                let work = source.clone();
                self.revision_work(
                    w,
                    cx,
                    move || history::prompts(&work),
                    move |s, options, _, cx| {
                        s.ws_mut().revisions.busy = None;
                        if !s.ws().current_revision(&source) {
                            return s.warn(STALE, cx);
                        }
                        if options.is_empty() {
                            return s.warn("There are no messages to rewind.", cx);
                        }
                        s.ws_mut().revisions.rewind_source = Arc::downgrade(&source);
                        view.update(cx, |v, cx| v.rewind(id, options, cx));
                    },
                );
            }
            Operation::Revise(prompt) => self.prepare_revision(None, source, prompt, w, cx),
            Operation::Files(run) => match FileTarget::read(&source, run.as_deref()) {
                Ok(target) => view.update(cx, |v, cx| v.files(target, cx)),
                Err(e) => self.warn(e, cx),
            },
        }
    }
    fn revision_event(&mut self, e: &Event, w: &mut Window, cx: &mut Context<Self>) {
        match e {
            Event::Read(epoch) => self.read_histories(*epoch, w, cx),
            Event::List(epoch, source) => self.list_history(*epoch, source.clone(), w, cx),
            Event::Import(epoch, job) => self.import_history(*epoch, job.clone(), w, cx),
            Event::Open(chat) => self.open_history(chat, w, cx),
            Event::Files(epoch, target, action) => {
                self.apply_files(*epoch, target.clone(), *action, w, cx)
            }
            Event::Rewind(epoch, chat, prompt) => {
                if !self.ws().revisions.view.read(cx).accepts(*epoch) {
                    return;
                }
                match self.ws().revision_snapshot(chat) {
                    Ok(source) => {
                        if self
                            .ws()
                            .revisions
                            .rewind_source
                            .upgrade()
                            .is_none_or(|previous| !Arc::ptr_eq(&previous, &source))
                        {
                            return self.revision_result(Some(*epoch), Err(STALE.into()), cx);
                        }
                        self.prepare_revision(Some(*epoch), source, Some(prompt.clone()), w, cx)
                    }
                    Err(error) => self.revision_result(Some(*epoch), Err(error), cx),
                }
            }
        }
    }
    fn revision_result(
        &mut self,
        epoch: Option<u64>,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        self.ws_mut().revisions.busy = None;
        if let Some(epoch) = epoch {
            self.ws()
                .revisions
                .view
                .clone()
                .update(cx, |v, cx| v.rewind_result(epoch, result, cx));
        } else if let Err(error) = result {
            self.warn(error, cx)
        }
        cx.notify()
    }

    fn prepare_revision(
        &mut self,
        epoch: Option<u64>,
        source: Arc<Conversation>,
        prompt: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        ws.revisions.busy = Some(source.id.clone());
        self.revision_work(
            w,
            cx,
            move || {
                let (next, mut input) = history::revise(&source, prompt.as_deref(), millis())?;
                let mut decoded = Vec::new();
                let mut missing = 0;
                if let Some(input) = &mut input {
                    input.images.retain_mut(|item| {
                        let Some(data) = item["data"].as_str() else {
                            return true;
                        };
                        let Some((reference, image)) =
                            STANDARD.decode(data).ok().and_then(|bytes| {
                                let name = item["name"].as_str().unwrap_or("Image");
                                let reference = studio_relay::image_reference(name, &bytes).ok()?;
                                Some((reference, media::picture(bytes).ok()?))
                            })
                        else {
                            missing += 1;
                            return false;
                        };
                        *item = reference;
                        decoded.push((media::key(item), image));
                        true
                    })
                }
                Ok((
                    Prepared {
                        epoch,
                        source,
                        next: Arc::new(next),
                        input,
                        missing,
                    },
                    decoded,
                ))
            },
            move |s, result, w, cx| match result {
                Err(error) => s.revision_result(epoch, Err(error), cx),
                Ok((p, decoded)) => {
                    for (hash, img) in decoded {
                        s.ws_mut().media.remember(hash, img, cx)
                    }
                    s.finish_revision(p, w, cx);
                }
            },
        )
    }
    fn finish_revision(&mut self, mut p: Prepared, w: &mut Window, cx: &mut Context<Self>) {
        let epoch = p.epoch;
        if self.ws().active != p.source.id {
            return self.revision_result(epoch, Err(STALE.into()), cx);
        }
        if let Some(input) = &mut p.input {
            self.load_thumbnails(&input.images, cx);
            let media = &self.ws().media;
            if input
                .images
                .iter()
                .any(|item| media.available(&media::key(item)).is_none())
            {
                self.ws_mut().revisions.waiting = Some(p);
                return;
            }
            let original = input.images.len();
            input
                .images
                .retain(|item| media.available(&media::key(item)) == Some(true));
            p.missing += original - input.images.len();
        }
        if !self.ws().current_revision(&p.source) {
            return self.revision_result(epoch, Err(STALE.into()), cx);
        }
        self.capture_draft(cx);
        let id = &p.source.id;
        let ws = self.ws();
        let before = ws.revision_draft(id);
        let base = ws
            .revisions
            .placements
            .get(id)
            .map_or(&before, |placement| placement.base(&p.source, &before));
        let (placed, marker) = if let Some(input) = p.input.take() {
            let placed = base.prepend(
                input,
                ws.settings().connection_id.as_deref(),
                &ws.mention_scope(),
            );
            let marker = match Placement::new(&p.next, base.clone(), placed.clone()) {
                Ok(marker) => marker,
                Err(e) => return self.revision_result(epoch, Err(e), cx),
            };
            (placed, Some(marker))
        } else {
            (base.clone(), None)
        };
        if self.ws().sync.fault.is_some() {
            self.retry_save(w, cx)
        }
        let ws = self.ws_mut();
        if let Err(e) = ws.store.replace_idle(&p.source, p.next.clone()) {
            return self.revision_result(epoch, Err(e), cx);
        }
        let placement = ws.revisions.placements.remove(id);
        if let Some(marker) = marker {
            ws.revisions.placements.insert(id.clone(), marker);
        }
        let artifact = ws.content.hide_for_revision(id);
        if placed != before {
            self.set_revision_draft(id, &placed, w, cx)
        }
        let rollback = Rollback {
            before,
            placed,
            placement,
            artifact,
        };
        self.redraw_revision(id, w, cx);
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                let id = &p.source.id;
                if let Err(error) = result {
                    let ws = s.ws_mut();
                    if ws.store.replace_idle(&p.next, p.source.clone()).is_ok() {
                        let active = ws.active == *id;
                        ws.content
                            .restore_for_revision(id, active, rollback.artifact);
                        ws.revisions.placements.remove(id);
                        if let Some(marker) = rollback.placement {
                            ws.revisions.placements.insert(id.clone(), marker);
                        }
                        if active {
                            s.capture_draft(cx)
                        }
                        if rollback.before != rollback.placed
                            && s.ws().revision_draft(id).unchanged(&rollback.placed)
                        {
                            s.set_revision_draft(id, &rollback.before, w, cx)
                        }
                        s.redraw_revision(id, w, cx);
                        s.flush(w, cx);
                    }
                    return s.revision_result(epoch, Err(error), cx);
                }
                s.revision_result(epoch, Ok(()), cx);
                s.release_parked(id, false, w, cx);
                if s.ws().active == *id && s.ws().page == Page::Chats {
                    if p.missing > 0 {
                        let images = if p.missing == 1 { "image" } else { "images" };
                        let count = p.missing;
                        let text = format!(
                            "{count} {images} unavailable. Undo rewind to restore the message."
                        );
                        s.warn(text, cx)
                    }
                    s.focus(w, cx);
                }
            }),
        );
    }
    fn redraw_revision(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().active == id {
            self.refresh_rows(true);
            self.reconcile_interviews(w, cx);
        }
        self.observe_alerts(w, cx);
        cx.notify();
    }
    fn set_revision_draft(
        &mut self,
        id: &str,
        draft: &Composer,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = format!("chat:{id}");
        let ws = self.ws_mut();
        ws.drafts
            .set_with_details(&key, draft.text.clone(), None, draft.details(), millis());
        if draft.images.is_empty() {
            ws.attachments.remove(&key);
        } else {
            ws.attachments.insert(key, draft.images.clone());
        }
        if ws.active == id {
            self.set_composer(draft.text.clone(), w, cx)
        }
    }

    fn apply_files(
        &mut self,
        epoch: u64,
        target: FileTarget,
        action: FileAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.ws().revisions.view.clone();
        if !view.read(cx).pending_files(epoch, &target, action) {
            return;
        }
        if self.ws().sync.fault.is_some() {
            self.retry_save(w, cx)
        }
        if action != FileAction::Check {
            self.ws_mut().revisions.busy = Some(target.conversation.clone());
        }
        // A previous receipt needs no fresh preview, even if saving the chat
        // failed after the execution computer had already restored the files.
        if action == FileAction::Save {
            return self.save_file_receipt(epoch, target, w, cx);
        }
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                if !view.read(cx).pending_files(epoch, &target, action) {
                    return;
                }
                let args = result.and_then(|_| {
                    let source = s.ws().revision_snapshot(&target.conversation)?;
                    if source.settings.connection_id.is_some() {
                        s.ws()
                            .store
                            .meta
                            .fleet
                            .validate_selection(&source.settings, source.location.as_ref())?;
                    }
                    target.args(&source, action == FileAction::Apply)
                });
                match args {
                    Ok(args) => s.request("undo_files", args, w, cx, move |s, result, _, cx| {
                        s.file_reply(epoch, &target, action, result, cx)
                    }),
                    Err(error) => s.file_reply(epoch, &target, action, Err(error), cx),
                }
            }),
        )
    }
    fn file_reply(
        &mut self,
        epoch: u64,
        target: &FileTarget,
        action: FileAction,
        result: Reply,
        cx: &mut Context<Self>,
    ) {
        let view = self.ws().revisions.view.clone();
        if !view.read(cx).pending_files(epoch, target, action) {
            return;
        }
        view.update(cx, |v, cx| v.file_result(epoch, target, action, result, cx));
        let pending = view.read(cx).pending_files(epoch, target, FileAction::Save);
        self.ws_mut().revisions.busy = pending.then(|| target.conversation.clone());
        cx.notify()
    }
    fn save_file_receipt(
        &mut self,
        epoch: u64,
        target: FileTarget,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.ws().store.snapshot(&target.conversation) else {
            return self.file_reply(epoch, &target, FileAction::Save, Err(STALE.into()), cx);
        };
        let work = source.clone();
        let target_copy = target.clone();
        self.revision_work(
            w,
            cx,
            move || {
                let mut chat = (*work).clone();
                target_copy
                    .mark(&mut chat, millis())
                    .map(|changed| changed.then(|| Arc::new(chat)))
            },
            move |s, result, w, cx| {
                let applied = result.and_then(|next| {
                    if let Some(next) = next {
                        s.ws_mut().store.replace_idle(&source, next)?;
                    }
                    Ok(())
                });
                if let Err(error) = applied {
                    return s.file_reply(epoch, &target, FileAction::Save, Err(error), cx);
                }
                cx.notify();
                s.after_save(
                    w,
                    cx,
                    Box::new(move |s, result, _, cx| {
                        s.file_reply(epoch, &target, FileAction::Save, result, cx)
                    }),
                );
            },
        )
    }

    pub(crate) fn open_import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if cfg!(target_family = "wasm") {
            return self.warn(
                "Import chats in the desktop app on the computer that has them.",
                cx,
            );
        }
        let ws = self.ws();
        if !ws.ready
            || ws.sync.closing
            || ws.revisions.busy.is_some()
            || ws.revisions.pending.is_some()
        {
            return self.warn(BUSY, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        let can_device = ws
            .native
            .as_ref()
            .is_some_and(|host| !host.server && host.client.device_history_available());
        #[cfg(target_family = "wasm")]
        let can_device = false;
        let day = dates::Calendar::default();
        let fleet = ws.store.meta.fleet.clone();
        let view = ws.revisions.view.clone();
        self.ws_mut().panel = None;
        self.drawer = false;
        view.update(cx, |v, cx| {
            v.imports(
                fleet,
                can_device,
                move |ms| day.session_title(ms, millis(), false),
                w,
                cx,
            )
        });
        cx.notify()
    }
    fn read_histories(&mut self, epoch: u64, w: &mut Window, cx: &mut Context<Self>) {
        let view = self.ws().revisions.view.clone();
        if !view.read(cx).accepts(epoch) {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            self.ws_mut().revisions.device = None;
        }
        if self.ws().sync.fault.is_some() {
            self.retry_save(w, cx)
        }
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                if !view.read(cx).accepts(epoch) {
                    return;
                }
                if let Err(error) = result {
                    return view.update(cx, |v, cx| v.sources(epoch, Err(error), cx));
                }
                #[cfg(not(target_family = "wasm"))]
                if view.read(cx).device() {
                    return s.read_device(epoch, w, cx);
                }
                s.request(
                    "list_import_sources",
                    json!({}),
                    w,
                    cx,
                    move |_, result, _, cx| {
                        view.update(cx, |v, cx| {
                            v.sources(epoch, result.and_then(Source::parse), cx)
                        })
                    },
                )
            }),
        )
    }
    fn list_history(&mut self, epoch: u64, source: Source, w: &mut Window, cx: &mut Context<Self>) {
        let view = self.ws().revisions.view.clone();
        if !view.read(cx).accepts(epoch) {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if view.read(cx).device() {
            return self.list_device(epoch, source, w, cx);
        }
        self.request(
            "list_importable_chats",
            json!({"source":source.id}),
            w,
            cx,
            move |s, result, w, cx| {
                if !view.read(cx).accepts(epoch) {
                    return;
                }
                let copy = source.clone();
                s.revision_work(
                    w,
                    cx,
                    move || result.and_then(|value| Listing::parse(copy, value)),
                    move |_, result, _, cx| {
                        view.update(cx, |v, cx| v.listed(epoch, &source, result, cx))
                    },
                )
            },
        );
    }
    fn import_history(&mut self, epoch: u64, job: Job, w: &mut Window, cx: &mut Context<Self>) {
        let view = self.ws().revisions.view.clone();
        if !view.read(cx).accepts(epoch) {
            return;
        }
        if let Some(error) = self.ws().sync.fault.clone() {
            return view.update(cx, |v, cx| v.imported(epoch, &job, Err(error), cx));
        }
        #[cfg(not(target_family = "wasm"))]
        if view.read(cx).device() {
            return self.import_device(epoch, job, w, cx);
        }
        self.request("import_chat", job.args(), w, cx, move |s, result, w, cx| {
            s.convert_import(epoch, job, result, w, cx)
        })
    }
    fn convert_import(
        &mut self,
        epoch: u64,
        job: Job,
        result: Result<Value, String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.ws().revisions.view.clone();
        if !view.read(cx).accepts(epoch) {
            return;
        }
        let copy = job.clone();
        let meta = self.ws().store.meta.clone();
        self.revision_work(
            w,
            cx,
            move || {
                let output = copy.convert(result?, &meta, millis())?;
                Ok((Store::prepare_insert(output.chat)?, output.notes.len()))
            },
            move |s, result, w, cx| {
                if !view.read(cx).accepts(epoch) {
                    return;
                }
                let ready = result.and_then(|(chat, notes): (domain::PreparedChat, usize)| {
                    if chat.settings.connection_id.is_some() {
                        s.ws()
                            .store
                            .meta
                            .fleet
                            .validate_selection(&chat.settings, chat.location.as_ref())?;
                    }
                    Ok((chat, notes))
                });
                match ready {
                    Ok((chat, notes)) => s.insert_history(chat, w, cx, move |_, saved, _, cx| {
                        view.update(cx, |v, cx| {
                            v.imported(epoch, &job, saved.map(|_| notes), cx)
                        });
                    }),
                    Err(error) => view.update(cx, |v, cx| v.imported(epoch, &job, Err(error), cx)),
                }
            },
        )
    }
    fn insert_history(
        &mut self,
        chat: domain::PreparedChat,
        w: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<String, String>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let id = chat.id.clone();
        if let Err(error) = self.ws_mut().store.insert_prepared(chat) {
            return done(self, Err(error), w, cx);
        }
        let installed = self.ws().store.snapshot(&id);
        cx.notify();
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                if result.is_err()
                    && let Some(saved) = &installed
                    && s.ws()
                        .store
                        .snapshot(&id)
                        .is_some_and(|current| Arc::ptr_eq(&current, saved))
                {
                    let _ = s.ws_mut().store.remove(&id);
                }
                done(s, result.map(|_| id), w, cx);
                cx.notify();
            }),
        );
    }
    fn open_history(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self.ws().store.get(id) {
            self.history = chat.archived();
            self.search.update(cx, |e, cx| e.set_value("", w, cx));
            self.select_chat(id, w, cx)
        } else {
            self.warn("Conversation unavailable.", cx)
        }
    }
    fn duplicate_history(
        &mut self,
        id: &str,
        reply: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(source) = ws.store.snapshot(id) else {
            return self.warn(STALE, cx);
        };
        if ws.uploads.contains_key(&ws.key()) {
            return self.warn(BUSY, cx);
        }
        let selected = ws.active.clone();
        let session = self.session;
        let page = ws.page;
        let original = source.clone();
        self.ws_mut().panel = None;
        self.ws_mut().revisions.busy = Some(id.to_owned());
        self.revision_work(
            w,
            cx,
            move || {
                let chat = history::fork(&original, reply.as_deref(), millis())?;
                Store::prepare_insert(chat)
            },
            move |s, result, w, cx| {
                let ready = result.and_then(|chat| {
                    // A later live delta is fine. A rewind, changed location or
                    // replacement of the copied prefix is a different history.
                    let current = s.ws().store.get(&source.id).ok_or(STALE)?;
                    let n = chat.messages.len();
                    if current.settings != source.settings
                        || current.location != source.location
                        || current.get("historyRevision") != source.get("historyRevision")
                        || current
                            .messages
                            .get(n - 1)
                            .is_none_or(|last| last.id != source.messages[n - 1].id)
                    {
                        return Err(STALE.into());
                    }
                    Ok(chat)
                });
                let chat = match ready {
                    Ok(chat) => chat,
                    Err(e) => return s.revision_result(None, Err(e), cx),
                };
                let title = chat.title.clone();
                if s.ws().sync.fault.is_some() {
                    s.retry_save(w, cx)
                }
                s.insert_history(chat, w, cx, move |s, saved, w, cx| {
                    let id = match saved {
                        Ok(id) => id,
                        Err(e) => return s.revision_result(None, Err(e), cx),
                    };
                    s.revision_result(None, Ok(()), cx);
                    let ws = s.ws();
                    if s.session != session
                        || ws.active != selected
                        || ws.page != page
                        || ws.uploads.contains_key(&ws.key())
                        || ws.selected().is_none()
                            && (!ws.drafts.text(&ws.key()).is_empty()
                                || ws.attachments.contains_key(&ws.key()))
                    {
                        return s.warn(format!("“{title}” created in Active."), cx);
                    }
                    s.open_history(&id, w, cx)
                })
            },
        )
    }
}
