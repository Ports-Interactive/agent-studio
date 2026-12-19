//! Only the explicit Download action creates a Blob. No export data enters
//! Cache Storage, IndexedDB, service worker messages or relay write paths.
use js_sys::{Array, Uint8Array};
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

const FAILED: &str = "Could not download workspace.";
pub(super) struct Download(Array);

impl Download {
    pub(super) fn new() -> Self {
        Self(Array::new())
    }
    pub(super) fn write(&mut self, chunk: &[u8]) -> Result<(), String> {
        // Snapshot this chat into a browser-owned immutable Blob and allow
        // Wasm to reuse its conversation buffer immediately.
        let slice = Array::of1(&Uint8Array::from(chunk));
        let part = Blob::new_with_u8_array_sequence(&slice).map_err(|_| FAILED)?;
        self.0.push(&part);
        Ok(())
    }

    pub(super) fn finish(self) -> Result<String, String> {
        let window = web_sys::window().ok_or(FAILED)?;
        let document = window.document().ok_or(FAILED)?;
        let options = BlobPropertyBag::new();
        options.set_type("application/json");
        let blob =
            Blob::new_with_blob_sequence_and_options(&self.0, &options).map_err(|_| FAILED)?;
        let anchor: HtmlAnchorElement = document
            .create_element("a")
            .map_err(|_| FAILED)?
            .dyn_into()
            .map_err(|_| FAILED)?;
        anchor.set_download("agent-studio-workspace.json");
        let url = Url::create_object_url_with_blob(&blob).map_err(|_| FAILED)?;
        anchor.set_href(&url);
        let clicked = document
            .body()
            .and_then(|body| body.append_child(&anchor).ok())
            .is_some();
        if clicked {
            anchor.click();
            anchor.remove();
        }
        let name = url.clone();
        let cleanup = Closure::once_into_js(move || {
            let _ = Url::revoke_object_url(&name);
        });
        if window
            .set_timeout_with_callback_and_timeout_and_arguments_0(cleanup.unchecked_ref(), 1000)
            .is_err()
        {
            let _ = Url::revoke_object_url(&url);
        }
        if !clicked {
            return Err(FAILED.into());
        }
        Ok("Workspace exported.".into())
    }
}
