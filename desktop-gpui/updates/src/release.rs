use crate::{
    INVALID_MANIFEST, INVALID_SIGNATURE, TARGET_MISSING,
    config::{Bundle, Config},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
pub(crate) struct Manifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    platforms: HashMap<String, Download>,
}

#[derive(Deserialize)]
struct Download {
    url: String,
    signature: String,
}

pub(crate) struct Offered {
    pub version: Version,
    pub notes: Option<String>,
    pub url: String,
    signature: String,
}

pub(crate) enum Decision {
    Current { ahead: bool },
    Upgrade(Offered),
}

/// Only the verification path below can construct a Package.
pub(crate) struct Package {
    pub(super) bundle: Bundle,
    bytes: Vec<u8>,
}

impl Package {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

pub(crate) fn version(text: &str) -> Result<Version, &'static str> {
    let n = Version::parse(text.strip_prefix('v').unwrap_or(text)).map_err(|_| INVALID_MANIFEST)?;
    // This repository publishes both channels with numeric versions. A beta
    // carries its channel through the feed, not a semver suffix.
    if n.pre.is_empty() && n.build.is_empty() {
        Ok(n)
    } else {
        Err(INVALID_MANIFEST)
    }
}

fn decode(data: &str) -> Result<String, &'static str> {
    String::from_utf8(
        STANDARD
            .decode(data.trim())
            .map_err(|_| INVALID_SIGNATURE)?,
    )
    .map_err(|_| INVALID_SIGNATURE)
}

pub(crate) fn key(data: &str) -> Result<PublicKey, &'static str> {
    PublicKey::decode(&decode(data)?).map_err(|_| INVALID_SIGNATURE)
}

fn notes(body: String) -> Option<String> {
    let text: String = body
        .trim()
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    let text = text.trim_end();
    (!text.is_empty()).then(|| text.to_owned())
}

pub(crate) fn select(config: &Config, data: &[u8]) -> Result<Decision, &'static str> {
    let mut manifest: Manifest = serde_json::from_slice(data).map_err(|_| INVALID_MANIFEST)?;
    let version = version(&manifest.version)?;
    if version <= config.current {
        return Ok(Decision::Current {
            ahead: version < config.current,
        });
    }
    let download = manifest
        .platforms
        .remove(config.target)
        .ok_or(TARGET_MISSING)?;
    // Do not follow arbitrary URLs supplied by an unsigned manifest. The platform,
    // tag and asset name match scripts/release.ts, including the Windows format.
    let url = format!(
        "{}/releases/download/v{version}/{}",
        config.repository,
        config.bundle.name(&version)
    );
    if download.url != url {
        return Err(INVALID_MANIFEST);
    }
    Signature::decode(&decode(&download.signature)?).map_err(|_| INVALID_SIGNATURE)?;
    Ok(Decision::Upgrade(Offered {
        version,
        notes: manifest.notes.and_then(notes),
        url,
        signature: download.signature,
    }))
}

pub(crate) fn verify(
    config: &Config,
    offer: &Offered,
    data: Vec<u8>,
) -> Result<Package, &'static str> {
    let signature = Signature::decode(&decode(&offer.signature)?).map_err(|_| INVALID_SIGNATURE)?;
    key(&config.public_key)?
        .verify(&data, &signature, true)
        .map_err(|_| INVALID_SIGNATURE)?;
    // The global signature authenticates the trusted comment. Never inspect it
    // before verifying. A forged feed must not be able to replay an older asset.
    let mut versions = signature
        .trusted_comment()
        .split('\t')
        .filter_map(|field| field.strip_prefix("version:"));
    let signed =
        version(versions.next().ok_or(INVALID_SIGNATURE)?).map_err(|_| INVALID_SIGNATURE)?;
    if versions.next().is_some()
        || signed != offer.version
        || signed <= config.current
        || !config.bundle.matches_bytes(&data)
    {
        return Err(INVALID_SIGNATURE);
    }
    Ok(Package {
        bundle: config.bundle,
        bytes: data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_channels_use_complete_numeric_versions() {
        assert_eq!(version("v2.7.1"), version("2.7.1"));
        for invalid in ["", "vv2.1.3", "2.0.0-dev.1", "2.0.1+abc", "2.1", "01.2.3"] {
            assert!(version(invalid).is_err());
        }
    }

    #[test]
    fn release_notes_remain_whole_plain_text() {
        assert_eq!(notes("\r\n\t \u{7}".into()), None);
        assert_eq!(
            notes("\t hi\tthere\r\nnext\u{7} line  ".into()).as_deref(),
            Some("hi there\nnext line")
        );
        let long = "text\n".repeat(20_000);
        assert_eq!(notes(long.clone()).unwrap(), long.trim_end());
    }
}
