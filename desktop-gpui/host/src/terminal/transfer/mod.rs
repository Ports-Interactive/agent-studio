//! A terminal login lets the CLI authenticate. Only the owning window can
//! approve a single bound transcript copy. Ordinary host commands, relay
//! subscribers, device profiles and saved workspace fields cannot grant one.
mod paths;
pub(crate) mod recovery;
use super::{local, registry, Result, INVALID};
use crate::{authority::Scope, profiles, AppHandle, Emitter, Manager};
pub(crate) use paths::{Destination, Locations};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const EVENT: &str = "studio-transfer";
const ENDED: &str = "This session transfer has ended.";
const UNSAFE: &str =
    "Could not verify this session. Use saved messages or check the account’s history.";
const CHANGED: &str = "The account changed. Try again to transfer this session.";
const WINDOW: &str = "Open the desktop app to approve this session transfer.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransferOwner {
    pub connection: String,
    pub account: String,
    pub terminal: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    content = "owner",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum TransferSource {
    Account(TransferOwner),
    StudioImport,
    MissingImport,
    MissingSession,
    Retired,
}
impl TransferSource {
    pub fn can_copy(&self) -> bool {
        matches!(self, Self::Account(_) | Self::StudioImport)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum TransferNotice {
    Open {
        ticket: String,
        provider: String,
        chat: String,
        run: String,
        source: TransferSource,
        destination: TransferOwner,
    },
    Closed {
        ticket: String,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TransferDecision {
    AllowOnce,
    SavedMessages,
    Cancel,
}

#[derive(Clone)]
pub(super) struct Approvals {
    from: Scope,
    to: Scope,
    stop: CancellationToken,
}
impl Approvals {
    pub(super) fn check(&self) -> Result<()> {
        if self.stop.is_cancelled() {
            Err(ENDED.into())
        } else if !self.from.current() || !self.to.current() {
            Err(CHANGED.into())
        } else {
            Ok(())
        }
    }
}

struct Waiting {
    copy: bool,
    active: Approvals,
    reply: oneshot::Sender<TransferDecision>,
}

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) recovery: recovery::Ledger,
    listener: AtomicBool,
    waiting: Mutex<HashMap<String, Waiting>>,
}
impl Pending {
    pub(super) fn listen(&self) {
        self.listener.store(true, Ordering::Release);
    }
    pub(super) fn respond(&self, ticket: &str, choice: TransferDecision) -> Result<()> {
        let mut map = self.waiting.lock().map_err(|_| ENDED)?;
        if choice == TransferDecision::AllowOnce && !map.get(ticket).ok_or(ENDED)?.copy {
            return Err("The previous terminal account is unavailable.".into());
        }
        let waiting = map.remove(ticket).ok_or(ENDED)?;
        drop(map);
        waiting.active.check()?;
        waiting.reply.send(choice).map_err(|_| ENDED.into())
    }
    pub(crate) fn listening(&self) -> bool {
        self.listener.load(Ordering::Acquire)
    }
    pub(crate) fn retire(&self) {
        self.recovery.retire();
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, request| request.active.check().is_ok());
    }
}

/// A cancelled or disconnected reply must not leave an actionable dialog.
struct Dialog<'a> {
    app: &'a AppHandle,
    ticket: String,
}
impl Drop for Dialog<'_> {
    fn drop(&mut self) {
        self.app
            .state::<Pending>()
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.ticket);
        let _ = self.app.emit(
            EVENT,
            TransferNotice::Closed {
                ticket: self.ticket.clone(),
            },
        );
    }
}

impl TransferOwner {
    fn from_profile(
        fleet: &Value,
        environment: &str,
        provider: &str,
        profile: &profiles::Profile,
    ) -> Result<Self> {
        let connection = registry::unique(&fleet["connections"], &profile.id)?;
        let account = connection["accountId"].as_str().ok_or(INVALID)?;
        let owner = registry::unique(&fleet["accounts"], account)?;
        let terminal = profile.terminal.is_some();
        if owner["provider"] != provider
            || connection["environmentId"] != environment
            || profile.provider != provider
            || (connection["terminalLogin"] == true) != terminal
        {
            return Err(CHANGED.into());
        }
        if terminal {
            let grant = local()?.get(&profile.id)?.ok_or(CHANGED)?;
            if profile.terminal.as_ref().map(|login| &login.0) != Some(&grant) {
                return Err(CHANGED.into());
            }
        }
        Ok(Self {
            connection: profile.id.clone(),
            account: account.to_owned(),
            terminal,
        })
    }
}

/// Keep the managed profile's historical identity unchanged. A separate
/// profile and an approved CLI login must never share a session fingerprint,
/// even if an edited workspace reuses a connection ID across the two.
pub(crate) fn login_key() -> Option<String> {
    let login = profiles::current().terminal?;
    Some(format!("studio-terminal-login:{}", login.0.account))
}

pub(crate) enum Choice {
    Copy(Box<Transfer>),
    Replay,
}

pub(crate) struct Transfer {
    pub(super) active: Approvals,
    pub(super) provider: String,
    pub(super) source: profiles::Profile,
    pub(super) destination: profiles::Profile,
}

/// Origins are constructed solely from records on this host. An initial
/// import has no previous run and does not require an accountSwitch claim.
pub(crate) enum Origin {
    Session(Option<profiles::Profile>),
    Import(Option<profiles::Profile>),
    MissingSession,
}

pub(crate) async fn choose(
    app: &AppHandle,
    origin: Origin,
    request: &crate::providers::RunRequest,
    stop: &CancellationToken,
    events: Option<&crate::runner::EventSink>,
) -> Result<Choice> {
    let pending = app.state::<Pending>();
    if !pending.listening() {
        return Err(WINDOW.into());
    }
    let provider = request.agent.provider.as_str();
    let chat = request.conversation_id.as_deref().ok_or(INVALID)?;
    let destination = profiles::current();
    let missing = matches!(origin, Origin::MissingSession);
    let (source, importing) = match origin {
        Origin::Session(profile) => (profile, false),
        Origin::Import(profile) if provider == "codex" && destination.terminal.is_some() => {
            (profile, true)
        }
        Origin::MissingSession if provider == "claude" && destination.terminal.is_some() => {
            (None, false)
        }
        Origin::Import(_) | Origin::MissingSession => return Err(INVALID.into()),
    };
    let active = Approvals {
        from: if let Some(profile) = &source {
            profiles::scope(profile.clone(), async { Scope::capture() }).await
        } else {
            Scope::capture()
        },
        to: Scope::capture(),
        stop: stop.clone(),
    };
    active.check()?;
    if source.as_ref().is_some_and(|p| {
        p.distribution != destination.distribution
            || p.id == destination.id
            || p.terminal.is_some() == destination.terminal.is_some()
    }) || source.is_none() && !importing && !missing && !request.account_switch
        || !matches!(provider, "claude" | "codex")
        || Uuid::parse_str(chat).is_err()
    {
        return Err(INVALID.into());
    }
    let registry = local()?;
    let fleet = crate::saved::fleet(&registry.root, INVALID, INVALID)?;
    let connection = registry::unique(&fleet["connections"], &destination.id)?;
    let environment = connection["environmentId"].as_str().ok_or(INVALID)?;
    let ticket = Uuid::new_v4().to_string();
    let notice = TransferNotice::Open {
        ticket: ticket.clone(),
        provider: provider.to_owned(),
        chat: chat.to_owned(),
        run: request.run_id.clone(),
        source: match source.as_ref() {
            Some(profile) if importing && profile.id.is_empty() => TransferSource::StudioImport,
            Some(profile) => TransferSource::Account(TransferOwner::from_profile(
                &fleet,
                environment,
                provider,
                profile,
            )?),
            None if importing => TransferSource::MissingImport,
            None if missing => TransferSource::MissingSession,
            None => TransferSource::Retired,
        },
        destination: TransferOwner::from_profile(&fleet, environment, provider, &destination)?,
    };
    let (reply, rx) = oneshot::channel();
    {
        let mut entries = pending.waiting.lock().map_err(|_| ENDED)?;
        active.check()?;
        entries.insert(
            ticket.clone(),
            Waiting {
                active: active.clone(),
                copy: source.is_some(),
                reply,
            },
        );
    }
    let _dialog = Dialog { app, ticket };
    app.emit(EVENT, notice)?;
    // The paired UI can show a waiting state, never the prompt or a ticket.
    if let Some(events) = events {
        let _ = events.send(crate::protocol::RunEvent::Activity {
            text: "Waiting for confirmation on the desktop".into(),
        });
    }
    let answer = tokio::select! {
        _=stop.cancelled()=>return Err(ENDED.into()),
        value=rx=>value.map_err(|_|CHANGED)?,
    };
    active.check()?;
    if answer == TransferDecision::Cancel {
        stop.cancel();
        return Err(ENDED.into());
    }
    // A chat may have been rewound, deleted or moved to another account
    // while waiting for the owner. Read this binding only, never all chats.
    let id = chat.to_owned();
    let current = crate::panics::spawn_blocking_tokio(move || {
        crate::saved::conversation(&registry.root, &id)
    })
    .await
    .map_err(|_| CHANGED)?
    .ok_or(CHANGED)?;
    active.check()?;
    if current.id != chat
        || current.settings["connectionId"] != destination.id
        || current.settings["provider"] != provider
        || current.history_revision.as_u64().unwrap_or(0) != request.history_revision
        || !current.messages.as_deref().is_some_and(|messages| {
            messages
                .iter()
                .rev()
                .find(|m| m.role == "assistant" && m.status == "running")
                .is_some_and(|m| m.run_id == request.run_id)
        })
    {
        return Err(CHANGED.into());
    }
    match answer {
        TransferDecision::SavedMessages => Ok(Choice::Replay),
        TransferDecision::AllowOnce => Ok(Choice::Copy(Box::new(Transfer {
            active,
            provider: provider.to_owned(),
            source: source.ok_or(CHANGED)?,
            destination,
        }))),
        TransferDecision::Cancel => unreachable!(),
    }
}
