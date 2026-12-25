//! Where a file at full size stands: over the viewer's scrim, or in the panel beside the chat.

/// Where a file shows at full size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Over the window, in the viewer.
    Over,
    /// In the panel beside the chat.
    Beside,
}
