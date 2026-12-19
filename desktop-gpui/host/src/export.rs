//! User-requested portable downloads are separate from the live workspace
//! writer. Streams are disposable until committed. Never hold up a save
//! or replay a partially written JSON file after a disk error.
use crate::{AppHandle, Client, Manager, Reply};
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};
use tempfile::NamedTempFile;

pub(super) const DIRECTORY: &str = "native_export_location";
const UNAVAILABLE: &str = "Cannot locate Downloads.";
const FAILED: &str = "Cannot write workspace export.";

/// Runs only in the dedicated, locked profile host. In QA the destination
/// must be below the test profile. Installed-CLI checks cannot download.
pub(super) async fn directory(app: AppHandle) -> Result<Value, String> {
    crate::panics::spawn_blocking(move || {
        let root = app.path().download_dir().map_err(|_| UNAVAILABLE)?;
        fs::create_dir_all(&root).map_err(|_| FAILED)?;
        Ok(Value::String(root.to_str().ok_or(UNAVAILABLE)?.to_owned()))
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

impl Client {
    fn export_directory(&self) -> Result<PathBuf, String> {
        let Reply::Done(result) = self
            .request(DIRECTORY, Value::Null)
            .recv()
            .map_err(|_| UNAVAILABLE)?
        else {
            return Err(UNAVAILABLE.into());
        };
        let path = PathBuf::from(result?.as_str().ok_or(UNAVAILABLE)?);
        if !path.is_absolute() || path.parent().is_none() {
            return Err(UNAVAILABLE.into());
        }
        Ok(path)
    }

    /// Blocking. Call on the same background worker that streams each chat.
    /// Only the profile service decides where the file can be created.
    pub fn begin_workspace_export(&self) -> Result<WorkspaceExport, String> {
        let root = self.export_directory()?;
        let file = tempfile::Builder::new()
            .prefix(".agent-studio-")
            .suffix(".partial")
            .tempfile_in(&root)
            .map_err(|_| FAILED)?;
        Ok(WorkspaceExport {
            file,
            root,
            host: self.clone(),
        })
    }
}

pub struct WorkspaceExport {
    file: NamedTempFile,
    root: PathBuf,
    host: Client,
}

impl Write for WorkspaceExport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl WorkspaceExport {
    /// Blocking. Dropping the writer instead removes the incomplete export.
    pub fn finish(mut self) -> Result<PathBuf, String> {
        self.flush()
            .and_then(|()| self.file.as_file().sync_all())
            .map_err(|_| FAILED)?;
        if self.host.export_directory()? != self.root {
            return Err(UNAVAILABLE.into());
        }
        let path = self
            .root
            .join(format!("agent-studio-{}.json", uuid::Uuid::new_v4()));
        crate::durable::persist_noclobber(self.file, &path).map_err(|_| FAILED)?;
        Ok(path)
    }
}
