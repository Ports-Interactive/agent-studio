//! Frame requests cross from the window thread to the compositor clock.
//! An invalidated region can be validated by a still-running WM_PAINT. Never
//! consume a request at vsync. Only a paint which can service it may do that.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(crate) struct FrameDemand {
    requested: AtomicBool,
    interaction: AtomicBool,
    moving: AtomicBool,
}

impl FrameDemand {
    pub fn request(&self) {
        self.requested.store(true, Ordering::Release);
    }

    pub fn pending(&self) -> bool {
        self.requested.load(Ordering::Acquire)
            || self.interaction.load(Ordering::Acquire)
            || self.moving.load(Ordering::Acquire)
    }

    pub fn begin_paint(&self) {
        self.requested.swap(false, Ordering::AcqRel);
    }

    // Direct Manipulation runs in manual-update mode. Keep ticking through
    // contact, inertia and the final reset, even without a GPUI animation.
    pub fn interaction(&self, active: bool) {
        self.interaction.store(active, Ordering::Release);
        self.request();
    }

    pub fn motion(&self, active: bool) {
        self.moving.store(active, Ordering::Release);
        self.request();
    }
}
