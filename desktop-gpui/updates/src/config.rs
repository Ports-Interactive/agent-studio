use crate::{Channel, INVALID_MANIFEST, release};
use reqwest::Url;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path};

pub const VERSION: &str = env!("STUDIO_GPUI_VERSION");
const STABLE: &str = "/releases/latest/download/latest.json";
const BETA: &str = "/releases/download/beta-channel/latest.json";
const PROFILE: &str = "Updates are off in verification profiles.";
const UNBUNDLED: &str =
    "This copy was not installed from a release package, so it cannot update itself.";
const SETTINGS: &str = "updates.json";

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Mode {
    Native,
    Server,
    Verification,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Bundle {
    Nsis,
    Msi,
    AppImage,
    Mac,
}

impl Bundle {
    pub fn target(self, arch: &str) -> Result<&'static str, &'static str> {
        match (self, arch) {
            (Self::Nsis, "x86_64") => Ok("windows-x86_64-nsis"),
            (Self::Msi, "x86_64") => Ok("windows-x86_64-msi"),
            (Self::AppImage, "x86_64") => Ok("linux-x86_64-appimage"),
            (Self::Mac, "x86_64") => Ok("darwin-x86_64-app"),
            (Self::Mac, "aarch64") => Ok("darwin-aarch64-app"),
            _ => Err(crate::TARGET_MISSING),
        }
    }

    pub fn name(self, version: &Version) -> String {
        let suffix = match self {
            Self::Nsis => "x64-setup.exe",
            Self::Msi => "x64_en-US.msi",
            Self::AppImage => "amd64.AppImage",
            Self::Mac => "universal.app.tar.gz",
        };
        format!("Agent-Studio_{version}_{suffix}")
    }

    pub fn matches_bytes(self, bytes: &[u8]) -> bool {
        match self {
            Self::Nsis => bytes.starts_with(b"MZ"),
            Self::Msi => bytes.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
            Self::AppImage => bytes.starts_with(b"\x7fELF") && bytes.get(8..11) == Some(b"AI\x02"),
            Self::Mac => bytes.starts_with(b"\x1f\x8b\x08"),
        }
    }
}

fn eligibility(
    mode: Mode,
    development: bool,
    version: &str,
    platform: &str,
    bundle: Option<&str>,
) -> Result<Bundle, &'static str> {
    match mode {
        Mode::Server => return Err("This server's releases are installed by its updater."),
        Mode::Verification => return Err(PROFILE),
        Mode::Native => {}
    }
    if development || release::version(version).is_err() {
        return Err("Updates are off in development builds.");
    }
    match (platform, bundle) {
        ("windows", Some("nsis")) => Ok(Bundle::Nsis),
        ("windows", Some("msi")) => Ok(Bundle::Msi),
        ("linux", Some("appimage")) => Ok(Bundle::AppImage),
        ("macos", Some("app")) => Ok(Bundle::Mac),
        ("linux", Some("deb" | "rpm")) => Err(
            "Linux packages update with a new download. Use the AppImage for automatic updates.",
        ),
        _ => Err(UNBUNDLED),
    }
}

#[derive(Clone)]
pub(crate) struct Config {
    pub current: Version,
    pub repository: String,
    pub public_key: String,
    pub bundle: Bundle,
    pub target: &'static str,
}

impl Config {
    fn package(mode: Mode) -> Result<Bundle, &'static str> {
        let bundle = eligibility(
            mode,
            cfg!(debug_assertions),
            VERSION,
            std::env::consts::OS,
            option_env!("STUDIO_GPUI_BUNDLE"),
        )?;
        if cfg!(test) {
            return Err(PROFILE);
        }
        Ok(bundle)
    }
    pub fn packaged(mode: Mode) -> bool {
        Self::package(mode).is_ok()
    }
    pub fn installed(root: &Path, mode: Mode) -> Result<Self, &'static str> {
        let bundle = Self::package(mode)?;
        if !private(root) {
            return Err(PROFILE);
        }
        Self::new(bundle, release::version(VERSION)?, std::env::consts::ARCH)
    }

    fn new(bundle: Bundle, current: Version, arch: &str) -> Result<Self, &'static str> {
        // Read the public release contract at build time. None of these values
        // comes from a profile, environment override or response object.
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../src-tauri/tauri.conf.json"))
                .map_err(|_| INVALID_MANIFEST)?;
        let updater = &config["plugins"]["updater"];
        if updater["requireSignedVersion"] != true || updater["windows"]["installMode"] != "passive"
        {
            return Err(INVALID_MANIFEST);
        }
        let key = updater["pubkey"].as_str().ok_or(INVALID_MANIFEST)?;
        release::key(key).map_err(|_| INVALID_MANIFEST)?;
        let repository = updater["endpoints"][0]
            .as_str()
            .and_then(|url| url.strip_suffix(STABLE))
            .ok_or(INVALID_MANIFEST)?;
        let url = Url::parse(repository).map_err(|_| INVALID_MANIFEST)?;
        if url.origin().ascii_serialization() != "https://github.com"
            || url.as_str() != repository
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path().trim_start_matches('/').split('/').count() != 2
        {
            return Err(INVALID_MANIFEST);
        }
        Ok(Self {
            current,
            repository: repository.to_owned(),
            public_key: key.to_owned(),
            bundle,
            target: bundle.target(arch)?,
        })
    }

    pub fn endpoint(&self, channel: Channel) -> String {
        let suffix = match channel {
            Channel::Stable => STABLE,
            Channel::Beta => BETA,
        };
        format!("{}{suffix}", self.repository)
    }
}

/// Check markers again before mutating an existing device preference. The
/// profile lock and top-level validation belong to the host process.
pub(super) fn private(root: &Path) -> bool {
    let regular = |name: &str| fs::symlink_metadata(root.join(name)).is_ok_and(|m| m.is_file());
    regular(".studio-gpui")
        && regular(".studio-native")
        && [".studio-qa", ".studio-installed-clis"]
            .iter()
            .all(|name| root.join(name).try_exists().is_ok_and(|present| !present))
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Settings {
    channel: Channel,
}

pub(crate) fn channel(root: &Path) -> Channel {
    let path = root.join(SETTINGS);
    if !private(root) || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
        return Channel::Stable;
    }
    fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Settings>(&data).ok())
        .unwrap_or_default()
        .channel
}

pub(crate) fn save(root: &Path, channel: Channel) -> Result<(), &'static str> {
    const FAILED: &str = "Cannot save the update settings";
    if !private(root) {
        return Err(PROFILE);
    }
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| FAILED)?;
    let data = serde_json::to_vec(&Settings { channel }).map_err(|_| FAILED)?;
    file.write_all(&data).map_err(|_| FAILED)?;
    file.as_file().sync_all().map_err(|_| FAILED)?;
    file.persist(root.join(SETTINGS)).map_err(|_| FAILED)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_an_eligible_installed_bundle_and_numeric_release_build() {
        for (os, package, expected) in [
            ("windows", "nsis", Bundle::Nsis),
            ("windows", "msi", Bundle::Msi),
            ("linux", "appimage", Bundle::AppImage),
            ("macos", "app", Bundle::Mac),
        ] {
            assert_eq!(
                eligibility(Mode::Native, false, "2.0.1", os, Some(package)),
                Ok(expected)
            );
            for (mode, debug, version) in [
                (Mode::Verification, false, "2.0.1"),
                (Mode::Server, false, "2.0.1"),
                (Mode::Native, true, "2.0.1"),
                (Mode::Native, false, "2.0.0-dev.1"),
            ] {
                assert!(eligibility(mode, debug, version, os, Some(package)).is_err());
            }
        }
        assert_eq!(
            eligibility(Mode::Native, false, "2.0.1", "windows", None),
            Err(UNBUNDLED)
        );
        assert!(eligibility(Mode::Native, false, "2.0.1", "windows", Some("appimage")).is_err());
        assert!(
            eligibility(Mode::Native, false, "2.0.1", "linux", Some("deb"))
                .unwrap_err()
                .contains("AppImage")
        );
    }

    #[test]
    fn production_config_matches_the_existing_signed_release_contract() {
        let config = Config::new(Bundle::Nsis, Version::new(2, 0, 0), "x86_64").unwrap();
        assert_eq!(
            config.endpoint(Channel::Stable),
            "https://github.com/Ports-Interactive/agent-studio/releases/latest/download/latest.json"
        );
        assert_eq!(
            config.endpoint(Channel::Beta),
            "https://github.com/Ports-Interactive/agent-studio/releases/download/beta-channel/latest.json"
        );
        assert_eq!(config.target, "windows-x86_64-nsis");
        assert_eq!(Bundle::Mac.target("aarch64").unwrap(), "darwin-aarch64-app");
        assert!(Bundle::Msi.target("aarch64").is_err());
    }
}
