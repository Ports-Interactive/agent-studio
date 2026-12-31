//! The WSL distributions of this computer. Listing them never starts one. Whatever runs in one does,
//! looking for its CLIs (`installations`) too, which the windows do for every distribution at once.
use serde::Serialize;
use std::future::Future;
use std::sync::Arc;
#[cfg(any(windows, test))]
use std::time::Duration;

/// How long a distribution may take to start a command before it counts as not answering. A
/// running distribution starts one within a second, and one WSL boots first within seconds. On
/// 2026-12-10 the instance WSL booted for Ubuntu started nothing for 55 minutes (its init waited
/// for WSL with no end), and every reply, usage reading and check there waited as long, showing
/// nothing.
#[cfg(any(windows, test))]
const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// How long a reply waits for its distribution before it says so.
#[cfg(any(windows, test))]
const NOTE_AFTER: Duration = Duration::from_secs(10);

/// Told the name of a distribution that keeps a reply waiting (`waiting`).
pub type Note = Arc<dyn Fn(&str) + Send + Sync>;

tokio::task_local! { static NOTE: Note; }

/// Runs `future`, a reply's work, telling `note` the name of a distribution that keeps it
/// waiting (`answered`). No async function, as `profiles::scope`.
pub fn waiting<T>(note: Note, future: impl Future<Output = T>) -> impl Future<Output = T> {
    NOTE.scope(note, future)
}

/// Why nothing ran in `distribution`: WSL started nothing there within `ANSWER_WITHIN`.
pub fn not_answering(distribution: &str) -> String {
    format!(
        "{distribution} is not answering. Restart it with wsl --terminate {distribution}, then try again."
    )
}

/// Whether `error` says that the current connection's distribution did not answer, which any
/// later command there would wait for as long.
pub fn silent(error: &str) -> bool {
    crate::profiles::current()
        .distribution
        .is_some_and(|distribution| error == not_answering(&distribution))
}

/// What `launch`, a command in `distribution`, gave, unless the distribution keeps it from
/// running: the reply waiting for it hears so after `NOTE_AFTER`, and it is given up after
/// `ANSWER_WITHIN`, the command ended with it (`kill_on_drop`).
#[cfg(any(windows, test))]
async fn answered<T>(distribution: &str, launch: impl Future<Output = T>) -> Result<T, String> {
    let mut launch = std::pin::pin!(launch);
    if let Ok(done) = tokio::time::timeout(NOTE_AFTER, launch.as_mut()).await {
        return Ok(done);
    }
    let _ = NOTE.try_with(|note| note(distribution));
    tokio::time::timeout(ANSWER_WITHIN - NOTE_AFTER, launch)
        .await
        .map_err(|_| not_answering(distribution))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Distribution {
    pub id: String,
    pub name: String,
    pub running: Option<bool>,
}

#[derive(Debug, Default, Serialize)]
pub struct Discovery {
    pub distributions: Vec<Distribution>,
    pub warning: Option<String>,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Launch {
    pub distribution: String,
    pub namespace: String,
    pub job: String,
    /// A separate Claude profile that shares the distribution's own Claude directory: the
    /// launch links it there first (`wsl-share.sh`).
    pub shared: bool,
}
/// `WSLENV` naming more variables that wsl.exe passes into the distribution (`NAME/u`, joined
/// with colons).
pub fn passing(entries: &str) -> String {
    match std::env::var("WSLENV") {
        Ok(current) if !current.is_empty() => format!("{current}:{entries}"),
        _ => entries.into(),
    }
}
/// The launch prefix without its per-launch job id, which only names that launch's cancel
/// marker: a parked WSL process serves a later reply whose prefix otherwise matches.
pub fn reusable_prefix(exe: &crate::providers::Executable) -> Vec<String> {
    match &exe.wsl {
        Some(launch) => exe
            .prefix
            .iter()
            .filter(|arg| **arg != launch.job)
            .cloned()
            .collect(),
        None => exe.prefix.clone(),
    }
}
impl Launch {
    #[cfg(any(windows, test))]
    pub fn prefix(&self, provider: &str, binary: &str, profile: &str) -> Vec<String> {
        let mut prefix = vec![
            "--distribution".into(),
            self.distribution.clone(),
            "--cd".into(),
            "~".into(),
            "--exec".into(),
            "bash".into(),
            "-lc".into(),
            embedded_script(&format!(
                "{}\n{}\n{}\n{}",
                include_str!("wsl-env.sh"),
                include_str!("wsl-share.sh"),
                include_str!("wsl-kill.sh"),
                include_str!("wsl-launch.sh")
            )),
            "agent-studio".into(),
            self.namespace.clone(),
            profile.into(),
            self.job.clone(),
            provider.into(),
            binary.into(),
        ];
        if self.shared {
            prefix.push("--agent-studio-shared".into());
        }
        prefix
    }
    pub async fn cancel(&self) {
        #[cfg(windows)]
        {
            // Only our generated job marker and job are read. Never stop an entire WSL
            // distribution.
            let script = embedded_script(&format!(
                "{}\n{}",
                include_str!("wsl-kill.sh"),
                include_str!("wsl-cancel.sh")
            ));
            let mut command = tokio::process::Command::new("wsl.exe");
            command
                .args([
                    "--distribution",
                    &self.distribution,
                    "--exec",
                    "bash",
                    "-c",
                    &script,
                    "agent-studio",
                    &self.namespace,
                    &self.job,
                ])
                .creation_flags(0x08000000)
                .kill_on_drop(true);
            // TERM, up to three seconds' grace, then KILL.
            let _ =
                tokio::time::timeout(std::time::Duration::from_secs(15), command.output()).await;
        }
    }
}

/// Whether two names are one distribution. Windows finds a distribution whatever the case its
/// name is written in, and other programs write it in their own: the Claude app records a folder
/// of `Ubuntu-26.04` under `\\wsl.localhost\ubuntu-26.04`. The name Connections saved stays
/// the one used, since chats' native sessions are bound under it.
pub fn same_distribution(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

#[cfg(any(windows, test))]
pub fn distribution_id(host: uuid::Uuid, name: &str) -> String {
    uuid::Uuid::new_v5(&host, format!("wsl:{}", name.to_lowercase()).as_bytes()).to_string()
}

pub async fn resolve(
    provider: &str,
    distribution: &str,
) -> Result<crate::providers::Executable, String> {
    #[cfg(windows)]
    {
        if !["codex", "claude"].contains(&provider) {
            return Err("WSL connections support Codex and Claude.".into());
        }
        answered(distribution, find(provider, distribution)).await?
    }
    #[cfg(not(windows))]
    {
        let _ = (provider, distribution);
        Err("WSL bridging is available from Windows.".into())
    }
}

/// The Linux CLI of `provider` in `distribution`, where a login shell there finds it.
#[cfg(windows)]
async fn find(provider: &str, distribution: &str) -> Result<crate::providers::Executable, String> {
    let installed = list(&["--list", "--quiet"]).await?.unwrap_or_default();
    let candidates: Vec<_> = installed
        .iter()
        .filter(|listed| same_distribution(listed, distribution))
        .map(|_| distribution.to_string())
        .collect();
    let profile = crate::profiles::current();
    for distro in candidates {
        let script = format!(
            "{}\ncommand -v -- \"$1\"",
            embedded_script(include_str!("wsl-env.sh"))
        );
        let mut command = tokio::process::Command::new("wsl.exe");
        command
            .args([
                "--distribution",
                &distro,
                "--cd",
                "~",
                "--exec",
                "bash",
                "-lc",
                &script,
                "agent-studio",
                provider,
            ])
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null());
        let Ok(output) = command.output().await else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !valid_linux_binary(&path) {
            continue;
        }
        let login = if profile.provider == provider && profile.isolated {
            profile.id.as_str()
        } else {
            "existing"
        };
        let launch = Launch {
            distribution: distro,
            namespace: if profile.namespace.is_empty() {
                "agent-studio".into()
            } else {
                profile.namespace.clone()
            },
            job: uuid::Uuid::new_v4().to_string(),
            shared: login != "existing" && profile.shares_directory(),
        };
        return Ok(crate::providers::Executable {
            provider: provider.into(),
            program: "wsl.exe".into(),
            prefix: launch.prefix(provider, &path, login),
            wsl: Some(launch),
        });
    }
    Err(format!(
        "{provider} CLI was not found in {}. Install its Linux CLI, then refresh Connections.",
        distribution
    ))
}

#[cfg(any(windows, test))]
fn valid_linux_binary(path: &str) -> bool {
    path.starts_with('/')
        && !path.chars().any(char::is_control)
        && ![".exe", ".cmd", ".bat"]
            .iter()
            .any(|suffix| path.to_lowercase().ends_with(suffix))
        && !(path.starts_with("/mnt/") && path.as_bytes().get(6) == Some(&b'/'))
}

#[cfg(any(windows, test))]
fn names(bytes: &[u8]) -> Result<Vec<String>, String> {
    // wsl.exe emits UTF-16LE through redirected Windows pipes, often without a BOM.
    let utf16 =
        bytes.starts_with(&[0xff, 0xfe]) || bytes.iter().skip(1).step_by(2).any(|b| *b == 0);
    let text = if utf16 {
        if !bytes.len().is_multiple_of(2) {
            return Err("WSL returned an incomplete distribution list. Refresh to retry.".into());
        }
        String::from_utf16(
            &bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| u16::from_le_bytes([v[0], v[1]]))
                .collect::<Vec<_>>(),
        )
        .map_err(|_| "WSL returned an unreadable distribution list.")?
    } else {
        String::from_utf8(bytes.to_vec())
            .map_err(|_| "WSL returned an unreadable distribution list.")?
    };
    let mut result = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let name = line.trim();
        if name.is_empty() {
            continue;
        }
        if name.chars().any(char::is_control) {
            return Err("WSL returned an invalid distribution name.".into());
        }
        if !result.iter().any(|n: &String| n.eq_ignore_ascii_case(name)) {
            result.push(name.to_string());
        }
    }
    Ok(result)
}

#[cfg(any(windows, test))]
fn inventory(
    host: uuid::Uuid,
    installed: Vec<String>,
    running: Option<Vec<String>>,
) -> Vec<Distribution> {
    installed
        .into_iter()
        .map(|name| Distribution {
            id: distribution_id(host, &name),
            running: running
                .as_ref()
                .map(|list| list.iter().any(|n| n.eq_ignore_ascii_case(&name))),
            name,
        })
        .collect()
}

#[cfg(windows)]
async fn list(args: &[&str]) -> Result<Option<Vec<String>>, String> {
    use std::process::Stdio;
    let mut command = tokio::process::Command::new("wsl.exe");
    command
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(0x08000000)
        .kill_on_drop(true);
    let output = match command.output().await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => {
            return Err("Cannot run WSL discovery. Check your Windows WSL installation.".into())
        }
        Ok(output) => output,
    };
    if !output.status.success() {
        return Err(
            "Windows could not list WSL distributions. Check WSL setup, then refresh.".into(),
        );
    }
    names(&output.stdout).map(Some)
}

pub async fn discover(environment_id: &str) -> Result<Discovery, String> {
    #[cfg(windows)]
    {
        let host = uuid::Uuid::parse_str(environment_id)
            .map_err(|_| "Invalid Windows environment identity")?;
        let Some(installed) = list(&["--list", "--quiet"]).await? else {
            return Ok(Discovery::default());
        };
        if installed.is_empty() {
            return Ok(Discovery::default());
        }
        let (running, warning) = match list(&["--list", "--running", "--quiet"]).await {
            Ok(Some(names)) => (Some(names), None),
            Ok(None) => (
                None,
                Some("WSL availability could not be checked. Refresh to retry.".into()),
            ),
            Err(error) => (None, Some(error)),
        };
        Ok(Discovery {
            distributions: inventory(host, installed, running),
            warning,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = environment_id;
        Ok(Discovery::default())
    }
}

/// Whether the distribution `name` runs now. Nothing is started to find out.
pub(crate) async fn is_running(name: &str) -> bool {
    #[cfg(windows)]
    {
        let running = list(&["--list", "--running", "--quiet"]).await;
        let mut running = running.ok().flatten().unwrap_or_default().into_iter();
        running.any(|own| same_distribution(&own, name))
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        false
    }
}

/// How long a distribution may take to start or to end: one starts its machine within seconds, and one
/// that starts nothing never answers.
#[cfg(windows)]
const POWER_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Starts the distribution `name`, or ends it with all that runs in it, as its user asks from its menu:
/// nothing else ever ends one.
pub async fn set_running(name: &str, running: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let installed = list(&["--list", "--quiet"]).await?.unwrap_or_default();
        let mut installed = installed.iter();
        let name = installed
            .find(|own| own.eq_ignore_ascii_case(name))
            .ok_or("Windows has no such distribution any more.")?;
        let mut command = tokio::process::Command::new("wsl.exe");
        match running {
            true => command.args(["--distribution", name, "--exec", "true"]),
            false => command.args(["--terminate", name]),
        };
        command
            .stdin(std::process::Stdio::null())
            .creation_flags(0x08000000)
            .kill_on_drop(true);
        let did = tokio::time::timeout(POWER_WAIT, command.output()).await;
        let does = if running { "start" } else { "stop" };
        match did {
            Ok(Ok(output)) if output.status.success() => Ok(()),
            _ => Err(format!("{name} did not {does}.")),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (name, running);
        Err("Only Windows runs distributions.".into())
    }
}

/// Embedded shell scripts run inside Linux, so they must keep LF endings even when a Windows
/// checkout rewrote the source files to CRLF before compilation; bash rejects `\r` with exit 2.
pub(crate) fn embedded_script(source: &str) -> String {
    source.replace("\r\n", "\n")
}
/// Inventory checks PATH inside one distribution, without authentication or Windows fallback.
pub async fn installations(
    distribution: &str,
) -> Result<Vec<crate::providers::CliInstallation>, String> {
    #[cfg(windows)]
    {
        let script = embedded_script(&format!(
            "{}\n{}",
            include_str!("wsl-env.sh"),
            include_str!("wsl-inventory.sh")
        ));
        let mut command = tokio::process::Command::new("wsl.exe");
        command
            .args([
                "--distribution",
                distribution,
                "--cd",
                "~",
                "--exec",
                "bash",
                "-lc",
                &script,
            ])
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null());
        let output = answered(distribution, command.output())
            .await?
            .map_err(|_| "Could not inspect CLIs in this WSL distribution.")?;
        if !output.status.success() {
            return Err("WSL CLI inspection failed. Check that the distribution is available, then refresh.".into());
        }
        parse_installations(&String::from_utf8_lossy(&output.stdout))
    }
    #[cfg(not(windows))]
    {
        let _ = distribution;
        Err("WSL inspection is available from Windows.".into())
    }
}
/// What Claude Code keeps of the sessions that may be listed under `name` inside a distribution, a JSON text a
/// line, by the list of the CLI `profile` runs there. Asked in there, for the list holds hundreds of files of CLIs
/// that are gone: read through `\\wsl.localhost` 556 of them took 1.6 seconds, and this 0.1 (2026-12-27).
pub async fn claude_sessions(
    distribution: &str,
    profile: &crate::profiles::Profile,
    name: &str,
) -> Option<String> {
    #[cfg(windows)]
    {
        let own = if profile.isolated { &*profile.id } else { "" };
        let part = plain_part(name);
        let script = embedded_script(include_str!("wsl-sessions.sh"));
        let mut command = tokio::process::Command::new("wsl.exe");
        command
            .args(["--distribution", distribution, "--cd", "~", "--exec"])
            .args(["bash", "-lc", &script, "sessions", &profile.namespace])
            .args([own, part])
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let output = command.output().await.ok()?;
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    }
    #[cfg(not(windows))]
    {
        let _ = (distribution, profile, name);
        None
    }
}
/// The longest part of `name` that JSON and a command line write as it is, for what only narrows a search down.
#[cfg(any(windows, test))]
fn plain_part(name: &str) -> &str {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let parts = name.split(|c| !plain(c));
    parts.max_by_key(|part| part.len()).unwrap_or_default()
}
#[cfg(any(windows, test))]
fn parse_installations(text: &str) -> Result<Vec<crate::providers::CliInstallation>, String> {
    ["codex", "claude", "gemini"]
        .into_iter()
        .map(|id| {
            let prefix = format!("agent-studio-cli\t{id}\t");
            let matches: Vec<_> = text
                .lines()
                .filter_map(|line| line.strip_prefix(&prefix))
                .collect();
            if matches.len() != 1 {
                return Err("WSL returned an incomplete CLI inventory. Refresh to retry.".into());
            }
            let path = matches[0];
            Ok(crate::providers::CliInstallation {
                id: id.into(),
                path: valid_linux_binary(path).then(|| path.to_string()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_distribution_is_the_same_in_any_case() {
        assert!(same_distribution("Ubuntu-26.04", "ubuntu-26.04"));
        assert!(same_distribution("Ubuntu", "Ubuntu"));
        assert!(!same_distribution("Ubuntu", "Ubuntu-26.04"));
        // One identity too, however Windows lists it.
        let host = uuid::Uuid::new_v4();
        assert_eq!(
            distribution_id(host, "Ubuntu-26.04"),
            distribution_id(host, "ubuntu-26.04")
        );
    }
    /// On 2026-12-10 WSL booted Ubuntu's instance and started nothing there for 55 minutes:
    /// replies showed nothing but Responding, and Stop could not end them.
    #[tokio::test(start_paused = true)]
    async fn a_distribution_that_starts_nothing_is_named_and_its_reply_hears_it_first() {
        let heard = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let told = heard.clone();
        let note: Note =
            Arc::new(move |distribution| told.lock().unwrap().push(distribution.into()));
        // A command that runs in time gives its result, and nothing is said.
        assert_eq!(
            waiting(note.clone(), answered("Ubuntu", async { 7 })).await,
            Ok(7)
        );
        assert!(heard.lock().unwrap().is_empty());
        // A distribution slow to boot keeps its command, and the reply hears that it waits.
        let slow = answered("Ubuntu", async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            8
        });
        assert_eq!(waiting(note.clone(), slow).await, Ok(8));
        assert_eq!(*heard.lock().unwrap(), ["Ubuntu"]);
        // One that starts nothing is given up after ANSWER_WITHIN, with what to do about it.
        let started = tokio::time::Instant::now();
        let never = answered("Ubuntu", std::future::pending::<()>());
        assert_eq!(
            waiting(note.clone(), never).await,
            Err(not_answering("Ubuntu"))
        );
        assert!(
            (ANSWER_WITHIN..ANSWER_WITHIN + Duration::from_secs(1)).contains(&started.elapsed())
        );
        assert_eq!(heard.lock().unwrap().len(), 2);
        assert!(not_answering("Ubuntu").contains("wsl --terminate Ubuntu"));
        // Outside a reply nobody is told, and the command is given up the same way.
        assert_eq!(
            answered("Debian", std::future::pending::<()>()).await,
            Err(not_answering("Debian"))
        );
        assert_eq!(heard.lock().unwrap().len(), 2);
    }
    #[tokio::test]
    async fn only_the_connections_own_distribution_counts_as_silent() {
        let error = not_answering("Ubuntu");
        assert!(!silent(&error));
        crate::profiles::scope(
            crate::profiles::Profile {
                distribution: Some("Ubuntu".into()),
                ..Default::default()
            },
            async {
                assert!(silent(&not_answering("Ubuntu")));
                assert!(!silent(&not_answering("Debian")));
                assert!(!silent(
                    "claude CLI was not found in Ubuntu. Install its Linux CLI, then refresh Connections."
                ));
            },
        )
        .await;
    }
    #[test]
    fn embedded_shell_scripts_reach_linux_with_lf_endings() {
        assert_eq!(embedded_script("a\r\nb\r\n"), "a\nb\n");
        let names = [
            "wsl-env.sh",
            "wsl-inventory.sh",
            "wsl-launch.sh",
            "wsl-cancel.sh",
            "wsl-share.sh",
            "folders-wsl.sh",
            "folders-windows-path.sh",
            "console-launch.sh",
            "console-store.sh",
            "worktree-include.sh",
        ];
        for (name, source) in names.iter().zip([
            include_str!("wsl-env.sh"),
            include_str!("wsl-inventory.sh"),
            include_str!("wsl-launch.sh"),
            include_str!("wsl-cancel.sh"),
            include_str!("wsl-share.sh"),
            include_str!("folders-wsl.sh"),
            include_str!("folders-windows-path.sh"),
            include_str!("console-launch.sh"),
            include_str!("console-store.sh"),
            include_str!("worktree-include.sh"),
        ]) {
            assert!(!embedded_script(source).contains('\r'), "{name}");
            // The repository pins these files to LF so every checkout embeds them unchanged.
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src")
                .join(name);
            let bytes = std::fs::read(&path).unwrap();
            assert!(
                !bytes.contains(&b'\r'),
                "{name} must use LF line endings; renormalize the checkout (see .gitattributes)"
            );
        }
    }
    #[test]
    fn installation_inventory_excludes_windows_shims_and_requires_all_results() {
        let values = parse_installations("profile noise\nagent-studio-cli\tcodex\t/home/test/.local/bin/codex\nagent-studio-cli\tclaude\t/mnt/c/Users/test/claude\nagent-studio-cli\tgemini\t\n").unwrap();
        assert_eq!(
            values[0].path.as_deref(),
            Some("/home/test/.local/bin/codex")
        );
        assert!(values[1].path.is_none());
        assert!(values[2].path.is_none());
        assert!(parse_installations("agent-studio-cli\tcodex\t/bin/codex\n").is_err());
        assert!(parse_installations("unavailable distribution").is_err());
    }
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Opt-in integration test against an installed WSL distribution; no provider prompts"]
    async fn a_real_distribution_runs_its_cli_under_a_name_saved_in_another_case() {
        let listed = list(&["--list", "--quiet"])
            .await
            .unwrap()
            .unwrap()
            .into_iter()
            .next()
            .expect("Install a WSL distribution first");
        let saved = if listed == listed.to_lowercase() {
            listed.to_uppercase()
        } else {
            listed.to_lowercase()
        };
        let exe = resolve("claude", &saved)
            .await
            .expect("Install Claude Code in the distribution first");
        assert_eq!(exe.wsl.as_ref().unwrap().distribution, saved);
        let output = exe.command().arg("--version").output().await.unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("Claude Code"));
    }
    /// npm links Claude Code 2.1.113 and later to its package's `bin/claude.exe`, the Linux
    /// binary its postinstall puts over a stub, so following the link reached a name the
    /// inventory refuses as a Windows program's.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Opt-in integration test against an installed WSL distribution; no provider prompts"]
    async fn a_real_wsl_inventory_counts_npms_claude_code_binary_and_still_refuses_windows_ones() {
        let distro = list(&["--list", "--quiet"])
            .await
            .unwrap()
            .unwrap()
            .into_iter()
            .next()
            .expect("Install a WSL distribution first");
        let inventory = embedded_script(&format!(
            "{}\n{}",
            include_str!("wsl-env.sh"),
            include_str!("wsl-inventory.sh")
        ));
        // npm's global prefix lives in a throwaway home, so the distribution's own CLIs stay unread.
        let script = r#"home="$(mktemp -d /tmp/agent-studio-inventory.XXXXXX)" || exit 1
trap 'rm -rf -- "$home"' EXIT
package="$home/.npm-global/lib/node_modules/@anthropic-ai/claude-code/bin"
mkdir -p "$package" "$home/.npm-global/bin"
ln -s ../lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe "$home/.npm-global/bin/claude"
cp /bin/true "$package/claude.exe"
HOME="$home" PATH=/usr/bin:/bin bash -c "$1"
echo agent-studio-windows-program
printf 'MZ\220\0' > "$package/claude.exe"
HOME="$home" PATH=/usr/bin:/bin bash -c "$1"
"#;
        let output = std::process::Command::new("wsl.exe")
            .args([
                "-d",
                &distro,
                "--exec",
                "bash",
                "-c",
                script,
                "agent-studio",
                &inventory,
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        let (linux, windows) = text.split_once("agent-studio-windows-program").unwrap();
        let claude = |text: &str| {
            parse_installations(text)
                .unwrap()
                .into_iter()
                .find(|cli| cli.id == "claude")
                .unwrap()
                .path
        };
        // Reported by npm's link, which is also what a chat there launches.
        let path = claude(linux).expect("npm's Claude Code reads as installed");
        assert!(
            path.starts_with("/tmp/agent-studio-inventory.")
                && path.ends_with("/.npm-global/bin/claude"),
            "{path}"
        );
        assert_eq!(claude(windows), None);
    }
    #[test]
    fn a_name_is_searched_for_by_what_needs_no_quoting() {
        assert_eq!(plain_part("agent-studio-59"), "agent-studio-59");
        assert_eq!(plain_part(r#"the "new" one-3a"#), "one-3a");
        assert_eq!(plain_part("a b"), "b");
        assert_eq!(plain_part("\u{9879}\u{76ee}"), "");
    }
    /// The sessions a Claude CLI lists in a distribution, by the list of the computer's account and by that of a
    /// separate one, whatever a login shell writes before them.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Opt-in integration test against an installed WSL distribution; no provider prompts"]
    async fn a_real_distribution_tells_the_sessions_a_name_may_mean() {
        let distro = list(&["--list", "--quiet"])
            .await
            .unwrap()
            .unwrap()
            .into_iter()
            .next()
            .expect("Install a WSL distribution first");
        let lists = r#"home="$(mktemp -d /tmp/agent-studio-sessions.XXXXXX)" || exit 1
trap 'rm -rf -- "$home"' EXIT
own="$home/.local/share/qa/profiles/claude/7f/sessions"
mkdir -p "$home/.claude/sessions" "$own"
printf '{"name":"app-59",\n"sessionId":"one"}' > "$home/.claude/sessions/1.json"
printf '{"name":"app-60","sessionId":"two"}\n' > "$home/.claude/sessions/2.json"
printf 'app-59' > "$home/.claude/sessions/1.key"
printf '{"name":"app-59","sessionId":"three"}\r\n' > "$own/3.json"
unset CLAUDE_CONFIG_DIR
export HOME="$home"
printf 'Welcome'
"#;
        let script = format!(
            "{lists}{}",
            embedded_script(include_str!("wsl-sessions.sh"))
        );
        let told = |account: &'static str, name: &'static str| {
            let output = std::process::Command::new("wsl.exe")
                .args(["-d", &distro, "--exec", "bash", "-c", &script, "sessions"])
                .args(["qa", account, name])
                .output()
                .unwrap();
            assert!(output.status.success());
            let told = String::from_utf8(output.stdout).unwrap();
            let lines = told.lines().map(str::to_string);
            lines.collect::<Vec<_>>()
        };
        let one = r#"{"name":"app-59","sessionId":"one"}"#;
        assert_eq!(told("", "app-59"), ["Welcome", one]);
        let three = r#"{"name":"app-59","sessionId":"three"}"#;
        assert_eq!(told("7f", "app-59"), ["Welcome", three]);
        assert_eq!(told("", "app-61"), ["Welcome"]);
        assert_eq!(told("", "").len(), 3);
        assert_eq!(told("another", "app-59"), ["Welcome"]);
    }
    #[test]
    fn bridge_arguments_are_data_and_windows_shims_are_rejected() {
        assert!(valid_linux_binary("/home/test/.local/bin/claude"));
        assert!(!valid_linux_binary("/mnt/c/Program Files/nodejs/codex"));
        assert!(!valid_linux_binary("/home/test/claude.exe"));
        assert!(!valid_linux_binary("/bin/claude\nextra"));
        let launch = Launch {
            distribution: "Ubuntu ' $(literal)".into(),
            namespace: "agent-studio-test".into(),
            job: uuid::Uuid::new_v4().to_string(),
            shared: false,
        };
        let prefix = launch.prefix("claude", "/home/test/CLI with spaces/claude", "existing");
        assert_eq!(prefix[1], "Ubuntu ' $(literal)");
        assert!(!prefix[7].contains("Ubuntu ' $(literal)"));
        assert_eq!(prefix.last().unwrap(), "/home/test/CLI with spaces/claude");
    }
    #[test]
    fn a_wsl_launch_keeps_one_reusable_identity_and_flags_shared_profiles() {
        let launch = |job: String, shared| Launch {
            distribution: "Ubuntu".into(),
            namespace: "agent-studio".into(),
            job,
            shared,
        };
        let exe = |launch: Launch, profile: &str| crate::providers::Executable {
            provider: "claude".into(),
            program: "wsl.exe".into(),
            prefix: launch.prefix("claude", "/home/u/.local/bin/claude", profile),
            wsl: Some(launch),
        };
        let profile = "11111111-1111-4111-8111-111111111111";
        let first = exe(launch(uuid::Uuid::new_v4().to_string(), true), profile);
        let second = exe(launch(uuid::Uuid::new_v4().to_string(), true), profile);
        // Each launch names its own cancel marker, yet a parked process serves the next reply.
        assert_ne!(first.prefix, second.prefix);
        assert_eq!(reusable_prefix(&first), reusable_prefix(&second));
        assert_eq!(first.prefix.last().unwrap(), "--agent-studio-shared");
        let own = exe(launch("job".into(), false), "existing");
        assert!(!own.prefix.iter().any(|arg| arg == "--agent-studio-shared"));
        assert_ne!(reusable_prefix(&first), reusable_prefix(&own));
    }
    #[cfg(windows)]
    /// Launches a profile that shares a throwaway Claude directory, passed as CLAUDE_CONFIG_DIR
    /// through WSLENV so the distribution's real ~/.claude is never touched.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Opt-in integration test against an installed WSL distribution; no provider prompts"]
    async fn a_real_wsl_profile_links_the_shared_claude_directory_before_its_cli_starts() {
        let distro = list(&["--list", "--quiet"])
            .await
            .unwrap()
            .unwrap()
            .into_iter()
            .next()
            .expect("Install a WSL distribution first");
        let run = |script: String| {
            let output = std::process::Command::new("wsl.exe")
                .args(["-d", &distro, "--exec", "bash", "-lc", &script])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        let namespace = format!("agent-studio-share-test-{}", uuid::Uuid::new_v4());
        let profile = uuid::Uuid::new_v4().to_string();
        let home = run("printf %s \"$HOME\"".into());
        let source = format!("{home}/.cache/{namespace}-claude");
        let config = format!("{home}/.local/share/{namespace}/profiles/claude/{profile}");
        run(format!(
            "mkdir -p '{config}/projects/k' '{source}' && printf transcript > '{config}/projects/k/s.jsonl'"
        ));
        let launch = Launch {
            distribution: distro.clone(),
            namespace: namespace.clone(),
            job: uuid::Uuid::new_v4().to_string(),
            shared: true,
        };
        let job = launch.job.clone();
        let exe = crate::providers::Executable {
            provider: "claude".into(),
            program: "wsl.exe".into(),
            prefix: launch.prefix("claude", "/bin/bash", &profile),
            wsl: Some(launch),
        };
        let output = exe
            .command()
            .env("CLAUDE_CONFIG_DIR", &source)
            .env("WSLENV", "CLAUDE_CONFIG_DIR/u")
            .args([
                "-c",
                r#"readlink "$CLAUDE_CONFIG_DIR/projects"; cat "$CLAUDE_CONFIG_DIR/projects/k/s.jsonl"; echo; umask; echo "$AGENT_STUDIO_JOB"; tr -d ' \n' < "$CLAUDE_CONFIG_DIR/settings.json"; echo"#,
            ])
            .stdin(std::process::Stdio::null())
            .output()
            .await
            .unwrap();
        run(format!(
            "rm -rf -- '{home}/.local/share/{namespace}' '{source}'"
        ));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        // The CLI reads its transcripts through the link, from the shared directory they moved to.
        assert_eq!(lines[0], format!("{source}/projects"));
        assert_eq!(lines[1], "transcript");
        // The CLI creates files with the user's own permissions, not the launcher's private ones.
        assert_ne!(lines[2], "0077");
        // Its commands inherit the job a stop finds them by.
        assert_eq!(lines[3], job);
        // The shared directory keeps transcripts that the Claude app and the terminal would
        // otherwise delete after 30 days.
        assert_eq!(lines[4], r#"{"cleanupPeriodDays":3650}"#);
    }
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Opt-in integration test against an installed WSL distribution; no provider prompts"]
    async fn real_wsl_bridge_preserves_stdin_isolates_profiles_and_kills_descendants() {
        use crate::providers::Executable;
        use std::process::Stdio;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let distro = list(&["--list", "--quiet"])
            .await
            .unwrap()
            .unwrap()
            .into_iter()
            .next()
            .expect("Install a WSL distribution first");
        let namespace = format!("agent-studio-bridge-test-{}", uuid::Uuid::new_v4());
        let make = |profile: &str| {
            let launch = Launch {
                distribution: distro.clone(),
                namespace: namespace.clone(),
                job: uuid::Uuid::new_v4().to_string(),
                shared: false,
            };
            Executable {
                provider: "claude".into(),
                program: "wsl.exe".into(),
                prefix: launch.prefix("claude", "/bin/bash", profile),
                wsl: Some(launch),
            }
        };
        let profile = uuid::Uuid::new_v4().to_string();
        let exe = make(&profile);
        let mut child = exe.command().args(["-c", r#"IFS= read -r value; printf '%s\n' "$value"; printf '%s\n' "$CLAUDE_CONFIG_DIR"; test -z "${ANTHROPIC_API_KEY-}""#])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let payload = "Literal $(do-not-run) `text` & quotes ' \" 日本語\n";
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.as_bytes())
            .await
            .unwrap();
        let output = child.wait_with_output().await.unwrap();
        assert!(
            output.status.success(),
            "WSL fixture failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.starts_with(payload));
        assert!(text.contains(&format!("/{namespace}/profiles/claude/{profile}")));
        // Per-chat Linux cwd is selected by a validated ID, independently of the login profile.
        let a = uuid::Uuid::new_v4().to_string();
        let b = uuid::Uuid::new_v4().to_string();
        let mut first_cwd = String::new();
        for (id, script) in [
            (
                &a,
                "printf '%s' retained > only-a.txt; printf '%s' \"$PWD\"",
            ),
            (&b, "test ! -e only-a.txt; printf '%s' \"$PWD\""),
            (
                &a,
                "test \"$(cat only-a.txt)\" = retained; printf '%s' \"$PWD\"",
            ),
        ] {
            let output = make("existing")
                .command()
                .args(["--agent-studio-standalone", id, "-c", script])
                .output()
                .await
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let cwd = String::from_utf8(output.stdout).unwrap();
            assert!(cwd.ends_with(&format!("/{namespace}/standalone/{id}")));
            if id == &a {
                if first_cwd.is_empty() {
                    first_cwd = cwd;
                } else {
                    assert_eq!(cwd, first_cwd);
                }
            } else {
                assert_ne!(cwd, first_cwd);
            }
        }
        let rejected = make("existing")
            .command()
            .args([
                "--agent-studio-standalone",
                "../escape",
                "-c",
                "echo should-not-run",
            ])
            .output()
            .await
            .unwrap();
        assert!(!rejected.status.success());
        assert!(rejected.stdout.is_empty());
        // Exercise the real directory change with literal shell characters and
        // prove an unavailable folder fails before the provider is started.
        let project = format!("/tmp/{namespace}/Project 'quoted' $(literal) 日本語");
        let output = make("existing")
            .command()
            .args(["-c", "mkdir -p -- \"$1\"", "fixture", &project])
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        let mut command = make("existing").command();
        let output = command
            .args(["--agent-studio-cwd", &project, "-c", "printf '%s' \"$PWD\""])
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), project);
        for folder in [format!("{project}/missing"), "relative/path".into()] {
            let output = make("existing")
                .command()
                .args(["--agent-studio-cwd", &folder, "-c", "echo should-not-run"])
                .output()
                .await
                .unwrap();
            assert!(!output.status.success());
            assert!(!String::from_utf8_lossy(&output.stdout).contains("should-not-run"));
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("Selected folder is unavailable")
            );
        }
        let output = make("existing")
            .command()
            .args(["-c", "rmdir -- \"$1\" \"${1%/*}\"", "cleanup", &project])
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        // A process of the same user that the launch did not start, which a stop leaves alone.
        let unrelated = tokio::process::Command::new("wsl.exe")
            .args([
                "-d",
                &distro,
                "--exec",
                "bash",
                "-c",
                "setsid sleep 123 >/dev/null 2>&1 </dev/null & sleep 1; printf '%s' \"$!\"",
            ])
            .creation_flags(0x08000000)
            .output()
            .await
            .unwrap();
        let unrelated = String::from_utf8(unrelated.stdout).unwrap();
        assert!(!unrelated.is_empty() && unrelated.chars().all(|c| c.is_ascii_digit()));
        let exe = make("existing");
        // The CLI, a command of its process group, one in a session of its own (as Claude Code runs
        // each shell command), and one left running by a parent that already ended.
        let mut child = exe
            .command()
            .args([
                "-c",
                "sleep 120 & descendant=$!; setsid sleep 121 & detached=$!; orphan=$(setsid sh -c 'sleep 122 >/dev/null 2>&1 & echo $!'); printf '%s %s %s %s\\n' \"$BASHPID\" \"$descendant\" \"$detached\" \"$orphan\"; wait",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let pids = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(pids.split_whitespace().count(), 4, "{pids}");
        let running = |pid: String| {
            let distro = distro.clone();
            async move {
                assert!(pid.chars().all(|c| c.is_ascii_digit()));
                let output = tokio::process::Command::new("wsl.exe")
                    .args([
                        "-d",
                        &distro,
                        "--exec",
                        "bash",
                        "-c",
                        "kill -0 -- \"$1\" 2>/dev/null && ! grep -q '^State:.*Z' \"/proc/$1/status\"",
                        "check",
                        &pid,
                    ])
                    .creation_flags(0x08000000)
                    .output()
                    .await
                    .unwrap();
                output.status.success()
            }
        };
        for pid in pids.split_whitespace() {
            assert!(
                running(pid.into()).await,
                "WSL process {pid} of {pids} did not start"
            );
        }
        exe.kill(&mut child).await;
        for pid in pids.split_whitespace() {
            assert!(
                !running(pid.into()).await,
                "WSL process {pid} of {pids} survived cancellation"
            );
        }
        assert!(
            running(unrelated.clone()).await,
            "A stop ended another process"
        );
        let _ = tokio::process::Command::new("wsl.exe")
            .args(["-d", &distro, "--exec", "kill", &unrelated])
            .creation_flags(0x08000000)
            .output()
            .await;
        // Early Stop must be respected even before the Linux wrapper creates its PID marker.
        let exe = make("existing");
        exe.wsl.as_ref().unwrap().cancel().await;
        let output = exe
            .command()
            .args(["-c", "echo should-not-run"])
            .output()
            .await
            .unwrap();
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stdout).contains("should-not-run"));
        let mut cleanup = tokio::process::Command::new("wsl.exe");
        cleanup.args(["-d", &distro, "--exec", "bash", "-c", "case \"$1\" in agent-studio-bridge-test-*) rm -rf -- \"$HOME/.local/share/$1\";; *) exit 1;; esac", "cleanup", &namespace]).creation_flags(0x08000000);
        assert!(cleanup.status().await.unwrap().success());
    }
    #[test]
    fn decodes_windows_pipes_and_utf8_without_parsing_localized_status_columns() {
        let text = "\u{feff}Ubuntu\r\nDebian\r\nUbuntu\r\n\r\n";
        let bytes: Vec<_> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(names(&bytes).unwrap(), ["Ubuntu", "Debian"]);
        assert_eq!(names(b"Ubuntu\nDebian\n").unwrap(), ["Ubuntu", "Debian"]);
        assert!(names(&[b'U', 0, b'b']).is_err());
        assert!(names(b"Ubuntu\x01").is_err());
        assert!(names(b"\r\n").unwrap().is_empty());
    }
    #[test]
    fn identities_are_stable_per_host_and_unknown_is_not_stopped() {
        let host = uuid::Uuid::new_v4();
        let first = inventory(
            host,
            vec!["Ubuntu".into(), "Debian".into()],
            Some(vec!["Ubuntu".into()]),
        );
        let second = inventory(host, vec!["ubuntu".into()], None);
        assert_eq!(first[0].id, second[0].id);
        assert_eq!(first[0].running, Some(true));
        assert_eq!(first[1].running, Some(false));
        assert_eq!(second[0].running, None);
        assert_ne!(
            first[0].id,
            inventory(uuid::Uuid::new_v4(), vec!["Ubuntu".into()], None)[0].id
        );
    }
}
