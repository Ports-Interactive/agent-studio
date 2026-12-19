use super::*;
use js_sys::{Array, Function, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=studioHost)]
    fn observe_files(callback: &Function);
    #[wasm_bindgen(js_namespace=studioHost)]
    fn accept_files(session: usize, active: bool, paste: bool);
    #[wasm_bindgen(js_namespace=studioHost, catch)]
    async fn read_image(file: JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace=studioHost, catch)]
    fn choose_images() -> Result<js_sys::Promise, JsValue>;
}

impl Studio {
    pub(in crate::workspace) fn browser_files(&self, w: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded();
        let callback = Closure::wrap(Box::new(move |session: usize, kind: String, files: Array| {
            let _ = tx.try_send((session, kind, files));
        }) as Box<dyn FnMut(usize, String, Array)>);
        observe_files(callback.as_ref().unchecked_ref());
        cx.spawn_in(w, async move |weak, app| {
            let _handler = callback;
            while let Ok((session, kind, files)) = rx.recv().await {
                if weak
                    .update_in(app, |s, w, cx| {
                        if s.session != session || !s.accept_media() {
                            return;
                        }
                        s.ws_mut().media.dragging = kind == "over";
                        if files.length() > 0 {
                            let owner = s.ws().key();
                            s.accept_web(owner, files, cx);
                            s.ws_mut().resting = false;
                            s.compose.update(cx, |e, cx| e.focus(w, cx));
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }
    pub(super) fn file_focus(&mut self, w: &Window, cx: &Context<Self>) {
        let active = self.accept_media() && !self.install_open();
        if !active {
            self.ws_mut().media.dragging = false;
        }
        accept_files(
            self.session,
            active,
            active && self.compose.focus_handle(cx).is_focused(w),
        );
    }
    pub(in crate::workspace) fn pick_images(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // Observe a rejected picker on this turn, before the executor runs.
        let request = choose_images().map(wasm_bindgen_futures::JsFuture::from);
        let owner = self.ws().key();
        let session = self.session;
        cx.spawn(async move |weak, app| {
            let result = match request {
                Ok(p) => p.await,
                Err(e) => Err(e),
            };
            let _ = weak.update(app, |s, cx| {
                if s.session != session || !s.accept_media() {
                    return;
                }
                match result {
                    Ok(list) => s.accept_web(owner, Array::from(&list), cx),
                    Err(_) => s.warn("Could not choose images.", cx),
                }
            });
        })
        .detach();
    }
    fn accept_web(&mut self, owner: String, files: Array, cx: &mut Context<Self>) {
        if files.length() == 0 {
            return;
        }
        *self.ws_mut().uploads.entry(owner.clone()).or_default() += files.length() as usize;
        let binding = self.ws().environment.clone();
        cx.spawn(async move |weak, app| {
            for file in files {
                let name = Reflect::get(&file, &"name".into())
                    .ok()
                    .and_then(|s| s.as_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Pasted image".into());
                let result = read_image(file)
                    .await
                    .map_err(|_| BAD_IMAGE.to_owned())
                    .and_then(|buffer| Self::prepare_file(name, Uint8Array::new(&buffer).to_vec()));
                let Ok(true) = weak.update(app, |s, cx| {
                    if !s.ws().ready || s.ws().environment != binding {
                        return false;
                    }
                    s.staged(owner.clone(), result, cx);
                    true
                }) else {
                    return;
                };
            }
        })
        .detach();
        cx.notify();
    }
    pub(in crate::workspace) fn file_target(&self, frame: Div, _: &Context<Self>) -> Div {
        let p = palette();
        frame.when(self.ws().media.dragging, |d| {
            d.border_2().border_color(rgb(p.accent)).child(
                center()
                    .w_full()
                    .py(zoom_px(6.))
                    .bg(rgb(p.layer))
                    .gap(zoom_px(8.))
                    .child(icon("images", 18., p.accent))
                    .child(label("Drop images here", 13., p.accent_text)),
            )
        })
    }
}
