//! Installers accept only a signature-verified package. Explicit restart and
//! idle quit have separate arguments on every platform.
use crate::{config, release::Package};
use std::path::Path;

pub(crate) trait Installer {
    fn apply(&self, profile: &Path, package: &Package, relaunch: bool) -> Result<(), ()>;
}

pub(crate) struct Native;

impl Installer for Native {
    fn apply(&self, profile: &Path, package: &Package, relaunch: bool) -> Result<(), ()> {
        if cfg!(test) || !config::private(profile) || !package.bundle.matches_bytes(package.bytes())
        {
            return Err(());
        }
        #[cfg(windows)]
        return windows::apply(profile, package, relaunch);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return unix::apply(package, relaunch);
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = relaunch;
            Err(())
        }
    }
}

#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
