use super::{Binding, Body, Error, Relay, Response, Result, Revision, origin_of, verify_id};
use reqwest::Client;
use std::{future::Future, pin::Pin, time::Duration};
use zeroize::Zeroizing;

pub(super) fn origin(value: &str) -> Result<String> {
    origin_of(value)
}

/// Adapts the isolated native service's already authenticated relay. Every operation
/// stays inside that process, including protected pairing restoration and image storage.
pub type ServiceReply<T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'static>>;
pub trait DesktopLink: Send + Sync {
    /// The body is UTF-8 JSON except PUT v1/images/<hash>, which sends original bytes.
    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> ServiceReply<(u16, Vec<u8>)>;
    fn disconnect(&self) -> ServiceReply<()>;
}
impl Relay {
    pub async fn from_service(
        origin: &str,
        environment: &str,
        link: impl DesktopLink + 'static,
        expected: Option<&Binding>,
    ) -> Result<Self> {
        verify_id(environment)?;
        let origin = origin_of(origin)?;
        if let Some(binding) = expected
            && origin_of(&binding.origin)? != origin
        {
            return Err(Error::Replaced);
        }
        Self::establish(Http::Service(Box::new(link)), origin, environment, expected).await
    }
}

pub(super) enum Http {
    Service(Box<dyn DesktopLink>),
    Direct {
        client: Client,
        base: String,
        environment: String,
        key: Zeroizing<String>,
    },
}

pub(super) struct Logout;
impl Logout {
    pub(super) fn current(&self) -> Result<bool> {
        Ok(true)
    }
}

impl Http {
    pub(super) async fn pair(origin: &str, environment: &str, key: &str) -> Result<Self> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .tcp_keepalive(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| Error::Network)?;
        Ok(Self::Direct {
            client,
            base: format!("{origin}/"),
            environment: environment.into(),
            key: Zeroizing::new(key.into()),
        })
    }

    pub(super) fn current(&self) -> bool {
        true
    }
    pub(super) async fn accept(&self, _: &Binding) -> Result<()> {
        Ok(())
    }
    pub(super) fn begin_logout(&self) -> Result<Option<Logout>> {
        Ok(Some(Logout))
    }
    pub(super) async fn disconnect(&self, _: Logout) -> Result<()> {
        match self {
            Self::Service(link) => link.disconnect().await,
            Self::Direct { .. } => Ok(()),
        }
    }
    pub(super) async fn abandon(&self) -> Result<()> {
        Ok(())
    }

    pub(super) async fn identify(&self) -> Result<Revision> {
        let mut probe = self
            .send("GET", "v1/state/revision", Body::Empty, None)
            .await?;
        if matches!(probe.status, 401 | 403) {
            return Err(Error::IncorrectKey);
        }
        if probe.status == 404
            || (probe.status == 200 && probe.json::<serde_json::Value>()?["workspaceId"].is_null())
        {
            probe = self.send("GET", "v1/state", Body::Empty, None).await?;
        }
        probe.checked()?.json()
    }

    pub(super) async fn send(
        &self,
        method: &str,
        path: &str,
        body: Body,
        workspace: Option<&str>,
    ) -> Result<Response> {
        let (client, base, environment, key) = match self {
            Self::Direct {
                client,
                base,
                environment,
                key,
            } => (client, base, environment, key),
            Self::Service(link) => {
                let body = match body {
                    Body::Json(data) | Body::Bytes(data) => Some(data),
                    Body::Empty => None,
                };
                let (status, bytes) = link.request(method, path, body).await?;
                return Ok(Response { status, bytes });
            }
        };
        let method = method.parse().map_err(|_| Error::InvalidRequest)?;
        let mut request = client
            .request(method, format!("{base}{path}"))
            .bearer_auth(key.as_str())
            .header("x-studio-images", "1")
            .header("x-environment-id", environment);
        if let Some(workspace) = workspace {
            request = request.header("x-workspace-id", workspace);
        }
        request = match body {
            Body::Json(bytes) => request
                .header("content-type", "application/json")
                .body(bytes),
            Body::Bytes(bytes) => request
                .header("content-type", "application/octet-stream")
                .body(bytes),
            Body::Empty => request,
        };
        let mut response = request.send().await.map_err(|_| Error::Network)?;
        let status = response.status().as_u16();
        let mut bytes = Vec::new();
        // The 30s liveness clock starts anew with each chunk, never limiting a healthy transfer.
        while let Some(chunk) = tokio::time::timeout(Duration::from_secs(30), response.chunk())
            .await
            .map_err(|_| Error::Stalled)?
            .map_err(|_| Error::Network)?
        {
            bytes.extend_from_slice(&chunk);
        }
        Ok(Response { status, bytes })
    }
}
