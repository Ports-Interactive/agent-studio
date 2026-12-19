use super::*;

impl Studio {
    pub(super) fn account_controls(
        &self,
        id: &str,
        snapshot: Option<&UsageSnapshot>,
        usage: bool,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let ws = self.ws();
        let account = ws.account_view(id);
        let view = account.and_then(|a| a.view.as_ref());
        let note = quota::account_note(snapshot);
        let retry = account.is_some_and(|a| a.reset.retry());
        let offer = retry || quota::can_reset_usage(snapshot);
        let feedback = account.and_then(|a| a.reset.message());
        let notices = view.map_or(&[][..], |v| v.notices.as_slice());
        if !offer && note.is_none() && feedback.is_none() && notices.is_empty() {
            return None;
        }
        let p = palette();
        let mut body = col().w_full().min_w_0().gap(zoom_px(7.));
        if let Some(note) = note {
            body = body.child(
                label(note.clone(), 12., p.sub)
                    .id(SharedString::from(format!("note-{id}")))
                    .aria_label(note)
                    .role(Role::Status),
            );
        }
        if offer {
            let action = if retry {
                "Retry usage reset"
            } else {
                "Use a reset credit"
            };
            let target = SharedString::from(format!("reset-{id}"));
            if let Some(view) = view
                && account.is_some_and(|a| a.enabled(snapshot))
            {
                let id = id.to_owned();
                let token = view.token.clone();
                let button = self
                    .action(target, action, cx, move |s, w, cx| {
                        if s.ws().credit_available(&id, &token, usage) {
                            s.show_panel(
                                Panel::ResetCredit {
                                    id: id.clone(),
                                    token: token.clone(),
                                    usage,
                                },
                                w,
                                cx,
                            );
                        }
                    })
                    .h(control_px(32.))
                    .px(zoom_px(6.))
                    .active_text_scale(0.97)
                    .child(title(action, 12., p.accent));
                body = body.child(row().child(button));
            } else {
                body = body.child(
                    row()
                        .id(target)
                        .role(Role::Button)
                        .aria_disabled(true)
                        .aria_label(action)
                        .h(control_px(32.))
                        .px(zoom_px(6.))
                        .child(title(action, 12., p.dim)),
                );
            }
        }
        if let Some(result) = feedback {
            let text = if account.is_some_and(|a| a.refreshing == 0) {
                result
                    .strip_suffix(" Refreshing account limits…")
                    .unwrap_or(result)
            } else {
                result
            };
            body = body.child(
                label(text.to_owned(), 12., if retry { p.orange } else { p.sub })
                    .id(SharedString::from(format!("reset-result-{id}")))
                    .aria_label(text.to_owned())
                    .role(Role::Status),
            );
        }
        for (index, notice) in notices.iter().enumerate() {
            // These strings belong to the provider's workspace. Never pass
            // them to the markdown, HTML, action or link renderers.
            body = body.child(
                col()
                    .w_full()
                    .min_w_0()
                    .gap(zoom_px(3.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(radius(9.))
                    .bg(rgba(p.hover))
                    .px(zoom_px(10.))
                    .py(zoom_px(8.))
                    .id(SharedString::from(format!("notice-{id}-{index}")))
                    .role(Role::Group)
                    .aria_label("Workspace notice")
                    .when_some(ws.inspect.as_ref(), |d, probe| {
                        d.child(probe.bounds(format!("notice-{id}-{index}").into()))
                    })
                    .child(title("Workspace notice", 12., p.sub))
                    .child(
                        label(notice.clone(), 12., p.muted)
                            .w_full()
                            .id("notice-text")
                            .role(Role::Label)
                            .aria_label(notice.clone()),
                    ),
            );
        }
        Some(body)
    }

    pub(in crate::workspace) fn credit_panel(
        &self,
        id: &str,
        token: &str,
        cx: &Context<Self>,
    ) -> Div {
        let ws = self.ws();
        let p = palette();
        let name = ws
            .store
            .meta
            .fleet
            .owner(id)
            .map(|a| a.name.as_str())
            .unwrap_or("this Codex account");
        let retry = ws.account_view(id).is_some_and(|a| a.reset.retry());
        let prompt = format!("Use one reset credit for {name}?");
        let mut body = col().w_full().gap(zoom_px(12.)).child(
            label(prompt.clone(), 13., p.txt)
                .id("reset-prompt")
                .role(Role::Label)
                .aria_label(prompt),
        );
        if retry {
            let notice = "Retries the same request without using a second credit.";
            body = body.child(
                label(notice, 13., p.sub)
                    .id("retry-credit")
                    .role(Role::Label)
                    .aria_label(notice),
            );
        }
        let mut actions = row().w_full().gap(zoom_px(8.)).flex_wrap().justify_end();
        if ws.resetting() {
            actions = actions
                .child(spinning(self.motion, p.muted).size(control_px(14.)))
                .child(
                    label("Checking reset…", 13., p.sub)
                        .id("reset-busy")
                        .aria_label("Checking reset…")
                        .role(Role::Status),
                );
        } else {
            let token = token.to_owned();
            actions = actions
                .child(
                    self.pill("cancel-reset", "Cancel", false, cx, Self::dismiss_panel)
                        .track_focus(&ws.dialog_focus.cancel),
                )
                .child(self.pill(
                    "confirm-reset",
                    if retry {
                        "Retry same reset"
                    } else {
                        "Use one credit"
                    },
                    true,
                    cx,
                    move |s, w, cx| s.confirm_credit(&token, w, cx),
                ));
        }
        body.child(actions)
    }
}
