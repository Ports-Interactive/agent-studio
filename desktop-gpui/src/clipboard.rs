//! Clipboard actions shared by the product views. Start inside the gesture
//! and report completion to the originating entity, without retaining the text.
use gpui_kit::{App, Context};

#[cfg(windows)]
fn sequence() -> u32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    // SAFETY: a no-argument query of the station counter. No content is read.
    unsafe { GetClipboardSequenceNumber() }
}

#[cfg(not(target_family = "wasm"))]
fn start(text: &str, cx: &mut App) -> std::future::Ready<bool> {
    use std::future::ready;
    // CF_UNICODETEXT cannot represent embedded NULs. Silently copying just
    // the first part of a command or file is worse than refusing the write.
    if text.contains('\0') {
        return ready(false);
    }
    #[cfg(windows)]
    let before = sequence();
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.to_owned()));
    #[cfg(windows)]
    let copied = sequence() != before;
    #[cfg(not(windows))]
    let copied = true;
    ready(copied)
}

#[cfg(target_family = "wasm")]
fn start(text: &str, _: &mut App) -> impl Future<Output = bool> + use<> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(catch, js_namespace = studioHost, js_name = copy_theme)]
        fn write_text(text: &str) -> Result<js_sys::Promise, JsValue>;
    }
    // Attach the rejection handler immediately too. WebKit can report
    // an unhandled rejection before polling the GPUI task.
    let operation = write_text(text).map(wasm_bindgen_futures::JsFuture::from);
    async move {
        match operation {
            Ok(promise) => promise.await.is_ok(),
            Err(_) => false,
        }
    }
}

pub(crate) fn write<T: 'static>(
    text: &str,
    cx: &mut Context<T>,
    finish: impl FnOnce(&mut T, bool, &mut Context<T>) + 'static,
) {
    let operation = start(text, cx);
    cx.spawn(async move |weak, app| {
        let copied = operation.await;
        let _ = weak.update(app, |s, cx| finish(s, copied, cx));
    })
    .detach();
}
