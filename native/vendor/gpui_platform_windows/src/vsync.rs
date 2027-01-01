use std::time::{Duration, Instant};

use anyhow::Result;
use gpui::FrameRequestSource;
use gpui_util::ResultExt;
use windows::Win32::Graphics::{
    Dwm::DwmFlush,
    Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput},
    Gdi::HMONITOR,
};

use crate::refresh_interval_of;

/// A wait that took this long was for a frame, whatever display it was for.
const VSYNC_INTERVAL_THRESHOLD: Duration = Duration::from_millis(1);
/// How long a display shows each frame where it does not tell.
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666); // ~60Hz

/// Waits for each frame of a display, from where that begins.
///
/// It waits for the display itself, as Chromium does, and for the compositor (`DwmFlush`) only where
/// no graphics card shows the display. The compositor tells of a frame once it has composed it, which
/// is some way into the display's own, and further the busier the computer is. What a window hands
/// over has to be there as the next one begins, and too little was left to draw it in.
pub(crate) struct VSyncProvider {
    /// Waits for the display it is given. Answers whether that could be waited for.
    wait: Box<dyn FnMut(HMONITOR) -> bool>,
    /// For how long a display shows each frame.
    frame: Box<dyn Fn(HMONITOR) -> Duration>,
    /// When the wait before began, where that was for a frame.
    before: Option<Instant>,
}

/// A display, and what it is waited for by.
struct Display {
    monitor: HMONITOR,
    /// Says whether the displays are still those this was found among.
    factory: IDXGIFactory1,
    /// None where no graphics card shows it, as a remote desktop's.
    output: Option<IDXGIOutput>,
}

impl Display {
    fn find(monitor: HMONITOR) -> Result<Self> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
        let adapters = (0..).map_while(|at| unsafe { factory.EnumAdapters1(at) }.ok());
        let mut outputs = adapters
            .flat_map(|adapter| (0..).map_while(move |at| unsafe { adapter.EnumOutputs(at) }.ok()));
        let output = outputs.find(|output| {
            unsafe { output.GetDesc() }.is_ok_and(|output| output.Monitor == monitor)
        });
        Ok(Self {
            monitor,
            factory,
            output,
        })
    }

    /// Waits for `monitor`, which is `found` anew where that was another, or the displays were.
    fn wait(found: &mut Option<Self>, monitor: HMONITOR) -> bool {
        let stands = found.as_ref().is_some_and(|display| {
            display.monitor == monitor && unsafe { display.factory.IsCurrent() }.as_bool()
        });
        if !stands {
            *found = Self::find(monitor).log_err();
        }
        match found.as_ref().and_then(|display| display.output.as_ref()) {
            Some(output) => unsafe { output.WaitForVBlank() }.is_ok(),
            None => unsafe { DwmFlush() }.is_ok(),
        }
    }
}

impl VSyncProvider {
    pub(crate) fn new() -> Self {
        let mut display = None;
        Self {
            wait: Box::new(move |monitor| Display::wait(&mut display, monitor)),
            frame: Box::new(|monitor| {
                refresh_interval_of(monitor).unwrap_or(DEFAULT_VSYNC_INTERVAL)
            }),
            before: None,
        }
    }

    /// Waits until `monitor` begins its next frame.
    pub(crate) fn wait_for_vsync(&mut self, monitor: HMONITOR) -> FrameRequestSource {
        let from = Instant::now();
        let waited = (self.wait)(monitor);
        if waited && self.was_for_a_frame(monitor, from, Instant::now()) {
            return FrameRequestSource::NativeCallback;
        }
        log::trace!("VSyncProvider::wait_for_vsync() took less time than expected");
        std::thread::sleep((self.frame)(monitor));
        self.before = None;
        FrameRequestSource::LocalSchedule
    }

    /// Whether a wait from `from` to `now` was for a frame. A display that sleeps or is unplugged has none, and
    /// waits for one are over at once. So is one for a frame now and then, where this thread got its turn late
    /// for the frame before. But that one came after the wait for it began, and was shown for as long as any.
    fn was_for_a_frame(&mut self, monitor: HMONITOR, from: Instant, now: Instant) -> bool {
        let before = self.before.replace(from);
        let took = now - from;
        if took >= VSYNC_INTERVAL_THRESHOLD {
            return true;
        }
        let frame = (self.frame)(monitor);
        // A mode tells its rate in whole hertz, as 59 for 59.94.
        let passed = |before| now - before >= frame * 9 / 10;
        took >= frame / 4 || before.is_some_and(passed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_micros(4_167);

    fn provider(waited: bool, frame: Duration) -> VSyncProvider {
        VSyncProvider {
            wait: Box::new(move |_| {
                std::thread::sleep(VSYNC_INTERVAL_THRESHOLD * 2);
                waited
            }),
            frame: Box::new(move |_| frame),
            before: None,
        }
    }

    #[test]
    fn successful_wait_reports_native_callback() {
        let mut provider = provider(true, FRAME);
        for _ in 0..3 {
            let source = provider.wait_for_vsync(HMONITOR::default());
            assert_eq!(source, FrameRequestSource::NativeCallback);
        }
    }

    #[test]
    fn failed_wait_reports_local_schedule_even_after_threshold() {
        let source = provider(false, FRAME).wait_for_vsync(HMONITOR::default());
        assert_eq!(source, FrameRequestSource::LocalSchedule);
    }

    /// Which of some waits were for a frame of a display that shows each for `frame`: each began so many
    /// microseconds after the one before was over, and took so many.
    fn frames(frame: Duration, waits: &[[u64; 2]]) -> Vec<bool> {
        let (mut provider, mut now) = (provider(true, frame), Instant::now());
        let was = waits.iter().map(|[after, took]| {
            let from = now + Duration::from_micros(*after);
            now = from + Duration::from_micros(*took);
            let was = provider.was_for_a_frame(HMONITOR::default(), from, now);
            if !was {
                provider.before = None;
            }
            was
        });
        was.collect()
    }

    /// However much is done between them: the first is taken for a frame that was heard of late.
    #[test]
    fn waits_that_are_over_at_once_are_for_no_frame() {
        for work in [20, 650, 1_500, 3_000] {
            let waits = [[100, 4_067], [100, 4_067], [work, 5], [work, 5], [work, 5]];
            assert_eq!(frames(FRAME, &waits), [true, true, true, false, false]);
        }
        let in_turn = [[100, 4_067], [10, 2], [999, 2], [10, 2], [999, 2]];
        assert_eq!(frames(FRAME, &in_turn), [true, true, false, false, false]);
    }

    /// The next frame is only a moment away then, and is not to be waited past.
    #[test]
    fn a_frame_soon_after_one_heard_of_late_counts() {
        let late = [[100, 4_067], [100, 7_900], [50, 285], [100, 4_067]];
        assert_eq!(frames(FRAME, &late), [true; 4]);
        // As where something else kept this thread from its next wait.
        let busy = [[100, 4_067], [4_000, 167], [3_900, 267], [100, 4_067]];
        assert_eq!(frames(FRAME, &busy), [true; 4]);
    }

    #[test]
    fn a_display_that_wakes_is_heard_of_at_once() {
        let wakes = [[100, 5], [0, 5], [0, 1_300], [100, 4_067]];
        assert_eq!(frames(FRAME, &wakes), [false, false, true, true]);
        // One that is done with a frame before a wait is taken for long.
        let fast = Duration::from_millis(1);
        let wakes = [[100, 5], [0, 400], [100, 900], [100, 900]];
        assert_eq!(frames(fast, &wakes), [false, true, true, true]);
    }
}
