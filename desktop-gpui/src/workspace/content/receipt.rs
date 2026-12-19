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
    pub(super) fn document_heading(&self, doc: &Rc<Document>, name: String) -> Div {
        let p = palette();
        let result = self.copy.as_ref().and_then(|r| {
            let current = r.document.upgrade()?;
            Rc::ptr_eq(&current, doc).then_some(r.result).flatten()
        });
        col()
            .flex_1()
            .min_w_0()
            .justify_center()
            .overflow_hidden()
            .child(title(name, 13., p.txt).line_height(ui_px(17.)).truncate())
            .when_some(result, |d, copied| {
                let (note, tint) = if copied {
                    ("Copied", p.sub)
                } else {
                    ("Could not copy source.", p.alert)
                };
                d.child(
                    label(note, 11., tint)
                        .id("document-copy-result")
                        .role(Role::Status)
                        .aria_label(note)
                        .line_height(ui_px(15.))
                        .min_w_0()
                        .truncate(),
                )
            })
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
