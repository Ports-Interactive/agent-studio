//! An opened patch has one immutable index, one scroll position and one
//! selection document. Only visible bands acquire GPUI text layouts. A
//! keyboard jump and a cross-page selection still use the entire patch.
use super::*;
use changes::IndexBlock;
use gpui_kit::base::VirtualListSelection;

#[derive(Default)]
struct PatchLoad {
    source: Weak<Message>,
    ticket: u64,
    data: Option<Option<Indexed>>,
}

fn raw(message: &Message, id: &str, index: usize, kind: Kind) -> Option<Indexed> {
    let edit = message.get("fileChanges")["edits"]
        .as_array()?
        .iter()
        .find(|e| e["id"] == id)?;
    let file = edit["files"].as_array()?.get(index)?;
    let hunks = file["hunks"]
        .as_array()?
        .iter()
        .map(Hunk::deserialize)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if hunks.is_empty() || !hunks.iter().all(valid) {
        return None;
    }
    Some(Indexed::new(kind, hunks))
}

struct Page {
    document: VirtualListSelection,
    scroll: ScrollHandle,
    source: Indexed,
}

impl Page {
    fn new(source: &Indexed, scroll: ScrollHandle) -> Self {
        let document = VirtualListSelection::default();
        let text = source.clone();
        document.read_rows(move |first, range, last, _| {
            if range.start.checked_sub(1) != first.parse::<usize>().ok()
                || last.parse::<usize>().ok() != Some(range.end)
            {
                return String::new();
            }
            text.copy(range)
        });
        Self {
            source: source.clone(),
            document,
            scroll,
        }
    }
}

impl View<'_, '_> {
    pub(super) fn raw_patch(&mut self, tool: &str, index: usize, kind: Kind, path: &str) -> Div {
        let id = format!("call:{tool:?}:{index}");
        let key = SharedString::from(self.scope.id(&format!("load:{id}")));
        let state = self
            .w
            .use_keyed_state(key, self.cx, |_, _| PatchLoad::default());
        let entry = state.read(self.cx);
        if entry.source.as_ptr() == Arc::as_ptr(self.message) {
            return match &entry.data {
                Some(Some(hunks)) => self.hunks(&id, path, &hunks.clone()),
                Some(None) => note(changes::UNAVAILABLE),
                None => note("Loading changes\u{2026}"),
            };
        }
        let ticket = self.history.ticket();
        state.update(self.cx, |s, _| {
            *s = PatchLoad {
                source: Arc::downgrade(self.message),
                ticket,
                data: None,
            };
        });
        let message = self.message.clone();
        let name = tool.to_owned();
        let task = self
            .cx
            .background_executor()
            .spawn(async move { raw(&message, &name, index, kind) });
        let weak = state.downgrade();
        let scope = self.scope.clone();
        self.cx
            .spawn(async move |history, cx| {
                let parsed = task.await;
                let _ = history.update(cx, |s, cx| {
                    let Some(state) = weak.upgrade() else { return };
                    if state.read(cx).ticket != ticket {
                        return;
                    }
                    state.update(cx, |current, _| current.data = Some(parsed));
                    s.resize(&scope, cx);
                    s.changed(&scope, cx);
                });
            })
            .detach();
        note("Loading changes\u{2026}")
    }

    pub(super) fn hunks(&mut self, id: &str, path: &str, source: &Indexed) -> Div {
        let page_id = SharedString::from(self.scope.id(&format!("patch-page:{id}")));
        let state = self.w.use_keyed_state(page_id, self.cx, |_, _| {
            Page::new(source, ScrollHandle::default())
        });
        if !state.read(self.cx).source.same(source) {
            state.update(self.cx, |s, _| *s = Page::new(source, s.scroll.clone()));
        }
        let page = state.read(self.cx);
        let scroll = page.scroll.clone();
        let document = page.document.clone();
        let (old_digits, new_digits, cols) = source.geometry();
        let p = palette();
        let line = code_px(11.5 * 1.7);
        let pad = zoom_px(3.);
        let panel_height = zoom_px(420.);
        let line_height = f32::from(line) as f64;
        let header_pad = f32::from(pad) as f64 * 2.;
        let height = source.height(line_height, header_pad);
        let (offset, range) = source.visible(
            -f32::from(scroll.offset().y) as f64,
            f32::from(panel_height) as f64,
            line_height,
            header_pad,
        );
        let run = TextRun {
            len: 1,
            font: Font {
                features: code_features(),
                ..font(code_font())
            },
            color: rgb(p.txt).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let unit = self
            .w
            .text_system()
            .shape_line("0".into(), code_px(11.5), &[run], None)
            .width();
        let gutter = |digits: usize| code_px(36.).max(zoom_px(16.) + unit * digits as f32);
        let widths = (gutter(old_digits), gutter(new_digits));
        // Keep horizontal travel stable even if the longest line is skipped.
        // Visible lines can exceed the estimate (e.g. a fallback font).
        let width = widths.0 + widths.1 + unit * cols as f32 + zoom_px(16.);
        let mut rows = col()
            .min_w_full()
            .w_auto()
            .h(px(height as f32))
            .flex_none()
            .pt(px(offset as f32))
            .whitespace_nowrap()
            .font_family(code_font())
            .font_features(code_features())
            .text_size(code_px(11.5))
            .line_height(line)
            .text_color(rgb(token("code-text")))
            .child(div().w(width).h(px(0.)).flex_none());
        for i in range {
            let block = &source.blocks()[i];
            let row = if block.heading {
                div()
                    .bg(rgba(token_rgba("diff-hunk-bg")))
                    .text_color(rgb(token("diff-hunk-text")))
                    .px(zoom_px(10.))
                    .py(pad)
                    .flex_none()
                    .h(line + pad * 2.)
                    .child(SelectableText::new(
                        ("patch-heading", i),
                        source.heading(block),
                    ))
            } else {
                let text = &source[block.hunk].lines[block.rows.clone()];
                draw_rows(i, block, text, widths, line)
            };
            let row = row
                .relative()
                .when(i == 0, |r| {
                    r.children(self.history.mark(&self.scope, "DiffFirst"))
                })
                .when(i + 1 == source.blocks().len(), |r| {
                    r.children(self.history.mark(&self.scope, "DiffLast"))
                });
            rows = rows.child(document.row(i, i.to_string(), row));
        }
        scroll_area(
            SharedString::from(self.scope.id(&format!("diff:{id}"))),
            format!("Diff for {path}"),
            rows,
            Some(panel_height),
            scroll,
            Role::Region,
            self.history.reading(&self.scope),
        )
        .relative()
        .children(self.history.mark(&self.scope, "DiffPage"))
        .bg(rgb(token("code-bg")))
        .border_t_1()
        .border_color(rgb(p.line))
    }
}

fn draw_rows(
    index: usize,
    block: &IndexBlock,
    lines: &[String],
    widths: (Pixels, Pixels),
    line: Pixels,
) -> Div {
    use std::fmt::Write;
    let mut old = block.old;
    let mut new = block.new;
    let mut old_numbers = String::new();
    let mut new_numbers = String::new();
    let mut source = String::new();
    let mut spans = Vec::new();
    let mut bands = Vec::new();
    for (n, text) in lines.iter().enumerate() {
        if n > 0 {
            old_numbers.push('\n');
            new_numbers.push('\n');
            source.push('\n');
        }
        let sign = text.as_bytes().first().copied().unwrap_or_default();
        if matches!(sign, b'-' | b' ') {
            let _ = write!(old_numbers, "{old}");
            old = old.saturating_add(1);
        }
        if matches!(sign, b'+' | b' ') {
            let _ = write!(new_numbers, "{new}");
            new = new.saturating_add(1);
        }
        let start = source.len();
        source.push_str(text);
        if sign == b'+' || sign == b'-' {
            let add = sign == b'+';
            spans.push((
                start..source.len(),
                HighlightStyle {
                    color: Some(
                        rgb(token(if add {
                            "diff-add-text"
                        } else {
                            "diff-remove-text"
                        }))
                        .into(),
                    ),
                    ..Default::default()
                },
            ));
            if let Some((_, end, positive)) = bands.last_mut()
                && *end == n
                && *positive == add
            {
                *end = n + 1;
            } else {
                bands.push((n, n + 1, add));
            }
        }
    }
    let mut content = row()
        .relative()
        .items_start()
        .min_w_full()
        .w_auto()
        .flex_none()
        .h(line * lines.len() as f32);
    for (top, end, add) in bands {
        content = content.child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(line * top as f32)
                .h(line * (end - top) as f32)
                .bg(rgba(token_rgba(if add {
                    "diff-add-bg"
                } else {
                    "diff-remove-bg"
                }))),
        );
    }
    let gutter = |value: String, width: Pixels| {
        div()
            .flex_none()
            .w(width)
            .text_right()
            .text_color(rgb(palette().dim))
            .px(zoom_px(8.))
            .child(value)
    };
    content
        .child(gutter(old_numbers, widths.0))
        .child(gutter(new_numbers, widths.1))
        .child(
            div()
                .flex_none()
                .px(zoom_px(8.))
                .child(SelectableText::new(("hunk", index), source).highlights(spans)),
        )
}
