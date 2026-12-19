//! Explicit transfer of unpublished changes from the old Viewer on this
//! browser. Closing the dialog drops the pending request and its review.
use super::*;
use studio_bridge::{ImportKind, ViewerReview};

#[derive(Default)]
pub(super) struct Previous {
    review: Option<Box<ViewerReview>>,
    pending: Option<gpui::Task<()>>,
    error: Option<String>,
    imported: bool,
}
impl Previous {
    pub(super) fn probe(&self) -> Value {
        let review = self.review.as_ref();
        json!({
            "busy":self.pending.is_some(),"review":review.is_some(),
            "ready":review.map(|r|r.ready()),"skipped":review.map(|r|r.items().len()-r.ready()),
            "error":self.error.is_some(),"imported":self.imported,
        })
    }
}

impl Studio {
    fn previous_request(&mut self, apply: bool, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if ws.panel != Some(Panel::Relay)
            || ws.sync.closing
            || ws.accounts.saving
            || ws.link.phase != Some(Phase::Connected)
            || ws.link.sync.previous.pending.is_some()
        {
            return;
        }
        let Some(bridge) = ws.link.bridge.clone() else {
            return;
        };
        let field = ws.key_field.clone();
        let portal = &mut ws.link.sync.previous;
        if apply
            && portal
                .review
                .as_ref()
                .is_none_or(|review| review.ready() == 0)
        {
            return;
        }
        let review = portal.review.take().filter(|_| apply);
        portal.error = None;
        portal.imported = false;
        portal.pending = Some(cx.spawn_in(w, async move |weak, app| {
            let response = match bridge.flush_confirmed().await {
                Ok(()) => bridge
                    .viewer_changes(review)
                    .await
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e),
            };
            let _ = weak.update_in(app, |s, _, cx| {
                let ws = s.ws_mut();
                if ws.panel != Some(Panel::Relay) || ws.key_field != field {
                    return;
                }
                let state = &mut ws.link.sync.previous;
                if let Some(task) = state.pending.take() {
                    task.detach();
                }
                match response {
                    Ok(Some(review)) => state.review = Some(review),
                    Ok(None) => state.imported = true,
                    Err(e) => state.error = Some(e),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn previous_viewer(&self, cx: &Context<Self>) -> Div {
        let portal = &self.ws().link.sync.previous;
        let p = palette();
        let mut area = col().w_full().gap(zoom_px(8.));
        if portal.pending.is_some() {
            return area.child(
                row()
                    .gap(zoom_px(8.))
                    .child(spinning(self.motion, p.accent))
                    .child(label("Checking 1.x changes…", 13., p.sub)),
            );
        }
        if let Some(error) = portal.error.as_ref() {
            area = area.child(label(error.clone(), 13., p.alert));
        } else if portal.imported {
            area = area.child(label("Changes imported.", 13., p.sub));
        }
        if let Some(review) = portal.review.as_ref() {
            if review.items().is_empty() {
                area = area.child(label("No unpublished changes.", 13., p.sub));
            } else {
                let entity = cx.entity();
                let count = review.items().len();
                let list = uniform_list("viewer-transfer-rows", count, move |range, _, app| {
                    let state = &entity.read(app).ws().link.sync.previous;
                    let Some(review) = state.review.as_ref() else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|i| review.items().get(i))
                        .map(|item| {
                            let (action, tint) = match item.kind {
                                ImportKind::NewChat => ("Add chat", p.accent),
                                ImportKind::UpdateChat => ("Update", p.sub),
                                ImportKind::Draft => ("Draft", p.sub),
                                ImportKind::Setting => ("Setting", p.sub),
                                ImportKind::Skipped => ("Skipped", p.muted),
                            };
                            row()
                                .w_full()
                                .min_w_0()
                                .gap(zoom_px(8.))
                                .h(control_px(30.))
                                .child(
                                    label(item.label.clone(), 13., p.txt)
                                        .flex_1()
                                        .min_w_0()
                                        .truncate(),
                                )
                                .child(label(action, 12., tint).flex_none())
                        })
                        .collect::<Vec<_>>()
                })
                .h(control_px(count.min(6) as f32 * 30.))
                .w_full()
                .flex_none();
                area = area.child(title("1.x changes", 13., p.sub)).child(list);
            }
            if review.ready() > 0 {
                return area.child(
                    row()
                        .w_full()
                        .gap(zoom_px(8.))
                        .justify_end()
                        .flex_wrap()
                        .child(
                            self.relay_action(
                                "transfer-cancel",
                                "Cancel",
                                ButtonKind::Quiet,
                                cx,
                                |s, _, _| {
                                    s.ws_mut().link.sync.previous = Default::default();
                                },
                            )
                            .child("Cancel"),
                        )
                        .child(
                            self.relay_action(
                                "transfer-apply",
                                "Import changes",
                                ButtonKind::Primary,
                                cx,
                                |s, w, cx| s.previous_request(true, w, cx),
                            )
                            .child("Import changes"),
                        ),
                );
            }
        }
        area.child(
            row().w_full().child(
                self.relay_action(
                    "transfer-review",
                    "Review 1.x changes",
                    ButtonKind::Secondary,
                    cx,
                    |s, w, cx| s.previous_request(false, w, cx),
                )
                .child("Review 1.x changes"),
            ),
        )
    }
}
