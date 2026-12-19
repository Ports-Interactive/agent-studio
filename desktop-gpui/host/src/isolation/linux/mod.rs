//! Keep the paths and the filesystem operations on Linux. Only the Rust
//! binding reader decides which session IDs the selected login may copy.
//! Scope checks run in the detached native worker and never on the GPUI loop.
use super::*;

const LINUX: &str =
    "The Linux profile could not be checked. Verify the distribution and try again.";
#[cfg(windows)]
const REVIEW:&str="Review this account’s old Linux profile links. Back up the profile and remove any links outside Agent Studio 2.0 before trying again.";
#[cfg(any(windows, test))]
const SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/scope-transfer.sh"));

pub(super) fn change(
    data: &Path,
    selected: &profiles::Profile,
    row: &Value,
    host: &str,
    inspect: Option<bool>,
) -> Result<()> {
    if selected.provider != "claude"
        || !cfg!(windows)
        || !matches!(profile::mode(data), Some(profile::Mode::Private))
    {
        return Err(UNAVAILABLE.into());
    }
    let id = row["environmentId"].as_str().ok_or(CHANGED)?;
    let owner = Owner::new(selected, row, id)?;
    let key = data
        .join("managed-distributions")
        .join(id)
        .join(&selected.id);
    let gate = transitions(&key);
    let mut active = gate.lock().map_err(|_| CHANGED)?;
    let fleet = crate::saved::fleet(data, CHANGED, CHANGED)?;
    let host = unique(&fleet["environments"], host)?;
    let place = unique(&fleet["environments"], id)?;
    let name = crate::terminal::verified_distribution(host, place, "claude")?;
    let current = unique(&fleet["connections"], &owner.connection)?;
    if Owner::new(selected, current, id)? != owner
        || shares(current) != shares(row)
        || unique(&fleet["accounts"], &owner.account)?["provider"] != "claude"
        || selected.distribution.as_ref() != Some(&name)
    {
        return Err(CHANGED.into());
    }
    let shared = inspect.unwrap_or_else(|| selected.shares_directory());
    if inspect.is_none() && shared != shares(row) {
        return Err(CHANGED.into());
    }
    let stamp = (owner.clone(), shared, PathBuf::from(&name));
    if inspect.is_none() && active.selected.as_ref() == Some(&stamp) {
        return Ok(());
    }
    if inspect.is_none() {
        active.selected = None;
    }
    execute(data, selected, &owner, &name, shared, inspect.is_some())?;
    if inspect.is_none() {
        active.selected = Some(stamp);
    }
    Ok(())
}

#[cfg(not(windows))]
fn execute(_: &Path, _: &profiles::Profile, _: &Owner, _: &str, _: bool, _: bool) -> Result<()> {
    Err(LINUX.into())
}

#[cfg(windows)]
fn execute(
    data: &Path,
    profile: &profiles::Profile,
    owner: &Owner,
    place: &str,
    shared: bool,
    inspect: bool,
) -> Result<()> {
    use std::{
        io::BufReader,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    if !matches!(profile::mode(data), Some(profile::Mode::Private)) || profile.terminal.is_some() {
        return Err(UNAVAILABLE.into());
    }
    let mut child = Command::new(crate::runtime::inventory_program()?)
        .args([
            "--distribution",
            place,
            "--cd",
            "~",
            "--exec",
            "bash",
            "--noprofile",
            "--norc",
            "-c",
            SCRIPT,
            "studio-check",
            &profile.namespace,
            &owner.connection,
            &owner.environment,
            &owner.account,
            if shared { "shared" } else { "private" },
            if inspect { "inspect" } else { "apply" },
        ])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| LINUX)?;
    let result = exchange(
        data,
        profile,
        BufReader::new(child.stdout.take().ok_or(LINUX)?),
        child.stdin.take().ok_or(LINUX)?,
    );
    // Closing both pipes releases a script still awaiting an acknowledgement.
    let status = child.wait().map_err(|_| LINUX)?;
    if status.success() {
        return result;
    }
    if let Some(error) = result.err().filter(|error| error != LINUX) {
        return Err(error);
    }
    Err(match status.code() {
        Some(42) => REVIEW,
        Some(43) => sessions::COLLISION,
        Some(44) => RECOVER,
        Some(45) => sessions::PARTIAL,
        _ => LINUX,
    }
    .into())
}

#[cfg(any(windows, test))]
fn exchange(
    data: &Path,
    profile: &profiles::Profile,
    mut from: impl std::io::BufRead,
    mut to: impl Write,
) -> Result<()> {
    use std::collections::BTreeSet;
    let mut permitted = None;
    let mut seen = BTreeSet::new();
    let mut message = String::new();
    loop {
        message.clear();
        if from.read_line(&mut message).map_err(|_| LINUX)? == 0 {
            return Err(LINUX.into());
        }
        let parts = message.split_ascii_whitespace().collect::<Vec<_>>();
        match parts.as_slice() {
            ["claims"] if permitted.is_none() => {
                let claims = sessions::Claims::load(data, profile)?;
                for (id, required) in &claims.own {
                    writeln!(
                        to,
                        "{} {id}",
                        if *required { "required" } else { "optional" }
                    )
                    .map_err(|_| LINUX)?;
                }
                for id in &claims.legacy {
                    writeln!(to, "legacy {id}").map_err(|_| LINUX)?;
                }
                writeln!(to, "end")
                    .and_then(|_| to.flush())
                    .map_err(|_| LINUX)?;
                permitted = Some(claims.own);
            }
            ["record", id, bytes] if permitted.as_ref().is_some_and(|v| v.contains_key(*id)) => {
                if !seen.insert((*id).to_owned()) {
                    return Err(sessions::AMBIGUOUS.into());
                }
                let expected = bytes.parse::<u64>().map_err(|_| LINUX)?;
                let hash = verify(&mut from, id, expected)?;
                writeln!(to, "{hash}")
                    .and_then(|_| to.flush())
                    .map_err(|_| LINUX)?;
            }
            ["ready"] if permitted.is_some() => {
                if permitted.as_ref().is_some_and(|v| {
                    v.iter()
                        .any(|(id, required)| *required && !seen.contains(id))
                }) {
                    return Err(sessions::MISSING.into());
                }
                writeln!(to, "verified")
                    .and_then(|_| to.flush())
                    .map_err(|_| LINUX)?;
                permitted = None;
            }
            ["done"] if permitted.is_none() => return Ok(()),
            _ => return Err(LINUX.into()),
        }
    }
}

/// Reading lines instead of trusting a fixed byte count lets both sides
/// detect a file that shrank while streaming, without waiting on each other.
#[cfg(any(windows, test))]
fn verify(from: &mut impl std::io::BufRead, id: &str, expected: u64) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut line = vec![];
    let mut hash = Sha256::new();
    let mut matched = false;
    let mut bytes = 0u64;
    loop {
        line.clear();
        let length = from.read_until(b'\n', &mut line).map_err(|_| LINUX)?;
        if length == 0 || line.last() != Some(&b'\n') {
            return Err(sessions::PARTIAL.into());
        }
        if bytes == expected && line == b"\n" {
            break;
        }
        bytes += length as u64;
        if bytes > expected {
            return Err(sessions::PARTIAL.into());
        }
        matched |= sessions::observed(&line, id)?;
        hash.update(&line);
    }
    let digest = format!("{:x}", hash.finalize());
    let mut observed = String::new();
    from.read_line(&mut observed).map_err(|_| LINUX)?;
    if !matched || observed != format!("observed {digest}\n") {
        return Err(sessions::PARTIAL.into());
    }
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::Cursor;

    #[test]
    fn only_a_verified_bound_transcript_is_acknowledged() {
        let dir = tempfile::tempdir().unwrap();
        let profile = profiles::Profile {
            provider: "claude".into(),
            id: Uuid::new_v4().to_string(),
            isolated: true,
            distribution: Some("Linux QA".into()),
            ..Default::default()
        };
        let binding = dir.path().join("native-sessions");
        fs::create_dir(&binding).unwrap();
        let account = crate::providers::sessions::profile_account(&profile, "claude").unwrap();
        let sid = Uuid::new_v4().to_string();
        let other = Uuid::new_v4().to_string();
        write_new(
            &binding.join(format!("{}.json", Uuid::new_v4())),
            &json!({
                "version":2,"scope":"local","location":"example","account":account,"id":sid,
                "history":["message"],"instructions":"","received":true
            }),
        )
        .unwrap();
        let text = format!(
            "{}\n",
            json!({"type":"user","sessionId":sid,"message":"fresh"})
        );
        let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
        let body = format!("record {sid} {}\n{text}\nobserved {digest}\n", text.len());
        let input = format!("claims\n{body}ready\ndone\n");
        let run = |input: String| {
            let mut output = vec![];
            let result = exchange(dir.path(), &profile, Cursor::new(input), &mut output);
            (result, String::from_utf8(output).unwrap())
        };
        let (result, wire) = run(input.clone());
        result.unwrap();
        assert_eq!(wire, format!("required {sid}\nend\n{digest}\nverified\n"));
        for invalid in [
            "claims\nready\ndone\n".to_owned(),
            format!("claims\n{body}{body}ready\ndone\n"),
            input.replace(&digest, "stale"),
            input.replace(&text, ""),
            input.replace(&sid, &other),
            input.replace(&text, "partial"),
            input.replace("user", "hook"),
            input.replace(&text, &text.replace(&sid, &other)),
        ] {
            let (result, output) = run(invalid);
            assert!(result.is_err());
            assert!(!output.contains("verified"));
        }
    }

    #[test]
    fn transfer_script_is_fixed_and_the_same_as_the_launch_link_policy() {
        assert!(!SCRIPT.contains('\r'));
        assert!(!SCRIPT.contains("__SHARED_NAMES__"));
        let clause = format!(
            "for name in {} {}; do",
            linking::CLAUDE.dirs.join(" "),
            linking::CLAUDE.files.join(" ")
        );
        assert_eq!(SCRIPT.matches(&clause).count(), 2);
        assert!(SCRIPT.contains("studio_scope || studio_reject"));
        assert!(!SCRIPT.contains("CLAUDE_CONFIG_DIR"));
    }
}
