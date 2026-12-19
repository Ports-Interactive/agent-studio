//! Private workspace management. The server is the sole source of roles.
//! Pairing keys have no serialization, logging or cloning path.
use crate::{
    Error, Relay,
    transport::{Body, verify_id},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::HashSet, fmt};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Member,
    Admin,
}
impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Member => "Member",
            Self::Admin => "Administrator",
        }
    }
}

#[derive(Clone, Deserialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub enabled: bool,
    pub created_at: Option<u64>,
}

pub struct IssuedKey(Zeroizing<String>);
impl IssuedKey {
    pub fn expose(&self) -> &str {
        self.0.as_str()
    }
}

pub enum Answer {
    /// Member or pre-administration v1 server. Suppress all management controls.
    Hidden,
    List(Vec<Workspace>),
    Changed {
        workspace: Workspace,
        key: Option<IssuedKey>,
    },
}

/// Creation is intentionally always Member. Role transfer requires a second
/// explicit operation referring to an already-created workspace.
#[derive(Debug, Clone)]
pub enum Request {
    Read,
    Create {
        name: String,
    },
    Update {
        id: String,
        name: String,
        role: Role,
    },
    Rotate {
        id: String,
    },
    Disable {
        id: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    AccessLost,
    DuplicateName,
    InvalidName,
    InvalidInput,
    Missing,
    Protected,
    Current,
    Disabled,
    FinalAdmin,
    InvalidResponse,
    Unavailable,
    Relay(Error),
}
pub type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub fn access_lost(self) -> bool {
        matches!(self, Self::AccessLost) || matches!(self,Self::Relay(err) if err.session_ended())
    }
}
impl From<Error> for Failure {
    fn from(value: Error) -> Self {
        match value {
            Error::Http(401 | 403) => Self::AccessLost,
            _ => Self::Relay(value),
        }
    }
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match *self {
            Self::AccessLost=>"An administrator role is required to manage workspaces.",
            Self::DuplicateName=>"A workspace with that name already exists.",
            Self::InvalidName=>"Enter a valid workspace name.",
            Self::InvalidInput=>"Invalid workspace administration request.",
            Self::Missing=>"Workspace not found. Refresh the workspace list.",
            Self::Protected=>"The owner pairing key is managed through the server environment.",
            Self::Current=>"Transfer administration first.",
            Self::Disabled=>"Enable this workspace before transferring administration to it.",
            Self::FinalAdmin=>"Keep exactly one enabled administrator workspace. Transfer administration to another workspace first.",
            Self::InvalidResponse=>"The server did not confirm this workspace change.",
            Self::Unavailable=>"Workspace administration storage is unavailable. Please try again shortly.",
            Self::Relay(e)=>return e.fmt(f)
        })
    }
}
impl std::error::Error for Failure {}

const ADMIN: &str = "v1/workspace-admin";
const RECORDS: &str = "v1/workspace-admin/workspaces";

fn valid_id(id: &str) -> bool {
    id == "owner" || (verify_id(id).is_ok() && !id.bytes().any(|b| b.is_ascii_uppercase()))
}
pub fn valid_name(name: &str) -> bool {
    let name = name.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    !name.is_empty() && !name.bytes().any(|b| b.is_ascii_control())
}
fn name_value(value: &str) -> Result<&str> {
    if !valid_name(value) {
        return Err(Failure::InvalidName);
    }
    Ok(value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}'))
}
fn verify(id: &str) -> Result<()> {
    valid_id(id).then_some(()).ok_or(Failure::InvalidInput)
}
impl Workspace {
    fn validate(&self) -> Result<()> {
        if !valid_id(&self.id)
            || !valid_name(&self.name)
            || (self.id == "owner" && !self.enabled)
            || (self.role == Role::Admin && !self.enabled)
        {
            return Err(Failure::InvalidResponse);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Inventory {
    workspace_id: String,
    role: Role,
    workspaces: Option<Vec<Workspace>>,
}

#[derive(Deserialize)]
struct Receipt {
    workspace: Workspace,
    token: Option<String>,
}

#[derive(Deserialize)]
struct Rejection {
    code: Option<String>,
}

fn rejected(status: u16, bytes: &[u8]) -> Failure {
    // Never forward arbitrary response text, private keys or registry contents
    // as error messages. Mirror the v1 registry's public messages by code.
    let code = serde_json::from_slice::<Rejection>(bytes)
        .ok()
        .and_then(|v| v.code);
    match (status, code.as_deref()) {
        (401 | 403, _) => Failure::AccessLost,
        (_, Some("workspace_name_exists")) => Failure::DuplicateName,
        (_, Some("workspace_disabled")) => Failure::Disabled,
        (_, Some("workspace_protected")) => Failure::Protected,
        (_, Some("self_workspace")) => Failure::Current,
        (_, Some("final_admin")) => Failure::FinalAdmin,
        (404, _) => Failure::Missing,
        (400, _) => Failure::InvalidInput,
        (503, _) => Failure::Unavailable,
        _ => Failure::Relay(Error::Http(status)),
    }
}

impl Request {
    fn wire(&self, active: &str) -> Result<(&'static str, String, Body)> {
        Ok(match self {
            Self::Read => ("GET", ADMIN.into(), Body::Empty),
            Self::Create { name } => (
                "POST",
                RECORDS.into(),
                Body::json(&json!({"name":name_value(name)?,"role":Role::Member}))?,
            ),
            Self::Update { id, name, role } => {
                verify(id)?;
                if id == active && *role == Role::Member {
                    return Err(Failure::FinalAdmin);
                }
                (
                    "PUT",
                    format!("{RECORDS}/{id}"),
                    Body::json(&json!({"name":name_value(name)?,"role":role}))?,
                )
            }
            Self::Rotate { id } | Self::Disable { id } => {
                verify(id)?;
                if id == "owner" {
                    return Err(Failure::Protected);
                }
                if id == active {
                    return Err(Failure::Current);
                }
                let action = if matches!(self, Self::Rotate { .. }) {
                    "rotate"
                } else {
                    "disable"
                };
                ("POST", format!("{RECORDS}/{id}/{action}"), Body::Empty)
            }
        })
    }
    fn response(&self, active: &str, status: u16, data: &[u8]) -> Result<Answer> {
        if matches!(self, Self::Read) && status == 404 {
            return Ok(Answer::Hidden);
        }
        if !(200..300).contains(&status) {
            return Err(rejected(status, data));
        }
        if matches!(self, Self::Read) {
            let listing: Inventory =
                serde_json::from_slice(data).map_err(|_| Failure::InvalidResponse)?;
            if listing.workspace_id != active {
                return Err(Failure::AccessLost);
            }
            if listing.role != Role::Admin {
                return Ok(Answer::Hidden);
            }
            let Some(rows) = listing.workspaces else {
                return Err(Failure::AccessLost);
            };
            let mut ids = HashSet::new();
            for row in &rows {
                row.validate()?;
                if !ids.insert(row.id.as_str()) || (row.id == active) != (row.role == Role::Admin) {
                    return Err(Failure::AccessLost);
                }
            }
            if !ids.contains(active) || !ids.contains("owner") {
                return Err(Failure::AccessLost);
            }
            return Ok(Answer::List(rows));
        }
        let Receipt { workspace, token } =
            serde_json::from_slice(data).map_err(|_| Failure::InvalidResponse)?;
        let key = token.map(|value| IssuedKey(Zeroizing::new(value)));
        workspace.validate()?;
        let issued = matches!(self, Self::Create { .. } | Self::Rotate { .. });
        if key.is_some() != issued
            || key.as_ref().is_some_and(|k| {
                let value = k.expose();
                value.len() < 32 || value.bytes().any(|b| b.is_ascii_control())
            })
        {
            return Err(Failure::InvalidResponse);
        }
        let accepted = match self {
            Self::Read => false,
            Self::Create { name } => {
                workspace.id != "owner"
                    && workspace.id != active
                    && workspace.name == name_value(name)?
                    && workspace.role == Role::Member
                    && workspace.enabled
            }
            Self::Update { id, name, role } => {
                &workspace.id == id
                    && workspace.name == name_value(name)?
                    && workspace.role == *role
            }
            Self::Rotate { id } => {
                &workspace.id == id && workspace.enabled && workspace.role == Role::Member
            }
            Self::Disable { id } => {
                &workspace.id == id && !workspace.enabled && workspace.role == Role::Member
            }
        };
        if !accepted {
            return Err(Failure::InvalidResponse);
        }
        Ok(Answer::Changed { workspace, key })
    }
}

impl Relay {
    /// Use only the current authenticated session. No workspace identifier
    /// supplied by callers can select which credential is used.
    pub async fn administer(&self, request: Request) -> Result<Answer> {
        let id = &self.binding().workspace_id;
        let (method, path, body) = request.wire(id)?;
        let response = self.request(method, &path, body).await?;
        let bytes = Zeroizing::new(response.bytes);
        self.ensure_current()?;
        request.response(id, response.status, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "39975ad5-3d47-4122-9288-06da88c5d530";
    fn reply(req: Request, role: &str, value: serde_json::Value) -> Result<Answer> {
        req.response(role, 200, &serde_json::to_vec(&value).unwrap())
    }
    fn row(id: &str, role: &str) -> serde_json::Value {
        json!({"id":id,"name":"Test","role":role,"enabled":true,"createdAt":null})
    }
    fn list(rows: serde_json::Value) -> Result<Answer> {
        reply(
            Request::Read,
            "owner",
            json!({"workspaceId":"owner","role":"admin","workspaces":rows}),
        )
    }

    #[test]
    fn only_verified_single_admin_reads_expose_rows() {
        let owner = row("owner", "admin");
        let member = row(ID, "member");
        assert!(
            matches!(list(json!([owner,member])),Ok(Answer::List(entries)) if entries.len()==2)
        );
        assert!(matches!(
            list(json!([owner, row(ID, "admin")])),
            Err(Failure::AccessLost)
        ));
        assert!(matches!(
            list(json!([row("owner", "member"), member])),
            Err(Failure::AccessLost)
        ));
        assert!(matches!(
            list(json!([owner, member, member])),
            Err(Failure::AccessLost)
        ));
        assert!(matches!(
            reply(
                Request::Read,
                ID,
                json!({"workspaceId":"owner","role":"admin","workspaces":[owner]})
            ),
            Err(Failure::AccessLost)
        ));
        assert!(matches!(
            reply(
                Request::Read,
                ID,
                json!({"workspaceId":ID,"role":"member","workspaces":[owner]})
            ),
            Ok(Answer::Hidden)
        ));
        assert!(matches!(
            Request::Read.response("owner", 404, b"older relay"),
            Ok(Answer::Hidden)
        ));
        assert!(matches!(
            Request::Read.response("owner", 403, b"denied"),
            Err(Failure::AccessLost)
        ));
        assert!(matches!(
            Request::Read.response("owner", 503, b"temporary error"),
            Err(Failure::Unavailable)
        ));
    }
    #[test]
    fn only_valid_paths_and_names_and_no_direct_promotion_on_creation() {
        for id in [
            "",
            "owner/other",
            "../x",
            "?",
            "owner?role=admin",
            "UPPERCASE",
            "strange id",
        ] {
            assert!(matches!(
                Request::Rotate { id: id.into() }.wire("owner"),
                Err(Failure::InvalidInput)
            ));
        }
        for name in ["", " \n ", "A\nB", "bad\x00value", "\u{feff}", "A\x7fB"] {
            assert!(!valid_name(name));
        }
        let name = "旅 🚀".repeat(32768);
        let (_, path, Body::Json(bytes)) = Request::Create {
            name: format!(" {name}\n"),
        }
        .wire("owner")
        .unwrap() else {
            panic!()
        };
        assert_eq!(path, RECORDS);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            json!({"name":name,"role":"member"})
        );
        assert!(matches!(
            Request::Rotate { id: "owner".into() }.wire(ID),
            Err(Failure::Protected)
        ));
        assert!(matches!(
            Request::Disable { id: ID.into() }.wire(ID),
            Err(Failure::Current)
        ));
        assert!(matches!(
            Request::Update {
                id: ID.into(),
                name: "Test".into(),
                role: Role::Member
            }
            .wire(ID),
            Err(Failure::FinalAdmin)
        ));
    }
    #[test]
    fn mutation_receipts_must_fit_the_request() {
        let create = Request::Create {
            name: "Test".into(),
        };
        let key = "x".repeat(43);
        let member = row(ID, "member");
        let good = json!({"workspace":member,"token":key});
        assert!(
            matches!(reply(create.clone(),"owner",good.clone()),Ok(Answer::Changed{key:Some(one),..}) if one.expose()==key)
        );
        assert!(matches!(
            reply(create.clone(), "owner", json!({"workspace":member})),
            Err(Failure::InvalidResponse)
        ));
        assert!(matches!(
            reply(
                create,
                "owner",
                json!({"workspace":row("owner","admin"),"token":key})
            ),
            Err(Failure::InvalidResponse)
        ));
        assert!(matches!(
            reply(Request::Disable { id: ID.into() }, "owner", good),
            Err(Failure::InvalidResponse)
        ));
        let issue = rejected(
            409,
            &serde_json::to_vec(&json!({"code":"workspace_name_exists","error":key})).unwrap(),
        );
        assert_eq!(issue, Failure::DuplicateName);
        assert!(!issue.to_string().contains(&key));
    }
}
