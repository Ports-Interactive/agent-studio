//! Optional window-selection adapter for a virtual GPUI list. A drag should
//! never mount the rows it spans. Keep just the two endpoint rows, let them
//! project their original layouts, and ask the list for entirely skipped rows
//! only at copy time. Ordinary controls have no document and use the original
//! registration, visibility and gesture paths.
use super::*;

type ReadRows = Rc<dyn Fn(&str, Range<usize>, &str, &mut App) -> String>;
type ReadSlice = Rc<dyn Fn(Range<(usize, usize)>) -> String>;

#[derive(Default)]
struct Document {
    current: Cell<Option<Frame>>,
    read: RefCell<Option<ReadRows>>,
    literal: RefCell<Option<ReadSlice>>,
}

#[derive(Clone, Copy)]
struct Frame {
    generation: u64,
    first: usize,
    last: usize,
    top: Pixels,
    viewport: Bounds<Pixels>,
}

/// Reuse one handle for the lifetime of a list, distinct from all other lists.
#[derive(Clone, Default)]
pub struct VirtualListSelection(Rc<Document>);

impl VirtualListSelection {
    /// Supplies the text for complete rows passed over by a drag, scroll or
    /// jump. Receives the keys immediately before and after the missing range
    /// so that the caller can reject stale indices after a splice.
    pub fn read_rows(&self, f: impl Fn(&str, Range<usize>, &str, &mut App) -> String + 'static) {
        self.0.read.replace(Some(Rc::new(f)));
    }

    /// Opt into a literal document with one plain text run per line. The caller
    /// owns one immutable document per handle. It receives the logical row and
    /// displayed UTF-8 byte offset of each endpoint, in reading order, and can
    /// copy the exact source including tabs, line endings and empty lines.
    /// The callback runs on Copy, without mounting or visiting intervening rows.
    pub fn read_slice(&self, f: impl Fn(Range<(usize, usize)>) -> String + 'static) {
        self.0.literal.replace(Some(Rc::new(f)));
    }

    /// Wrap each item returned by the list's render callback. The key must
    /// identify the logical row, independent of its position in the viewport.
    pub fn row(
        &self,
        index: usize,
        key: impl Into<SharedString>,
        element: impl IntoElement,
    ) -> impl IntoElement + 'static {
        Item {
            element: element.into_any_element(),
            row: Row {
                doc: self.clone(),
                key: key.into(),
                index,
                slot: Rc::default(),
            },
        }
    }

    fn record(
        &self,
        index: usize,
        generation: u64,
        bounds: Bounds<Pixels>,
        viewport: Bounds<Pixels>,
    ) -> bool {
        let old = self.0.current.get();
        if let Some(mut frame) = old
            && frame.generation == generation
        {
            if index < frame.first {
                frame.first = index;
                frame.top = bounds.top();
            }
            frame.last = frame.last.max(index);
            self.0.current.set(Some(frame));
            false
        } else {
            self.0.current.set(Some(Frame {
                generation,
                first: index,
                last: index,
                top: bounds.top(),
                viewport,
            }));
            old.is_some_and(|f| f.first != index || f.top != bounds.top())
        }
    }
}

#[derive(Clone)]
struct Row {
    doc: VirtualListSelection,
    index: usize,
    key: SharedString,
    slot: Rc<Cell<usize>>,
}

#[derive(Clone)]
pub(super) struct Position {
    row: Row,
    slot: usize,
    hidden: Cell<bool>,
}
impl Position {
    pub(super) fn same_row(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.row.doc.0, &other.row.doc.0) && self.row.key == other.row.key
    }
    pub(super) fn viewport(&self) -> Option<Bounds<Pixels>> {
        self.row.doc.0.current.get().map(|f| f.viewport)
    }
    pub(super) fn displacement(&self) -> Option<Point<Pixels>> {
        self.row
            .doc
            .0
            .current
            .get()
            .map(|f| point(px(f.first as f32), f.top))
    }
}
struct Item {
    element: AnyElement,
    row: Row,
}

// A row can contain plain participants (registered in prepaint) and rich
// participants (registered in paint). Restore the outer context on unwind as
// well as on success, so an unrelated input never acquires a list position.
struct RowGuard {
    current: Rc<RefCell<Option<Row>>>,
    saved: Option<Row>,
}
impl Drop for RowGuard {
    fn drop(&mut self) {
        self.current.replace(self.saved.take());
    }
}
impl Item {
    fn enter(&self, window: &Window, cx: &App, bounds: Option<Bounds<Pixels>>) -> Option<RowGuard> {
        let state = WindowSelectionState::existing(window, cx)?;
        let state = state.read(cx);
        let current = state.virtual_rows.current.clone();
        if let Some(bounds) = bounds {
            self.row.slot.set(0);
            let changed = self.row.doc.record(
                self.row.index,
                state.frame_generation.get(),
                bounds,
                window.content_mask().bounds,
            );
            if changed
                && state.is_selecting
                && state.anchor_registration().is_some_and(|(_, r)| {
                    r.position
                        .as_ref()
                        .is_some_and(|p| Rc::ptr_eq(&p.row.doc.0, &self.row.doc.0))
                })
            {
                state.refresh_held_cursor.set(true);
            }
        }
        let saved = current.replace(Some(self.row.clone()));
        Some(RowGuard { current, saved })
    }
}
impl Element for Item {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.element.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let _guard = self.enter(window, cx, Some(bounds));
        self.element.prepaint(window, cx);
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let _guard = self.enter(window, cx, None);
        self.element.paint(window, cx);
    }
}

pub(super) type Owner = Rc<dyn Fn() -> Option<gpui::AnyEntity>>;
struct Pin {
    _selection: Entity<SelectableTextState>,
    _renderer: Option<gpui::AnyEntity>,
}
#[derive(Default)]
pub(super) struct Rows {
    current: Rc<RefCell<Option<Row>>>,
    pins: RefCell<HashMap<EntityId, Pin>>,
}
impl Rows {
    pub(super) fn next(&self) -> Option<Position> {
        let row = self.current.borrow().clone()?;
        let slot = row.slot.get();
        row.slot.set(slot + 1);
        Some(Position {
            row,
            slot,
            hidden: Cell::new(false),
        })
    }
    pub(super) fn release(&mut self) {
        self.pins.get_mut().clear();
    }
}
impl TextSelectionHandle {
    /// Keep a participant's rich-text serializer alive only while it owns an
    /// endpoint in a virtual selection. No back-reference on the renderer.
    pub(crate) fn virtual_owner<T: 'static>(&self, owner: WeakEntity<T>, cx: &mut App) {
        self.0.update(cx, |state, _| {
            state.virtual_owner = Some(Rc::new(move || owner.upgrade().map(Into::into)))
        });
    }
}

impl TextSelectionRegistration {
    pub(super) fn hidden(&self) -> bool {
        self.position.as_ref().is_some_and(|p| p.hidden.get())
    }
}
impl ParticipantRegistration {
    pub(super) fn same_document(&self, other: &Self) -> bool {
        match (self.position(), other.position()) {
            (Some(a), Some(b)) => Rc::ptr_eq(&a.row.doc.0, &b.row.doc.0),
            (None, None) => true,
            _ => false,
        }
    }
    fn position(&self) -> Option<&Position> {
        self.registration.position.as_ref()
    }
}

impl WindowSelectionState {
    pub(super) fn pin_rows(&self, cx: &App) {
        let mut pins = self.virtual_rows.pins.borrow_mut();
        let rows = self.participants.borrow();
        let endpoints = [
            self.anchor.as_ref(),
            self.cursor.as_ref(),
            self.pending_extension_anchor.as_ref(),
        ]
        .into_iter()
        .flatten()
        .filter_map(|e| rows.get(&e.entity_id()?)?.position())
        .collect::<Vec<_>>();
        if endpoints.is_empty() {
            pins.clear();
            return;
        }
        let needed = |record: &ParticipantRegistration| {
            record
                .position()
                .is_some_and(|p| endpoints.iter().any(|other| p.same_row(other)))
        };
        pins.retain(|id, _| rows.get(id).is_some_and(needed));
        for (id, record) in rows.iter().filter(|(_, record)| needed(record)) {
            if let std::collections::hash_map::Entry::Vacant(slot) = pins.entry(*id)
                && let Some(value) = record.participant.upgrade()
            {
                let owner = value.read(cx).virtual_owner.as_ref().and_then(|f| f());
                slot.insert(Pin {
                    _selection: value,
                    _renderer: owner,
                });
            }
        }
    }

    pub(super) fn detached(
        &self,
        id: EntityId,
        registration: &TextSelectionRegistration,
        generation: u64,
    ) -> bool {
        let Some(p) = registration.position.as_ref() else {
            return false;
        };
        let Some(view) = p.row.doc.0.current.get() else {
            return false;
        };
        if self.virtual_rows.pins.borrow().contains_key(&id)
            && view.generation == generation
            && !(view.first..=view.last).contains(&p.row.index)
        {
            p.hidden.set(true);
            true
        } else {
            false
        }
    }

    // Only visible rows and endpoints take part. Rank by visual order within
    // each logical row, without packing row numbers or parts into bit fields.
    pub(super) fn order_rows(items: &mut HashMap<EntityId, ParticipantRegistration>) {
        let mut ordered = items
            .values_mut()
            .filter(|item| item.position().is_some())
            .collect::<Vec<_>>();
        ordered.sort_unstable_by(|a, b| {
            let (x, y) = (a.position().unwrap(), b.position().unwrap());
            let (l, r) = (a.registration.bounds, b.registration.bounds);
            x.row
                .index
                .cmp(&y.row.index)
                .then_with(|| f32::from(l.top()).total_cmp(&f32::from(r.top())))
                .then_with(|| f32::from(l.left()).total_cmp(&f32::from(r.left())))
                .then_with(|| x.slot.cmp(&y.slot))
        });
        for (i, item) in ordered.into_iter().enumerate() {
            item.document_order = i as u64 + 1
        }
    }

    // Remounts create new GPUI entities. Move the logical endpoint rather
    // than trusting old geometry or reviving an unrelated item at this index.
    pub(super) fn replacements(&self) -> Vec<(EntityId, WeakEntity<SelectableTextState>)> {
        let pins = self.virtual_rows.pins.borrow();
        if pins.is_empty() {
            return Vec::new();
        }
        let items = self.participants.borrow();
        let gen_now = self.frame_generation.get();
        pins.keys()
            .filter_map(|id| {
                let old = items.get(id)?;
                if old.generation == gen_now {
                    return None;
                }
                let p = old.position()?;
                let new = items.values().find(|n| {
                    n.generation == gen_now
                        && n.position()
                            .is_some_and(|q| p.slot == q.slot && p.same_row(q))
                })?;
                Some((*id, new.participant.clone()))
            })
            .collect()
    }
    pub(super) fn remount(
        &mut self,
        pairs: &[(EntityId, WeakEntity<SelectableTextState>)],
        cx: &App,
    ) {
        for point in [
            self.anchor.as_mut(),
            self.cursor.as_mut(),
            self.pending_extension_anchor.as_mut(),
        ]
        .into_iter()
        .flatten()
        .chain(
            self.unit
                .iter_mut()
                .flat_map(|unit| [&mut unit.start, &mut unit.end]),
        ) {
            if let Some((_, new)) = pairs.iter().find(|p| point.entity_id() == Some(p.0)) {
                point.participant = Some(new.clone());
                point.content_key_resolver = new
                    .upgrade()
                    .and_then(|n| n.read(cx).content_key_resolver.clone())
                    .map(|f| (f, point.point));
            }
        }
    }

    // Project in the measured coordinate system of each participant. The
    // other endpoint may have been painted pages away on a different frame.
    pub(super) fn project_row(&self, id: EntityId, snapshot: &mut TextSelectionSnapshot) {
        let Some(a) = snapshot.anchor().entity_id() else {
            return;
        };
        let Some(c) = snapshot.cursor().entity_id() else {
            return;
        };
        if a == c {
            return;
        }
        let items = self.participants.borrow();
        let own = &items[&id];
        if own.position().is_none() {
            return;
        }
        let absolute = |end: EntityId, pt: TextSelectionEndpoint| {
            let bounds = own.registration.bounds;
            if end == id {
                pt.content_point() + bounds.origin + own.registration.scroll_offset
            } else if items[&end].document_order < own.document_order {
                point(bounds.left(), bounds.top() - px(1.))
            } else {
                point(bounds.right(), bounds.bottom() + px(1.))
            }
        };
        snapshot.window_points = Some(TextSelectionWindowPoints {
            anchor: absolute(a, snapshot.anchor()),
            cursor: absolute(c, snapshot.cursor()),
        });
    }

    /// Return None for normal lists. Never fall back to joining fragments of
    /// a stale or partially retired literal document.
    pub(super) fn literal_selection(&self, cx: &App) -> Option<String> {
        let anchor = self.anchor.as_ref()?.entity_id()?;
        let items = self.participants.borrow();
        let doc = &items.get(&anchor)?.position()?.row.doc.0;
        let read = doc.literal.borrow().clone()?;
        let project = |id| {
            let item = items.get(&id)?;
            let row = &item.position()?.row;
            if !Rc::ptr_eq(doc, &row.doc.0) {
                return None;
            }
            let participant = item.participant.upgrade()?;
            let runs = participant.read(cx).runs.borrow();
            let [run] = runs.as_slice() else { return None };
            let snapshot = self.participant_snapshot(id)?;
            let points = snapshot.window_points()?;
            let range =
                selection_range_for_run(run, points.anchor, points.cursor).or_else(|| {
                    match snapshot.coverage() {
                        // Endpoints at the start or end of a line may contribute
                        // only the adjacent delimiter, including an empty line.
                        TextSelectionCoverage::ToEnd => Some(run.text.len()..run.text.len()),
                        TextSelectionCoverage::FromStart => Some(0..0),
                        _ => None,
                    }
                })?;
            Some((row.index, range))
        };
        let selected = || {
            let cursor = self.cursor.as_ref()?.entity_id()?;
            let (a, first) = project(anchor)?;
            if cursor == anchor {
                return Some((a, first.start)..(a, first.end));
            }
            let (b, last) = project(cursor)?;
            if a < b {
                Some((a, first.start)..(b, last.end))
            } else {
                Some((b, last.start)..(a, first.end))
            }
        };
        Some(selected().map(|range| read(range)).unwrap_or_default())
    }

    pub(super) fn row_copies(&self, cx: &App) -> Option<Vec<CopyItem>> {
        let a = self.anchor.as_ref()?.entity_id()?;
        let c = self.cursor.as_ref()?.entity_id()?;
        let items = self.participants.borrow();
        let doc = &items.get(&a)?.position()?.row.doc.0;
        if !Rc::ptr_eq(doc, &items.get(&c)?.position()?.row.doc.0) {
            return None;
        }
        let read = doc.read.borrow().clone()?;
        let mut ordered = items
            .values()
            .filter(|n| n.position().is_some_and(|p| Rc::ptr_eq(&p.row.doc.0, doc)))
            .filter_map(|n| {
                let handle = n.participant.upgrade()?;
                let state = handle.read(cx);
                let mut item = state.copy_item(n.document_order)?;
                // Offscreen plain text has no paint callback. Reproject the
                // two endpoints against the native line layout on demand.
                if item.callback.is_none() && n.registration.hidden() {
                    let runs = state.runs.borrow();
                    let projection = project_ranges(state.snapshot, &runs);
                    item.fallback = runs
                        .iter()
                        .zip(projection.ranges())
                        .filter_map(|(run, r)| Some(&run.text[r.clone()?]))
                        .collect();
                }
                Some((&n.position()?.row, item))
            })
            .collect::<Vec<_>>();
        ordered.sort_unstable_by_key(|(_, item)| item.document_order);
        let mut previous: Option<&Row> = None;
        let mut complete = Vec::new();
        for (at, item) in ordered {
            if let Some(prior) = previous
                && prior.index + 1 < at.index
            {
                let f = read.clone();
                let (before, after) = (prior.key.clone(), at.key.clone());
                let range = prior.index + 1..at.index;
                // resolve_copy_items uses a stable sort. This comes before
                // the next painted row, independent of drag direction.
                complete.push(CopyItem {
                    document_order: item.document_order,
                    callback: Some(Rc::new(move |cx| f(&before, range.clone(), &after, cx))),
                    fallback: String::new(),
                });
            }
            previous = Some(at);
            complete.push(item);
        }
        Some(complete)
    }
}

impl VirtualListSelection {
    /// True only for a non-empty selection starting in this document.
    pub fn has_selection(&self, window: &Window, cx: &App) -> bool {
        let Some(state) = WindowSelectionState::existing(window, cx) else {
            return false;
        };
        let state = state.read(cx);
        let Some(id) = state.anchor.as_ref().and_then(SelectionEndpoint::entity_id) else {
            return false;
        };
        state.has_selection(cx)
            && state
                .participants
                .borrow()
                .get(&id)
                .and_then(ParticipantRegistration::position)
                .is_some_and(|p| Rc::ptr_eq(&self.0, &p.row.doc.0))
    }
    /// Text geometry only, in document order. No text, message keys or
    /// clipboard data is returned to the caller.
    pub fn visible_runs(&self, window: &Window, cx: &App) -> Vec<(usize, Bounds<Pixels>)> {
        let Some(state) = WindowSelectionState::existing(window, cx) else {
            return Vec::new();
        };
        let state = state.read(cx);
        let rows = state.participants.borrow();
        let mut values = rows
            .values()
            .filter_map(|item| {
                let pos = item.position()?;
                if item.registration.hidden() || !Rc::ptr_eq(&self.0, &pos.row.doc.0) {
                    return None;
                }
                let participant = item.participant.upgrade()?;
                let rects = participant
                    .read(cx)
                    .runs
                    .borrow()
                    .iter()
                    .map(|run| run.layout.bounds())
                    .filter(|r| r.size.width > px(0.) && r.size.height > px(0.))
                    .collect::<Vec<_>>();
                Some((item.document_order, pos.row.index, rects))
            })
            .collect::<Vec<_>>();
        values.sort_unstable_by_key(|(order, _, _)| *order);
        values
            .into_iter()
            .flat_map(|(_, row, rects)| rects.into_iter().map(move |bounds| (row, bounds)))
            .collect()
    }
}
