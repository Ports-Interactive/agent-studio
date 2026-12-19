use super::*;

fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut result = String::new();
    for (i, d) in digits.char_indices() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(d);
    }
    result
}
impl Field {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Chat(_) => "compact-chat",
            Self::New(Provider::Claude) => "compact-claude",
            Self::New(_) => "compact-codex",
            Self::Idle => "compact-idle",
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Chat(Provider::Claude) => "Claude auto-compaction window",
            Self::Chat(_) => "Codex auto-compaction limit",
            Self::New(Provider::Claude) => "New Claude chats",
            Self::New(_) => "New Codex chats",
            Self::Idle => "Compact idle Claude chats before their cache expires",
        }
    }
    fn input(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::New(Provider::Claude) => (
                "compact-claude-size",
                "compact-claude-apply",
                "Claude auto-compaction tokens",
            ),
            Self::New(_) => (
                "compact-codex-size",
                "compact-codex-apply",
                "Codex auto-compaction tokens",
            ),
            _ => (
                "compact-chat-size",
                "compact-chat-apply",
                "Auto-compaction tokens",
            ),
        }
    }
    pub(super) fn choices(self, value: Option<u64>) -> Vec<Choice> {
        let idle = self == Self::Idle;
        let presets = if idle {
            sizes::IDLE_SIZES.to_vec()
        } else {
            sizes::AUTO_SIZES.to_vec()
        };
        let mut choices = vec![Choice::new("auto", if idle { "Off" } else { "Automatic" })];
        for n in sizes::options(presets, value) {
            let label = if idle {
                format!("From {} tokens", studio_usage::compact_tokens(n))
            } else {
                format!("{} tokens", grouped(n))
            };
            choices.push(Choice::new(n.to_string(), label));
        }
        if !idle {
            choices.push(Choice::new("custom", "Custom size…"));
        }
        choices
    }
}

impl Studio {
    fn size_view(&self, edit: &Editor, cx: &Context<Self>) -> Div {
        let p = palette();
        let field = edit.field;
        let mut group = col()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(zoom_px(7.))
            .when(!matches!(field, Field::Chat(_)), |d| {
                d.child(label(field.label(), 12., p.sub))
            })
            .child(self.option_input(field.id(), edit.picker.clone()));
        if edit.custom {
            let (id, apply, name) = field.input();
            let valid = !edit.disabled && edit.amount(cx).is_some();
            group = group.child(
                row()
                    .w_full()
                    .gap(zoom_px(6.))
                    .child(
                        div().flex_1().min_w_0().child(
                            self.option_input(
                                id,
                                Input::new(&edit.input)
                                    .aria_label(name)
                                    .disabled(edit.disabled),
                            ),
                        ),
                    )
                    .child(self.option_button(
                        apply,
                        "Apply",
                        ButtonKind::Secondary,
                        valid,
                        cx,
                        move |s, w, cx| s.submit_size(field, w, cx),
                    )),
            );
        }
        if let Some((source, error)) = self.ws().compaction.error
            && source == field
        {
            group = group.child(
                label(error, 12., p.alert)
                    .id((field.id(), 1usize))
                    .role(Role::Alert),
            );
        }
        group
    }
    pub(in crate::workspace) fn compaction_settings(
        &self,
        width: f32,
        cx: &Context<Self>,
    ) -> Vec<Div> {
        let ui = &self.ws().compaction;
        let mut rows = Vec::new();
        let narrow = width < f32::from(ui_px(510.));
        let mut group = if narrow { col() } else { row().items_start() };
        group = group.w_full().gap(zoom_px(14.));
        for provider in [Provider::Claude, Provider::Codex] {
            if let Some(edit) = ui.get(Field::New(provider)) {
                group = group.child(
                    div()
                        .min_w_0()
                        .when(narrow, |d| d.w_full())
                        .when(!narrow, |d| d.flex_1())
                        .child(self.size_view(edit, cx)),
                );
            }
        }
        rows.push(
            self.setting("fold-vertical", "Auto-compaction", width)
                .child(group),
        );
        if let Some(edit) = ui.get(Field::Idle) {
            rows.push(
                self.setting("fold-vertical", "Idle compaction", width)
                    .child(self.size_view(edit, cx).max_w(ui_px(360.))),
            );
        }
        rows
    }
    pub(in crate::workspace) fn compaction_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let ws = self.ws();
        let editor = ws.compaction.get(Field::Chat(ws.settings().provider))?;
        let p = palette();
        let mut card = col()
            .w_full()
            .flex_none()
            .gap(zoom_px(8.))
            .px(zoom_px(12.))
            .py(zoom_px(10.))
            .bg(rgb(p.layer))
            .rounded(radius(9.))
            .child(title("Compaction", 13., p.txt))
            .child(row().child(self.option_button(
                "compact-now",
                "Compact context",
                ButtonKind::Secondary,
                self.can_compact(cx),
                cx,
                Self::manual_compaction,
            )))
            .child(self.size_view(editor, cx));
        if let Some(chat) = ws.selected() {
            let now = millis();
            if let Some(cache) = sizes::cache(chat, ws.own_turns(&chat.id)) {
                let text = ws.cache_label(cache.expires(), now);
                let duration = if cache.ttl >= 3600 {
                    "an hour".to_owned()
                } else {
                    format!("{} minutes", (cache.ttl + 30) / 60)
                };
                let tip = format!("Kept {duration} from the latest request");
                card = card.child(
                    label(text.clone(), 12., p.muted)
                        .id("prompt-cache")
                        .role(Role::Label)
                        .aria_label(text)
                        .aria_description(tip.clone())
                        .when_some(ws.inspect.as_ref(), |d, probe| {
                            d.child(probe.bounds("prompt-cache".into()))
                        })
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
                );
            }
            #[cfg(not(target_family = "wasm"))]
            if let Some(plan) = ws.idle_plan(chat, cx).filter(|p| p.until > now) {
                card = card.child(label(
                    format!(
                        "Compacts at {} if idle",
                        ws.calendar.time(&domain::iso(plan.due))
                    ),
                    12.,
                    p.muted,
                ));
            }
        }
        Some(card)
    }
    pub(in crate::workspace) fn compaction_probe(&self, cx: &App) -> Value {
        let ws = self.ws();
        if !ws.ready {
            return Value::Null;
        }
        let cache = ws.prompt_cache().map(|v| v.expires());
        json!({
            "claude":sizes::default_size(&ws.store.meta,Provider::Claude),
            "codex":sizes::default_size(&ws.store.meta,Provider::Codex),
            "idle":sizes::idle_size(&ws.store.meta),"size":sizes::selected(ws.settings()),
            "custom":ws.compaction.fields.iter().find(|e|e.custom).map(|e|e.field.id()),
            "valid":ws.compaction.fields.iter().any(|e|e.custom && e.amount(cx).is_some()),
            "busy":ws.compaction.saving.is_some(),"error":ws.compaction.error.is_some(),
            "manual":self.can_compact(cx),"cache":cache,
            "cacheLabel":cache.filter(|_|ws.panel==Some(Panel::Usage)).map(|at|ws.cache_label(at,millis())),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Field, Provider, grouped};
    #[test]
    fn every_saved_threshold_stays_selectable_without_rounding() {
        assert_eq!(grouped(123), "123");
        assert_eq!(grouped(1_000_000), "1,000,000");
        for field in [
            Field::New(Provider::Claude),
            Field::Chat(Provider::Codex),
            Field::Idle,
        ] {
            for tokens in [1, 200_000, 355_222, u64::MAX] {
                let choices = field.choices(Some(tokens));
                assert_eq!(
                    choices
                        .iter()
                        .filter(|c| c.id.as_ref() == tokens.to_string())
                        .count(),
                    1
                );
                assert_eq!(
                    choices.iter().any(|c| c.id == "custom"),
                    field != Field::Idle
                );
            }
        }
    }
}
