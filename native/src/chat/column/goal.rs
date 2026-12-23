//! Goes to words in the column, wherever they are (chat/find): their row is laid out apart from the
//! frame first, which tells where in it they lie, so that they are in their place with the first frame
//! that shows them.
use super::{
    element::{ColumnElement, Handle, row_content},
    state::At,
};
use crate::{
    text::{self, Hit},
    ui::show_within,
};
use gpui_kit::{
    App, AvailableSpace, Bounds, ContentMask, InteractiveElement, IntoElement, ParentElement,
    Pixels, SharedString, Window, base::ScrollbarHandle, div, point, px, size,
};
use std::rc::Rc;

/// Hears the ends of the words that are in sight, by which they can be chosen.
type Reached = Rc<dyn Fn(text::Ends, &mut App)>;

/// Some words of a message, in the piece named `row`.
pub struct Goal {
    pub message: SharedString,
    pub row: SharedString,
    pub hit: Hit,
    pub reached: Reached,
}

impl Handle {
    /// Goes to some words with the next frame.
    pub fn go_to(&self, goal: Goal) {
        self.0.goal.replace(Some(goal));
    }

    /// Something lies over the column at `bounds`, or nothing does any more.
    pub fn cover(&self, bounds: Bounds<Pixels>) {
        self.0.covered.set(bounds);
    }
}

impl ColumnElement {
    /// The row of `goal`, whose message has its rows made for that.
    fn row_of(&self, goal: &Goal, window: &mut Window, cx: &mut App) -> Option<At> {
        let message = self.handle.with(|column| column.message(&goal.message))?;
        self.handle.make(message, None, &*self.messages, window, cx);
        self.handle.with(|column| column.row(message, &goal.row))
    }

    /// Has the column show the words of `goal` in `bounds`, where its rows are `width` wide and `left`
    /// from the edge.
    pub(super) fn approach(
        &self,
        goal: &Goal,
        bounds: Bounds<Pixels>,
        [left, width]: [Pixels; 2],
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(at) = self.row_of(goal, window, cx) else {
            return;
        };
        let space = size(
            AvailableSpace::Definite(left + width),
            AvailableSpace::MinContent,
        );
        // How far into the row the view begins, and where the words lie then.
        let mut past = px(0.);
        let (lies, high) = loop {
            let piece = self.handle.with(|column| column.piece(at).clone());
            let found = self.messages.found(&goal.message, &goal.row, cx);
            let (across, but_words) = ([left, width], self.messages.but_words(cx));
            let row = row_content(at, &piece, across, but_words, found, window, cx);
            let mut row = div().id(goal.row.clone()).child(row).into_any_element();
            let high = row.layout_as_root(space, window, cx).height;
            // It is gone again before the frame is laid out.
            let lies = window.transact(|window| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    row.prepaint_at(bounds.origin - point(px(0.), past), window, cx);
                });
                Err::<(), _>(text::lies(at.number(), &goal.hit, window, cx))
            });
            match lies.err().flatten() {
                Some(lies) if !lies.sight.is_empty() => break (Some(lies), high),
                // They are in a box of the row's that does not show there.
                Some(_) if past + bounds.size.height < high => past += bounds.size.height,
                _ => break (None, high),
            }
        };
        self.handle
            .with(|column| column.measured(at, high.as_f32()));
        let nowhere = Bounds::new(bounds.origin, size(px(0.), px(0.)));
        let shown = lies.map_or(nowhere, |lies| {
            show_within(lies.bounds, lies.sight, bounds, cx)
        });
        let over = self.handle.0.covered.get();
        let covered = match shown.right() > over.left() && shown.left() < over.right() {
            true => over.bottom() - bounds.top(),
            false => px(0.),
        };
        let into = shown.top() - bounds.top() + past;
        let along = [into, shown.size.height].map(|length| f64::from(length.as_f32()));
        self.handle
            .with(|column| column.show(at, along, f64::from(covered.as_f32())));
    }

    /// The row of `goal` was laid out where it shows.
    pub(super) fn arrive(&self, goal: &Goal, window: &mut Window, cx: &mut App) {
        let row = self.handle.with(|column| {
            let message = column.message(&goal.message)?;
            column.row(message, &goal.row)
        });
        let Some(number) = row.map(At::number) else {
            return;
        };
        if let Some(ends) = text::ends(number, &goal.hit, window, cx) {
            (goal.reached)(ends, cx);
        }
        // Code and tables that scroll sideways stand in a long text only where that is in sight.
        if let Some(lies) = text::lies(number, &goal.hit, window, cx) {
            let view = self.handle.viewport_bounds();
            window.defer(cx, move |_, cx| {
                show_within(lies.bounds, lies.sight, view, cx);
            });
        }
    }
}
