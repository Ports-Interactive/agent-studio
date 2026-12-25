//! A long list of rows of any height, of which only those near the view are made. It stands in a box
//! that scrolls as if all of them were there: Tab goes on past the view's edge from row to row, and what
//! is read stays where it is as rows above it turn out higher or lower than was guessed.
use super::{Pass, ScrollBox, scroll_box};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Point, ScrollHandle,
    SharedString, Style, Styled, Window, div, point, px, relative, size,
};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
};

/// How far past the view's edges rows are made.
const BEYOND: Pixels = px(400.);

struct Row {
    key: SharedString,
    /// As it was last laid out, or a guess until it is.
    height: Pixels,
}

struct Kept {
    scroll: ScrollHandle,
    rows: Vec<Row>,
    guess: Pixels,
    /// The row that comes into view with the next frame.
    goes: Option<usize>,
}

/// What a list of rows keeps between frames.
#[derive(Clone)]
pub struct Rows(Rc<RefCell<Kept>>);

impl Rows {
    /// A list whose rows are about `guess` high.
    pub fn new(guess: f32) -> Self {
        Self(Rc::new(RefCell::new(Kept {
            scroll: ScrollHandle::new(),
            rows: Vec::new(),
            guess: px(guess),
            goes: None,
        })))
    }

    /// Brings the row `at` into view, a third of the way down it.
    pub fn show(&self, at: usize) {
        self.0.borrow_mut().goes = Some(at);
    }

    /// Lists the rows of these keys from now on. Those it had keep their heights, and one that shares
    /// none with those it had begins at its top.
    pub fn list(&self, keys: impl IntoIterator<Item = SharedString>) {
        let mut kept = self.0.borrow_mut();
        let guess = kept.guess;
        let had = std::mem::take(&mut kept.rows);
        let mut heights: HashMap<SharedString, Pixels> =
            had.into_iter().map(|row| (row.key, row.height)).collect();
        let (had, mut shared) = (heights.len(), false);
        let rows = keys.into_iter().map(|key| {
            let known = heights.remove(&key);
            shared |= known.is_some();
            Row {
                key,
                height: known.unwrap_or(guess),
            }
        });
        kept.rows = rows.collect();
        if had > 0 && !shared {
            kept.scroll.set_offset(point(px(0.), px(0.)));
        }
    }

    pub fn len(&self) -> usize {
        self.0.borrow().rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn total(&self) -> Pixels {
        let kept = self.0.borrow();
        kept.rows
            .iter()
            .fold(px(0.), |total, row| total + row.height)
    }
}

type Draw = Box<dyn FnMut(usize, &mut Window, &mut App) -> AnyElement>;

/// The box `id` that scrolls over `rows`, each made by `draw` from its place in the list.
pub fn rows(
    id: impl Into<ElementId>,
    rows: &Rows,
    draw: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> ScrollBox {
    let scroll = rows.0.borrow().scroll.clone();
    scroll_box(id).track(&scroll).child(Column {
        rows: rows.clone(),
        draw: Box::new(draw),
        made: VecDeque::new(),
    })
}

/// The rows, as high together as all of them are.
struct Column {
    rows: Rows,
    draw: Draw,
    made: VecDeque<AnyElement>,
}

/// Which row the view begins with, and where that row begins.
fn first_in_view(rows: &[Row], top: Pixels) -> (usize, Pixels) {
    let mut from = px(0.);
    for (at, row) in rows.iter().enumerate() {
        if from + row.height > top {
            return (at, from);
        }
        from += row.height;
    }
    (rows.len(), from)
}

/// The last whole pixel of the display before `place`, of which it shows `scale` for one.
fn whole_pixels(place: Point<Pixels>, scale: f32) -> Point<Pixels> {
    // What is a whole one but for the least of a float stays.
    place.map(|length| px((length.as_f32() * scale + 1. / 256.).floor() / scale))
}

impl Column {
    /// Makes the row `at`, a block `width` wide whatever is in it, with `room` before it, and
    /// answers how high it is without that.
    fn make(
        &mut self,
        at: usize,
        room: Point<Pixels>,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, Pixels) {
        let row = (self.draw)(at, window, cx);
        let row = div().w_full().pl(room.x).pt(room.y).child(row);
        let mut row = row.into_any_element();
        let width = AvailableSpace::Definite(width + room.x);
        let whole = row.layout_as_root(size(width, AvailableSpace::MinContent), window, cx);
        (row, whole.height - room.y)
    }

    /// Keeps how high the row `at` is, and answers by how much that differs from what was known.
    fn learn(&self, at: usize, height: Pixels) -> Pixels {
        let mut kept = self.rows.0.borrow_mut();
        let Some(row) = kept.rows.get_mut(at) else {
            return px(0.);
        };
        std::mem::replace(&mut row.height, height) * -1. + height
    }
}

impl Element for Column {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Pass {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            size: size(relative(1.).into(), self.rows.total().into()),
            flex_shrink: 0.,
            ..Style::default()
        };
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
    ) {
        let (scroll, count, goes) = {
            let mut kept = self.rows.0.borrow_mut();
            let view = kept.scroll.bounds().size.height;
            // Not before the box knows how high it is.
            let goes = if view > px(0.) { kept.goes.take() } else { None };
            let goes = goes.map(|to| {
                let above = kept.rows[..to.min(kept.rows.len())].iter();
                let above = above.fold(px(0.), |sum, row| sum + row.height);
                (above - view * 0.3).max(px(0.)).min((bounds.size.height - view).max(px(0.)))
            });
            (kept.scroll.clone(), kept.rows.len(), goes)
        };
        let bounds = match goes {
            // What it scrolls lies elsewhere from this frame on.
            Some(to) => {
                let was = scroll.offset();
                scroll.set_offset(point(was.x, -to));
                window.request_animation_frame();
                Bounds::new(bounds.origin + point(px(0.), -to - was.y), bounds.size)
            }
            None => bounds,
        };
        let view = scroll.bounds();
        let (top, end) = (
            view.top() - bounds.top(),
            view.bottom() - bounds.top() + BEYOND,
        );
        let (first, from) = first_in_view(&self.rows.0.borrow().rows, top);
        // From the row at the view's top, which stays where it is: down, then up.
        let mut changed = px(0.);
        let mut below = from;
        for at in first..count {
            if below >= end {
                break;
            }
            // GPUI puts what is laid out by itself at a whole pixel of the display, where text in a
            // page is drawn from the part of one it stands at.
            let place = bounds.origin + point(px(0.), below);
            let whole = whole_pixels(place, window.scale_factor());
            let (mut row, height) = self.make(at, place - whole, bounds.size.width, window, cx);
            changed += self.learn(at, height).abs();
            row.prepaint_at(whole, window, cx);
            below += height;
            self.made.push_back(row);
        }
        let (mut above, mut grown) = (from, px(0.));
        for at in (0..first).rev() {
            if above <= top - BEYOND {
                break;
            }
            // Out of sight, where a part of a pixel does not show.
            let none = Point::default();
            let (mut row, height) = self.make(at, none, bounds.size.width, window, cx);
            grown += self.learn(at, height);
            above -= height;
            row.prepaint_at(bounds.origin + point(px(0.), above), window, cx);
            self.made.push_front(row);
        }
        if grown != px(0.) {
            let offset = scroll.offset();
            scroll.set_offset(point(offset.x, offset.y - grown));
        }
        if changed > px(0.01) || grown.abs() > px(0.01) {
            // The box is as high as its rows with the next frame.
            window.request_animation_frame();
        }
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
        for row in &mut self.made {
            row.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        testing::{click, keys, place, stage},
        ui::{Button, measured},
    };
    use gpui_kit::{IntoElement, Styled, TestAppContext, div};
    use std::cell::Cell;

    fn named(count: usize) -> impl Iterator<Item = SharedString> {
        (0..count).map(|at| SharedString::from(format!("row {at}")))
    }

    /// A list 200 high of rows guessed 20 high, the even ones of which are 30.
    fn listed(
        list: &Rows,
        made: &Rc<Cell<usize>>,
    ) -> impl FnMut(&mut Window, &mut gpui_kit::Context<crate::testing::Stage>) -> AnyElement
    + 'static
    + use<> {
        let (list, made) = (list.clone(), made.clone());
        move |_, _| {
            made.set(0);
            let made = made.clone();
            let draw = move |at: usize, _: &mut Window, _: &mut App| {
                made.set(made.get() + 1);
                let name = format!("row {at}");
                let button = Button::new(SharedString::from(name.clone()), name.clone());
                let height = if at.is_multiple_of(2) { 40. } else { 30. };
                let row = div().w_full().h(px(height)).child(button);
                measured(format!("{name}/box"), row).into_any_element()
            };
            let list = rows("list", &list, draw).h(px(200.));
            div()
                .child(Button::new("before", "Before"))
                .child(list)
                .into_any_element()
        }
    }

    #[gpui_kit::test]
    fn only_the_rows_near_the_view_are_made(cx: &mut TestAppContext) {
        let (list, made) = (Rows::new(20.), Rc::default());
        list.list(named(1000));
        let (_, cx) = stage(cx, listed(&list, &made));
        assert!((15..40).contains(&made.get()), "{}", made.get());
        // As far as they were made they are as high as they are, and the others as high as guessed.
        assert!(list.total() > px(20_000.) && list.total() < px(21_000.));
        let second = place("row 1/box", cx).unwrap();
        let third = place("row 2/box", cx).unwrap();
        assert_eq!(third.top() - second.top(), px(30.));
    }

    #[gpui_kit::test]
    fn what_shows_stays_as_rows_above_it_turn_out_otherwise(cx: &mut TestAppContext) {
        let (list, made) = (Rows::new(20.), Rc::default());
        list.list(named(1000));
        let (_, cx) = stage(cx, listed(&list, &made));
        // Far down, among rows never made: the first ones shown are where the scrollbar says.
        let scroll = list.0.borrow().scroll.clone();
        scroll.set_offset(point(px(0.), px(-10_000.)));
        let frame = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.refresh();
            });
            cx.run_until_parked();
        };
        frame(cx);
        let (first, _) = first_in_view(&list.0.borrow().rows, -scroll.offset().y);
        let name = format!("row {first}/box");
        let was = place(&name, cx).unwrap().top();
        for _ in 0..5 {
            frame(cx);
        }
        assert_eq!(place(&name, cx).unwrap().top(), was);
    }

    #[gpui_kit::test]
    fn tab_goes_on_past_the_edge_of_the_view(cx: &mut TestAppContext) {
        let (list, made) = (Rows::new(20.), Rc::default());
        list.list(named(200));
        let (_, cx) = stage(cx, listed(&list, &made));
        click("before", cx);
        // The box itself takes the keys that scroll it, so it is a stop of its own.
        keys(&["tab"; 24].join(" "), cx);
        let box_of = |name: &str, cx: &mut gpui_kit::VisualTestContext| place(name, cx);
        let view = list.0.borrow().scroll.bounds();
        let on = crate::testing::focused(cx).expect("a row has the keyboard");
        let at = box_of(&on, cx).unwrap();
        assert!(on != "before" && on.starts_with("row "), "{on}");
        assert!(at.top() >= view.top() && at.bottom() <= view.bottom() + px(1.));
    }

    #[gpui_kit::test]
    fn rows_that_stay_keep_their_place_and_others_begin_at_the_top(cx: &mut TestAppContext) {
        let (list, made) = (Rows::new(20.), Rc::default());
        list.list(named(100));
        let (_, _) = stage(cx, listed(&list, &made));
        let scroll = list.0.borrow().scroll.clone();
        scroll.set_offset(point(px(0.), px(-300.)));
        list.list(named(90));
        assert_eq!(scroll.offset().y, px(-300.));
        list.list(["another".into()]);
        assert_eq!(scroll.offset().y, px(0.));
        assert_eq!(list.len(), 1);
    }
}
