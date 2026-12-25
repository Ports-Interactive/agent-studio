//! Where a new chat works and who answers it, as pickers (pickers.rs, options.rs).
mod options;
mod pickers;

use gpui_kit::Pixels;
pub use options::Offered;
pub use pickers::Pickers;

/// What decides how the toolbar lies.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// How wide the chat is.
    pub width: Pixels,
    /// The window is narrow, up to 1100 pixels: its names get less room.
    pub narrow: bool,
    /// The chat is a card beside a workflow's graph.
    pub card: bool,
    /// The interface's text is large enough that names need lines of their own.
    pub larger: bool,
}

impl Shape {
    /// What it is told apart from another by.
    pub fn key(&self) -> (u32, [bool; 3]) {
        let width = self.width.as_f32().to_bits();
        (width, [self.narrow, self.card, self.larger])
    }

    /// Whether the settings take another line rather than give way to each other.
    fn wraps(&self) -> bool {
        self.larger || self.card
    }

    /// Whether the actions fold into a menu: `@container chat-area`, in `em` of its text.
    fn folds(&self, em: Pixels) -> bool {
        let least = if self.larger { 55. } else { 40. };
        self.width <= em * least
    }
}
