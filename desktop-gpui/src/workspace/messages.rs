use super::*;
use gpui_kit::base::SelectableText;
use studio_domain::{Message, Role};

#[derive(Clone, Copy)]
struct Turn<'a> {
    chat: &'a Conversation,
    message: &'a Message,
    index: usize,
    compact: bool,
}

fn fresh(iso: &str) -> bool {
    domain::timestamp(iso).is_some_and(|at| millis().abs_diff(at) < 1500)
}

fn notice_line(glyph: &str, text: String) -> Div {
    let p = palette();
    row()
        .min_w_0()
        .gap(zoom_px(6.))
        .child(icon(glyph, 13., p.muted))
        .child(label(text, 12., p.muted).min_w_0())
}

/// Workflow transcripts include machine-readable conversation ids in their
/// event lines. Omit them only in the collapsed title.
fn workflow_update(text: &str) -> String {
    let heading = |line: &str| matches!(line.trim(), "[Workflow update]" | "[Mission update]");
    let mut events = text
        .lines()
        .skip_while(|line| !heading(line))
        .skip(1)
        .take_while(|line| line.starts_with("- "));
    let first = events
        .next()
        .or_else(|| text.lines().find(|l| !l.trim().is_empty() && !heading(l)))
        .unwrap_or("Update");
    let mut name = first
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '#'))
        .to_owned();
    let mut offset = 0;
    while let Some(i) = name[offset..].find('(') {
        let start = offset + i;
        let end = start + 38;
        if let Some(part) = name.get(start..end)
            && part.ends_with(')')
            && domain::uuid(&part[1..37]).is_ok()
        {
            offset = name[..start].trim_end().len();
            name.replace_range(offset..end, "");
        } else {
            offset = start + 1;
        }
    }
    let more = events.count();
    let name = name.trim();
    if more > 0 {
        format!("{name} · {more} more")
    } else {
        name.to_owned()
    }
}

pub(super) use crate::prose::markdown;

impl Studio {
    // A short list can re-engage tail following between two layout passes,
    // before the replacement content has actually been measured. Hold the
    // list in normal mode until its new visible rows have been painted.
    pub(super) fn hold_reading_position(&mut self) {
        self.stop_scroll();
        let view = self.chat();
        if view.preserve_position.get().is_none() {
            view.preserve_position
                .set(Some(view.scroll.logical_scroll_top()));
        }
        view.scroll.set_follow_mode(FollowMode::Normal);
        #[cfg(target_family = "wasm")]
        view.bar.invalidate();
    }

    pub(super) fn feed(&self, width: f32, compact: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let root = col()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden();
        if ws.selected().is_none()
            && let Some(v) = ws.workflow_view().filter(|_| ws.workflow_mode())
        {
            return root
                .items_center()
                .justify_center()
                .child(crate::workflows::welcome(v, cx));
        }
        if ws.selected().is_none_or(|c| c.messages.is_empty()) {
            let account = ws.account_color();
            let accent = self.accent;
            return root.items_center().justify_center().child(appear(
                col()
                    .items_center()
                    .child(
                        center()
                            .size(control_px(64.))
                            .rounded(radius(18.))
                            .bg(rgb(p.layer))
                            .child(provider_mark(ws.settings().provider.id(), account, 52.)),
                    )
                    .child(
                        label(
                            format!("A conversation with {}", ws.agent_label()),
                            12.,
                            p.muted,
                        )
                        .mt(zoom_px(14.)),
                    )
                    .child(
                        title(
                            "What’s on your mind?",
                            if compact { 23. } else { 28. },
                            p.txt,
                        )
                        .line_height(ui_px(36.))
                        .mt(zoom_px(5.)),
                    ),
                ("welcome", self.session),
                self.motion && accent != p.bg,
            ));
        }
        let entity = cx.entity();
        let state = &self.chat().scroll;
        let feed_id = ws.active.clone();
        let items = list(state.clone(), move |ix, w, app| {
            entity.update(app, |s, cx| {
                if s.ws().active != feed_id {
                    return div().into_any_element();
                }
                s.chat_message(&feed_id, ix, Some(width), compact, w, cx)
                    .into_any_element()
            })
        })
        .size_full();
        #[cfg(target_family = "wasm")]
        let bar = self
            .chat()
            .bar
            .element(self.chat_size, ws.active_run().is_some());
        #[cfg(not(target_family = "wasm"))]
        let bar = base::Scrollbar::vertical(state);
        let hold = self.chat().preserve_position.clone();
        root.child(items)
            .when(hold.get().is_some(), |d| {
                let list = state.clone();
                if let Some(at) = hold.get() {
                    list.scroll_to(at);
                }
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            if let Some(at) = hold.take() {
                                let next = list.logical_scroll_top();
                                list.set_follow_mode(FollowMode::Tail);
                                // When content shrinks the list may clamp to
                                // an earlier row. Keep the clamped position.
                                let earlier = next.item_ix < at.item_ix
                                    || (next.item_ix == at.item_ix
                                        && next.offset_in_item < at.offset_in_item);
                                list.scroll_to(if earlier { next } else { at });
                                window.request_animation_frame();
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(self.scroll_input(cx))
            .child(bar)
            .when(!state.is_following_tail(), |d| {
                d.child(
                    center()
                        .absolute()
                        .bottom(zoom_px(6.))
                        .left_0()
                        .right_0()
                        .child(
                            self.symbol("jump-tail", "Jump to end", "arrow-down", cx, |s, _, _| {
                                s.refresh_rows(true)
                            })
                            .bg(rgb(p.fill))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(p.strong))
                            .shadow_lg(),
                        ),
                )
            })
    }
    pub(super) fn comparison_columns(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ws = self.ws();
        let members = ws
            .comparison_grid()?
            .ids()
            .map(|id| {
                (
                    id.to_owned(),
                    ws.store.get(id).map_or(0, |chat| chat.messages.len()),
                )
            })
            .collect::<Vec<_>>();
        let bodies = members
            .into_iter()
            .map(|(id, count)| {
                let rows = (1..count).map(|ix| self.chat_message(&id, ix, None, true, w, cx));
                let body = col().w_full().min_w_0().children(rows).into_any_element();
                (id, body)
            })
            .collect();
        self.comparison_view(bodies, w, cx)
    }
    fn chat_message(
        &mut self,
        owner: &str,
        index: usize,
        width: Option<f32>,
        compact: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.ensure_message_images(owner, index, cx);
        let forms = self.interview_rows(owner, index, w, cx);
        self.ws_mut().inspect_reply(owner, index, cx);
        let ws = self.ws();
        let Some(chat) = ws.store.get(owner) else {
            return div();
        };
        let Some(message) = chat.messages.get(index) else {
            return div();
        };
        let id = &message.id;
        let mut body = col()
            .when_some(width, |d, width| {
                d.w(px(chat_width(
                    (width - if compact { 30. } else { 48. }).max(1.),
                )))
            })
            .when(width.is_none(), |d| d.w_full().px(zoom_px(15.)))
            .min_w_0()
            .pt(zoom_px(if index == 0 { 22. } else { 12. }))
            .pb(zoom_px(if index + 1 == chat.messages.len() {
                20.
            } else {
                10.
            }));
        body = body.children(ws.calendar.divider(chat, index));
        let turn = Turn {
            chat,
            index,
            message,
            compact,
        };
        if message.role == Role::User {
            let fade = self.motion && fresh(&message.created_at);
            body = body.child(appear(
                self.prompt_row(turn, cx),
                format!("user-arrive-{id}"),
                fade,
            ));
        } else {
            body = body.child(self.reply_rows(turn, forms, w, cx));
        }
        center().w_full().child(body)
    }
    fn bubble(
        &self,
        id: &str,
        index: usize,
        text: String,
        images: &[Value],
        cx: &Context<Self>,
    ) -> Div {
        let mut body = col().w_full().min_w_0();
        if !images.is_empty() {
            body = body.child(self.image_strip(images, None, cx).mb(zoom_px(6.)));
        }
        if !text.is_empty() {
            let bubble = div()
                .bg(rgb(token("bubble-bg")))
                .text_color(rgb(token("bubble-text")))
                .font_family(chat_font())
                .border_1()
                .border_color(rgba(token_rgba("bubble-border")))
                .rounded(radius(18.))
                .rounded_br(radius(6.))
                .px(zoom_px(15.))
                .py(zoom_px(10.))
                .text_size(px(self.chat_size))
                .line_height(px(self.chat_size * (line_spacing() - 0.1)))
                .max_w(relative(0.88))
                .child(
                    SelectableText::new(format!("prompt-{id}"), text)
                        .document_order(index as u64)
                        .selection_color(rgba(token_rgba("selection")).into()),
                );
            body = body.child(row().w_full().justify_end().child(bubble));
        }
        body
    }
    fn prompt_row(&self, turn: Turn<'_>, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let m = turn.message;
        let text = m.text();
        if m.string("sentBy") == "limit" {
            return notice_line(
                "timer-reset",
                "Continued after the usage limit reset".into(),
            );
        }
        if m.flag("idleCompact") {
            return notice_line(
                "fold-vertical",
                "Compacted before the prompt cache expired".into(),
            );
        }
        if m.get("fromWork").is_object() {
            let glyph = match m.get("fromWork")["kind"].as_str() {
                Some("monitor") => "activity",
                Some("command") => "square-terminal",
                _ => "layers",
            };
            return notice_line(glyph, text);
        }
        let workflow = m.string("sentBy") == "workflow";
        let sender = m.get("fromChat");
        if !sender.is_object() && !workflow {
            return self.bubble(&m.id, turn.index, text, m.list("images"), cx);
        }
        let sent = ws.calendar.time(&m.created_at);
        let mut head = row().w_full().gap(zoom_px(9.)).min_w_0();
        let mut show_text = true;
        let mut detail = col().flex_1().min_w_0().gap(zoom_px(5.));
        if workflow {
            head = head.child(title("Workflow", 13., p.txt));
        } else if let Some(origin) = sender["chatId"].as_str().and_then(|id| ws.store.get(id)) {
            let id = origin.id.clone();
            head = head.child(
                self.action(
                    format!("peer-{}", m.id),
                    origin.title.clone(),
                    cx,
                    move |s, w, cx| s.select_chat(&id, w, cx),
                )
                .min_w_0()
                .max_w(relative(0.8))
                .child(title(origin.title.clone(), 13., p.txt).truncate().min_w_0()),
            );
        } else {
            head = head.child(
                title(
                    sender["name"]
                        .as_str()
                        .filter(|v| !v.is_empty())
                        .unwrap_or("Another chat")
                        .to_owned(),
                    13.,
                    p.txt,
                )
                .min_w_0()
                .truncate(),
            );
        }
        detail = detail.child(head.child(label(sent, 11., p.dim)));
        if workflow {
            let key = format!("update-{}", m.id);
            show_text = ws.expanded.contains(&key);
            let summary = workflow_update(&text);
            detail = detail.child(
                self.action(key.clone(), summary.clone(), cx, move |s, _, _| {
                    if !s.ws_mut().expanded.remove(&key) {
                        s.ws_mut().expanded.insert(key.clone());
                    }
                })
                .aria_expanded(show_text)
                .max_w_full()
                .gap(zoom_px(5.))
                .child(icon(
                    if show_text {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    13.,
                    p.muted,
                ))
                .child(label(summary, 12., p.sub).min_w_0().truncate()),
            );
        }
        if show_text {
            detail = detail.child(
                div()
                    .w_full()
                    .font_family(chat_font())
                    .text_size(px(self.chat_size))
                    .line_height(px(self.chat_size * line_spacing()))
                    .child(
                        SelectableText::new(format!("inbox-{}", m.id), text)
                            .document_order(turn.index as u64)
                            .selection_color(rgba(token_rgba("selection")).into()),
                    ),
            );
        }
        row()
            .items_start()
            .w_full()
            .gap(zoom_px(9.))
            .child(
                center()
                    .size(control_px(25.))
                    .bg(rgb(p.layer))
                    .rounded(radius(7.))
                    .child(icon(if workflow { "workflow" } else { "mail" }, 15., p.sub)),
            )
            .child(detail)
    }

    fn reply_rows(
        &self,
        turn: Turn<'_>,
        mut forms: Vec<Div>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Turn {
            chat,
            index,
            message,
            compact,
        } = turn;
        let ws = self.ws();
        let p = palette();
        let settings = message.settings.as_ref().unwrap_or(&chat.settings);
        let style = crate::history::Style {
            compact,
            size: self.chat_size,
            motion: self.motion,
        };
        let mut reply = ws.work.history.update(cx, |h, cx| {
            if message.running() {
                h.writing(&chat.id, &message.id, ws.forms.writing(message));
            }
            h.reply(chat, index, style, w, cx)
        });
        let name = domain::replies::reply_model_name(message);
        let mut mismatch = domain::replies::reply_model_mismatch(message);
        let mut body = col().w_full().min_w_0().gap(zoom_px(12.));
        let owner = settings
            .connection_id
            .as_ref()
            .and_then(|id| ws.store.meta.fleet.owner(id));
        if let Some(previous) = chat.messages[..index]
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant)
            .and_then(|m| m.settings.as_ref())
            && let Some(notice) =
                domain::replies::switch_notice(previous, message, owner.map(|a| a.name.as_str()))
        {
            body = body.child(notice_line("arrow-left-right", notice));
        }
        let mut delivery = Some(domain::content::Delivery::new(message));
        let count = reply.parts.len();
        for (i, part) in std::mem::take(&mut reply.parts).into_iter().enumerate() {
            let last = i + 1 == count;
            let fade = self.motion && part.since.as_deref().is_some_and(fresh);
            let key = format!("{}-{}", message.id, part.key);
            if let Some(steer) = part.steer {
                let at = ws.calendar.within(&message.created_at, steer.at.as_deref());
                let heading = row()
                    .justify_end()
                    .gap(zoom_px(6.))
                    .child(label("You", 11., p.sub))
                    .child(label(at, 11., p.dim))
                    .child(icon("ship-wheel", 13., p.muted))
                    .child(label("Steer", 11., p.muted));
                let bubble = self.bubble(
                    &format!("steer-{}", steer.id),
                    index,
                    steer.text,
                    &steer.images,
                    cx,
                );
                body = body.child(appear(
                    col().w_full().gap(zoom_px(5.)).child(heading).child(bubble),
                    format!("steer-arrive-{key}"),
                    fade,
                ));
            }
            if !part.heading {
                continue;
            }
            let at = part
                .sent
                .as_ref()
                .and_then(|s| s.at.as_deref())
                .or(part.since.as_deref());
            let time = ws.calendar.within(&message.created_at, at);
            let mut head = row()
                .h(control_px(if compact { 26. } else { 28. }))
                .min_w_0()
                .gap(zoom_px(9.))
                .child(title(name.clone(), 13., p.txt).min_w_0().truncate())
                .child(label(time, 11., p.dim));
            if last && message.running() {
                head = head.child(if message.get("resting")["until"].is_number() {
                    icon("moon", 14., p.sub)
                } else if studio_alerts::requests_attention(message) {
                    icon("message-circle-question-mark", 14., p.orange)
                } else {
                    spinning(self.motion, p.accent)
                });
            }
            let mut details = col().flex_1().min_w_0().gap(zoom_px(8.)).child(head);
            if let Some(change) = mismatch.take() {
                let warning = notice_line(
                    "circle-alert",
                    format!("Ran {} instead of {}", change.ran, change.picked),
                )
                .id(SharedString::from(format!("model-{key}")));
                details = details.child(warning.when_some(change.reason, |d, reason| {
                    d.tooltip(move |w, cx| Tooltip::new(reason).build(w, cx))
                }));
            }
            if ws.loading.contains(&chat.id) && ws.store.is_light(&chat.id) {
                details = details.child(label("Loading work…", 12., p.muted));
            }
            for item in part.rows {
                match item {
                    crate::history::Row::View(d) => details = details.child(d),
                    crate::history::Row::Progress { index, text } => {
                        details = details.children(self.message_parts(
                            chat,
                            message,
                            domain::content::progress(&text, message.running()),
                            &format!("progress:{index}"),
                            compact,
                            cx,
                        ));
                    }
                    crate::history::Row::Reservation => {
                        details =
                            details.child(notice_line("clock", "Waiting for the computer".into()))
                    }
                }
            }
            if let Some(sent) = part.sent {
                let rows = delivery
                    .as_mut()
                    .expect("delivery before answer")
                    .sent(&sent.text);
                details = details.children(self.message_parts(
                    chat,
                    message,
                    rows,
                    &format!("progress-sent:{}", sent.index),
                    compact,
                    cx,
                ));
            }
            if last {
                let rows = delivery
                    .take()
                    .expect("one answer")
                    .finish(&reply.answer, message.running());
                details = details
                    .children(self.message_parts(chat, message, rows, "answer", compact, cx))
                    .children(std::mem::take(&mut forms));
                if !message.running() {
                    if let Some(error) = message.get("usageLimit")["text"]
                        .as_str()
                        .or_else(|| message.get("error").as_str())
                    {
                        details = details.child(label(error.to_owned(), 13., p.orange).w_full());
                    } else if message.status == Status::Cancelled {
                        details = details.child(label("Stopped", 12., p.muted));
                    }
                }
                details = details.children(self.limit_controls(chat, message, cx));
                if chat.id == ws.active && self.can_retry_reply(&message.id, cx) {
                    details = details.child(row().child(self.pill(
                        "retry-reply",
                        "Retry",
                        false,
                        cx,
                        |s, w, cx| s.retry_reply(w, cx),
                    )));
                }
                details = details.child(self.reply_footer(turn, &mut reply, cx));
            }
            let marked = row()
                .items_start()
                .gap(zoom_px(if compact { 10. } else { 14. }))
                .w_full()
                .child(model_mark(
                    &name,
                    settings.provider.id(),
                    None,
                    if compact {
                        MarkShape::PhoneTile
                    } else {
                        MarkShape::Tile
                    },
                ))
                .child(details);
            body = body.child(appear(marked, format!("reply-arrive-{key}"), fade));
        }
        body
    }
    fn reply_footer(
        &self,
        turn: Turn<'_>,
        reply: &mut crate::history::Reply,
        cx: &Context<Self>,
    ) -> Div {
        let Turn { chat, message, .. } = turn;
        let p = palette();
        let mut controls = row().min_w_0().w_full().flex_wrap().gap(zoom_px(4.));
        let requests = self.expand_interviews(&chat.id, message, cx);
        let expanded = reply.usage_open;
        if message.running() {
            if !requests.is_empty() {
                controls = controls
                    .child(label("Waiting for input", 12., p.muted))
                    .children(requests);
            } else if let Some(until) = message.get("resting")["until"]
                .as_u64()
                .filter(|v| *v > millis())
            {
                let until = self.ws().calendar.session_title(until, millis(), true);
                controls = controls.child(notice_line("moon", format!("Resting until {until}")));
            } else if message.blocks.is_empty() {
                controls = controls.child(label("Working…", 12., p.muted));
            }
        } else {
            let duration = message.get("durationMs").as_u64();
            let total = reply
                .duration_ms
                .map(|ms| {
                    let prefix = if reply.missing_times > 0 { "≥ " } else { "" };
                    format!("{prefix}{} total", studio_usage::format_reply_time(ms))
                })
                .unwrap_or_else(|| "Total time not recorded".into());
            let elapsed = duration
                .map(studio_usage::format_reply_time)
                .unwrap_or_else(|| "Time not recorded".into());
            let time = format!("{elapsed} · {total}");
            let id = chat.id.clone();
            let msg = message.id.clone();
            controls = controls.child(
                self.action(format!("time-{msg}"), time.clone(), cx, move |s, _, cx| {
                    s.ws()
                        .work
                        .history
                        .update(cx, |v, cx| v.toggle_usage(&id, &msg, cx));
                })
                .aria_expanded(expanded)
                .h(control_px(25.))
                .gap(zoom_px(4.))
                .px(zoom_px(3.))
                .child(icon(
                    if expanded {
                        "chevron-up"
                    } else {
                        "chevron-down"
                    },
                    12.,
                    p.dim,
                ))
                .child(icon("clock", 13., p.muted))
                .max_w_full()
                .child(label(time, 11., p.muted).min_w_0()),
            );
            let id = chat.id.clone();
            let msg = message.id.clone();
            controls = controls.child(
                self.symbol(
                    format!("time-report-{msg}"),
                    "Time report",
                    "chart-no-axes-gantt",
                    cx,
                    move |s, w, cx| s.show_times(&id, Some(msg.clone()), w, cx),
                )
                .size(control_px(26.)),
            );
        }
        controls = controls.children(std::mem::take(&mut reply.toggles));
        let mut result = col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(5.))
            .child(controls)
            .children(reply.panel.take());
        if expanded {
            result = result.child(self.reply_usage(turn, reply.missing_times, cx));
        }
        result
    }
    fn reply_usage(&self, turn: Turn<'_>, missing: usize, _cx: &Context<Self>) -> Div {
        let Turn { chat, message, .. } = turn;
        let p = palette();
        let mut body = col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(4.))
            .px(zoom_px(12.))
            .py(zoom_px(10.))
            .rounded(radius(10.))
            .bg(rgb(p.sheet))
            .border_1()
            .border_color(rgb(p.line));
        let mut entries = Vec::new();
        let mut entry = |name: &str, value: String| {
            entries.push(
                row()
                    .w_full()
                    .min_w_0()
                    .gap(zoom_px(9.))
                    .child(label(name.to_owned(), 12., p.muted).min_w_0())
                    .child(fill_space())
                    .child(label(value, 12., p.sub).min_w_0()),
            )
        };
        if !message.string("executionLabel").is_empty() {
            entry("Account", message.string("executionLabel").to_owned());
        }
        if missing != 0 {
            entry("Times unavailable", missing.to_string());
        }
        if let Some(r) = &self.ws().reports {
            let own = message
                .run_id
                .as_deref()
                .map_or(&[][..], |id| r.estimates.run(id));
            for (group, uses) in [("Reply", own), ("Chat", r.estimates.chat(&chat.id))] {
                for total in studio_usage::limit_totals(uses) {
                    entry(&format!("{group} · {}", total.name(true)), total.value());
                }
            }
        }
        let provider = message.settings.as_ref().unwrap_or(&chat.settings).provider;
        let usage = message.get("usage");
        let session = usage["scope"] == "session";
        let cumulative = provider == Provider::Claude && usage["scope"] != "reply";
        let ready = self
            .ws()
            .reports
            .as_ref()
            .and_then(|r| r.reading(&chat.id, &message.id));
        let reported = |value: Option<String>| value.unwrap_or_else(|| "Not reported".into());
        match ready {
            Some(Ok(receipt)) => {
                let t = receipt.tokens;
                entry(
                    if session {
                        "Chat input tokens"
                    } else {
                        "Input tokens"
                    },
                    reported(t.input.map(studio_usage::token_count)),
                );
                entry(
                    if session {
                        "Chat output tokens"
                    } else {
                        "Output tokens"
                    },
                    reported(t.output.map(studio_usage::token_count)),
                );
                for (name, count) in [
                    ("Cached input tokens", t.cached_input),
                    ("Reasoning tokens", t.reasoning_output),
                ] {
                    if let Some(n) = count {
                        entry(name, studio_usage::token_count(n));
                    }
                }
                if let Some(n) = message.get("durationMs").as_u64() {
                    entry("Elapsed time", studio_usage::format_reply_time(n));
                }
                entry(
                    if session {
                        "Estimated chat cost (USD)"
                    } else if cumulative {
                        "Chat cost so far (USD)"
                    } else {
                        "Estimated cost (USD)"
                    },
                    reported(receipt.cost_usd.map(studio_usage::reply_cost)),
                );
                if let Some(probe) = &self.ws().inspect {
                    body = body.child(probe.bounds(format!("work-Receipt-{}", message.id).into()));
                }
            }
            Some(Err(e)) => body = body.child(label(e.to_owned(), 12., p.orange)),
            None if self.ws().reports.is_some() => {
                body = body.child(label("Reading usage…", 12., p.muted))
            }
            _ => body = body.child(label("Usage unavailable.", 12., p.muted)),
        }
        if let Some(credits) = usage["replyCredits"].as_f64() {
            entry("Reply credits", studio_usage::reply_amount(credits));
        }
        if provider == Provider::Codex {
            entry(
                "Estimated chat credits",
                reported(
                    usage["sessionCredits"]
                        .as_f64()
                        .map(studio_usage::reply_amount),
                ),
            );
        }
        if let Some(cost) = usage["sessionCostUsd"].as_f64() {
            entry(
                "Estimated native chat cost (USD)",
                studio_usage::reply_cost(cost),
            );
        }
        if let Some(changes) = studio_usage::account_changes(message) {
            if let Some(credits) = changes.credits {
                entry("Account credits", format!("{credits:+.4}"));
            }
            if let Some((currency, extra)) = changes.extra {
                entry("Account extra usage", format!("{extra:+.2} {currency}"));
            }
        }
        body.children(entries)
            .when(session || cumulative && usage["costUsd"].is_number(), |d| {
                d.child(label(
                    "The chat total includes earlier replies.",
                    11.,
                    p.muted,
                ))
            })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn workflow_summaries_keep_the_first_event_without_routing_ids() {
        let lines = "[Workflow update]\n- Read the report (3bcdd9a2-7f66-41f4-95b4-3ee8f35a0114)\n- Confirm figures\n\n## Reply";
        assert_eq!(super::workflow_update(lines), "Read the report · 1 more");
        assert_eq!(
            super::workflow_update("[Mission update]\n\n## (new) Review"),
            "(new) Review"
        );
        assert_eq!(super::workflow_update("## 直す (実験)"), "直す (実験)");
    }
}
