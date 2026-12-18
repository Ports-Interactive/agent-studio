//! Keep the log as selectable groups of lines. GPUI measures only visible
//! groups. A redraw replaces the touched suffix, including its stream colors.
use super::*;
use studio_screens::LogUpdate;
use studio_usage::{DateLabels, DateStyle};

// This is a layout unit. It never cuts a line or drops text.
const LINES: usize = 32;

#[derive(Default)]
pub(super) struct Document {
    pieces: Vec<Piece>,
}

struct Piece {
    at: usize,
    text: SharedString,
    warnings: Vec<Range<usize>>,
    closed: bool,
}

impl Piece {
    fn draw(&self, i: usize) -> AnyElement {
        let line = code_px(11.5 * 1.55);
        let hints = self.warnings.iter().cloned().map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(rgb(palette().orange).into()),
                    ..Default::default()
                },
            )
        });
        let content = base::SelectableText::new(("screen-log", i), self.text.clone())
            .highlights(hints)
            .document_order(i as u64)
            .selection_color(rgba(token_rgba("selection")).into());
        div()
            .w_full()
            .min_w_0()
            .min_h(line)
            .text_size(code_px(11.5))
            .line_height(line)
            .font_family(code_font())
            .font_features(code_features())
            .text_color(rgb(palette().txt))
            .child(content)
            .into_any_element()
    }
}

#[derive(Default)]
struct Builder {
    at: usize,
    text: String,
    warnings: Vec<Range<usize>>,
    lines: usize,
}

impl Builder {
    fn prefix(old: &Piece, until: usize) -> Self {
        let end = until - old.at;
        let text = old.text[..end].to_owned();
        let warnings = old
            .warnings
            .iter()
            .take_while(|r| r.start < end)
            .map(|r| r.start..r.end.min(end))
            .collect();
        let lines = text.as_bytes().iter().filter(|&&c| c == b'\n').count();
        Self {
            at: old.at,
            text,
            warnings,
            lines,
        }
    }
    fn append(&mut self, stream: Stream, text: &str) {
        let from = self.text.len();
        self.text.push_str(text);
        if stream == Stream::Stderr && !text.is_empty() {
            if let Some(last) = self.warnings.last_mut()
                && last.end == from
            {
                last.end = self.text.len();
            } else {
                self.warnings.push(from..self.text.len());
            }
        }
    }
    fn finish(&mut self, closed: bool) -> Piece {
        let text = std::mem::take(&mut self.text);
        let warnings = std::mem::take(&mut self.warnings);
        let at = self.at;
        self.at += text.len() + usize::from(closed);
        self.lines = 0;
        Piece {
            at,
            text: text.into(),
            warnings,
            closed,
        }
    }
}

impl Document {
    /// Return the first changed layout unit, keeping all prior strings and
    /// measurements. LogUpdate.after is guaranteed to be a character boundary.
    pub(super) fn apply(&mut self, update: LogUpdate<'_>) -> usize {
        let first = self
            .pieces
            .partition_point(|p| p.closed && p.at + p.text.len() < update.after);
        let mut draft = self.pieces.get(first).map_or_else(
            || Builder {
                at: update.after,
                ..Default::default()
            },
            |p| Builder::prefix(p, update.after),
        );
        self.pieces.truncate(first);
        for (stream, text) in update.chunks() {
            for line in text.split_inclusive('\n') {
                let ended = line.ends_with('\n');
                draft.lines += usize::from(ended);
                if ended && draft.lines == LINES {
                    // The layout boundary supplies this one newline. Preserve
                    // every additional blank line within its text participant.
                    draft.append(stream, &line[..line.len() - 1]);
                    self.pieces.push(draft.finish(true));
                } else {
                    draft.append(stream, line);
                }
            }
        }
        if !draft.text.is_empty() {
            self.pieces.push(draft.finish(false));
        }
        first
    }

    #[cfg(test)]
    pub(super) fn text(&self) -> String {
        let mut all = String::new();
        for p in &self.pieces {
            all.push_str(&p.text);
            if p.closed {
                all.push('\n')
            }
        }
        all
    }

    #[cfg(test)]
    pub(super) fn errors(&self) -> String {
        self.pieces
            .iter()
            .flat_map(|p| p.warnings.iter().map(|r| &p.text[r.clone()]))
            .collect()
    }
}

pub(super) struct View {
    job: Option<String>,
    document: Document,
    pub started: String,
    list: ListState,
}

impl Default for View {
    fn default() -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(360.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            job: None,
            document: Document::default(),
            started: String::new(),
            list,
        }
    }
}

pub(super) fn local_time(value: &str) -> String {
    let Ok(stamp) = value.parse::<jiff::Timestamp>() else {
        return value.into();
    };
    let labels = DateLabels::default();
    let ms = stamp.as_millisecond();
    let (Some(date), Some(time)) = (
        labels.local(ms, DateStyle::NumericDate),
        labels.local(ms, DateStyle::TimeWithSeconds),
    ) else {
        return value.into();
    };
    format!("{date} {time}")
}

impl View {
    pub fn track_position(&self, model: &mut Controller) {
        if self.job.is_none() {
            return;
        }
        let remaining = if self.list.is_following_tail() {
            0.
        } else {
            f32::from(
                self.list.max_offset_for_scrollbar().y
                    + self.list.scroll_px_offset_for_scrollbar().y,
            )
        };
        model.distance_from_end(remaining);
    }

    pub fn clear(&mut self) {
        if self.job.is_some() {
            *self = Self::default();
        }
    }

    pub fn update(&mut self, model: &mut Controller) {
        let Some(panel) = model.jobs() else {
            self.clear();
            return;
        };
        if panel.selected != self.job {
            self.clear();
            self.job = panel.selected.clone();
            self.started = panel
                .shown()
                .map(|job| local_time(&job.started_at))
                .unwrap_or_default();
        }
        let follow = panel.follows_end();
        if let Some(update) = model.take_output_update() {
            let anchor = self.list.logical_scroll_top();
            let first = self.document.apply(update);
            self.list.splice(
                first..self.list.item_count(),
                self.document.pieces.len() - first,
            );
            if follow {
                self.list.set_follow_mode(FollowMode::Tail);
            } else if first <= anchor.item_ix {
                self.list.scroll_to(anchor);
            }
        }
    }

    fn key(&self, k: &str) -> bool {
        let page = self.list.viewport_bounds().size.height * 0.9;
        match k {
            "home" => self.list.scroll_to(ListOffset::default()),
            "end" => self.list.set_follow_mode(FollowMode::Tail),
            "pageup" => self.list.scroll_by(-page),
            "pagedown" => self.list.scroll_by(page),
            "up" => self.list.scroll_by(-code_px(18.)),
            "down" => self.list.scroll_by(code_px(18.)),
            _ => return false,
        }
        true
    }

    pub fn draw(&self, cx: &Context<Library>) -> Stateful<Div> {
        let p = palette();
        let owner = cx.entity();
        let items = list(self.list.clone(), move |i, _, app| {
            owner
                .read(app)
                .output
                .document
                .pieces
                .get(i)
                .map_or_else(|| div().into_any_element(), |piece| piece.draw(i))
        })
        .size_full();
        div()
            .id("screen-log-viewer")
            .role(Role::Log)
            .aria_label("Job output")
            .tab_index(0)
            .relative()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .w_full()
            .bg(rgb(p.sunken))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(10.))
            .focus_visible(|d| d.border_color(rgb(p.accent_strong)))
            .px(zoom_px(12.))
            .py(zoom_px(10.))
            .overflow_hidden()
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                if s.output.key(event.keystroke.key.as_str()) {
                    w.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(items)
            .child(base::Scrollbar::vertical(&self.list))
    }
}
