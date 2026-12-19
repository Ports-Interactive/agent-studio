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

/// The 1.x reading width caps the outer column at the requested width
/// plus two desktop gutters. Smaller gutters return space to the text.
/// Compute it once per layout for both the list and its jump control.
#[derive(Clone, Copy)]
struct Column {
    width: f32,
    top: f32,
}

impl Column {
    fn measure(width: f32, viewport: f32, docked: bool, compact: bool) -> Self {
        let gutter = if compact {
            16.
        } else if docked && viewport >= 1100. * zoom() {
            24.
        } else if viewport <= 1150. * zoom() {
            28.
        } else {
            40.
        };
        let outer = width.min(chat_width(width) + 80. * zoom());
        Self {
            width: (outer - 2. * gutter * zoom()).max(1.),
            top: if compact {
                4.
            } else if viewport <= 1150. * zoom() {
                8.
            } else {
                12.
            },
        }
    }
}

fn fresh(iso: &str) -> bool {
    domain::timestamp(iso).is_some_and(|at| millis().abs_diff(at) < 1500)
}

fn elapsed_label(start: Option<u64>, now: u64) -> String {
    let Some(start) = start else {
        return "Elapsed time unavailable".into();
    };
    let ms = now.saturating_sub(start);
    let duration = crate::history::elapsed(ms);
    if ms >= 3_600_000 {
        format!("{duration} {}s elapsed", ms / 1000 % 60)
    } else {
        format!("{duration} elapsed")
    }
}

fn reply_clock(message: &Message, cx: &Context<Studio>) -> impl IntoElement + use<> {
    let start = domain::timestamp(&message.created_at);
    let elapsed = elapsed_label(start, millis());
    let muted = palette().muted;
    row()
        .id(SharedString::from(format!("reply-clock-{}", message.id)))
        .role(gpui_kit::Role::Timer)
        .aria_label("Current reply elapsed time")
        .aria_description(elapsed.clone())
        .relative()
        .min_h(control_px(26.))
        .gap(zoom_px(6.))
        .ml(-zoom_px(6.))
        .pl(zoom_px(6.))
        .pr(zoom_px(8.))
        .py(zoom_px(3.))
        .child(icon("clock-3", 13., muted))
        .child(label(elapsed, 11., muted).font_features(tabular_digits()))
        // Coalesce with the row's own clock. When the drawer is closed or
        // the row is off screen only the visible footer requests a tick.
        .when(start.is_some(), |d| d.child(sidebar::clock(1000, cx)))
}

fn notice_line(glyph: &str, text: String) -> Div {
    let p = palette();
    row()
        .min_w_0()
        .gap(zoom_px(6.))
        .child(icon(glyph, 13., p.muted))
        .child(label(text, 12., p.muted).min_w_0())
}

// Match the three staggered dots in styles.css. One animation drives all
// three, and a reduced-motion window never schedules the next frame.
fn waiting_dots(id: String, motion: bool) -> Div {
    fn dots(phase: Option<f32>) -> Div {
        let ink = rgb(palette().accent_strong);
        row().gap(zoom_px(5.)).children((0..3).map(|i| {
            let opacity = phase.map_or(1., |t| {
                let offset = t - i as f32 * 150. / 1100.;
                0.725 - 0.275 * (std::f32::consts::TAU * offset).cos()
            });
            div()
                .size(zoom_px(6.))
                .rounded_full()
                .bg(ink)
                .opacity(opacity)
        }))
    }
    let mut line = row().min_h(zoom_px(28.));
    if motion {
        line = line.child(
            div().with_animation(
                SharedString::from(format!("reply-waiting-{id}")),
                Animation::new(std::time::Duration::from_millis(1100))
                    .repeat_synced()
                    .with_max_fps(30.),
                |d, t| d.child(dots(Some(t))),
            ),
        );
    } else {
        line = line.child(dots(None));
    }
    line
}

/// A reduced chat may carry the current rest without its activity block.
/// The full activity already owns both the clock and the next action.
fn rest_summary(message: &Message) -> Option<(i64, Option<&str>)> {
    let summary = message.get("resting");
    let until = summary["until"].as_i64()?;
    if !message.running()
        || message
            .blocks
            .iter()
            .rev()
            .filter_map(|b| b.tool())
            .any(|tool| {
                tool["operation"] == "rest"
                    && tool["parentId"].is_null()
                    && tool["status"] == "running"
                    && tool["until"].as_i64() == Some(until)
            })
    {
        return None;
    }
    Some((until, summary["upNext"].as_str().filter(|s| !s.is_empty())))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Live<'a> {
    Answer,
    Holding(&'a str, bool),
    Arriving(&'a str),
    Rest,
    Background,
    Compact,
    Respond,
}

impl<'a> Live<'a> {
    fn read(message: &Message, wait: Option<crate::capacity::WaitLabel<'a>>) -> Self {
        use crate::capacity::WaitLabel;
        // Nonblocking requests still light the sidebar. The provider continues
        // to work, so the heading changes only when the reply actually waits.
        if message
            .list("questions")
            .iter()
            .any(|q| q["status"] == "pending" && q["nonblocking"] != true)
            || message
                .list("elicitations")
                .iter()
                .any(|e| e["status"] == "pending")
        {
            Self::Answer
        } else if let Some(wait) = wait {
            match wait {
                WaitLabel::Holding { heading, ready } => Self::Holding(heading, ready),
                WaitLabel::Arriving(heading) => Self::Arriving(heading),
            }
        } else if message.get("resting")["until"].is_number() {
            Self::Rest
        } else if message
            .get("backgroundWait")
            .as_u64()
            .is_some_and(|ms| ms > 0)
        {
            Self::Background
        } else if message.flag("compact")
            || message
                .list("compactions")
                .last()
                .is_some_and(|entry| entry["status"] == "running")
        {
            Self::Compact
        } else {
            Self::Respond
        }
    }
    fn draw(self, motion: bool, key: &str) -> impl IntoElement + 'static {
        let p = palette();
        let (caption, mark, color, hint) = match self {
            Self::Answer => (
                "Waiting for you",
                Some("message-circle-question-mark"),
                p.orange,
                None,
            ),
            Self::Holding(heading, ready) => (
                heading,
                Some("hourglass"),
                if ready { p.accent_text } else { p.orange },
                None,
            ),
            Self::Arriving(heading) => (heading, None, p.accent_text, None),
            Self::Rest => (
                "Resting",
                Some("moon"),
                p.muted,
                Some("A message sent now wakes it."),
            ),
            Self::Background => (
                "Waiting for background work",
                Some("hourglass"),
                p.muted,
                Some("A message sent now goes at once."),
            ),
            Self::Compact => ("Compacting context", None, p.muted, None),
            Self::Respond => ("Responding", None, p.accent_text, None),
        };
        let caption = SharedString::from(caption.to_owned());
        let glyph = match mark {
            Some(name) => icon(name, 13., color),
            None => spinning(motion, color).size(control_px(13.)),
        };
        row()
            .id(SharedString::from(format!("live-label-{key}")))
            .role(gpui_kit::Role::Status)
            .aria_label(caption.clone())
            .ml_auto()
            .gap(zoom_px(7.))
            .max_w(relative(0.58))
            .min_w_0()
            .child(glyph)
            .child(
                label(caption, 11., color)
                    .font_weight(FontWeight::MEDIUM)
                    .min_w_0(),
            )
            .when_some(hint, |d, tip| {
                d.tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
            })
    }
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
    pub(super) fn hold_reading_position(&mut self) {
        self.stop_scroll();
        self.chat().reader.hold();
        self.chat().bar.invalidate();
    }

    pub(super) fn feed(
        &self,
        width: f32,
        viewport: f32,
        docked: bool,
        compact: bool,
        cx: &Context<Self>,
    ) -> Div {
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
            return root
                .items_center()
                .justify_center()
                .child(self.chat_welcome(compact));
        }
        let entity = cx.entity();
        let state = &self.chat().scroll;
        let feed_id = ws.active.clone();
        let chat = ws.selected().expect("non-empty conversation");
        let reader = &self.chat().reader;
        let held = reader.begin(chat);
        let document = reader.selection.clone();
        let owner = cx.weak_entity();
        let scope = feed_id.clone();
        document.read_rows(move |first, range, last, cx| {
            let Some(root) = owner.upgrade() else {
                return String::new();
            };
            let Some(ws) = root.read(cx).workspace.as_ref() else {
                return String::new();
            };
            let Some(chat) = ws.selected().filter(|c| c.id == scope) else {
                return String::new();
            };
            if chat
                .messages
                .get(range.start - 1)
                .is_none_or(|m| m.id != first)
                || chat.messages.get(range.end).is_none_or(|m| m.id != last)
            {
                return String::new();
            }
            let history = ws.work.history.read(cx);
            chat.messages[range]
                .iter()
                .map(|m| {
                    let shown = m.string("sentBy") == "workflow"
                        && ws.expanded.contains(&format!("update-{}", m.id));
                    history.copy_message(&scope, m, shown)
                })
                .filter(|m| !m.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        });
        let count = chat.messages.len();
        // The Windows WebView always reserves a 10px scrollbar gutter,
        // even on short conversations. GPUI paints its thumb as an overlay.
        // Preserve the same text origin and wrap points without changing
        // the full-width track or the mobile overlay.
        let rail = if cfg!(windows) { zoom_px(10.) } else { px(0.) };
        let available = (width - f32::from(rail)).max(1.);
        let column = Column::measure(available, viewport, docked, compact);
        let items = list(state.clone(), move |ix, w, app| {
            entity.update(app, |s, cx| {
                if s.ws().active != feed_id {
                    return div().into_any_element();
                }
                let Some(key) = s
                    .ws()
                    .selected()
                    .and_then(|c| c.messages.get(ix))
                    .map(|m| m.id.clone())
                else {
                    return div().into_any_element();
                };
                let row = document.row(
                    ix,
                    key,
                    s.chat_message(&feed_id, ix, Some(column), compact, w, cx),
                );
                // GPUI's scrollbar excludes list padding from the measured
                // range. Reserve the space outside the last row's landmarks.
                if ix + 1 == count && held > px(0.) {
                    div().w_full().pb(held).child(row).into_any_element()
                } else {
                    row.into_any_element()
                }
            })
        })
        .size_full();
        if let Some(midnight) = ws.calendar.next_day(millis()) {
            self.tick_navigation(midnight, cx);
        }
        let running = ws.active_run().is_some();
        let focus = reader.focus(cx);
        let surface = div()
            .id("conversation-feed")
            .relative()
            .size_full()
            .overflow_hidden()
            .role(gpui_kit::Role::Log)
            .aria_label("Conversation")
            .track_focus(&focus)
            .tab_index(0)
            .focus_visible(crate::controls::focus_ring)
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                s.chat().reader.interrupt();
                let k = &e.keystroke;
                if focus.is_focused(w)
                    && !k.modifiers.control
                    && !k.modifiers.alt
                    && !k.modifiers.platform
                    && s.scroll_feed_key(k.key.as_str(), k.modifiers.shift)
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .when(!self.drawer && ws.panel.is_none(), |d| {
                d.child(self.reading_input(cx))
            })
            .child(div().size_full().pr(rail).child(items))
            .child(self.chat().bar.element(self.chat_size, running))
            .child(reader.settle(
                chat.messages.last().unwrap().id.clone(),
                running,
                self.motion,
                ws.loading.contains(&chat.id) && ws.store.is_light(&chat.id),
            ));
        root.child(gpui_kit::base::ElementExt::contain_text_selection(
            surface,
            "transcript-selection",
        ))
        .when(reader.showing_jump(), |d| {
            let column = column.width;
            let face = zoom_px(32.);
            let hit = if touch_controls() {
                control_px(44.).max(face)
            } else {
                face
            };
            let margin = (hit - face) / 2.;
            let arrow = if running { p.accent_strong } else { p.sub };
            d.child(
                center()
                    .id("jump-tail")
                    .role(gpui_kit::Role::Button)
                    .aria_label("Jump to latest")
                    .tab_index(0)
                    .focus_visible(crate::controls::focus_ring)
                    .cursor_pointer()
                    .absolute()
                    .left((px((available - column) / 2.) - margin).max(px(0.)))
                    .bottom((zoom_px(8.) - margin).max(px(0.)))
                    .size(hit)
                    .rounded_full()
                    .when_some(ws.inspect.as_ref(), |d, probe| {
                        d.child(probe.bounds("jump-tail".into()))
                    })
                    .tooltip(|w, cx| Tooltip::new("Jump to latest").build(w, cx))
                    .child(
                        center()
                            .id("jump-glyph")
                            .size(face)
                            .bg(rgb(p.fill))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(p.strong))
                            .shadow_md()
                            .hover(move |d| d.bg(rgb(p.strong)))
                            .active(move |d| d.bg(rgba(p.active)))
                            .child(icon("arrow-down", 16., arrow)),
                    )
                    .on_click(cx.listener(|s, event: &ClickEvent, w, cx| {
                        cx.stop_propagation();
                        s.stop_scroll();
                        s.refresh_rows(true);
                        if matches!(event, ClickEvent::Keyboard(_)) {
                            s.compose.update(cx, |d, cx| d.focus(w, cx));
                        }
                        cx.notify();
                    })),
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
        column: Option<Column>,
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
        let user = message.role == Role::User;
        let inset = if compact { 14. } else { 18. };
        let mut top = if user { 14. } else { inset };
        let mut bottom = if user { 6. } else { inset };
        if index == 0 {
            top += column.map_or(4., |c| c.top);
        }
        if index + 1 == chat.messages.len() {
            if !user && !message.running() && Self::short_desktop(w) {
                bottom = 3.;
            } else {
                bottom += if compact { 4. } else { 8. };
            }
        }
        let mut body = col()
            .when_some(column, |d, column| d.w(px(column.width)))
            .when(column.is_none(), |d| d.w_full().px(zoom_px(16.)))
            .min_w_0()
            .pt(zoom_px(top))
            .pb(zoom_px(bottom));
        body = body.children(ws.calendar.divider(chat, index, ws.inspect.as_ref()));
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
        center().w_full().child(body).when(column.is_some(), |d| {
            d.relative()
                .child(self.chat().reader.marks.message(id))
                .when_some(ws.inspect.as_ref(), |d, probe| {
                    d.child(probe.bounds(format!("reading-row-{index}").into()))
                })
        })
    }
    fn bubble(
        &self,
        id: &str,
        turn: Turn<'_>,
        text: String,
        images: &[Value],
        cx: &Context<Self>,
    ) -> Div {
        let mut body = col()
            .w(relative(if turn.compact { 0.92 } else { 0.86 }))
            .when(!turn.compact, |d| d.max_w(chat_px(680.)))
            .items_end()
            .min_w_0()
            .gap(zoom_px(8.));
        if !images.is_empty() {
            body = body.child(self.image_strip(images, None, cx));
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
                .min_w_0()
                .max_w_full()
                .when_some(self.ws().inspect.as_ref(), |d, probe| {
                    d.relative()
                        .child(probe.bounds(format!("reading-bubble-{}", turn.index).into()))
                })
                .child(
                    SelectableText::new(format!("prompt-{id}"), text)
                        .document_order(turn.index as u64)
                        .selection_color(rgba(token_rgba("selection")).into()),
                );
            body = body.child(bubble);
        }
        row().w_full().justify_end().child(body)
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
            let mut bubble = col()
                .group("human-message")
                .w_full()
                .gap(zoom_px(4.))
                .child(self.bubble(&m.id, turn, text, m.list("images"), cx));
            if ws.active == turn.chat.id && studio_revisions::human(m) && !ws.worker(cx) {
                let id = m.id.clone();
                let disabled = !ws.can_revise(turn.chat);
                bubble = bubble.child(
                    row().w_full().justify_end().child(
                        self.history_action(
                            format!("rewind-{}", m.id),
                            "Rewind here",
                            "rewind",
                            disabled,
                            cx,
                            move |s, w, cx| s.rewind_here(&id, w, cx),
                        )
                        .when(!touch_controls(), |d| {
                            let opacity = if disabled { 0.5 } else { 1. };
                            d.opacity(0.)
                                .group_hover("human-message", move |d| d.opacity(opacity))
                                .focus_visible(|d| crate::controls::focus_ring(d.opacity(1.)))
                        }),
                    ),
                );
            }
            return bubble;
        }
        let sent = ws.calendar.message_time(&m.created_at);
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
        let short_footer = Self::short_desktop(w) && !message.running();
        let style = crate::history::Style {
            compact,
            short_footer,
            size: self.chat_size,
            motion: self.motion,
        };
        let mut reply = ws.work.history.update(cx, |h, cx| {
            if message.running() {
                h.writing(&chat.id, &message.id, ws.forms.writing(message));
                h.reservation(&chat.id, &message.id, self.reservation_wait(&chat.id, cx));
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
        let pages = w.use_keyed_state(
            gpui_kit::SharedString::from(format!("reply-pages-{}-{}", chat.id, message.id)),
            cx,
            |_, _| domain::content::PageIndex::default(),
        );
        let mut delivery =
            Some(pages.update(cx, |indexer, _| indexer.delivery(&chat.messages[index])));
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
                    turn,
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
                .w_full()
                .min_h(control_px(if compact { 26. } else { 28. }))
                .min_w_0()
                .gap(zoom_px(8.))
                .when_some(ws.inspect.as_ref(), |d, probe| {
                    d.relative()
                        .child(probe.bounds(format!("reading-header-{index}").into()))
                })
                .child(title(name.clone(), 13., p.txt).min_w_0().truncate())
                .child(label(time, 11., p.dim).flex_none());
            if last && message.running() {
                let wait = ws
                    .capacity
                    .view
                    .read(cx)
                    .wait_label(&chat.id, reply.wait_call);
                head = head.child(Live::read(message, wait).draw(self.motion, &key));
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
            let awaiting_activity = last
                && (message.blocks.is_empty()
                    || (i > 0 && part.rows.is_empty() && part.sent.is_none()));
            for (item_index, item) in part.rows.into_iter().enumerate() {
                match item {
                    crate::history::Row::View(d) => {
                        details = details.child(d.when(chat.id == ws.active, |r| {
                            r.relative().child(
                                self.chat()
                                    .reader
                                    .marks
                                    .part(format!("detail-{key}-{item_index}")),
                            )
                        }))
                    }
                    crate::history::Row::Progress { index, text } => {
                        details = details.children(self.message_parts(
                            chat,
                            turn.index,
                            domain::content::progress(&text, message.running()),
                            &format!("progress:{index}"),
                            compact,
                            cx,
                        ));
                    }
                    crate::history::Row::Reservation => {
                        details = details.children(self.reservation_card(&chat.id, cx));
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
                    turn.index,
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
                let show_waiting =
                    message.running() && awaiting_activity && rows.is_empty() && forms.is_empty();
                details = details
                    .children(self.message_parts(chat, turn.index, rows, "answer", compact, cx))
                    .when(show_waiting, |d| {
                        d.child(
                            waiting_dots(key.clone(), self.motion)
                                .when_some(ws.inspect.as_ref(), |d, probe| {
                                    d.relative().child(probe.bounds("reply-waiting".into()))
                                }),
                        )
                    })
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

                if message.running() {
                    details = details.children(self.reservation_tail(
                        &chat.id,
                        reply.has_reservation,
                        cx,
                    ));
                }
                details = details.child(
                    self.reply_footer(turn, &mut reply, short_footer, w, cx)
                        .mt(zoom_px(if short_footer { -5. } else { 4. }))
                        .when(chat.id == ws.active, |d| {
                            d.relative()
                                .child(self.chat().reader.marks.part(format!("footer-{key}")))
                        }),
                );
                if !short_footer && !message.running() && chat.id == ws.active && !ws.worker(cx) {
                    details =
                        details.child(self.reply_actions(chat, message, None, cx).mt(-zoom_px(2.)));
                }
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
        short: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let Turn { chat, message, .. } = turn;
        let p = palette();
        let mut controls = row()
            .min_w_0()
            .w_full()
            .flex_wrap()
            .group("reply-controls")
            .gap_x(zoom_px(if short { 3. } else { 6. }))
            .gap_y(zoom_px(2.));
        let mut shortcut = None;
        let requests = self.expand_interviews(&chat.id, message, cx);
        let expanded = reply.usage_open;
        if message.running() {
            // Only Live::read knows whether this turn is waiting. An
            // expandable form may stay open while the agent works or rests.
            controls = controls.child(reply_clock(message, cx)).children(requests);
            if let Some((until, next)) = rest_summary(message) {
                let clock = crate::history::resting(Some(until), millis() as i64);
                let mut rest = col()
                    .min_w_0()
                    .gap(zoom_px(4.))
                    .child(notice_line("moon", clock));
                if let Some(next) = next {
                    rest = rest.child(
                        label(next.to_string(), 12., p.sub)
                            .min_w_0()
                            .ml(zoom_px(19.)),
                    );
                }
                controls = controls.child(rest);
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
            let limits = self
                .ws()
                .reports
                .as_ref()
                .zip(message.run_id.as_ref())
                .map(|(r, id)| studio_usage::limit_totals(r.estimates.run(id)))
                .unwrap_or_default();
            let mut description = format!("{elapsed}, {total}");
            let side = crate::history::reply_button_side(short);
            let icon_only = short && w.fully_visible_bounds().size.width < ui_px(315.);
            let mut summary = row()
                .flex_wrap()
                .min_w_0()
                .gap_x(zoom_px(10.))
                .gap_y(zoom_px(4.))
                .when(!icon_only, |d| {
                    d.child(label(elapsed, 11., if expanded { p.txt } else { p.muted }))
                })
                .when(!short, |d| d.child(label(total, 11., p.dim)));
            for limit in limits.into_iter().filter(|l| l.percent > 0.) {
                let text = format!("{} {}", limit.label, limit.value());
                description.push_str(", ");
                description.push_str(&text);
                if short {
                    continue;
                }
                let title = limit.title().map_or_else(
                    || limit.name(true),
                    |extra| format!("{} · {extra}", limit.name(true)),
                );
                summary = summary.child(
                    label(text, 11., p.dim)
                        .id(SharedString::from(limit.key()))
                        .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx)),
                );
            }
            let id = chat.id.clone();
            let msg = message.id.clone();
            let tip = short.then(|| format!("Reply time, usage and cost\n{description}"));
            controls = controls.child(
                self.action(
                    format!("time-{msg}"),
                    "Reply time, usage and cost",
                    cx,
                    move |s, _, cx| {
                        s.ws()
                            .work
                            .history
                            .update(cx, |v, cx| v.toggle_usage(&id, &msg, cx));
                    },
                )
                .aria_description(description)
                .aria_expanded(expanded)
                .when_some(tip, |d, tip| {
                    d.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                })
                .min_h(side)
                .gap(zoom_px(6.))
                .when(!icon_only, |d| {
                    d.ml(-zoom_px(6.))
                        .pl(zoom_px(6.))
                        .pr(zoom_px(8.))
                        .py(zoom_px(3.))
                })
                .when(icon_only, |d| d.w(side).justify_center())
                .when(expanded, |d| d.bg(rgba(p.hover)))
                .child(icon(
                    if short {
                        "clock"
                    } else if expanded {
                        "chevron-up"
                    } else {
                        "chevron-down"
                    },
                    13.,
                    p.dim,
                ))
                .max_w_full()
                .when(!icon_only, |d| d.child(summary)),
            );
            let id = chat.id.clone();
            let msg = message.id.clone();
            shortcut = Some(
                self.symbol(
                    format!("time-report-{msg}"),
                    "Time report",
                    "chart-no-axes-gantt",
                    cx,
                    move |s, w, cx| s.show_times(&id, Some(msg.clone()), w, cx),
                )
                .size(side)
                .when(!short && !touch_controls(), |d| {
                    d.opacity(0.)
                        .group_hover("reply-controls", |d| d.opacity(1.))
                        .focus_visible(|d| crate::controls::focus_ring(d.opacity(1.)))
                }),
            );
        }
        controls = controls
            .children(std::mem::take(&mut reply.toggles))
            .children(shortcut);
        if short && chat.id == self.ws().active && !self.ws().worker(cx) {
            controls = self.reply_actions(chat, message, Some(controls), cx);
        }
        let mut result = col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(5.))
            .child(controls)
            .children(reply.panel.take());
        if expanded {
            result = result.child(self.reply_usage(turn, reply, cx));
        }
        result
    }
    fn reply_usage(
        &self,
        turn: Turn<'_>,
        reply: &crate::history::Reply,
        cx: &Context<Self>,
    ) -> Div {
        let missing = reply.missing_times;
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
        let row_entry = |index: usize, name: &str, value: String| {
            row()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .gap_x(zoom_px(9.))
                .gap_y(zoom_px(3.))
                .justify_between()
                .id(("reply-metric", index))
                .role(gpui_kit::Role::Label)
                .aria_label(format!("{name} {value}"))
                .child(label(name.to_owned(), 12., p.muted).min_w_0())
                .child(label(value, 12., p.sub).min_w_0())
        };
        let mut entry =
            |name: &str, value: String| entries.push(row_entry(entries.len(), name, value));
        if !message.string("executionLabel").is_empty() {
            entry("Account", message.string("executionLabel").to_owned());
        }
        entry(
            "Total AI time",
            reply
                .duration_ms
                .map(|ms| {
                    let prefix = if missing > 0 { "≥ " } else { "" };
                    format!("{prefix}{}", studio_usage::format_reply_time(ms))
                })
                .unwrap_or_else(|| "Not recorded".to_string()),
        );
        if missing != 0 {
            entry("Times unavailable", missing.to_string());
        }
        let provider = message.settings.as_ref().unwrap_or(&chat.settings).provider;
        let usage = message.get("usage");
        let session = usage["scope"] == "session";
        let cumulative = provider == Provider::Claude
            && usage["scope"] != "reply"
            && usage["costUsd"].is_number();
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
        // This is the figure for this reply only. The separate Chat spend
        // card groups all replies, including other accounts and periods.
        if let Some(reports) = &self.ws().reports
            && let Some(run) = message.run_id.as_deref()
        {
            let mut limits = studio_usage::limit_totals(reports.estimates.run(run));
            limits.retain(|limit| limit.percent > 0.);
            let several = limits
                .windows(2)
                .any(|pair| pair[0].account != pair[1].account);
            for limit in limits {
                let metric = row_entry(entries.len(), &limit.name(several), limit.value());
                entries.push(metric.when_some(limit.title(), |d, text| {
                    d.aria_description(text.clone())
                        .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                }));
            }
        }
        let changes = self.reply_account_changes(&chat.id, message, cx);
        let breakdown = ready.and_then(Result::ok).map(|receipt| {
            let id = chat.id.clone();
            let msg = message.id.clone();
            let open = self.action(
                format!("reply-report-{msg}"),
                "Open report",
                cx,
                move |s, w, cx| s.show_times(&id, Some(msg.clone()), w, cx),
            );
            crate::reports::reply_breakdown(&receipt.time, turn.compact, open)
        });
        col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(6.))
            .children(breakdown)
            .child(
                body.children(entries)
                    .when(session || cumulative, |d| {
                        let note = "Chat total so far. This is not an additional charge.";
                        d.child(
                            label(note, 11., p.muted)
                                .id("cumulative")
                                .role(gpui_kit::Role::Label)
                                .aria_label(note),
                        )
                    })
                    .children(changes)
                    .id(SharedString::from(format!("reply-usage-{}", message.id)))
                    .role(gpui_kit::Role::Group)
                    .aria_label("Reply usage and spend"),
            )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn running_clock_keeps_seconds_for_long_sessions_and_handles_clock_skew() {
        use super::elapsed_label;
        let elapsed = |ms: u64| elapsed_label(Some(1234), ms + 1234);
        assert_eq!(elapsed(59_999), "59s elapsed");
        assert_eq!(elapsed(60_000), "1m 0s elapsed");
        assert_eq!(elapsed(3_600_000), "1h 0m 0s elapsed");
        assert_eq!(elapsed(90_065_123), "25h 1m 5s elapsed");
        assert_eq!(elapsed_label(Some(1), 0), "0s elapsed");
        assert_eq!(elapsed_label(None, 0), "Elapsed time unavailable");
    }

    #[test]
    fn reading_column_insets_follow_the_viewport_and_the_open_panel() {
        use super::Column;
        assert_eq!(Column::measure(390., 390., false, true).width, 358.);
        assert_eq!(Column::measure(600., 900., false, false).width, 544.);
        assert_eq!(Column::measure(600., 1180., false, false).width, 520.);
        assert_eq!(Column::measure(600., 1180., true, false).width, 552.);
        assert_eq!(Column::measure(2., 1180., true, true).width, 1.);
    }

    #[test]
    fn rest_summary_is_a_fallback_for_a_missing_top_level_activity_only() {
        use super::{Message, rest_summary};
        use serde_json::json;
        use std::sync::Arc;
        use studio_domain::{Role, Status};
        let mut m = Message::user(String::new(), 0);
        m.role = Role::Assistant;
        m.status = Status::Running;
        m.extra.insert(
            "resting".into(),
            json!({"revision":2, "until":30, "upNext":"Read the report."}),
        );
        let expected = Some((30, Some("Read the report.")));
        assert_eq!(rest_summary(&m), expected);
        for (until, parent) in [(30, Some("child")), (20, None), (30, None)] {
            m.blocks.push(Arc::new(
                serde_json::from_value(json!({
                    "type":"activity","text":"Rest","tool":{"name":"Rest","operation":"rest",
                    "parentId":parent,"status":"running","until":until}
                }))
                .unwrap(),
            ));
            assert_eq!(
                rest_summary(&m),
                if parent.is_some() || until == 20 {
                    expected
                } else {
                    None
                }
            );
        }
        m.status = Status::Complete;
        m.blocks.clear();
        assert!(rest_summary(&m).is_none());
    }

    #[test]
    fn heading_observes_latest_compaction_and_actual_waits_only() {
        use super::{Live, Message};
        use crate::capacity::WaitLabel;
        use serde_json::json;
        let mut m = Message::user(String::new(), 0);
        m.extra.insert(
            "questions".into(),
            json!([{"status":"pending","nonblocking":true}]),
        );
        m.extra.insert(
            "compactions".into(),
            json!([{"status":"running"},{"status":"done"}]),
        );
        assert_eq!(Live::read(&m, None), Live::Respond);
        m.extra.insert("compact".into(), json!(true));
        assert_eq!(Live::read(&m, None), Live::Compact);
        m.extra.insert("backgroundWait".into(), json!(50));
        assert_eq!(Live::read(&m, None), Live::Background);
        m.extra.insert("resting".into(), json!({"until":1000}));
        assert_eq!(Live::read(&m, None), Live::Rest);
        assert_eq!(
            Live::read(&m, Some(WaitLabel::Arriving("On train"))),
            Live::Arriving("On train")
        );
        let hold = WaitLabel::Holding {
            heading: "Measurement",
            ready: false,
        };
        assert_eq!(
            Live::read(&m, Some(hold)),
            Live::Holding("Measurement", false)
        );
        m.extra
            .insert("elicitations".into(), json!([{"status":"pending"}]));
        assert_eq!(Live::read(&m, Some(hold)), Live::Answer);
    }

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
