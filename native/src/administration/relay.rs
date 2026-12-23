//! What the paired relay answers of its private workspaces (`v1/workspace-admin`,
//! docs/PRIVATE-WORKSPACES.md). A new key comes with the answer that made it, and is asked for nowhere
//! else.
use crate::client::Client;
use futures::future::BoxFuture;
use gpui_kit::SharedString;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Admin,
    #[default]
    #[serde(other)]
    Member,
}

impl Role {
    pub fn id(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Admin => "Administrator",
            Self::Member => "Member",
        }
    }
}

/// A private workspace (`ManagedWorkspace`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Workspace {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub enabled: bool,
}

/// What this computer's workspace may do, and to which (`WorkspaceAdministration`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub role: Role,
    pub workspace_id: SharedString,
    #[serde(default)]
    pub workspaces: Option<Vec<Workspace>>,
}

/// What came of a change: the workspace as it is now, and its key where it has a new one.
#[derive(Deserialize)]
pub struct Changed {
    #[serde(default)]
    pub workspace: Option<Workspace>,
    #[serde(default)]
    pub token: Option<SharedString>,
}

/// Why the relay did not do it.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// This workspace is no administrator's, or no longer paired.
    Denied,
    Said(SharedString),
}

/// A change of the relay's workspaces.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Create(SharedString),
    Update {
        id: SharedString,
        name: SharedString,
        role: Role,
    },
    Rotate(SharedString),
    Disable(SharedString),
}

#[derive(Deserialize)]
struct Answer {
    status: u16,
    #[serde(default)]
    body: Value,
}

type Asked<T> = BoxFuture<'static, Result<Option<T>, Failure>>;

fn ask<T: DeserializeOwned + Send + 'static>(
    client: &Client,
    method: &'static str,
    path: String,
    body: Option<Value>,
) -> Asked<T> {
    let mut asked = json!({ "method": method, "path": path });
    if let Some(body) = body {
        asked["body"] = body;
    }
    let answer = client.call::<Answer>("relay_request", asked);
    Box::pin(async move {
        let answer = answer.await;
        let Answer { status, body } = answer.map_err(|error| Failure::Said(error.into()))?;
        match status {
            // An earlier relay has none of this.
            404 if method == "GET" => return Ok(None),
            401 | 403 => return Err(Failure::Denied),
            300.. => {
                let said = body["error"].as_str();
                let said = said.unwrap_or("Workspace administration failed.");
                return Err(Failure::Said(said.to_owned().into()));
            }
            _ => {}
        }
        Ok(serde_json::from_value(body).ok())
    })
}

pub fn access(client: &Client) -> Asked<Access> {
    ask(client, "GET", "v1/workspace-admin".into(), None)
}

pub fn change(client: &Client, change: &Change) -> Asked<Changed> {
    let of = |id: &str, more: &str| format!("v1/workspace-admin/workspaces/{id}{more}");
    match change {
        Change::Create(name) => {
            let body = json!({ "name": name, "role": Role::Member.id() });
            let path = "v1/workspace-admin/workspaces".into();
            ask(client, "POST", path, Some(body))
        }
        Change::Update { id, name, role } => {
            let body = json!({ "name": name, "role": role.id() });
            ask(client, "PUT", of(id, ""), Some(body))
        }
        Change::Rotate(id) => ask(client, "POST", of(id, "/rotate"), None),
        Change::Disable(id) => ask(client, "POST", of(id, "/disable"), None),
    }
}
