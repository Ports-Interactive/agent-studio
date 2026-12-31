//! A folder's git repository as the computer that has it tells of it (src/lib/chat-worktrees.ts): the
//! branches a new chat can start from, what a switch came to, and what a worktree holds. A worktree
//! is named by its id, never by a path.
use crate::model::{
    HasModel, Mention,
    read::{each, maybe},
    settings::LastBranch,
};
use futures::future::BoxFuture;
use gpui_kit::{App, SharedString};
use icu_normalizer::DecomposingNormalizerBorrowed;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

/// A branch a new chat can start from.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Branch {
    pub name: SharedString,
    /// The remote that has it, when the repository has no branch of its own by that name.
    #[serde(default)]
    pub remote: Option<SharedString>,
    /// The folder in the other worktree that has it checked out.
    #[serde(default)]
    pub worktree: Option<SharedString>,
}

/// A folder's repository, its branches the most recently committed first.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Repository {
    /// Whether a chat can start from a branch or a worktree here.
    #[serde(default)]
    pub repository: bool,
    /// The branch the folder is on, or the commit when it is on none.
    #[serde(default, deserialize_with = "maybe")]
    pub current: Option<SharedString>,
    #[serde(default, deserialize_with = "maybe")]
    pub commit: Option<SharedString>,
    /// The repository's main branch.
    #[serde(default, deserialize_with = "maybe")]
    pub default: Option<SharedString>,
    #[serde(default, deserialize_with = "each")]
    pub branches: Vec<Branch>,
    /// Where a chat's worktree of the folder goes: a computer of before 2.0.5 says so only of one it has
    /// made (`create`).
    #[serde(default, deserialize_with = "maybe")]
    pub apart: Option<Apart>,
}

/// What a chat's worktree is called stands between the two, which makes the folder the chat works in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Apart {
    pub before: String,
    pub after: String,
}

impl Repository {
    /// The branches as a picker lists them (`listedBranches`): the one the folder is on, the
    /// repository's main one, then the rest as its computer gave them.
    pub fn listed(&self) -> Vec<&Branch> {
        let first = [&self.current, &self.default];
        let rank = |branch: &&Branch| {
            let mut first = first.iter();
            let found = first.position(|name| name.as_ref() == Some(&branch.name));
            found.unwrap_or(2)
        };
        let mut branches: Vec<&Branch> = self.branches.iter().collect();
        branches.sort_by_key(rank);
        branches
    }

    pub fn find(&self, name: &str) -> Option<&Branch> {
        self.branches.iter().find(|branch| branch.name == name)
    }

    /// The branch a new chat starts from: the chosen one while the repository has it
    /// (`startingBranch`).
    pub fn starting(&self, chosen: Option<&str>) -> Option<&SharedString> {
        let chosen = chosen.and_then(|name| self.find(name));
        chosen.map(|branch| &branch.name).or(self.current.as_ref())
    }

    /// What the folder is on: its branch, or its commit when it is on none.
    pub fn stands_on(&self) -> Option<&SharedString> {
        self.current.as_ref().or(self.commit.as_ref())
    }

    /// What the next new chats in the folder start from, once `branch` was chosen for one there
    /// (`asLastBranch`).
    pub fn as_last(&self, branch: SharedString) -> LastBranch {
        // A folder that is on the branch already has nothing to be put on.
        let is_there = self.current.as_ref() == Some(&branch);
        let on = self.stands_on().filter(|_| !is_there).cloned();
        LastBranch { branch, on }
    }
}

/// The branch a new chat asks for (`askedBranch`): the one chosen for it, else the one last chosen in
/// its folder, else none, for the folder as it is. A worktree is made from the one last chosen
/// wherever the folder is. Without one the folder itself is put on it, while it stays where it was as
/// that was chosen: never from where its reader, or an agent, has put it since. Without
/// `repository`, which is yet to be read, it may hold.
pub fn asked(
    repository: Option<&Repository>,
    apart: bool,
    chosen: Option<&SharedString>,
    last: Option<&LastBranch>,
) -> Option<SharedString> {
    if chosen.is_some() {
        return chosen.cloned();
    }
    let last = last?;
    let holds = match repository {
        Some(known) => {
            let stays = last.on.is_some() && last.on.as_ref() == known.stands_on();
            (apart || stays) && known.find(&last.branch).is_some()
        }
        None => apart || last.on.is_some(),
    };
    holds.then(|| last.branch.clone())
}

/// What becomes of a folder's uncommitted changes before it is put on another branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Handling {
    Stash,
    Commit,
    Discard,
}

/// A folder's uncommitted changes, which are in the way of a switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Changes {
    pub files: usize,
    #[serde(default)]
    pub additions: u64,
    #[serde(default)]
    pub deletions: u64,
}

/// What a switch came to.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "result", rename_all = "camelCase")]
pub enum Switched {
    Done,
    Changes(Changes),
    /// Another worktree has the branch, with its id when Agent Studio made that for a chat, or is to, and
    /// the branch it is made from.
    Elsewhere {
        path: SharedString,
        #[serde(default)]
        id: Option<SharedString>,
        #[serde(default)]
        base: Option<SharedString>,
    },
}

/// A worktree made for a chat.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Made {
    pub path: SharedString,
    pub branch: SharedString,
    #[serde(default)]
    pub base: Option<SharedString>,
}

/// What removing a worktree would lose, and whether its branch stays for the commits it has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Held {
    pub files: usize,
    pub commits: u64,
    pub kept: bool,
    /// What tells just that from whatever comes there later. A computer with an earlier app tells none, and takes none.
    #[serde(default)]
    pub mark: Option<SharedString>,
}

impl Held {
    /// What goes with it, or none where nothing does (`lostWork`).
    pub fn lost(&self) -> Option<String> {
        let counted = |count: u64, one: &str, end: &str| {
            let plural = if count == 1 { "" } else { "s" };
            (count > 0).then(|| format!("{count} {one}{plural}{end}"))
        };
        let parts = [
            counted(self.files as u64, "uncommitted file", ""),
            counted(self.commits, "commit", " on no branch"),
        ];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        (!parts.is_empty()).then(|| parts.join(" and "))
    }
}

/// Asks the computer that has `environment` about one of its repositories.
pub(super) fn ask<T: DeserializeOwned + Send + 'static>(
    environment: &str,
    request: Value,
    cx: &App,
) -> BoxFuture<'static, Result<T, String>> {
    let model = cx.model();
    let host = model.workspace.read(cx).host_of_environment(environment);
    let asked = json!({ "environmentId": environment, "request": request });
    model.client.at(&host, "manage_repository", asked)
}

/// The branches a new chat in the folder `path` can start from.
pub fn read(
    environment: &str,
    path: &str,
    cx: &App,
) -> BoxFuture<'static, Result<Repository, String>> {
    ask(environment, json!({ "op": "branches", "path": path }), cx)
}

/// Puts a folder on another branch, its uncommitted changes handled as `changes` says.
pub fn switch(
    environment: &str,
    path: &str,
    branch: &str,
    changes: Option<Handling>,
    cx: &App,
) -> BoxFuture<'static, Result<Switched, String>> {
    let mut request = json!({ "op": "switch", "path": path, "branch": branch });
    if let Some(changes) = changes {
        request["changes"] = json!(changes);
    }
    ask(environment, request, cx)
}

/// Makes a branch from where a folder is, and puts the folder on it with whatever is not committed.
pub fn begin(
    environment: &str,
    path: &str,
    name: &str,
    cx: &App,
) -> BoxFuture<'static, Result<(), String>> {
    let begun = ask::<Value>(
        environment,
        json!({ "op": "branch", "path": path, "name": name }),
        cx,
    );
    Box::pin(async move { begun.await.map(|_| ()) })
}

/// Makes the worktree `id` of a folder from a branch or, without one, from the folder's commit, for a
/// chat that goes on there or one whose computer does not say before where that goes.
pub fn create(
    environment: &str,
    path: &str,
    id: &str,
    name: &str,
    branch: Option<&str>,
    cx: &App,
) -> BoxFuture<'static, Result<Made, String>> {
    let mut request = json!({ "op": "create", "id": id, "path": path, "name": name });
    if let Some(branch) = branch {
        request["branch"] = branch.into();
    }
    ask(environment, request, cx)
}

/// What removing a chat's worktree would lose.
pub fn inspect(environment: &str, id: &str, cx: &App) -> BoxFuture<'static, Result<Held, String>> {
    ask(environment, json!({ "op": "inspect", "id": id }), cx)
}

/// Removes a chat's worktree: one with work that is not committed only with `lost`, what its user was told of and agreed
/// to lose, and for good with `forget`. Otherwise the chat's next reply makes it again.
pub fn remove(
    environment: &str,
    id: &str,
    lost: Option<&Held>,
    forget: bool,
    cx: &App,
) -> BoxFuture<'static, Result<(), String>> {
    let discard = lost.is_some();
    let mut request = json!({ "op": "remove", "id": id, "discard": discard, "forget": forget });
    if let Some(mark) = lost.and_then(|held| held.mark.as_ref()) {
        request["told"] = json!(mark);
    }
    ask(environment, request, cx)
}

/// Whether a letter is a mark put on the one before it.
fn is_mark(letter: char) -> bool {
    matches!(letter,
        '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}'
        | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}')
}

/// How long the name of a worktree gets, since its path counts against what Windows allows.
const NAME: usize = 30;

/// What a chat's worktree and branch are called after (`worktreeName`): its message's first words,
/// as plain letters and digits.
pub fn worktree_name(text: &str) -> String {
    let plain = DecomposingNormalizerBorrowed::new_nfkd().normalize(text);
    let plain: String = plain.chars().filter(|letter| !is_mark(*letter)).collect();
    let plain = plain.to_lowercase();
    let words = plain.split(|letter: char| !letter.is_ascii_alphanumeric());
    let mut called = String::new();
    for word in words.filter(|word| !word.is_empty()) {
        if called.is_empty() {
            called = word[..word.len().min(NAME)].to_owned();
        } else if called.len() + 1 + word.len() <= NAME {
            called.push('-');
            called.push_str(word);
        } else {
            break;
        }
    }
    if called.is_empty() {
        called.push_str("chat");
    }
    called
}

/// A message's file mentions as its chat's worktree has them (`movedMentions`). They were chosen in
/// the folder `from`, and name the same files of the worktree's copy of it, `to`.
pub fn moved_mentions(mentions: &[Mention], from: &str, to: &str) -> Vec<Mention> {
    // Windows paths compare without case or separator differences.
    let drive = from.as_bytes().first().is_some_and(u8::is_ascii_alphabetic);
    let windows = from.starts_with(r"\\") || (drive && from[1..].starts_with(':'));
    let plain = |path: &str| match windows {
        true => path.replace('\\', "/").to_lowercase(),
        false => path.to_owned(),
    };
    let ends = ['\\', '/'];
    let (folder, to) = (from.trim_end_matches(ends), to.trim_end_matches(ends));
    let within = format!("{}/", plain(folder));
    let moved = |mention: &Mention| {
        let named = mention.kind == "file" && plain(&mention.path).starts_with(&within);
        let rest = mention.path.get(folder.len()..).filter(|_| named)?;
        Some(Mention {
            path: format!("{to}{rest}").into(),
            ..mention.clone()
        })
    };
    let mentions = mentions.iter();
    mentions
        .map(|mention| moved(mention).unwrap_or_else(|| mention.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_is_named_by_its_message_s_first_words() {
        for (text, name) in [
            (
                "Add support for branches in the toolbar, please",
                "add-support-for-branches-in",
            ),
            ("/review pull request #42", "review-pull-request-42"),
            ("Corrigir a tradução — “Ação”", "corrigir-a-traducao-acao"),
            ("  ", "chat"),
            ("日本語のメッセージ", "chat"),
            ("--- start", "start"),
            ("C:\\path\\to file", "c-path-to-file"),
        ] {
            assert_eq!(worktree_name(text), name, "{text}");
        }
        assert_eq!(worktree_name(&format!("{} then more", "x".repeat(80))), {
            "x".repeat(30)
        });
        assert_eq!(worktree_name(&format!("{} b", "a".repeat(29))), {
            "a".repeat(29)
        });
    }

    fn repository(current: Option<&str>, default: Option<&str>) -> Repository {
        serde_json::from_value(json!({
            "repository": true, "current": current, "default": default,
            "branches": [
                { "name": "newest", "remote": "origin" },
                { "name": "main" },
                { "name": "elsewhere", "worktree": "/home/me/app-2" },
                { "name": "feature" },
            ],
        }))
        .unwrap()
    }

    #[test]
    fn branches_are_the_folder_s_own_the_main_one_then_the_most_recent() {
        let names = |current, default| {
            let repository = repository(current, default);
            let listed = repository.listed().into_iter();
            listed
                .map(|branch| branch.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(Some("feature"), Some("main")),
            ["feature", "main", "newest", "elsewhere"]
        );
        assert_eq!(
            names(Some("main"), Some("main")),
            ["main", "newest", "elsewhere", "feature"]
        );
        assert_eq!(
            names(None, None),
            ["newest", "main", "elsewhere", "feature"]
        );
    }

    #[test]
    fn a_chat_starts_on_the_chosen_branch_while_the_repository_has_it() {
        let known = repository(Some("feature"), Some("main"));
        let start = |chosen| known.starting(chosen).map(|name| name.to_string());
        assert_eq!(start(None).as_deref(), Some("feature"));
        assert_eq!(start(Some("main")).as_deref(), Some("main"));
        assert_eq!(start(Some("deleted-since")).as_deref(), Some("feature"));
        assert_eq!(repository(None, None).starting(None), None);
    }

    /// A folder on the branch `current`, or at its commit.
    fn on(current: Option<&str>) -> Repository {
        let names = ["2.0", "main", "develop"];
        serde_json::from_value(json!({
            "repository": true, "current": current, "default": "main",
            "commit": current.is_none().then_some("a1b2c3d"),
            "branches": names.map(|name| json!({ "name": name })),
        }))
        .unwrap()
    }

    fn last(branch: &str, on: Option<&str>) -> LastBranch {
        LastBranch {
            branch: branch.to_owned().into(),
            on: on.map(|on| on.to_owned().into()),
        }
    }

    #[test]
    fn worktrees_are_made_from_the_branch_last_chosen_wherever_the_folder_is() {
        let kept = on(Some("develop")).as_last("2.0".into());
        assert_eq!(kept, last("2.0", Some("develop")));
        for folder in [Some("develop"), Some("main"), None] {
            let asked = asked(Some(&on(folder)), true, None, Some(&kept));
            assert_eq!(asked.as_deref(), Some("2.0"), "{folder:?}");
        }
        assert_eq!(asked(None, true, None, Some(&kept)).as_deref(), Some("2.0"));
        // One chosen for a chat comes first, and a folder nobody chose one in is taken as it is.
        let folder = on(Some("develop"));
        for apart in [true, false] {
            let own = asked(Some(&folder), apart, Some(&"main".into()), Some(&kept));
            assert_eq!(own.as_deref(), Some("main"));
            assert_eq!(asked(Some(&folder), apart, None, None), None);
        }
        // It stands by its name, the folder's own branch too.
        let own = folder.as_last("develop".into());
        let asked = asked(Some(&on(Some("main"))), true, None, Some(&own));
        assert_eq!(asked.as_deref(), Some("develop"));
    }

    #[test]
    fn a_folder_is_put_on_the_branch_last_chosen_but_not_from_elsewhere() {
        let folder = on(Some("develop"));
        let kept = folder.as_last("2.0".into());
        let of = |folder: Option<&Repository>, kept: &LastBranch| {
            let asked = asked(folder, false, None, Some(kept));
            asked.map(|branch| branch.to_string())
        };
        assert_eq!(of(Some(&folder), &kept).as_deref(), Some("2.0"));
        // Somebody has put the folder where it is since, or it is there already.
        for moved in [Some("main"), Some("2.0"), None] {
            assert_eq!(of(Some(&on(moved)), &kept), None, "{moved:?}");
        }
        // Whoever has read the repository knows where it is.
        assert_eq!(of(None, &kept).as_deref(), Some("2.0"));
        // A chat has put it there, and it goes on from where it is.
        let there = last("2.0", None);
        for now in [Some(folder.clone()), Some(on(Some("main"))), None] {
            assert_eq!(of(now.as_ref(), &there), None);
        }
        // A folder on no branch is at its commit.
        let loose = on(None).as_last("2.0".into());
        assert_eq!(loose, last("2.0", Some("a1b2c3d")));
        assert_eq!(of(Some(&on(None)), &loose).as_deref(), Some("2.0"));
        let later = Repository {
            commit: Some("b2c3d4e".into()),
            ..on(None)
        };
        assert_eq!(of(Some(&later), &loose), None);
        // On the branch already, there is nothing to put it on.
        assert_eq!(folder.as_last("develop".into()), last("develop", None));
    }

    #[test]
    fn a_branch_the_repository_lost_gives_way_to_the_folder_s_own() {
        for apart in [true, false] {
            let folder = on(Some("develop"));
            let kept = folder.as_last("2.0".into());
            let mut without = folder.clone();
            without.branches.retain(|branch| branch.name != "2.0");
            let now = asked(Some(&without), apart, None, Some(&kept));
            assert_eq!(now, None);
            let starts = without.starting(now.as_deref());
            assert_eq!(starts.map(|name| &**name), Some("develop"));
            // It is kept, for the branch may come back.
            let back = asked(Some(&folder), apart, None, Some(&kept));
            assert_eq!(back.as_deref(), Some("2.0"));
        }
    }

    #[test]
    fn a_message_names_the_files_of_the_worktree() {
        let mention = |kind: &str, path: &str| Mention {
            kind: kind.to_owned().into(),
            name: "a".into(),
            path: path.to_owned().into(),
            token: "@a".into(),
        };
        let moved = |paths: &[&str], from: &str, to: &str| {
            let files: Vec<_> = paths.iter().map(|path| mention("file", path)).collect();
            let moved = moved_mentions(&files, from, to).into_iter();
            moved.map(|it| it.path.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(
            moved(
                &[
                    r"C:\code\app\src\a.ts",
                    "c:/code/APP/src/b.ts",
                    r"C:\code\app-2\a.ts",
                    r"D:\a.ts",
                ],
                r"C:\code\app\",
                r"C:\data\fix",
            ),
            [
                r"C:\data\fix\src\a.ts",
                r"C:\data\fix/src/b.ts",
                r"C:\code\app-2\a.ts",
                r"D:\a.ts",
            ]
        );
        // Linux paths differ by their case.
        assert_eq!(
            moved(
                &["/home/me/app/a.ts", "/home/me/App/a.ts"],
                "/home/me/app",
                "/home/me/fix/"
            ),
            ["/home/me/fix/a.ts", "/home/me/App/a.ts"]
        );
        let app = [mention("app", "app://demo")];
        assert_eq!(moved_mentions(&app, r"C:\code", r"C:\fix"), app);
    }

    #[test]
    fn what_goes_with_a_worktree_is_named_when_anything_does() {
        let lost = |files, commits| {
            let held = Held {
                files,
                commits,
                ..Held::default()
            };
            held.lost()
        };
        assert_eq!(lost(0, 0), None);
        assert_eq!(lost(1, 0).as_deref(), Some("1 uncommitted file"));
        assert_eq!(
            lost(3, 1).as_deref(),
            Some("3 uncommitted files and 1 commit on no branch")
        );
        assert_eq!(lost(0, 2).as_deref(), Some("2 commits on no branch"));
    }

    #[test]
    fn a_switch_is_read_as_its_computer_answers() {
        let read = |answer: Value| serde_json::from_value::<Switched>(answer).unwrap();
        assert_eq!(read(json!({ "result": "done" })), Switched::Done);
        let changes = json!({ "result": "changes", "files": 2, "additions": 14, "deletions": 3 });
        assert_eq!(
            read(changes),
            Switched::Changes(Changes {
                files: 2,
                additions: 14,
                deletions: 3,
            })
        );
        assert_eq!(
            read(json!({ "result": "elsewhere", "path": "/home/me/app-2" })),
            Switched::Elsewhere {
                path: "/home/me/app-2".into(),
                id: None,
                base: None,
            }
        );
    }
}
