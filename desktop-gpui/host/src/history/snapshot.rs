use super::*;
use tempfile::TempDir;

const KEEP: &str = "Cannot keep the imported history.";

pub(crate) struct Snapshot {
    kept: TempDir,
    selected: PathBuf,
    codex: Option<TempDir>,
    marker: String,
}

impl Browser {
    pub(crate) fn file(&self, provider: &str, id: &str) -> Result<Entry> {
        self.files
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .get(&(provider.into(), id.into()))
            .cloned()
            .ok_or_else(|| STALE.into())
    }

    /// A captured CLI profile contains only the selected transcript. Codex
    /// forks can also require specific recorded prefixes of their ancestors.
    pub async fn stage(
        self: &Arc<Self>,
        data: &Path,
        conversation: &str,
        provider: &str,
        session: &str,
    ) -> Result<Snapshot> {
        let (scope, data, conversation, provider, session) = (
            self.clone(),
            data.to_owned(),
            conversation.to_owned(),
            provider.to_owned(),
            session.to_owned(),
        );
        crate::panics::spawn_blocking(move || {
            let folder = data.join("imports/device");
            crate::profile::create_account(&folder).map_err(|_| KEEP)?;
            let kept = tempfile::Builder::new()
                .prefix(&format!("{conversation}-"))
                .tempdir_in(&folder)
                .map_err(|_| KEEP)?;
            let name = kept
                .path()
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(KEEP)?;
            let marker = format!("device/{name}/{provider}");
            // Keep writes made by a local Codex reader away from the retained
            // snapshot and source, including the reader's own database.
            let codex = if provider == "codex" {
                let temp = data.join("tmp");
                crate::profile::create_account(&temp).map_err(|_| KEEP)?;
                Some(
                    tempfile::Builder::new()
                        .prefix("read-history-")
                        .tempdir_in(temp)
                        .map_err(|_| KEEP)?,
                )
            } else {
                None
            };
            let selected = crate::providers::sessions::capture_selected_history(
                &scope,
                &provider,
                &session,
                kept.path(),
                codex.as_ref().map(|d| d.path()),
            )?;
            Ok(Snapshot {
                kept,
                selected,
                codex,
                marker,
            })
        })
        .await
        .map_err(|_| UNAVAILABLE)?
    }
}

impl Snapshot {
    pub fn profile(&self, profile: &mut crate::profiles::Profile) {
        profile.root = Some(self.codex.as_ref().unwrap_or(&self.kept).path().to_owned());
        profile.isolated = true;
        profile.shared_source = None;
        profile.lender = None;
    }

    pub fn root(&self) -> PathBuf {
        self.kept.path().to_owned()
    }
    pub fn selected(&self) -> PathBuf {
        self.selected.clone()
    }
    pub fn marker(&self) -> String {
        self.marker.clone()
    }
    pub fn commit(self) {
        let _ = self.kept.keep();
    }
}

/// A retained import uses the 1.x record shape with a private path marker.
/// A missing snapshot must not fall through to a different account's store.
pub(crate) fn reopen(
    app: &AppHandle,
    conversation: Option<&str>,
    import: &mut imports::Record,
) -> Result<PathBuf> {
    let id = Uuid::parse_str(conversation.ok_or(INVALID)?).map_err(|_| INVALID)?;
    let marker = import.path.as_deref().ok_or(INVALID)?;
    let mut parts = marker.split('/');
    let [Some("device"), Some(name), Some(provider), None] =
        [parts.next(), parts.next(), parts.next(), parts.next()]
    else {
        return Err(INVALID.into());
    };
    let random = name.strip_prefix(&format!("{id}-")).ok_or(INVALID)?;
    if random.is_empty()
        || !random.bytes().all(|b| b.is_ascii_alphanumeric())
        || provider != import.source.provider
        || import.source.connection_id.is_some()
        || crate::profiles::installation(app)?.id != import.source.environment_id
    {
        return Err(INVALID.into());
    }
    let root = imports::app_root(app)?.join("imports/device").join(name);
    if !directory(&root) {
        return Err(UNAVAILABLE.into());
    }
    import.path = match provider {
        "claude" => Some(format!("projects/selected/{}.jsonl", import.session)),
        "codex" => None,
        _ => return Err(INVALID.into()),
    };
    Ok(root)
}
