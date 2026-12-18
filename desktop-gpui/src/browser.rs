//! The web host supplies an HTML surface only for the bundled chart and file
//! picker. GPUI renders and handles the same chat, text editor and list as desktop.
use super::*;
use base::ScrollbarHandle;
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
};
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
    #[wasm_bindgen(js_namespace = studioHost, catch)]
    pub async fn pick_images() -> Result<JsValue, JsValue>;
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
                    let list = &bar.list;
                    let y = -f32::from(bar.offset().y);
                    let max = bar.range();
                    report["offset"] = y.into();
                    report["max"] = max.into();
                    report["items"] = list.item_count().into();
                    report["tail"] = list.is_following_tail().into();
                    frame(&report.to_string());
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

// Keep GPUI's actual pixel offsets for touch input and selection. The thumb
// lives in a fixed estimated range so learning a row's height while scrolling
// does not change the thumb size. A resize or content edit can change it.
#[derive(Clone, Copy)]
struct Estimate {
    width: Pixels,
    font: f32,
    count: usize,
    height: Pixels,
    running: bool,
}

#[derive(Clone)]
pub(super) struct WebScroll {
    list: ListState,
    estimate: Rc<Cell<Option<Estimate>>>,
}

impl WebScroll {
    pub fn new(list: ListState) -> Self {
        Self {
            list,
            estimate: Rc::default(),
        }
    }

    pub fn invalidate(&self) {
        self.estimate.set(None);
    }

    fn sample(&self, font: f32, running: bool) {
        let bounds = self.viewport_bounds();
        let width = bounds.size.width;
        let count = self.list.item_count();
        if let Some(old) = self.estimate.get()
            && old.width == width
            && old.font == font
            && old.count == count
            && !running
            && !old.running
        {
            return;
        }
        // A change of width clears GPUI's hints during list prepaint. Read
        // the freshly laid-out rows *after* that pass, before the scrollbar.
        let first = self.list.logical_scroll_top().item_ix;
        let mut sum = px(0.);
        let mut rows = 0;
        for ix in first..count {
            let Some(row) = self.list.bounds_for_item(ix) else {
                break;
            };
            sum += row.size.height;
            rows += 1;
        }
        if rows == 0 {
            return;
        }
        if rows < count && self.list.is_scrolled_to_end().is_none() {
            self.list
                .clone()
                .with_uniform_item_height(sum / rows as f32);
        }
        let height = self.list.max_offset_for_scrollbar().y + bounds.size.height;
        // A short list can become scrollable when the keyboard appears.
        if height <= bounds.size.height {
            self.invalidate();
        } else {
            self.estimate.set(Some(Estimate {
                width,
                font,
                count,
                height,
                running,
            }));
        }
    }

    pub fn element(&self, font: f32, running: bool) -> impl IntoElement + use<> {
        let bar = self.clone();
        div()
            .absolute()
            .inset_0()
            .child(
                canvas(move |_, _, _| bar.sample(font, running), |_, _, _, _| ())
                    .absolute()
                    .inset_0(),
            )
            .child(base::Scrollbar::vertical(self))
    }

    fn range(&self) -> f32 {
        let actual = f32::from(self.list.max_offset_for_scrollbar().y);
        let Some(estimate) = self.estimate.get() else {
            return actual;
        };
        let range = f32::from(estimate.height - self.viewport_bounds().size.height);
        if actual <= 0. || range <= 0. {
            actual
        } else {
            range
        }
    }
}

impl ScrollbarHandle for WebScroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }
    fn offset(&self) -> Point<Pixels> {
        let (pos, max) = scroll::limits(&self.list);
        let fraction = if self.list.is_following_tail() {
            1.
        } else if max > 0. {
            pos / max
        } else {
            0.
        };
        point(px(0.), px(-fraction * self.range()))
    }
    fn set_offset(&self, offset: Point<Pixels>) {
        let range = self.range();
        if range > 0. {
            let fraction = (f32::from(-offset.y) / range).clamp(0., 1.);
            self.list.set_offset_from_scrollbar(point(
                px(0.),
                -self.list.max_offset_for_scrollbar().y * fraction,
            ));
        }
    }
    fn content_size(&self) -> Size<Pixels> {
        let view = self.viewport_bounds().size;
        size(view.width, view.height + px(self.range()))
    }
    fn start_drag(&self) {
        self.list.scrollbar_drag_started();
    }
    fn end_drag(&self) {
        self.list.scrollbar_drag_ended();
    }
}
