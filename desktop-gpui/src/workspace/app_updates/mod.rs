//! The bundled changelog is on both devices. Only the desktop subscribes to
//! updates, and it never accepts a remote host's restart or channel settings.
use super::*;
mod about;
mod changelog;
#[cfg(not(target_family = "wasm"))]
mod desktop;

#[derive(Default)]
pub(super) struct Updates {
    about: about::About,
    #[cfg(not(target_family = "wasm"))]
    app: desktop::Desktop,
}

impl Updates {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn cancel_exit(&mut self) {
        self.app.cancel_exit();
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn retire(&mut self) {
        self.app.retire();
    }
    fn version(&self) -> &str {
        #[cfg(not(target_family = "wasm"))]
        if let Some(current) = self.app.version() {
            return current;
        }
        env!("CARGO_PKG_VERSION")
    }
    pub(super) fn about_report(&self) -> Value {
        self.about.report()
    }
}
