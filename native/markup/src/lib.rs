//! Elements a stylesheet lays out and colors: a tag, classes and what is in it, as a page writes
//! them, drawn by GPUI. The window's own look is written in CSS (native/look), the same that its
//! design was made in, so every look of it comes from one place, and choices such as corners, lines
//! or the look drawn in pixels are attributes of the window rather than code in each control.
//!
//! What a sheet can say here is what those sheets say: `css.rs` reads it, `select.rs` finds what a
//! rule is of, `computed.rs` works out what an element comes to, `page.rs` keeps that for each way an
//! element can stand, and `el.rs` lays it out and draws it, with `inline.rs` for what stands in lines
//! of text and `paint.rs` for its box. GPUI's layout is a browser's in the fork (`use_browser_layout`).
mod boxes;
mod computed;
mod css;
mod draw;
mod el;
mod fade;
mod glow;
mod inline;
mod motion;
mod names;
pub mod notes;
mod page;
mod paint;
mod press;
pub mod rules;
mod scaled;
mod select;
mod split;
mod touch;
mod value;

pub use computed::{Computed, Face, Ink, Kind, Letters, Line, White};
pub use css::Sheet;
pub use draw::{Drawing, drawing};
pub use el::{Child, El, el, el_of, stands_as, svg};
pub use names::Name;
pub use page::{
    Apart, Faces, Page, Placed, around, leave_rooms, room, rooms_changed, standing, watch_rooms,
};
pub use paint::clipped;
pub use press::{Hooks, Press, Title, is_pointed_at, stays_out_of_view, takes_out_of_view};
pub use scaled::{Scaled, Seen, at_times, fitted, scaled};
pub use value::{Own, color};
