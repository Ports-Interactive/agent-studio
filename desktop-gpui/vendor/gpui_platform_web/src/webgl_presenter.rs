//! Windows WebKit can stop presenting a WebGL canvas on its first backing
//! size change. Keep wgpu's context and atlas intact, render into the original
//! detached canvas and transfer its frames to the window's bitmap renderer.
//! The visible canvas owns input. No 2D image readback or second DOM surface.
use crate::window::WebWindowInner;
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlCanvasElement, ImageBitmap, ImageBitmapRenderingContext};

pub(crate) struct WebGlPresenter {
    pub(crate) surface: HtmlCanvasElement,
    display: HtmlCanvasElement,
    target: ImageBitmapRenderingContext,
    pending: Cell<bool>,
    dirty: Cell<bool>,
    repaint: Cell<bool>,
    failed: Cell<bool>,
}

impl WebGlPresenter {
    pub(crate) fn attach(window: &web_sys::Window, canvas: &mut HtmlCanvasElement) -> Option<Self> {
        if !js_sys::Reflect::get(window, &JsValue::from_str("createImageBitmap"))
            .is_ok_and(|f| f.is_function())
        {
            return None;
        }
        // Clone only the canvas attributes before installing any listeners.
        let display = canvas
            .clone_node()
            .ok()?
            .dyn_into::<HtmlCanvasElement>()
            .ok()?;
        let target = display
            .get_context("bitmaprenderer")
            .ok()??
            .dyn_into::<ImageBitmapRenderingContext>()
            .ok()?;
        canvas.parent_node()?.replace_child(&display, canvas).ok()?;
        let surface = std::mem::replace(canvas, display.clone());
        Some(Self {
            surface,
            display,
            target,
            pending: Cell::new(false),
            dirty: Cell::new(false),
            repaint: Cell::new(false),
            failed: Cell::new(false),
        })
    }

    pub(crate) fn take_repaint(&self) -> bool {
        self.repaint.take()
    }

    pub(crate) fn present(&self, window: &Rc<WebWindowInner>) {
        // Keep at most one browser transfer alive. If a draw overtakes it
        // present the newest retained scene on the next frame.
        if self.pending.replace(true) {
            self.dirty.set(true);
            return;
        }
        // Capture before yielding. A WebGL drawing buffer need not survive
        // a return to the event loop.
        let capture = window
            .browser_window
            .create_image_bitmap_with_html_canvas_element(&self.surface);
        let weak = Rc::downgrade(window);
        wasm_bindgen_futures::spawn_local(async move {
            let image = match capture {
                Ok(promise) => JsFuture::from(promise)
                    .await
                    .and_then(JsCast::dyn_into::<ImageBitmap>),
                Err(error) => Err(error),
            };
            let Some(window) = weak.upgrade() else {
                if let Ok(image) = image {
                    image.close();
                }
                return;
            };
            let Some(output) = &window.presenter else {
                return;
            };
            output.pending.set(false);
            let retry = match image {
                Ok(image) => {
                    output.failed.set(false);
                    if image.width() != output.surface.width()
                        || image.height() != output.surface.height()
                    {
                        image.close();
                        true
                    } else {
                        // Do not blank the visible surface while waiting for
                        // a frame at the new dimensions.
                        if output.display.width() != image.width() {
                            output.display.set_width(image.width());
                        }
                        if output.display.height() != image.height() {
                            output.display.set_height(image.height());
                        }
                        output.target.transfer_from_image_bitmap(&image);
                        false
                    }
                }
                Err(_) => {
                    // Give transient failures one retry. Never leave an idle
                    // page spinning if the browser rejects subsequent frames.
                    let retry = !output.failed.replace(true);
                    if retry {
                        log::warn!("WebGL frame transfer failed");
                    }
                    retry
                }
            };
            if output.dirty.take() || retry {
                output.repaint.set(true);
                window.wake_frame_loop();
            }
        });
    }
}

impl Drop for WebGlPresenter {
    fn drop(&mut self) {
        // Also clean up if constructing the platform window failed.
        self.display.remove();
    }
}
