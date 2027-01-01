//! The way back: the places their reader was at, each as they left it. A tab has one of its own, and the window has one
//! for all of them, which Back goes by where no tabs are seen.
use super::Place;
use gpui_kit::SharedString;
use serde_json::Value;
use std::{collections::HashSet, rc::Rc};

/// A place as its reader left it, or as they go to it.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Stop {
    pub place: Place,
    /// Which page of it shows, where it has several and is one place all the same, as Settings and Usage are. Of the
    /// new chat it is which one: each that was begun is a stop of its own.
    pub page: SharedString,
    /// Something was opened from there and has all of its room, as a memory in its chat: one goes back out of that
    /// before one leaves the place.
    pub(super) within: bool,
}

impl Stop {
    pub fn at(place: Place, page: impl Into<SharedString>) -> Self {
        Self {
            place,
            page: page.into(),
            within: false,
        }
    }

    /// Whether both are the same stop, whatever shows there. Until the first new chat is begun none knows which it is.
    pub fn is(&self, other: &Self) -> bool {
        let is_known = !self.page.is_empty() && !other.page.is_empty();
        let is_other = self.place == Place::NewChat && is_known && self.page != other.page;
        self.place == other.place && !is_other
    }

    /// What no two on a way have alike.
    fn known_by(&self) -> (Place, Option<SharedString>) {
        let page = (self.place == Place::NewChat).then(|| self.page.clone());
        (self.place.clone(), page)
    }

    /// What this device keeps of it.
    fn write(&self) -> Value {
        let mut own = self.place.write();
        if !self.page.is_empty() {
            own["shows"] = self.page.to_string().into();
        }
        own
    }

    fn read(value: &Value) -> Option<Self> {
        let page = value["shows"].as_str().unwrap_or_default().to_owned();
        Some(Self::at(Place::read(value)?, page))
    }
}

/// The stops, the last one last. Each is there once, so that it is never longer than there are places, and none of
/// them is the one that shows.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Way(Rc<Vec<Stop>>);

impl Way {
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Stop> {
        self.0.iter()
    }

    /// `left` gave way to `to`, which leads back to it.
    pub fn goes_on(&mut self, left: Stop, to: &Stop) {
        let stops = Rc::make_mut(&mut self.0);
        stops.retain(|own| !own.is(to) && !own.is(&left));
        stops.push(left);
    }

    /// `to` shows again, with what led there: nobody was where they went since.
    pub fn goes_back(&mut self, to: &Stop) {
        let at = self.iter().position(|own| own.is(to));
        if let Some(at) = at {
            Rc::make_mut(&mut self.0).truncate(at);
        }
    }

    /// `to` shows, though nobody left anything for it.
    pub fn turns(&mut self, to: &Stop) {
        self.loses(|own| own.is(to));
    }

    /// Nobody goes back to those that are `gone`. Answers whether there were any.
    pub fn loses(&mut self, gone: impl Fn(&Stop) -> bool) -> bool {
        let is_told = self.iter().any(&gone);
        if is_told {
            Rc::make_mut(&mut self.0).retain(|own| !gone(own));
        }
        is_told
    }

    /// Those that are there at the next start.
    pub fn write(&self, lasts: impl Fn(&Stop) -> bool) -> Value {
        let lasting = self.iter().filter(|own| lasts(own));
        lasting.map(Stop::write).collect()
    }

    /// Those whose place is still `there`, from a way that led to `to`.
    pub fn read(value: &Value, there: impl Fn(&Place) -> bool, to: &Stop) -> Self {
        let stops = value.as_array().into_iter().flatten();
        let stops = stops.filter_map(Stop::read);
        let mut known = HashSet::from([to.known_by()]);
        let stops = stops.filter(|own| there(&own.place) && known.insert(own.known_by()));
        Self(Rc::new(stops.collect()))
    }
}
