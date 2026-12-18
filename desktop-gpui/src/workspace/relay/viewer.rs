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
