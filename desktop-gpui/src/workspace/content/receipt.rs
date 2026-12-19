//! Source copy stays with the exact document. An older write must never
//! update a replacement revision, another chat or a subsequent attempt.
use super::*;
use std::rc::Weak;

pub(super) struct Receipt {
    document: Weak<Document>,
    write: Rc<()>,
    result: Option<bool>,
}

impl Viewers {
    fn copied(&self, doc: &Rc<Document>) -> Option<bool> {
        self.copy.as_ref().and_then(|r| {
            let current = r.document.upgrade()?;
            Rc::ptr_eq(&current, doc).then_some(r.result).flatten()
        })
    }
    pub(super) fn artifact_heading(&self, doc: &Rc<Document>, byline: Div) -> Div {
        let p = palette();
        let top = if let Some(ok) = self.copied(doc) {
            let note = if ok {
                "Copied"
            } else {
                "Could not copy source."
            };
            div()
                .id("document-copy-result")
                .role(Role::Status)
                .aria_label(note)
                .text_size(ui_px(11.))
                .line_height(ui_px(15.))
                .text_color(rgb(if ok { p.sub } else { p.alert }))
                .min_w_0()
                .overflow_hidden()
                .truncate()
                .child(note)
                .into_any_element()
        } else {
            byline.into_any_element()
        };
        col()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .justify_center()
            .gap(zoom_px(2.))
            .child(top)
            .child(
                div()
                    .id("artifact-title")
                    .max_h(ui_px(60.))
                    .overflow_y_scroll()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(ui_px(16.))
                    .text_color(rgb(p.txt))
                    .line_height(ui_px(20.))
                    .whitespace_normal()
                    .child(StyledText::new(doc.title.clone()).with_tracking(ui_px(-0.176))),
            )
    }

    fn pending_copy(&mut self, ticket: &Rc<()>) -> Option<&mut Receipt> {
        self.copy
            .as_mut()
            .filter(|receipt| Rc::ptr_eq(&receipt.write, ticket))
    }
}

impl Studio {
    pub(super) fn copy_document(&mut self, doc: &Rc<Document>, cx: &mut Context<Self>) {
        let Some(page) = &doc.page else { return };
        let ticket = Rc::new(());
        self.ws_mut().content.copy = Some(Receipt {
            document: Rc::downgrade(doc),
            write: ticket.clone(),
            result: None,
        });
        cx.notify();
        crate::clipboard::write(&page.source, cx, move |s, copied, cx| {
            let Some(receipt) = s.ws_mut().content.pending_copy(&ticket) else {
                return;
            };
            receipt.result = Some(copied);
            cx.notify();
            cx.spawn(async move |weak, app| {
                app.background_executor()
                    .timer(Duration::from_millis(1800))
                    .await;
                let _ = weak.update(app, |s, cx| {
                    let views = &mut s.ws_mut().content;
                    if views.pending_copy(&ticket).is_some() {
                        views.copy = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        });
    }
}
