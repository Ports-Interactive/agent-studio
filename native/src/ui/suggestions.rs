//! What a text field offers as its user types (ChoicePicker.svelte with an `anchor`): a list over the
//! field, which keeps the keyboard and hands it the keys that move through the list.
use super::picker::Opened;
use gpui_kit::{App, AppContext as _, Entity};
/// Where the list of a field stands: which of its options is highlighted, and how far it was
/// scrolled.
#[derive(Clone)]
pub struct Offered(Entity<Opened>);

impl Offered {
    pub fn new(cx: &mut App) -> Self {
        Self(cx.new(Opened::new))
    }

    pub fn highlighted(&self, cx: &App) -> usize {
        self.0.read(cx).highlighted
    }

    /// Moves to the option after or before the highlighted one of `count`, round their ends.
    pub fn step(&self, on: bool, count: usize, cx: &mut App) {
        if count == 0 {
            return;
        }
        let at = self.highlighted(cx).min(count - 1);
        let next = if on { at + 1 } else { at + count - 1 };
        self.0.update(cx, |opened, cx| opened.go(next % count, cx));
    }

    /// Begins at the first option again, as others are offered.
    pub fn restart(&self, cx: &mut App) {
        self.0.update(cx, |opened, cx| opened.go(0, cx));
    }
}
