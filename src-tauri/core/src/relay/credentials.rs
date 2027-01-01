//! Only Agent Studio's own relay pairing. Never enumerate or read provider credentials.
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Pairing {
    pub url: String,
    pub token: String,
}

pub(super) fn target(identifier: &str, environment: &str) -> String {
    format!("{identifier}/relay/{environment}")
}

#[cfg(windows)]
mod windows {
    use super::Pairing;
    use std::ptr;
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_NOT_FOUND},
        Security::Credentials::{
            CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW,
            CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
        },
    };

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }

    pub(super) fn save(target: &str, pairing: &Pairing) -> Result<(), String> {
        let mut name = wide(target);
        let mut username = wide("Agent Studio relay");
        let mut bytes = serde_json::to_vec(pairing).map_err(|_| "Cannot encode relay pairing")?;
        if bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err("Relay address and key exceed Windows protected storage capacity".into());
        }
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: username.as_mut_ptr(),
            ..Default::default()
        };
        // All pointers remain valid for this synchronous call. The credential is scoped
        // to this Windows user, this machine, app identifier, and installation identity.
        let saved = unsafe { CredWriteW(&credential, 0) } != 0;
        bytes.fill(0);
        if saved {
            Ok(())
        } else {
            Err(
                "Cannot save relay pairing in Windows Credential Manager. Pairing was not changed."
                    .into(),
            )
        }
    }

    pub(super) fn load(target: &str) -> Result<Option<Pairing>, String> {
        let name = wide(target);
        let mut credential: *mut CREDENTIALW = ptr::null_mut();
        // CredRead allocates one block; it is always released below, including parse errors.
        if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) } == 0 {
            return if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err("Cannot read saved relay pairing from Windows Credential Manager. Retry or set up sync again.".into())
            };
        }
        let pairing = unsafe {
            let value = &*credential;
            let result = if value.CredentialBlob.is_null() || value.CredentialBlobSize == 0 {
                Err("Saved relay pairing is unreadable. Set up sync again.".into())
            } else {
                let bytes = std::slice::from_raw_parts_mut(
                    value.CredentialBlob,
                    value.CredentialBlobSize as usize,
                );
                let result = serde_json::from_slice(bytes)
                    .map(Some)
                    .map_err(|_| "Saved relay pairing is unreadable. Set up sync again.".into());
                bytes.fill(0);
                result
            };
            CredFree(credential.cast());
            result
        };
        pairing
    }

    pub(super) fn remove(target: &str) -> Result<(), String> {
        let name = wide(target);
        if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0
            || unsafe { GetLastError() } == ERROR_NOT_FOUND
        {
            Ok(())
        } else {
            Err("Cannot remove saved relay pairing from Windows Credential Manager. Disconnect was not completed; retry.".into())
        }
    }
}

/// The Mac's keychain, by way of Apple's own `security`. To macOS an app without a certificate of
/// Apple's is another one after each update, and may no longer read what it had written itself
/// unless its user types their password (tried on macOS 26: errSecAuthFailed). What `security`
/// wrote, `security` reads for every version.
///
/// Whether there is a pairing at all stands in the app's data (`FILE`): `security` says of a keychain
/// it could not search what it says of one without the item. So whoever left their relay stays away
/// from it, whatever a keychain still holds, a pairing that cannot be found is told of as one that is
/// lost, and a Mac without a relay is never asked for its keychain.
#[cfg(target_os = "macos")]
mod macos {
    use super::Pairing;
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use std::{
        collections::BTreeMap,
        fs,
        io::{self, Write as _},
        path::Path,
        process::{Command, ExitStatus, Output, Stdio},
        sync::{Mutex, MutexGuard, PoisonError},
    };

    /// In the app's data, the name of the item that holds its pairing.
    const FILE: &str = "relay-in-keychain";
    const ACCOUNT: &str = "Agent Studio relay";
    /// What `security` ends with where it finds no such item (errSecItemNotFound).
    const NOT_FOUND: i32 = 44;
    /// The longest line it reads, whose rest it takes for the next command.
    const LONGEST_LINE: usize = 4096;

    const LOST: &str = "The relay's key was not found in this Mac's keychain. Set up sync again.";
    const REFUSED: &str =
        "This Mac's keychain did not give out the relay's key. Restart Agent Studio or set up sync again.";
    const UNSAVED: &str =
        "Cannot save relay pairing in this Mac's keychain. Pairing was not changed.";
    const UNREMOVED: &str =
        "Cannot remove saved relay pairing from this Mac's keychain. Disconnect was not completed; retry.";

    type Answer = Result<Pairing, String>;
    /// What the keychain answered for each name, for as long as the app runs. The app looks again
    /// every few seconds while its relay is out of reach: each time would start a program, and a
    /// user who would not unlock the keychain would be asked for its password again and again.
    static ANSWERS: Mutex<BTreeMap<String, Answer>> = Mutex::new(BTreeMap::new());

    fn answers() -> MutexGuard<'static, BTreeMap<String, Answer>> {
        ANSWERS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn security() -> Command {
        let mut security = Command::new("/usr/bin/security");
        security.stdin(Stdio::null()).stderr(Stdio::null());
        security
    }

    fn of_the_item(command: &str, target: &str, more: &[&str]) -> io::Result<Output> {
        security()
            .args([command, "-a", ACCOUNT, "-s", target])
            .args(more)
            .output()
    }

    /// What the keychain holds under this name, or why `security` could not be asked.
    fn read(target: &str) -> io::Result<Answer> {
        let found = of_the_item("find-generic-password", target, &["-w"])?;
        Ok(match found.status.code() {
            Some(0) => STANDARD
                .decode(found.stdout.trim_ascii())
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .ok_or_else(|| "Saved relay pairing is unreadable. Set up sync again.".into()),
            Some(NOT_FOUND) => Err(LOST.into()),
            _ => Err(REFUSED.into()),
        })
    }

    /// Whether there is a keychain to write into. Without one macOS offers to make it, asks for a
    /// password for it, and keeps `security` waiting for that.
    fn is_there() -> bool {
        let named = security().arg("default-keychain").output();
        named.is_ok_and(|named| {
            let path = String::from_utf8_lossy(&named.stdout);
            named.status.success() && Path::new(path.trim().trim_matches('"')).exists()
        })
    }

    /// Has `security` do what `line` says, which it reads as its input: what a program was
    /// started with every user of the Mac can see.
    fn run(line: &str) -> io::Result<ExitStatus> {
        let mut security = security()
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let written = security
            .stdin
            .take()
            .map_or(Ok(()), |mut input| input.write_all(line.as_bytes()));
        let ended = security.wait()?;
        written.map(|()| ended)
    }

    /// Whether the app has a pairing in the keychain under this name.
    pub(super) fn is_saved(directory: &Path, target: &str) -> bool {
        match fs::read(directory.join(FILE)) {
            Ok(noted) => noted == target.as_bytes(),
            // Only where it is not there is there no pairing, and not where it cannot be read.
            Err(error) => error.kind() != io::ErrorKind::NotFound,
        }
    }

    /// Writes that down, whole or not at all: half a name would count as no pairing.
    fn note(directory: &Path, target: &str) -> io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(target.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(directory.join(FILE))?;
        Ok(())
    }

    pub(super) fn save(directory: &Path, target: &str, pairing: &Pairing) -> Result<(), String> {
        let secret = serde_json::to_vec(pairing).map_err(|_| "Cannot encode relay pairing")?;
        let secret = STANDARD.encode(secret);
        let line = format!(
            "add-generic-password -U -a \"{ACCOUNT}\" -l \"{ACCOUNT}\" -s \"{target}\" -w \"{secret}\"\n"
        );
        if line.len() > LONGEST_LINE {
            return Err("Relay address and key are longer than a Mac can save.".into());
        }
        let mut answers = answers();
        if !is_there() || !run(&line).is_ok_and(|ended| ended.success()) {
            return Err(UNSAVED.into());
        }
        // Saved is what the next start finds.
        let kept = match read(target) {
            Ok(Ok(kept)) if kept.url == pairing.url && kept.token == pairing.token => kept,
            _ => return Err(UNSAVED.into()),
        };
        note(directory, target).map_err(|_| UNSAVED)?;
        answers.insert(target.to_owned(), Ok(kept));
        Ok(())
    }

    pub(super) fn load(directory: &Path, target: &str) -> Result<Option<Pairing>, String> {
        if !is_saved(directory, target) {
            return Ok(None);
        }
        let mut answers = answers();
        let answer = match answers.get(target) {
            Some(answer) => answer.clone(),
            None => {
                let answer = read(target).map_err(|_| REFUSED)?;
                answers.insert(target.to_owned(), answer.clone());
                answer
            }
        };
        answer.map(Some)
    }

    pub(super) fn remove(directory: &Path, target: &str) -> Result<(), String> {
        let mut answers = answers();
        let removed = of_the_item("delete-generic-password", target, &[]);
        let ended = removed.ok().and_then(|removed| removed.status.code());
        if !matches!(ended, Some(0 | NOT_FOUND)) {
            return Err(UNREMOVED.into());
        }
        match fs::remove_file(directory.join(FILE)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(UNREMOVED.into()),
            _ => {
                answers.remove(target);
                Ok(())
            }
        }
    }

    /// As the next start of the app begins.
    #[cfg(test)]
    pub(super) fn forget(target: &str) {
        answers().remove(target);
    }
    #[cfg(test)]
    pub(super) fn answered(target: &str, answer: Answer) {
        answers().insert(target.to_owned(), answer);
    }
}

pub(super) fn save(directory: &Path, target: &str, pairing: &Pairing) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return macos::save(directory, target, pairing);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = directory;
        #[cfg(windows)]
        return windows::save(target, pairing);
        #[cfg(not(windows))]
        {
            let _ = (target, pairing);
            Ok(()) // Elsewhere it is kept in memory alone.
        }
    }
}

pub(super) fn load(directory: &Path, target: &str) -> Result<Option<Pairing>, String> {
    #[cfg(target_os = "macos")]
    return macos::load(directory, target);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = directory;
        #[cfg(windows)]
        return windows::load(target);
        #[cfg(not(windows))]
        {
            let _ = target;
            Ok(None)
        }
    }
}

/// Whether there is one to load, asked of nobody who might have to answer first.
pub(super) fn is_saved(directory: &Path, target: &str) -> bool {
    #[cfg(target_os = "macos")]
    return macos::is_saved(directory, target);
    #[cfg(not(target_os = "macos"))]
    load(directory, target).is_ok_and(|saved| saved.is_some())
}

pub(super) fn remove(directory: &Path, target: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return macos::remove(directory, target);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = directory;
        #[cfg(windows)]
        return windows::remove(target);
        #[cfg(not(windows))]
        {
            let _ = target;
            Ok(())
        }
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;

    /// What the app finds at its next start.
    fn load(directory: &Path, target: &str) -> Result<Option<Pairing>, String> {
        #[cfg(target_os = "macos")]
        macos::forget(target);
        super::load(directory, target)
    }

    fn unique() -> String {
        target(
            "com.vinicius.agentstudio.test",
            &uuid::Uuid::new_v4().to_string(),
        )
    }

    fn synthetic(key: &str) -> Pairing {
        Pairing {
            url: "https://relay.example.com".into(),
            token: key.repeat(2),
        }
    }

    /// Takes what a test saved out of the system's store, also after one that failed.
    struct Cleanup(tempfile::TempDir, String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = remove(self.0.path(), &self.1);
        }
    }

    #[test]
    fn protected_pairing_roundtrips_isolates_replaces_and_forgets() {
        let saved = Cleanup(tempfile::tempdir().unwrap(), unique());
        let (data, name) = (saved.0.path(), &saved.1);
        assert!(load(data, name).unwrap().is_none());
        assert!(!is_saved(data, name));
        let mut pairing = synthetic("synthetic-test-key-");
        save(data, name, &pairing).unwrap();
        assert!(is_saved(data, name));
        let restored = load(data, name).unwrap().unwrap();
        assert_eq!(restored.url, pairing.url);
        assert!(restored.token == pairing.token);
        let other = format!("{name}/other-profile");
        assert!(load(data, &other).unwrap().is_none());
        pairing.token = "synthetic-replacement-key-".repeat(2);
        save(data, name, &pairing).unwrap();
        assert!(load(data, name).unwrap().unwrap().token == pairing.token);
        let oversized = Pairing {
            url: pairing.url.clone(),
            token: "x".repeat(3000),
        };
        assert!(save(data, name, &oversized).is_err());
        assert!(load(data, name).unwrap().unwrap().token == pairing.token);
        remove(data, name).unwrap();
        assert!(!is_saved(data, name));
        remove(data, name).unwrap();
        assert!(load(data, name).unwrap().is_none());
    }

    /// Asking the keychain starts a program, and may ask its user for a password: once is enough.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_keychain_is_asked_once_whatever_it_answers() {
        let saved = Cleanup(tempfile::tempdir().unwrap(), unique());
        let (data, name) = (saved.0.path(), &saved.1);
        save(data, name, &synthetic("synthetic-test-key-")).unwrap();
        for answer in [Err("refused".into()), Ok(synthetic("another-key-"))] {
            macos::answered(name, answer.clone());
            let found = super::load(data, name).map(|found| found.unwrap().token);
            assert_eq!(found, answer.map(|pairing| pairing.token));
        }
        let kept = load(data, name).unwrap().unwrap();
        assert!(kept.token == "synthetic-test-key-".repeat(2));
    }

    /// `security` says the same of a keychain it cannot search and of one without the item.
    #[cfg(target_os = "macos")]
    #[test]
    fn who_left_stays_away_from_a_key_that_stayed_and_one_that_went_is_told_of() {
        let saved = Cleanup(tempfile::tempdir().unwrap(), unique());
        let (data, name) = (saved.0.path(), &saved.1);
        let pairing = synthetic("synthetic-test-key-");
        save(data, name, &pairing).unwrap();
        // Another folder of data with the same item in reach: that of one who left, or a copy's.
        let elsewhere = tempfile::tempdir().unwrap();
        assert!(load(elsewhere.path(), name).unwrap().is_none());
        assert!(!is_saved(elsewhere.path(), name));
        // The item goes behind the app's back.
        remove(elsewhere.path(), name).unwrap();
        assert!(is_saved(data, name));
        let told = load(data, name).err().unwrap();
        assert!(told.contains("not found in this Mac's keychain"), "{told}");
        save(data, name, &pairing).unwrap();
        assert!(load(data, name).unwrap().is_some());
    }
}
