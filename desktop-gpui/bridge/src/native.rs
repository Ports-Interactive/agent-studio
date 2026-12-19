//! Native host adapter. Pairing and image storage stay inside the host process.
//! Only isolated QA, on loopback, uses ephemeral direct HTTP.
use crate::{
    Binding,
    actor::{Action, Gate},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};
use studio_host::{Client, Reply};
use studio_portability::archive;
use studio_relay::{
    Baseline, BaselineRead, DesktopLink, Error, Relay, Replica, Result, ServiceReply,
};
use zeroize::Zeroizing;
type BackupRow = (Arc<studio_domain::Chat>, Option<Arc<Vec<String>>>);

type FixtureKey = Arc<Mutex<Option<(String, Zeroizing<String>)>>>;

#[derive(Clone)]
pub(crate) struct Platform {
    pub client: Client,
    pub environment_id: String,
    pub profile: PathBuf,
    pub isolated: bool,
    // Synthetic loopback fixture only. Never a credential store and never
    // populated in protected desktop mode.
    pub fixture: FixtureKey,
}

pub(crate) fn spawn(future: impl Future<Output = ()> + Send + 'static) {
    tokio::spawn(future);
}
pub(crate) async fn sleep(ms: u32) {
    tokio::time::sleep(std::time::Duration::from_millis(ms.into())).await;
}

/// The desktop and relay can move a reply between messages and previously
/// removed work. Check the source and all recorded IDs before exposing either
/// set to another device. A conflicting file must leave the light row intact.
fn restore_saved(chat: &mut Value, original: &Value, kept: &[String]) -> Result<()> {
    archive::check_source(chat, original, kept).map_err(|_| Error::Storage)?;
    studio_relay::restore_work(chat, original);
    Ok(())
}

#[test]
fn initial_upload_includes_rewound_work_and_rejects_another_accounts_file() {
    let row = json!({"id":"m","role":"assistant","createdAt":"today","runId":"r",
        "settings":{"connectionId":"local"},"blocks":[{"type":"markdown","text":"Complete"}]});
    let light = json!({"id":"c","createdAt":"yesterday","messages":[],
        "rewind":{"removed":[row]}});
    let mut saved = light.clone();
    saved["rewind"]["removed"][0]["fileChanges"] = json!({"edits":[{"file":"example"}]});
    let kept = ["m".to_owned()];
    let mut same = light.clone();
    restore_saved(&mut same, &saved, &kept).unwrap();
    assert_eq!(same, saved);
    let mut undone = json!({"id":"c","createdAt":"yesterday","messages":[row]});
    restore_saved(&mut undone, &saved, &kept).unwrap();
    assert_eq!(undone["messages"], saved["rewind"]["removed"]);
    let mut next = light.clone();
    saved["rewind"]["removed"][0]["settings"]["connectionId"] = json!("different");
    assert!(restore_saved(&mut next, &saved, &kept).is_err());
    saved["rewind"]["removed"] = json!([]);
    assert!(restore_saved(&mut next, &saved, &kept).is_err());
    assert_eq!(next, light);
}

pub(crate) async fn call(
    client: &Client,
    name: &str,
    args: Value,
) -> std::result::Result<Value, String> {
    call_port(&client.port(), name, args).await
}
pub(crate) async fn call_port(
    client: &studio_host::Port,
    name: &str,
    args: Value,
) -> std::result::Result<Value, String> {
    let answer = client.request(name, args);
    tokio::task::spawn_blocking(move || {
        while let Ok(reply) = answer.recv() {
            if let Reply::Done(result) = reply {
                return result;
            }
        }
        Err("The native host has stopped.".to_owned())
    })
    .await
    .map_err(|_| "The native request failed.".to_owned())?
}
async fn request(client: &Client, name: &str, args: Value) -> Result<Value> {
    call(client, name, args).await.map_err(|_| Error::Storage)
}
fn pairing_error(message: String) -> Error {
    match message.as_str() {
        text if text.contains("different private workspace") => Error::Replaced,
        text if text.contains("not accepted") || text.contains("rejected") => Error::IncorrectKey,
        text if text.contains("at least 32") => Error::InvalidKey,
        text if text.contains("HTTPS") || text.contains("relay address") => Error::InvalidOrigin,
        "Relay response interrupted" => Error::Network,
        "Relay returned an invalid response" => Error::InvalidResponse,
        text if text.contains("relay")
            && (text.contains("connect")
                || text.contains("reach")
                || text.contains("respond")
                || text.contains("timed out")) =>
        {
            Error::Network
        }
        text if text.contains("stalled") => Error::Stalled,
        _ => Error::Storage,
    }
}

#[test]
fn only_transient_identity_failures_should_schedule_restoration() {
    for (message, expected, retry) in [
        (
            "Cannot reach the relay. Try again shortly.",
            Error::Network,
            true,
        ),
        ("Cannot connect to the relay.", Error::Network, true),
        ("Relay response interrupted", Error::Network, true),
        ("Relay response stalled", Error::Stalled, true),
        ("Relay rejected the connection.", Error::IncorrectKey, false),
        (
            "This installation belongs to a different private workspace.",
            Error::Replaced,
            false,
        ),
        ("Cannot save workspace binding", Error::Storage, false),
        (
            "Relay returned an invalid response",
            Error::InvalidResponse,
            false,
        ),
    ] {
        let failure = pairing_error(message.into());
        assert_eq!(failure, expected);
        assert_eq!(failure.transient(), retry);
    }
}

struct Link(Client);
impl DesktopLink for Link {
    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> ServiceReply<(u16, Vec<u8>)> {
        let (client, method, path) = (self.0.clone(), method.to_owned(), path.to_owned());
        Box::pin(async move {
            if let Some(hash) = path.strip_prefix("v1/images/").filter(|h| *h != "missing") {
                match method.as_str() {
                    "GET" => return Ok((200, read_image(&client, hash).await?)),
                    "PUT" => {
                        let bytes = body.ok_or(Error::InvalidRequest)?;
                        store_image(&client, hash, bytes).await?;
                        upload(&client, &[hash.to_owned()]).await?;
                        return Ok((
                            200,
                            serde_json::to_vec(&json!({"hash":hash}))
                                .map_err(|_| Error::InvalidResponse)?,
                        ));
                    }
                    _ => return Err(Error::InvalidRequest),
                }
            }
            let mut args = json!({"method":method,"path":path});
            if let Some(body) = body {
                args["body"] = serde_json::from_slice(&body).map_err(|_| Error::InvalidRequest)?;
            }
            let response = call(&client, "relay_request", args).await.map_err(|e| {
                if e.contains("stalled") {
                    Error::Stalled
                } else if e.contains("invalid response") {
                    Error::InvalidResponse
                } else {
                    Error::Network
                }
            })?;
            let status = response["status"]
                .as_u64()
                .and_then(|n| n.try_into().ok())
                .ok_or(Error::InvalidResponse)?;
            let bytes =
                serde_json::to_vec(&response["body"]).map_err(|_| Error::InvalidResponse)?;
            Ok((status, bytes))
        })
    }
    fn disconnect(&self) -> ServiceReply<()> {
        let client = self.0.clone();
        Box::pin(async move {
            request(&client, "relay_disconnect", json!({}))
                .await
                .map(|_| ())
        })
    }
}

async fn read_image(client: &Client, hash: &str) -> Result<Vec<u8>> {
    let response = call(client, "read_chat_image", json!({"hash":hash}))
        .await
        .map_err(|_| Error::MissingImages)?;
    let bytes = STANDARD
        .decode(response.as_str().ok_or(Error::Integrity)?)
        .map_err(|_| Error::Integrity)?;
    if studio_relay::image_hash(&bytes) != hash {
        return Err(Error::Integrity);
    }
    Ok(bytes)
}
async fn store_image(client: &Client, hash: &str, bytes: Vec<u8>) -> Result<()> {
    if studio_relay::image_hash(&bytes) != hash {
        return Err(Error::Integrity);
    }
    let stored = request(
        client,
        "store_chat_image",
        Value::String(STANDARD.encode(bytes)),
    )
    .await?;
    if stored["hash"] != hash {
        return Err(Error::Integrity);
    }
    Ok(())
}
async fn upload(client: &Client, hashes: &[String]) -> Result<()> {
    let missing = call(client, "upload_chat_images", json!({"hashes":hashes}))
        .await
        .map_err(|_| Error::Network)?;
    if !missing.as_array().is_some_and(Vec::is_empty) {
        return Err(Error::MissingImages);
    }
    Ok(())
}

impl Platform {
    /// Unlike portable downloads, an explicit conflict snapshot retains
    /// queued messages, private preferences and all local-only chat fields.
    /// Serialize on the blocking pool and commit a complete v3 file atomically.
    pub async fn backup(
        &self,
        meta: Arc<studio_domain::Meta>,
        rows: Vec<BackupRow>,
        gate: Gate,
    ) -> Result<(String, usize)> {
        let client = self.client.clone();
        tokio::task::spawn_blocking(move || {
            let request = |method: &str, args: Value| -> Result<Value> {
                let messages = client.request(method, args);
                while let Ok(reply) = messages.recv() {
                    if let Reply::Done(result) = reply {
                        return result.map_err(|_| Error::Storage);
                    }
                }
                Err(Error::Storage)
            };
            if !gate.active() {
                return Err(Error::SignedOut);
            }
            let mut file = client
                .begin_workspace_export()
                .map_err(|_| Error::Storage)?;
            let mut output = io::BufWriter::new(&mut file);
            let include_images = |row: &mut Value| -> Result<usize> {
                for group in archive::pictures(row) {
                    if !gate.active() {
                        return Err(Error::SignedOut);
                    }
                    if let Ok(value) = request("read_chat_image", json!({"hash":group.hash()}))
                        && let Some(data) = value.as_str()
                        && let Ok(bytes) = STANDARD.decode(data)
                    {
                        group.inline(&bytes);
                    }
                }
                Ok(archive::pictures(row).map(|g| g.occurrences()).sum())
            };
            let mut missing = 0;
            let mut header = if meta.queued_messages.as_ref().is_some_and(|v| !v.is_empty()) {
                let mut value = serde_json::to_value(&meta).map_err(|_| Error::Storage)?;
                let mut queue = json!({});
                queue["messages"] = value["queuedMessages"].take();
                missing += include_images(&mut queue)?;
                value["queuedMessages"] = queue["messages"].take();
                serde_json::to_vec(&value)
            } else {
                serde_json::to_vec(&meta)
            }
            .map_err(|_| Error::Storage)?;
            if header.pop() != Some(b'}') {
                return Err(Error::Storage);
            }
            header.extend_from_slice(b",\"conversations\":[");
            output.write_all(&header).map_err(|_| Error::Storage)?;
            drop(header);
            for (i, (chat, kept)) in rows.into_iter().enumerate() {
                if !gate.active() {
                    return Err(Error::SignedOut);
                }
                let mut row = serde_json::to_value(&chat).map_err(|_| Error::Storage)?;
                if let Some(kept) = kept.filter(|ids| !ids.is_empty()) {
                    let source = request("read_saved_chats", json!({"ids":[chat.id]}))?;
                    archive::check_source(&row, &source[0], &kept).map_err(|_| Error::Storage)?;
                    studio_relay::restore_work(&mut row, &source[0]);
                }
                missing += include_images(&mut row)?;
                if i != 0 {
                    output.write_all(b",").map_err(|_| Error::Storage)?
                }
                serde_json::to_writer(&mut output, &row).map_err(|_| Error::Storage)?;
            }
            output
                .write_all(b"]}")
                .and_then(|()| output.flush())
                .map_err(|_| Error::Storage)?;
            drop(output);
            if !gate.active() {
                return Err(Error::SignedOut);
            }
            let path = file.finish().map_err(|_| Error::Storage)?;
            Ok((path.to_string_lossy().into_owned(), missing))
        })
        .await
        .map_err(|_| Error::Storage)?
    }
    pub async fn connect(&self, pair: Option<(String, String)>) -> Result<Option<Relay>> {
        if self.isolated {
            let (origin, key) = match pair {
                Some((origin, key)) => (origin, Zeroizing::new(key)),
                None => match self.fixture.lock().unwrap().clone() {
                    Some(pair) => pair,
                    None => return Ok(None),
                },
            };
            let url = url::Url::parse(&origin).map_err(|_| Error::InvalidOrigin)?;
            if !matches!(url.host(),Some(url::Host::Ipv4(ip)) if ip.is_loopback())
                && !matches!(url.host(),Some(url::Host::Ipv6(ip)) if ip.is_loopback())
            {
                return Err(Error::InvalidOrigin);
            }
            let profile = self.profile.clone();
            let path = profile.join("isolated-binding.json");
            let read_path = path.clone();
            let previous: Option<Binding> = tokio::task::spawn_blocking(move || {
                if std::fs::read_to_string(profile.join(".studio-gpui"))
                    .map_err(|_| Error::Storage)?
                    .trim()
                    != "agent-studio/2"
                {
                    return Err(Error::Storage);
                }
                match std::fs::read(read_path) {
                    Ok(data) => serde_json::from_slice(&data)
                        .map(Some)
                        .map_err(|_| Error::Storage),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                    _ => Err(Error::Storage),
                }
            })
            .await
            .map_err(|_| Error::Storage)??;
            let relay = Relay::pair(&origin, &self.environment_id, &key, previous.as_ref()).await?;
            if previous.is_none() {
                let binding = relay.binding().clone();
                tokio::task::spawn_blocking(move || -> io::Result<()> {
                    let mut temporary = tempfile::NamedTempFile::new_in(
                        path.parent().ok_or(io::ErrorKind::InvalidInput)?,
                    )?;
                    serde_json::to_writer(&mut temporary, &binding)?;
                    temporary.flush()?;
                    temporary.as_file().sync_all()?;
                    temporary.persist_noclobber(path)?;
                    Ok(())
                })
                .await
                .map_err(|_| Error::Storage)?
                .map_err(|_| Error::Storage)?;
            }
            *self.fixture.lock().unwrap() = Some((origin, key));
            return Ok(Some(relay));
        }
        let origin = match pair {
            Some((origin, key)) => {
                let mut args = json!({"url":origin});
                args["token"] = key.trim().into();
                call(&self.client, "relay_connect", args)
                    .await
                    .map_err(pairing_error)?;
                origin
            }
            None => {
                let saved = call(&self.client, "relay_resume", json!({}))
                    .await
                    .map_err(pairing_error)?;
                if saved.is_null() {
                    return Ok(None);
                }
                saved.as_str().ok_or(Error::InvalidOrigin)?.to_owned()
            }
        };
        // relay_resume can return a cached connection. Re-check the durable
        // installation identity before any local state reaches that origin.
        let path = self.profile.join("relay-workspace.json");
        let previous: Binding = tokio::task::spawn_blocking(move || {
            let bytes = std::fs::read(path).map_err(|_| Error::Storage)?;
            serde_json::from_slice(&bytes).map_err(|_| Error::Storage)
        })
        .await
        .map_err(|_| Error::Storage)??;
        Relay::from_service(
            &origin,
            &self.environment_id,
            Link(self.client.clone()),
            Some(&previous),
        )
        .await
        .map(Some)
    }
    pub async fn clear_pairing(&self) -> Result<()> {
        if !self.isolated {
            Link(self.client.clone()).disconnect().await?;
        }
        Ok(())
    }
    pub async fn missing_images(&self, relay: &Relay, hashes: &[String]) -> Result<()> {
        if !self.isolated {
            return upload(&self.client, hashes).await;
        }
        for hash in hashes {
            relay
                .upload_image(hash, read_image(&self.client, hash).await?)
                .await?;
        }
        Ok(())
    }
    pub async fn materialize(&self, relay: &Relay, messages: &Value) -> Result<()> {
        for hash in messages
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|message| message["images"].as_array().into_iter().flatten())
            .filter_map(|image| image["hash"].as_str())
        {
            let bytes = relay.download_image(hash).await?;
            store_image(&self.client, hash, bytes).await?;
        }
        Ok(())
    }
    pub async fn unlight(&self, chat: &mut Value, kept: &[String]) -> Result<()> {
        if kept.is_empty() {
            return Ok(());
        }
        let id = chat["id"].as_str().ok_or(Error::InvalidId)?;
        let list = request(&self.client, "read_saved_chats", json!({"ids":[id]})).await?;
        restore_saved(chat, &list[0], kept)
    }
    pub async fn replica(&self, relay: &Relay) -> Result<Replica> {
        let mut opened = request(&self.client, "open_sync_state", json!({})).await?;
        let mut replica = if let Some(parts) = opened.get_mut("parts") {
            let read = parts["read"].as_u64().ok_or(Error::Storage)?;
            let result = self.read_parts(relay, parts, read).await;
            let _ = request(&self.client, "close_sync_state", json!({"read":read})).await;
            result?
        } else if opened["whole"].is_object() {
            BaselineRead::open(relay, opened["whole"].take())?.finish(relay)?
        } else if opened.is_null()
            || opened["fresh"].is_object()
            || opened.get("whole") == Some(&Value::Null)
        {
            Replica::new(relay)
        } else {
            return Err(Error::Storage);
        };
        let drafts = request(&self.client, "load_drafts", json!({})).await?;
        if !drafts.is_null() {
            replica.restore_drafts(&drafts)?;
        }
        Ok(replica)
    }
    async fn read_parts(&self, relay: &Relay, parts: &mut Value, read: u64) -> Result<Replica> {
        let mut checkpoint = BaselineRead::open(relay, parts["rest"].take())?;
        let mut ids = Vec::new();
        let mut bytes = 0u64;
        for extent in parts["chats"].as_array().ok_or(Error::Storage)? {
            let id = extent[0].as_str().ok_or(Error::Storage)?;
            let size = extent[1].as_u64().ok_or(Error::Storage)?;
            if !ids.is_empty() && bytes.saturating_add(size) > BATCH {
                self.read_batch(&mut checkpoint, read, &ids).await?;
                ids.clear();
                bytes = 0;
            }
            ids.push(id);
            bytes = bytes.saturating_add(size);
        }
        if !ids.is_empty() {
            self.read_batch(&mut checkpoint, read, &ids).await?;
        }
        checkpoint.finish(relay)
    }
    async fn read_batch(
        &self,
        checkpoint: &mut BaselineRead,
        read: u64,
        ids: &[&str],
    ) -> Result<()> {
        let Value::Array(list) = request(
            &self.client,
            "read_sync_state_chats",
            json!({"read":read,"ids":ids}),
        )
        .await?
        else {
            return Err(Error::Storage);
        };
        if list.len() != ids.len() {
            return Err(Error::Storage);
        }
        for (chat, id) in list.into_iter().zip(ids) {
            if chat["id"] != *id {
                return Err(Error::Storage);
            }
            checkpoint.row(chat)?;
        }
        Ok(())
    }
    pub async fn checkpoint(&self, replica: &mut Replica) -> Result<()> {
        if let Some(patch) = replica.baseline(false) {
            if self.write_baseline(patch).await.is_err() {
                self.write_baseline(replica.baseline(true).ok_or(Error::Storage)?)
                    .await?;
            }
            replica.baseline_saved();
        }
        Ok(())
    }
    async fn write_baseline(&self, patch: Baseline) -> Result<()> {
        let mut head = json!({"value":patch.value,"order":patch.order});
        let save = studio_domain::new_id();
        let mut batch = Vec::new();
        let mut bytes = 0;
        for row in patch.upsert {
            let mut count = Counter(0);
            serde_json::to_writer(&mut count, row.as_ref()).map_err(|_| Error::Storage)?;
            if !batch.is_empty() && count.0.saturating_add(bytes) > BATCH {
                let mut chunk = json!({"save":save});
                chunk["upsert"] = Value::Array(std::mem::take(&mut batch));
                request(&self.client, "stage_sync_state_chats", chunk).await?;
                head["staged"] = save.clone().into();
                bytes = 0;
            }
            bytes = count.0.saturating_add(bytes);
            batch.push(Arc::unwrap_or_clone(row));
        }
        head["upsert"] = Value::Array(batch);
        request(&self.client, "save_sync_state", head).await?;
        Ok(())
    }
    pub fn listen(&self, gate: Gate, relay: Relay, advertise: Arc<Mutex<Value>>) {
        spawn(async move {
            while gate.active() && relay.is_connected() {
                let mut details = advertise.lock().unwrap().clone();
                gate.leases.advertise(&mut details);
                match relay.heartbeat(&details).await {
                    Ok(computers) => {
                        gate.emit(crate::BridgeEvent::Presence(computers));
                        gate.post(Action::CheckJobs);
                    }
                    Err(err) => gate.post(Action::Failed(err)),
                }
                sleep(2500).await;
            }
        })
    }
}

/// Same batching goal as 1.x saved-parts.ts. A larger chat goes alone.
const BATCH: u64 = 16_000_000;
struct Counter(u64);
impl io::Write for Counter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len() as u64);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
