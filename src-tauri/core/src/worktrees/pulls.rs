//! The pull requests of a chat, read and changed with GitHub's own `gh` on the computer the chat runs
//! on, whose sign-in stays its own: this app sees no token of it. A folder's git says which
//! repositories it has on GitHub and which branch it is on, and everything after that names a
//! repository or a pull request by its address, so `gh` runs nowhere in particular. Where Windows has
//! none, the one of a WSL distribution that runs already answers, and none is started for it.
use super::{command, text, Place};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{process::Stdio, time::Duration};

/// How long GitHub is waited for. It answers in seconds or not at all.
const ANSWERS_IN: Duration = Duration::from_secs(90);
const MISSING: &str = "GitHub’s gh is not installed on this computer.";
const SIGNED_OUT: &str = "gh is not signed in on this computer.";
/// What is read of a pull request. The files come with what changed in them (`changed`).
const FIELDS: &str = "number,title,body,state,isDraft,url,headRefName,headRefOid,baseRefName,additions,\
deletions,changedFiles,createdAt,mergedAt,closedAt,mergeable,reviewDecision,statusCheckRollup,commits,comments,reviews";

/// What a window, or another device through the relay, asks about a chat's pull requests.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    /// The one of the branch the folder is on, open or ended `since` then, and those at the addresses
    /// `named`.
    List {
        path: String,
        #[serde(default)]
        named: Vec<String>,
        #[serde(default)]
        since: Option<String>,
        /// Nobody waits for the answer: a WSL distribution that does not run is not started for it.
        #[serde(default)]
        quiet: bool,
    },
    /// What one changes, file by file.
    Files {
        url: String,
    },
    Merge {
        url: String,
        how: How,
        /// Its branch goes from GitHub with it. The folder's own stays, and so does what it holds.
        delete: bool,
        /// The branch it goes into and its last commit, as whoever merges it read them. With another by now nothing is
        /// merged. A window of before names neither.
        #[serde(default)]
        into: Option<String>,
        #[serde(default)]
        head: Option<String>,
    },
    Draft {
        url: String,
        draft: bool,
    },
    Close {
        url: String,
    },
    Reopen {
        url: String,
    },
}

/// How a pull request's commits come onto the branch it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum How {
    Squash,
    Merge,
    Rebase,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    /// The branch the folder is on, where it is on one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub pulls: Vec<Pull>,
    /// Why there may be more that could not be read, in one line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Open,
    Merged,
    Closed,
}

/// A pull request with all that is shown of it but its files.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pull {
    pub url: String,
    pub number: u64,
    pub title: String,
    pub body: String,
    pub state: State,
    pub draft: bool,
    pub branch: String,
    /// The last commit of its branch on GitHub.
    pub head: String,
    pub into: String,
    pub added: u64,
    pub removed: u64,
    /// How many files it changes.
    pub files: u64,
    pub created_at: String,
    /// When it was merged or closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    /// Its changes and those of the branch it is for are in each other's way.
    pub conflicts: bool,
    pub checks: Vec<Check>,
    pub commits: Vec<Commit>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Standing {
    Passed,
    Failed,
    Runs,
    Waits,
    /// It had nothing to do here.
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub standing: Standing,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub began: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    /// Where GitHub tells more of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Commit {
    pub id: String,
    pub title: String,
}

/// What someone wrote on it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub by: String,
    pub text: String,
    pub at: String,
}

/// A file it changes, as a reply's own edits are told (`FilePatch`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_path: Option<String>,
    pub kind: &'static str,
    pub added: u64,
    pub removed: u64,
    /// None where GitHub shows no lines of it, as of a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hunks: Option<Vec<Hunk>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    pub lines: Vec<String>,
}

/// Why `gh` did not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Trouble {
    Missing,
    SignedOut,
    Other(String),
}

impl Trouble {
    fn says(self) -> String {
        match self {
            Self::Missing => MISSING.into(),
            Self::SignedOut => SIGNED_OUT.into(),
            Self::Other(says) => says,
        }
    }

    /// What `gh` wrote as it failed.
    fn of(code: Option<i32>, stderr: &[u8]) -> Self {
        let text = String::from_utf8_lossy(stderr);
        // Its own code for a missing sign-in.
        if code == Some(4) || text.contains("gh auth login") {
            return Self::SignedOut;
        }
        if code == Some(127) || text.contains("gh: command not found") {
            return Self::Missing;
        }
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        let line = lines.next().unwrap_or("gh failed.");
        let line = line.strip_prefix("X ").unwrap_or(line);
        Self::Other(line.chars().filter(|c| !c.is_control()).collect())
    }
}

async fn run(place: &Place, args: &[&str]) -> Result<Vec<u8>, Trouble> {
    let env = [
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("NO_COLOR", "1"),
    ];
    let mut command = match place {
        Place::Here => command(place, "gh", &env),
        // A login shell finds what its user installed for themselves.
        Place::Wsl(_) => {
            let mut command = command(place, "bash", &env);
            command.args(["-lc", r#"exec gh "$@""#, "gh"]);
            command
        }
    };
    command.args(args).stdin(Stdio::null());
    let answer = tokio::time::timeout(ANSWERS_IN, command.output()).await;
    let output = answer
        .map_err(|_| Trouble::Other("GitHub does not answer.".into()))?
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Trouble::Missing,
            _ => Trouble::Other("Cannot start gh.".into()),
        })?;
    match output.status.success() {
        true => Ok(output.stdout),
        false => Err(Trouble::of(output.status.code(), &output.stderr)),
    }
}

/// The WSL distributions that run now.
#[cfg(windows)]
async fn running() -> Vec<String> {
    let mut command = tokio::process::Command::new("wsl.exe");
    command.args(["--list", "--running", "--quiet"]);
    command.creation_flags(0x0800_0000).kill_on_drop(true);
    let answer = tokio::time::timeout(Duration::from_secs(10), command.output()).await;
    let Ok(Ok(output)) = answer else {
        return Vec::new();
    };
    // It writes UTF-16.
    let units: Vec<u16> = output
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let text = String::from_utf16_lossy(&units);
    let names = text.lines().map(str::trim).filter(|name| !name.is_empty());
    names
        .filter(|name| !name.starts_with("docker-desktop"))
        .map(str::to_owned)
        .collect()
}

#[cfg(not(windows))]
async fn running() -> Vec<String> {
    Vec::new()
}

/// Asks `gh` on the chat's own system, and on Windows that of a distribution where it has none.
async fn gh(place: &Place, args: &[&str]) -> Result<Vec<u8>, Trouble> {
    let first = run(place, args).await;
    if *place != Place::Here || first != Err(Trouble::Missing) {
        return first;
    }
    for distribution in running().await {
        match run(&Place::Wsl(distribution), args).await {
            Err(Trouble::Missing) => {}
            answer => return answer,
        }
    }
    first
}

/// Whether it can be a part of a repository's address, and nothing else.
fn plain(part: &str) -> bool {
    let own = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    !part.is_empty() && !part.starts_with('-') && !part.contains("..") && part.chars().all(own)
}

/// A repository on GitHub, as `gh` takes one: `github.com/owner/name`.
fn repository(remote: &str) -> Option<String> {
    let remote = remote.trim();
    let rest = remote
        .split_once("://")
        .map(|(_, rest)| rest)
        .or_else(|| remote.contains(':').then_some(remote))?;
    let rest = rest.rsplit_once('@').map_or(rest, |(_, rest)| rest);
    let (host, path) = rest.split_once(['/', ':'])?;
    // A port after the host is none of the path's.
    let path = match path.split_once('/') {
        Some((port, path)) if port.chars().all(|c| c.is_ascii_digit()) => path,
        _ => path,
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    (host.contains("github") && plain(host) && plain(owner) && plain(name))
        .then(|| format!("{host}/{owner}/{name}"))
}

/// The address of a pull request in its parts: its repository's host and path, and its number.
fn parts(url: &str) -> Result<(String, String, u64), String> {
    let invalid = || "This is no pull request’s address.".to_string();
    let rest = url.strip_prefix("https://").ok_or_else(invalid)?;
    let mut parts = rest.split('/');
    let (host, owner, name) = (parts.next(), parts.next(), parts.next());
    let (pull, number, more) = (parts.next(), parts.next(), parts.next());
    let known = |part: Option<&str>| {
        let part = part.filter(|part| plain(part)).ok_or_else(invalid);
        part.map(str::to_owned)
    };
    let number = number.and_then(|number| number.parse().ok());
    match (pull, number, more) {
        (Some("pull"), Some(number), None) => Ok((
            known(host)?,
            format!("{}/{}", known(owner)?, known(name)?),
            number,
        )),
        _ => Err(invalid()),
    }
}

/// The repositories a folder has on GitHub, and the branch it is on.
async fn of_folder(place: &Place, path: &str) -> (Vec<String>, String) {
    let remotes = ["config", "--get-regexp", r"^remote\..*\.url$"];
    let (remotes, branch) = tokio::join!(
        text(place, path, &remotes, &[]),
        text(place, path, &["branch", "--show-current"], &[]),
    );
    let mut repositories = Vec::new();
    for line in remotes.unwrap_or_default().lines() {
        let url = line.split_once(' ').map(|(_, url)| url);
        if let Some(own) = url.and_then(repository) {
            if !repositories.contains(&own) {
                repositories.push(own);
            }
        }
    }
    (repositories, branch.unwrap_or_default())
}

async fn list(place: &Place, path: &str, named: &[String], since: Option<&str>) -> Listed {
    let (repositories, branch) = of_folder(place, path).await;
    let mut asked: Vec<Vec<String>> = Vec::new();
    if !branch.is_empty() {
        asked.extend(repositories.iter().map(|own| {
            let args = [
                "pr", "list", "-R", own, "--head", &branch, "--state", "all", "--limit", "5",
                "--json", FIELDS,
            ];
            args.map(str::to_owned).to_vec()
        }));
    }
    let branches = asked.len();
    let named = named.iter().filter(|url| parts(url).is_ok());
    asked.extend(named.map(|url| {
        ["pr", "view", url, "--json", FIELDS]
            .map(str::to_owned)
            .to_vec()
    }));
    let answers = futures_util::future::join_all(asked.iter().map(|args| async move {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        gh(place, &args).await
    }));
    let mut listed = Listed {
        branch: Some(branch.clone()).filter(|branch| !branch.is_empty()),
        ..Listed::default()
    };
    for (at, answer) in answers.await.into_iter().enumerate() {
        let found = answer.map(|bytes| serde_json::from_slice(&bytes).unwrap_or(Value::Null));
        match found {
            Ok(Value::Array(found)) => {
                let found = found.iter().map(pull);
                let stands = |own: &Pull| match (&own.ended_at, since) {
                    (Some(ended), Some(since)) => ended.as_str() >= since,
                    (Some(_), None) => false,
                    (None, _) => true,
                };
                listed.pulls.extend(found.filter(stands));
            }
            Ok(found) => listed.pulls.push(pull(&found)),
            // One that is gone, or that its reader may not see, is no trouble of the others.
            Err(Trouble::Other(_)) if at >= branches && !listed.pulls.is_empty() => {}
            Err(trouble) => listed.trouble = Some(trouble.says()),
        }
    }
    let mut seen = std::collections::HashSet::new();
    listed.pulls.retain(|own| seen.insert(own.url.clone()));
    // What is open leads, then what ended last.
    listed.pulls.sort_by(|a, b| {
        let open = |own: &Pull| own.state == State::Open;
        (open(b), &b.ended_at, b.number).cmp(&(open(a), &a.ended_at, a.number))
    });
    listed
}

fn string(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_owned()
}

/// A time GitHub tells, or none: it writes the year 1 for what did not happen yet.
fn time(value: &Value, name: &str) -> Option<String> {
    let time = value[name].as_str()?;
    (!time.is_empty() && !time.starts_with("0001-")).then(|| time.to_owned())
}

fn pull(value: &Value) -> Pull {
    let count = |name: &str| value[name].as_u64().unwrap_or(0);
    let state = match value["state"].as_str() {
        Some("MERGED") => State::Merged,
        Some("CLOSED") => State::Closed,
        _ => State::Open,
    };
    let commits = value["commits"].as_array().into_iter().flatten();
    Pull {
        url: string(value, "url"),
        number: count("number"),
        title: string(value, "title"),
        body: string(value, "body"),
        state,
        draft: value["isDraft"] == true,
        branch: string(value, "headRefName"),
        head: string(value, "headRefOid"),
        into: string(value, "baseRefName"),
        added: count("additions"),
        removed: count("deletions"),
        files: count("changedFiles"),
        created_at: string(value, "createdAt"),
        ended_at: time(value, "mergedAt").or_else(|| time(value, "closedAt")),
        conflicts: value["mergeable"] == "CONFLICTING",
        checks: checks(&value["statusCheckRollup"]),
        commits: commits
            .map(|commit| Commit {
                id: string(commit, "oid"),
                title: string(commit, "messageHeadline"),
            })
            .collect(),
        notes: notes(value),
    }
}

/// The checks of its last commit, each as it ran last.
fn checks(value: &Value) -> Vec<Check> {
    let mut all: Vec<(String, Check)> = Vec::new();
    for own in value.as_array().into_iter().flatten() {
        let status = own.get("context").is_some();
        let (name, group) = match status {
            true => (string(own, "context"), String::new()),
            false => (string(own, "name"), string(own, "workflowName")),
        };
        let standing = match status {
            true => match own["state"].as_str() {
                Some("SUCCESS") => Standing::Passed,
                Some("FAILURE" | "ERROR") => Standing::Failed,
                _ => Standing::Runs,
            },
            false => match (own["status"].as_str(), own["conclusion"].as_str()) {
                (Some("COMPLETED"), Some("SUCCESS")) => Standing::Passed,
                (Some("COMPLETED"), Some("SKIPPED" | "NEUTRAL")) => Standing::Skipped,
                (Some("COMPLETED"), _) => Standing::Failed,
                (Some("IN_PROGRESS"), _) => Standing::Runs,
                _ => Standing::Waits,
            },
        };
        let address = if status { "targetUrl" } else { "detailsUrl" };
        let check = Check {
            name,
            standing,
            began: time(own, "startedAt"),
            ended: time(own, "completedAt"),
            url: Some(string(own, address)).filter(|url| !url.is_empty()),
        };
        // One that ran again stands for itself alone.
        match all
            .iter_mut()
            .find(|(of, known)| *of == group && known.name == check.name)
        {
            Some((_, known)) if known.began <= check.began => *known = check,
            Some(_) => {}
            None => all.push((group, check)),
        }
    }
    // Two of one name are told apart by what they belong to.
    let names: Vec<String> = all.iter().map(|(_, own)| own.name.clone()).collect();
    all.into_iter()
        .map(|(group, mut check)| {
            let same = names.iter().filter(|name| **name == check.name).count() > 1;
            if same && !group.is_empty() {
                check.name = format!("{group}: {}", check.name);
            }
            check
        })
        .collect()
}

/// What was written on it, and what its reviews came to, in their order.
fn notes(value: &Value) -> Vec<Note> {
    let by = |own: &Value| string(&own["author"], "login");
    let comments = value["comments"].as_array().into_iter().flatten();
    let comments = comments.map(|own| Note {
        by: by(own),
        text: string(own, "body"),
        at: string(own, "createdAt"),
    });
    let reviews = value["reviews"].as_array().into_iter().flatten();
    let reviews = reviews.filter_map(|own| {
        let body = string(own, "body");
        let text = match (body.is_empty(), own["state"].as_str()) {
            (false, _) => body,
            (true, Some("APPROVED")) => "Approved.".into(),
            (true, Some("CHANGES_REQUESTED")) => "Asks for changes.".into(),
            _ => return None,
        };
        Some(Note {
            by: by(own),
            text,
            at: string(own, "submittedAt"),
        })
    });
    let mut notes: Vec<Note> = comments.chain(reviews).collect();
    notes.sort_by(|a, b| a.at.cmp(&b.at));
    notes
}

/// The hunks of a file's patch, as GitHub writes them.
fn hunks(patch: &str) -> Vec<Hunk> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let span = |text: &str| {
        let text = text.trim_start_matches(['-', '+']);
        let (start, lines) = text.split_once(',').unwrap_or((text, "1"));
        (start.parse().unwrap_or(0), lines.parse().unwrap_or(0))
    };
    for line in patch.lines() {
        if let Some(head) = line.strip_prefix("@@ ") {
            let mut parts = head.split(' ');
            let old = span(parts.next().unwrap_or_default());
            let new = span(parts.next().unwrap_or_default());
            hunks.push(Hunk {
                old_start: old.0,
                old_lines: old.1,
                new_start: new.0,
                new_lines: new.1,
                lines: Vec::new(),
            });
        } else if let Some(hunk) = hunks.last_mut() {
            // Git's own word on a file without a last line break is no line of it.
            if !line.starts_with('\\') {
                hunk.lines.push(line.to_owned());
            }
        }
    }
    hunks
}

/// The files GitHub lists of a pull request, a page after another.
fn files(bytes: &[u8]) -> Vec<Changed> {
    let pages = serde_json::Deserializer::from_slice(bytes).into_iter::<Vec<Value>>();
    let files = pages.map_while(Result::ok).flatten();
    files
        .map(|file| Changed {
            path: string(&file, "filename"),
            previous_path: file["previous_filename"].as_str().map(str::to_owned),
            kind: match file["status"].as_str() {
                Some("added") => "added",
                Some("removed") => "deleted",
                Some("renamed") => "renamed",
                _ => "modified",
            },
            added: file["additions"].as_u64().unwrap_or(0),
            removed: file["deletions"].as_u64().unwrap_or(0),
            hunks: file["patch"].as_str().map(hunks),
        })
        .collect()
}

/// Does what is asked of the pull request at `url`.
async fn change(place: &Place, url: &str, args: &[&str]) -> Result<Value, String> {
    let (host, path, number) = parts(url)?;
    let (repository, number) = (format!("{host}/{path}"), number.to_string());
    let mut all = vec!["pr", args[0], &number, "-R", &repository];
    all.extend(&args[1..]);
    gh(place, &all).await.map_err(Trouble::says)?;
    Ok(Value::Null)
}

/// How `gh` is asked to merge one: it refuses where the last commit is another than `head`.
fn merging(how: How, delete: bool, head: Option<&str>) -> Result<Vec<&str>, String> {
    let how = match how {
        How::Squash => "--squash",
        How::Merge => "--merge",
        How::Rebase => "--rebase",
    };
    let mut args = vec!["merge", how];
    if delete {
        args.push("--delete-branch");
    }
    if let Some(head) = head {
        let is_commit = head.len() >= 40 && head.bytes().all(|own| own.is_ascii_hexdigit());
        if !is_commit {
            return Err("That is no commit.".into());
        }
        args.extend(["--match-head-commit", head]);
    }
    Ok(args)
}

/// Why one that is to go into `into` is not merged, where `gh` tells in `answer` that it goes elsewhere by now. Nothing it
/// takes itself refuses that.
fn goes_elsewhere(answer: &[u8], into: &str) -> Option<String> {
    let read: Value = serde_json::from_slice(answer).unwrap_or_default();
    let now = string(&read, "baseRefName");
    (now != into).then(|| match now.as_str() {
        "" => "GitHub did not say which branch it goes into. Nothing was merged.".into(),
        now => format!("It goes into {now} now, not into {into}. Nothing was merged."),
    })
}

/// Answers a window's request about the pull requests of a chat that runs in one of this computer's
/// environments.
pub async fn manage(
    app: crate::App,
    environment_id: String,
    request: Request,
) -> Result<Value, String> {
    let distribution = crate::folders::environment_distribution(&app, &environment_id)?;
    let linux = distribution.is_some() || !cfg!(windows);
    let place = distribution.map_or(Place::Here, Place::Wsl);
    match request {
        Request::List {
            path,
            named,
            since,
            quiet,
        } => {
            crate::folders::validate_path(&path, linux)?;
            if let Place::Wsl(distribution) = &place {
                let runs = |all: Vec<String>| {
                    let mut all = all.iter();
                    all.any(|own| crate::wsl::same_distribution(own, distribution))
                };
                if quiet && !runs(running().await) {
                    return Ok(json!(Listed::default()));
                }
            }
            super::making::ready(&app, &environment_id, &path).await;
            // A folder that is gone has no branch, and what was named stays.
            Ok(json!(list(&place, &path, &named, since.as_deref()).await))
        }
        Request::Files { url } => {
            let (host, path, number) = parts(&url)?;
            let of = format!("repos/{path}/pulls/{number}/files?per_page=100");
            let args = ["api", "--hostname", &host, "--paginate", &of];
            let answer = gh(&place, &args).await.map_err(Trouble::says)?;
            Ok(json!(files(&answer)))
        }
        Request::Merge {
            url,
            how,
            delete,
            into,
            head,
        } => {
            let args = merging(how, delete, head.as_deref())?;
            if let Some(into) = &into {
                parts(&url)?;
                let asks = ["pr", "view", &url, "--json", "baseRefName"];
                let answer = gh(&place, &asks).await.map_err(Trouble::says)?;
                if let Some(why) = goes_elsewhere(&answer, into) {
                    return Err(why);
                }
            }
            change(&place, &url, &args).await
        }
        Request::Draft { url, draft } => {
            let args: &[&str] = if draft {
                &["ready", "--undo"]
            } else {
                &["ready"]
            };
            change(&place, &url, args).await
        }
        Request::Close { url } => change(&place, &url, &["close"]).await,
        Request::Reopen { url } => change(&place, &url, &["reopen"]).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_names_its_repository_however_it_is_written() {
        for remote in [
            "https://github.com/tide/pool.git",
            "https://someone@github.com/tide/pool",
            "git@github.com:tide/pool.git",
            "ssh://git@github.com:22/tide/pool.git",
        ] {
            assert_eq!(
                repository(remote).as_deref(),
                Some("github.com/tide/pool"),
                "{remote}"
            );
        }
        assert_eq!(
            repository("git@github.harbour.example:tide/pool.git").as_deref(),
            Some("github.harbour.example/tide/pool")
        );
        for other in [
            "https://gitlab.com/tide/pool.git",
            "C:\\projects\\pool",
            "/home/me/pool",
            "https://github.com/tide",
            "https://github.com/tide/pool/$(x)",
        ] {
            assert_eq!(repository(other), None, "{other}");
        }
    }

    #[test]
    fn only_a_pull_requests_own_address_names_one() {
        let known = parts("https://github.com/tide/pool/pull/209").unwrap();
        assert_eq!(known, ("github.com".into(), "tide/pool".into(), 209));
        for other in [
            "http://github.com/tide/pool/pull/209",
            "https://github.com/tide/pool/issues/209",
            "https://github.com/tide/pool/pull/209/files",
            "https://github.com/tide/pool/pull/x",
            "https://github.com/-R/../pull/1",
            "--web",
        ] {
            assert!(parts(other).is_err(), "{other}");
        }
    }

    #[test]
    fn why_gh_failed_is_told_in_one_line() {
        let of = |code, text: &str| Trouble::of(Some(code), text.as_bytes());
        let signed_out = "To get started with GitHub CLI, please run:  gh auth login\n";
        assert_eq!(of(4, ""), Trouble::SignedOut);
        assert_eq!(of(1, signed_out), Trouble::SignedOut);
        assert_eq!(
            of(127, "bash: line 1: exec: gh: not found"),
            Trouble::Missing
        );
        let says =
            "X Pull request #209 is not mergeable: the base branch policy prohibits it.\nmore";
        assert_eq!(
            of(1, says).says(),
            "Pull request #209 is not mergeable: the base branch policy prohibits it."
        );
    }

    const HEAD: &str = "2e9f2bd1aa11bb22cc33dd44ee55ff6677889900";

    fn sample() -> Value {
        json!({
            "number": 209, "title": "Open the page with a chart", "body": "The page opens with it.",
            "state": "OPEN", "isDraft": false, "url": "https://github.com/tide/pool/pull/209",
            "headRefName": "tide-chart", "headRefOid": HEAD, "baseRefName": "main", "additions": 388,
            "deletions": 61,
            "changedFiles": 3, "createdAt": "2026-12-20T10:00:00Z", "mergedAt": null,
            "closedAt": null, "mergeable": "MERGEABLE",
            "commits": [{ "oid": "2e9f2bd1", "messageHeadline": "Draw the curve" }],
            "comments": [{ "author": { "login": "keeper" }, "body": "Reads well.",
                "createdAt": "2026-12-21T10:00:00Z" }],
            "reviews": [
                { "author": { "login": "mate" }, "body": "", "state": "APPROVED",
                    "submittedAt": "2026-12-20T12:00:00Z" },
                { "author": { "login": "mate" }, "body": "", "state": "COMMENTED",
                    "submittedAt": "2026-12-20T13:00:00Z" }
            ],
            "statusCheckRollup": [
                { "__typename": "CheckRun", "name": "Types", "workflowName": "Checks",
                    "status": "COMPLETED", "conclusion": "FAILURE",
                    "startedAt": "2026-12-20T10:01:00Z", "completedAt": "2026-12-20T10:02:00Z",
                    "detailsUrl": "https://github.com/tide/pool/actions/runs/1" },
                { "__typename": "CheckRun", "name": "Types", "workflowName": "Checks",
                    "status": "COMPLETED", "conclusion": "SUCCESS",
                    "startedAt": "2026-12-20T10:05:00Z", "completedAt": "2026-12-20T10:06:00Z",
                    "detailsUrl": "https://github.com/tide/pool/actions/runs/2" },
                { "__typename": "CheckRun", "name": "build", "workflowName": "Linux",
                    "status": "IN_PROGRESS", "conclusion": "", "startedAt": "2026-12-20T10:05:00Z",
                    "completedAt": "0001-01-01T00:00:00Z" },
                { "__typename": "CheckRun", "name": "build", "workflowName": "Windows",
                    "status": "QUEUED", "conclusion": "" },
                { "__typename": "CheckRun", "name": "Publish", "workflowName": "Release",
                    "status": "COMPLETED", "conclusion": "SKIPPED" },
                { "__typename": "StatusContext", "context": "deploy", "state": "PENDING",
                    "startedAt": "2026-12-20T10:05:00Z", "targetUrl": "https://pool.example" }
            ],
        })
    }

    #[test]
    fn a_pull_request_is_read_with_its_checks_as_they_ran_last() {
        let read = pull(&sample());
        assert_eq!(
            (read.number, read.added, read.removed, read.files),
            (209, 388, 61, 3)
        );
        assert_eq!(
            (read.branch.as_str(), read.head.as_str(), read.into.as_str()),
            ("tide-chart", HEAD, "main")
        );
        assert_eq!((read.state, read.ended_at.clone()), (State::Open, None));
        let checks: Vec<_> = read
            .checks
            .iter()
            .map(|check| (check.name.as_str(), check.standing))
            .collect();
        assert_eq!(
            checks,
            [
                ("Types", Standing::Passed),
                ("Linux: build", Standing::Runs),
                ("Windows: build", Standing::Waits),
                ("Publish", Standing::Skipped),
                ("deploy", Standing::Runs),
            ]
        );
        assert_eq!(read.checks[1].ended, None);
        let notes: Vec<_> = read
            .notes
            .iter()
            .map(|note| (&*note.by, &*note.text))
            .collect();
        assert_eq!(notes, [("mate", "Approved."), ("keeper", "Reads well.")]);
        let mut merged = sample();
        merged["state"] = "MERGED".into();
        merged["mergedAt"] = "2026-12-22T10:00:00Z".into();
        merged["mergeable"] = "CONFLICTING".into();
        let merged = pull(&merged);
        assert_eq!(merged.state, State::Merged);
        assert_eq!(merged.ended_at.as_deref(), Some("2026-12-22T10:00:00Z"));
        assert!(merged.conflicts);
    }

    /// What was read is what is merged, or nothing is.
    #[test]
    fn one_is_merged_at_the_commit_and_into_the_branch_that_were_read() {
        let args = merging(How::Squash, true, Some(HEAD)).unwrap();
        let all = [
            "merge",
            "--squash",
            "--delete-branch",
            "--match-head-commit",
            HEAD,
        ];
        assert_eq!(args, all);
        assert!(merging(How::Merge, false, Some("--admin")).is_err());
        // A window of before tells neither.
        let before = json!({ "op": "merge", "url": "https://github.com/tide/pool/pull/209",
            "how": "rebase", "delete": false });
        let Ok(Request::Merge {
            into,
            head,
            how,
            delete,
            ..
        }) = serde_json::from_value(before)
        else {
            panic!("it is understood");
        };
        assert_eq!((into, &head), (None, &None));
        assert_eq!(
            merging(how, delete, head.as_deref()).unwrap(),
            ["merge", "--rebase"]
        );
        let now = br#"{"baseRefName":"next"}"#;
        assert_eq!(goes_elsewhere(now, "next"), None);
        assert_eq!(
            goes_elsewhere(now, "main").as_deref(),
            Some("It goes into next now, not into main. Nothing was merged.")
        );
        assert!(goes_elsewhere(b"", "main").is_some());
    }

    #[test]
    fn its_files_come_with_what_changed_in_them() {
        let first = json!([{ "filename": "src/tide.ts", "status": "modified", "additions": 2,
            "deletions": 1, "patch": "@@ -121,3 +121,4 @@ svg\n a\n-b\n+c\n+d\n e\n\\ No newline at end of file" }]);
        let second = json!([
            { "filename": "src/wind.ts", "status": "added", "additions": 1, "deletions": 0,
                "patch": "@@ -0,0 +1 @@\n+a" },
            { "filename": "coast.png", "previous_filename": "map.png", "status": "renamed",
                "additions": 0, "deletions": 0 }
        ]);
        let read = files(format!("{first}{second}").as_bytes());
        let kinds: Vec<_> = read.iter().map(|file| (&*file.path, file.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("src/tide.ts", "modified"),
                ("src/wind.ts", "added"),
                ("coast.png", "renamed")
            ]
        );
        let hunk = &read[0].hunks.as_ref().unwrap()[0];
        assert_eq!(
            (
                hunk.old_start,
                hunk.old_lines,
                hunk.new_start,
                hunk.new_lines
            ),
            (121, 3, 121, 4)
        );
        assert_eq!(hunk.lines, [" a", "-b", "+c", "+d", " e"]);
        assert_eq!(read[1].hunks.as_ref().unwrap()[0].new_lines, 1);
        assert_eq!(read[2].hunks, None);
        assert_eq!(read[2].previous_path.as_deref(), Some("map.png"));
    }

    #[tokio::test]
    async fn a_folders_repositories_and_branch_are_read_from_its_git() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().to_string_lossy().into_owned();
        let git = |args: &'static [&'static str]| {
            let path = path.clone();
            async move {
                super::super::git(&Place::Here, &path, args, &[], None)
                    .await
                    .unwrap()
            }
        };
        git(&["init", "--quiet", "--initial-branch=wind"]).await;
        git(&["remote", "add", "origin", "git@github.com:tide/pool.git"]).await;
        git(&["remote", "add", "copy", "https://example.org/tide/pool.git"]).await;
        let read = of_folder(&Place::Here, &path).await;
        assert_eq!(read, (vec!["github.com/tide/pool".into()], "wind".into()));
    }
}
