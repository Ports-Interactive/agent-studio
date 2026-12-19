//! A managed Claude profile can share its projects folder. On detachment only
//! its own locally bound sessions travel to the private copy. Neither a
//! workspace history nor a relayed ID can substitute for a binding.
use super::*;
use crate::providers::sessions::{bound_lineage, profile_account};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io::{BufRead, BufReader},
};

const UNBOUND: &str =
    "Cannot confirm which account owns a Claude session. Check the local bindings first.";
pub(super) const PARTIAL: &str =
    "A Claude transcript is still changing or incomplete. Finish the session and retry.";
pub(super) const AMBIGUOUS: &str =
    "A Claude session appears in more than one project or account. Resolve the duplicate first.";
pub(super) const MISSING: &str =
    "A bound Claude transcript is missing. Restore it before changing shared context.";
pub(super) const COLLISION: &str =
    "A private Claude transcript already exists with different contents. Both copies were kept.";

#[derive(Default)]
pub(super) struct Claims {
    // The current session is required once its first message was received.
    pub(super) own: BTreeMap<String, bool>,
    others: HashSet<String>,
    pub(super) legacy: HashSet<String>,
}

fn entries(path: &Path) -> Result<impl Iterator<Item = Result<fs::DirEntry>>> {
    if !history::directory(path) {
        return Err(UNSAFE.into());
    }
    Ok(fs::read_dir(path)
        .map_err(|_| UNSAFE)?
        .map(|entry| entry.map_err(|_| UNSAFE.into())))
}

impl Claims {
    pub(super) fn load(data: &Path, profile: &profiles::Profile) -> Result<Self> {
        let mut claims = Self::default();
        let path = data.join("native-sessions");
        if absent(&path) {
            return Ok(claims);
        }
        let account = profile_account(profile, "claude")?;
        for entry in entries(&path)? {
            let file = entry?.path();
            if file.extension().is_none_or(|v| v != "json") {
                continue;
            }
            if !file
                .file_stem()
                .and_then(|v| v.to_str())
                .is_some_and(canonical)
            {
                continue;
            }
            let bytes = history::read_index(&file).map_err(|_| UNBOUND)?;
            let (who, sessions, received) = bound_lineage(&bytes).ok_or(UNBOUND)?;
            for (i, id) in sessions.into_iter().enumerate() {
                if !canonical(&id) {
                    return Err(UNBOUND.into());
                }
                match &who {
                    Some(owner) if *owner == account => {
                        *claims.own.entry(id).or_default() |= i == 0 && received;
                    }
                    Some(_) => {
                        claims.others.insert(id);
                    }
                    None => {
                        claims.legacy.insert(id);
                    }
                }
            }
        }
        if claims
            .own
            .keys()
            .any(|id| claims.others.contains(id) || claims.legacy.contains(id))
        {
            return Err(AMBIGUOUS.into());
        }
        Ok(claims)
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transcript {
    project: String,
    id: String,
    digest: [u8; 32],
    bytes: u64,
}

#[derive(Deserialize)]
struct Row {
    #[serde(rename = "sessionId")]
    session: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
}

pub(super) fn observed(line: &[u8], id: &str) -> Result<bool> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Ok(false);
    }
    let row: Row = serde_json::from_slice(line).map_err(|_| PARTIAL)?;
    if let Some(session) = row.session {
        if session != id {
            return Err(AMBIGUOUS.into());
        }
        return Ok(matches!(row.kind.as_deref(), Some("assistant" | "user")));
    }
    Ok(false)
}

fn examine(path: &Path, id: &str, mut output: impl Write) -> Result<([u8; 32], u64)> {
    let mut input = BufReader::new(history::open(path).map_err(|_| UNSAFE)?);
    let before = input.get_ref().metadata().map_err(|_| PARTIAL)?;
    let mut line = vec![];
    let mut matched = false;
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    loop {
        line.clear();
        let length = input.read_until(b'\n', &mut line).map_err(|_| PARTIAL)?;
        if length == 0 {
            break;
        }
        bytes += length as u64;
        if line.last() != Some(&b'\n') {
            return Err(PARTIAL.into());
        }
        matched |= observed(&line, id)?;
        hash.update(&line);
        output.write_all(&line).map_err(|_| WRITE)?;
    }
    // Compare the selected name again. A profile or junction swap must
    // never make a newly selected source authoritative for an existing plan.
    let current = history::open(path)
        .map_err(|_| PARTIAL)?
        .metadata()
        .map_err(|_| PARTIAL)?;
    if !matched
        || bytes != before.len()
        || current.len() != bytes
        || before.modified().map_err(|_| PARTIAL)? != current.modified().map_err(|_| PARTIAL)?
    {
        return Err(PARTIAL.into());
    }
    Ok((hash.finalize().into(), bytes))
}

impl Transcript {
    fn file(&self, root: &Path) -> PathBuf {
        root.join(&self.project).join(format!("{}.jsonl", self.id))
    }
    fn agrees(&self, actual: ([u8; 32], u64)) -> bool {
        actual == (self.digest, self.bytes)
    }
    fn present(&self, root: &Path) -> Result<bool> {
        let folder = root.join(&self.project);
        if absent(&folder) {
            return Ok(false);
        }
        if !history::directory(&folder) {
            return Err(UNSAFE.into());
        }
        let path = self.file(root);
        if absent(&path) {
            return Ok(false);
        }
        if !examine(&path, &self.id, std::io::sink()).is_ok_and(|actual| self.agrees(actual)) {
            return Err(COLLISION.into());
        }
        Ok(true)
    }
    pub(super) fn check_destination(&self, root: &Path) -> Result<()> {
        self.present(root).map(|_| ())
    }
    pub(super) fn copy(&self, source: &Path, root: &Path) -> Result<()> {
        if self.present(root)? {
            return Ok(());
        }
        let folder = root.join(&self.project);
        ensure_folder(&folder)?;
        let mut file = NamedTempFile::new_in(&folder).map_err(|_| WRITE)?;
        let copied = examine(&self.file(source), &self.id, &mut file)?;
        if !self.agrees(copied) {
            return Err(PARTIAL.into());
        }
        file.as_file().sync_all().map_err(|_| WRITE)?;
        if !history::directory(&folder) {
            return Err(UNSAFE.into());
        }
        let out = self.file(root);
        if crate::durable::persist_noclobber(file, &out).is_err() && !self.present(root)? {
            return Err(WRITE.into());
        }
        if !self.present(root)? {
            return Err(WRITE.into());
        }
        Ok(())
    }
}

pub(super) fn plan(
    data: &Path,
    profile: &profiles::Profile,
    source: &Path,
) -> Result<Vec<Transcript>> {
    let claims = Claims::load(data, profile)?;
    if claims.own.is_empty() && claims.legacy.is_empty() {
        return Ok(vec![]);
    }
    let mut found = BTreeMap::new();
    for entry in entries(source)? {
        let folder = entry?.path();
        if profile::plain(&folder, false) {
            continue;
        }
        let project = folder.file_name().and_then(|v| v.to_str()).ok_or(UNSAFE)?;
        for child in entries(&folder)? {
            let path = child?.path();
            let Some(id) = path
                .file_name()
                .and_then(|v| v.to_str())
                .and_then(|v| v.strip_suffix(".jsonl"))
            else {
                continue;
            };
            if claims.legacy.contains(id) {
                return Err(UNBOUND.into());
            }
            if !claims.own.contains_key(id) {
                continue;
            }
            if found.contains_key(id) {
                return Err(AMBIGUOUS.into());
            }
            let (digest, bytes) = examine(&path, id, std::io::sink())?;
            found.insert(
                id.to_owned(),
                Transcript {
                    project: project.to_owned(),
                    id: id.to_owned(),
                    digest,
                    bytes,
                },
            );
        }
    }
    if claims
        .own
        .iter()
        .any(|(id, required)| *required && !found.contains_key(id))
    {
        return Err(MISSING.into());
    }
    Ok(found.into_values().collect())
}

/// A private session may have advanced since it was separated. Keeping a
/// stale shared file under its ID and moving the newer one aside would make
/// the next reply resume the wrong point in the conversation.
pub(super) fn check_shared(sessions: &[Transcript], shared: &Path) -> Result<()> {
    if sessions.is_empty() || absent(shared) {
        return Ok(());
    }
    let by_name = sessions
        .iter()
        .map(|s| (format!("{}.jsonl", s.id), s))
        .collect::<BTreeMap<_, _>>();
    for entry in entries(shared)? {
        let folder = entry?.path();
        if profile::plain(&folder, false) {
            continue;
        }
        for child in entries(&folder)? {
            let path = child?.path();
            let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
                continue;
            };
            if let Some(file) = by_name.get(name) {
                if file.file(shared) != path {
                    return Err(AMBIGUOUS.into());
                }
                if !file.present(shared)? {
                    return Err(COLLISION.into());
                }
            }
        }
    }
    Ok(())
}
