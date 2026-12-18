use super::*;
use gpui_kit::base::{SelectableText, TextView, TextViewMotion};
impl Studio {
    pub fn messages(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let c = self.chat();
        let host = col()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden();
        if c.turns.is_empty() {
            return host.items_center().justify_center().child(appear(
                col()
                    .items_center()
                    .gap(px(12.))
                    .child(mark(44., self.accent))
                    .child(title("New conversation", 22., TXT)),
                ("welcome", self.session),
                self.motion,
            ));
        }
        let entity = cx.entity();
        let feed = list(c.scroll.clone(), move |ix, _, cx| {
            entity.update(cx, |s, cx| s.message(ix, compact, cx).into_any_element())
        })
        .size_full();
        let jump = !c.scroll.is_following_tail();
        #[cfg(target_family = "wasm")]
        let bar = c.bar.element(self.chat_size, c.run.is_some());
        #[cfg(not(target_family = "wasm"))]
        let bar = base::Scrollbar::vertical(&c.scroll);
        host.child(feed)
            .child(self.scroll_input(cx))
            .child(bar)
            .when(jump, |divv| {
                divv.child(
                    center().absolute().bottom(px(3.)).left_0().right_0().child(
                        self.hit("jump", Act::Jump, cx)
                            .justify_center()
                            .size(px(34.))
                            .bg(rgb(FILL))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(STRONG))
                            .shadow_lg()
                            .child(icon("arrow-down", 16., TXT))
                            .tooltip(|w, cx| Tooltip::new("Jump to end  Ctrl+End").build(w, cx)),
                    ),
                )
            })
    }
    fn message(&self, ix: usize, compact: bool, cx: &mut Context<Self>) -> Div {
        let c = self.chat();
        let turn = &c.turns[ix];
        let run = if ix + 1 == c.turns.len() {
            c.run.as_ref()
        } else {
            None
        };
        let id = format!("{}-{ix}", self.selected);
        let acc = self.accent;
        let mut block = col()
            .when(run.is_some() && self.motion, |d| {
                d.opacity((turn.elapsed / 0.18).min(1.))
            })
            .w_full()
            .max_w(px(820.))
            .px(px(5.))
            .pt(px(23.))
            .pb(px(14.));
        let question = div()
            .bg(rgb(LAYER))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(18.))
            .rounded_br(px(6.))
            .px(px(15.))
            .py(px(10.))
            .text_size(px(self.chat_size))
            .line_height(px(self.chat_size * 1.56))
            .max_w(relative(0.88))
            .child(
                SelectableText::new(format!("ask-{id}"), turn.prompt.clone())
                    .document_order(ix as u64 * 2)
                    .selection_color(rgba((acc << 8) | 78).into()),
            );
        if !turn.prompt.is_empty() {
            block = block.child(row().w_full().justify_end().child(question));
        }
        let mut head = row()
            .mt(px(24.))
            .h(px(30.))
            .gap(px(9.))
            .child(face(turn.model, true))
            .child(
                title(
                    turn.recorded
                        .clone()
                        .unwrap_or_else(|| MODELS[turn.model].into()),
                    13.,
                    TXT,
                )
                .truncate(),
            )
            .child(label(
                if turn.recorded.is_some() {
                    "Transcript"
                } else if run.is_none() && turn.elapsed == 0. {
                    "Snapshot"
                } else {
                    "Local query"
                },
                11.5,
                DIM,
            ));
        if run.is_some() {
            head = head
                .child(fill_space())
                .child(spinning(self.motion, acc))
                .child(title("Responding", 11.5, acc));
        } else if turn.stopped {
            head = head.child(fill_space()).child(label("Stopped", 12., MUTED));
        }
        block = block.child(head);
        let mut result = col()
            .w_full()
            .pl(px(if compact { 4. } else { 38. }))
            .min_w_0()
            .pt(px(5.))
            .gap(px(9.));
        let show_history = (turn.opened & 1 != 0) ^ run.is_some();
        let history = self
            .hit(("work", ix), Act::Expand(ix, 1), cx)
            .h(px(25.))
            .gap(px(7.))
            .pr(px(5.))
            .child(icon("terminal", 14., MUTED))
            .child(label("Work history", 12., MUTED))
            .child(label(
                if turn.stopped {
                    "Stopped".into()
                } else {
                    let n = run.map_or(3, |r| r.stage);
                    format!("{n} step{}", if n == 1 { "" } else { "s" })
                },
                11.,
                DIM,
            ))
            .child(icon(
                if show_history {
                    "chevron-up"
                } else {
                    "chevron-down"
                },
                12.,
                MUTED,
            ));
        result = result.child(row().child(history));
        if show_history {
            let mut progress = col()
                .gap(px(4.))
                .pl(px(11.))
                .ml(px(5.))
                .my(px(3.))
                .border_l_1()
                .border_color(rgb(STRONG));
            for (j, label_text) in turn.steps.iter().enumerate() {
                let stage = run.map_or(3, |r| r.stage);
                if j > stage {
                    continue;
                }
                if label_text.is_empty() {
                    continue;
                }
                let current = j == stage;
                let mut line = row().h(px(24.)).gap(px(8.));
                line = if current {
                    line.child(spinning(self.motion, acc))
                } else {
                    line.child(icon(
                        ["file-search", "folder-tree", "circle-check"][j],
                        14.,
                        MUTED,
                    ))
                };
                progress = progress.child(appear(
                    line.child(label(
                        label_text.clone(),
                        12.5,
                        if current { acc } else { SUB },
                    )),
                    format!("stage-{id}-{j}"),
                    self.motion && run.is_some(),
                ));
            }
            result = result.child(appear(progress, format!("history-{id}"), self.motion));
        }
        if !turn.reply.is_empty() {
            let motion = if self.motion {
                TextViewMotion::default()
                    .with_stream_fade(Duration::from_millis(195))
                    .with_stream_fade_stagger(Duration::from_millis(12))
            } else {
                TextViewMotion::default()
            };
            let content = TextView::markdown(format!("reply-{id}"), turn.reply.clone())
                .style(rich(acc, compact))
                .motion(motion)
                .selectable(true)
                .scrollable(false)
                .on_link_click(|_, _, _, _| {})
                .image_source(|_| ImageSource::from("icons/file.svg"))
                .code_block_actions(|b, _, _| {
                    let code = b.code();
                    center()
                        .id("copy-source")
                        .size(px(25.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgba(FAINT)))
                        .child(icon("copy", 13., MUTED))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()))
                        })
                });
            result = result.child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(self.chat_size))
                    .line_height(px(self.chat_size * 1.65))
                    .text_color(rgb(PROSE))
                    .child(content),
            );
        }
        if turn.page {
            let card = self
                .hit(("artifact", ix), Act::ShowPage(ix), cx)
                .mt(px(5.))
                .w_full()
                .max_w(px(454.))
                .gap(px(12.))
                .bg(rgb(SHEET))
                .border_1()
                .border_color(rgb(STRONG))
                .rounded(px(12.))
                .px(px(13.))
                .py(px(11.))
                .hover(|d| d.bg(rgb(LAYER)))
                .child(
                    center()
                        .size(px(36.))
                        .rounded(px(9.))
                        .bg(rgba((acc << 8) | 23))
                        .child(icon("chart-pie", 19., acc)),
                )
                .child(
                    col()
                        .gap(px(1.))
                        .min_w_0()
                        .flex_1()
                        .child(title("Language breakdown", 13., TXT).truncate())
                        .child(label("Interactive chart", 11.5, MUTED)),
                )
                .child(icon("panel-right", 16., MUTED));
            result = result.child(card);
        }
        let mut foot = row().gap(px(11.)).mt(px(4.)).flex_wrap();
        if let Some(run) = run {
            foot = foot
                .child(icon("clock", 13., MUTED))
                .child(label(format!("{:.1}s elapsed", turn.elapsed), 11.5, MUTED))
                .child(icon("list-checks", 14., MUTED))
                .child(label(format!("Plan {}/3", run.stage), 11.5, SUB));
        } else {
            for (key, glyph, text, op) in [
                ("copy", "copy", "Copy", Act::Copy(ix)),
                ("repeat", "rotate-ccw", "Replay", Act::Replay(ix)),
                ("fork-chat", "git-fork", "Fork from here", Act::Fork(ix)),
            ] {
                foot = foot.child(
                    self.hit((key, ix), op, cx)
                        .h(px(24.))
                        .gap(px(6.))
                        .px(px(3.))
                        .child(icon(glyph, 13., MUTED))
                        .child(label(text, 11.5, MUTED)),
                );
            }
            if turn.elapsed > 0. {
                foot = foot.child(label(format!("{:.1}s", turn.elapsed), 11., DIM));
            }
        }
        block = block.child(result.child(foot));
        div()
            .w_full()
            .flex()
            .justify_center()
            .px(px(if compact { 10. } else { 23. }))
            .child(block)
            .when(ix + 1 == c.turns.len(), |d| d.pb(px(11.)))
    }
}

pub fn install_highlighter(cx: &mut App) {
    base::TextViewDefaults::global(cx)
        .with_code_block_highlighter(|b| {
            let text = b.code();
            let mut highlights = vec![];
            for word in [
                "fn ",
                "u64",
                "String",
                "str",
                "usize",
                "rust_bytes",
                "iter",
                "sum",
                "filter",
                "map",
            ] {
                let color = if word.starts_with("fn") || word == "u64" || word == "String" {
                    PURPLE
                } else {
                    BLUE
                };
                for (offset, _) in text.match_indices(word) {
                    highlights.push((
                        offset..offset + word.len(),
                        HighlightStyle {
                            color: Some(rgb(color).into()),
                            ..Default::default()
                        },
                    ));
                }
            }
            highlights.sort_by_key(|(range, _)| range.start);
            highlights
        })
        .install(cx);
}
