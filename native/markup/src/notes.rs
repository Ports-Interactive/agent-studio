//! What was laid out where, for the checks that set the window beside a browser's page: the elements
//! that were given a number, or all of them while someone watches.
use gpui_kit::{Bounds, Pixels, SharedString};
use std::cell::RefCell;

/// An element as it was laid out while someone watched.
#[derive(Clone, Debug)]
pub struct Noted {
    /// The same for the same element with every frame.
    pub path: u64,
    /// The one it stands in.
    pub around: Option<u64>,
    /// Its tag with its classes and attributes, as a selector writes them.
    pub sign: String,
    /// Its own text, without that of the elements in it.
    pub text: String,
    /// What it is called, where that is not its text.
    pub says: Option<SharedString>,
    pub bounds: Option<Bounds<Pixels>>,
}

thread_local! {
    static NOTES: RefCell<Vec<(u32, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
    static WATCHED: RefCell<Option<Vec<Noted>>> = const { RefCell::new(None) };
}

pub(crate) fn note(number: Option<u32>, bounds: Bounds<Pixels>) {
    let Some(number) = number else {
        return;
    };
    let watched = WATCHED.with_borrow_mut(|watched| {
        let own = watched.as_mut()?.get_mut(number as usize)?;
        own.bounds = Some(bounds);
        Some(())
    });
    if watched.is_none() {
        NOTES.with_borrow_mut(|notes| notes.push((number, bounds)));
    }
}

/// Notes an element while someone watches, for whom its number stands from then on.
pub(crate) fn noted(noted: impl FnOnce() -> Noted) -> Option<u32> {
    if !WATCHED.with_borrow(Option::is_some) {
        return None;
    }
    let noted = noted();
    WATCHED.with_borrow_mut(|watched| {
        let watched = watched.as_mut()?;
        watched.push(noted);
        Some(watched.len() as u32 - 1)
    })
}

/// What was noted since this was asked last.
pub fn taken() -> Vec<(u32, Bounds<Pixels>)> {
    NOTES.take()
}

/// Notes every element that is laid out from now on, until `seen`.
pub fn watch() {
    WATCHED.set(Some(Vec::new()));
}

/// What was laid out since `watch`, those that show, in the order they stand.
pub fn seen() -> Vec<Noted> {
    let mut all = WATCHED.take().unwrap_or_default();
    all.retain(|noted| noted.bounds.is_some());
    all
}
