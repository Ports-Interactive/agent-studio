use super::*;
use wasm_bindgen::JsValue;

impl Studio {
    pub(super) fn clear_viewer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stop_scroll();
        self.leave_appearance(cx);
        let mut next = Workspace::new(w, cx);
        next.link.bridge = self.ws_mut().link.bridge.take();
        next.link.phase = self.ws().link.phase;
        *self.ws_mut() = next;
        (self.compose, self.search) = Self::editors(w, cx);
        self.chats = vec![Chat::new("", 0, Vec::new())];
        self.watch(0, cx);
        self.menu = None;
        self.history = false;
        self.drawer = false;
        self.collapsed = false;
        self.session = self.session.wrapping_add(1);
        self.overlay_focus.focus(w, cx);
        cx.notify();
    }
    pub(in crate::workspace) fn login(&self, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let card = col()
            .w(px(f32::from(ui_px(370.)).min((width - 36.).max(1.))))
            .flex_none()
            .gap(zoom_px(22.))
            .p(zoom_px(22.))
            .bg(rgb(p.sheet))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(16.))
            .shadow_lg()
            .child(
                center().gap(zoom_px(10.)).child(mark(26., p.accent)).child(
                    row()
                        .child(title("agent", 21., p.txt))
                        .child(label("studio", 21., p.muted)),
                ),
            )
            .child(self.relay_panel(cx))
            .when_some(ws.error.clone(), |d, e| d.child(label(e, 13., p.orange)))
            .when(browser::install_ready(), |d| {
                d.child(self.pill("install", "Install app", false, cx, |_, _, _| {
                    browser::install()
                }))
            });
        center().size_full().bg(rgb(p.bg)).child(
            col()
                .id("viewer-sign-in")
                .w_full()
                .max_h(px(height))
                .overflow_y_scroll()
                .items_center()
                .py(zoom_px(18.))
                .child(card),
        )
    }
    pub(in crate::workspace) fn pick_images(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        let owner = self.ws().key();
        let session = self.ws().environment.clone();
        cx.spawn(async move |weak, app| {
            let Ok(files) = browser::pick_images().await else {
                let _ = weak.update(app, |s, cx| s.warn("Could not open images.", cx));
                return;
            };
            for file in js_sys::Array::from(&files) {
                let name = js_sys::Reflect::get(&file, &JsValue::from_str("name"))
                    .ok()
                    .and_then(|s| s.as_string())
                    .unwrap_or_else(|| "image".into());
                let Ok(data) = js_sys::Reflect::get(&file, &JsValue::from_str("data")) else {
                    continue;
                };
                let bytes = js_sys::Uint8Array::new(&data).to_vec();
                let _ = weak.update(app, |s, cx| {
                    let ws = s.ws_mut();
                    if session != ws.environment || !ws.ready {
                        return;
                    }
                    let id = new_id();
                    match ws.link.send(Command::AttachImage {
                        id: id.clone(),
                        name,
                        bytes,
                    }) {
                        Ok(()) => {
                            ws.link.images.insert(id, owner.clone());
                            *ws.uploads.entry(owner.clone()).or_default() += 1;
                            cx.notify();
                        }
                        Err(e) => s.warn(e, cx),
                    }
                });
            }
        })
        .detach();
    }
}
