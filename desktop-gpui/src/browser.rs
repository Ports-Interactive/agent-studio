//! The web host supplies an HTML surface only for the bundled chart and file
//! picker. GPUI renders and handles the same chat, text editor and list as desktop.
use super::*;
use std::cell::OnceCell;
use wasm_bindgen::prelude::*;

thread_local! {
    static APP: OnceCell<ApplicationHandle> = const { OnceCell::new() };
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = studioHost)]
    pub fn chart(x: i32, y: i32, width: i32, height: i32);
    #[wasm_bindgen(js_namespace = studioHost)]
    pub fn set_chart(html: &str);
    #[wasm_bindgen(js_namespace = studioHost, catch)]
    pub async fn open_transcript() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = studioHost)]
    pub(crate) fn ready();
    #[wasm_bindgen(js_namespace = studioHost)]
    pub(crate) fn demo() -> bool;
    #[wasm_bindgen(js_namespace = studioHost)]
    pub(crate) fn inspecting() -> bool;
    #[wasm_bindgen(js_namespace = studioHost)]
    pub(crate) fn frame(json: &str);
    #[wasm_bindgen(js_namespace = studioHost)]
    pub(crate) fn standalone() -> bool;
    #[wasm_bindgen(js_namespace = studioHost)]
    pub(crate) fn mobile() -> bool;
    #[wasm_bindgen(js_namespace = studioHost)]
    pub(crate) fn online() -> bool;
    #[wasm_bindgen(js_namespace = studioHost, catch)]
    pub(crate) fn has_installer() -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(js_namespace = studioHost, catch)]
    pub(crate) fn install() -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(js_namespace = studioHost)]
    pub(crate) fn windows_download();
}

pub(super) fn start() {
    platform::web_init();
    let app = platform::single_threaded_web().run_embedded(|cx| {
        gpui_kit::init(cx);
        init_fonts(cx);
        chat::install_highlighter(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Studio::new(w, cx))
        })
        .detach_and_log_err(cx);
    });
    APP.with(|cell| assert!(cell.set(app).is_ok()));
}

impl Studio {
    // Measure the list after layout. Expose only counters, never chat or draft text.
    pub(super) fn web_frame(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let chat = self.chat();
        let bar = chat.bar.clone();
        let report = inspecting().then(|| {
            serde_json::json!({
                "chat": self.selected,
                "drawer": self.drawer,
                "workflow": self.workflow,
                "popup": self.menu.as_ref().map(|m| format!("{:?}",m.which)),
                "draft":self.compose.read(cx).value().len(),
                "running":chat.run.is_some(),
                "effort":chat.effort,
                "model":chat.model,
                "chart":chat.page.is_some()
            })
        });
        canvas(
            |_, _, _| (),
            move |_, _, _, _| {
                ready();
                if let Some(mut report) = report {
                    let (y, max, count, tail) = bar.snapshot();
                    report["offset"] = y.into();
                    report["max"] = max.into();
                    report["items"] = count.into();
                    report["tail"] = tail.into();
                    frame(&report.to_string());
                }
            },
        )
        .absolute()
        .inset_0()
    }
}
