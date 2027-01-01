//! What the owner of the app holds to be a good interface, as far as a program can tell it without taste, and
//! the exceptions to it. An exception stands on the element it is of, with its reason:
//!
//! ```ignore
//! el("div.start").key("welcome").may_move("It rises into its place, as in 1.x")
//! ```
//!
//! It holds for all that is in the element too, and for its own rule alone. The app itself knows nothing of them: only a build with the feature
//! `rules`, which the tests have, keeps what is written here. The tests that hold the rules are in
//! `native/src/rules`, and `node scripts/native-exceptions.mjs` lists every exception.
#[cfg(feature = "rules")]
pub use kept::*;

use crate::el::El;

macro_rules! rules {
    ($($(#[$doc:meta])* $rule:ident $may:ident $name:literal,)*) => {
        /// A rule of the owner's list of good interfaces that a program can tell.
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum Rule {
            $($(#[$doc])* $rule,)*
        }

        impl Rule {
            pub const ALL: &[Self] = &[$(Self::$rule),*];

            /// What the list calls it.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$rule => $name,)*
                }
            }

            /// What writes an exception to it.
            pub fn may(self) -> &'static str {
                match self {
                    $(Self::$rule => stringify!($may),)*
                }
            }
        }

        impl El {
            $(
                #[doc = concat!("An exception to \"", $name, "\", and `why`.")]
                #[track_caller]
                #[inline(always)]
                pub fn $may(self, why: &'static str) -> Self {
                    self.excepts(Rule::$rule, why)
                }
            )*
        }
    };
}

rules! {
    /// Where each part lies before and after something else arrives, changes or leaves.
    Stays may_move "Everything else stays where it is",
    /// The first frame that shows a place is what it comes to.
    Whole may_come_later "Open whole",
    /// A place is as it was left as one comes back to it.
    Found may_be_forgotten "Found as it was left",
    /// No part lies on another, and none leaves its box.
    Clear may_cover "Nothing covers or spills",
    /// It has room in the smallest window and in the largest, with nothing in it and with hundreds.
    Fits may_need_room "Fits every size and number",
    /// A control without a word has a name.
    Named may_be_nameless "Icons that explain themselves",
    /// Its text reaches 4.5 to 1 on what lies behind it.
    Reads may_be_faint "Easy to read",
    /// Escape closes the topmost that is open, and that alone.
    Closes may_stay_open "Always a way out",
    /// Things side by side have one height, and things below one another one edge.
    Lined may_stand_out "Lined up",
    /// The first frame after a press shows it.
    Answers may_answer_later "Every press answers at once",
}

#[cfg(not(feature = "rules"))]
impl El {
    #[inline(always)]
    fn excepts(self, _: Rule, _: &'static str) -> Self {
        self
    }
}

#[cfg(feature = "rules")]
mod kept {
    use super::{El, Rule};
    use crate::computed::Computed;
    use gpui_kit::{Bounds, ElementId, Pixels, SharedString, Window, accesskit::Role};
    use std::{cell::RefCell, panic::Location, rc::Rc};

    /// An exception as it is written on an element.
    #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
    pub struct May {
        pub rule: Rule,
        pub why: &'static str,
        pub file: &'static str,
        pub line: u32,
    }

    /// An element as it was laid out while someone watched.
    #[derive(Clone, Debug)]
    pub struct Part {
        /// The same for the same element with every frame.
        pub path: u64,
        /// The one it stands in.
        pub around: Option<u64>,
        /// Its tag with its classes and attributes, as a selector writes them.
        pub sign: String,
        pub key: Option<ElementId>,
        /// Its own text, without that of the elements in it.
        pub text: String,
        /// What it is called to assistive technology, and what shows as the pointer rests on it.
        pub name: Option<String>,
        pub title: Option<SharedString>,
        pub role: Option<Role>,
        /// It answers a press, by the pointer alone or by the keyboard too.
        pub presses: bool,
        /// It does something as it is pressed, rather than only take the keyboard.
        pub does: bool,
        pub points: bool,
        pub disabled: bool,
        /// It says that it is chosen or on.
        pub chosen: bool,
        /// It scrolls what is in it, or shows as much of it as fits.
        pub scrolls: bool,
        /// It is a drawing, such as an icon.
        pub draws: bool,
        /// It stands among words, on their line.
        pub flows: bool,
        pub may: Vec<May>,
        /// The how manieth it was painted: the later one lies over the others.
        pub painted: Option<u32>,
        /// Where it lies, what shows of that, and what it looks like, once it was laid out.
        pub bounds: Option<Bounds<Pixels>>,
        pub shows: Bounds<Pixels>,
        pub looks: Option<Rc<Computed>>,
    }

    thread_local! {
        static WATCHED: RefCell<Option<Vec<Part>>> = const { RefCell::new(None) };
        static NAMES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static PAINTED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        static PICTURES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    impl El {
        #[track_caller]
        pub(super) fn excepts(mut self, rule: Rule, why: &'static str) -> Self {
            assert!(
                !why.trim().is_empty(),
                "an exception says why it has to be so"
            );
            let place = Location::caller();
            let (file, line) = (place.file(), place.line());
            self.may.push(May {
                rule,
                why,
                file,
                line,
            });
            self
        }
    }

    /// Notes a part while someone watches, for whom its number stands from then on.
    pub(crate) fn part(part: impl FnOnce() -> Part) -> Option<u32> {
        if !WATCHED.with_borrow(Option::is_some) {
            return None;
        }
        let part = part();
        WATCHED.with_borrow_mut(|watched| {
            let watched = watched.as_mut()?;
            watched.push(part);
            Some(watched.len() as u32 - 1)
        })
    }

    /// Notes where the part of this number came to lie.
    pub(crate) fn lies(
        number: Option<u32>,
        bounds: Bounds<Pixels>,
        looks: &Rc<Computed>,
        window: &Window,
    ) {
        WATCHED.with_borrow_mut(|watched| {
            let own = watched.as_mut()?.get_mut(number? as usize)?;
            own.bounds = Some(bounds);
            // What slides is laid out whole, out of sight too.
            own.shows = window.content_mask().bounds.intersect(&window.sight());
            own.looks = Some(looks.clone());
            Some(())
        });
    }

    /// Notes that the part of this number stands among words.
    pub(crate) fn flows(number: Option<u32>) {
        WATCHED.with_borrow_mut(|watched| {
            watched.as_mut()?.get_mut(number? as usize)?.flows = true;
            Some(())
        });
    }

    /// Notes every element that is laid out from now on, until `seen`.
    pub fn watch() {
        WATCHED.set(Some(Vec::new()));
    }

    /// What was laid out since `watch`, those that were painted, the topmost last.
    pub fn seen() -> Vec<Part> {
        let mut all = WATCHED.take().unwrap_or_default();
        all.retain(|part| part.bounds.is_some() && part.painted.is_some());
        all.sort_by_key(|part| part.painted);
        all
    }

    /// Has each frame note the elements with a key, a drawing or an exception among the texts it drew
    /// (`Window::drawn_texts`): one begins, then comes all that is in it, and it ends (`Mark`). What of a frame was kept
    /// as it was drawn before has its elements there too, in their place among the others.
    pub fn name_parts(on: bool) {
        NAMES.set(on);
    }

    const BEGINS: char = '\u{e0f0}';
    const ENDS: char = '\u{e0f1}';
    const FIELD: char = '\u{e0f2}';

    /// An element as a frame notes it.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Marked {
        /// The same for the same element with every frame.
        pub path: u64,
        /// What it is known by: its key, or where a drawing is kept, which every one of its kind has.
        pub key: Option<String>,
        pub draws: bool,
        /// It does something as it is pressed.
        pub presses: bool,
        /// The rules it is an exception to, and where that is written.
        pub may: Vec<(Rule, String)>,
    }

    /// What `name_parts` puts among the texts of a frame.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Mark {
        Begins(Marked),
        Ends,
    }

    impl Mark {
        /// What `text` notes, or none where it is text.
        pub fn read(text: &str) -> Option<Self> {
            if text.starts_with(ENDS) {
                return Some(Self::Ends);
            }
            let mut fields = text.strip_prefix(BEGINS)?.split(FIELD);
            let path = fields.next()?.parse().ok()?;
            let kind = fields.next()?;
            let key = Some(fields.next()?).filter(|key| !key.is_empty());
            let may = fields.filter_map(|own| {
                let (rule, at) = own.split_once(' ')?;
                let rule = Rule::ALL.iter().find(|own| format!("{own:?}") == rule)?;
                Some((*rule, at.to_owned()))
            });
            Some(Self::Begins(Marked {
                path,
                draws: kind == "draws",
                presses: kind == "presses",
                key: key.map(str::to_owned),
                may: may.collect(),
            }))
        }
    }

    impl May {
        /// Where it is written, as every part of these tests names it.
        pub fn at(&self) -> String {
            format!("{}:{}", self.file.replace('\\', "/"), self.line)
        }
    }

    /// What an element is that a frame notes.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Noted {
        /// It only holds others.
        Holds,
        /// It is a drawing.
        Draws,
        /// It does something as it is pressed.
        Presses,
    }

    /// Notes that something known by `key` begins, where that is asked. What is painted until `ends` is in it.
    pub fn begins(
        key: &str,
        path: u64,
        kind: Noted,
        may: &[May],
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) -> bool {
        if !NAMES.get() || PICTURES.get() {
            return false;
        }
        let kind = match kind {
            Noted::Holds => "",
            Noted::Draws => "draws",
            Noted::Presses => "presses",
        };
        let mut mark = format!("{BEGINS}{path}{FIELD}{kind}{FIELD}{key}");
        for own in may {
            mark += &format!("{FIELD}{:?} {}", own.rule, own.at());
        }
        window.note_drawn_text(mark, bounds);
        true
    }

    /// Notes that what began last ends, at the bounds it began with.
    pub fn ends(bounds: Bounds<Pixels>, window: &mut Window) {
        window.note_drawn_text(ENDS, bounds);
    }

    /// The beginning of the name a picture of the window has in a frame.
    pub const PICTURED: &str = "pictured ";

    /// While it is there, what is painted belongs to a picture of the window: what is in one more of these is in it too,
    /// wherever that was laid out.
    pub(crate) struct Picture(bool);

    impl Picture {
        /// Notes that what shows in `bounds` is one.
        pub fn begins(bounds: Bounds<Pixels>, window: &mut Window) -> Self {
            let within = PICTURES.replace(true);
            let seen = bounds.intersect(&window.content_mask().bounds);
            if NAMES.get() && !within && !seen.is_empty() {
                window.record_debug_bounds(format!("{PICTURED}{seen:?}"), seen);
            }
            Self(within)
        }
    }

    impl Drop for Picture {
        fn drop(&mut self) {
            PICTURES.set(self.0);
        }
    }

    /// Notes that the part of this number is painted now.
    pub(crate) fn paints(number: Option<u32>) {
        WATCHED.with_borrow_mut(|watched| {
            let own = watched.as_mut()?.get_mut(number? as usize)?;
            let at = PAINTED.get();
            PAINTED.set(at + 1);
            own.painted = Some(at);
            Some(())
        });
    }
}
