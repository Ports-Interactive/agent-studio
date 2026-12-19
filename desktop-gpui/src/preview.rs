use super::*;
#[cfg(not(target_family = "wasm"))]
use std::rc::Rc;
#[cfg(not(target_family = "wasm"))]
use wry::raw_window_handle::{HasWindowHandle, WindowHandle as NativeHandle};
#[cfg(not(target_family = "wasm"))]
use wry::{
    Rect, WebContext, WebView, WebViewBuilder,
    dpi::{LogicalPosition, LogicalSize},
};

#[cfg(not(target_family = "wasm"))]
#[derive(Default)]
pub(super) struct Pane {
    web: Option<WebView>,
    error: Option<String>,
    rect: Option<(i32, i32, i32, i32)>,
    visible: bool,
    loading: Option<Rc<()>>,
}
#[cfg(not(target_family = "wasm"))]
impl Pane {
    #[cfg(windows)]
    pub(super) fn visible_rect(&self) -> Option<(i32, i32, i32, i32)> {
        self.rect.filter(|_| self.visible)
    }

    pub fn place(
        &mut self,
        panel: f32,
        width: f32,
        height: f32,
        source: bool,
        data: &Catalog,
        cx: &mut Context<Studio>,
    ) {
        if panel == 0. {
            if self.web.is_some() || self.error.is_some() || self.loading.is_some() {
                let closed = std::mem::take(self);
                cx.spawn(async move |_, _| drop(closed)).detach();
            }
            return;
        }
        if source {
            if self.visible {
                if let Some(web) = &self.web {
                    let _ = web.set_visible(false);
                }
                self.visible = false;
            }
            return;
        }
        let geometry = (
            (width - panel - 10.).round() as i32,
            100,
            (panel - 4.).round() as i32,
            (height - 121.).round() as i32,
        );
        let (x, y, width, height) = geometry;
        if width <= 0 || height <= 0 {
            return;
        }
        let bounds = Rect {
            position: LogicalPosition::new(x, y).into(),
            size: LogicalSize::new(width as u32, height as u32).into(),
        };
        if let Some(web) = &self.web {
            if self.rect != Some(geometry) {
                let _ = web.set_bounds(bounds);
                self.rect = Some(geometry);
            }
            if !self.visible {
                let _ = web.set_visible(true);
                self.visible = true;
            }
        } else if self.error.is_none() && self.loading.is_none() {
            let token = Rc::new(());
            self.loading = Some(token.clone());
            let html = data.html();
            // WebView2 pumps messages during creation. Run on the GUI thread with
            // no borrow of GPUI's App or Window, including during cursor blinking.
            cx.spawn(async move |weak, app| {
                let Ok(Some(raw)) = weak.update_in(app, |s, w, _| {
                    if !s
                        .pane
                        .loading
                        .as_ref()
                        .is_some_and(|t| Rc::ptr_eq(t, &token))
                    {
                        return None;
                    }
                    HasWindowHandle::window_handle(&*w).ok().map(|h| h.as_raw())
                }) else {
                    return;
                };
                let mut profile =
                    WebContext::new(Some(std::env::temp_dir().join("studio-gpui-chart")));
                // SAFETY: the live window was resolved on this thread immediately
                // above. Wry consumes its HWND synchronously to create a child,
                // before entering its message pump. No handle is cached or sent.
                let parent = unsafe { NativeHandle::borrow_raw(raw) };
                let page = WebViewBuilder::new_with_web_context(&mut profile)
                    .with_html(html)
                    .with_bounds(bounds)
                    .with_incognito(true)
                    .with_devtools(false)
                    .with_visible(false)
                    .with_navigation_handler(|uri| {
                        uri == "about:blank" || uri.starts_with("data:text/html")
                    })
                    .build_as_child(&parent);
                let _ = weak.update(app, |s, cx| {
                    if !s
                        .pane
                        .loading
                        .as_ref()
                        .is_some_and(|t| Rc::ptr_eq(t, &token))
                    {
                        return;
                    }
                    s.pane.loading = None;
                    match page {
                        Ok(view) => {
                            s.pane.web = Some(view);
                            s.pane.rect = Some(geometry);
                        }
                        Err(err) => s.pane.error = Some(err.to_string()),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
    pub fn reload(&mut self, data: &Catalog) {
        self.error = None;
        if let Some(view) = &self.web
            && let Err(err) = view.load_html(&data.html())
        {
            self.error = Some(err.to_string());
        }
    }
}
#[cfg(target_family = "wasm")]
#[derive(Default)]
pub(super) struct Pane {
    web: Option<()>,
    error: Option<String>,
    rect: Option<(i32, i32, i32, i32)>,
}

#[cfg(target_family = "wasm")]
impl Pane {
    pub(super) fn place(
        &mut self,
        panel: f32,
        width: f32,
        height: f32,
        hidden: bool,
        origin: Point<Pixels>,
        data: &Catalog,
    ) {
        if panel <= 0. || hidden {
            if self.rect.take().is_some() {
                browser::chart(0, 0, 0, 0);
            }
            return;
        }
        if self.web.is_none() {
            self.reload(data);
        }
        let bounds = (
            (f32::from(origin.x) + width - panel - 10.).round() as i32,
            (f32::from(origin.y) + 100.).round() as i32,
            (panel - 4.).round() as i32,
            (height - 121.).round() as i32,
        );
        if self.rect != Some(bounds) {
            self.rect = Some(bounds);
            browser::chart(bounds.0, bounds.1, bounds.2, bounds.3);
        }
    }
    pub(super) fn reload(&mut self, data: &Catalog) {
        browser::set_chart(&data.html());
        self.web = Some(());
    }
}

impl Studio {
    pub fn panel(&self, width: f32, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let source = self.chat().source;
        let header = row()
            .flex_none()
            .px(zoom_px(9.))
            .h(control_px(49.))
            .border_b_1()
            .border_color(rgb(palette().line))
            .gap(zoom_px(3.))
            .child(
                self.hit("view", Act::Tab(false), cx)
                    .px(zoom_px(9.))
                    .h(control_px(28.))
                    .gap(zoom_px(6.))
                    .when(!source, |b| b.bg(rgb(palette().fill)))
                    .child(icon(
                        "eye",
                        14.,
                        if !source {
                            palette().txt
                        } else {
                            palette().muted
                        },
                    ))
                    .child(label(
                        "Preview",
                        12.,
                        if !source {
                            palette().txt
                        } else {
                            palette().muted
                        },
                    )),
            )
            .child(
                self.hit("source", Act::Tab(true), cx)
                    .h(control_px(28.))
                    .px(zoom_px(9.))
                    .gap(zoom_px(6.))
                    .when(source, |b| b.bg(rgb(palette().fill)))
                    .child(icon(
                        "code-xml",
                        14.,
                        if source {
                            palette().txt
                        } else {
                            palette().muted
                        },
                    ))
                    .child(label(
                        "Source",
                        12.,
                        if source {
                            palette().txt
                        } else {
                            palette().muted
                        },
                    )),
            )
            .child(fill_space())
            .child(self.tool(
                "restart",
                "rotate-ccw",
                "Restart preview",
                Act::Reload,
                w,
                cx,
            ))
            .child(self.tool(
                "widen",
                if self.wide {
                    "panel-right"
                } else {
                    "maximize-2"
                },
                "Resize preview",
                Act::Wide,
                w,
                cx,
            ))
            .child(self.tool("dismiss", "x", "Close preview", Act::ClosePage, w, cx));
        let mut body = col()
            .flex_none()
            .w(px(width))
            .h_full()
            .bg(rgb(palette().bg))
            .border_1()
            .border_color(rgb(palette().line))
            .rounded(radius(12.))
            .overflow_hidden()
            .child(header);
        if source {
            let text = self.data.html();
            body = body.child(
                div()
                    .id("page-code")
                    .track_scroll(&self.panes[2].handle)
                    .size_full()
                    .overflow_scroll()
                    .p(zoom_px(15.))
                    .text_size(ui_px(12.))
                    .line_height(ui_px(19.))
                    .text_color(rgb(palette().prose))
                    .font_family(code_font())
                    .font_features(code_features())
                    .child(base::SelectableText::new("html", text)),
            );
        } else if let Some(err) = &self.pane.error {
            body = body.child(
                label(format!("Preview unavailable\n{err}"), 13., palette().orange).p(zoom_px(18.)),
            );
        } else if self.pane.web.is_none() {
            body = body.child(center().flex_1().child(spinning(self.motion, self.accent)));
        }
        body
    }
}
