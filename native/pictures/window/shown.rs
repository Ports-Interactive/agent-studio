//! Asks the system how far the display is with a window's frames (`agent_studio_native::display`).
use agent_studio_native::display::{Compositor, Told};
use gpui_kit::Window;

/// What was asked so far of a window.
#[derive(Default)]
pub struct Asks {
    compositor: Compositor,
    /// The last frame of the compositor's own that it told of.
    #[cfg(windows)]
    told: Option<u64>,
}

impl Asks {
    /// What the system tells as the window is free to draw. None where it tells nothing of that, as a Mac does.
    pub fn told(&mut self, window: &Window) -> Option<Told> {
        let frames = window.shown_frames()?;
        #[cfg(windows)]
        self.follow(frames.refresh);
        Some(Told {
            frames,
            missed: self.compositor.missed,
        })
    }

    /// Goes through what the compositor did since it was asked last. Windows tells of that from 11 on, which these checks need.
    #[cfg(windows)]
    fn follow(&mut self, refresh: u32) {
        use windows::Win32::Graphics::DirectComposition::{
            COMPOSITION_FRAME_ID_COMPLETED, DCompositionGetFrameId,
        };
        // SAFETY: asks for a number.
        let last = unsafe { DCompositionGetFrameId(COMPOSITION_FRAME_ID_COMPLETED) };
        let Ok(last) = last else { return };
        let from = self.told.replace(last).map_or(last, |told| told + 1);
        for frame in from.max(last.saturating_sub(KEPT))..=last {
            if let Some((refresh, late)) = brought(frame, refresh) {
                self.compositor.brought(refresh, late);
            }
        }
    }
}

/// Of no more of its frames than some 300 the compositor still tells.
#[cfg(windows)]
const KEPT: u64 = 300;

/// With which frame of the display the compositor brought the one of its own with this number, and how many later than it
/// was for. Each display counts its own: the window's is the one whose count is near `refresh`.
#[cfg(windows)]
fn brought(frame: u64, refresh: u32) -> Option<(u32, u32)> {
    use windows::Win32::Graphics::DirectComposition::{
        COMPOSITION_FRAME_STATS, COMPOSITION_TARGET_ID, DCompositionGetStatistics,
        DCompositionGetTargetStatistics,
    };
    let (mut told, mut count) = (COMPOSITION_FRAME_STATS::default(), 0);
    let mut displays = vec![COMPOSITION_TARGET_ID::default(); 4];
    loop {
        let (most, into) = (displays.len() as u32, Some(displays.as_mut_ptr()));
        // SAFETY: it fills in no more of `displays` than there are.
        unsafe { DCompositionGetStatistics(frame, &mut told, most, into, Some(&mut count)) }
            .ok()?;
        if count <= most {
            break;
        }
        displays.resize(count as usize, COMPOSITION_TARGET_ID::default());
    }
    let on = displays[..count as usize].iter();
    // SAFETY: the displays are those it has just told of.
    let on = on.filter_map(|on| unsafe { DCompositionGetTargetStatistics(frame, on) }.ok());
    let brought = on
        .map(|on| on.completedStats)
        .filter(|on| on.refreshCount > 0);
    let own = brought.min_by_key(|on| on.refreshCount.abs_diff(refresh))?;
    let late = own.time.saturating_sub(told.targetTime) as f64 / told.framePeriod.max(1) as f64;
    Some((own.refreshCount, late.round() as u32))
}
