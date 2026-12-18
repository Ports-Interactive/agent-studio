use super::{Binding, Body, Error, Response, Result, Revision, origin_of};
use reqwest::Client;
use std::time::Duration;
use zeroize::Zeroizing;

pub(super) fn origin(value: &str) -> Result<String> {
    origin_of(value)
}

pub(super) struct Http {
    client: Client,
    base: String,
    environment: String,
    key: Zeroizing<String>,
}

impl Http {
    pub(super) async fn pair(origin: &str, environment: &str, key: &str) -> Result<Self> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .tcp_keepalive(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| Error::Network)?;
        Ok(Self {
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
    pub(super) async fn disconnect(&self) -> Result<()> {
        Ok(())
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
        let method = method.parse().map_err(|_| Error::InvalidRequest)?;
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(self.key.as_str())
            .header("x-studio-images", "1")
            .header("x-environment-id", &self.environment);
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
