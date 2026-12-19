//! Only the selected chat asks for totals. The existing report worker has
//! already grouped the account observations by reset and quota window.
use super::*;

impl Workspace {
    pub(super) fn chat_share(&self, window: &LimitWindow) -> f64 {
        let Some(used) = window.used_percent else {
            return 0.;
        };
        if self.selected().is_none() || used <= 0. {
            return 0.;
        }
        let settings = self.settings();
        let owner = quota::account_key(
            &self.store.meta.fleet,
            settings.connection_id.as_deref(),
            settings.provider,
            None,
        );
        let Some(ledger) = self
            .reports
            .as_ref()
            .and_then(|r| r.estimates.by_chat.get(&self.active))
        else {
            return 0.;
        };
        self.usage
            .shares
            .borrow_mut()
            .for_window(ledger, owner.key, window)
            .min(used)
            .max(0.)
    }

    pub(super) fn spend_card(&self) -> Option<Stateful<Div>> {
        let provider = self.selected()?.settings.provider;
        if !matches!(provider, Provider::Codex | Provider::Claude) {
            return None;
        }
        let p = palette();
        let reading = self.spend();
        let state = match reading {
            Some(Ok(total)) if total.partial => Some("Incomplete readings"),
            None if self.reports.is_some() => Some("Checking…"),
            None => Some("Reading unavailable"),
            _ => None,
        };
        let value = reading.and_then(Result::ok);
        let mut card = col()
            .w_full()
            .gap(zoom_px(6.))
            .p(zoom_px(12.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgba(p.hover))
            .rounded(radius(9.))
            .child(
                row()
                    .w_full()
                    .gap(zoom_px(6.))
                    .flex_wrap()
                    .justify_between()
                    .child(title("This chat", 13., p.txt))
                    .when_some(state, |d, state| {
                        d.child(
                            label(state, 11.5, p.muted)
                                .id("spend-status")
                                .role(Role::Label)
                                .aria_label(state),
                        )
                    }),
            );
        if let Some(Err(reason)) = reading {
            card = card.child(
                label(reason.to_owned(), 12., p.orange)
                    .id("spend-error")
                    .role(Role::Label)
                    .aria_label(reason.to_owned()),
            );
        }
        let fallback = if self.reports.is_some() && reading.is_none() {
            "…"
        } else {
            "Not reported"
        };
        let present = |v: Option<String>| v.unwrap_or_else(|| fallback.to_owned());
        let metric = |id: SharedString, label_text: String, amount: String| {
            row()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .justify_between()
                .gap(zoom_px(5.))
                .id(id)
                .role(Role::Label)
                .aria_label(format!("{label_text} {amount}"))
                .child(label(label_text, 12., p.muted))
                .child(title(amount, 12., p.sub))
        };
        card = card
            .child(metric(
                "spend-input".into(),
                "Input tokens".into(),
                present(value.and_then(|t| t.input).map(quota::token_count)),
            ))
            .child(metric(
                "spend-output".into(),
                "Output tokens".into(),
                present(value.and_then(|t| t.output).map(quota::token_count)),
            ))
            .child(metric(
                "spend-cost".into(),
                "Estimated cost (USD)".into(),
                present(value.and_then(|t| t.cost).map(quota::reply_cost)),
            ));
        if provider == Provider::Codex {
            card = card.child(metric(
                "spend-credits".into(),
                "Estimated credits".into(),
                present(value.and_then(|t| t.credits).map(quota::reply_amount)),
            ));
        }
        let totals = self.spend_limits();
        let several = totals
            .windows(2)
            .any(|pair| pair[0].account != pair[1].account);
        for (index, item) in totals.iter().enumerate() {
            card = card.child(
                metric(
                    SharedString::from(format!("spend-limit-{index}")),
                    item.name(several),
                    item.value(),
                )
                .when_some(item.title(), |d, text| {
                    d.aria_description(text.clone())
                        .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                }),
            );
        }
        Some(
            card.id("chat-spend")
                .role(Role::Group)
                .aria_label("Chat usage and spend")
                .when_some(self.inspect.as_ref(), |d, probe| {
                    d.child(probe.bounds("chat-spend".into()))
                }),
        )
    }
}

/// A diagonal fill marks only this chat's portion at the trailing edge of
/// usage. Both the visual key and the progress bar use the same theme token.
pub(super) fn share_pattern() -> Div {
    div().relative().overflow_hidden().child(
        canvas(
            |_, _, _| (),
            |bounds, _, w, _| {
                let height = bounds.size.height;
                let mut x = bounds.left() - height;
                let ink = rgba(token_rgba("quota-share-stripe"));
                let weight = zoom_px(1.5 * std::f32::consts::SQRT_2);
                let step = zoom_px(3.5 * std::f32::consts::SQRT_2);
                let mut marks = PathBuilder::fill();
                while x < bounds.right() {
                    marks.move_to(point(x, bounds.bottom()));
                    marks.line_to(point(x + height, bounds.top()));
                    marks.line_to(point(x + height + weight, bounds.top()));
                    marks.line_to(point(x + weight, bounds.bottom()));
                    marks.close();
                    x += step;
                }
                if let Ok(path) = marks.build() {
                    w.paint_path(path, ink);
                }
            },
        )
        .absolute()
        .inset_0(),
    )
}
