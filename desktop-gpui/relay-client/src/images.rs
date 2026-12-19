//! Images are validated by content, kept separately and published before the reference.
use crate::{Error, Relay, Result, transport::Body};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use uuid::Uuid;

pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

pub fn image_hash(bytes: &[u8]) -> String {
    use std::fmt::Write;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            write!(text, "{byte:02x}").expect("String write");
            text
        })
}

pub fn image_reference(name: &str, bytes: &[u8]) -> Result<Value> {
    let media_type = image_type(bytes).ok_or(Error::Integrity)?;
    Ok(
        json!({"id":Uuid::new_v4().to_string(), "name":name, "mediaType":media_type, "hash":image_hash(bytes), "bytes":bytes.len()}),
    )
}

fn check_hash(hash: &str) -> Result<()> {
    if hash.len() == 64
        && hash
            .bytes()
            .all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch))
    {
        Ok(())
    } else {
        Err(Error::Integrity)
    }
}

pub(crate) fn message_hashes(messages: &Value) -> BTreeSet<&str> {
    messages
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|msg| msg["images"].as_array().into_iter().flatten())
        .filter_map(|img| img["hash"].as_str())
        .collect()
}

impl Relay {
    pub async fn missing_images(&self, hashes: &[&str]) -> Result<Vec<String>> {
        if hashes.is_empty() {
            return Ok(Vec::new());
        }
        if !self.stores_images() {
            return Err(Error::Unsupported);
        }
        for hash in hashes {
            check_hash(hash)?;
        }
        #[derive(Deserialize)]
        struct Missing {
            missing: Vec<String>,
        }
        let received: Missing = self
            .post("v1/images/missing", &json!({"hashes":hashes}))
            .await?;
        let expected: BTreeSet<_> = hashes.iter().copied().collect();
        if !received
            .missing
            .iter()
            .all(|hash| expected.contains(hash.as_str()))
        {
            return Err(Error::InvalidResponse);
        }
        Ok(received.missing)
    }

    pub(crate) async fn require_images(&self, hashes: BTreeSet<&str>) -> Result<()> {
        if hashes.is_empty() {
            return Ok(());
        }
        if self
            .missing_images(&hashes.into_iter().collect::<Vec<_>>())
            .await?
            .is_empty()
        {
            Ok(())
        } else {
            Err(Error::MissingImages)
        }
    }

    pub async fn upload_image(&self, hash: &str, bytes: Vec<u8>) -> Result<()> {
        check_hash(hash)?;
        if image_type(&bytes).is_none() || image_hash(&bytes) != hash {
            return Err(Error::Integrity);
        }
        if !self.stores_images() {
            return Err(Error::Unsupported);
        }
        let reply: Value = self
            .request("PUT", &format!("v1/images/{hash}"), Body::Bytes(bytes))
            .await?
            .checked()?
            .json()?;
        if reply["hash"] != hash {
            return Err(Error::Integrity);
        }
        Ok(())
    }

    pub async fn download_image(&self, hash: &str) -> Result<Vec<u8>> {
        check_hash(hash)?;
        if !self.stores_images() {
            return Err(Error::Unsupported);
        }
        let bytes = self
            .request("GET", &format!("v1/images/{hash}"), Body::Empty)
            .await?
            .checked()?
            .bytes;
        if image_type(&bytes).is_none() || image_hash(&bytes) != hash {
            return Err(Error::Integrity);
        }
        Ok(bytes)
    }

    pub async fn attach_image(&self, name: &str, bytes: Vec<u8>) -> Result<Value> {
        let reference = image_reference(name, &bytes)?;
        let hash = reference["hash"].as_str().ok_or(Error::Integrity)?;
        if !self.missing_images(&[hash]).await?.is_empty() {
            self.upload_image(hash, bytes).await?;
        }
        Ok(reference)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_type_guard_references() {
        assert_eq!(
            image_hash(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(image_type(b"RIFF1234WEBPabc"), Some("image/webp"));
        assert_eq!(image_type(b"\xff\xd8\xff"), Some("image/jpeg"));
        assert!(image_reference("bad.png", b"<svg/>").is_err());
        assert!(check_hash("../../data").is_err());
    }
}
