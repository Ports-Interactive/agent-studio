//! Where the elements that were given a number were laid out, for the checks that set the window beside a
//! browser's page.
use gpui_kit::{Bounds, Pixels};
use std::cell::RefCell;

thread_local!(static NOTES: RefCell<Vec<(u32, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) });

pub(crate) fn note(number: Option<u32>, bounds: Bounds<Pixels>) {
    if let Some(number) = number {
        NOTES.with_borrow_mut(|notes| notes.push((number, bounds)));
    }
}

/// What was noted since this was asked last.
pub fn taken() -> Vec<(u32, Bounds<Pixels>)> {
    NOTES.take()
}
