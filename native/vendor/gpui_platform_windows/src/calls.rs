//! How the window's thread hears that the display begins a frame, and that something was dispatched to it.
//!
//! A message goes through the system's window manager, which has one lock for all programs. On a full computer
//! one of low priority may hold that and wait for a processor itself, and whoever sends a message, takes one or
//! answers one waits with it: every tenth frame began more than 4 ms late there, and some 50 ms. An event has no
//! part in that. So the thread's own loop is called by one, and while something moves it waits for nothing else.
//! Only where another loop runs on the thread, which hears messages alone, is it told by those.
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use anyhow::{Context as _, Result};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    UI::WindowsAndMessaging::{
        MSG_WAIT_FOR_MULTIPLE_OBJECTS_EX_FLAGS, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx,
        QS_ALLINPUT,
    },
};

/// For how many milliseconds the next frame of what moves is waited for, without a look at messages. The slowest
/// displays have one within that, and the thread that waits for them may have to be answered itself: of a graphics
/// device that was lost it tells by a message that it waits for.
const LONGEST: u32 = 60;

/// Where the window's thread is, for who has something to tell it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Hears {
    /// Nobody waits for the display, and it hears messages alone.
    Messages,
    /// In its loop, which hears the event.
    Event,
    /// In a message that its loop took, or in something that was dispatched: soon it is back in its loop.
    Busy,
    /// In a loop of somebody else's that began there, as the system's while a window is moved or a question is
    /// asked: that hears messages alone.
    OtherLoop,
}

/// Through how many frames of the display the thread may be in one thing until that is taken for another loop: in
/// what its own loop began, and in what seems to be that loop itself.
const BUSY: u32 = 4;
const UNHEARD: u32 = 24;

/// What the thread was in as the display last began a frame, and through how many it is by now.
#[derive(Default)]
pub(crate) struct Watch {
    step: u32,
    frames: u32,
}

pub(crate) struct Calls {
    /// Has the thread's loop go round once more. It stays set until that hears it.
    event: HANDLE,
    hears: AtomicU8,
    /// Goes up with each thing the thread begins.
    step: AtomicU32,
    /// The display began a frame, and some window is to be drawn for it.
    asked: AtomicBool,
    /// Something moves by itself, and its next frame is waited for.
    moves: AtomicBool,
}

// SAFETY: any thread may set an event or wait for it.
unsafe impl Send for Calls {}
unsafe impl Sync for Calls {}

impl Calls {
    pub(crate) fn new() -> Result<Self> {
        let event = unsafe { CreateEventW(None, false, false, None) };
        Ok(Self {
            event: event.context("creating the event that calls the window's thread")?,
            hears: AtomicU8::new(Hears::Messages as u8),
            step: AtomicU32::new(0),
            asked: AtomicBool::new(false),
            moves: AtomicBool::new(false),
        })
    }

    pub(crate) fn hears(&self) -> Hears {
        match self.hears.load(Ordering::SeqCst) {
            0 => Hears::Messages,
            1 => Hears::Event,
            2 => Hears::Busy,
            _ => Hears::OtherLoop,
        }
    }

    /// The thread begins something else, in which it hears this.
    pub(crate) fn now_hears(&self, hears: Hears) {
        self.step.fetch_add(1, Ordering::SeqCst);
        self.hears.store(hears as u8, Ordering::SeqCst);
    }

    /// Looks, with each frame of the display, whether the thread has been in one thing for so long that another
    /// loop may have begun in it. Answers whether that is found now, or was known.
    pub(crate) fn is_away(&self, watch: &mut Watch) -> bool {
        let step = self.step.load(Ordering::SeqCst);
        watch.frames = if step == watch.step {
            watch.frames + 1
        } else {
            0
        };
        watch.step = step;
        let hears = self.hears();
        let most = match hears {
            Hears::Messages | Hears::OtherLoop => return true,
            Hears::Busy => BUSY,
            Hears::Event => UNHEARD,
        };
        // Unless it has just begun something else.
        let [now, before] = [Hears::OtherLoop, hears].map(|hears| hears as u8);
        let [done, not] = [Ordering::SeqCst; 2];
        watch.frames >= most && self.hears.compare_exchange(before, now, done, not).is_ok()
    }

    /// Has the thread's loop go round.
    pub(crate) fn call(&self) {
        let _ = unsafe { SetEvent(self.event) };
    }

    /// Has it draw what the display asks for.
    pub(crate) fn ask(&self) {
        self.asked.store(true, Ordering::SeqCst);
        self.call();
    }

    pub(crate) fn is_asked(&self) -> bool {
        self.asked.load(Ordering::SeqCst)
    }

    /// Whether it was asked, which it answers now.
    pub(crate) fn take_asked(&self) -> bool {
        self.asked.swap(false, Ordering::SeqCst)
    }

    pub(crate) fn moves(&self) -> bool {
        self.moves.load(Ordering::Relaxed)
    }

    pub(crate) fn now_moves(&self, moves: bool) {
        self.moves.store(moves, Ordering::Relaxed);
    }

    /// Nobody can see a window any more, so that what moves in one is asked for no frame.
    pub(crate) fn nothing_shows(&self) {
        if self.moves.swap(false, Ordering::Relaxed) {
            self.call();
        }
    }

    /// Waits until it is called. While nothing moves a message ends that too, or only one that is yet to come, where
    /// `for_new`. Answers whether one did.
    pub(crate) fn wait(&self, for_new: bool) -> bool {
        if self.moves() {
            if unsafe { WaitForSingleObject(self.event, LONGEST) } != WAIT_OBJECT_0 {
                self.now_moves(false);
            }
            return false;
        }
        let events = Some(std::slice::from_ref(&self.event));
        let flags = match for_new {
            true => MSG_WAIT_FOR_MULTIPLE_OBJECTS_EX_FLAGS(0),
            false => MWMO_INPUTAVAILABLE,
        };
        let ended = unsafe { MsgWaitForMultipleObjectsEx(events, INFINITE, QS_ALLINPUT, flags) };
        ended != WAIT_OBJECT_0
    }
}

impl Drop for Calls {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.event) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// With which frame of the display it is found that another loop runs, where the thread began something that
    /// it is in since.
    fn found(hears: Hears) -> Option<u32> {
        let (calls, mut watch) = (Calls::new().unwrap(), Watch::default());
        calls.now_hears(hears);
        let found = (0..100).find(|_| calls.is_away(&mut watch));
        assert_eq!(found.is_some(), calls.is_away(&mut watch));
        found
    }

    #[test]
    fn another_loop_is_found_by_how_long_the_thread_is_in_one_thing() {
        assert_eq!(found(Hears::Messages), Some(0));
        assert_eq!(found(Hears::OtherLoop), Some(0));
        assert_eq!(found(Hears::Busy), Some(BUSY));
        assert_eq!(found(Hears::Event), Some(UNHEARD));
    }

    #[test]
    fn a_thread_that_goes_on_is_in_no_other_loop() -> Result<()> {
        let (calls, mut watch) = (Calls::new()?, Watch::default());
        for hears in [Hears::Busy, Hears::Event].repeat(40) {
            calls.now_hears(hears);
            assert!((0..BUSY).all(|_| !calls.is_away(&mut watch)), "{hears:?}");
            assert_eq!(calls.hears(), hears);
        }
        // Back from one it hears the event again.
        calls.now_hears(Hears::Busy);
        assert!((0..=BUSY).any(|_| calls.is_away(&mut watch)));
        assert_eq!(calls.hears(), Hears::OtherLoop);
        calls.now_hears(Hears::Event);
        assert!(!calls.is_away(&mut watch));
        Ok(())
    }

    #[test]
    fn a_call_is_heard_however_early_it_came() -> Result<()> {
        let calls = Calls::new()?;
        for moves in [true, false] {
            calls.now_moves(moves);
            calls.ask();
            assert!(!calls.wait(false), "a message ended it");
            assert_eq!((calls.take_asked(), calls.is_asked()), (true, false));
            assert_eq!(calls.moves(), moves);
        }
        Ok(())
    }

    /// As one that is minimized while something in it moves.
    #[test]
    fn a_window_that_is_asked_for_nothing_any_more_hears_messages_again() -> Result<()> {
        let calls = Calls::new()?;
        calls.now_moves(true);
        calls.nothing_shows();
        assert!(!calls.moves());
        assert!(!calls.wait(false), "a message ended it");
        // And where nobody says so.
        calls.now_moves(true);
        let began = Instant::now();
        calls.wait(false);
        assert!(began.elapsed() >= Duration::from_millis(40));
        assert!(!calls.moves());
        Ok(())
    }
}
