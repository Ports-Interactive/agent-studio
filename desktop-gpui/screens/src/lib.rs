//! GPUI's shared Screens controller. All I/O leaves through typed effects.
//! No workspace persistence, provider or platform UI dependencies.
mod controller;
mod gesture;
mod jobs;
mod tree;
mod types;

pub use controller::{Effect, Library, Ticket};
pub use gesture::{Drag, Gesture, Pointer};
pub use jobs::{Chunk, Job, JobState, Jobs, Log, LogUpdate, Stream};
pub use types::{Computer, Destination, Edit, Group, Item, Kind, Row, Screen, Shelf};
