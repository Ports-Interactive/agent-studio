//! Keep the old workspace whole before publishing the first split manifest.
//! Fall back to the same-directory staging convention used by ordinary saves.
//! A truncated copy must never masquerade as a valid previous backup.
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::Path,
    time::SystemTime,
};
use tempfile::NamedTempFile;

#[cfg(test)]
thread_local! {
    pub(super) static COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn boundary() {
    #[cfg(test)]
    crate::interruption::boundary();
}

fn link(source: &Path, destination: &Path) -> bool {
    #[cfg(test)]
    if COPY.get() {
        return false;
    }
    fs::hard_link(source, destination).is_ok()
}

pub(super) fn snapshot(source: &Path, destination: &Path) -> io::Result<()> {
    if !crate::profile::plain(source, false) || source.parent() != destination.parent() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let parent = destination.parent().ok_or(ErrorKind::InvalidInput)?;
    match destination.symlink_metadata() {
        // The original release preserves the first backup even if a different
        // workspace of this version is later restored.
        Ok(info) if info.len() != 0 && crate::profile::plain(destination, false) => {
            File::open(destination)?;
        }
        Ok(_) => return Err(ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let expected = source.metadata()?.len();
            if expected == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            boundary();
            if link(source, destination) {
                boundary();
                let output = File::options().write(true).open(destination)?;
                output.set_modified(SystemTime::now())?;
                output.sync_all()?;
            } else {
                let mut output = NamedTempFile::new_in(parent)?;
                let mut input = File::open(source)?;
                boundary();
                // Force a realistic short copy at a test-only crash point.
                #[cfg(test)]
                {
                    use io::Read;
                    io::copy(&mut input.by_ref().take(expected / 2), &mut output)?;
                    boundary();
                }
                io::copy(&mut input, &mut output)?;
                if output.as_file().metadata()?.len() != expected {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                boundary();
                output.as_file().sync_all()?;
                boundary();
                crate::durable::persist_noclobber(output, destination)?;
            }
            boundary();
        }
        Err(error) => return Err(error),
    }
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    boundary();
    Ok(())
}
