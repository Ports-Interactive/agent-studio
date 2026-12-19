//! A source view is literal selectable text, never nested Markdown. Index
//! each revision once, and shape only the visible rows plus the widest one.
use super::*;
use crate::prose::SourceSyntax;
use gpui_kit::base::{ElementExt as _, Scrollbar, SelectableText, VirtualListSelection};
use std::{ops::Range, sync::Arc};
use unicode_width::UnicodeWidthStr;

#[cfg(target_family = "wasm")]
mod worker;

// CSS tab-size: 2. Every tab ends on an even column. Keep the raw byte
// offsets for highlighting and copying, including a click in the middle
// of a double-space stop. Plain rows don't allocate any offset metadata.
struct DisplayLine {
    text: Arc<str>,
    wide_tabs: Vec<usize>,
}

impl DisplayLine {
    fn new(raw: &str, whole: Option<&Arc<str>>) -> Self {
        let mut wide_tabs = Vec::new();
        let text = if raw.contains('\t') {
            let mut output = String::with_capacity(raw.len());
            let mut byte = 0;
            for part in raw.split_inclusive('\t') {
                if let Some(prefix) = part.strip_suffix('\t') {
                    output.push_str(prefix);
                    output.push(' ');
                    if prefix.width().is_multiple_of(2) {
                        wide_tabs.push(byte + prefix.len());
                        output.push(' ');
                    }
                } else {
                    output.push_str(part);
                }
                byte += part.len();
            }
            Arc::from(output)
        } else {
            whole
                .filter(|all| all.len() == raw.len())
                .cloned()
                .unwrap_or_else(|| Arc::from(raw))
        };
        Self { text, wide_tabs }
    }

    fn shown(&self, byte: usize) -> usize {
        byte + self.wide_tabs.partition_point(|tab| *tab < byte)
    }
    fn original(&self, shown: usize, start: bool) -> usize {
        let mut offset = shown;
        for &tab in &self.wide_tabs {
            if offset <= tab || (!start && offset == tab + 1) {
                break;
            }
            offset -= 1;
        }
        offset
    }
}

struct Lines {
    text: Arc<str>,
    syntax: SourceSyntax,
    worker: bool,
    offsets: Vec<usize>,
    widest: usize,
    sample: DisplayLine,
}

impl Lines {
    fn index(text: Arc<str>, language: &str) -> Self {
        let parts = SourceSyntax::index(&text, language);
        Self::ready(text, parts, false)
    }

    fn ready(
        text: Arc<str>,
        (syntax, offsets, widest): (SourceSyntax, Vec<usize>, usize),
        worker: bool,
    ) -> Self {
        // GPUI measures this row every layout, even when it is far off
        // screen. A one-line minified page already has a shared allocation.
        let whole = &text[offsets[widest]..offsets[widest + 1]];
        let line = whole.strip_suffix('\n').unwrap_or(whole);
        let content = line.strip_suffix('\r').unwrap_or(line);
        let sample = DisplayLine::new(content, Some(&text));

        Self {
            text,
            syntax,
            worker,
            offsets,
            widest,
            sample,
        }
    }
    fn len(&self) -> usize {
        self.offsets.len() - 1
    }
    fn range(&self, i: usize) -> Range<usize> {
        let start = self.offsets[i];
        let original = &self.text[start..self.offsets[i + 1]];
        let line = original.strip_suffix('\n').unwrap_or(original);
        let content = line.strip_suffix('\r').unwrap_or(line);
        start..start + content.len()
    }
    fn offset(&self, (row, byte): (usize, usize), start: bool) -> Option<usize> {
        if row >= self.len() {
            return None;
        }
        let range = self.range(row);
        let raw = &self.text[range.clone()];
        let index = if row == self.widest {
            self.sample.original(byte, start)
        } else if raw.contains('\t') {
            DisplayLine::new(raw, None).original(byte, start)
        } else {
            byte
        };
        raw.is_char_boundary(index).then(|| range.start + index)
    }
    fn selected(&self, range: Range<(usize, usize)>) -> Option<&str> {
        if range.is_empty() {
            return None;
        }
        let from = self.offset(range.start, true)?;
        let until = self.offset(range.end, false)?;
        self.text.get(from..until)
    }
}

// A column count is only a predictor. A proportional code font, a
// ligature or a fallback font may make another line wider. Keep the
// widest measured run for this font and revision, never just the viewport.
type Face = (SharedString, gpui::FontFeatures, Pixels);
#[derive(Default)]
struct Extent {
    face: Option<Face>,
    width: Pixels,
}
impl Extent {
    fn font(&mut self, next: Face) {
        if self.face.as_ref() != Some(&next) {
            self.face = Some(next);
            self.width = px(0.);
        }
    }
    fn observe(&mut self, width: Pixels) -> bool {
        let width = width.ceil();
        if width <= self.width {
            return false;
        }
        self.width = width;
        true
    }
}

struct Indexed {
    lines: Rc<Lines>,
    selection: VirtualListSelection,
    extent: Rc<RefCell<Extent>>,
}

impl Indexed {
    fn new(lines: Lines) -> Self {
        let lines = Rc::new(lines);
        let selection = VirtualListSelection::default();
        // A selection left open during a streamed replacement must never
        // retain or copy the previous revision after the pane retires it.
        let reader = Rc::downgrade(&lines);
        selection.read_slice(move |range| {
            reader
                .upgrade()
                .and_then(|lines| lines.selected(range).map(str::to_owned))
                .unwrap_or_default()
        });
        Self {
            lines,
            selection,
            extent: Default::default(),
        }
    }
    fn draw(&self, i: usize) -> AnyElement {
        let range = self.lines.range(i);
        let mounted;
        let source = if i == self.lines.widest {
            &self.lines.sample
        } else {
            mounted = DisplayLine::new(&self.lines.text[range.clone()], None);
            &mounted
        };
        let mut spans = self.lines.syntax.visible(range);
        if !source.wide_tabs.is_empty() {
            for (span, _) in &mut spans {
                *span = source.shown(span.start)..source.shown(span.end);
            }
        }
        let line = code_px(12.5 * 1.65);
        let text = SelectableText::new(("artifact-line", i), source.text.clone())
            .highlights(spans)
            .document_order(i as u64)
            .selection_color(rgba(token_rgba("selection")).into());
        let content = div()
            .flex_none()
            .h(line)
            .whitespace_nowrap()
            .font_family(code_font())
            .font_features(code_features())
            .text_size(code_px(12.5))
            .line_height(line)
            .text_color(rgb(token("code-text")))
            .child(text);
        let measured = self.extent.clone();
        let minimum = measured.borrow().width;
        let row = div()
            .flex()
            .min_w(minimum)
            .child(content)
            .on_children_prepainted(move |bounds, w, _| {
                if let Some(text) = bounds.first()
                    && measured.borrow_mut().observe(text.size.width)
                {
                    w.request_animation_frame();
                }
            });
        self.selection.row(i, i.to_string(), row).into_any_element()
    }
}

// A modal obscures any other pane, so at most one source can be visible.
// The previous paint's pending request is canceled as soon as its pane
// stops rendering. The completed index still belongs to its own revision.
#[derive(Clone, Default)]
pub(super) struct Reader(Rc<RefCell<Option<Reading>>>);
struct Reading {
    painted: Rc<std::cell::Cell<bool>>,
    _task: gpui::Task<()>,
}
impl Reader {
    pub(super) fn finish(&self) {
        let mut active = self.0.borrow_mut();
        if active
            .as_ref()
            .is_some_and(|job| !job.painted.replace(false))
        {
            active.take();
        }
    }
}

struct Entry {
    pending: std::rc::Weak<std::cell::Cell<bool>>,
    source: Arc<str>,
    language: String,
    index: Option<Rc<Indexed>>,
}

#[derive(Clone, Default)]
pub(super) struct Source {
    list: UniformListScrollHandle,
    entry: Rc<RefCell<Option<Entry>>>,
}

impl Source {
    pub(super) fn retire(&self) {
        self.entry.take();
    }
    pub(super) fn report(&self, w: &Window, cx: &App) -> Option<Value> {
        let held = self.entry.borrow();
        let index = held.as_ref()?.index.as_ref()?;
        let scroll = self.list.0.borrow().base_handle.clone();
        let offset = scroll.offset();
        let max = scroll.max_offset();
        let runs = index
            .selection
            .visible_runs(w, cx)
            .into_iter()
            .map(|(row, bounds)| {
                (
                    row,
                    f32::from(bounds.left()),
                    f32::from(bounds.top()),
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                )
            })
            .collect::<Vec<_>>();
        Some(json!({
            "worker":index.lines.worker,"rows":index.lines.len(),"x":f32::from(-offset.x),"y":f32::from(-offset.y),
            "maxX":f32::from(max.x),"maxY":f32::from(max.y),
            "selected":index.selection.has_selection(w,cx), "runs":runs,
        }))
    }
    fn index(&self, page: &Artifact, reader: &Reader, cx: &Context<Studio>) -> Option<Rc<Indexed>> {
        if let Some(entry) = self.entry.borrow().as_ref()
            && Arc::ptr_eq(&entry.source, &page.source)
            && entry.language == page.language
        {
            if let Some(index) = &entry.index {
                return Some(index.clone());
            }
            if let Some(ongoing) = entry.pending.upgrade() {
                ongoing.set(true);
                return None;
            }
        }

        let painted = Rc::new(std::cell::Cell::new(true));
        let pending = Rc::downgrade(&painted);
        let source = page.source.clone();
        let language = page.language.clone();
        self.entry.replace(Some(Entry {
            pending: pending.clone(),
            source: source.clone(),
            language: language.clone(),
            index: None,
        }));
        let weak = Rc::downgrade(&self.entry);
        let executor = cx.background_executor().clone();
        let task = cx.spawn(async move |studio, app| {
            let lines = async {
                #[cfg(target_family = "wasm")]
                if let Some(index) = worker::scan(&source, &language).await
                    && let Some(parts) = SourceSyntax::unpack(&source, &index, async || {
                        executor.timer(std::time::Duration::from_millis(1)).await;
                    })
                    .await
                {
                    return Lines::ready(source, parts, true);
                }
                executor
                    .spawn(async move { Lines::index(source, &language) })
                    .await
            }
            .await;
            let _ = studio.update(app, |_, cx| {
                if let Some(entry) = weak.upgrade()
                    && let Some(entry) = entry.borrow_mut().as_mut()
                    && pending.strong_count() != 0
                    && entry.pending.ptr_eq(&pending)
                {
                    entry.index = Some(Rc::new(Indexed::new(lines)));
                    cx.notify();
                }
            });
        });
        reader.0.replace(Some(Reading {
            painted,
            _task: task,
        }));
        None
    }
    pub(super) fn view(&self, page: &Artifact, reader: &Reader, cx: &Context<Studio>) -> Div {
        let root = col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .bg(rgb(token("code-bg")));
        let Some(index) = self.index(page, reader, cx) else {
            return root.child(label("Loading source…", 12., palette().muted).p(zoom_px(20.)));
        };
        index
            .extent
            .borrow_mut()
            .font((code_font(), code_features(), code_px(12.5)));
        let wide = index.lines.widest;
        let scroll = self.list.0.borrow().base_handle.clone();
        let list = uniform_list("source-rows", index.lines.len(), move |range, _, _| {
            range.map(|i| index.draw(i)).collect()
        })
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(Some(wide))
        .track_scroll(&self.list)
        .size_full()
        .p(zoom_px(20.));
        root.child(
            div()
                .size_full()
                .child(list)
                .contain_text_selection("artifact-selection"),
        )
        .children(crate::controls::pan::horizontal(&scroll))
        .child(Scrollbar::horizontal(&scroll))
        .child(Scrollbar::vertical(&self.list))
    }
}

#[cfg(test)]
mod tests {
    use super::{DisplayLine, Extent, Lines};
    use gpui_kit::px;
    use std::sync::Arc;

    #[test]
    fn source_width_prefers_columns_and_actual_measurements_can_extend_the_scroll_range() {
        let lines = Lines::index("世界世界世界\nabcdefghijklm\n".into(), "html");
        assert_eq!(lines.widest, 1);
        assert_eq!(&*lines.sample.text, "abcdefghijklm");
        let single = Lines::index("minified".into(), "html");
        assert!(Arc::ptr_eq(&single.text, &single.sample.text));
        let mut measured = Extent::default();
        measured.font(("A".into(), Default::default(), px(13.)));
        assert!(measured.observe(px(40.25)));
        assert_eq!(measured.width, px(41.));
        assert!(!measured.observe(px(38.)));
        assert!(measured.observe(px(78.)));
        measured.font(("A".into(), Default::default(), px(13.)));
        assert_eq!(measured.width, px(78.));
        measured.font(("B".into(), Default::default(), px(13.)));
        assert_eq!(measured.width, px(0.));
    }

    #[test]
    fn the_missing_middle_of_a_long_selection_includes_blank_rows_and_unicode() {
        let middle = "margin\r\n\r\n</svg> · Lima\n".repeat(32000);
        let value = format!("head\n{middle}foot");
        let lines = Lines::index(value.into(), "svg");
        let last = lines.len() - 1;
        assert_eq!(
            lines.selected((0, 4)..(last, 0)).unwrap(),
            format!("\n{middle}")
        );
        assert_eq!(
            lines
                .selected((1, 0)..(last - 1, lines.range(last - 1).len()))
                .unwrap(),
            middle.strip_suffix('\n').unwrap()
        );
        assert!(lines.selected((1, 1)..(last + 1, 1)).is_none());
        assert_eq!(&lines.text[lines.range(last)], "foot");
        assert_eq!(&lines.text[lines.range(2)], "");
    }

    #[test]
    fn literal_selection_maps_tab_stops_and_preserves_every_line_ending() {
        let raw = "\t東\t字\t";
        let display = DisplayLine::new(raw, None);
        assert_eq!(&*display.text, "  東  字  ");
        assert_eq!(super::SourceSyntax::columns(raw), 10);
        let value = format!("a\tb\r\n\r\n{raw}\r\n  \r\nend");
        let lines = Lines::index(value.into(), "html");
        assert_eq!(
            lines.selected((0, 1)..(4, 2)),
            Some("\tb\r\n\r\n\t東\t字\t\r\n  \r\nen")
        );
        assert_eq!(lines.selected((2, 0)..(2, 1)), Some("\t"));
        assert_eq!(lines.selected((2, 1)..(2, 2)), Some("\t"));
        assert_eq!(lines.selected((2, 2)..(2, 5)), Some("東"));
        assert_eq!(lines.selected((2, 3)..(2, 6)), None);
        assert_eq!(lines.selected((3, 0)..(3, 2)), Some("  "));
        assert_eq!(lines.selected((1, 0)..(2, 0)), Some("\r\n"));
        assert!(lines.selected((2, 1)..(2, 1)).is_none());
        for (offset, ch) in raw.char_indices() {
            let after = offset + ch.len_utf8();
            let selected = (2, display.shown(offset))..(2, display.shown(after));
            assert_eq!(lines.selected(selected), Some(&raw[offset..after]));
        }
    }

    #[test]
    fn minified_documents_and_trailing_blank_lines_have_no_content_cutoff() {
        let row = "【名】".repeat(1024 * 1024);
        let lines = Lines::index(format!("a\n{row}\n\n").into(), "html");
        assert_eq!(lines.widest, 1);
        assert_eq!(lines.len(), 4);
        assert_eq!(&lines.text[lines.range(1)], row);
        assert!(lines.range(3).is_empty());
    }
}
