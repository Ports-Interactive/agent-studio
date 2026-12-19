use super::*;

#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;
#[cfg(target_family = "wasm")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=studioHost,js_name=copy_theme,catch)]
    async fn copy_context(value: &str) -> Result<JsValue, JsValue>;
}

pub(super) fn card() -> Div {
    col()
        .flex_none()
        .w_full()
        .min_w_0()
        .gap(zoom_px(10.))
        .px(zoom_px(14.))
        .py(zoom_px(12.))
        .bg(rgba(palette().hover))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .rounded(radius(10.))
}
pub(super) fn strip() -> Div {
    row()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .gap_x(zoom_px(10.))
        .gap_y(zoom_px(5.))
}
pub(super) fn muted(value: impl Into<SharedString>) -> Div {
    label(value, 11., palette().muted).min_w_0()
}
pub(super) fn error(message: &str) -> Option<Stateful<Div>> {
    (!message.is_empty()).then(|| {
        label(message.to_owned(), 12., token("danger"))
            .p(zoom_px(10.))
            .my(zoom_px(6.))
            .id("context-error")
            .role(Role::Alert)
            .w_full()
            .min_w_0()
            .flex_none()
            .bg(rgba(token_rgba("danger-soft")))
            .border_1()
            .border_color(rgba(token_rgba("danger-border")))
            .rounded(radius(8.))
    })
}
pub(super) fn disabled(d: Stateful<Div>) -> Stateful<Div> {
    d.cursor_default()
        .opacity(0.46)
        .tab_stop(false)
        .aria_description("Unavailable")
}
pub(super) fn framed_text(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    mono: bool,
) -> Div {
    col()
        .w_full()
        .min_w_0()
        .flex_none()
        .p(zoom_px(12.))
        .mt(zoom_px(8.))
        .bg(rgb(token("code-bg")))
        .rounded(radius(7.))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .text_size(ui_px(13.))
        .line_height(ui_px(20.))
        .when(mono, |d| {
            d.font_family(code_font())
                .font_features(code_features())
                .text_color(rgb(token("code-text")))
                .text_size(code_px(11.5))
                .line_height(code_px(19.55))
        })
        .child(base::SelectableText::new(id, text))
}
impl Contexts {
    pub(super) fn bind(
        &self,
        button: Stateful<Div>,
        id: &str,
        enabled: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let button = button.relative().children(self.at(id));
        if !enabled {
            return disabled(button);
        }
        let key = self.state.source_key();
        button.on_click(cx.listener(move |s, _, w, cx| {
            if s.open() && s.state.source_key() == key {
                f(s, w, cx)
            }
        }))
    }
    pub(super) fn button(
        &self,
        id: &str,
        name: &'static str,
        enabled: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        self.bind(
            text_button(id.to_owned(), name, ButtonKind::Secondary),
            id,
            enabled,
            cx,
            f,
        )
    }
    pub(super) fn link(
        &self,
        id: &str,
        name: &'static str,
        enabled: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let d = command(id.to_owned(), name, ButtonKind::Quiet)
            .min_h(control_px(if touch_controls() { 32. } else { 24. }))
            .font_weight(FontWeight::MEDIUM)
            .text_size(ui_px(12.))
            .text_color(rgb(palette().accent_text))
            .child(name);
        self.bind(d, id, enabled, cx, f)
    }
    pub(super) fn disclosure(
        &self,
        id: &str,
        name: impl Into<SharedString>,
        expanded: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let name = name.into();
        let p = palette();
        let d = command(id.to_owned(), name.clone(), ButtonKind::Quiet)
            .justify_start()
            .max_w_full()
            .gap(zoom_px(5.))
            .font_weight(FontWeight::MEDIUM)
            .aria_expanded(expanded)
            .min_h(control_px(if touch_controls() { 35. } else { 22. }))
            .child(icon(
                if expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                13.,
                p.sub,
            ))
            .child(label(name, 12., p.sub).min_w_0().flex_shrink(1.));
        self.bind(d, id, true, cx, f)
    }
    pub(super) fn checked_time(&self, ms: u64) -> String {
        self.dates
            .local(ms as i64, DateStyle::PaddedTime)
            .unwrap_or_else(|| "Unknown time".into())
    }
    pub(super) fn timestamp(&self, ms: i64) -> String {
        let date = self
            .dates
            .local(ms, DateStyle::NumericDate)
            .unwrap_or_default();
        let time = self
            .dates
            .local(ms, DateStyle::TimeWithSeconds)
            .unwrap_or_default();
        if date.is_empty() {
            return "Unknown capture time".into();
        }
        format!("{date}, {time}")
    }
    pub(super) fn copy(&mut self, target: CopyTarget, cx: &mut Context<Self>) {
        let text = match target {
            CopyTarget::Path(i) => self
                .peek()
                .and_then(|scan| scan.entries.get(i))
                .map(|e| e.path.as_str()),
            CopyTarget::Block(i) => self
                .state
                .native
                .prompt
                .as_ref()
                .and_then(|p| p.blocks.get(i))
                .map(|p| p.text.as_ref()),
            CopyTarget::Authorization => self.state.servers.url(),
        };
        let Some(text) = text.map(str::to_owned) else {
            return;
        };
        self.clear_copy();
        let ticket = self.copy_id;
        #[cfg(not(target_family = "wasm"))]
        {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.copy_finished(ticket, target, true, cx)
        }
        #[cfg(target_family = "wasm")]
        cx.spawn(async move |weak, cx| {
            let ok = copy_context(&text).await.is_ok();
            let _ = weak.update(cx, |s, cx| s.copy_finished(ticket, target, ok, cx));
        })
        .detach();
    }
    fn copy_finished(&mut self, ticket: u64, target: CopyTarget, ok: bool, cx: &mut Context<Self>) {
        if ticket != self.copy_id {
            return;
        }
        if ok {
            self.copied = Some(target)
        } else {
            self.copy_error = match target {
                CopyTarget::Path(_) => {
                    "Could not copy the path. Select the path text to copy it manually."
                }
                CopyTarget::Block(_) => {
                    "Could not copy the instructions. Select the text to copy it manually."
                }
                CopyTarget::Authorization => "Could not copy the sign-in link.",
            }
            .into();
        }
        cx.notify();
    }
    pub(super) fn copy_icon(
        &self,
        id: &str,
        name: String,
        target: CopyTarget,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let copied = self.copied.as_ref() == Some(&target);
        let d = glyph_button(id.to_owned(), name, if copied { "check" } else { "copy" })
            .size(control_px(if touch_controls() { 34. } else { 26. }));
        self.bind(d, id, true, cx, move |s, _, cx| s.copy(target.clone(), cx))
    }
}
