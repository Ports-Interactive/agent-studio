//! Shared compaction controls. Keep a per-chat override independent of
//! workspace defaults and the local computer's opt-in idle preference.
use super::*;
use crate::controls::{ButtonKind, Choice, Picked, Picker};
use domain::compaction as sizes;

mod idle;
mod view;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Chat(Provider),
    New(Provider),
    Idle,
}

impl Field {
    fn value(self, ws: &Workspace) -> Option<u64> {
        match self {
            Self::New(provider) => sizes::default_size(&ws.store.meta, provider),
            Self::Idle => sizes::idle_size(&ws.store.meta),
            Self::Chat(_) => sizes::selected(ws.settings()),
        }
    }
    fn disabled(self, ws: &Workspace, cx: &App) -> bool {
        if !ws.ready || ws.sync.closing {
            return true;
        }
        match self {
            Self::New(_) => ws.compaction.saving.is_some(),
            Self::Idle => cfg!(target_family = "wasm") || ws.compaction.saving.is_some(),
            Self::Chat(provider) => {
                ws.settings().provider != provider
                    || ws.active_run().is_some()
                    || !ws.can_compose(cx)
                    || ws.revisions.locked(&ws.active)
            }
        }
    }
    fn visible(self, ws: &Workspace) -> bool {
        ws.ready
            && match self {
                Self::Chat(provider) => {
                    ws.panel == Some(Panel::Usage) && ws.settings().provider == provider
                }
                _ => ws.page == Page::Settings && ws.panel.is_none(),
            }
    }
}

#[derive(Default)]
pub(super) struct Controls {
    owner: Option<String>,
    fields: Vec<Editor>,
    saving: Option<Field>,
    // One deadline per visible detail panel. Dropping the task on navigation
    // also cancels the timer, even when the chat's cache lasts an hour.
    cache_wake: Option<(u64, gpui_kit::Task<()>)>,
    error: Option<(Field, &'static str)>,
    #[cfg(not(target_family = "wasm"))]
    watcher: Option<gpui_kit::Task<()>>,
}

struct Editor {
    field: Field,
    picker: Entity<Picker>,
    input: Entity<InputState>,
    value: Option<u64>,
    custom: bool,
    disabled: bool,
}

impl Editor {
    fn amount(&self, cx: &App) -> Option<u64> {
        self.input
            .read(cx)
            .value()
            .trim()
            .parse()
            .ok()
            .filter(|&n| n > 0)
    }
    fn sync(&mut self, value: Option<u64>, disabled: bool, cx: &mut Context<Studio>) {
        let changed = self.value != value;
        if changed {
            self.custom = false;
            self.value = value;
        }
        let selected = if self.custom {
            "custom".into()
        } else {
            value
                .map(|n| n.to_string())
                .unwrap_or_else(|| "auto".into())
        };
        let current = self.picker.read(cx).selected().map(|c| c.id.as_ref());
        if changed || self.disabled != disabled || current != Some(selected.as_str()) {
            self.disabled = disabled;
            self.picker.update(cx, |p, cx| {
                if changed {
                    p.set_options(self.field.choices(value), &selected, cx);
                } else {
                    p.set_selected(&selected, cx);
                }
                p.set_disabled(disabled, cx);
            });
        }
    }
}

impl Controls {
    fn get(&self, field: Field) -> Option<&Editor> {
        self.fields.iter().find(|e| e.field == field)
    }
}

impl Workspace {
    fn prompt_cache(&self) -> Option<sizes::Cache> {
        let chat = self.selected()?;
        sizes::cache(chat, self.own_turns(&chat.id))
    }
    fn cache_label(&self, expires: u64, now: u64) -> String {
        if expires <= now {
            "Prompt cache expired".to_owned()
        } else {
            format!(
                "Prompt cache until {}",
                self.calendar.time(&domain::iso(expires))
            )
        }
    }

    fn compact_editor(&self, field: Field, cx: &App) -> Option<&Editor> {
        self.compaction.get(field).filter(|e| {
            field.visible(self)
                && !field.disabled(self, cx)
                && field.value(self) == e.value
                && (!matches!(field, Field::Chat(_))
                    || self.compaction.owner.as_ref() == Some(&self.key()))
        })
    }
}

impl Studio {
    fn watch_cache_expiry(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let cache = if ws.ready && ws.panel == Some(Panel::Usage) {
            ws.prompt_cache()
                .map(|c| c.expires())
                .filter(|&at| at > millis())
        } else {
            None
        };
        if ws.compaction.cache_wake.as_ref().map(|(at, _)| *at) == cache {
            return;
        }
        self.ws_mut().compaction.cache_wake = cache.map(|expires| {
            let timer = cx.spawn_in(w, async move |weak, app| {
                loop {
                    let remaining = expires.saturating_sub(millis());
                    if remaining == 0 {
                        break;
                    }
                    // Browser timers take a signed 32-bit millisecond delay.
                    // Long or changed clocks rearm against the actual wall time.
                    let delay = remaining.min(i32::MAX as u64);
                    app.background_executor()
                        .timer(std::time::Duration::from_millis(delay))
                        .await;
                }
                let _ = weak.update_in(app, |_, _, cx| cx.notify());
            });
            (expires, timer)
        });
    }

    pub(super) fn sync_compaction(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.watch_cache_expiry(w, cx);
        #[cfg(not(target_family = "wasm"))]
        self.watch_idle_compaction(w, cx);
        let ws = self.ws();
        let usage =
            ws.ready && ws.panel == Some(Panel::Usage) && sizes::supported(ws.settings().provider);
        let settings = ws.ready && ws.page == Page::Settings;
        if !usage && !settings {
            if !ws.compaction.fields.is_empty() {
                let ui = &mut self.ws_mut().compaction;
                ui.fields.clear();
                ui.owner = None;
            }
            return;
        }
        let owner = usage.then(|| ws.key());
        let mut fields = Vec::with_capacity(3);
        if usage {
            fields.push(Field::Chat(ws.settings().provider));
        } else {
            fields.extend([Field::New(Provider::Claude), Field::New(Provider::Codex)]);
            if !cfg!(target_family = "wasm") {
                fields.push(Field::Idle);
            }
        }
        if ws.compaction.owner != owner
            || fields
                .iter()
                .copied()
                .ne(ws.compaction.fields.iter().map(|e| e.field))
        {
            let editors = fields
                .iter()
                .map(|&field| self.size_editor(field, w, cx))
                .collect();
            let ui = &mut self.ws_mut().compaction;
            ui.fields = editors;
            ui.owner = owner;
        }
        for (index, field) in fields.into_iter().enumerate() {
            let value = field.value(self.ws());
            let disabled = field.disabled(self.ws(), cx);
            self.ws_mut().compaction.fields[index].sync(value, disabled, cx);
        }
    }
    pub(super) fn compaction_key(
        &self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        for field in &self.ws().compaction.fields {
            if field.field.visible(self.ws()) && field.picker.read(cx).is_open() {
                return field.picker.update(cx, |p, cx| p.handle_key(key, w, cx));
            }
        }
        false
    }
    fn size_editor(&self, field: Field, w: &mut Window, cx: &mut Context<Self>) -> Editor {
        let inspect = self.ws().inspect.clone();
        let value = field.value(self.ws());
        let disabled = field.disabled(self.ws(), cx);
        let picker = cx.new(|cx| {
            let mut picker = Picker::new(field.label(), w, cx).field(true);
            if let Some(probe) = inspect {
                picker = picker.inspect_options(move |_, option| {
                    probe
                        .bounds(format!("{}-{}", field.id(), option.id).into())
                        .into_any_element()
                });
            }
            let selected = value.map_or_else(|| "auto".into(), |n| n.to_string());
            picker.set_options(field.choices(value), &selected, cx);
            picker.set_disabled(disabled, cx);
            picker
        });
        let input = cx.new(|cx| InputState::new(w, cx).default_value("200000"));
        cx.subscribe_in(&picker, w, move |s, entity, event: &Picked, w, cx| {
            let Some(editor) = s
                .ws()
                .compact_editor(field, cx)
                .filter(|e| e.picker == *entity)
            else {
                return;
            };
            let custom = event.id.as_ref() == "custom";
            let focus = editor.input.clone();
            if let Some(edit) = s
                .ws_mut()
                .compaction
                .fields
                .iter_mut()
                .find(|e| e.field == field)
            {
                edit.custom = custom;
            }
            if custom {
                focus.update(cx, |input, cx| input.focus(w, cx));
            } else if event.id.as_ref() == "auto" {
                s.set_compaction(field, None, w, cx);
            } else if let Ok(n) = event.id.parse::<u64>()
                && n > 0
            {
                s.set_compaction(field, Some(n), w, cx);
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&input, w, move |s, entity, event: &InputEvent, w, cx| {
            if !s
                .ws()
                .compact_editor(field, cx)
                .is_some_and(|e| e.custom && e.input == *entity)
            {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } if !entity.read(cx).is_composing() => {
                    s.submit_size(field, w, cx)
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            }
        })
        .detach();
        Editor {
            field,
            picker,
            input,
            custom: false,
            value,
            disabled,
        }
    }
    fn submit_size(&mut self, field: Field, w: &mut Window, cx: &mut Context<Self>) {
        let Some(n) = self
            .ws()
            .compact_editor(field, cx)
            .filter(|e| e.custom)
            .and_then(|e| e.amount(cx))
        else {
            return;
        };
        if let Some(editor) = self
            .ws_mut()
            .compaction
            .fields
            .iter_mut()
            .find(|e| e.field == field)
        {
            editor.custom = false;
        }
        self.set_compaction(field, Some(n), w, cx);
        cx.notify();
    }
    fn set_compaction(
        &mut self,
        field: Field,
        next: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if ws.compact_editor(field, cx).is_none() || next == Some(0) {
            return;
        }
        let previous = field.value(ws);
        if next == previous {
            return;
        }
        if let Field::Chat(_) = field {
            let mut settings = ws.settings().clone();
            sizes::set(&mut settings, next);
            self.update_settings(settings, false, w, cx);
            return;
        }
        let instance = ws.instance.clone();
        let missing = !ws.store.meta.extra.contains_key("autoCompactDefaults");
        let ws = self.ws_mut();
        ws.compaction.saving = Some(field);
        ws.compaction.error = None;
        let replace = move |meta: &mut domain::Meta, value| match field {
            Field::New(provider) => sizes::set_default(meta, provider, value),
            Field::Idle => sizes::set_idle(meta, value),
            Field::Chat(_) => unreachable!(),
        };
        replace(ws.store.meta_mut(), next);
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                let ws = s.ws_mut();
                if ws.instance != instance || ws.compaction.saving != Some(field) {
                    return;
                }
                ws.compaction.saving = None;
                if field.value(ws) != next {
                    ws.compaction.error = Some((field, "This setting changed on another device."));
                } else if result.is_err() {
                    let meta = ws.store.meta_mut();
                    replace(meta, previous);
                    if matches!(field, Field::New(_))
                        && missing
                        && meta.get("autoCompactDefaults") == &json!({})
                    {
                        meta.extra.remove("autoCompactDefaults");
                    }
                    ws.compaction.error = Some((field, "The setting could not be saved."));
                } else if let Field::New(provider) = field {
                    let update = sizes::Update {
                        provider,
                        previous,
                        next,
                    };
                    if ws.selected().is_none() {
                        update.follow(&mut ws.fresh);
                    }
                    update.apply(&mut ws.drafts, millis());
                    ws.follow_image_defaults(update);
                    ws.nav_index.clear();
                    s.capture_draft(cx);
                    s.flush(w, cx);
                }
                cx.notify();
            }),
        );
    }
}
