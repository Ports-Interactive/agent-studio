use crate::{
    CHECK_FAILED, Channel, DOWNLOAD_FAILED, INVALID_SIGNATURE,
    config::Config,
    release::{self, Decision, Package},
};
use reqwest::{Client, Url, redirect::Policy};
use std::{future::Future, time::Duration};
use tokio::{sync::mpsc::UnboundedSender, time::Instant};

pub(crate) enum ResultState {
    Ready(Package),
    Current { ahead: bool },
}

pub(crate) enum Event {
    Downloading {
        version: String,
        notes: Option<String>,
    },
    Progress {
        received: u64,
        total: Option<u64>,
    },
    Finished(Result<ResultState, &'static str>),
}

pub(crate) type Events = UnboundedSender<Event>;

pub(crate) trait Fetch: Clone + Send + 'static {
    fn get(
        &self,
        url: &str,
        progress: Option<&Events>,
    ) -> impl Future<Output = Result<Vec<u8>, ()>> + Send;
}

#[derive(Clone)]
pub(crate) struct Github(Client);

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}

impl Github {
    pub fn new() -> Result<Self, &'static str> {
        let client = Client::builder()
            .user_agent(concat!("Agent-Studio/", env!("STUDIO_GPUI_VERSION")))
            .https_only(true)
            .referer(false)
            .redirect(Policy::custom(|request| {
                if allowed(request.url()) && request.previous().len() < 10 {
                    request.follow()
                } else {
                    request.stop()
                }
            }))
            // These are liveness checks, not deadlines for data transfers.
            .connect_timeout(Duration::from_secs(30))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|_| CHECK_FAILED)?;
        Ok(Self(client))
    }
}

impl Fetch for Github {
    async fn get(&self, url: &str, progress: Option<&Events>) -> Result<Vec<u8>, ()> {
        let url = Url::parse(url).map_err(|_| ())?;
        if !allowed(&url) {
            return Err(());
        }
        let mut response = self.0.get(url).send().await.map_err(|_| ())?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(());
        }
        let total = response.content_length();
        let mut data = Vec::new();
        let mut last = Instant::now();
        while let Some(bytes) = response.chunk().await.map_err(|_| ())? {
            data.try_reserve(bytes.len()).map_err(|_| ())?;
            data.extend_from_slice(&bytes);
            if let Some(events) = progress
                && last.elapsed() >= Duration::from_millis(250)
            {
                last = Instant::now();
                events
                    .send(Event::Progress {
                        received: data.len() as u64,
                        total,
                    })
                    .map_err(|_| ())?;
            }
        }
        if total.is_some_and(|n| n != data.len() as u64) {
            return Err(());
        }
        Ok(data)
    }
}

pub(crate) async fn check(
    config: Config,
    channel: Channel,
    fetch: impl Fetch,
    events: Events,
) -> Result<ResultState, &'static str> {
    let manifest = fetch
        .get(&config.endpoint(channel), None)
        .await
        .map_err(|_| CHECK_FAILED)?;
    let offer = match release::select(&config, &manifest)? {
        Decision::Current { ahead } => return Ok(ResultState::Current { ahead }),
        Decision::Upgrade(offer) => offer,
    };
    events
        .send(Event::Downloading {
            version: offer.version.to_string(),
            notes: offer.notes.clone(),
        })
        .map_err(|_| DOWNLOAD_FAILED)?;
    let data = fetch
        .get(&offer.url, Some(&events))
        .await
        .map_err(|_| DOWNLOAD_FAILED)?;
    // Hash and signature verification can consume time for a large package.
    // Snapshots and channel changes should continue to be answered meanwhile.
    tokio::task::spawn_blocking(move || release::verify(&config, &offer, data))
        .await
        .map_err(|_| INVALID_SIGNATURE)?
        .map(ResultState::Ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_stay_on_https_release_asset_hosts() {
        for bad in [
            "http://github.com",
            "https://github.com:444",
            "https://github.com.example.org",
            "https://example.org@github.com",
            "file:///tmp/a",
            "https://127.0.0.1",
        ] {
            assert!(!allowed(&Url::parse(bad).unwrap()));
        }
        for host in [
            "github.com",
            "release-assets.githubusercontent.com",
            "objects.githubusercontent.com",
        ] {
            assert!(allowed(
                &Url::parse(&format!("https://{host}/assets?id=1")).unwrap()
            ));
        }
    }
}
