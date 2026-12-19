//! Keep the preview alive while source, presentation and tab focus change.
//! A dock opened by a reply only takes keyboard input after the reader enters it.
use super::*;
use gpui_kit::base::FocusTrapElement as _;

mod keys;

pub(super) struct Navigation {
    root: FocusHandle,
    close: FocusHandle,
    tab: FocusHandle,
    opener: Option<(String, gpui::WeakFocusHandle)>,
    drawer: Option<Key>,
}

impl Navigation {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            root: cx.focus_handle(),
            close: cx.focus_handle().tab_stop(true),
            tab: cx.focus_handle().tab_stop(true),
            opener: None,
            drawer: None,
        }
    }
    pub(super) fn inside(&self, w: &Window, cx: &App) -> bool {
        self.root.contains_focused(w, cx)
    }
    fn enter(&mut self, chat: &str, w: &mut Window, cx: &mut App) {
        if !self.inside(w, cx) {
            // An accessibility Activate reaches GPUI without a hardware
            // key event. The focused control identifies the opener even
            // after touch input. A hidden chat must never reclaim it.
            self.opener = w
                .focused(cx)
                .map(|handle| (chat.to_owned(), handle.downgrade()));
        }
        self.close.focus(w, cx);
    }
    pub(super) fn restore(&mut self, chat: &str, w: &mut Window, cx: &mut App) -> bool {
        if let Some((owner, opener)) = self.opener.take()
            && owner == chat
            && let Some(handle) = opener.upgrade()
            && handle.is_rendered(w)
            && !self.root.contains(&handle, w)
        {
            handle.focus(w, cx);
            return true;
        }
        false
    }
}

impl Viewers {
    fn current_pane(&mut self, key: &Key) -> Option<&mut Pane> {
        if let Some(modal) = self.modal.as_mut() {
            return (modal.doc.key == *key).then_some(modal);
        }
        self.panes.get_mut(&key.chat).filter(|p| p.doc.key == *key)
    }
}

// The viewer adds Copy source to the original row of controls. Shape the
// three short labels in the selected face so a wide font or a narrow dock
// can shed the Download label, then tab icons, before any target overlaps.
struct Toolbar {
    words: bool,
    icons: bool,
    label: bool,
    padding: Pixels,
    tabs: Pixels,
    side: Pixels,
    gap: Pixels,
    download: Pixels,
}

impl Toolbar {
    fn fit(width: Pixels, small: bool, w: &Window) -> Self {
        let label = |name, size| {
            px(crate::controls::text_width_at_weight(
                name,
                size,
                FontWeight::MEDIUM,
                w,
            ))
        };
        let labels = label("Preview", 12.) + label("Source", 12.);
        let download = label("Download", 13.) + control_px(14.) + zoom_px(33.) + px(2.);
        let compact = width < ui_px(280.);
        let (side, gap) = if compact {
            (4., 2.)
        } else if small {
            (8., 6.)
        } else {
            (14., 8.)
        };
        let side = zoom_px(side);
        let gap = zoom_px(gap);
        // Allow for the modal or frame borders, and the two action icons.
        let room = width - px(2.) - side * 2. - gap * 3. - control_px(64.);
        let both = labels + control_px(28.) + zoom_px(14.);
        let label = room >= both + zoom_px(32.) + download;
        let download = if label {
            download
        } else if compact {
            control_px(32.)
        } else {
            control_px(42.)
        };
        let offered = room - download;
        let words = offered >= labels + zoom_px(26.);
        let icons = !words || offered >= both + zoom_px(24.);
        let base = if words && icons {
            both
        } else if words {
            labels + zoom_px(2.)
        } else {
            control_px(28.) + zoom_px(2.)
        };
        let padding = ((offered - base) / 4.)
            .clamp(zoom_px(6.), zoom_px(10.))
            .floor();
        let tabs = (base + padding * 4.).max(control_px(56.) + zoom_px(2.));
        Self {
            words,
            icons,
            label,
            padding,
            tabs,
            side,
            gap,
            download,
        }
    }
}

impl Studio {
    pub(super) fn focus_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        let views = &mut ws.content;
        if views
            .modal
            .as_ref()
            .or_else(|| views.panes.get(&ws.active))
            .is_some_and(|pane| pane.doc.is_page())
            && let Some(nav) = &mut views.navigation
        {
            nav.enter(&ws.active, w, cx);
        } else {
            self.overlay_focus.focus(w, cx);
        }
    }
    fn select_source(&mut self, key: &Key, source: bool, w: &mut Window, cx: &mut Context<Self>) {
        let views = &mut self.ws_mut().content;
        let Some(pane) = views.current_pane(key) else {
            return;
        };
        if pane.doc.page.is_none() {
            return;
        }
        pane.source = source;
        if let Some(nav) = &views.navigation {
            nav.tab.focus(w, cx);
        }
        cx.notify();
    }
    fn page_tabs(&self, pane: &Pane, bar: &Toolbar, cx: &Context<Self>) -> Stateful<Div> {
        let views = &self.ws().content;
        let p = palette();
        let mut tabs = row()
            .id("artifact-tabs")
            .role(Role::TabList)
            .aria_label("Artifact view")
            .flex_1()
            .min_w(bar.tabs)
            .gap(zoom_px(2.));
        for (source, name, id, glyph) in [
            (false, "Preview", "document-preview", "eye"),
            (true, "Source", "document-source", "code"),
        ] {
            let current = source == pane.source;
            let key = pane.doc.key.clone();
            let nav_key = key.clone();
            let tint = if current { p.txt } else { p.muted };
            tabs = tabs.child(
                self.action_base(id, name, cx, move |s, w, cx| {
                    s.select_source(&key, source, w, cx)
                })
                .role(Role::Tab)
                .aria_selected(current)
                .when(current, |d| {
                    d.when_some(views.navigation.as_ref(), |d, nav| d.track_focus(&nav.tab))
                })
                .tab_stop(current)
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                    if e.keystroke.modifiers.modified() {
                        return;
                    }
                    let next = match e.keystroke.key.as_str() {
                        "left" | "right" => !source,
                        "home" => false,
                        "end" => true,
                        _ => return,
                    };
                    w.prevent_default();
                    cx.stop_propagation();
                    s.select_source(&nav_key, next, w, cx);
                }))
                .h((ui_px(15.6) + zoom_px(10.)).max(control_px(26.)))
                .min_w(control_px(28.))
                .justify_center()
                .px(bar.padding)
                .rounded(radius(8.))
                .gap(zoom_px(6.))
                .when(current, |d| d.bg(rgba(p.active)))
                .when(!current, |d| d.hover(move |d| d.bg(rgba(p.hover))))
                .when(bar.icons, |d| d.child(icon(glyph, 14., tint)))
                .when(bar.words, |d| {
                    d.child(label(name, 12., tint).font_weight(FontWeight::MEDIUM))
                })
                .when(!bar.words, |d| {
                    d.tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
                }),
            );
        }
        tabs
    }
    fn page_bar(
        &self,
        pane: &Pane,
        width: Pixels,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        let bar = Toolbar::fit(width, px(self.ws().content.viewport) <= zoom_px(600.), w);
        let key = pane.doc.key.clone();
        let owner = Rc::downgrade(&pane.doc);
        let doc = owner.clone();
        row()
            .id("artifact-toolbar")
            .overflow_x_scroll()
            .w_full()
            .flex_none()
            .min_w_0()
            .bg(rgb(p.overlay))
            .border_t_1()
            .border_b_1()
            .border_color(rgb(p.line))
            .py(zoom_px(8.))
            .px(bar.side)
            .gap(bar.gap)
            .child(self.page_tabs(pane, &bar, cx))
            .child(self.symbol(
                "document-reload",
                "Restart preview",
                "rotate-ccw",
                cx,
                move |s, _, _| s.restart_document(&key),
            ))
            .child(self.symbol(
                "document-copy",
                "Copy source",
                "copy",
                cx,
                move |s, _, cx| {
                    if let Some(doc) = owner.upgrade() {
                        s.copy_document(&doc, cx)
                    }
                },
            ))
            .child(
                self.action_base("document-download", "Download", cx, move |s, w, cx| {
                    if let Some(doc) = doc.upgrade() {
                        s.download_page(&doc, w, cx)
                    }
                })
                .h(control_px(32.))
                .min_w(control_px(32.))
                .justify_center()
                .rounded(radius(8.))
                .border_1()
                .border_color(rgba(token_rgba("border-strong")))
                .bg(rgb(p.layer))
                .hover(move |d| {
                    d.bg(rgb(p.fill))
                        .border_color(rgba(token_rgba("border-hover")))
                })
                .child(icon("download", 14., p.txt))
                .w(bar.download)
                .when(bar.label, |d| {
                    d.gap(zoom_px(7.))
                        .child(label("Download", 13., p.txt).font_weight(FontWeight::MEDIUM))
                })
                .tooltip(|w, cx| Tooltip::new("Download").build(w, cx)),
            )
    }
}

impl Studio {
    pub(super) fn page_byline(&self, doc: &Document) -> Div {
        let p = palette();
        let ws = self.ws();
        if let Content::Published { account, .. } = &doc.data {
            if let Some(owner) = ws
                .store
                .meta
                .fleet
                .owner(&doc.connection)
                .filter(|o| o.id == *account)
            {
                let color = ws
                    .store
                    .meta
                    .list("accountColors")
                    .iter()
                    .find(|entry| entry["accountId"] == owner.id)
                    .and_then(|entry| entry["color"].as_str())
                    .unwrap_or("blue");
                return row()
                    .min_w_0()
                    .gap(zoom_px(6.))
                    .child(
                        div()
                            .size(zoom_px(8.))
                            .bg(rgb(crate::appearance::account_color(color)))
                            .rounded_full()
                            .flex_none(),
                    )
                    .child(label(owner.name.clone(), 11., p.muted).truncate());
            }
            return label("claude.ai", 11., p.muted).truncate();
        }
        label("Artifact", 11., p.muted)
            .font_weight(FontWeight::MEDIUM)
            .truncate()
    }

    fn page_header(&self, pane: &Pane, modal: bool, small: bool, cx: &Context<Self>) -> Div {
        let views = &self.ws().content;
        let doc = &pane.doc;
        let key = doc.key.clone();
        let present = key.clone();
        let mut header = row()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(zoom_px(2.))
            .min_h(ui_px(if small { 64. } else { 66. }))
            .pt(zoom_px(if small { 12. } else { 14. }))
            .pb(zoom_px(12.))
            .pl(zoom_px(if small { 12. } else { 20. }))
            .pr(zoom_px(if small { 12. } else { 14. }))
            .child(views.artifact_heading(doc, self.page_byline(doc)));
        if let Content::Published { url, .. } = &doc.data
            && studio_surfaces::published(url)
        {
            let url = url.clone();
            let reload = key.clone();
            header = header
                .child(self.symbol(
                    "document-reload",
                    "Reload",
                    "rotate-ccw",
                    cx,
                    move |s, _, _| s.restart_document(&reload),
                ))
                .child(self.symbol(
                    "document-browser",
                    "Open in browser",
                    "external-link",
                    cx,
                    move |s, _, cx| s.open_artifact_link(&url, cx),
                ));
        }
        header
            .child(self.symbol(
                "document-mode",
                if modal {
                    "Open in side panel"
                } else {
                    "Open in modal"
                },
                if modal {
                    "panel-right-open"
                } else {
                    "maximize-2"
                },
                cx,
                move |s, w, cx| s.set_presentation(&present, !modal, w, cx),
            ))
            .child(
                self.symbol(
                    "document-close",
                    "Close artifact",
                    "x",
                    cx,
                    move |s, w, cx| s.close_document(&key, true, w, cx),
                )
                .when_some(views.navigation.as_ref(), |b, nav| {
                    b.track_focus(&nav.close)
                }),
            )
    }

    pub(super) fn artifact_panel(
        &self,
        pane: &Pane,
        modal: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let views = &self.ws().content;
        if !modal && views.modal.is_some() {
            return div().size_full();
        }
        let width = views.reader_width(modal);
        let p = palette();
        let overlay = modal || views.cover;
        let doc = &pane.doc;
        let mut panel = col()
            .id("artifact-reader")
            .size_full()
            .overflow_hidden()
            .min_w_0()
            .min_h_0()
            .when(!modal, |d| {
                d.bg(rgb(if overlay { p.overlay } else { p.nav }))
            })
            .when(!overlay, |d| {
                // The browser adapter hides earlier siblings of dialogs.
                // Keep the chat accessible beside a docked reader.
                d.role(Role::Region).aria_label(doc.title.clone())
            })
            .child(self.page_header(pane, modal, px(views.viewport) <= zoom_px(600.), cx));
        if let Some(page) = &doc.page {
            panel = panel.child(self.page_bar(pane, width, w, cx));
            let mut view = col()
                .id("artifact-body")
                .role(Role::TabPanel)
                .aria_label(if pane.source {
                    "Artifact source"
                } else {
                    "Artifact preview"
                })
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden();
            if pane.source {
                let source = pane
                    .code
                    .view(page, &views.reader, cx)
                    .when(modal && views.download_status(doc).is_none(), |d| {
                        d.rounded_b(views.inner_radius())
                    });
                view = view.child(source);
            } else {
                view = view.child(self.viewport(doc.clone(), true, cx));
            }
            panel = panel.child(view);
            if let Some((message, ok)) = views.download_status(doc) {
                panel = panel.child(
                    label(message.clone(), 11., if ok { p.muted } else { p.alert })
                        .id("artifact-download-result")
                        .role(Role::Status)
                        .aria_label(message)
                        .px(zoom_px(16.))
                        .py(zoom_px(9.))
                        .truncate()
                        .min_w_0()
                        .flex_none(),
                );
            }
        } else {
            panel = panel.child(self.viewport(doc.clone(), true, cx));
        }
        let outer = col().size_full().min_w_0().min_h_0();
        match &views.navigation {
            Some(nav) if overlay => {
                outer.child(panel.tab_group().focus_trap("artifact-reader", &nav.root))
            }
            Some(nav) => outer.child(panel.track_focus(&nav.root)),
            None => outer.child(panel),
        }
    }
}

impl Viewers {
    pub(super) fn inner_radius(&self) -> Pixels {
        (radius(if px(self.viewport) <= zoom_px(600.) {
            12.
        } else {
            16.
        }) - px(1.))
        .max(px(0.))
    }
    fn reader_width(&self, modal: bool) -> Pixels {
        let w = px(self.viewport);
        if modal {
            let gutter = if w <= zoom_px(600.) { 12. } else { 32. };
            (w - zoom_px(gutter)).min(zoom_px(1100.))
        } else if self.cover {
            w.min(zoom_px(620.))
        } else {
            px(self.docked_width)
        }
    }
}

// Unlike a global toast, a save belongs to the exact revision and attempt.
pub(super) struct Download {
    document: std::rc::Weak<Document>,
    ticket: Rc<()>,
    result: Option<(String, bool)>,
}
impl Viewers {
    pub(super) fn download_status(&self, doc: &Rc<Document>) -> Option<(String, bool)> {
        let state = self.download.as_ref()?;
        if !Rc::ptr_eq(&state.document.upgrade()?, doc) {
            return None;
        }
        state.result.clone()
    }
}
impl Studio {
    fn finish_download(
        &mut self,
        ticket: &Rc<()>,
        outcome: Result<&'static str, String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(download) = self.ws_mut().content.download.as_mut()
            && Rc::ptr_eq(&download.ticket, ticket)
            && download.document.strong_count() > 0
        {
            download.result = Some(match outcome {
                Ok(ok) => (ok.into(), true),
                Err(message) => (format!("Download failed: {message}"), false),
            });
            cx.notify();
        }
    }
    fn download_page(&mut self, doc: &Rc<Document>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = doc.page.as_ref() else {
            return;
        };
        let ticket = Rc::new(());
        self.ws_mut().content.download = Some(Download {
            document: Rc::downgrade(doc),
            ticket: ticket.clone(),
            result: None,
        });
        self.save_page(page, ticket, w, cx)
    }
    #[cfg(target_family = "wasm")]
    fn save_page(
        &mut self,
        page: &Artifact,
        ticket: Rc<()>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use wasm_bindgen::prelude::*;
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_namespace=studioHost,catch)]
            fn download_text(name: &str, text: &str, mime: &str) -> Result<(), JsValue>;
        }
        let mime = if page.language == "svg" {
            "image/svg+xml"
        } else {
            "text/html"
        };
        let result = download_text(&page.filename(), &page.source, mime)
            .map(|()| "Download started.")
            .map_err(|_| "The browser could not download this page.".to_string());
        self.finish_download(&ticket, result, cx)
    }
    #[cfg(not(target_family = "wasm"))]
    fn save_page(
        &mut self,
        page: &Artifact,
        ticket: Rc<()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let args =
            json!({"source":&*page.source,"filename":page.filename(),"language":page.language});
        self.request("save_artifact", args, w, cx, move |s, result, _, cx| {
            s.finish_download(&ticket, result.map(|_| "Saved to Downloads."), cx);
        });
    }
}
