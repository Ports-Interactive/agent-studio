//! How this copy was installed, which decides what can replace it. The bundler writes it into the
//! executable as it makes each package, over the marker Tauri's own apps carry (tauri-utils'
//! platform.rs), which is why it is spelled as theirs.

/// Read only through `kind`: `mut` and a volatile read keep the compiler from taking the marker for
/// what it is here.
#[used]
static mut __TAURI_BUNDLE_TYPE: &str = "__TAURI_BUNDLE_TYPE_VAR_UNK";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bundle {
    Nsis,
    Msi,
    /// The macOS app, from its disk image or its archive.
    App,
    /// A package of a Linux distribution, which its own manager replaces.
    Linux,
}

impl Bundle {
    /// How a release names its package of this kind.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nsis => "nsis",
            Self::Msi => "msi",
            Self::App => "app",
            Self::Linux => "linux",
        }
    }
}

/// The package this copy came in, or none when it runs as it was built.
pub fn kind() -> Option<Bundle> {
    // SAFETY: nothing writes it while the program runs.
    of(unsafe { std::ptr::read_volatile(&raw const __TAURI_BUNDLE_TYPE) })
}

fn of(marker: &str) -> Option<Bundle> {
    match marker.strip_prefix("__TAURI_BUNDLE_TYPE_VAR_")? {
        "NSS" => Some(Bundle::Nsis),
        "MSI" => Some(Bundle::Msi),
        "DEB" | "RPM" | "APP" => Some(Bundle::Linux),
        _ if cfg!(target_os = "macos") => Some(Bundle::App),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundlers_marker_tells_the_package() {
        assert_eq!(of("__TAURI_BUNDLE_TYPE_VAR_NSS"), Some(Bundle::Nsis));
        assert_eq!(of("__TAURI_BUNDLE_TYPE_VAR_MSI"), Some(Bundle::Msi));
        assert_eq!(of("__TAURI_BUNDLE_TYPE_VAR_DEB"), Some(Bundle::Linux));
        if !cfg!(target_os = "macos") {
            assert_eq!(of("__TAURI_BUNDLE_TYPE_VAR_UNK"), None);
            // Nothing packed the tests.
            assert_eq!(kind(), None);
        }
    }
}
