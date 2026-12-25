//! What a text field offers as its user types: which of it is highlighted, while the field keeps the
//! keyboard and hands on the keys that move through it.
use gpui_kit::{App, AppContext as _, Entity};

/// The place of the one that is highlighted.
#[derive(Clone)]
pub struct Offered(Entity<usize>);

impl Offered {
    pub fn new(cx: &mut App) -> Self {
        Self(cx.new(|_| 0))
    }

    pub fn highlighted(&self, cx: &App) -> usize {
        *self.0.read(cx)
    }

    /// Moves to the one after or before the highlighted one of `count`, round their ends.
    pub fn step(&self, on: bool, count: usize, cx: &mut App) {
        if count == 0 {
            return;
        }
        let at = self.highlighted(cx).min(count - 1);
        let next = if on { at + 1 } else { at + count - 1 };
        self.go(next % count, cx);
    }

    /// Begins at the first one again, as others are offered.
    pub fn restart(&self, cx: &mut App) {
        self.go(0, cx);
    }

    fn go(&self, at: usize, cx: &mut App) {
        self.0.update(cx, |now, cx| {
            *now = at;
            cx.notify();
        });
    }
}
