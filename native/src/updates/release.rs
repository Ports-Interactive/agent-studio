//! A release as its feed describes it (`latest.json`, as Tauri's updater reads it for 1.x), and
//! the check that a downloaded package is the one it was signed as.
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::{Deserialize, Deserializer, de};
use std::collections::HashMap;
use url::Url;

#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    #[serde(alias = "name", deserialize_with = "version")]
    pub version: Version,
    pub notes: Option<String>,
    platforms: HashMap<String, Package>,
}

/// What a release holds for one kind of installation.
#[derive(Clone, Debug, Deserialize)]
pub struct Package {
    pub url: Url,
    pub signature: String,
}

fn version<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Version, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.trim_start_matches('v')
        .parse()
        .map_err(de::Error::custom)
}

impl Release {
    /// The package that replaces an installation of `kind` on `system`, such as `windows-x86_64`:
    /// its own, or the system's only one.
    pub fn package(&self, system: &str, kind: &str) -> Option<&Package> {
        self.platforms
            .get(&format!("{system}-{kind}"))
            .or_else(|| self.platforms.get(system))
    }
}

/// How a feed names this system.
pub fn system() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

/// What a package fails its check with. The feed is not signed, only the package is, with the
/// version it was made as: without the last one, a feed could announce a new version and hand over
/// an older package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Untrusted {
    /// The key or the signature cannot be read.
    Unreadable,
    /// The key did not sign these bytes.
    Unsigned,
    /// The signature names no version.
    NoVersion,
    /// It was signed as another version.
    OtherVersion,
}

/// Checks that `key` signed `bytes`, as `version`. The key and the signature come as Tauri writes
/// them: minisign's own files, in base64.
pub fn verify(
    bytes: &[u8],
    signature: &str,
    key: &str,
    version: &Version,
) -> Result<(), Untrusted> {
    let text = |encoded: &str| {
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| Untrusted::Unreadable)?;
        String::from_utf8(bytes).map_err(|_| Untrusted::Unreadable)
    };
    let key = PublicKey::decode(&text(key)?).map_err(|_| Untrusted::Unreadable)?;
    let signature = Signature::decode(&text(signature)?).map_err(|_| Untrusted::Unreadable)?;
    key.verify(bytes, &signature, true)
        .map_err(|_| Untrusted::Unsigned)?;
    // The comment is signed too, which only the check above tells.
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .ok_or(Untrusted::NoVersion)?;
    match signed.trim_start_matches('v').parse::<Version>() {
        Ok(signed) if signed == *version => Ok(()),
        _ => Err(Untrusted::OtherVersion),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A key made for these tests alone, and what it signed: this text, as version 2.0.1 and as
    // none.
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEExREFDMDcyMkI2N0U2REMKUldUYzVtY3Jjc0Rhb1JrNThqejl2SFBHUytTejh4cnlEeTg4aHcrQ2Zsakg3RG9JLzZvWC9oRUMK";
    const PACKAGE: &[u8] = b"MZ a new release";
    const SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUYzVtY3Jjc0Rhb2I0ZW93UHdnd24zck9RcDlMenlVUTlDam5DL1NpY0JPamxHZHY5dEV5MlNnOHJWTW5wdFhKOThRTkVHN3U2eS9VaVJoaTNZQWcyTk94NE1qQStUWkFrPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3OTA5NDIyCWZpbGU6cGFja2FnZS5leGUJdmVyc2lvbjoyLjAuMQp2eVFyeS9GUnhraER4cFNMRkFDYjVuT04vWjZqandlMWxkTzBxVmpEZ200MEdTQWNIZ3R4QU8vZ0JNTGlqZlYxcktPLzk0ZnRka090ZmxCckd4c3RBZz09Cg==";
    const VERSIONLESS: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUYzVtY3Jjc0Rhb2ZoZmpNK1FuZHFHNktGOUwxamRIWTlkQVFDQmpsUllGbHFHTklabmg1MWFPcnNpaG01cUJXc1NBWmo1L0V2dUNYZW1DZWpaYU9LSGY3ZHZrOHBTQ2djPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3OTA5NDIzCWZpbGU6cGFja2FnZS5leGUKMVdaQWdnWmRTeXd6TkM3VHlSVVVIVVJUVHh3ODIzKzFXQ2VaRFczYXBPQWgvZy9qblF3dlJPOHlkV3F5U2V0V2h2NE5SOTBUUUJZaGZJUHQxM0g1Qnc9PQo=";

    fn check(bytes: &[u8], signature: &str, version: &str) -> Result<(), Untrusted> {
        verify(bytes, signature, KEY, &version.parse().unwrap())
    }

    #[test]
    fn only_the_package_signed_as_its_version_is_trusted() {
        assert_eq!(check(PACKAGE, SIGNED, "2.0.1"), Ok(()));
        assert_eq!(
            check(b"MZ another one..", SIGNED, "2.0.1"),
            Err(Untrusted::Unsigned)
        );
        // A feed that announces a newer version over an older package.
        assert_eq!(
            check(PACKAGE, SIGNED, "2.0.2"),
            Err(Untrusted::OtherVersion)
        );
        assert_eq!(
            check(PACKAGE, VERSIONLESS, "2.0.1"),
            Err(Untrusted::NoVersion)
        );
        assert_eq!(
            check(PACKAGE, "nonsense", "2.0.1"),
            Err(Untrusted::Unreadable)
        );
        // The version the app was built for is not the tests' key.
        assert!(
            verify(
                PACKAGE,
                SIGNED,
                crate::identity::UPDATER_KEY,
                &"2.0.1".parse().unwrap()
            )
            .is_err()
        );
    }

    #[test]
    fn a_changed_comment_breaks_the_signature() {
        let text = String::from_utf8(STANDARD.decode(SIGNED).unwrap()).unwrap();
        let changed = STANDARD.encode(text.replace("version:2.0.1", "version:2.0.9"));
        assert_eq!(check(PACKAGE, &changed, "2.0.9"), Err(Untrusted::Unsigned));
    }

    #[test]
    fn a_release_names_its_packages_by_system_and_kind() {
        let release: Release = serde_json::from_value(serde_json::json!({
            "version": "v2.1.0-beta.1",
            "notes": "Added\n- More",
            "pub_date": "2026-12-22T00:00:00Z",
            "platforms": {
                "windows-x86_64": { "url": "https://example.com/setup.exe", "signature": "a" },
                "windows-x86_64-msi": { "url": "https://example.com/app.msi", "signature": "b" },
            },
        }))
        .unwrap();
        assert_eq!(release.version, "2.1.0-beta.1".parse().unwrap());
        let signature = |system: &str, kind: &str| {
            let package = release.package(system, kind);
            package.map(|package| package.signature.as_str())
        };
        assert_eq!(signature("windows-x86_64", "msi"), Some("b"));
        assert_eq!(signature("windows-x86_64", "nsis"), Some("a"));
        assert_eq!(signature("darwin-aarch64", "app"), None);
    }
}
