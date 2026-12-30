//! The parts of the window as Customize shows them: each drawn in a look over chats nobody has (`world.rs`), with the
//! elements and by the sheets the window itself is drawn with, so that a sample is what the part comes to. Nothing in
//! one answers the pointer or is told of to assistive technology.
mod bars;
mod composer;
mod list;
mod messages;
mod now;
mod panel;
mod window;
pub mod world;

pub use composer::Holds;
pub use window::{Lies, Shows};

use crate::{
    kit::{self, El, el, time},
    look::{
        self,
        arranged::{Arranged, List},
        vars,
    },
};
use agent_studio_markup::Apart;
use gpui_kit::{App, SharedString};
use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::Instant,
};
use world::World;

/// How large the window of the samples is.
pub const WIDE: f32 = 1280.;
pub const HIGH: f32 = 800.;

/// What can be drawn.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Sample {
    /// All chats of the list, or these alone.
    List,
    Few(&'static [&'static str]),
    Sidebar,
    Past,
    Foot,
    /// The tabs above and the head of a chat.
    Top,
    /// The messages of a chat whose reply has ended, of one that runs, and of one with both.
    Ended,
    Goes,
    Folds,
    Box(Holds),
    Panel,
    Now,
    Window(Shows),
}

/// What a sample is drawn of.
struct Of<'a> {
    own: &'a Arranged,
    world: &'a World,
    now: Instant,
    /// For how long the samples have gone on, in seconds.
    passed: i64,
    /// The keys that find something, as the field for that says them.
    search: SharedString,
    /// The chat that goes through its plan is the one that is open.
    opens: bool,
    /// The work of a reply that ended is folded away wherever a chat has it so, and not shown for once.
    strictly: bool,
    lies: Option<Lies>,
}

impl Of<'_> {
    /// For how long something works by now that did for `since` seconds as the samples began.
    fn took(&self, since: i64) -> El {
        let took = self.world.told(since, self.passed, |now| time(now as f64));
        el("time").child(took)
    }

    fn draw(&self, sample: Sample) -> El {
        match sample {
            Sample::List => self.list(),
            Sample::Few(chats) => self.few(chats),
            Sample::Sidebar => self.sidebar(List::Chats),
            Sample::Past => self.sidebar(List::History),
            Sample::Foot => el("div.side.s-foot").child(self.foot()),
            Sample::Top => self.top(),
            Sample::Ended => self.messages(messages::ENDED),
            Sample::Goes => self.messages(messages::GOES),
            Sample::Folds => self.messages(messages::FOLDS),
            Sample::Box(holds) => self.message_box(holds),
            Sample::Panel => el("div.panel-box.s-panel").child(self.panel()),
            Sample::Now => self.now(),
            Sample::Window(shows) => self.window(shows),
        }
    }
}

/// A look that samples are drawn in, with all that follows from it.
#[derive(Clone)]
pub struct Worn {
    pub own: Rc<Arranged>,
    base: look::Mode,
    apart: Apart,
    /// The same for the same look.
    pub number: u64,
}

impl Worn {
    /// `own` as it is worn now, worked out once for each look.
    pub fn of(own: &Arranged, cx: &App) -> Self {
        thread_local!(static KNOWN: RefCell<Vec<Worn>> = const { RefCell::new(Vec::new()) });
        /// More than any page of Customize shows at once.
        const MOST: usize = 96;
        let (mode, themes) = (look::mode_of(own, cx), look::themes(cx));
        let mut hash = DefaultHasher::new();
        own.value().to_string().hash(&mut hash);
        (mode.name(), look::themes_at(cx)).hash(&mut hash);
        let number = hash.finish();
        let known = KNOWN.with_borrow(|known| {
            let known = known.iter().find(|worn| worn.number == number);
            known.cloned()
        });
        known.unwrap_or_else(|| {
            let (base, values) = vars::worn(own, mode, &themes);
            let worn = Self {
                own: Rc::new(own.clone()),
                base,
                apart: Apart::new(vars::named(values)),
                number,
            };
            KNOWN.with_borrow_mut(|known| {
                if known.len() >= MOST {
                    known.remove(0);
                }
                known.push(worn.clone());
            });
            worn
        })
    }

    /// The same for the look `own` as the window has it, which is asked for with every frame.
    pub fn of_own(own: &Rc<Arranged>, cx: &App) -> Self {
        type Last = (Rc<Arranged>, (look::Mode, u64), Worn);
        thread_local!(static LAST: RefCell<Option<Last>> = const { RefCell::new(None) });
        let around = (look::mode_of(own, cx), look::themes_at(cx));
        let is_same = |last: &&Last| Rc::ptr_eq(&last.0, own) && last.1 == around;
        let last =
            LAST.with_borrow(|last| last.as_ref().filter(is_same).map(|last| last.2.clone()));
        last.unwrap_or_else(|| {
            let worn = Self::of(own, cx);
            LAST.set(Some((own.clone(), around, worn.clone())));
            worn
        })
    }

    /// The outermost element of what is drawn in it.
    pub fn root(&self, cx: &App) -> El {
        kit::page_of(&self.own, self.base, !cx.reduce_motion())
            .attr_if(self.own.top.tabs, "data-tabs")
            .apart(self.apart.clone())
    }
}

/// How far the chats of the samples have come, for one that goes on.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Moment {
    pub passed: i64,
}

/// `sample` in the look `worn`, over `world`. `lies`: is told where the parts of a window lie.
pub fn draw(
    sample: Sample,
    worn: &Worn,
    world: &World,
    at: Moment,
    lies: Option<Lies>,
    cx: &App,
) -> El {
    let of = Of {
        own: &worn.own,
        world,
        now: cx.background_executor().now(),
        passed: at.passed,
        search: crate::frame::keys::of(crate::frame::keys::Does::Search, cx),
        opens: !matches!(sample, Sample::Window(Shows::Ended(_) | Shows::Now)),
        strictly: sample == Sample::Folds,
        lies,
    };
    world.begins();
    // Icons and prints have squares of their own in a look drawn in pixels.
    vars::drawn_as(&worn.own, || worn.root(cx).child(of.draw(sample)))
}
