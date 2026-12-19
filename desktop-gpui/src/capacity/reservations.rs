use super::*;
use pc::{Kind, Phase, Scope, Section, Source};

impl Capacity {
    pub(super) fn reservations(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let now = millis();
        let narrow = width < ui_px(650.);
        if let Some((_, record)) = self.selected() {
            return self.record(record, narrow, now, cx);
        }
        let mut d = col().w_full().min_w_0().flex_none().gap(zoom_px(14.));
        for (i, section) in self.sections.iter().enumerate() {
            d = d.child(self.live(i, section, narrow, now, cx))
        }
        if let Some(history) = self.state.history() {
            if !history.reservations.is_empty() {
                d = d
                    .child(self.totals(&history.totals, narrow))
                    .child(self.history(history, narrow, now, cx))
            }
            if !history.turns.is_empty() {
                d = d.child(self.turns(history, narrow, now, cx))
            }
            if self.sections.is_empty()
                && history.reservations.is_empty()
                && history.turns.is_empty()
                && !self.state.history_failed()
            {
                d = d.child(
                    center()
                        .py(zoom_px(16.))
                        .child(muted("No reservations yet.")),
                )
            }
        } else if self.sections.is_empty() && !self.state.history_failed() {
            d = d.child(
                center()
                    .py(zoom_px(12.))
                    .child(spinning(!cx.reduce_motion(), palette().muted)),
            )
        }
        if self.state.history_failed() {
            d = d.child(muted("The history could not be read."))
        }
        d
    }
    fn live(&self, i: usize, section: &Section, narrow: bool, now: u64, cx: &Context<Self>) -> Div {
        let glyph = match section.source {
            Source::Computer(_) => "gauge",
            Source::Builds => "hammer",
            _ => "git-merge",
        };
        let mut header = heading(glyph, section.title.clone());
        if let Some(summary) = &section.summary {
            header = header.child(muted(format!("· {summary}")).min_w_0().truncate())
        }
        let mut d = card()
            .relative()
            .children(self.at(&format!("section-{i}")))
            .child(header);
        let head =
            |chat: &str, status: &str, good: bool, gpu: bool, at: Option<u64>, held: bool| {
                let mut h = row()
                    .min_w_0()
                    .gap(zoom_px(10.))
                    .when(narrow, |d| d.flex_wrap())
                    .child(tag(status.to_owned(), good))
                    .child(
                        row()
                            .min_w_0()
                            .flex_1()
                            .gap(zoom_px(4.))
                            .child(muted(if held { "By" } else { "Reserved by" }).flex_none())
                            .child(
                                label(self.names.title(chat), 12., palette().txt)
                                    .min_w_0()
                                    .truncate(),
                            )
                            .when(gpu, |d| d.child(muted("· GPU work only"))),
                    );
                if let Some(time) = at {
                    h = h.child(
                        label(
                            if held {
                                age(now, time)
                            } else {
                                format_reply_time(now.saturating_sub(time))
                            },
                            12.,
                            palette().txt,
                        )
                        .flex_none(),
                    )
                }
                h.child(self.open_chat(&format!("owner-{i}"), chat, true, cx))
            };
        match &section.source {
            Source::Computer(r) => {
                d = d
                    .child(head(
                        &r.conversation_id,
                        r.phase_text(),
                        r.phase == Phase::Open,
                        r.scope == Scope::Gpu,
                        r.opened_at.or(Some(r.asked_at)),
                        false,
                    ))
                    .child(tone(r.purpose.clone()).mt(zoom_px(5.)));
            }
            Source::Turn(Some(t)) => {
                d = d
                    .child(head(
                        &t.conversation_id,
                        "Held",
                        true,
                        false,
                        t.granted_at,
                        true,
                    ))
                    .child(tone(t.purpose.clone()).mt(zoom_px(5.)));
                if let Some(message) = note(Some(t), now) {
                    d = d.child(message.mt(zoom_px(5.)))
                }
            }
            _ => {}
        }
        if let Some(status) = &section.status {
            d = d.child(muted(status.clone()).mt(zoom_px(4.)))
        }
        for (j, g) in section.groups.iter().enumerate() {
            let heading = g.since.map_or_else(
                || g.name.clone(),
                |t| format!("{} · {}", g.name, age(now, t)),
            );
            let mut list = col().w_full().min_w_0().gap(zoom_px(3.)).child(
                small(heading)
                    .font_weight(FontWeight::SEMIBOLD)
                    .mt(zoom_px(10.))
                    .mb(zoom_px(3.)),
            );
            for (k, item) in g.rows.iter().enumerate() {
                list = list.child(self.live_row(format!("{i}-{j}-{k}"), item, narrow, now, cx))
            }
            d = d.child(list);
        }
        d
    }
    fn live_row(
        &self,
        id: String,
        item: &pc::Row,
        narrow: bool,
        now: u64,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let wait = item.mark.is_none();
        let glyph = match item.mark {
            None => icon("hourglass", 13., p.orange).into_any_element(),
            Some(Kind::Measuring) => icon("cpu", 13., p.muted).into_any_element(),
            Some(kind) => marks::work(kind, 13., p.muted),
        };
        let mut main = row()
            .gap(zoom_px(8.))
            .w_full()
            .min_w_0()
            .min_h(zoom_px(24.))
            .child(glyph);
        if let Some(chat) = item.chat.as_deref() {
            let name = self.names.title(chat);
            main = main.child(tip(
                label(name.clone(), 12., p.txt)
                    .font_weight(FontWeight::MEDIUM)
                    .min_w_0()
                    .truncate()
                    .when(!narrow, |d| d.max_w(relative(0.38)))
                    .when(narrow, |d| d.flex_1()),
                format!("owner-{id}"),
                name,
            ))
        }
        let text = || {
            item.label.as_ref().map(|value| {
                tip(
                    line(value, true, p.sub).flex_1(),
                    format!("label-{id}"),
                    value.replace('`', ""),
                )
            })
        };
        let extra = || {
            item.note.as_ref().map(|value| {
                tip(
                    small(value.clone()).min_w_0().truncate(),
                    format!("detail-{id}"),
                    value.clone(),
                )
            })
        };
        if !narrow || item.chat.is_none() {
            main = main.children(text())
        }
        if !narrow {
            main = main.children(extra());
        }
        if item.label.is_none() && !narrow {
            main = main.child(fill_space())
        }
        if let Some(at) = item.since {
            main = main.child(label(age(now, at), 12., p.txt).flex_none())
        }
        if let Some(chat) = item.chat.as_deref().filter(|id| self.names.opens(id)) {
            main = main.child(self.open_chat(&format!("chat-{id}"), chat, false, cx));
        }
        let mut d = col()
            .w_full()
            .min_w_0()
            .min_h(zoom_px(30.))
            .py(zoom_px(if narrow { 5. } else { 3. }))
            .pl(zoom_px(9.))
            .pr(zoom_px(4.))
            .rounded(radius(7.))
            .bg(if wait {
                rgba(token_rgba("warning-soft"))
            } else {
                rgba(token_rgba("surface-2"))
            })
            .child(main);
        if narrow {
            if item.chat.is_some() && item.label.is_some() {
                d = d.child(row().w_full().min_w_0().pl(zoom_px(21.)).children(text()))
            }
            if item.note.is_some() {
                d = d.child(row().w_full().min_w_0().pl(zoom_px(21.)).children(extra()))
            }
        }
        d
    }
}
