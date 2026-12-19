//! Capture cheap immutable handles on the UI thread. Read one full chat,
//! restore omitted work by ID, then discard its heavy copy once encoded.
use async_channel::Receiver;
use serde_json::Value;
#[cfg(not(target_family = "wasm"))]
use serde_json::json;
use studio_bridge::Bridge;
use studio_domain::Patch;
use studio_portability::archive::{self, Archive};
use studio_relay::{Binding, Relay};

#[cfg(target_family = "wasm")]
#[path = "download.rs"]
mod browser;
#[cfg(target_family = "wasm")]
use browser::Download;
#[cfg(not(target_family = "wasm"))]
use studio_host::{Client, Reply, WorkspaceExport};

const CHANGED: &str = "The workspace changed during export. Try again.";

#[cfg(all(test, not(target_family = "wasm")))]
#[test]
fn export_fails_closed_on_remote_transition_or_stopped_service() {
    assert!(Session::capture(None, None).is_err());
    let (tx, changes) = async_channel::unbounded();
    let session = Session {
        relay: None,
        changes,
    };
    session.check().unwrap();
    tx.try_send(None).unwrap();
    assert!(session.check().is_err());
    let (tx, changes) = async_channel::unbounded();
    let closed = Session {
        relay: None,
        changes,
    };
    drop(tx);
    assert!(closed.check().is_err());
}
const UNAVAILABLE: &str = "Workspace unavailable.";

pub struct Session {
    relay: Option<Relay>,
    changes: Receiver<Option<Relay>>,
}
impl Session {
    pub fn capture(bridge: Option<&Bridge>, binding: Option<&Binding>) -> Result<Self, String> {
        let changes = bridge.ok_or(UNAVAILABLE)?.sessions();
        let relay = changes.try_recv().map_err(|_| UNAVAILABLE)?;
        if relay.as_ref().map(Relay::binding) != binding {
            return Err(CHANGED.into());
        }
        let session = Self { relay, changes };
        session.check()?;
        Ok(session)
    }
    fn check(&self) -> Result<(), String> {
        if self.changes.is_closed()
            || !self.changes.is_empty()
            || self.relay.as_ref().is_some_and(|r| !r.is_connected())
        {
            return Err(CHANGED.into());
        }
        #[cfg(target_family = "wasm")]
        if self.relay.is_none() {
            return Err(UNAVAILABLE.into());
        }
        Ok(())
    }
}

pub struct Export {
    pub session: Session,
    pub snapshot: Patch,
    pub workflows: Option<studio_workflow::WorkflowValue>,
    #[cfg(not(target_family = "wasm"))]
    pub client: Client,
}

#[cfg(not(target_family = "wasm"))]
struct Download(WorkspaceExport);
#[cfg(not(target_family = "wasm"))]
impl Download {
    fn write(&mut self, chunk: &[u8]) -> Result<(), String> {
        use std::io::Write;
        self.0
            .write_all(chunk)
            .map_err(|_| "Cannot write workspace export.".into())
    }
    fn finish(self) -> Result<String, String> {
        let path = self.0.finish()?;
        Ok(format!("Workspace exported to {}.", path.display()))
    }
}

impl Export {
    /// Start a worker-local reactor only for this explicit operation.
    /// GPUI's executor alone cannot poll a Tokio relay transport.
    #[cfg(not(target_family = "wasm"))]
    pub fn save(self) -> Result<(String, usize), String> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| UNAVAILABLE)?
            .block_on(self.write())
    }
    #[cfg(target_family = "wasm")]
    pub async fn save(self) -> Result<(String, usize), String> {
        self.write().await
    }

    async fn write(mut self) -> Result<(String, usize), String> {
        self.session.check()?;
        // An older relay can legitimately have no workflow API. A local
        // store or a relay advertising support must never disappear silently.
        if self.workflows.is_none()
            && (cfg!(not(target_family = "wasm"))
                || self
                    .session
                    .relay
                    .as_ref()
                    .is_some_and(|r| r.initial_revision().workflows.is_some()))
        {
            return Err("Workflows unavailable. Try again.".into());
        }
        let index = serde_json::to_value(&self.snapshot.index).map_err(|_| "Invalid workspace.")?;
        let (mut writer, header) = Archive::start_encoded(
            index,
            self.workflows.take().map(|w| w.compact()).as_deref(),
            std::mem::take(&mut self.snapshot.order),
        )?;
        #[cfg(not(target_family = "wasm"))]
        let mut download = Download(self.client.begin_workspace_export()?);
        #[cfg(target_family = "wasm")]
        let mut download = Download::new();
        download.write(&header)?;
        drop(header);
        for snapshot in std::mem::take(&mut self.snapshot.upsert) {
            self.session.check()?;
            let mut chat =
                serde_json::to_value(&snapshot).map_err(|_| "Cannot encode conversation.")?;
            let kept = self
                .snapshot
                .restore
                .get(&snapshot.id)
                .map_or(&[][..], |messages| messages.as_slice());
            if let Some(whole) = self.source(&snapshot.id, kept, &chat).await? {
                self.session.check()?;
                archive::check_source(&chat, &whole, kept)?;
                studio_relay::restore_work(&mut chat, &whole);
            }
            for picture in archive::pictures(&mut chat) {
                self.session.check()?;
                if let Some(bytes) = self.picture(picture.hash()).await? {
                    picture.inline(&bytes);
                }
            }
            download.write(&writer.push(chat)?)?;
        }
        let missing = writer.finish()?;
        download.write(archive::FOOTER)?;
        self.session.check()?;
        Ok((download.finish()?, missing))
    }

    #[cfg(not(target_family = "wasm"))]
    fn local(&self, name: &str, args: Value) -> Result<Value, String> {
        for response in self.client.request(name, args) {
            if let Reply::Done(answer) = response {
                return answer;
            }
        }
        Err(UNAVAILABLE.into())
    }

    #[cfg(not(target_family = "wasm"))]
    async fn source(
        &self,
        id: &str,
        kept: &[String],
        chat: &Value,
    ) -> Result<Option<Value>, String> {
        if kept.is_empty() && !chat["rewind"]["removed"].is_array() {
            return Ok(None);
        }
        let mut saved = self.local("read_saved_chats", json!({"ids":[id]}))?;
        let row = saved.get_mut(0).ok_or(CHANGED)?;
        Ok(Some(row.take()))
    }

    #[cfg(target_family = "wasm")]
    async fn source(
        &self,
        id: &str,
        _kept: &[String],
        _chat: &Value,
    ) -> Result<Option<Value>, String> {
        // A light replica can retain all current answers yet omit a removed
        // message's work. Read the complete source even when kept is empty.
        let saved = self
            .session
            .relay
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .read_chat(id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or(CHANGED)?;
        Ok(Some(saved))
    }

    async fn picture(&self, hash: &str) -> Result<Option<Vec<u8>>, String> {
        #[cfg(not(target_family = "wasm"))]
        if let Ok(Value::String(text)) = self.local("read_chat_image", json!({"hash":hash})) {
            use base64::{Engine, engine::general_purpose::STANDARD};
            if let Ok(bytes) = STANDARD.decode(text)
                && studio_relay::image_type(&bytes).is_some()
                && studio_relay::image_hash(&bytes) == hash
            {
                return Ok(Some(bytes));
            }
        }
        let Some(relay) = self.session.relay.as_ref() else {
            return Ok(None);
        };
        match relay.download_image(hash).await {
            Ok(data) => Ok(Some(data)),
            Err(error) if error.session_ended() => Err(CHANGED.into()),
            Err(_) => Ok(None),
        }
    }
}
