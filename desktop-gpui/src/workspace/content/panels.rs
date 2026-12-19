use super::*;

const WIDTH: &str = "artifact-panel-width";
const AGENT_WIDTH: &str = "subagent-panel-width";
const MINIMUM: f32 = 360.;
const RESERVE: f32 = 420.;
const GUTTER: f32 = 12.;

#[derive(Clone, Copy)]
struct Dock {
    maximum: f32,
    default: f32,
}

impl Dock {
    /// Apply the same unzoomed geometry as docks() and PanelResize. The
    /// sidebar grip sits inside the leading 12px gutter, so both margins
    /// have the same width even when the sidebar is pinned.
    fn for_window(viewport: f32, sidebar: f32, zoom: f32) -> Option<Self> {
        let room = (viewport - sidebar) / zoom - 2. * GUTTER;
        if viewport / zoom < 1100. || room < 780. {
            return None;
        }
        let share = room - GUTTER;
        Some(Self {
            maximum: (share - RESERVE).floor().max(MINIMUM),
            default: (share * 0.42).round().min(620.),
        })
    }

    fn width(&self, preferred: Option<f32>) -> f32 {
        preferred
            .unwrap_or(self.default)
            .clamp(MINIMUM, self.maximum)
    }
}

impl Viewers {
    fn preferred_width(&self, agent: bool) -> Option<f32> {
        if agent { self.agent_width } else { self.width }
    }
    fn choose_width(&mut self, agent: bool, value: Option<f32>) {
        if agent {
            self.agent_touched = true;
            self.agent_width = value;
        } else {
            self.touched = true;
            self.width = value;
        }
    }
    fn restore_width(&mut self, agent: bool, width: f32) {
        // A pointer or keyboard choice always wins over a late disk read.
        if agent {
            if !self.agent_touched {
                self.agent_width = Some(width);
            }
        } else if !self.touched {
            self.width = Some(width);
        }
    }
}

impl Studio {
    pub(super) fn load_document_width(&self, cx: &mut Context<Self>) {
        for (agent, key) in [(false, WIDTH), (true, AGENT_WIDTH)] {
            let read = device_prefs::Store::device().read(key);
            cx.spawn(async move |weak, app| {
                if let Ok(Some(value)) = read.await
                    && let Some(width) = value.as_f64().filter(|n| n.is_finite() && *n > 0.)
                {
                    let _ = weak.update(app, |s, cx| {
                        s.ws_mut().content.restore_width(agent, width as f32);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }
    fn persist_document_width(&self, agent: bool, cx: &mut Context<Self>) {
        let key = if agent { AGENT_WIDTH } else { WIDTH };
        let prefs = device_prefs::Store::device();
        let width = self.ws().content.preferred_width(agent);
        cx.spawn(async move |weak, app| {
            let r = if let Some(width) = width {
                prefs.write(key, json!(width.round())).await
            } else {
                prefs.remove(key).await
            };
            if let Err(e) = r {
                let _ = weak.update(app, |s, cx| s.warn(e, cx));
            }
        })
        .detach();
    }
    fn dock(&self, width: f32) -> Option<Dock> {
        let side = if self.collapsed {
            0.
        } else {
            self.preferred_sidebar(width)
        };
        Dock::for_window(width, side, zoom())
    }
    pub(in crate::workspace) fn room_for_document(&self, width: f32) -> f32 {
        self.dock(width).map_or(0., |v| v.maximum * zoom())
    }
    pub(in crate::workspace) fn layout_documents(&mut self, width: f32, agents: bool) -> f32 {
        let dock = (!self.ws().workflow_mode())
            .then(|| self.dock(width))
            .flatten();
        let ws = self.ws_mut();
        let separate =
            ws.page == Page::Chats && !ws.screen_open() && ws.comparison_grid().is_none();
        let views = &mut ws.content;
        views.cover = false;
        views.max_width = dock.map_or(0., |d| d.maximum);
        if !separate {
            return 0.;
        }
        if !agents {
            let Some(pane) = views.panes.get_mut(&ws.active) else {
                return 0.;
            };
            if dock.is_none() {
                views.cover = !pane.automatic || pane.cover_now;
                return 0.;
            }
            pane.cover_now = false;
        }
        dock.map_or(0., |d| d.width(views.preferred_width(agents)) * zoom())
    }
    pub(in crate::workspace) fn resize_document(&mut self, x: f32, cx: &mut Context<Self>) {
        let views = &mut self.ws_mut().content;
        let width = ((views.resize_start + views.resize_origin - x) / zoom()).round();
        views.choose_width(
            views.resizing_agent,
            Some(width.clamp(MINIMUM, views.max_width.max(MINIMUM))),
        );
        cx.notify();
    }
    pub(in crate::workspace) fn end_document_resize(
        &mut self,
        cancel: bool,
        cx: &mut Context<Self>,
    ) {
        if self.drag != 2 {
            return;
        }
        self.drag = 0;
        let views = &mut self.ws_mut().content;
        let agent = views.resizing_agent;
        if cancel {
            views.choose_width(agent, views.before);
        } else {
            self.persist_document_width(agent, cx);
        }
        cx.notify();
    }
    pub(in crate::workspace) fn document_divider(
        &self,
        width: f32,
        agent: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let views = &self.ws().content;
        let focused =
            w.last_input_was_keyboard() && views.resizing.as_ref().is_some_and(|f| f.is_focused(w));
        let current = width / zoom();
        center()
            .id("resize-document")
            .w(zoom_px(GUTTER))
            .h_full()
            .flex_none()
            .cursor_col_resize()
            .role(gpui_kit::Role::Splitter)
            .aria_label(if agent {
                "Resize sub-agent panel"
            } else {
                "Resize artifact panel"
            })
            .aria_orientation(gpui_kit::Orientation::Vertical)
            .aria_value(format!("{} pixels", current.round()))
            .aria_numeric_value(current.into())
            .aria_min_numeric_value(MINIMUM.into())
            .aria_max_numeric_value(views.max_width.into())
            .aria_numeric_value_step(10.)
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("resize-document".into()))
            })
            .when_some(views.resizing.as_ref(), |d, focus| {
                d.track_focus(focus).tab_stop(true).tab_index(0)
            })
            .when(focused, |d| {
                d.child(
                    div()
                        .w(zoom_px(2.))
                        .h_full()
                        .flex_none()
                        .relative()
                        .bg(rgb(palette().accent_text))
                        .when_some(self.ws().inspect.as_ref(), |d, p| {
                            d.child(p.bounds("resize-document-focus".into()))
                        }),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if let Some(f) = &s.ws().content.resizing {
                        f.focus(w, cx);
                    }
                    let views = &mut s.ws_mut().content;
                    views.resizing_agent = agent;
                    views.before = views.preferred_width(agent);
                    if e.click_count >= 2 {
                        views.choose_width(agent, None);
                        s.drag = 0;
                        s.persist_document_width(agent, cx);
                    } else {
                        views.choose_width(agent, views.before);
                        views.resize_origin = e.position.x.into();
                        views.resize_start = width;
                        s.drag = 2;
                    }
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if s.drag == 2 {
                    return;
                }
                let step = if e.keystroke.modifiers.shift {
                    50.
                } else {
                    10.
                };
                let views = &mut s.ws_mut().content;
                let max = views.max_width.max(MINIMUM);
                let next = match e.keystroke.key.as_str() {
                    "left" => Some(current + step),
                    "right" => Some(current - step),
                    "home" => Some(MINIMUM),
                    "end" => Some(max),
                    "enter" => None,
                    _ => return,
                };
                views.choose_width(agent, next.map(|v| v.round().clamp(MINIMUM, max)));
                s.persist_document_width(agent, cx);
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }))
    }
    pub(in crate::workspace) fn document_over_chat(&self, cx: &Context<Self>) -> Option<Div> {
        let ws = self.ws();
        let views = &ws.content;
        if ws.page != Page::Chats || ws.screen_open() {
            return None;
        }
        let modal = views.modal.is_some();
        if !modal && !views.cover {
            return None;
        }
        let panel = self.document_panel(modal, cx);
        let p = palette();
        let files = views
            .modal
            .as_ref()
            .is_some_and(|p| matches!(p.doc.data, Content::Files { .. }));
        let label = views
            .modal
            .as_ref()
            .or_else(|| views.panes.get(&ws.active))
            .map(|p| p.doc.title.clone())
            .unwrap_or_default();
        let inset = if files || cfg!(target_family = "wasm") || views.cover {
            px(0.)
        } else {
            zoom_px(16.)
        };
        let layer = col()
            .absolute()
            .inset_0()
            .size_full()
            .p(inset)
            .when(!files, |layer| layer.bg(rgba(token_rgba("backdrop"))))
            .occlude()
            .child(
                col()
                    .size_full()
                    .overflow_hidden()
                    .rounded(inset)
                    .when(!files, |content| content.bg(rgb(p.bg)))
                    .id("document-overlay")
                    .role(Role::Dialog)
                    .aria_label(label)
                    .child(panel),
            );
        Some(layer)
    }
    pub(in crate::workspace) fn document_panel(&self, modal: bool, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let views = &ws.content;
        let pane = if modal {
            views.modal.as_ref()
        } else {
            views.panes.get(&ws.active)
        };
        let Some(pane) = pane else { return div() };
        let doc = &pane.doc;
        let p = palette();
        let key = doc.key.clone();
        // Sent files supply their own navigation, file name and close action.
        // Keep the native close button available during startup and recovery.
        if matches!(doc.data, Content::Files { .. })
            && views
                .grid
                .borrow()
                .slots
                .get(&key)
                .is_some_and(|slot| slot.loaded && slot.error.is_none())
        {
            return col()
                .size_full()
                .child(self.viewport(doc.clone(), true, cx));
        }
        let mut name = doc.title.clone();
        if let Content::Files { group, .. } = &doc.data
            && !group.compare
            && let Some(index) = views.grid.borrow().slots.get(&key).and_then(|s| s.selected)
            && let Some(file) = group.files.get(index)
        {
            name = file.name.clone();
        }
        let mut bar = row()
            .w_full()
            .h(control_px(48.))
            .flex_none()
            .gap(zoom_px(3.))
            .pl(zoom_px(14.))
            .pr(zoom_px(7.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(title(name, 13., p.txt).flex_1().min_w_0().truncate());
        if matches!(doc.data, Content::Screen { .. }) {
            bar = self.screen_bar(bar, doc, cx);
        }
        if let Some(page) = &doc.page {
            let show = pane.source;
            let source = page.source.clone();
            let export = page.clone();
            bar = bar
                .child(self.symbol(
                    "document-source",
                    if show { "Preview" } else { "Source" },
                    if show { "eye" } else { "code" },
                    cx,
                    move |s, _, _| {
                        let ws = s.ws_mut();
                        let target = if modal {
                            ws.content.modal.as_mut()
                        } else {
                            ws.content.panes.get_mut(&ws.active)
                        };
                        if let Some(pane) = target {
                            pane.source = !show;
                        }
                    },
                ))
                .child(self.symbol(
                    "document-copy",
                    "Copy source",
                    "copy",
                    cx,
                    move |s, _, cx| {
                        let session = s.ws().instance.clone();
                        crate::clipboard::write(&source, cx, move |s, copied, cx| {
                            if s.ws().instance == session {
                                s.flash(
                                    if copied {
                                        "Copied"
                                    } else {
                                        "Could not copy source."
                                    },
                                    cx,
                                );
                            }
                        });
                    },
                ))
                .child(self.symbol(
                    "document-download",
                    "Download",
                    "download",
                    cx,
                    move |s, w, cx| s.save_page(export.clone(), w, cx),
                ));
        }
        if let Content::Published { url, .. } = &doc.data
            && studio_surfaces::published(url)
        {
            let url = url.clone();
            bar = bar.child(self.symbol(
                "document-browser",
                "Open in browser",
                "arrow-up-right",
                cx,
                move |_, _, cx| cx.open_url(&url),
            ));
        }
        if !pane.source {
            let reload = key.clone();
            bar = bar.child(self.symbol(
                "document-reload",
                "Restart preview",
                "refresh-cw",
                cx,
                move |s, _, _| s.restart_document(&reload),
            ));
        }
        if matches!(
            doc.data,
            Content::Artifact { .. } | Content::Published { .. }
        ) {
            let switch = key.clone();
            bar = bar.child(self.symbol(
                "document-mode",
                if modal { "Dock" } else { "Expand" },
                if modal { "panel-right" } else { "maximize-2" },
                cx,
                move |s, w, cx| s.set_presentation(&switch, !modal, w, cx),
            ));
        }
        let mut panel = col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(bar.child(
                self.symbol("document-close", "Close", "x", cx, move |s, w, cx| {
                    s.close_document(&key, true, w, cx)
                }),
            ));
        if pane.source
            && let Some(page) = &doc.page
        {
            // A fence in the source must never terminate the outer block.
            let length = page
                .source
                .split(|c| c != '\x60')
                .map(str::len)
                .max()
                .unwrap_or(0)
                .max(2)
                + 1;
            let fence = "\x60".repeat(length);
            let source = format!("{fence}{}\n{}\n{fence}", page.language, page.source);
            return panel.child(
                col()
                    .id("page-source")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p(zoom_px(14.))
                    .overflow_y_scroll()
                    .track_scroll(&pane.scroll)
                    .child(
                        messages::markdown(
                            format!("source-{}", doc.key.id),
                            source,
                            false,
                            self.chat_size,
                            false,
                        )
                        .flex_none(),
                    ),
            );
        }
        if modal || views.modal.is_none() {
            panel = panel.child(self.viewport(doc.clone(), true, cx));
        }
        panel
    }

    #[cfg(target_family = "wasm")]
    fn save_page(&mut self, page: Artifact, _: &mut Window, cx: &mut Context<Self>) {
        use wasm_bindgen::prelude::*;
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_namespace=studioHost,catch)]
            fn download_text(name: &str, text: &str, mime: &str) -> Result<(), JsValue>;
        }
        let kind = if page.language == "svg" {
            "image/svg+xml"
        } else {
            "text/html"
        };
        if download_text(&page.filename(), &page.source, kind).is_err() {
            self.warn("The browser could not download this page.", cx);
        }
    }
    #[cfg(not(target_family = "wasm"))]
    fn save_page(&mut self, page: Artifact, w: &mut Window, cx: &mut Context<Self>) {
        let args =
            json!({"source":&*page.source,"filename":page.filename(),"language":page.language});
        self.request("save_artifact", args, w, cx, |s, result, _, cx| {
            if let Err(e) = result {
                s.warn(e, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Dock, Viewers};
    #[test]
    fn panel_and_window_thresholds_follow_card_gutters() {
        assert!(Dock::for_window(1099., 0., 1.).is_none());
        assert!(Dock::for_window(1100., 305., 1.).is_none());
        assert!(Dock::for_window(1100., 304., 1.).is_none());
        assert!(Dock::for_window(1100., 297., 1.).is_none());
        let dock = Dock::for_window(1100., 296., 1.).unwrap();
        assert_eq!(dock.width(None), 360.);
        assert_eq!(dock.width(Some(620.)), 360.);
        let wide = Dock::for_window(1800., 236., 1.).unwrap();
        assert_eq!(wide.width(None), 620.);
        assert_eq!(wide.width(Some(300.)), 360.);
        assert_eq!(wide.width(Some(2000.)), 1108.);
        assert_eq!(wide.maximum + 420. + 12. + 24. + 236., 1800.);
        let typical = Dock::for_window(1215., 232., 1.).unwrap();
        assert_eq!(typical.width(None), 398.);
        let zoomed = Dock::for_window(1822.5, 348., 1.5).unwrap();
        assert_eq!(zoomed.width(None), typical.width(None));
        assert_eq!(zoomed.maximum, typical.maximum);
    }
    #[test]
    fn separate_device_widths_keep_late_reads_out_of_an_active_drag() {
        let mut views = Viewers::default();
        views.restore_width(false, 420.);
        views.choose_width(true, Some(535.));
        views.restore_width(true, 390.);
        assert_eq!(views.preferred_width(false), Some(420.));
        assert_eq!(views.preferred_width(true), Some(535.));
        views.choose_width(false, None);
        views.restore_width(false, 606.);
        assert_eq!(views.preferred_width(false), None);
        assert_eq!(views.preferred_width(true), Some(535.));
    }
}
