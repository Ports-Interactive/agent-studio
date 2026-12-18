//! A viewer asks the authenticated relay to resolve a public site mark.
//! It never loads resources directly from a Markdown image or a link.
use crate::{Error, Relay, Result};
use serde_json::Value;
use url::Url;

fn site_path(origin: &str) -> Result<String> {
    let parsed = Url::parse(origin).map_err(|_| Error::InvalidRequest)?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.origin().ascii_serialization() != origin
    {
        return Err(Error::InvalidRequest);
    }
    let key = url::form_urlencoded::byte_serialize(origin.as_bytes()).collect::<String>();
    Ok(format!("v1/icon/{key}"))
}

impl Relay {
    pub async fn site_icon(&self, origin: &str) -> Result<Option<String>> {
        let value: Value = self.get(&site_path(origin)?).await?;
        Ok(value["icon"].as_str().map(str::to_owned))
    }
}
#[cfg(test)]
mod tests {
    use super::site_path;
    #[test]
    fn request_is_a_single_encoded_origin() {
        assert_eq!(
            site_path("https://example.org:8443").unwrap(),
            "v1/icon/https%3A%2F%2Fexample.org%3A8443"
        );
        for url in [
            "https://example.org/there",
            "https://a@example.org",
            "data:text/plain,hello",
            "ftp://example.org",
            "https://example.org?q",
            "https://example.org#x",
            "https://EXAMPLE.ORG",
            "null",
        ] {
            assert!(site_path(url).is_err());
        }
    }
}
