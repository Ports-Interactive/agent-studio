//! One clock for every live elapsed time (src/lib/clock.ts): whatever draws one reads the same tick,
//! so no two show different seconds, and it ticks only while something on screen reads it.
use crate::format::{self, Millis};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task};
use std::{cell::Cell, time::Duration};

pub struct Clock {
    now: Millis,
    /// Something drew the time since the last tick.
    read: Cell<bool>,
    ticking: Option<Task<()>>,
    /// A picture's clock stands still.
    still: bool,
    /// How far apart its ticks are.
    every: Duration,
}

/// When a clock that stands still does, for a picture or a test. It is kept beside the clock, as reading
/// that has whatever does so drawn again with each tick.
struct Still(Millis);

impl Global for Still {}

/// The time now, for what is worked out rather than drawn.
pub fn now(cx: &App) -> Millis {
    cx.try_global::<Still>().map_or_else(format::now, |still| still.0)
}

/// How far apart the ticks of the one that elapsed times read are.
const SECOND: Duration = Duration::from_secs(1);

impl Clock {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            now: format::now(),
            read: Cell::new(false),
            ticking: None,
            still: false,
            every: SECOND,
        })
    }

    /// One that ticks only so often, for what changes with minutes: whatever reads it is drawn again
    /// that much less.
    pub fn paced(&self, every: Duration) -> Self {
        Self {
            now: if self.still { self.now } else { format::now() },
            read: Cell::new(false),
            ticking: None,
            still: self.still,
            every,
        }
    }

    /// One that stands at `now`, for a picture or a test.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn still(now: Millis, cx: &mut App) -> Entity<Self> {
        cx.set_global(Still(now));
        cx.new(|_| Self {
            now,
            read: Cell::new(false),
            ticking: None,
            still: true,
            every: SECOND,
        })
    }

    /// Has a clock that stands go to `now`, as time passes in a test.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn put(&mut self, now: Millis, cx: &mut Context<Self>) {
        self.now = now;
        cx.set_global(Still(now));
        cx.notify();
    }

    /// The time now, for what is being drawn, which is drawn again each second while it is on
    /// screen.
    pub fn read(clock: &Entity<Self>, cx: &mut App) -> Millis {
        let state = clock.read(cx);
        state.read.set(true);
        if state.still || state.ticking.is_some() {
            return state.now;
        }
        clock.update(cx, |clock, cx| {
            clock.now = format::now();
            clock.tick(cx);
            clock.now
        })
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let every = self.every;
        self.ticking = Some(cx.spawn(async move |clock, cx| {
            loop {
                cx.background_executor().timer(every).await;
                let goes_on = clock.update(cx, |clock, cx| {
                    if !clock.read.replace(false) {
                        clock.ticking = None;
                        return false;
                    }
                    clock.now = format::now();
                    cx.notify();
                    true
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        }));
    }
}
