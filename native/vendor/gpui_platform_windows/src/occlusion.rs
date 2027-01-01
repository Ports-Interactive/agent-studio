//! Whether other windows cover one, which Windows tells nobody. Browsers look at the windows above
//! their own for it (Chromium's NativeWindowOcclusionTracker), and so does this, by nearly the same
//! rules: a window counts as covering what is beneath it only where nothing beneath can show through.
use std::{
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        UI::WindowsAndMessaging::*,
    },
    core::BOOL,
};

/// How often a window in sight is looked at, and how often while something moves in it: to go through all other
/// windows can take as long as the display shows a frame.
const IN_SIGHT: Duration = Duration::from_millis(250);
const IN_MOTION: Duration = Duration::from_secs(2);
/// How often a covered one is, which shows what changed of it within this time of being uncovered.
const COVERED: Duration = Duration::from_millis(100);
/// For how many frames of the display one that came to the front is looked at with each, until it is in
/// sight: what covered it is moved behind it about then.
const COMES: u8 = 60;

/// Whether a window can be seen, which the vsync thread finds out, and its own thread asks for.
#[derive(Default)]
pub(crate) struct Seen {
    /// Only the vsync thread uses it.
    occlusion: parking_lot::Mutex<Occlusion>,
    /// For how many frames more it is looked at anew with each.
    comes: AtomicU8,
    /// Nobody could see it at some time since that was last asked.
    was_unseen: AtomicBool,
}

impl Seen {
    /// Whether `window` can be seen now, which its system presents where it is `presentable`. Something in it may
    /// move.
    pub(crate) fn is_seen(&self, window: HWND, presentable: bool, moves: bool) -> bool {
        let comes = self.comes.load(Ordering::Relaxed);
        let is_seen = presentable && {
            let mut occlusion = self.occlusion.lock();
            if comes > 0 {
                occlusion.looked = None;
            }
            !occlusion.is_covered(window, moves)
        };
        if comes > 0 {
            let left = if is_seen { 0 } else { comes - 1 };
            // One that came to the front again meanwhile is looked at for as long again.
            let [before, after] = [Ordering::Relaxed; 2];
            let _ = self.comes.compare_exchange(comes, left, before, after);
        }
        if !is_seen {
            self.was_unseen.store(true, Ordering::Relaxed);
        }
        is_seen
    }

    /// It came to the front, and shows what changed of it with the next frame.
    pub(crate) fn comes(&self) {
        self.comes.store(COMES, Ordering::Relaxed);
    }

    /// Whether nobody could see it at some time since this was last asked.
    pub(crate) fn was_unseen(&self) -> bool {
        self.was_unseen.swap(false, Ordering::Relaxed)
    }
}

/// Whether a window is covered, as it was last looked at.
#[derive(Default)]
struct Occlusion {
    covered: bool,
    looked: Option<Instant>,
}

impl Occlusion {
    fn is_covered(&mut self, window: HWND, moves: bool) -> bool {
        let every = match (self.covered, moves) {
            (true, _) => COVERED,
            (false, true) => IN_MOTION,
            (false, false) => IN_SIGHT,
        };
        if self.looked.is_none_or(|looked| looked.elapsed() >= every) {
            self.looked = Some(Instant::now());
            self.covered = is_covered(window);
        }
        self.covered
    }
}

/// What of a window is still in sight while those above it are gone through.
struct Sight {
    window: HWND,
    left: HRGN,
    covered: bool,
}

fn is_covered(window: HWND) -> bool {
    let Some(bounds) = bounds_of(window) else {
        return false;
    };
    unsafe {
        let [x, y, width, height] = [
            SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN,
            SM_CXVIRTUALSCREEN,
            SM_CYVIRTUALSCREEN,
        ]
        .map(|metric| GetSystemMetrics(metric));
        let screens = CreateRectRgn(x, y, x + width, y + height);
        let left = CreateRectRgnIndirect(&bounds);
        let shown = CombineRgn(Some(left), Some(left), Some(screens), RGN_AND);
        let _ = DeleteObject(screens.into());
        let mut sight = Sight {
            window,
            left,
            // Off every screen nobody sees it either, but it may be on its way back.
            covered: false,
        };
        if shown != NULLREGION && shown != RGN_ERROR {
            // The windows of this desktop, the one in front first. It answers with an error where it
            // is told to stop.
            let _ = EnumWindows(Some(goes_over), LPARAM(&raw mut sight as isize));
        }
        let _ = DeleteObject(left.into());
        sight.covered
    }
}

/// Takes what `other` covers from what is in sight, until nothing is or the window itself is reached.
unsafe extern "system" fn goes_over(other: HWND, sight: LPARAM) -> BOOL {
    let sight = unsafe { &mut *(sight.0 as *mut Sight) };
    if other == sight.window {
        return false.into();
    }
    if !hides_what_is_beneath(other) {
        return true.into();
    }
    let Some(bounds) = bounds_of(other) else {
        return true.into();
    };
    unsafe {
        let over = CreateRectRgnIndirect(&bounds);
        let left = CombineRgn(Some(sight.left), Some(sight.left), Some(over), RGN_DIFF);
        let _ = DeleteObject(over.into());
        sight.covered = left == NULLREGION;
    }
    (!sight.covered).into()
}

fn hides_what_is_beneath(window: HWND) -> bool {
    unsafe {
        if !crate::window::is_window_presentable(window) {
            return false;
        }
        let style = WINDOW_STYLE(GetWindowLongPtrW(window, GWL_STYLE) as u32);
        let extended = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        // Clicks fall through the first, and floating tools are often larger than what they show.
        if extended.contains(WS_EX_TRANSPARENT) || extended.contains(WS_EX_TOOLWINDOW) {
            return false;
        }
        // Menus and overlays, which may be clear in part. A game that fills the screen is one too,
        // and has the keyboard.
        if style.contains(WS_POPUP)
            && (extended.contains(WS_EX_NOREDIRECTIONBITMAP) || GetForegroundWindow() != window)
        {
            return false;
        }
        if extended.contains(WS_EX_LAYERED) {
            let (mut alpha, mut flags) = (0, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            let read =
                GetLayeredWindowAttributes(window, None, Some(&mut alpha), Some(&mut flags));
            let is_opaque = !flags.contains(LWA_COLORKEY)
                && (!flags.contains(LWA_ALPHA) || alpha == u8::MAX);
            if read.is_err() || !is_opaque {
                return false;
            }
        }
        // One cut to a shape is not its rectangle.
        let shape = CreateRectRgn(0, 0, 0, 0);
        let is_shaped = GetWindowRgn(window, shape) != RGN_ERROR;
        let _ = DeleteObject(shape.into());
        !is_shaped
    }
}

/// Where a window is on the screen, without the shadow and the clear edges around it.
fn bounds_of(window: HWND) -> Option<RECT> {
    let mut bounds = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut bounds).cast(),
            size_of::<RECT>() as u32,
        )
        // It knows nothing of the windows of a desktop that is not shown.
        .or_else(|_| GetWindowRect(window, &mut bounds))
    }
    .ok()?;
    (bounds.right > bounds.left && bounds.bottom > bounds.top).then_some(bounds)
}
