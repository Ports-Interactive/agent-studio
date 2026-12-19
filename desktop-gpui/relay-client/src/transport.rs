use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;
use uuid::Uuid;

mod logins;

#[cfg(target_family = "wasm")]
pub(crate) mod browser;
#[cfg(target_family = "wasm")]
use browser as platform;
#[cfg(target_family = "wasm")]
pub use browser::SessionListener;
#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(not(target_family = "wasm"))]
use native as platform;
#[cfg(not(target_family = "wasm"))]
pub use native::{DesktopLink, ServiceReply};

pub type Result<T> = std::result::Result<T, Error>;

/// Errors do not include response bodies, URLs, prompts, access keys or arbitrary transport logs.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error {
    InvalidOrigin,
    InvalidKey,
    InvalidId,
    InvalidRequest,
    IncorrectKey,
    SignedOut,
    WorkspaceChanged,
    Replaced,
    HostOffline,
    WrongHost,
    Unsupported,
    InvalidResponse,
    Network,
    Stalled,
    StopSignIn,
    Conflict,
    MissingImages,
    Integrity,
    Storage,
    Http(u16),
}

impl Error {
    /// Only retry discovery, sync and reads. Never replay a submitted job after an ambiguous failure.
    pub fn transient(self) -> bool {
        matches!(
            self,
            Self::Network | Self::Stalled | Self::Http(408 | 425 | 429 | 500..=599)
        )
    }
    pub fn session_ended(self) -> bool {
        matches!(
            self,
            Self::SignedOut | Self::WorkspaceChanged | Self::Replaced
        )
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidOrigin => "Use a secure relay address without a path or credentials.",
            Self::InvalidKey => "Enter a private workspace key.",
            Self::InvalidId => "Invalid workspace or device identity.",
            Self::InvalidRequest => "Check the relay request.",
            Self::IncorrectKey => "Workspace key rejected.",
            Self::SignedOut => "Sign in to your workspace.",
            Self::WorkspaceChanged => "Your workspace changed. Sign in again.",
            Self::Replaced => "The server belongs to another workspace. Sync stopped.",
            Self::HostOffline => "This computer is offline.",
            Self::WrongHost => "This connection belongs to another computer.",
            Self::Unsupported => "Update the relay to use this feature.",
            Self::InvalidResponse => "The relay sent an invalid response.",
            Self::Network => "Could not connect to the relay.",
            Self::Stalled => "The relay stopped responding.",
            Self::StopSignIn => {
                "Could not confirm cancellation. Check sign-in on the other computer."
            }
            Self::Conflict => "The workspace changed. Sync before trying again.",
            Self::MissingImages => "Waiting for images from another computer.",
            Self::Integrity => "The file does not match its image reference.",
            Self::Storage => "Could not read or save workspace data.",
            Self::Http(status) => return write!(f, "Relay request failed ({status})."),
        })
    }
}
impl std::error::Error for Error {}

/// Public, non-secret identity. Keep it across desktop disconnects, separate from exported data.
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    #[serde(rename = "url", alias = "origin")]
    pub origin: String,
    pub workspace_id: String,
    pub instance_id: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftStore {
    pub id: String,
    pub revision: u64,
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub instance_id: String,
    #[serde(default = "owner")]
    pub workspace_id: String,
    pub revision: u64,
    #[serde(default)]
    pub images: u8,
    #[serde(default)]
    pub light: u8,
    #[serde(default)]
    pub pages: u8,
    pub workflows: Option<u64>,
    pub drafts: Option<DraftStore>,
}

fn owner() -> String {
    "owner".into()
}

impl Revision {
    fn binding(&self, origin: String) -> Result<Binding> {
        verify_id(&self.instance_id)?;
        if self.workspace_id != "owner" {
            verify_id(&self.workspace_id)?;
        }
        Ok(Binding {
            origin,
            workspace_id: self.workspace_id.clone(),
            instance_id: self.instance_id.clone(),
        })
    }
}

pub(crate) fn verify_id(id: &str) -> Result<()> {
    if id.len() == 36 && Uuid::parse_str(id).is_ok() {
        Ok(())
    } else {
        Err(Error::InvalidId)
    }
}

fn origin_of(value: &str) -> Result<String> {
    let url = Url::parse(value).map_err(|_| Error::InvalidOrigin)?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (url.scheme() == "http" && local))
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
        || url.path() != "/"
    {
        return Err(Error::InvalidOrigin);
    }
    Ok(url.origin().ascii_serialization())
}

pub(crate) struct Response {
    pub status: u16,
    pub bytes: Vec<u8>,
}
impl Response {
    pub(crate) fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.bytes).map_err(|_| Error::InvalidResponse)
    }
    pub(crate) fn checked(self) -> Result<Self> {
        match self.status {
            200..=299 => Ok(self),
            401 => Err(Error::SignedOut),
            409 => {
                let body = self.json::<Value>()?;
                match body["code"].as_str() {
                    Some("workspace_changed") => Err(Error::WorkspaceChanged),
                    Some("host_offline") => Err(Error::HostOffline),
                    _ => Err(Error::Conflict),
                }
            }
            status => Err(Error::Http(status)),
        }
    }
}

pub(crate) enum Body {
    Empty,
    Json(Vec<u8>),
    Bytes(Vec<u8>),
}
impl Body {
    pub(crate) fn json<T: Serialize + ?Sized>(value: &T) -> Result<Self> {
        serde_json::to_vec(value)
            .map(Self::Json)
            .map_err(|_| Error::InvalidRequest)
    }
}

struct Connection {
    client: platform::Http,
    binding: Binding,
    environment: String,
    active: AtomicBool,
    disconnecting: AtomicBool,
    sign_ins: Mutex<logins::SignIns>,
    image_store: AtomicBool,
    initial: Revision,
    workflow_changes: Mutex<WorkflowChanges>,
}

struct WorkflowChanges {
    revision: Option<u64>,
    listeners: Vec<async_channel::Sender<u64>>,
}

/// All clones share a connection generation. A response from an old session is never applied.
#[derive(Clone)]
pub struct Relay(Arc<Connection>);

impl Relay {
    /// Native pairing is in memory. Use a remembered binding to prevent merging a different
    /// workspace. The browser uses a same-origin HttpOnly cookie, and accepts an empty origin.
    pub async fn pair(
        origin: &str,
        environment: &str,
        key: &str,
        expected: Option<&Binding>,
    ) -> Result<Self> {
        verify_id(environment)?;
        let key = key.trim();
        if key.len() < 32 || key.chars().any(char::is_control) {
            return Err(Error::InvalidKey);
        }
        let origin = platform::origin(origin)?;
        if let Some(previous) = expected
            && origin_of(&previous.origin)? != origin
        {
            return Err(Error::Replaced);
        }
        let client = platform::Http::pair(&origin, environment, key).await?;
        Self::establish(client, origin, environment, expected).await
    }

    async fn establish(
        client: platform::Http,
        origin: String,
        environment: &str,
        expected: Option<&Binding>,
    ) -> Result<Self> {
        let initial = client.identify().await?;
        let binding = initial.binding(origin)?;
        if let Some(previous) = expected
            && (previous.instance_id != binding.instance_id
                || previous.workspace_id != binding.workspace_id)
        {
            return Err(Error::Replaced);
        }
        client.accept(&binding).await?;
        Ok(Self(Arc::new(Connection {
            client,
            binding,
            environment: environment.into(),
            active: AtomicBool::new(true),
            disconnecting: AtomicBool::new(false),
            sign_ins: Mutex::default(),
            image_store: AtomicBool::new(initial.images == 1),
            workflow_changes: Mutex::new(WorkflowChanges {
                revision: initial.workflows,
                listeners: Vec::new(),
            }),
            initial,
        })))
    }

    /// The id of this installation. Contains no authentication information.
    pub fn environment(&self) -> &str {
        &self.0.environment
    }

    pub fn binding(&self) -> &Binding {
        &self.0.binding
    }

    pub fn initial_revision(&self) -> &Revision {
        &self.0.initial
    }

    /// Shared with remote job dispatch and uploads. A relay upgrade or
    /// downgrade can change feature support without changing the binding.
    pub fn stores_images(&self) -> bool {
        self.0.image_store.load(Ordering::Acquire)
    }

    /// Each subscriber receives the newest changed workflow revision discovered
    /// by a normal workspace probe. The document list supplies any revisions
    /// coalesced while the reader was busy. No additional network polling.
    pub fn workflow_changes(&self) -> async_channel::Receiver<u64> {
        let (sender, receiver) = async_channel::bounded(1);
        let mut changes = self.0.workflow_changes.lock().unwrap();
        if self.0.active.load(Ordering::Acquire) {
            changes.listeners.retain(|s| !s.is_closed());
            changes.listeners.push(sender);
        }
        receiver
    }

    pub fn is_connected(&self) -> bool {
        self.0.active.load(Ordering::Acquire) && self.0.client.current()
    }

    pub(crate) fn ensure_current(&self) -> Result<()> {
        if self.is_connected() {
            Ok(())
        } else {
            Err(Error::SignedOut)
        }
    }

    fn invalidate(&self) {
        self.0.active.store(false, Ordering::Release);
        self.0.workflow_changes.lock().unwrap().listeners.clear();
    }

    /// Retire every local handle when a window closes or changes sessions. The next window
    /// can restore the pairing. For explicit sign-out, use disconnect instead.
    pub fn retire(&self) {
        self.invalidate();
    }

    /// Invalidates all clones before waiting for the server. Explicit logout
    /// cancels this generation's remote sign-ins and leaves ordinary jobs alone.
    pub async fn disconnect(&self) -> Result<()> {
        self.invalidate();
        if self.0.disconnecting.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let Some(logout) = self.0.client.begin_logout()? else {
            return Ok(());
        };
        let cancelled = self.close_logins(&logout).await;
        self.0.client.disconnect(logout).await?;
        cancelled
    }

    pub(crate) async fn request(&self, method: &str, path: &str, body: Body) -> Result<Response> {
        self.ensure_current()?;
        let response = self
            .0
            .client
            .send(method, path, body, Some(&self.binding().workspace_id))
            .await?;
        self.ensure_current()?;
        let revoked = match response.status {
            401 => Some(Error::SignedOut),
            409 if response
                .json::<Value>()
                .ok()
                .is_some_and(|v| v["code"] == "workspace_changed") =>
            {
                Some(Error::WorkspaceChanged)
            }
            _ => None,
        };
        if let Some(err) = revoked {
            self.invalidate();
            self.0.client.abandon().await?;
            return Err(err);
        }
        Ok(response)
    }

    pub(crate) async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.request("GET", path, Body::Empty)
            .await?
            .checked()?
            .json()
    }
    pub(crate) async fn post<T: DeserializeOwned, D: Serialize + ?Sized>(
        &self,
        path: &str,
        payload: &D,
    ) -> Result<T> {
        self.request("POST", path, Body::json(payload)?)
            .await?
            .checked()?
            .json()
    }

    /// An accepted HTTP request can still belong to a replacement relay.
    /// Retire every tab and clear the old binding before returning control.
    pub(crate) async fn verify_binding(
        &self,
        instance: &str,
        workspace: Option<&str>,
    ) -> Result<()> {
        let error = if instance != self.binding().instance_id {
            Error::Replaced
        } else if workspace.is_some_and(|id| id != self.binding().workspace_id) {
            Error::WorkspaceChanged
        } else {
            return Ok(());
        };
        self.invalidate();
        self.0.client.abandon().await?;
        Err(error)
    }

    /// Cheap identity and change probe. Fetch an older relay's full state only when it does not
    /// implement the revision endpoint.
    pub async fn revision(&self) -> Result<Revision> {
        let revision: Revision = match self.get("v1/state/revision").await {
            Err(Error::Http(404)) => self.get("v1/state").await?,
            response => response?,
        };
        self.verify_binding(&revision.instance_id, Some(&revision.workspace_id))
            .await?;
        self.0
            .image_store
            .store(revision.images == 1, Ordering::Release);
        let mut changes = self.0.workflow_changes.lock().unwrap();
        if let Some(id) = revision.workflows
            && changes.revision.replace(id) != Some(id)
        {
            changes.listeners.retain(|s| s.force_send(id).is_ok());
        }
        Ok(revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_non_origins_and_unencrypted_remote_destinations() {
        for rejected in [
            "http://example.invalid",
            "https://user:pass@example.invalid",
            "https://example.invalid/path",
            "https://example.invalid/?auth",
            "https://example.invalid/#key",
            "file:///relay",
            "https://",
        ] {
            assert_eq!(origin_of(rejected), Err(Error::InvalidOrigin));
        }
        assert_eq!(
            origin_of("https://EXAMPLE.invalid:443/").unwrap(),
            "https://example.invalid"
        );
        for accepted in [
            "http://127.0.0.1:4382",
            "http://[::1]:9999",
            "http://localhost:8080",
        ] {
            assert_eq!(origin_of(accepted).unwrap(), accepted);
        }
    }

    #[test]
    fn status_errors_never_expose_response_bodies() {
        for (status, code, expected) in [
            (401, "", Error::SignedOut),
            (403, "", Error::Http(403)),
            (409, "workspace_changed", Error::WorkspaceChanged),
            (409, "host_offline", Error::HostOffline),
            (409, "", Error::Conflict),
        ] {
            let error = Response {
                status,
                bytes: serde_json::to_vec(
                    &serde_json::json!({"error":"sensitive text","code":code}),
                )
                .unwrap(),
            }
            .checked()
            .err()
            .unwrap();
            assert_eq!(error, expected);
            assert!(!error.to_string().contains("sensitive text"));
        }
    }
}
