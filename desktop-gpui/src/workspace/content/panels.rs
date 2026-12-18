use super::*;

const WIDTH: &str = "artifact-panel-width";
fn minimum() -> f32 {
    f32::from(control_px(308.))
}

impl Studio {
    pub(super) fn load_document_width(&self, cx: &mut Context<Self>) {
        let read = device_prefs::Store::device().read(WIDTH);
        cx.spawn(async move |weak, app| {
            if let Ok(Some(value)) = read.await
                && let Some(width) = value.as_f64().filter(|n| n.is_finite() && *n > 0.)
            {
                let _ = weak.update(app, |s, cx| {
                    if !s.ws().content.touched {
                        s.ws_mut().content.width = Some(width as f32);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
    fn persist_document_width(&self, cx: &mut Context<Self>) {
        let prefs = device_prefs::Store::device();
        let width = self.ws().content.width;
        cx.spawn(async move |weak, app| {
            let r = if let Some(width) = width {
                prefs.write(WIDTH, json!(width.round())).await
            } else {
                prefs.remove(WIDTH).await
            };
            if let Err(e) = r {
                let _ = weak.update(app, |s, cx| s.warn(e, cx));
            }
        })
        .detach();
    }
    pub(super) fn room_for_document(&self, width: f32) -> f32 {
        let side = if self.collapsed || cfg!(target_family = "wasm") && width < 700. {
            0.
        } else {
            self.preferred_sidebar(width)
        };
        let room = width - side - f32::from(zoom_px(32.)) - f32::from(control_px(440.));
        if room < minimum() { 0. } else { room }
    }
    pub(in crate::workspace) fn layout_documents(&mut self, width: f32, agents: bool) -> f32 {
        let room = if self.ws().workflow_mode() {
            0.
        } else {
            self.room_for_document(width)
        };
        let ws = self.ws_mut();
        let views = &mut ws.content;
        views.cover = false;
        views.max_width = room;
        if ws.page != Page::Chats {
            return 0.;
        }
        if agents {
            if room == 0. {
                return 0.;
            }
        } else {
            let Some(pane) = views.panes.get_mut(&ws.active) else {
                return 0.;
            };
            if room == 0. {
                views.cover = !pane.automatic || pane.cover_now;
                return 0.;
            }
            pane.cover_now = false;
        }
        (views
            .width
            .map(|w| w * zoom())
            .unwrap_or_else(|| (room * 0.58 + minimum() * 0.38).round()))
        .clamp(minimum(), room)
    }
    pub(in crate::workspace) fn resize_document(&mut self, x: f32, cx: &mut Context<Self>) {
        let views = &mut self.ws_mut().content;
        let width = views.resize_start + views.resize_origin - x;
        views.width = Some(width.clamp(minimum(), views.max_width.max(minimum())) / zoom());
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
        if cancel {
            views.width = views.before;
        } else {
            self.persist_document_width(cx);
        }
        cx.notify();
    }
    pub(in crate::workspace) fn document_divider(
        &self,
        width: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        center()
            .id("resize-document")
            .w(zoom_px(6.))
            .h_full()
            .flex_none()
            .cursor_col_resize()
            .aria_label("Resize panel")
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("resize-document".into()))
            })
            .when_some(self.ws().content.resizing.as_ref(), |d, focus| {
                d.track_focus(focus).tab_stop(true)
            })
            .focus_visible(move |d| d.bg(rgb(p.accent)))
            .hover(move |d| d.bg(rgba(p.hover)))
            .child(div().w(px(1.)).h_full().bg(rgb(p.line)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if let Some(f) = &s.ws().content.resizing {
                        f.focus(w, cx);
                    }
                    let views = &mut s.ws_mut().content;
                    views.touched = true;
                    views.before = views.width;
                    if e.click_count >= 2 {
                        views.width = None;
                        s.drag = 0;
                        s.persist_document_width(cx);
                    } else {
                        views.resize_origin = e.position.x.into();
                        views.resize_start = width;
                        s.drag = 2;
                    }
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                let step = if e.keystroke.modifiers.shift {
                    50.
                } else {
                    10.
                };
                let views = &mut s.ws_mut().content;
                let max = views.max_width.max(minimum());
                let next = match e.keystroke.key.as_str() {
                    "left" => Some(width + step),
                    "right" => Some(width - step),
                    "home" => Some(minimum()),
                    "end" => Some(max),
                    "enter" => None,
                    _ => return,
                };
                views.touched = true;
                views.width = next.map(|v| v.clamp(minimum(), max) / zoom());
                s.persist_document_width(cx);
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
        let inset = if cfg!(target_family = "wasm") || views.cover {
            px(0.)
        } else {
            zoom_px(16.)
        };
        let layer = col()
            .absolute()
            .inset_0()
            .size_full()
            .p(inset)
            .bg(rgba(token_rgba("backdrop")))
            .occlude()
            .child(
                col()
                    .size_full()
                    .overflow_hidden()
                    .rounded(inset)
                    .bg(rgb(p.bg))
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
                    move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(source.to_string()))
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
