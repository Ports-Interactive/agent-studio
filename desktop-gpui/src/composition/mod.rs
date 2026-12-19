//! Shared chat editing, completion, delivery and template controls.
mod commands;
mod completion;
mod delivery;
mod goals;
mod header;
mod hooks;
mod levels;
mod library;
mod mentions;
mod options;
#[cfg(test)]
mod reference;
mod scratch;
mod template;
mod toolbar;

use self::mentions::References;
use super::*;
use crate::controls::{Choice, Picked, Picker};

// Keep the transcript readable on a phone in landscape. In the reference,
// 844×390 leaves only the reply footer visible with a three-line composer.
// A touch screen this short keeps its pinned sidebar but uses the one-line
// composer, Enter for a newline, and the larger collapsed action-menu button.
fn phone_controls(width: f32, height: f32, touch: bool) -> bool {
    width <= 650. || (touch && width > height && height <= 500.)
}

// A zoomed desktop still has a hardware keyboard and a native title
// bar. Reuse narrow geometry without changing Enter, pointer or focus
// semantics. At the default minimum window size 300% yields 230×177.
fn desktop_fit(width: f32, height: f32, scale: f32) -> (bool, bool) {
    (
        scale > 1. && width <= 650. * scale,
        scale > 1. && height <= 380. * scale,
    )
}

// A docked phone keyboard can leave less room than all three bars.
// The input itself still scrolls through every line of the draft.
fn keyboard_rows(height: f32, line: f32) -> usize {
    ((height - 148.) / line).floor().clamp(1., 4.) as usize
}

#[cfg(test)]
mod geometry_tests {
    use super::{desktop_fit, keyboard_rows, phone_controls};

    #[test]
    fn zoomed_desktop_preserves_the_drawer_boundary_and_shortens_landscape() {
        assert_eq!(desktop_fit(650., 390., 1.), (false, false));
        assert_eq!(desktop_fit(1300., 761., 2.), (true, false));
        assert_eq!(desktop_fit(1302., 760., 2.), (false, true));
        assert_eq!(desktop_fit(1200., 760., 3.), (true, true));
        assert_eq!(desktop_fit(690., 530., 3.), (true, true));
    }

    #[test]
    fn short_keyboard_keeps_the_controls_above_the_dock() {
        assert_eq!(keyboard_rows(178., 25.), 1);
        assert_eq!(keyboard_rows(220., 25.), 2);
        assert_eq!(keyboard_rows(220., 42.), 1);
        assert_eq!(keyboard_rows(300., 25.), 4);
    }
    #[test]
    fn a_landscape_phone_retains_the_phone_editor() {
        assert!(phone_controls(390., 844., true));
        assert!(phone_controls(844., 390., true));
        assert!(phone_controls(932., 430., true));
        assert!(phone_controls(650., 844., false));
        assert!(!phone_controls(651., 844., true));
        assert!(!phone_controls(844., 390., false));
        assert!(!phone_controls(1024., 768., true));
    }
}

/// State whose owner is the verified workspace. The input itself belongs to
/// the shell. Drop its observer and all suggestions along with this state on
/// sign-out, including a later sign-in to the same workspace.
#[derive(Default)]
pub(super) struct Session {
    picker: Option<Entity<Picker>>,
    menus: Option<options::Menus>,
    image_drafts: HashMap<String, domain::Draft>,
    observer: Option<Subscription>,
    geometry: Option<(bool, usize, usize)>,
    keyboard_scroll: Option<(usize, ScrollHandle)>,
    suggestions: completion::Suggestions,
    delivery: delivery::Delivery,
    goals: goals::Goals,
    header: header::Header,
    slider: levels::Slider,
    templates: Option<library::Dialog>,
    error: Option<String>,
    caret: Option<usize>,
    comparing: bool,
}
impl Session {
    pub(super) fn finished(&mut self, id: &str) {
        self.delivery.finish(id);
    }
    fn dismiss(&mut self, cx: &mut App) {
        if let Some(picker) = &self.picker
            && picker.read(cx).is_open()
        {
            picker.update(cx, |p, cx| p.dismiss(cx));
        }
        self.suggestions.cancel_mentions();
    }
    pub(super) fn reset(&mut self, cx: &mut App) {
        self.dismiss(cx);
        self.header.leave(cx);
        self.suggestions = Default::default();
        self.error = None;
        self.caret = None;
    }
}
impl Workspace {
    fn available(&self) -> bool {
        !self.connection().is_empty()
            && self.authenticated(self.connection())
            && self
                .store
                .meta
                .fleet
                .validate_selection(self.settings(), self.location())
                .is_ok()
    }
    fn offers_fast(&self) -> bool {
        self.settings().provider != Provider::Gemini
            && self.model().is_some_and(|m| m["fastMode"] == true)
    }
    fn offers_persistence(&self, cx: &App) -> bool {
        let mission = self.selected().map_or_else(
            || {
                let flow = self.fresh.extra.get("workflow");
                flow.is_some_and(|f| f["mode"] == "mission" && !f["id"].is_string())
            },
            |chat| {
                self.workflow_view()
                    .and_then(|v| v.read(cx).chat_role(&chat.id))
                    .is_some_and(|r| r.orchestrator)
            },
        );
        !mission
            && self.settings().provider == Provider::Codex
            && (self.settings().flag("persistent")
                || self.model().is_some_and(|m| m["persistent"] == true))
    }
    fn refs(&self, text: &str) -> References {
        let key = self.key();
        let Some(entry) = self.drafts.get(&key).filter(|e| !e.extra.is_empty()) else {
            return References::default();
        };
        References::read(
            Some(entry),
            &mentions::scope(self.settings(), self.location(), &key),
            text,
        )
    }
    pub(in crate::workspace) fn has_composer_mentions(&self, _cx: &App) -> bool {
        self.drafts.get(&self.key()).is_some_and(|d| {
            ["mentions", "staleMentions"].iter().any(|k| {
                d.extra
                    .get(*k)
                    .and_then(Value::as_array)
                    .is_some_and(|tokens| !tokens.is_empty())
            })
        })
    }
    pub(super) fn record_text(&mut self, text: String) {
        self.record(text, None);
    }
    fn record(&mut self, text: String, chosen: Option<References>) {
        let key = self.key();
        self.sync_image_scratch(&key);
        let scratch = self.selected().is_none().then(|| self.fresh.clone());
        let mut refs = chosen.unwrap_or_else(|| self.refs(&text));
        let details = if refs == References::default() {
            domain::Fields::new()
        } else {
            refs.retain(&text);
            refs.details(&mentions::scope(self.settings(), self.location(), &key))
        };
        if self
            .drafts
            .set_with_details(&key, text, scratch, details, millis())
        {
            self.sync.draft_fault = None;
        }
    }
}
impl Studio {
    // Bound only inside the opt-in product probe. Never log a prompt, path,
    // value from a template, host response or selected account identity.
    pub(super) fn composition_probe(&self, cx: &App) -> Value {
        let ws = self.ws();
        if !ws.ready || ws.active.is_empty() {
            return Value::Null;
        }
        let editor = self.compose.read(cx);
        let caret = editor.selected_range();
        let key = ws.key();
        let refs = ws.refs(ws.drafts.text(&key));
        let send = ws.send_state();
        json!({
            "caret":[caret.start,caret.end],
            "picker":ws.writing.picker.as_ref().is_some_and(|p|p.read(cx).is_open()),
            "modelIndex":ws.model_list().iter().position(|m|m["id"]==ws.settings().model),
            "loading":ws.writing.suggestions.catalog.pending,
            "choices":ws.writing.suggestions.catalog.extra.len(),
            "issue":ws.writing.error.is_some(),
            "agentOpen":ws.agent_picker_open(cx),"project":ws.location().is_some_and(|l|!l.path.is_empty()),"choosing":ws.writing.header.pending.is_some(),"folder":self.folder_probe(),"mentionsSet":ws.has_composer_mentions(cx),"mention":refs.selected.len(),"stale":refs.stale.len(),
            "matches":ws.writing.suggestions.match_count(),
            "scratch":ws.selected().is_none(),"scratches":ws.unsent_scratches().count(),
            "placed":ws.location().is_some(),"projectsReady":ws.projects_ready(),
            "templates":ws.store.meta.list("inputTemplates").len(),
            "level":ws.reasoning_choice(cx),"levels":ws.reasoning_stops(cx).len(),
            "rest":ws.selected().and_then(Conversation::running).is_some_and(|m|m.get("resting")["until"].is_number()),
            "upNext":ws.selected().and_then(Conversation::running).is_some_and(|m|m.get("resting")["upNext"].is_string()),
            "handoff":ws.can_take_over(&ws.active),
            "direct":send.direct,
            "stop":send.stop,"send":send.send,"steer":send.steer,"steering":send.steering
        })
    }
    fn zoomed_desktop(w: &Window) -> (bool, bool) {
        if cfg!(target_family = "wasm") {
            (false, false)
        } else {
            let visible = w.fully_visible_bounds().size;
            desktop_fit(visible.width.into(), visible.height.into(), zoom())
        }
    }
    pub(crate) fn drawer_layout(w: &Window) -> bool {
        Self::compact(w) || Self::zoomed_desktop(w).0
    }
    pub(crate) fn short_desktop(w: &Window) -> bool {
        Self::zoomed_desktop(w).1
    }
    fn small_composer(w: &Window) -> bool {
        let (narrow, short) = Self::zoomed_desktop(w);
        narrow || short || Self::composer_phone(w)
    }
    pub(crate) fn composer_phone(w: &Window) -> bool {
        // The safe width fixes the navigation and row layout. Use the
        // keyboard-free height for classifying a landscape phone, so raising
        // a keyboard on a tablet cannot change the Enter key mid-draft.
        cfg!(target_family = "wasm")
            && phone_controls(
                w.fully_visible_bounds().size.width.into(),
                w.viewport_size().height.into(),
                touch_controls(),
            )
    }
    pub(in crate::workspace) fn short_keyboard(w: &Window) -> bool {
        if !Self::composer_phone(w) || !touch_controls() {
            return false;
        }
        let layout = w.viewport_size();
        let visible = w.visual_viewport_bounds().size;
        // Pinch zoom changes both dimensions. A docked keyboard only
        // shortens the visual viewport, including on a held layout.
        (layout.width - visible.width).abs() < px(1.)
            && layout.height - visible.height > px(64.)
            && w.fully_visible_bounds().size.height < zoom_px(320.)
    }

    pub(super) fn setup_composer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ws().ready || self.ws().sync.closing || self.ws().active.is_empty() {
            return;
        }
        self.setup_header(w, cx);
        if self.ws().writing.picker.is_none() {
            let picker = cx.new(|cx| {
                Picker::new("Commands and skills", w, cx)
                    .completion(&self.compose)
                    .width(376.)
            });
            cx.subscribe_in(&picker, w, |s, _, ev: &Picked, w, cx| {
                s.choose_completion(ev.id.as_ref(), w, cx)
            })
            .detach();
            let observer = cx.observe_in(&self.compose, w, |s, input, w, cx| {
                // Avoid materializing the Rope on blink/paint notifications.
                let ws = s.ws();
                if !ws.ready
                    || ws.active.is_empty()
                    || ws.panel.is_some()
                    || ws.page != Page::Chats
                    || !input.focus_handle(cx).is_focused(w)
                {
                    return;
                }
                let edit = input.read(cx);
                let now = (!edit.is_composing()).then(|| edit.selected_range().start);
                if ws.writing.caret != now {
                    s.check_completion(w, cx);
                }
            });
            let state = &mut self.ws_mut().writing;
            state.picker = Some(picker);
            state.observer = Some(observer);
        }
        let starting = self.ws().starting();
        if self.compose.read(cx).is_editable() == starting {
            self.compose
                .update(cx, |e, cx| e.set_readonly(starting, cx));
        }
        let comparing = self
            .ws()
            .repos
            .view
            .read(cx)
            .scope()
            .is_some_and(|s| s.runs.is_some());
        if self.ws().writing.comparing != comparing {
            self.ws_mut().writing.comparing = comparing;
            self.update_hint(w, cx);
        }
        self.setup_choices(w, cx);
        self.setup_levels(w, cx);
        self.trim_templates();
        let phone = Self::composer_phone(w);
        let height = f32::from(w.fully_visible_bounds().size.height);
        let (_, line) = Self::composer_metrics(phone);
        let line = f32::from(line);
        let small = Self::small_composer(w);
        let min = if small { 1 } else { 3 };
        let short = Self::short_desktop(w);
        let max = if Self::short_keyboard(w) || short {
            if self
                .ws()
                .writing
                .keyboard_scroll
                .as_ref()
                .is_none_or(|(session, _)| *session != self.session)
            {
                self.ws_mut().writing.keyboard_scroll = Some((self.session, ScrollHandle::new()));
            }
            if short {
                // Leave a readable slice of the selected reply under the header.
                ((height / zoom() - 212.) / (line / zoom()))
                    .floor()
                    .clamp(1., 4.) as usize
            } else {
                keyboard_rows(height / zoom(), line / zoom())
            }
        } else {
            self.ws_mut().writing.keyboard_scroll = None;
            if small {
                4
            } else {
                (((height * 0.5 - f32::from(zoom_px(32.) + control_px(32.))) / line)
                    .floor()
                    .max(1.) as usize)
                    .max(min)
            }
        };
        let size = (phone, min, max);
        if self.ws().writing.geometry != Some(size) {
            // Rotation from a larger tablet layout should respect an editor
            // the user is already typing into. Otherwise rest the composer.
            if phone
                && self.ws().writing.geometry.is_some_and(|g| !g.0)
                && self.ws().selected().is_some()
                && !self.compose.focus_handle(cx).is_focused(w)
            {
                self.ws_mut().resting = true;
            }
            self.ws_mut().writing.geometry = Some(size);
            self.compose.update(cx, |e, cx| {
                e.set_submit_on_enter(!phone, cx);
                e.set_auto_grow(min, max, cx);
            });
        }
        if !self.ws().writing.suggestions.valid(self.ws()) {
            self.ws_mut().writing.reset(cx);
        }
        self.ws_mut().track_stop();
    }

    pub(super) fn writing_event(
        &mut self,
        event: &InputEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let state = &mut self.ws_mut().writing;
                state.error = None;
                state.suggestions.resume = None;
                self.check_completion(w, cx);
            }
            InputEvent::Focus => self.check_completion(w, cx),
            InputEvent::Blur => self.ws_mut().writing.dismiss(cx),
            _ => {}
        }
    }
    pub(super) fn composition_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.header_key(key, w, cx) {
            return true;
        }
        let ws = self.ws();
        if ws.writing.menus.as_ref().is_some_and(|m| m.open(cx)) {
            return true;
        }
        if ws.panel == Some(Panel::Effort) {
            return self.reasoning_key(key, w, cx);
        }
        if ws.page != Page::Chats
            || ws.panel.is_some()
            || !self.compose.focus_handle(cx).is_focused(w)
        {
            return false;
        }
        if let Some(menu) = &ws.writing.picker
            && menu.read(cx).is_open()
            && menu.update(cx, |p, cx| p.handle_key(key, w, cx))
        {
            if key.key == "escape" {
                self.ws_mut().writing.dismiss(cx);
            }
            return true;
        }
        // Let the editor's own command move (or extend selection) within a
        // draft. Ctrl+Home/End remain chat navigation with an empty editor.
        key.modifiers.control
            && matches!(key.key.as_str(), "home" | "end")
            && !ws.drafts.text(&ws.key()).is_empty()
    }
    /// Programmatic edits are undoable as one operation. GPUI's replacement
    /// API is silent, so record the resulting text and native identities here.
    fn splice_text(
        &mut self,
        range: std::ops::Range<usize>,
        text: &str,
        caret: usize,
        chosen: Option<References>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        ws.writing.dismiss(cx);
        ws.writing.error = None;
        ws.writing.caret = Some(caret);
        ws.resting = false;
        let changed = self.compose.update(cx, |edit, cx| {
            edit.set_selected_range(range, cx);
            edit.replace(text.to_string(), w, cx);
            edit.set_selected_range(caret..caret, cx);
            edit.focus(w, cx);
            edit.value().to_string()
        });
        self.ws_mut().record(changed, chosen);
        self.schedule_save(w, cx);
        cx.notify();
    }
    fn writing_error(&mut self, error: impl Into<String>, cx: &mut Context<Self>) {
        self.ws_mut().writing.error = Some(error.into());
        cx.notify();
    }
}
