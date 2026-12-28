//! The chat's messages as one column of pieces, each laid out alone and only while it is on screen
//! (state.rs decides which and where, element.rs draws them): a chat of thousands of messages opens
//! at once, and scrolls as one of a few does.
//!
//! Whatever else is a long column of pieces that may follow its end shows in one too. It keeps a
//! `Handle`, tells it its messages as they come (`Handle::set_messages`), and draws `column` over
//! `Messages` that answers for their pieces.
mod element;
mod glide;
mod goal;
mod state;

pub use element::{Handle, Lies, Messages, column};
pub use goal::Goal;
#[cfg(feature = "checks")]
pub(super) use state::Column;
pub use state::{Follows, Place};
