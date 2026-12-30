//! A run's messages under one another, in a column that scrolls with those of the other runs, where a
//! chat's own scrolls by itself (chat/column). Each of their pieces is laid out alone and only where it
//! is near what shows, so runs of thousands of calls cost what is on screen of them. The others count
//! as high as they were last laid out, and those never laid out are, a few with each frame.
use crate::chat::{Piece, column::Messages};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, FocusHandle, GlobalElementId,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, ParentElement, Pixels,
    RenderOnce, SharedString, Style, Styled, Window, div, point, px, relative, size,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// How far beyond what shows a piece is still laid out, so that it is there as it comes into view.
const NEAR: Pixels = px(300.);
/// How long a frame may take for those that are not near.
const AHEAD: Duration = Duration::from_millis(2);
/// How high one never laid out counts until others say better.
const GUESS: Pixels = px(40.);

/// A piece of a message.
struct Row {
    piece: Piece,
    /// How high it was as it was last laid out.
    height: Option<Pixels>,
    /// Whether that was as it is now, as wide as it is now.
    known: bool,
    /// Its place for the keyboard, while it is drawn.
    focus: Option<FocusHandle>,
}

/// A message's pieces, as `Messages::generation` was when they were made.
struct Made {
    generation: u64,
    rows: Vec<Row>,
}

impl Made {
    /// Those that were there `before` keep what is known of them.
    fn new(generation: u64, pieces: Vec<Piece>, before: Option<Self>) -> Self {
        let before = before.map(|made| made.rows).unwrap_or_default();
        let before = before.into_iter().map(|row| (row.piece.key.clone(), row));
        let mut before: HashMap<SharedString, Row> = before.collect();
        let rows = pieces.into_iter().map(|piece| {
            let was = before.remove(&piece.key);
            Row {
                height: was.as_ref().and_then(|was| was.height),
                known: was
                    .as_ref()
                    .is_some_and(|was| was.known && was.piece.version == piece.version),
                focus: was.and_then(|was| was.focus),
                piece,
            }
        });
        Self {
            generation,
            rows: rows.collect(),
        }
    }

    fn height(&self, guess: Pixels) -> Pixels {
        let heights = self.rows.iter().map(|row| row.height.unwrap_or(guess));
        heights.fold(px(0.), |sum, height| sum + height)
    }
}

/// What is kept of a run's messages from frame to frame.
#[derive(Default)]
pub(super) struct Kept {
    width: Pixels,
    messages: HashMap<SharedString, Made>,
}

impl Kept {
    fn guess(&self) -> Pixels {
        let rows = self.messages.values().flat_map(|made| &made.rows);
        let known = rows.filter_map(|row| row.height);
        let (sum, count) = known.fold((px(0.), 0), |(sum, count), height| {
            (sum + height, count + 1)
        });
        if count == 0 {
            GUESS
        } else {
            sum / count as f32
        }
    }

    fn total(&self, shown: &[(usize, SharedString)]) -> Pixels {
        let guess = self.guess();
        let heights = shown.iter().map(|(_, id)| {
            let made = self.messages.get(id);
            made.map_or(guess, |made| made.height(guess))
        });
        heights.fold(px(0.), |sum, height| sum + height)
    }
}

pub(super) struct Stack {
    pub messages: Rc<dyn Messages>,
    /// The messages it shows: each one's place in its chat, and its id.
    pub shown: Vec<(usize, SharedString)>,
    pub kept: Rc<RefCell<Kept>>,
}

/// What a piece draws, under the name the piece gives it.
#[derive(IntoElement)]
struct Drawn(Piece);

impl RenderOnce for Drawn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0.draw)(window, cx)
    }
}

impl Element for Stack {
    type RequestLayoutState = ();
    /// What is drawn.
    type PrepaintState = Vec<AnyElement>;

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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = self.kept.borrow().total(&self.shown).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let mut kept = self.kept.borrow_mut();
        let kept = &mut *kept;
        let width = bounds.size.width;
        if kept.width != width {
            // Text wraps otherwise: what was laid out for another width tells only about how high.
            kept.width = width;
            let rows = kept.messages.values_mut().flat_map(|made| &mut made.rows);
            rows.for_each(|row| row.known = false);
        }
        let view = window.content_mask().bounds;
        let (from, to) = (view.top() - NEAR, view.bottom() + NEAR);
        let is_near = |top: Pixels, height: Pixels| top < to && top + height > from;
        let (before, guess) = (kept.total(&self.shown), kept.guess());
        let began = Instant::now();
        // Each frame gets at least one further, however long what is in sight took: it would go on without end.
        let mut went = false;
        let (mut drawn, mut waits, mut top) = (Vec::new(), false, bounds.top());
        for (at, id) in &self.shown {
            let generation = self.messages.generation(*at, id, cx);
            let made = kept.messages.get(id);
            if made.is_none_or(|made| made.generation != generation) {
                let height = made.map_or(guess, |made| made.height(guess));
                if !is_near(top, height) {
                    if went && began.elapsed() > AHEAD {
                        waits = true;
                        top += height;
                        continue;
                    }
                    went = true;
                }
                let pieces = self.messages.pieces(*at, id, window, cx);
                let made = Made::new(generation, pieces, kept.messages.remove(id));
                kept.messages.insert(id.clone(), made);
            }
            let made = kept.messages.get_mut(id).expect("it was made");
            for row in &mut made.rows {
                let height = row.height.unwrap_or(guess);
                let focus = row.focus.take();
                // What has the keyboard keeps it, in sight or not.
                let held = focus
                    .as_ref()
                    .is_some_and(|focus| focus.contains_focused(window, cx));
                let shows = held || is_near(top, height);
                if !shows && (row.known || went && began.elapsed() > AHEAD) {
                    waits |= !row.known;
                    top += height;
                    continue;
                }
                went |= !shows;
                let focus = focus.unwrap_or_else(|| cx.focus_handle());
                let content = div().flex().flex_col().w(width);
                let mut element = div()
                    .id(row.piece.key.clone())
                    .track_focus(&focus)
                    .child(content.child(Drawn(row.piece.clone())))
                    .into_any_element();
                let space = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
                let height = element.layout_as_root(space, window, cx).height;
                (row.height, row.known) = (Some(height), true);
                if shows {
                    element.prepaint_at(point(bounds.left(), top), window, cx);
                    drawn.push(element);
                    row.focus = Some(focus);
                }
                top += height;
            }
        }
        if kept.messages.len() > self.shown.len() {
            let shown = |id: &SharedString| self.shown.iter().any(|(_, shown)| shown == id);
            kept.messages.retain(|id, _| shown(id));
        }
        // The next frame lays them out where they now are, and goes on with the others.
        if waits || kept.total(&self.shown) != before {
            let view = window.current_view();
            window.defer(cx, move |_, cx| cx.notify(view));
        }
        drawn
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        drawn: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for element in drawn {
            element.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        testing::{button, focused, keys, place, settle, stage},
        ui::{measured, scroll_box},
    };
    use gpui_kit::{ScrollHandle, TestAppContext, prelude::*};
    use std::cell::Cell;

    /// A message of `count` pieces, every other one twice as high as the one before, the first of
    /// which hold a button.
    struct Long {
        count: usize,
        /// How many pieces were drawn, and how often the message was made of them.
        drawn: Rc<Cell<usize>>,
        made: Rc<Cell<usize>>,
        generation: Rc<Cell<u64>>,
        /// How long each piece takes to draw.
        takes: Duration,
    }

    fn height(at: usize) -> Pixels {
        px(if at.is_multiple_of(2) { 20. } else { 40. })
    }

    impl Messages for Long {
        fn generation(&self, _: usize, _: &SharedString, _: &mut App) -> u64 {
            self.generation.get()
        }

        fn pieces(&self, _: usize, _: &SharedString, _: &mut Window, _: &mut App) -> Vec<Piece> {
            self.made.set(self.made.get() + 1);
            let piece = |at: usize| {
                let (counts, takes) = (self.drawn.clone(), self.takes);
                Piece::new(format!("piece-{at}"), 0, move |_, _| {
                    counts.set(counts.get() + 1);
                    assert!(counts.get() < 50_000, "it is drawn without end");
                    std::thread::sleep(takes);
                    let row = div().w_full().h(height(at));
                    let row = row.when(at == 1, |row| row.child(button("open", "Open")));
                    measured(format!("piece-{at}"), row).into_any_element()
                })
            };
            (0..self.count).map(piece).collect()
        }
    }

    /// Where what is in sight alone takes longer than a frame has for the rest, as on a busy computer, each frame gets
    /// further all the same: until 2.0.4 none did, and the window was drawn anew for as long as it showed.
    #[gpui_kit::test]
    fn what_is_out_of_sight_is_laid_out_however_long_the_rest_takes(cx: &mut TestAppContext) {
        const COUNT: usize = 60;
        let messages = Rc::new(Long {
            count: COUNT,
            drawn: Rc::default(),
            made: Rc::default(),
            generation: Rc::new(Cell::new(1)),
            takes: Duration::from_micros(500),
        });
        let kept = Rc::<RefCell<Kept>>::default();
        let scroll = ScrollHandle::new();
        let handle = scroll.clone();
        let (_, _cx) = stage(cx, move |_, _| {
            let stack = Stack {
                messages: messages.clone(),
                shown: vec![(1, "reply".into())],
                kept: kept.clone(),
            };
            scroll_box("runs")
                .track(&handle)
                .h(px(400.))
                .child(div().flex_none().child(stack))
                .into_any_element()
        });
        assert_eq!(scroll.max_offset().y + px(400.), px(30. * COUNT as f32));
    }

    /// What is out of sight costs nothing once it was laid out, and what comes into view stands where
    /// all that is above it ends.
    #[gpui_kit::test]
    fn only_what_shows_is_laid_out_again(cx: &mut TestAppContext) {
        const COUNT: usize = 2000;
        let (drawn, made) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let generation = Rc::new(Cell::new(1));
        let messages = Rc::new(Long {
            count: COUNT,
            drawn: drawn.clone(),
            made: made.clone(),
            generation: generation.clone(),
            takes: Duration::ZERO,
        });
        let kept = Rc::<RefCell<Kept>>::default();
        let scroll = ScrollHandle::new();
        let handle = scroll.clone();
        let (_, cx) = stage(cx, move |_, _| {
            let stack = Stack {
                messages: messages.clone(),
                shown: vec![(1, "reply".into())],
                kept: kept.clone(),
            };
            scroll_box("runs")
                .track(&handle)
                .h(px(400.))
                .child(div().flex_none().child(stack))
                .into_any_element()
        });
        for _ in 0..40 {
            settle(cx);
        }
        let total = px(30. * COUNT as f32);
        assert_eq!(scroll.max_offset().y + px(400.), total);
        assert_eq!(made.get(), 1);
        drawn.set(0);
        let top = |name: &str, cx: &mut gpui_kit::VisualTestContext| {
            place(name, cx).map(|place| place.top())
        };
        assert_eq!(top("piece-0", cx), Some(px(0.)));
        // 700 pixels of them are near.
        assert!(drawn.get() <= 30, "{} were laid out", drawn.get());
        // What has the keyboard keeps it out of sight.
        keys("tab", cx);
        assert_eq!(focused(cx).as_deref(), Some("open"));
        scroll.set_offset(point(px(0.), px(-30_000.)));
        assert_eq!(top("piece-1000", cx), Some(px(0.)));
        assert_eq!(top("piece-2", cx), None);
        settle(cx);
        assert_eq!(focused(cx).as_deref(), Some("open"));
        // A message that changed is made again, and of its pieces those that did not are not laid
        // out again.
        drawn.set(0);
        generation.set(2);
        assert_eq!(top("piece-1000", cx), Some(px(0.)));
        assert_eq!(made.get(), 2);
        assert!(drawn.get() <= 40, "{} were laid out", drawn.get());
        assert_eq!(scroll.max_offset().y + px(400.), total);
    }
}
