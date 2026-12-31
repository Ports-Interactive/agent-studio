use super::super::tests::run;
use super::super::{
    chats::{
        tests::{as_it_goes, at_every_moment, id, submodule, Chat, Test},
        Told, Work,
    },
    take_away,
};
use super::*;
use futures_util::FutureExt;

/// Where nobody can tell where chats work.
pub(in crate::worktrees) fn unasked() -> Asks {
    Arc::new(|| std::future::ready(Open::default()).boxed())
}

/// A project whose chats have worktrees by turns.
struct Turns(Test);

impl std::ops::Deref for Turns {
    type Target = Test;
    fn deref(&self) -> &Test {
        &self.0
    }
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// What builds make in the project and what a chat keeps there are both ignored.
pub(in crate::worktrees) fn builds(repo: &Path) {
    std::fs::write(repo.join(".gitignore"), "build/\n.env\n/notes/\n").unwrap();
    std::fs::write(repo.join("CMakeLists.txt"), "project(app)\n").unwrap();
    run(repo, &["add", "CMakeLists.txt"]);
    let files = ["--", ".gitignore", "CMakeLists.txt"];
    run(
        repo,
        &[&["commit", "-q", "-m", "build"][..], &files].concat(),
    );
}

impl Turns {
    async fn new() -> Option<Self> {
        let test = Test::new()?;
        builds(&test.repo);
        let turns = Self(test);
        turns.reuses(true).await;
        Some(turns)
    }

    fn repository(&self) -> String {
        run(
            &self.repo,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
    }

    async fn reuses(&self, on: bool) {
        let project = Project {
            environment_id: "e".into(),
            repository: self.repository(),
        };
        let choice = Choice {
            projects: on.then_some(project).into_iter().collect(),
            ..Choice::default()
        };
        choice.save(&self.data).unwrap();
    }

    /// A chat that sent its first message.
    async fn begins(&self) -> (String, Chat) {
        let id = id();
        let chat = self.begins_as(&id).await;
        (id, chat)
    }

    async fn begins_as(&self, id: &str) -> Chat {
        let chat = self.chat(id, &self.repo, Some("main")).await;
        self.replies(&chat).await.unwrap();
        chat
    }

    /// The one with this number, by the file that records it.
    fn slot(&self, number: u32) -> PathBuf {
        let mut slots = all(&self.data).into_iter();
        let found = slots.find(|(_, own)| own.number() == Some(number));
        found.expect("it is there").0
    }

    fn slot_id(&self, number: u32) -> String {
        let file = self.slot(number);
        file.file_stem().unwrap().to_str().unwrap().to_owned()
    }

    /// Where the one with this number is.
    fn at_of(&self, number: u32) -> PathBuf {
        read_slot(&self.slot(number)).root.into()
    }

    /// Where its CLI works.
    fn at(&self, id: &str) -> PathBuf {
        self.record(id).unwrap().at.expect("it has one").into()
    }

    /// It was moved to History, and its work is safe.
    async fn closes(&self, id: &str) -> Result<(), String> {
        self.remove(id, false, false).await
    }

    fn commits(&self, at: &Path, file: &str) {
        std::fs::write(at.join(file), format!("{file}\n")).unwrap();
        run(at, &["add", "-A"]);
        run(at, &["commit", "-q", "-m", file]);
    }

    fn numbers(&self) -> Vec<Option<u32>> {
        let mut numbers: Vec<_> = all(&self.data)
            .iter()
            .map(|(_, own)| own.number())
            .collect();
        numbers.sort();
        numbers
    }
}

#[tokio::test]
async fn chats_have_one_worktree_after_the_other_and_what_was_built_stays_there() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, chat) = turns.begins().await;
    let at = turns.at(&first);
    let own = PathBuf::from(&chat.at.path);
    assert!(at.ends_with("worktrees/project/1"), "{}", at.display());
    // The chat's own folder leads there, with the files `.worktreeinclude` names.
    assert!(is_link(&Place::Here, &chat.at.path).await);
    assert_eq!(read(own.join("app/main.txt")).unwrap(), "one\n");
    assert_eq!(read(at.join(".env")).unwrap(), "SECRET=kept-local\n");
    assert_eq!(run(&at, &["branch", "--show-current"]), chat.own.branch);

    // It builds, keeps a note of its own, commits its work and has it merged.
    std::fs::create_dir_all(at.join("build")).unwrap();
    std::fs::write(at.join("build/a.bin"), "built").unwrap();
    std::fs::create_dir_all(own.join("notes")).unwrap();
    std::fs::write(own.join("notes/a.md"), "mine").unwrap();
    turns.commits(&at, "first.txt");
    run(&turns.repo, &["branch", "done", &chat.own.branch]);
    turns.closes(&first).await.unwrap();
    let record = turns.record(&first).unwrap();
    assert!(record.removed && record.left && record.at.is_none());
    assert_eq!(record.before, [at.to_string_lossy()]);
    // Its note stayed with it, and only that.
    assert!(!is_link(&Place::Here, &chat.at.path).await);
    assert_eq!(read(own.join("notes/a.md")).unwrap(), "mine");
    assert!(!own.join("app").exists() && !at.join("notes").exists() && !at.join(".env").exists());
    assert_eq!(turns.branches(), "");

    // The next chat finds what was built, and nothing of the first one's.
    let (second, next) = turns.begins().await;
    assert_eq!(turns.at(&second), at);
    assert_eq!(read(at.join("build/a.bin")).unwrap(), "built");
    assert_eq!(read(at.join(".env")).unwrap(), "SECRET=kept-local\n");
    assert!(!at.join("notes").exists() && !at.join("first.txt").exists());
    assert_eq!(run(&at, &["branch", "--show-current"]), next.own.branch);
    assert_eq!(run(&at, &["status", "--porcelain"]), "");
    // One more at the same time gets another, and nobody waits.
    let (third, _) = turns.begins().await;
    assert!(turns.at(&third).ends_with("project/2"));
    assert_eq!(turns.numbers(), [Some(1), Some(2)]);

    // The first comes back while others have both: with a new one, on its branch, at its commit, with its note.
    turns.replies(&chat).await.unwrap();
    let again = turns.at(&first);
    assert!(again.ends_with("project/3"));
    assert_eq!(run(&again, &["branch", "--show-current"]), chat.own.branch);
    assert_eq!(read(again.join("first.txt")).unwrap(), "first.txt\n");
    assert_eq!(read(own.join("notes/a.md")).unwrap(), "mine");
    let names = turns.names(&chat).unwrap();
    assert_eq!(names.before, [at.to_string_lossy()]);
    assert!(is_link(&Place::Here, &chat.at.path).await);
}

impl Turns {
    fn names(&self, chat: &Chat) -> Option<Names> {
        chats::names(&self.data, &chat.at)
    }

    /// What is recorded of a chat's worktree, but for what is changed.
    fn but(&self, id: &str, change: impl FnOnce(&mut Record)) -> Record {
        let mut record = self.record(id).unwrap();
        change(&mut record);
        record
    }
}

#[tokio::test]
async fn a_chat_that_comes_back_takes_its_own_while_that_is_free() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, chat) = turns.begins().await;
    let (second, _) = turns.begins().await;
    let (at, other) = (turns.at(&first), turns.at(&second));
    turns.closes(&second).await.unwrap();
    turns.closes(&first).await.unwrap();
    // The other one is free for longer, and is a new chat's.
    turns.replies(&chat).await.unwrap();
    assert_eq!(turns.at(&first), at);
    // There is nothing to tell its agent of.
    assert_eq!(turns.names(&chat).unwrap().before, Vec::<String>::new());
    let (third, _) = turns.begins().await;
    assert_eq!(turns.at(&third), other);
}

#[tokio::test]
async fn the_one_unused_longest_goes_first_and_the_one_its_user_chose_before_it() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let mut chats = Vec::new();
    for _ in 0..3 {
        chats.push(turns.begins().await.0);
    }
    for (n, id) in [(1, &chats[1]), (2, &chats[2]), (3, &chats[0])] {
        turns.closes(id).await.unwrap();
        let of = turns.record(id).unwrap().before.pop().unwrap();
        let (file, slot) = all(&turns.data)
            .into_iter()
            .find(|(_, own)| own.root == of)
            .unwrap();
        write(&file, &Slot { since: n, ..slot }).unwrap();
    }
    let (fourth, _) = turns.begins().await;
    assert!(turns.at(&fourth).ends_with("project/2"));
    // Its user begins a chat in the other one, which is that chat's though another is sent first.
    let (meant, other) = (id(), id());
    let tries_in = |number: u32, chat: &str| {
        let slot = turns.slot_id(number);
        begins_in(&turns.makings, &turns.data, &slot, chat.into())
    };
    let begins_in = |number: u32, chat: &str| tries_in(number, chat).unwrap();
    // One waits for one chat, and a chat has one that waits for it.
    begins_in(1, &meant);
    begins_in(3, &meant);
    assert_eq!(tries_in(3, &other), Err(MEANT.into()));
    begins_in(1, &meant);
    begins_in(3, &other);
    let (fifth, _) = turns.begins().await;
    assert!(turns.at(&fifth).ends_with("project/4"), "both are others'");
    turns.begins_as(&meant).await;
    assert!(turns.at(&meant).ends_with("project/1"));
    turns.begins_as(&other).await;
    assert!(turns.at(&other).ends_with("project/3"));
    assert!(all(&turns.data).iter().all(|(_, own)| own.next.is_none()));
    // Also in a project whose chats have them by turns no longer.
    turns.closes(&other).await.unwrap();
    turns.reuses(false).await;
    let last = id();
    begins_in(3, &last);
    turns.begins_as(&last).await;
    assert!(turns.at(&last).ends_with("project/3"));
}

/// A free one its user keeps is nobody's until they begin a chat in it, for which it is kept then.
#[tokio::test]
async fn one_its_user_keeps_is_not_taken() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let keeps = |own: &mut Slot| own.kept = true;
    change(&turns.makings, &turns.data, &turns.slot_id(1), keeps).unwrap();
    let (second, _) = turns.begins().await;
    assert_ne!(turns.at(&second), at);
    let removed = turns.pool().removes(&turns.slot(1), Asked::No).await;
    assert_eq!(removed, Ok(Went::Used));
    let meant = id();
    let slot = turns.slot_id(1);
    begins_in(&turns.makings, &turns.data, &slot, meant.clone()).unwrap();
    // Whatever ends the app from the moment git touches it, one of the two says so.
    let file = turns.records().join(format!("{meant}.json"));
    let seen = turns.data.join("seen.json");
    let path = |path: &Path| path.to_string_lossy().replace('\\', "/");
    let copies = format!("cp '{}' '{}'", path(&file), path(&seen));
    super::super::tests::hook(&turns.repo, "post-checkout", &copies);
    let chat = turns.begins_as(&meant).await;
    assert_eq!(turns.at(&meant), at);
    let kept = || (turns.record(&meant).unwrap().kept, turns.slot(1));
    let is_the_chat_s = || {
        let (record, slot) = kept();
        let slot = read_slot(&slot);
        record && !slot.kept && slot.next.is_none()
    };
    assert!(is_the_chat_s());
    let seen: Record = serde_json::from_slice(&std::fs::read(&seen).unwrap()).unwrap();
    assert!(seen.kept && seen.making);
    // It ended there, and the chat's next reply goes on.
    chats::save(&file, &seen).unwrap();
    let as_it_was = Slot {
        kept: true,
        next: Some(meant.clone()),
        ..read_slot(&turns.slot(1))
    };
    write(&turns.slot(1), &as_it_was).unwrap();
    turns.replies(&chat).await.unwrap();
    assert!(is_the_chat_s());
}

/// Its user keeps it while git is at it for the chat that takes it, which has it kept then.
#[tokio::test]
async fn one_that_is_kept_as_a_chat_takes_it_is_kept_for_that_chat() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    turns.closes(&first).await.unwrap();
    let id = id();
    let chat = turns.chat(&id, &turns.repo, Some("main")).await;
    let [begun, goes_on] = ["begun", "goes-on"].map(|name| turns.data.join(name));
    let path = |path: &Path| path.to_string_lossy().replace('\\', "/");
    // For a minute at most, so that a test that fails before that leaves nothing running.
    let waits = format!(
        "touch '{}'; n=0; while [ ! -e '{}' ] && [ $n -lt 1200 ]; do sleep 0.05; n=$((n+1)); done",
        path(&begun),
        path(&goes_on)
    );
    super::super::tests::hook(&turns.repo, "post-checkout", &waits);
    let keeps = async {
        turns.comes(|_| begun.exists()).await;
        let slot = turns.slot_id(1);
        change(&turns.makings, &turns.data, &slot, |own| own.kept = true).unwrap();
        std::fs::write(&goes_on, "").unwrap();
    };
    let (taken, ()) = tokio::join!(turns.replies(&chat), keeps);
    taken.unwrap();
    assert!(turns.record(&id).unwrap().kept && !read_slot(&turns.slot(1)).kept);
}

/// As a finished chat gives its worktree back.
const FINISHED: Removal = Removal {
    discard: false,
    told: None,
    forget: false,
    is_patient: false,
    by_itself: true,
};

fn read_slot(file: &Path) -> Slot {
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

#[tokio::test]
async fn one_that_holds_work_stays_its_chat_s() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    std::fs::write(at.join("more.txt"), "more\n").unwrap();
    let why = turns.closes(&id).await.unwrap_err();
    assert!(why.contains("not committed"), "{why}");
    assert_eq!(turns.at(&id), at);
    assert!(is_link(&Place::Here, &chat.at.path).await);
    assert_eq!(read(at.join("more.txt")).unwrap(), "more\n");
    // Its user gives that up: what was built stays for the next chat, and its notes with the chat.
    for folder in ["build", "notes"] {
        std::fs::create_dir_all(at.join(folder)).unwrap();
        std::fs::write(at.join(folder).join("a"), folder).unwrap();
    }
    // Also what git was told to pass over, what it says nothing of, as a repository in a folder of the project's, and what
    // it ignores again once its rules are as they were.
    for (file, marks) in [
        ("app/main.txt", "--assume-unchanged"),
        ("CMakeLists.txt", "--skip-worktree"),
    ] {
        std::fs::write(at.join(file), "changed\n").unwrap();
        run(&at, &["update-index", marks, file]);
    }
    run(&at.join("app"), &["init", "-q"]);
    std::fs::write(at.join(".gitignore"), "build/\n/notes/\n").unwrap();
    std::fs::write(at.join(".env"), "mine").unwrap();
    turns.remove(&id, true, false).await.unwrap();
    assert!(!at.join("more.txt").exists() && at.join("build/a").exists());
    assert_eq!(read(at.join("app/main.txt")).unwrap(), "one\n");
    assert_eq!(read(at.join("CMakeLists.txt")).unwrap(), "project(app)\n");
    assert!(!at.join("app/.git").exists() && !at.join(".env").exists());
    // Another chat can have it.
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    turns.remove(&next, false, true).await.unwrap();
    assert_eq!(
        read(Path::new(&chat.at.path).join("notes/a")).unwrap(),
        "notes"
    );
    // Its chat is deleted: nothing of it is left anywhere.
    turns.remove(&id, true, true).await.unwrap();
    assert!(turns.record(&id).is_none() && !Path::new(&chat.at.path).exists());
    assert_eq!(turns.branches(), "");
}

#[tokio::test]
async fn a_deleted_chat_leaves_what_was_built_and_nothing_else() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    // It has git ignore more than its project did as it began, which counts for its own files, and still more that is not
    // committed. One of what git ignores is committed, and to go with the next commit.
    let rules = read(at.join(".gitignore")).unwrap();
    std::fs::write(at.join(".gitignore"), format!("{rules}reports/\n")).unwrap();
    std::fs::create_dir(at.join("reports")).unwrap();
    std::fs::write(at.join("reports/b"), "committed").unwrap();
    run(&at, &["add", "-f", ".gitignore", "reports/b"]);
    run(&at, &["commit", "-q", "-m", "reports"]);
    run(&at, &["rm", "-q", "--cached", "reports/b"]);
    std::fs::write(
        at.join(".gitignore"),
        format!("{rules}reports/\nscratch/\n"),
    )
    .unwrap();
    for file in ["build/a", "notes/a", "reports/a", "scratch/a", "loose.txt"] {
        std::fs::create_dir_all(at.join(file).parent().unwrap()).unwrap();
        std::fs::write(at.join(file), file).unwrap();
    }
    turns.remove(&id, true, true).await.unwrap();
    assert!(turns.record(&id).is_none());
    assert!(std::fs::symlink_metadata(&chat.at.path).is_err());
    assert!(at.join("build/a").exists());
    for gone in ["notes", "reports/a", "scratch", "loose.txt"] {
        assert!(!at.join(gone).exists(), "{gone}");
    }
    assert_eq!(read(at.join("reports/b")).as_deref(), Some("committed"));
    assert_eq!(run(&at, &["status", "--porcelain"]), "");
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    // The app ended as another could have the worktree: nothing of the chat is left to go.
    std::fs::create_dir_all(at.join("notes")).unwrap();
    std::fs::write(at.join("notes/a"), "mine").unwrap();
    let file = turns.records().join(format!("{next}.json"));
    let gone = Removal {
        forget: true,
        ..FINISHED
    };
    let mut record = turns.record(&next).unwrap();
    let pool = turns.pool();
    pool.takes_back(&file, &mut record, gone).await.unwrap();
    assert!(!at.join("notes").exists() && !Path::new(&record.root).exists());
    let record = turns.record(&next).unwrap();
    chats::removed(&pool, &file, record, gone).await.unwrap();
    assert!(turns.record(&next).is_none());
}

/// Every step of being given back and of being taken, ended there and gone on with from what is on the disk.
#[tokio::test]
async fn whatever_ends_the_app_the_next_reply_goes_on() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    let own = PathBuf::from(&chat.at.path);
    turns.commits(&at, "kept.txt");
    std::fs::create_dir_all(at.join("notes")).unwrap();
    std::fs::write(at.join("notes/a.md"), "mine").unwrap();
    std::fs::write(at.join("notes/b.md"), "too").unwrap();
    let file = turns.records().join(format!("{id}.json"));
    let is_whole = |when: &str| {
        assert_eq!(turns.at(&id), at, "{when}");
        assert!(!turns.record(&id).unwrap().leaving, "{when}");
        for (name, says) in [
            ("notes/a.md", "mine"),
            ("notes/b.md", "too"),
            ("kept.txt", "kept.txt\n"),
        ] {
            assert_eq!(
                read(own.join(name)).as_deref(),
                Some(says),
                "{when}: {name}"
            );
        }
        assert_eq!(
            run(&at, &["branch", "--show-current"]),
            chat.own.branch,
            "{when}"
        );
        assert_eq!(run(&at, &["status", "--porcelain"]), "", "{when}");
    };
    let leaving = turns.but(&id, |own| own.leaving = true);

    // Nothing was going on, and somebody took away the folder by which all else knows it.
    assert!(unlink(&Place::Here, &chat.at.path).await);
    turns.replies(&chat).await.unwrap();
    is_whole("without its own folder");

    // It was only said to be given back.
    chats::save(&file, &leaving).unwrap();
    turns.replies(&chat).await.unwrap();
    is_whole("said");

    // It was being looked whether anything works in it.
    chats::save(&file, &leaving).unwrap();
    std::fs::rename(&at, super::super::looking(&at.to_string_lossy())).unwrap();
    turns.replies(&chat).await.unwrap();
    is_whole("looked at");

    // Its folder led there no more, and half of the chat's files had come to it.
    chats::save(&file, &leaving).unwrap();
    assert!(unlink(&Place::Here, &chat.at.path).await);
    std::fs::create_dir_all(own.join("notes")).unwrap();
    std::fs::rename(at.join("notes/a.md"), own.join("notes/a.md")).unwrap();
    turns.replies(&chat).await.unwrap();
    is_whole("half out");

    // It had left its branch, which others had all of and so went, and nobody wrote down that it is free.
    run(&turns.repo, &["branch", "done", &chat.own.branch]);
    let mut left = leaving.clone();
    chats::remember(&Place::Here, &mut left, &at.to_string_lossy()).await;
    chats::save(&file, &left).unwrap();
    run(&at, &["switch", "-q", "--detach"]);
    run(&at, &["branch", "-q", "-D", &chat.own.branch]);
    turns.replies(&chat).await.unwrap();
    is_whole("off its branch");
}

/// Git was ended as it brought a chat's files into a free one, and somebody may have come to that before the app began
/// again. Nobody can tell their files from git's then, so nothing goes.
#[tokio::test]
async fn nothing_goes_from_one_a_chat_was_getting_as_the_app_ended() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    let was = run(&at, &["rev-parse", "HEAD"]);
    turns.closes(&first).await.unwrap();
    // The next chat begins where a file changed since.
    let changes = || {
        std::fs::write(turns.repo.join("CMakeLists.txt"), "project(more)\n").unwrap();
        let commits = ["commit", "-q", "-m", "more", "--", "CMakeLists.txt"];
        run(&turns.repo, &commits);
    };
    changes();
    let (id, chat) = turns.begins().await;
    assert_eq!(turns.at(&id), at);
    let file = turns.records().join(format!("{id}.json"));
    let ends = async || {
        let making = turns.but(&id, |own| (own.removed, own.making) = (true, true));
        chats::save(&file, &making).unwrap();
        assert!(unlink(&Place::Here, &chat.at.path).await);
    };
    // Git leaves its lock, and goes to a branch last of all.
    let stops = || {
        run(&at, &["switch", "-q", "--detach", &was]);
        run(&at, &["branch", "-q", "-D", &chat.own.branch]);
        let lock = ["rev-parse", "--path-format=absolute", "--git-path"];
        let lock = run(&at, &[&lock[..], &["index.lock"]].concat());
        std::fs::write(lock, "").unwrap();
        // Which its chat gets last.
        std::fs::remove_file(at.join(".env")).unwrap();
    };
    let is_on = |at: &Path| {
        assert_eq!(turns.at(&id), at);
        assert_eq!(run(at, &["branch", "--show-current"]), chat.own.branch);
        assert!(!turns.record(&id).unwrap().making);
    };
    // It had written nothing yet.
    ends().await;
    stops();
    turns.replies(&chat).await.unwrap();
    is_on(&at);
    assert_eq!(run(&at, &["status", "--porcelain"]), "");
    // It was through with it, and somebody wrote something since.
    ends().await;
    std::fs::write(at.join("app/main.txt"), "theirs\n").unwrap();
    turns.replies(&chat).await.unwrap();
    is_on(&at);
    assert_eq!(read(at.join("app/main.txt")).as_deref(), Some("theirs\n"));
    std::fs::write(at.join("app/main.txt"), "one\n").unwrap();
    // It had written one file, or somebody did.
    ends().await;
    stops();
    std::fs::write(at.join("CMakeLists.txt"), "project(more)\n").unwrap();
    turns.replies(&chat).await.unwrap();
    let now = turns.at(&id);
    assert!(now.ends_with("project/2"));
    is_on(&now);
    let says = read(at.join("CMakeLists.txt"));
    assert_eq!(says.as_deref(), Some("project(more)\n"));
    let told = held(&Place::Here, &read_slot(&turns.slot(1))).await;
    assert_eq!(told.map(|held| held.files), Some(1));
    // A call of its agent that names it is told so.
    let had = turns.record(&id).unwrap().before;
    assert_eq!(had, [at.to_string_lossy()]);
    // One git ignores goes for none of the branch either.
    turns.closes(&id).await.unwrap();
    std::fs::create_dir_all(turns.repo.join("notes")).unwrap();
    std::fs::write(turns.repo.join("notes/a.md"), "published").unwrap();
    run(&turns.repo, &["add", "-f", "notes/a.md"]);
    let commits = ["commit", "-q", "-m", "a note", "--", "notes/a.md"];
    run(&turns.repo, &commits);
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    assert_eq!(at, now);
    let file = turns.records().join(format!("{id}.json"));
    let making = turns.but(&id, |own| (own.removed, own.making) = (true, true));
    chats::save(&file, &making).unwrap();
    assert!(unlink(&Place::Here, &chat.at.path).await);
    run(&at, &["switch", "-q", "--detach", "HEAD~1"]);
    std::fs::create_dir_all(at.join("notes")).unwrap();
    std::fs::write(at.join("notes/a.md"), "mine").unwrap();
    turns.replies(&chat).await.unwrap();
    assert_ne!(turns.at(&id), at);
    assert_eq!(read(at.join("notes/a.md")).as_deref(), Some("mine"));
    let there = turns.at(&id).join("notes/a.md");
    assert_eq!(read(there).as_deref(), Some("published"));
}

/// Git was ended as it made one, and somebody put a file there before the app began again.
#[tokio::test]
async fn half_of_one_in_which_somebody_put_something_is_theirs() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let writes = |file: PathBuf| std::fs::write(file, "theirs").unwrap();
    for reuses in [true, false] {
        turns.reuses(reuses).await;
        // A new one, one in place of what it has there, one git ignores, and one it says nothing of.
        for theirs in ["theirs.txt", "app/main.txt", ".env", "app/.git"] {
            let (id, chat) = turns.begins().await;
            let at = PathBuf::from(turns.record(&id).unwrap().at());
            let half = turns.but(&id, |own| {
                (own.removed, own.making, own.mark) = (true, true, None)
            });
            let file = turns.records().join(format!("{id}.json"));
            chats::save(&file, &half).unwrap();
            let slots = all(&turns.data).into_iter();
            let mut slots = slots.filter(|(_, own)| Path::new(&own.root) == at);
            let unfinished = slots.next().map(|(file, slot)| {
                let unfinished = Slot {
                    unfinished: true,
                    mark: None,
                    ..slot
                };
                write(&file, &unfinished).unwrap();
                (file, unfinished)
            });
            assert_eq!(unfinished.is_some(), reuses);
            if reuses {
                assert!(unlink(&Place::Here, &chat.at.path).await);
            }
            // Git had yet to come to one file and to write down what it did, and had only begun with another.
            let kept = marks::kept(&at).unwrap();
            std::fs::write(kept.join("locked"), "initializing").unwrap();
            for file in [
                kept.join("index"),
                at.join("CMakeLists.txt"),
                at.join(".env"),
            ] {
                std::fs::remove_file(file).unwrap();
            }
            std::fs::write(at.join("app/staged.txt"), "").unwrap();
            writes(at.join(theirs));
            let is_theirs = || {
                assert_eq!(read(at.join(theirs)).as_deref(), Some("theirs"));
                assert!(!at.join("CMakeLists.txt").exists());
            };
            let why = turns.replies(&chat).await.unwrap_err();
            assert!(why.ends_with("holds something else now."), "{why}");
            is_theirs();
            match unfinished {
                // Nor does it go as one nobody took up again.
                Some((slot_file, unfinished)) => {
                    std::fs::remove_file(&file).unwrap();
                    let removed = turns.pool().removes(&slot_file, Asked::No).await;
                    assert!(removed == Ok(Went::Yes) && !slot_file.exists());
                    write(&slot_file, &unfinished).unwrap();
                    chats::save(&file, &half).unwrap();
                }
                // Nor with its chat.
                None => {
                    turns.remove(&id, true, true).await.unwrap();
                    assert!(turns.record(&id).is_none());
                    chats::save(&file, &half).unwrap();
                }
            }
            is_theirs();
            // Without that all of it is git's.
            std::fs::remove_file(at.join(theirs)).unwrap();
            turns.replies(&chat).await.unwrap();
            assert_eq!(turns.record(&id).unwrap().at(), at.to_string_lossy());
            assert_eq!(run(&at, &["status", "--porcelain"]), "");
            turns.remove(&id, true, true).await.unwrap();
        }
    }
}

#[tokio::test]
async fn a_new_one_that_was_being_made_as_the_app_ended_is_made_anew() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let id = id();
    let chat = turns.chat(&id, &turns.repo, Some("main")).await;
    turns.replies(&chat).await.unwrap();
    let at = turns.at(&id);
    let (slot_file, slot) = all(&turns.data).pop().unwrap();
    let unfinished = Slot {
        unfinished: true,
        mark: None,
        ..slot
    };
    write(&slot_file, &unfinished).unwrap();
    let file = turns.records().join(format!("{id}.json"));
    let half = turns.but(&id, |own| {
        (own.removed, own.making, own.mark) = (true, true, None)
    });
    chats::save(&file, &half).unwrap();
    assert!(unlink(&Place::Here, &chat.at.path).await);
    // Git was through with it, and somebody wrote something before the app wrote that down.
    std::fs::write(at.join("theirs.txt"), "theirs").unwrap();
    turns.replies(&chat).await.unwrap();
    assert_eq!(turns.at(&id), at);
    assert_eq!(read(at.join("theirs.txt")).as_deref(), Some("theirs"));
    let now = read_slot(&slot_file);
    assert!(!now.unfinished && now.mark.is_some());
    assert_eq!(turns.record(&id).unwrap().mark, now.mark);
    std::fs::remove_file(at.join("theirs.txt")).unwrap();
    // That was written down of the worktree, and not yet of the chat.
    chats::save(&file, &half).unwrap();
    turns.replies(&chat).await.unwrap();
    assert_eq!(turns.record(&id).unwrap().mark, now.mark);
    // Git locks one until it is whole, and nothing else came to it before.
    std::fs::remove_file(at.join(".env")).unwrap();
    write(&slot_file, &unfinished).unwrap();
    chats::save(&file, &half).unwrap();
    assert!(unlink(&Place::Here, &chat.at.path).await);
    let locked = [
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "locked",
    ];
    std::fs::write(run(&at, &locked), "initializing").unwrap();
    std::fs::remove_file(at.join("app/main.txt")).unwrap();
    turns.replies(&chat).await.unwrap();
    assert_eq!(run(&turns.at(&id), &["status", "--porcelain"]), "");
    assert_eq!(turns.numbers(), [Some(1)]);
    // The same where the app ended before anything of it was there.
    chats::save(&file, &half).unwrap();
    assert!(unlink(&Place::Here, &chat.at.path).await);
    std::fs::remove_dir_all(turns.at(&id)).unwrap();
    turns.replies(&chat).await.unwrap();
    assert_eq!(run(&turns.at(&id), &["status", "--porcelain"]), "");
    assert_eq!(turns.numbers(), [Some(1)]);
    // Somebody put a folder of theirs there first: it is theirs, and the chat gets another.
    let (slot_file, _) = all(&turns.data).pop().unwrap();
    write(&slot_file, &unfinished).unwrap();
    chats::save(&file, &half).unwrap();
    assert!(unlink(&Place::Here, &chat.at.path).await);
    std::fs::remove_dir_all(&at).unwrap();
    std::fs::create_dir_all(&at).unwrap();
    std::fs::write(at.join("theirs.txt"), "theirs").unwrap();
    turns.replies(&chat).await.unwrap();
    assert!(turns.at(&id).ends_with("project/2"));
    assert_eq!(read(at.join("theirs.txt")).unwrap(), "theirs");
    assert_eq!(turns.numbers(), [Some(2)]);
    // The same of one that nobody took up again.
    write(&slot_file, &unfinished).unwrap();
    assert_eq!(
        turns.pool().removes(&slot_file, Asked::No).await,
        Ok(Went::Yes)
    );
    assert!(at.join("theirs.txt").exists() && !slot_file.exists());
}

#[tokio::test]
async fn one_that_holds_anything_is_passed_by_and_never_removed_by_itself() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let (slot_file, _) = all(&turns.data).pop().unwrap();
    // Somebody opened it by hand and wrote a file, also one git ignores, or told git to pass over what they changed.
    for (holds, clears) in [
        ("more.txt", ""),
        ("notes/mine.md", ""),
        (".env", ""),
        ("app/main.txt", "one\n"),
    ] {
        std::fs::create_dir_all(at.join(holds).parent().unwrap()).unwrap();
        std::fs::write(at.join(holds), "theirs").unwrap();
        if holds.starts_with("app") {
            run(&at, &["update-index", "--skip-worktree", holds]);
        }
        let (next, _) = turns.begins().await;
        assert_ne!(turns.at(&next), at, "{holds}");
        let holding = turns.pool().removes(&slot_file, Asked::No).await;
        assert!(matches!(holding, Ok(Went::Holds(_))), "{holding:?}");
        assert_eq!(read(at.join(holds)).unwrap(), "theirs");
        turns.remove(&next, true, true).await.unwrap();
        for (file, slot) in all(&turns.data) {
            if slot.root != at.to_string_lossy() {
                assert_eq!(turns.pool().removes(&file, Asked::No).await, Ok(Went::Yes));
            }
        }
        match clears {
            "" => std::fs::remove_file(at.join(holds)).unwrap(),
            clears => {
                run(&at, &["update-index", "--no-skip-worktree", holds]);
                std::fs::write(at.join(holds), clears).unwrap();
            }
        }
    }
    // A commit made there by hand is nowhere else, but the one it was left at may lose its branch.
    turns.commits(&at, "loose.txt");
    let removes = async |told: Option<&str>| {
        let asked = Asked::This(told);
        match turns.pool().removes(&slot_file, asked).await.unwrap() {
            Went::Holds(held) => Some(held),
            went => {
                assert_eq!(went, Went::Yes);
                None
            }
        }
    };
    // Its user hears of it, and of what came to it since, before it goes.
    let told = removes(None).await.unwrap();
    assert_eq!((told.files, told.commits), (0, 1));
    std::fs::write(at.join("sketch.txt"), "last").unwrap();
    let now = removes(Some(&told.mark)).await.unwrap();
    assert_eq!((now.files, now.commits), (1, 1));
    assert!(removes(Some(&now.mark)).await.is_none());
    assert!(!at.exists() && all(&turns.data).is_empty());
    assert!(!run(&turns.repo, &["worktree", "list"]).contains("worktrees/project/1"));
}

/// As a virus scanner does with what was just written: the chat takes it all the same, rather than have a new one made.
#[cfg(windows)]
#[tokio::test]
async fn one_that_something_looks_at_for_a_moment_is_taken() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let id = id();
    let chat = turns.chat(&id, &turns.repo, Some("main")).await;
    let looks = std::fs::File::open(at.join("app/main.txt")).unwrap();
    let pool = turns.pool();
    let slot = read_slot(&turns.slot(1));
    assert_eq!(pool.finds(&slot).await, Found::Busy);
    // It is let go of as the first look at it has ended, however long the computer takes for that.
    let is_looked_at = || {
        let mut is_claimed = false;
        let _none = turns.makings.claims::<()>(|claimed| {
            is_claimed = claimed("e", &slot.root);
            None
        });
        is_claimed
    };
    let lets_go = async {
        for looked_at in [true, false] {
            while is_looked_at() != looked_at {
                tokio::task::yield_now().await;
            }
        }
        drop(looks);
    };
    let (taken, ()) = tokio::join!(turns.replies(&chat), lets_go);
    taken.unwrap();
    assert_eq!(turns.at(&id), at);
}

/// One that is looked at again may be taken or removed by somebody else by then, and is to lie where it does.
#[tokio::test]
async fn one_somebody_has_a_claim_to_is_not_looked_at_again() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    turns.closes(&first).await.unwrap();
    let whose = (
        "e".to_owned(),
        turns.at_of(1).to_string_lossy().into_owned(),
    );
    let (first, second) = (PathBuf::from("first"), PathBuf::from("second"));
    let looks = async || {
        let mut busy = vec![
            (first.clone(), whose.clone()),
            (second.clone(), whose.clone()),
        ];
        let has_come = turns.pool().lets_go(&mut busy, None).await;
        (
            has_come,
            busy.into_iter().map(|(own, _)| own).collect::<Vec<_>>(),
        )
    };
    let claim = turns.makings.claims(|_| Some((whose.clone(), ())));
    let begun = Instant::now();
    assert!(claim.is_some());
    assert_eq!(looks().await, (false, vec![first.clone(), second.clone()]));
    assert!(begun.elapsed() >= MOMENT);
    drop(claim);
    // The one unused longest comes first.
    assert_eq!(looks().await, (true, vec![second.clone()]));
}

/// Its user chose that folder for a chat by hand, which rests: no program of it runs, and git knows nothing of it.
#[tokio::test]
async fn one_an_open_chat_works_in_by_its_own_name_is_that_chat_s() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let (file, app) = (turns.slot(1), at.join("app"));
    // By its name, or by links from anywhere, as from another worktree.
    let elsewhere = turns.data.join("elsewhere");
    for (folder, lies) in [(&app, &[][..]), (&elsewhere, &[&*elsewhere, &*app])] {
        turns.is_open_in(Some(folder), lies);
        let (second, _) = turns.begins().await;
        assert_ne!(turns.at(&second), at);
        for asked in [Asked::No, Asked::This(None)] {
            assert_eq!(turns.pool().removes(&file, asked).await, Ok(Went::Used));
        }
    }
    // Where not all chats can be read, each may be somebody's.
    let nobody_knows = Pool {
        open: &unasked(),
        ..turns.pool()
    };
    assert_eq!(nobody_knows.removes(&file, Asked::No).await, Ok(Went::Used));
    turns.is_open_in(Some(&elsewhere), &[]);
    let (third, _) = turns.begins().await;
    assert_eq!(turns.at(&third), at);
}

/// Windows moves no folder a program works in, and Linux tells of one.
/// A program that works until it is dropped, however long a test takes.
struct Program(std::process::Child);

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill().and_then(|()| self.0.wait());
    }
}

#[tokio::test]
async fn one_a_program_works_in_is_neither_given_back_nor_taken() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, chat) = turns.begins().await;
    let at = turns.at(&first);
    let program = |at: &Path| {
        let mut command = match cfg!(windows) {
            true => std::process::Command::new("ping"),
            false => std::process::Command::new("sleep"),
        };
        match cfg!(windows) {
            true => command.args(["-t", "127.0.0.1"]),
            false => command.arg("86400"),
        };
        let command = command.stdout(std::process::Stdio::piped());
        let mut works = Program(command.current_dir(at.join("app")).spawn().unwrap());
        // It has its folder open once it says something.
        if cfg!(windows) {
            let mut says = std::io::BufReader::new(works.0.stdout.as_mut().unwrap());
            for _ in 0..2 {
                std::io::BufRead::read_line(&mut says, &mut String::new()).unwrap();
            }
        }
        works
    };
    let works = program(&at);
    let mut record = turns.record(&first).unwrap();
    let file = turns.records().join(format!("{first}.json"));
    let pool = turns.pool();
    let back = pool.takes_back(&file, &mut record, FINISHED);
    assert_eq!(back.await, Err(chats::still_used(&at.to_string_lossy())));
    assert_eq!(turns.at(&first), at);
    assert!(is_link(&Place::Here, &chat.at.path).await && !turns.record(&first).unwrap().leaving);
    // Whoever waits for it has it go once that is over.
    let ends = async {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        drop(works);
    };
    let (went, ()) = tokio::join!(turns.closes(&first), ends);
    went.unwrap();

    let works = program(&at);
    let (second, _) = turns.begins().await;
    assert_ne!(turns.at(&second), at);
    let slot_file = turns.slot(1);
    let used = Err(chats::still_used(&at.to_string_lossy()));
    assert_eq!(turns.pool().removes(&slot_file, Asked::No).await, used);
    assert!(at.join("app/main.txt").exists());
    drop(works);
    let removed = turns.pool().removes(&slot_file, Asked::No).await;
    assert_eq!(removed, Ok(Went::Yes));
    assert!(!at.exists());
}

/// Git refuses to leave the branch, and nothing of the worktree is given up before that.
#[tokio::test]
async fn one_git_cannot_let_go_of_stays_whole() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let brings = submodule(&turns);
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    run(&at, &brings);
    std::fs::create_dir_all(at.join("notes")).unwrap();
    std::fs::write(at.join("notes/a.md"), "mine").unwrap();
    let kept = marks::kept(&at).unwrap();
    std::fs::write(kept.join("HEAD.lock"), "").unwrap();
    let is_whole = || {
        for file in ["small/draft", "small/.git", "notes/a.md"] {
            assert!(at.join(file).exists(), "{file}");
        }
        assert_eq!(run(&at, &["branch", "--show-current"]), chat.own.branch);
        assert!(turns.at(&id) == at && !turns.record(&id).unwrap().leaving);
    };
    let why = turns.closes(&id).await.unwrap_err();
    assert_eq!(why, "Git could not leave its branch.");
    is_whole();
    assert!(is_link(&Place::Here, &chat.at.path).await);
    std::fs::remove_file(kept.join("HEAD.lock")).unwrap();
    // Whatever it refuses, nothing of what its user agreed to lose goes either.
    for file in ["app/main.txt", "small/pending.md"] {
        std::fs::write(at.join(file), "agreed").unwrap();
    }
    for lock in ["HEAD.lock", "index.lock"] {
        std::fs::write(kept.join(lock), "").unwrap();
        assert!(turns.remove(&id, true, false).await.is_err(), "{lock}");
        is_whole();
        for file in ["app/main.txt", "small/pending.md"] {
            assert_eq!(read(at.join(file)).as_deref(), Some("agreed"), "{lock}");
        }
        std::fs::remove_file(kept.join(lock)).unwrap();
    }
    std::fs::remove_file(at.join("small/pending.md")).unwrap();
    run(&at, &["checkout", "-q", "app/main.txt"]);
    // The app ended once it had left it, in the middle of a merge whose user was yet to settle it.
    let says = |says: &str| {
        std::fs::write(at.join("app/main.txt"), says).unwrap();
        run(&at, &["commit", "-qam", says]);
    };
    says("ours");
    run(&at, &["switch", "-q", "-c", "topic", "HEAD~1"]);
    says("theirs");
    run(&at, &["switch", "-q", &chat.own.branch]);
    let merges = std::process::Command::new("git")
        .current_dir(&at)
        .args(["-c", "user.name=Test", "-c", "user.email=test@localhost"])
        .args(["merge", "-q", "topic"])
        .output();
    assert!(!merges.unwrap().status.success());
    run(&at, &["update-ref", "--no-deref", "HEAD", "HEAD"]);
    let branch = chat.own.branch.clone();
    let left = turns.but(&id, |own| (own.leaving, own.on) = (true, Some(branch)));
    let file = turns.records().join(format!("{id}.json"));
    chats::save(&file, &left).unwrap();
    turns.replies(&chat).await.unwrap();
    is_whole();
    assert!(run(&at, &["status", "--porcelain"]).starts_with("UU app/main.txt"));
    // It goes as its user agrees to lose that.
    turns.remove(&id, true, false).await.unwrap();
    assert_eq!(run(&at, &["status", "--porcelain"]), "");
    assert_eq!(read(at.join("app/main.txt")).as_deref(), Some("ours"));
    // Nor does it lose what is to come of a rebase that changes no file, of which its user is told nothing.
    let (next, chat) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    turns.commits(&at, "first.txt");
    let editor = "sequence.editor=sed -i 1ibreak";
    run(&at, &["-c", editor, "rebase", "-q", "-i", "HEAD~1"]);
    std::fs::write(kept.join("index.lock"), "").unwrap();
    assert!(turns.closes(&next).await.is_err());
    assert!(kept.join("rebase-merge/git-rebase-todo").exists());
    std::fs::remove_file(kept.join("index.lock")).unwrap();
    run(&at, &["rebase", "--continue"]);
    assert_eq!(run(&at, &["branch", "--show-current"]), chat.own.branch);
    turns.closes(&next).await.unwrap();
    // A submodule in the place of a folder of the project's goes, and the folder is there again.
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    run(&at, &["rm", "-qr", "app"]);
    let small = turns.data.join("small").to_string_lossy().into_owned();
    let adds = ["submodule", "add", "-q", "--name", "app", &small, "app"];
    run(
        &at,
        &[&["-c", "protocol.file.allow=always"], &adds[..]].concat(),
    );
    turns.remove(&next, true, false).await.unwrap();
    assert_eq!(run(&at, &["status", "--porcelain"]), "");
    assert_eq!(read(at.join("app/main.txt")).as_deref(), Some("one\n"));
    // A merge that changes no file is not left behind for the next chat.
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    run(&at, &["branch", "-q", "empty"]);
    let tree = run(&at, &["rev-parse", "HEAD^{tree}"]);
    let empty = run(&at, &["commit-tree", &tree, "-p", "HEAD", "-m", "empty"]);
    run(&at, &["merge", "-q", "--no-ff", "--no-commit", &empty]);
    assert!(kept.join("MERGE_HEAD").exists());
    turns.closes(&next).await.unwrap();
    assert!(!kept.join("MERGE_HEAD").exists());
    let (after, _) = turns.begins().await;
    assert_eq!(turns.at(&after), at);
}

/// Its chat has one of them, and nobody can tell which.
#[tokio::test]
async fn nothing_is_taken_while_a_record_cannot_be_read() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, chat) = turns.begins().await;
    let at = turns.at(&first);
    let file = turns.records().join(format!("{first}.json"));
    let whole = std::fs::read(&file).unwrap();
    // It was cut short, or a later release wrote it.
    let later = String::from_utf8(whole.clone()).unwrap();
    let later = later.replacen("\"version\": 1", "\"version\": 2", 1);
    for unread in ["{", &*later] {
        std::fs::write(&file, unread).unwrap();
        let (next, _) = turns.begins().await;
        assert_ne!(turns.at(&next), at);
        let branch = run(Path::new(&chat.at.path), &["branch", "--show-current"]);
        assert_eq!(branch, chat.own.branch);
        let removed = turns.pool().removes(&turns.slot(1), Asked::No).await;
        assert_eq!(removed, Ok(Went::Used));
        assert!(!turns.pool().makes_room(u64::MAX, &turns.base).await && at.exists());
        assert_eq!(chats::unread(&turns.records()), std::slice::from_ref(&file));
    }
    std::fs::write(&file, &whole).unwrap();
    turns.closes(&first).await.unwrap();
    let (last, _) = turns.begins().await;
    assert_eq!(turns.at(&last), at);
}

/// The next chat begins at a commit that takes more than the one a free worktree is at.
#[tokio::test]
async fn one_whose_disk_has_no_room_for_a_larger_checkout_is_passed_by() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    std::fs::write(turns.repo.join("large.txt"), vec![7; 1 << 20]).unwrap();
    run(&turns.repo, &["add", "large.txt"]);
    run(
        &turns.repo,
        &["commit", "-q", "-m", "larger", "--", "large.txt"],
    );
    let disk = room::Disk::with(1 << 19, &turns.base);
    let id = id();
    let chat = turns.chat(&id, &turns.repo, Some("main")).await;
    let why = turns.replies(&chat).await.unwrap_err();
    assert!(why.contains("This worktree needs"), "{why}");
    assert!(!at.join("large.txt").exists());
    drop(disk);
    turns.replies(&chat).await.unwrap();
    assert!(turns.at(&id) == at && at.join("large.txt").exists());
}

/// Room is made for a larger checkout only where none has it as it is, and never for one that is none for the chat.
#[tokio::test]
async fn one_that_fits_as_it_is_is_taken_before_others_make_room() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    std::fs::write(turns.repo.join("large.txt"), vec![7; 1 << 20]).unwrap();
    run(&turns.repo, &["add", "large.txt"]);
    let files = ["commit", "-q", "-m", "larger", "--", "large.txt"];
    run(&turns.repo, &files);
    let (second, _) = turns.begins().await;
    let (small, large) = (turns.at(&first), turns.at(&second));
    assert!(large.join("large.txt").exists() && !small.join("large.txt").exists());
    std::fs::create_dir_all(large.join("build")).unwrap();
    std::fs::write(large.join("build/a"), "built").unwrap();
    turns.closes(&first).await.unwrap();
    turns.closes(&second).await.unwrap();
    let _disk = room::Disk::with(1 << 19, &turns.base);
    // The one unused longest is smaller, whatever else is wrong with it.
    for holds in [true, false] {
        match holds {
            true => std::fs::write(small.join(".env"), "S=1").unwrap(),
            false => std::fs::remove_file(small.join(".env")).unwrap(),
        }
        let (next, _) = turns.begins().await;
        assert_eq!(turns.at(&next), large);
        assert_eq!(read(large.join("build/a")).as_deref(), Some("built"));
        turns.closes(&next).await.unwrap();
    }
    assert!(small.exists());
}

/// Its user begins a chat in one, which goes somewhere else in the end.
#[tokio::test]
async fn one_waits_for_a_chat_of_its_own_project_and_until_that_has_any() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    turns.closes(&first).await.unwrap();
    let slot = turns.slot(1);
    let waits = |chat: &str| {
        let own = turns.slot_id(1);
        begins_in(&turns.makings, &turns.data, &own, chat.into()).unwrap();
        assert_eq!(read_slot(&slot).next.as_deref(), Some(chat));
    };
    // In a project whose chats have each a worktree of their own.
    let other = turns.data.join("other");
    let from = turns.repo.to_string_lossy().into_owned();
    run(
        &turns.data,
        &["clone", "-q", &from, &other.to_string_lossy()],
    );
    let elsewhere = id();
    waits(&elsewhere);
    let chat = turns.chat(&elsewhere, &other, Some("main")).await;
    turns.replies(&chat).await.unwrap();
    assert_eq!(turns.record(&elsewhere).unwrap().at, None);
    assert_eq!(read_slot(&slot).next, None);
    // In another one of the same project, as somebody left something in this.
    std::fs::write(turns.at_of(1).join(".env"), "S=1").unwrap();
    let passes = id();
    waits(&passes);
    turns.begins_as(&passes).await;
    assert!(turns.at(&passes).ends_with("project/2"));
    assert_eq!(read_slot(&slot).next, None);
}

/// Whoever moves one away with git may put a checkout of theirs in its place, and a folder of any name beside it.
#[tokio::test]
async fn what_stands_there_of_somebody_else_s_never_goes() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let (slot, place) = (turns.slot(1), at.to_string_lossy().into_owned());
    let other = turns.data.join("other");
    std::fs::create_dir_all(&other).unwrap();
    run(&other, &["init", "-q", "-b", "main"]);
    let commits = ["commit", "-q", "--allow-empty", "-m", "first"];
    run(&other, &commits);
    let away = turns.data.join("away").to_string_lossy().into_owned();
    run(&turns.repo, &["worktree", "move", &place, &away]);
    run(&other, &["worktree", "add", "-q", "-b", "theirs", &place]);
    std::fs::create_dir_all(at.join("build")).unwrap();
    let was = std::fs::read(&slot).unwrap();
    for (asked, went) in [
        (Asked::No, Ok(Went::Yes)),
        (Asked::This(None), Err(chats::holds_else(&place))),
    ] {
        assert_eq!(turns.pool().removes(&slot, asked).await, went);
        assert!(at.join("build").exists() && !slot.exists());
        std::fs::write(&slot, &was).unwrap();
    }
    // Nor does another one of the same repository.
    run(&other, &["worktree", "remove", "--force", &place]);
    run(
        &turns.repo,
        &["worktree", "add", "-q", "-b", "release", &place],
    );
    let (next, _) = turns.begins().await;
    assert_ne!(turns.at(&next), at);
    let removed = turns.pool().removes(&slot, Asked::No).await;
    assert_eq!(removed, Ok(Went::Yes));
    assert!(at.join("app/main.txt").exists() && !slot.exists());
    std::fs::write(&slot, &was).unwrap();
    // It is back, and goes, and nothing beside it does.
    run(&turns.repo, &["worktree", "remove", "--force", &place]);
    run(&turns.repo, &["branch", "-D", "release"]);
    run(&turns.repo, &["worktree", "move", &away, &place]);
    let beside = format!("{place}.removing");
    std::fs::create_dir(&beside).unwrap();
    std::fs::write(Path::new(&beside).join("mine"), "mine").unwrap();
    let removed = turns.pool().removes(&slot, Asked::No).await;
    assert_eq!(removed, Ok(Went::Yes));
    assert!(!at.exists() && Path::new(&beside).join("mine").exists());
    // Nothing says of this one whose it is.
    turns.closes(&next).await.unwrap();
    let (at, slot) = (turns.at_of(2), turns.slot(2));
    let place = at.to_string_lossy().into_owned();
    let was = std::fs::read(&slot).unwrap();
    std::fs::write(at.join(".git"), "nothing git knows").unwrap();
    for (asked, went) in [
        (Asked::No, Ok(Went::Yes)),
        (Asked::This(None), Err(chats::holds_else(&place))),
    ] {
        assert_eq!(turns.pool().removes(&slot, asked).await, went);
        assert!(at.join("app/main.txt").exists() && !slot.exists());
        std::fs::write(&slot, &was).unwrap();
    }
}

/// Git gives a worktree that is put where it took one away the very name of that, and a chat may still have it.
#[tokio::test]
async fn what_somebody_puts_where_git_took_one_away_is_theirs() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, chat) = turns.begins().await;
    let at = turns.at(&first);
    let place = at.to_string_lossy().into_owned();
    turns.closes(&first).await.unwrap();
    let named = || run(&at, &["rev-parse", "--absolute-git-dir"]);
    let was = named();
    let puts = |branch: &str| {
        run(&turns.repo, &["worktree", "remove", "--force", &place]);
        run(
            &turns.repo,
            &["worktree", "add", "-q", "-b", branch, &place],
        );
        std::fs::create_dir_all(at.join("build")).unwrap();
        std::fs::write(at.join("build/release.zip"), "release").unwrap();
        assert_eq!(named(), was);
    };
    let theirs = |branch: &str| {
        assert_eq!(run(&at, &["branch", "--show-current"]), branch);
        assert_eq!(
            read(at.join("build/release.zip")).as_deref(),
            Some("release")
        );
    };
    puts("release");
    let slot = turns.slot(1);
    let was_free = std::fs::read(&slot).unwrap();
    let (next, _) = turns.begins().await;
    assert_ne!(turns.at(&next), at);
    theirs("release");
    assert_eq!(turns.pool().removes(&slot, Asked::No).await, Ok(Went::Yes));
    assert!(!slot.exists());
    theirs("release");
    // The app's own comes back there, and a chat has it as somebody puts another in its place.
    run(&turns.repo, &["worktree", "remove", "--force", &place]);
    std::fs::write(&slot, &was_free).unwrap();
    turns.closes(&next).await.unwrap();
    turns.replies(&chat).await.unwrap();
    let had = turns.at(&first);
    assert_ne!(had, at);
    let away = turns.data.join("away").to_string_lossy().into_owned();
    run(
        &turns.repo,
        &["worktree", "move", &had.to_string_lossy(), &away],
    );
    let other = ["worktree", "add", "-q", "-b", "untouched"];
    run(
        &turns.repo,
        &[&other[..], &[&*had.to_string_lossy()]].concat(),
    );
    std::fs::create_dir_all(had.join("notes")).unwrap();
    std::fs::write(had.join("notes/unrelated.txt"), "theirs").unwrap();
    let is_theirs = || {
        assert_eq!(run(&had, &["branch", "--show-current"]), "untouched");
        assert_eq!(
            read(had.join("notes/unrelated.txt")).as_deref(),
            Some("theirs")
        );
    };
    // Its branch is where the chat's own went, which says so.
    let why = turns.replies(&chat).await.unwrap_err();
    assert!(why.contains("away"), "{why}");
    is_theirs();
    run(&turns.repo, &["worktree", "remove", "--force", &away]);
    turns.replies(&chat).await.unwrap();
    assert_ne!(turns.at(&first), had);
    let before = turns.record(&first).unwrap().before;
    assert!(before.contains(&had.to_string_lossy().into_owned()));
    is_theirs();
    turns.closes(&first).await.unwrap();
    is_theirs();
}

/// Until it was looked at where nobody comes to it any more, nothing says that it is nobody's: the app may end first.
#[tokio::test]
async fn one_that_goes_is_said_to_only_once_that_is_settled() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let slot = turns.slot(1);
    let pool = turns.pool();
    let mut removes = std::pin::pin!(pool.removes(&slot, Asked::No));
    let removed = loop {
        tokio::select! {
            biased;
            removed = &mut removes => break removed,
            () = tokio::time::sleep(Duration::from_millis(1)) => {}
        }
        let says = std::fs::read(&slot).ok();
        let says = says.and_then(|own| serde_json::from_slice::<Slot>(&own).ok());
        let is_there = at.join("app/main.txt").exists();
        assert!(!(is_there && says.is_some_and(|own| own.unfinished)));
    };
    assert_eq!(removed, Ok(Went::Yes));
    // The app ended as it lay aside, and somebody wrote there since.
    let (next, _) = turns.begins().await;
    let at = turns.at(&next);
    turns.closes(&next).await.unwrap();
    std::fs::rename(&at, super::super::looking(&at.to_string_lossy())).unwrap();
    let aside = PathBuf::from(super::super::looking(&at.to_string_lossy()));
    std::fs::write(aside.join("late.patch"), "late").unwrap();
    let removed = turns.pool().removes(&turns.slot(1), Asked::No).await;
    assert!(matches!(removed, Ok(Went::Holds(held)) if held.files == 1));
    assert_eq!(read(at.join("late.patch")).as_deref(), Some("late"));
    // It ended a moment later, once that was settled.
    let settled = Slot {
        unfinished: true,
        ..read_slot(&turns.slot(1))
    };
    write(&turns.slot(1), &settled).unwrap();
    std::fs::rename(&at, &aside).unwrap();
    let removed = turns.pool().removes(&turns.slot(1), Asked::No).await;
    assert!(matches!(removed, Ok(Went::Holds(held)) if held.files == 1));
    assert_eq!(read(at.join("late.patch")).as_deref(), Some("late"));
    assert!(!read_slot(&turns.slot(1)).unfinished);
    // Nor does it go with what is written there last, as any other.
    std::fs::remove_file(at.join("late.patch")).unwrap();
    let last = at.join("last.patch");
    at_every_moment(async |after| {
        if !at.exists() {
            let (next, _) = turns.begins().await;
            assert_eq!(turns.at(&next), at);
            turns.closes(&next).await.unwrap();
        }
        let slot = turns.slot(1);
        let settled = Slot {
            unfinished: true,
            ..read_slot(&slot)
        };
        write(&slot, &settled).unwrap();
        let goes = pool.removes(&slot, Asked::No);
        let writes = || std::fs::write(&last, "last").is_ok();
        let (removed, has_written) = as_it_goes(after, goes, writes).await;
        if has_written {
            let is_told = matches!(removed, Ok(Went::Holds(held)) if held.files == 1);
            assert!(is_told, "after {after} ms");
            assert_eq!(read(&last).as_deref(), Some("last"));
            std::fs::remove_file(&last).unwrap();
        } else {
            assert_eq!(removed, Ok(Went::Yes));
            assert!(!at.exists());
        }
        has_written
    })
    .await;
}

/// What somebody does to a free worktree before it is settled that it goes, or is another chat's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Comes {
    /// They press Keep.
    Keeps,
    /// A reply begins in it.
    Replies,
    /// One begins somewhere, and it is not known yet where that leads.
    RepliesSomewhere,
    /// A chat is saved there.
    IsSaved,
}

#[tokio::test]
async fn whoever_comes_to_a_free_one_before_it_is_settled_has_it() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let (slot, root) = (turns.slot(1), at.to_string_lossy().into_owned());
    let keeps = |on: bool| {
        let id = turns.slot_id(1);
        change(&turns.makings, &turns.data, &id, |own| own.kept = on)
    };
    let is_claimed = || {
        let mut is = false;
        let _none = turns.makings.claims::<()>(|claimed| {
            is = claimed("e", &root);
            None
        });
        is
    };
    let comes = |how: Comes| {
        match how {
            Comes::Keeps => keeps(true).unwrap(),
            Comes::Replies => return Some(turns.makings.works_in("e", &root)),
            Comes::RepliesSomewhere => return Some(turns.makings.hold("e", Place::Here, None)),
            Comes::IsSaved => turns.is_open_in(Some(&at.join("app")), &[]),
        }
        None
    };
    let leaves = || {
        keeps(false).unwrap();
        turns.is_open_in(None, &[]);
    };
    let all = [
        Comes::Keeps,
        Comes::Replies,
        Comes::RepliesSomewhere,
        Comes::IsSaved,
    ];
    for (how, asked) in all
        .into_iter()
        .flat_map(|how| [(how, Asked::No), (how, Asked::This(None))])
    {
        if (how, asked) == (Comes::Keeps, Asked::This(None)) {
            continue;
        }
        let pool = turns.pool();
        let mut removes = std::pin::pin!(pool.removes(&slot, asked));
        let mut held = None;
        let removed = loop {
            tokio::select! {
                biased;
                removed = &mut removes => break removed,
                () = tokio::task::yield_now() => {}
            }
            if held.is_none() && is_claimed() {
                held = Some(comes(how));
            }
        };
        assert!(held.is_some(), "{how:?}");
        assert_eq!(removed, Ok(Went::Used), "{how:?}");
        assert!(at.join("app/main.txt").exists());
        assert_eq!(read_slot(&slot).kept, how == Comes::Keeps);
        leaves();
    }
    // The same as another chat is about to take it.
    for how in all {
        let id = id();
        let chat = turns.chat(&id, &turns.repo, Some("main")).await;
        let mut takes = std::pin::pin!(turns.replies(&chat));
        let mut held = None;
        let taken = loop {
            tokio::select! {
                biased;
                taken = &mut takes => break taken,
                () = tokio::task::yield_now() => {}
            }
            if held.is_none() && is_claimed() {
                held = Some(comes(how));
            }
        };
        taken.unwrap();
        assert!(held.is_some() && turns.at(&id) != at, "{how:?}");
        assert_eq!(read_slot(&slot).kept, how == Comes::Keeps);
        assert_eq!(run(&at, &["branch", "--show-current"]), "");
        leaves();
    }
    // From that moment on it is as good as gone.
    let gone = Slot {
        unfinished: true,
        ..read_slot(&slot)
    };
    write(&slot, &gone).unwrap();
    assert!(keeps(true).is_err());
}

/// Whoever wrote something there last did so after it was looked at.
#[tokio::test]
async fn one_goes_with_nothing_that_came_as_it_went() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    // Git runs this over a file of another time as often as it tells of the worktree, and so once that lies aside.
    let writes = r#"case "$PWD" in *.looking) echo late >> notes/a.md;; esac; cat"#;
    run(&turns.repo, &["config", "filter.late.clean", writes]);
    let attributes = turns.repo.join(".git/info/attributes");
    std::fs::write(attributes, "app/main.txt filter=late\n").unwrap();
    let file = std::fs::File::options()
        .write(true)
        .open(at.join("app/main.txt"));
    let later = std::time::SystemTime::now() + Duration::from_secs(60);
    file.unwrap().set_modified(later).unwrap();
    std::fs::create_dir_all(at.join("notes")).unwrap();
    std::fs::write(at.join("notes/a.md"), "told\n").unwrap();
    let removes = async |told: Option<&str>| {
        let removed = turns
            .pool()
            .removes(&turns.slot(1), Asked::This(told))
            .await;
        match removed {
            Ok(Went::Holds(held)) if held.files == 1 => held.mark,
            other => panic!("{other:?}"),
        }
    };
    let told = removes(None).await;
    assert_ne!(removes(Some(&told)).await, told);
    assert!(read(at.join("notes/a.md"))
        .unwrap()
        .starts_with("told\nlate\n"));
}

/// A shell of Git for Windows has the folder it stands in open so that others can move it all the same.
#[cfg(windows)]
#[tokio::test]
async fn one_a_shell_stands_in_is_neither_given_back_nor_taken_nor_removed() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_TRAVERSE};
    let Some(turns) = Turns::new().await else {
        return;
    };
    let stands = |at: &Path| {
        let mut opens = std::fs::File::options();
        opens.access_mode(FILE_TRAVERSE).share_mode(7);
        let stands = opens
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(at)
            .unwrap();
        let away = at.with_extension("away");
        std::fs::rename(at, &away).unwrap();
        std::fs::rename(&away, at).unwrap();
        stands
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    let shell = stands(&at);
    assert!(turns.goes(&first, false).await.is_err());
    assert_eq!(turns.at(&first), at);
    drop(shell);
    turns.closes(&first).await.unwrap();
    let shell = stands(&at);
    let (second, _) = turns.begins().await;
    assert_ne!(turns.at(&second), at);
    let removed = turns.pool().removes(&turns.slot(1), Asked::No).await;
    assert_eq!(removed, Err(chats::still_used(&at.to_string_lossy())));
    drop(shell);
    let removed = turns.pool().removes(&turns.slot(1), Asked::No).await;
    assert_eq!(removed, Ok(Went::Yes));
    // One of a chat's own as well.
    turns.reuses(false).await;
    let (third, chat) = turns.begins().await;
    let own = Path::new(&chat.at.path);
    let shell = stands(own);
    assert!(turns.goes(&third, true).await.is_err() && own.exists());
    // Also where its user agreed to lose what is in it.
    std::fs::write(own.join("draft.txt"), "agreed").unwrap();
    let asked = Removal {
        discard: true,
        forget: true,
        by_itself: false,
        ..FINISHED
    };
    let used = Err(chats::still_used(&chat.at.path));
    assert_eq!(turns.removes(&third, asked).await, used);
    std::fs::remove_file(own.join("draft.txt")).unwrap();
    drop(shell);
    turns.goes(&third, true).await.unwrap();
    assert!(!own.exists());
}

/// Git watches the files of some projects itself, for which it has the folder of each checkout open that anybody looks at, also
/// of one in another. The app's own looks have it watch none.
#[cfg(windows)]
#[tokio::test]
async fn a_project_whose_files_git_watches_has_them_as_well() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let watcher = |at: &Path, asks: &str| {
        let mut git = std::process::Command::new("git");
        git.arg("-C").arg(at).args(["fsmonitor--daemon", asks]);
        git.output().unwrap().status.success()
    };
    let is_watched = |at: &Path| watcher(at, "status");
    let brings = submodule(&turns);
    run(&turns.repo, &["config", "core.fsmonitor", "true"]);
    let looks = |at: &Path| {
        run(at, &["status"]);
        assert!(is_watched(at));
    };
    for reuses in [true, false] {
        turns.reuses(reuses).await;
        let (id, _) = turns.begins().await;
        let at = PathBuf::from(turns.record(&id).unwrap().at());
        run(&at, &brings);
        std::fs::create_dir_all(at.join("notes/own")).unwrap();
        run(&at.join("notes/own"), &["init", "-q"]);
        for own in ["small", "notes/own"] {
            run(&at.join(own), &["config", "core.fsmonitor", "true"]);
            looks(&at.join(own));
        }
        looks(&at);
        turns.closes(&id).await.unwrap();
        if reuses {
            assert!(!is_watched(&at));
            let slot = turns.slot(1);
            assert!(held(&Place::Here, &read_slot(&slot)).await.is_none());
            assert!(!is_watched(&at));
            let (next, _) = turns.begins().await;
            assert_eq!(turns.at(&next), at);
            looks(&at);
            turns.remove(&next, false, true).await.unwrap();
            looks(&at);
            let removed = turns.pool().removes(&slot, Asked::No).await;
            assert_eq!(removed, Ok(Went::Yes));
        }
        assert!(!at.join("app").exists());
    }
    watcher(&turns.repo, "stop");
}

/// An agent had git leave most of the project out of its worktree, and another linked the packages of the project's own
/// checkout into theirs: neither is anything for the next chat.
#[tokio::test]
async fn what_a_chat_set_up_for_itself_is_not_the_next_one_s() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    // Git takes a link to a folder for a file where that is no Windows.
    let ignores = read(turns.repo.join(".gitignore")).unwrap() + "node_modules\n";
    std::fs::write(turns.repo.join(".gitignore"), ignores).unwrap();
    std::fs::create_dir_all(turns.repo.join("docs")).unwrap();
    std::fs::write(turns.repo.join("docs/a.md"), "a").unwrap();
    run(&turns.repo, &["add", ".gitignore", "docs"]);
    run(&turns.repo, &["commit", "-q", "-m", "docs"]);
    let packages = turns.repo.join("node_modules");
    std::fs::create_dir_all(&packages).unwrap();
    std::fs::write(packages.join("a.js"), "a").unwrap();
    let (id, _) = turns.begins().await;
    let at = turns.at(&id);
    crate::linking::make_link(&packages, &at.join("node_modules"), true).unwrap();
    turns.closes(&id).await.unwrap();
    assert!(std::fs::symlink_metadata(at.join("node_modules")).is_err());
    assert!(packages.join("a.js").exists());
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    run(&at, &["sparse-checkout", "set", "docs"]);
    assert!(!at.join("app").exists());
    turns.closes(&next).await.unwrap();
    let (last, _) = turns.begins().await;
    let at = turns.at(&last);
    assert!(at.join("app/main.txt").exists());
    turns.closes(&last).await.unwrap();
    // The project's own checkout has not all of it either, and neither has a new one then.
    run(&turns.repo, &["sparse-checkout", "set", "docs"]);
    let (narrow, _) = turns.begins().await;
    let narrow_at = turns.at(&narrow);
    assert!(narrow_at != at && !narrow_at.join("app").exists());
    turns.closes(&narrow).await.unwrap();
    let (after, _) = turns.begins().await;
    assert_eq!(turns.at(&after), narrow_at);
}

/// Its disk is not there now, as one that is plugged in only at times.
#[cfg(windows)]
#[tokio::test]
async fn one_whose_disk_is_away_is_not_gone() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let mut letters = ('D'..='Z').rev();
    let away = letters.find(|own| !Path::new(&format!(r"{own}:\")).exists());
    let away = format!(r"{}:\trees\project\", away.unwrap());
    // A free one, and one a chat has.
    let (first, _) = turns.begins().await;
    let (second, chat) = turns.begins().await;
    turns.closes(&first).await.unwrap();
    let slots = [1, 2].map(|number| turns.slot(number));
    for (number, file) in slots.iter().enumerate() {
        let root = format!("{away}{}", number + 1);
        write(
            file,
            &Slot {
                root,
                ..read_slot(file)
            },
        )
        .unwrap();
    }
    let is_away = |own: &str| format!("The disk of {away}{own} is not there now.");
    // Also where the app ended as it removed that.
    for unfinished in [false, true] {
        let own = read_slot(&slots[0]);
        write(&slots[0], &Slot { unfinished, ..own }).unwrap();
        let removed = turns.pool().removes(&slots[0], Asked::No).await;
        assert_eq!(removed, Err(is_away("1")));
    }
    let held = turns.but(&second, |own| own.at = Some(format!("{away}2")));
    assert_eq!(Told::of(&held).await, Err(is_away("2")));
    let file = turns.records().join(format!("{second}.json"));
    chats::save(&file, &held).unwrap();
    let why = turns.replies(&chat).await.unwrap_err();
    assert!(why.ends_with(&is_away("2")), "{why}");
    assert_eq!(turns.record(&second), Some(held));
    // Another chat gets a new one, and all are still known.
    let (third, _) = turns.begins().await;
    assert!(turns.at(&third).exists());
    assert!(slots.iter().all(|file| file.exists()));
    // The same of a chat's own.
    turns.reuses(false).await;
    let (own, _) = turns.begins().await;
    let mut whole = turns.but(&own, |record| record.root = format!("{away}own"));
    let file = turns.records().join(format!("{own}.json"));
    for (leaving, forget) in [(false, false), (true, false), (true, true), (false, true)] {
        whole.leaving = leaving;
        chats::save(&file, &whole).unwrap();
        let removed = turns.remove(&own, false, forget).await;
        assert_eq!(removed, Err(is_away("own")));
        let now = turns.record(&own).unwrap();
        assert!(!now.removed && now.leaving == leaving && now.ending == forget);
    }
}

/// Has nothing in `folder` be made a link from now on, or again, as on a disk that has none.
#[cfg(windows)]
pub(in crate::worktrees) fn has_no_links(folder: &Path, on: bool) {
    std::fs::create_dir_all(folder).unwrap();
    let everybody = ["*S-1-1-0:(OI)(CI)(WA)", "*S-1-1-0"][usize::from(!on)];
    let mut icacls = std::process::Command::new("icacls");
    icacls
        .arg(folder)
        .args([["/deny"], ["/remove:d"]][usize::from(!on)])
        .arg(everybody);
    assert!(icacls.output().unwrap().status.success());
}

/// A chat's folder cannot lead to another there.
#[cfg(windows)]
#[tokio::test]
async fn on_a_disk_without_links_each_chat_has_a_worktree_of_its_own() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    has_no_links(Path::new(&turns.base), true);
    let (id, chat) = turns.begins().await;
    let at = Path::new(&chat.at.path);
    assert!(turns.record(&id).unwrap().at.is_none() && at.join("app/main.txt").exists());
    turns.closes(&id).await.unwrap();
    assert!(!at.join("app").exists());
    turns.replies(&chat).await.unwrap();
    assert!(at.join("app/main.txt").exists());
    has_no_links(Path::new(&turns.base), false);
    turns.closes(&id).await.unwrap();
    turns.replies(&chat).await.unwrap();
    assert!(turns.at(&id).join("app/main.txt").exists());
}

/// An agent put a link in the place of one of the project's folders, and one beside them: Windows' git goes through both. What
/// they lead to is somebody's.
#[cfg(windows)]
#[tokio::test]
async fn nothing_is_done_where_a_link_in_a_worktree_leads() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let other = turns.data.join("other");
    std::fs::create_dir_all(&other).unwrap();
    run(&other, &["init", "-q"]);
    for file in ["main.txt", "staged.txt"] {
        std::fs::copy(turns.repo.join("app").join(file), other.join(file)).unwrap();
    }
    run(&other, &["add", "-A"]);
    run(&other, &["commit", "-q", "-m", "theirs"]);
    std::fs::write(other.join(".env"), "theirs").unwrap();
    let is_whole = |drafts: bool| {
        assert_eq!(read(other.join(".env")).as_deref(), Some("theirs"));
        assert_eq!(read(other.join("draft.txt")).is_some(), drafts);
        assert!(other.join("main.txt").exists() && other.join("staged.txt").exists());
        run(&other, &["rev-parse", "HEAD"]);
    };
    // At first git sees nothing else in it than there was.
    for drafts in [false, true] {
        if drafts {
            std::fs::write(other.join("draft.txt"), "theirs").unwrap();
        }
        for (reuses, forget) in [(true, false), (true, true), (false, false), (false, true)] {
            turns.reuses(reuses).await;
            let (id, _) = turns.begins().await;
            let at = PathBuf::from(turns.record(&id).unwrap().at());
            std::fs::remove_dir_all(at.join("app")).unwrap();
            for link in ["app", "beside"] {
                crate::linking::make_link(&other, &at.join(link), true).unwrap();
            }
            let what = format!("{drafts} {reuses} {forget}");
            assert_eq!(turns.held(&id).await.files, 2, "{what}");
            assert_eq!(turns.closes(&id).await, Err(chats::HOLDS.into()), "{what}");
            is_whole(drafts);
            if reuses {
                // Refused, all of it is where it was.
                let lock = marks::kept(&at).unwrap().join("index.lock");
                std::fs::write(&lock, "").unwrap();
                assert!(turns.remove(&id, true, forget).await.is_err(), "{what}");
                std::fs::remove_file(lock).unwrap();
            }
            for link in ["app", "beside"] {
                assert!(at.join(link).is_symlink(), "{what} {link}");
            }
            is_whole(drafts);
            turns.remove(&id, true, forget).await.unwrap();
            is_whole(drafts);
            if reuses {
                assert!(!at.join("app").is_symlink() && !at.join("beside").exists());
                assert_eq!(run(&at, &["status", "--porcelain"]), "", "{what}");
                let (next, _) = turns.begins().await;
                assert_eq!(turns.at(&next), at, "{what}");
                turns.remove(&next, false, true).await.unwrap();
            }
        }
    }
}

/// Packages that are links lead on into the worktree itself, and nobody to where a chat linked them to.
#[tokio::test]
async fn no_link_leads_the_next_chat_out_of_its_worktree() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let ignores = read(turns.repo.join(".gitignore")).unwrap() + "node_modules\n";
    std::fs::write(turns.repo.join(".gitignore"), ignores).unwrap();
    run(
        &turns.repo,
        &["commit", "-q", "-m", "packages", "--", ".gitignore"],
    );
    let other = turns.data.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("a.js"), "theirs").unwrap();
    let (id, _) = turns.begins().await;
    let at = turns.at(&id);
    let packages = at.join("node_modules");
    std::fs::create_dir_all(packages.join("@own/deep")).unwrap();
    std::fs::write(packages.join("one.js"), "one").unwrap();
    for (link, to) in [
        ("shared", &*other),
        ("@own/deep/shared", &other),
        ("@own/app", &at.join("app")),
    ] {
        crate::linking::make_link(to, &packages.join(link), true).unwrap();
    }
    turns.closes(&id).await.unwrap();
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    for (file, is_there) in [
        ("one.js", true),
        ("@own/app/main.txt", true),
        ("shared", false),
        ("@own/deep/shared", false),
    ] {
        assert_eq!(packages.join(file).exists(), is_there, "{file}");
    }
    assert_eq!(read(other.join("a.js")).as_deref(), Some("theirs"));
}

/// Git takes a file for unchanged by its size and the second it was written in, and for what a filter makes of it.
#[tokio::test]
async fn a_file_git_takes_for_unchanged_is_told_of_as_well() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let config = |name: &str, says: &str| run(&turns.repo, &["config", name, says]);
    config("filter.strip.clean", "sed /^local:/d");
    config("filter.strip.smudge", "cat");
    std::fs::write(turns.repo.join(".gitattributes"), "*.nb filter=strip\n").unwrap();
    std::fs::write(turns.repo.join("a.nb"), "shared\n").unwrap();
    run(&turns.repo, &["add", ".gitattributes", "a.nb"]);
    let files = ["--", ".gitattributes", "a.nb"];
    run(
        &turns.repo,
        &[&["commit", "-q", "-m", "notes"][..], &files].concat(),
    );
    let swaps = |at: &Path| {
        let own = at.join("app/choice.txt");
        let millis = || now() % 1000;
        while millis() > 500 {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::write(&own, "choice=A\n").unwrap();
        std::thread::sleep(Duration::from_millis(60));
        // Windows gives one that has a name anew the time in which the one before it was made.
        let other = turns.data.join(id());
        std::fs::write(&other, "choice=B\n").unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        run(at, &["add", "app/choice.txt"]);
        run(at, &["commit", "-q", "-m", "choice"]);
        std::fs::rename(&other, &own).unwrap();
        ("app/choice.txt", "choice=B\n", "choice=A\n")
    };
    let strips = |at: &Path| {
        std::fs::write(at.join("a.nb"), "shared\nlocal: 42\n").unwrap();
        run(at, &["add", "a.nb"]);
        ("a.nb", "shared\nlocal: 42\n", "shared\n")
    };
    for does in [
        &swaps as &dyn Fn(&Path) -> (&'static str, &'static str, &'static str),
        &strips,
    ] {
        for reuses in [true, false] {
            turns.reuses(reuses).await;
            let (id, _) = turns.begins().await;
            let at = PathBuf::from(turns.record(&id).unwrap().at());
            let (file, mine, committed) = does(&at);
            // Where files have a number git goes by that as well.
            let says = run(&at, &["status", "--porcelain"]);
            assert!(says.is_empty() || cfg!(not(windows)), "{file}: {says}");
            assert_eq!(turns.held(&id).await.files, 1, "{file}");
            assert_eq!(turns.closes(&id).await, Err(chats::HOLDS.into()), "{file}");
            assert_eq!(read(at.join(file)).as_deref(), Some(mine));
            turns.remove(&id, true, true).await.unwrap();
            let now = read(at.join(file)).map(|own| own.replace("\r\n", "\n"));
            assert_eq!(now.as_deref(), reuses.then_some(committed), "{file}");
            if reuses {
                let (next, _) = turns.begins().await;
                assert_eq!(turns.at(&next), at, "{file}");
                turns.remove(&next, false, true).await.unwrap();
            }
        }
    }
}

/// The same in a distribution, asked at once.
#[tokio::test]
#[ignore = "needs a WSL distribution named by AGENT_STUDIO_TEST_WSL"]
async fn wsl_tells_what_git_keeps_quiet_about() {
    let Ok(distribution) = std::env::var("AGENT_STUDIO_TEST_WSL") else {
        return;
    };
    let shell = |script: String| {
        let mut command = std::process::Command::new("wsl.exe");
        command.args([
            "--distribution",
            &distribution,
            "--exec",
            "bash",
            "-c",
            &script,
        ]);
        let output = command.output().unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{script}: {error}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let place = Place::Wsl(distribution.clone());
    let top = format!("/tmp/agent-studio-quiet-{}", uuid::Uuid::new_v4().simple());
    shell(format!(
        "set -e; mkdir -p '{top}/repo/a folder' {top}/repo/lib {top}/other && cd {top}/other && git init -q && echo theirs > draft
cd {top}/repo && git init -q -b main && git config user.email t@localhost && git config user.name T
git config filter.strip.clean 'sed /^local:/d' && git config filter.strip.smudge cat
echo '*.nb filter=strip' > .gitattributes && echo node_modules > .gitignore && echo shared > 'a folder/a.nb' && echo shared > b.nb
echo gone > gone.txt && echo same > same.txt && echo lib > lib/a.txt && git add -A && git commit -qm first
while [ $(date +%N | cut -c1) -gt 4 ]; do sleep 0.05; done; echo choice=A > choice.txt; sleep 0.05; echo choice=B > ../choice; sleep 1.1
git add choice.txt && git commit -qm choice
echo local: 42 >> 'a folder/a.nb' && git add 'a folder/a.nb' && mv ../choice choice.txt
git update-index --skip-worktree gone.txt && rm gone.txt && git update-index --assume-unchanged same.txt
rm -r lib && ln -s ../other lib
mkdir -p node_modules/.bin && ln -s {top}/other node_modules/out && ln -s '../a folder' node_modules/in && ln -s /bin/sh node_modules/.bin/tool"
    ));
    let at = format!("{top}/repo");
    let index = index::of(&place, &at, &LOOKING).await.unwrap();
    let named = |paths: &[Vec<u8>]| -> Vec<String> {
        let paths = paths.iter().map(|own| String::from_utf8_lossy(own));
        paths.map(String::from).collect()
    };
    assert_eq!(
        named(&index.files),
        ["a folder/a.nb", "choice.txt", "gone.txt"]
    );
    assert_eq!(named(&index.passed), ["gone.txt", "same.txt"]);
    assert!(index.inner.is_empty() && index.links.is_empty());
    let own = (&*at, &*at);
    own_files::keeps_within(&place, own, vec!["node_modules".into()])
        .await
        .unwrap();
    assert_eq!(
        shell(format!("cd {at}/node_modules && ls -A . .bin | tr '\\n' ' '; cat {top}/other/draft; rm -rf {top}")),
        ".: .bin in  .bin: tool theirs"
    );
}

/// What git runs for the project as something changes is no part of what the app does with a worktree nobody works in.
#[tokio::test]
async fn no_hook_runs_in_a_worktree_that_lies_aside() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let hooks = turns.repo.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    for hook in ["post-index-change", "reference-transaction"] {
        let says = "#!/bin/sh\ncase $PWD in *.looking) echo mine > my-note.md;; esac\nexit 0\n";
        std::fs::write(hooks.join(hook), says).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let all = PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(hooks.join(hook), all).unwrap();
        }
    }
    let (id, _) = turns.begins().await;
    let at = turns.at(&id);
    std::fs::write(at.join("agreed.txt"), "agreed").unwrap();
    let record = turns.record(&id).unwrap();
    let kept = marks::kept(&at).unwrap().to_string_lossy().into_owned();
    // With them it would be written there.
    let aside = PathBuf::from(super::super::looking(record.at()));
    std::fs::rename(&at, &aside).unwrap();
    let env = aside_by(&kept, aside.to_str().unwrap());
    for asked in [
        &["reset", "-q", "--hard"][..],
        &["update-ref", "--no-deref", "HEAD", "HEAD"],
    ] {
        git(&Place::Here, env[1].1, asked, &env, None)
            .await
            .unwrap();
    }
    assert!(!aside.join("my-note.md").exists());
    std::fs::rename(&aside, &at).unwrap();
    turns.remove(&id, true, false).await.unwrap();
    assert!(!at.join("agreed.txt").exists() && !at.join("my-note.md").exists());
}

/// Its user has git do in submodules whatever it does in the project, and looks at them in between.
#[tokio::test]
async fn one_whose_git_goes_into_submodules_goes_as_its_user_says() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let brings = submodule(&turns);
    run(&turns.repo, &["config", "submodule.recurse", "true"]);
    let (id, _) = turns.begins().await;
    let at = turns.at(&id);
    run(&at, &brings);
    for file in ["app/main.txt", "small/draft"] {
        std::fs::write(at.join(file), "agreed").unwrap();
    }
    let told = Told::of(&turns.record(&id).unwrap()).await.unwrap();
    run(&at, &["status"]);
    run(&at.join("small"), &["status"]);
    let asked = Removal {
        discard: true,
        told: Some(told),
        is_patient: true,
        ..FINISHED
    };
    turns.removes(&id, asked).await.unwrap();
    assert_eq!(read(at.join("app/main.txt")).as_deref(), Some("one\n"));
    assert!(!at.join("small/draft").exists());
}

/// Somebody has a reason to have it stay that the app does not know.
#[tokio::test]
async fn one_that_is_locked_stays_as_long_as_it_is() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    for reuses in [true, false] {
        turns.reuses(reuses).await;
        let (id, _) = turns.begins().await;
        let at = PathBuf::from(turns.record(&id).unwrap().at());
        let named = at.to_string_lossy().into_owned();
        run(
            &turns.repo,
            &["worktree", "lock", "--reason", "it is installed", &named],
        );
        let work = chats::work(&Place::Here, &named, turns.record(&id).as_ref()).await;
        assert!(work.unwrap().is_some_and(|work| work.is_begun));
        assert!(turns.goes(&id, false).await.is_err());
        assert!(at.join("app/main.txt").exists());
        run(&turns.repo, &["worktree", "unlock", &named]);
        turns.goes(&id, false).await.unwrap();
    }
}

/// Git was told to leave out a file, or to look at none: it says nothing of either.
#[tokio::test]
async fn what_git_was_told_to_leave_out_is_there_for_the_next_chat() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, _) = turns.begins().await;
    let at = turns.at(&id);
    run(&at, &["update-index", "--skip-worktree", "app/main.txt"]);
    std::fs::remove_file(at.join("app/main.txt")).unwrap();
    assert_eq!(turns.held(&id).await.files, 1);
    assert_eq!(turns.closes(&id).await, Err(chats::HOLDS.into()));
    turns.remove(&id, true, false).await.unwrap();
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    assert!(at.join("app/main.txt").exists());
    assert_eq!(
        run(&at, &["ls-files", "-v", "app/main.txt"]),
        "H app/main.txt"
    );
    turns.closes(&next).await.unwrap();
    // One in which it takes every file it writes for unchanged from then on.
    run(&turns.repo, &["config", "core.ignoreStat", "true"]);
    turns.commits(&turns.repo, "later.txt");
    let (id, _) = turns.begins().await;
    assert_eq!(turns.at(&id), at);
    assert_eq!(turns.held(&id).await.files, 0);
    turns.closes(&id).await.unwrap();
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    std::fs::write(at.join("later.txt"), "mine").unwrap();
    assert_eq!(turns.held(&next).await.files, 1);
    assert_eq!(turns.closes(&next).await, Err(chats::HOLDS.into()));
}

/// Its disk is there by a link, as one that is mounted in a folder is.
#[tokio::test]
async fn one_whose_disk_is_away_behind_a_link_is_not_gone() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let base = PathBuf::from(&turns.base);
    let (disk, away) = (turns.data.join("disk"), turns.data.join("away"));
    std::fs::create_dir_all(&disk).unwrap();
    crate::linking::make_link(&disk, &base, true).unwrap();
    let (first, _) = turns.begins().await;
    let (second, chat) = turns.begins().await;
    std::fs::write(turns.at(&second).join("mine.txt"), "mine").unwrap();
    turns.closes(&first).await.unwrap();
    std::fs::rename(&disk, &away).unwrap();
    let slot = turns.slot(1);
    assert!(turns.pool().removes(&slot, Asked::No).await.is_err());
    assert!(turns.replies(&chat).await.is_err());
    assert!(turns.remove(&second, false, false).await.is_err());
    std::fs::rename(&away, &disk).unwrap();
    turns.replies(&chat).await.unwrap();
    assert_eq!(
        read(turns.at(&second).join("mine.txt")).as_deref(),
        Some("mine")
    );
    let (next, _) = turns.begins().await;
    assert_eq!(turns.slot(1), slot);
    assert_eq!(turns.at(&next), turns.at_of(1));
}

/// Whatever watches them for git may miss one.
#[tokio::test]
async fn what_the_watcher_of_a_project_s_files_missed_is_found() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let watcher = turns.data.join("says-nothing");
    std::fs::write(&watcher, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&watcher, PermissionsExt::from_mode(0o755)).unwrap();
    }
    let watcher = watcher.to_string_lossy().replace('\\', "/");
    run(&turns.repo, &["config", "core.fsmonitorHookVersion", "1"]);
    run(&turns.repo, &["config", "core.fsmonitor", &watcher]);
    let (id, _) = turns.begins().await;
    let at = turns.at(&id);
    run(&at, &["status"]);
    // One as long as it was and written within a second is lost to git itself then.
    let mine = "mine, and longer";
    std::fs::write(at.join("app/main.txt"), mine).unwrap();
    assert_eq!(run(&at, &["status", "--porcelain"]), "");
    assert_eq!(turns.closes(&id).await, Err(chats::HOLDS.into()));
    assert_eq!(read(at.join("app/main.txt")).as_deref(), Some(mine));
}

/// Git was told not to look at a file, so that it tells nothing of what became of that.
#[tokio::test]
async fn one_goes_with_no_file_git_passes_over_but_as_it_was_told_of() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    run(&at, &["update-index", "--assume-unchanged", "app/main.txt"]);
    let slot = turns.slot(1);
    let mut told: Option<String> = None;
    for says in ["short", "something much longer"] {
        std::fs::write(at.join("app/main.txt"), says).unwrap();
        assert_eq!(run(&at, &["status", "--porcelain"]), "");
        let asked = Asked::This(told.as_deref());
        let Ok(Went::Holds(held)) = turns.pool().removes(&slot, asked).await else {
            panic!("it goes with {says}");
        };
        assert!(held.files == 1 && told.as_ref() != Some(&held.mark));
        told = Some(held.mark);
    }
    let asked = Asked::This(told.as_deref());
    assert_eq!(turns.pool().removes(&slot, asked).await, Ok(Went::Yes));
}

/// Git tells nothing of one it cannot read, so all of it may be somebody's.
#[tokio::test]
async fn one_git_cannot_read_goes_only_as_it_was_told_of() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let index = ["rev-parse", "--path-format=absolute", "--git-path", "index"];
    std::fs::write(run(&at, &index), "nothing git knows").unwrap();
    let slot = turns.slot(1);
    let asks = async |told: Option<&str>| turns.pool().removes(&slot, Asked::This(told)).await;
    let holds = |went: Result<Went, String>| match went {
        Ok(Went::Holds(held)) if held.broken => held.mark,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        turns
            .pool()
            .removes(&slot, Asked::No)
            .await
            .map(|went| matches!(went, Went::Holds(_))),
        Ok(true)
    );
    let first = holds(asks(None).await);
    std::fs::write(at.join("app/more.txt"), "more").unwrap();
    let more = holds(asks(Some(&first)).await);
    assert!(more != first && at.join("app/more.txt").exists());
    assert_eq!(asks(Some(&more)).await, Ok(Went::Yes));
    assert!(!at.exists() && !slot.exists());
}

/// The file that says which one a chat has can be gone for a while, as any other. Its folder leads there all the same.
#[tokio::test]
async fn one_a_chat_s_folder_leads_to_is_nobody_else_s() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, chat) = turns.begins().await;
    let at = turns.at(&first);
    let file = turns.records().join(format!("{first}.json"));
    let kept = turns.data.join("kept.json");
    std::fs::rename(&file, &kept).unwrap();
    let (next, _) = turns.begins().await;
    assert_ne!(turns.at(&next), at);
    for asked in [Asked::No, Asked::This(None)] {
        let removed = turns.pool().removes(&turns.slot(1), asked).await;
        assert_eq!(removed, Ok(Went::Used));
    }
    // It is told of as one that holds something.
    let told = held(&Place::Here, &read_slot(&turns.slot(1))).await;
    assert!(told.is_some_and(|held| held.begun && !held.broken));
    std::fs::rename(&kept, &file).unwrap();
    turns.replies(&chat).await.unwrap();
    assert_eq!(run(&at, &["branch", "--show-current"]), chat.own.branch);
}

/// A reply begins before its chat is saved, in the folder its user chose by hand.
#[tokio::test]
async fn one_a_reply_works_in_is_nobody_else_s() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let held = turns.makings.works_in("e", &at.to_string_lossy());
    assert!(!turns.pool().is_free(&turns.slot(1)).await);
    let (next, _) = turns.begins().await;
    assert_ne!(turns.at(&next), at);
    let removed = turns
        .pool()
        .removes(&turns.slot(1), Asked::This(None))
        .await;
    assert_eq!(removed, Ok(Went::Used));
    drop(held);
    let (last, _) = turns.begins().await;
    assert_eq!(turns.at(&last), at);
}

/// A submodule has files, commits, stashes and an `.env` of its own, of which git tells in the worktree only in part.
#[tokio::test]
async fn one_a_submodule_was_brought_to_goes_only_as_its_user_says() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let brings = submodule(&turns);
    let (id, _) = turns.begins().await;
    let at = turns.at(&id);
    let own = at.join("small");
    let work = async || {
        let record = turns.record(&id).unwrap();
        let work = chats::work(&Place::Here, record.at(), Some(&record));
        work.await.unwrap()
    };
    assert_eq!(work().await, None);
    run(&at, &brings);
    std::fs::create_dir_all(own.join("node_modules")).unwrap();
    std::fs::write(own.join("node_modules/a.js"), "a").unwrap();
    // By itself it stays, though nothing in it is anybody's, as far as git tells.
    let clean = Work {
        has_submodules: true,
        ..Work::default()
    };
    assert_eq!(work().await, Some(clean));
    assert!(turns.goes(&id, false).await.is_err());
    // Its user is told of whatever in it is nowhere else.
    let is_clean = async |what: &str| {
        let held = turns.held(&id).await;
        assert_eq!((held.files, held.commits), (0, 0), "{what}");
    };
    let is_told = async |what: &str| {
        assert_eq!(turns.held(&id).await.files, 1, "{what}");
        assert!(turns.closes(&id).await.is_err(), "{what}");
        assert!(at.join("app/main.txt").exists() && turns.at(&id) == at);
    };
    is_clean("as it was brought").await;
    let sub = |args: &[&str]| run(&own, args);
    sub(&["update-index", "--assume-unchanged", "draft"]);
    std::fs::write(own.join("draft"), "of nobody else").unwrap();
    is_told("a file git was told not to look at").await;
    sub(&["update-index", "--no-assume-unchanged", "draft"]);
    is_told("a file nobody committed").await;
    // Somebody moved its folder away, of which git keeps what is staged.
    sub(&["add", "draft"]);
    std::fs::write(own.join("draft"), "another").unwrap();
    let away = turns.data.join("away");
    std::fs::rename(&own, &away).unwrap();
    std::fs::create_dir(&own).unwrap();
    is_told("what is staged in one that is somewhere else").await;
    std::fs::remove_dir(&own).unwrap();
    std::fs::rename(&away, &own).unwrap();
    sub(&["reset", "-q"]);
    // The same with what git put away for a rebase that is not over.
    let editor = "sequence.editor=sed -i 1ibreak";
    let rebase = ["rebase", "-q", "-i", "--autostash", "HEAD~1"];
    sub(&[&["-c", editor][..], &rebase].concat());
    std::fs::rename(&own, &away).unwrap();
    std::fs::create_dir(&own).unwrap();
    is_told("what is begun in one that is somewhere else").await;
    std::fs::remove_dir(&own).unwrap();
    std::fs::rename(&away, &own).unwrap();
    sub(&["rebase", "--abort"]);
    std::fs::write(own.join("draft"), "another").unwrap();
    sub(&["switch", "-q", "-c", "topic"]);
    sub(&["commit", "-qam", "more"]);
    sub(&["switch", "-q", "--detach", "origin/main"]);
    is_told("a commit it is at no more").await;
    sub(&["branch", "-q", "-D", "topic"]);
    is_clean("without that").await;
    let long_ago = std::process::Command::new("git")
        .current_dir(&own)
        .args(["commit", "-q", "--allow-empty", "-m", "tagged"])
        .env("GIT_COMMITTER_DATE", "2020-01-02T03:04:05Z")
        .status();
    assert!(long_ago.unwrap().success());
    sub(&["tag", "mine"]);
    sub(&["switch", "-q", "--detach", "origin/main"]);
    is_told("one that only a tag has").await;
    sub(&["tag", "-d", "mine"]);
    std::fs::write(own.join("draft"), "for later").unwrap();
    sub(&["stash", "-q"]);
    is_told("what is stashed").await;
    run(&at, &["submodule", "deinit", "-q", "-f", "small"]);
    assert!(!own.join("draft").exists());
    is_told("what is stashed in one that was let go of").await;
    run(&at, &brings);
    sub(&["stash", "drop", "-q"]);
    std::fs::write(own.join(".env"), "S=1").unwrap();
    is_told("a file git ignores").await;
    std::fs::remove_file(own.join(".env")).unwrap();
    is_clean("in the end").await;
    // Then nothing of it stays in the worktree, which the next chat has.
    turns.closes(&id).await.unwrap();
    assert!(own.is_dir() && !own.join("draft").exists());
    let (next, _) = turns.begins().await;
    assert_eq!(turns.at(&next), at);
    // The same as its chat is deleted, whatever lies in the place of one, or in one that was let go of.
    std::fs::write(own.join("draft.md"), "lost").unwrap();
    assert!(turns.remove(&next, false, true).await.is_err());
    turns.remove(&next, true, true).await.unwrap();
    assert!(own.is_dir() && !own.join("draft.md").exists());
    let (next, _) = turns.begins().await;
    assert_eq!(
        (turns.at(&next), turns.held(&next).await.files),
        (at.clone(), 0)
    );
    turns.closes(&next).await.unwrap();

    // Another commit of it is to be committed in a free one, though it was never brought there.
    let other = run(&turns.data.join("small"), &["rev-parse", "HEAD~1"]);
    let staged = format!("160000,{other},small");
    run(&at, &["update-index", "--cacheinfo", &staged]);
    let removed = turns.pool().removes(&turns.slot(1), Asked::No).await;
    assert!(matches!(removed, Ok(Went::Holds(held)) if held.files == 1));
    run(&at, &["reset", "-q"]);
    // Somebody brings it into a free one, which stays, and goes with no more than they were told of.
    run(&at, &brings);
    let slot = turns.slot(1);
    let (another, _) = turns.begins().await;
    assert_ne!(turns.at(&another), at);
    let mut told: Option<String> = None;
    let changes: [&dyn Fn(); 4] = [
        &|| {},
        &|| std::fs::write(own.join(".env"), "S=1").unwrap(),
        // Its files are as they were.
        &|| {
            sub(&["commit", "-q", "--allow-empty", "-m", "more"]);
            sub(&["branch", "topic"]);
            sub(&["checkout", "-q", "HEAD~1"]);
        },
        &|| {
            let other = sub(&["rev-parse", "HEAD~1"]);
            let staged = format!("160000,{other},small");
            run(&at, &["update-index", "--cacheinfo", &staged]);
        },
    ];
    // Whatever is in it, git names it as one file where it tells of it.
    for (changes, files) in changes.into_iter().zip([0, 1, 1, 1]) {
        changes();
        let by_itself = turns.pool().removes(&slot, Asked::No).await;
        assert!(matches!(by_itself, Ok(Went::Holds(held)) if held.submodules));
        let asked = Asked::This(told.as_deref());
        let removed = turns.pool().removes(&slot, asked).await.unwrap();
        let Went::Holds(held) = removed else {
            panic!("{removed:?}");
        };
        assert!(own.join("draft").exists() && Some(&held.mark) != told.as_ref());
        assert_eq!(held.files, files);
        told = Some(held.mark);
    }
    let asked = Asked::This(told.as_deref());
    assert_eq!(turns.pool().removes(&slot, asked).await, Ok(Went::Yes));
    assert!(!at.exists() && !slot.exists());
}

/// A submodule can have some of its own, of which git tells even less.
#[tokio::test]
async fn what_lies_in_a_submodule_of_a_submodule_is_told_of() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let brings = submodule(&turns);
    let (small, inner) = (turns.data.join("small"), turns.data.join("inner"));
    std::fs::create_dir_all(&inner).unwrap();
    run(&inner, &["init", "-q", "-b", "main"]);
    std::fs::write(inner.join(".gitignore"), ".env\n").unwrap();
    run(&inner, &["add", "-A"]);
    run(&inner, &["commit", "-q", "-m", "first"]);
    let (local, from) = (&brings[..2], inner.to_string_lossy());
    run(
        &small,
        &[local, &["submodule", "add", "-q", &from, "inner"]].concat(),
    );
    run(&small, &["commit", "-q", "-m", "inner"]);
    let (now, here) = (
        run(&small, &["rev-parse", "HEAD"]),
        turns.repo.join("small"),
    );
    run(&here, &["fetch", "-q"]);
    run(&here, &["checkout", "-q", &now]);
    run(&turns.repo, &["commit", "-q", "-m", "inner", "--", "small"]);
    let (id, _) = turns.begins().await;
    let at = turns.at(&id);
    run(&at, &[&brings[..], &["--recursive"]].concat());
    assert_eq!(turns.held(&id).await.files, 0);
    std::fs::write(at.join("small/inner/.env"), "S=1").unwrap();
    assert_eq!(turns.held(&id).await.files, 1);
    assert!(turns.closes(&id).await.is_err() && at.join("small/inner/.env").exists());
}

/// What was staged is nowhere else, whatever its file says by now.
#[tokio::test]
async fn one_goes_with_no_other_version_than_was_staged_as_its_user_was_told() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let at = turns.at(&first);
    turns.closes(&first).await.unwrap();
    let slot = turns.slot(1);
    // Also where a folder stands in its place by now, which has no file to tell of.
    let draft = at.join("draft.txt");
    std::fs::write(&draft, "staged").unwrap();
    run(&at, &["add", "draft.txt"]);
    std::fs::remove_file(&draft).unwrap();
    std::fs::create_dir(&draft).unwrap();
    let by_itself = async || turns.pool().removes(&slot, Asked::No).await;
    assert!(matches!(by_itself().await, Ok(Went::Holds(held)) if held.files == 1));
    assert_eq!(turns.pool().finds(&read_slot(&slot)).await, Found::Used);
    // What lies in that is another one.
    std::fs::write(draft.join("separate.txt"), "separate").unwrap();
    assert!(matches!(by_itself().await, Ok(Went::Holds(held)) if held.files == 2));
    std::fs::remove_file(draft.join("separate.txt")).unwrap();
    run(&at, &["rm", "-q", "--cached", "draft.txt"]);
    std::fs::remove_dir(&draft).unwrap();
    let mut told: Option<String> = None;
    for of in [".gitignore", "CMakeLists.txt"] {
        let staged = run(&at, &["rev-parse", &format!("HEAD:{of}")]);
        let staged = format!("100644,{staged},app/main.txt");
        run(&at, &["update-index", "--cacheinfo", &staged]);
        let asked = Asked::This(told.as_deref());
        let Ok(Went::Holds(held)) = turns.pool().removes(&slot, asked).await else {
            panic!("it goes with {of}");
        };
        assert!(held.files == 1 && told.as_ref() != Some(&held.mark));
        told = Some(held.mark);
    }
    let asked = Asked::This(told.as_deref());
    assert_eq!(turns.pool().removes(&slot, asked).await, Ok(Went::Yes));
}

#[tokio::test]
async fn one_deleted_by_hand_is_made_again() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, chat) = turns.begins().await;
    let at = turns.at(&first);
    turns.commits(&at, "kept.txt");
    std::fs::remove_dir_all(&at).unwrap();
    turns.replies(&chat).await.unwrap();
    // The number is free again, and what was committed is there.
    assert_eq!(turns.at(&first), at);
    assert_eq!(
        read(Path::new(&chat.at.path).join("kept.txt")).unwrap(),
        "kept.txt\n"
    );
    // One nobody has is gone from the list as somebody asks for it.
    run(&turns.repo, &["branch", "done", &chat.own.branch]);
    turns.closes(&first).await.unwrap();
    std::fs::remove_dir_all(&at).unwrap();
    let (second, _) = turns.begins().await;
    assert_eq!(turns.at(&second), at);
    assert_eq!(turns.numbers(), [Some(1)]);
}

/// Somebody moved its folder away without git, which keeps what is staged there.
#[tokio::test]
async fn what_git_keeps_of_one_somebody_moved_stays() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let git = |args: &[&str]| run(&turns.repo, &[&["worktree"][..], args].concat());
    let kinds = [
        "it is brought back",
        "it is given up",
        "its chat is deleted",
    ];
    let kinds = kinds
        .into_iter()
        .flat_map(|what| [(what, true), (what, false)]);
    for (what, reuses) in kinds {
        turns.reuses(reuses).await;
        let (id, chat) = turns.begins().await;
        let at = PathBuf::from(turns.record(&id).unwrap().at());
        std::fs::write(at.join("app/main.txt"), "staged").unwrap();
        run(&at, &["add", "app/main.txt"]);
        let away = turns.data.join("away");
        std::fs::rename(&at, &away).unwrap();
        // Somebody puts something else there, for a while. A chat's own folder is its own, whatever is made of it.
        if what == "it is brought back" && reuses {
            std::fs::create_dir(&at).unwrap();
            std::fs::write(at.join("theirs.txt"), "theirs").unwrap();
            assert!(turns.replies(&chat).await.is_err());
            std::fs::remove_dir_all(&at).unwrap();
        }
        let is_whole = || {
            git(&["repair", &away.to_string_lossy()]);
            let staged = run(&away, &["diff", "--cached", "--name-only"]);
            assert_eq!(staged, "app/main.txt", "{what}");
            assert_eq!(run(&away, &["branch", "--show-current"]), chat.own.branch);
            git(&["remove", "--force", &away.to_string_lossy()]);
        };
        if what == "its chat is deleted" {
            turns.remove(&id, true, true).await.unwrap();
            assert!(turns.record(&id).is_none());
            is_whole();
            continue;
        }
        // It has the chat's branch, or its place.
        let why = turns.replies(&chat).await.unwrap_err();
        assert!(why.contains("is gone, but git still keeps"), "{why}");
        // However often it is tried.
        assert_eq!(turns.replies(&chat).await.unwrap_err(), why);
        // Nobody else gets its place meanwhile.
        let (other, _) = turns.begins().await;
        assert_ne!(turns.record(&other).unwrap().at(), at.to_string_lossy());
        match what {
            "it is given up" => {
                // As the words say.
                git(&["remove", why.split('"').nth(1).unwrap()]);
                std::fs::remove_dir_all(&away).unwrap();
            }
            _ => is_whole(),
        }
        turns.replies(&chat).await.unwrap();
        assert_eq!(
            run(Path::new(&chat.at.path), &["status", "--porcelain"]),
            ""
        );
        for id in [id, other] {
            turns.remove(&id, true, true).await.unwrap();
        }
    }
}

/// Git tells nothing of a submodule its user has it ignore, and keeps what it put away for a rebase that is not over.
#[tokio::test]
async fn what_is_begun_or_staged_of_a_submodule_in_one_somebody_moved_stays() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let _brings = submodule(&turns);
    let stages = |at: &Path| {
        let other = run(&turns.data.join("small"), &["rev-parse", "HEAD~1"]);
        let staged = format!("160000,{other},small");
        run(at, &["update-index", "--cacheinfo", &staged]);
    };
    let rebases = |at: &Path| {
        std::fs::write(at.join("app/main.txt"), "a draft").unwrap();
        let editor = "sequence.editor=sed -i 1ibreak";
        let rebase = ["rebase", "-q", "-i", "--autostash", "HEAD~1"];
        run(at, &[&["-c", editor][..], &rebase].concat());
        assert_eq!(run(at, &["status", "--porcelain"]), "");
    };
    for does in [&stages as &dyn Fn(&Path), &rebases] {
        let (id, chat) = turns.begins().await;
        let at = turns.at(&id);
        does(&at);
        let away = turns.data.join("away");
        std::fs::rename(&at, &away).unwrap();
        let why = turns.replies(&chat).await.unwrap_err();
        assert!(why.contains("is gone, but git still keeps"), "{why}");
        std::fs::remove_dir_all(&away).unwrap();
        run(&turns.repo, &["worktree", "prune"]);
        turns.replies(&chat).await.unwrap();
        turns.remove(&id, true, true).await.unwrap();
    }
}

/// Whoever comes to one just as it goes from its chat: a reply, or a chat that is opened there.
#[tokio::test]
async fn one_somebody_comes_to_as_it_goes_stays_its_chat_s() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    for (reuses, discard) in [(true, false), (true, true), (false, false), (false, true)] {
        turns.reuses(reuses).await;
        let (id, chat) = turns.begins().await;
        let at = PathBuf::from(turns.record(&id).unwrap().at());
        std::fs::write(at.join(".env"), "mine").unwrap();
        if discard {
            std::fs::write(at.join("app/main.txt"), "agreed").unwrap();
        }
        let was = read(at.join("app/main.txt"));
        let file = turns.records().join(format!("{id}.json"));
        for (replies, forgets) in [(true, false), (false, false), (true, true), (false, true)] {
            // One that goes for good says nothing of it before.
            let is_leaving = || turns.record(&id).unwrap().leaving;
            let looking = PathBuf::from(super::super::looking(&at.to_string_lossy()));
            let comes = || is_leaving() || forgets && !reuses && looking.exists();
            // Each step of it is taken here, so that whoever comes does so at just that one.
            let (pool, record) = (turns.pool(), turns.record(&id).unwrap());
            let asked = Removal {
                forget: forgets,
                discard,
                ..FINISHED
            };
            let mut goes = std::pin::pin!(chats::removed(&pool, &file, record, asked));
            let (mut hold, mut has_come) = (None, false);
            let went = loop {
                tokio::select! {
                    biased;
                    went = &mut goes => break went,
                    () = tokio::task::yield_now() => {}
                }
                if !has_come && comes() {
                    has_come = true;
                    match replies {
                        true => hold = Some(turns.makings.works_in("e", &at.to_string_lossy())),
                        false => turns.is_open_in(Some(&at.join("app")), &[]),
                    }
                }
            };
            let what = format!("{reuses} {discard} {replies} {forgets}");
            assert!(has_come && went.is_err(), "{what}: {went:?}");
            assert_eq!(hold.is_some(), replies);
            assert_eq!(read(at.join(".env")).as_deref(), Some("mine"), "{what}");
            assert_eq!(read(at.join("app/main.txt")), was, "{what}");
            let now = run(&at, &["branch", "--show-current"]);
            assert_eq!(now, chat.own.branch, "{what}");
            let record = turns.record(&id).unwrap();
            assert!(!record.leaving && !record.ending && record.at() == at.to_string_lossy());
            drop(hold);
            turns.is_open_in(None, &[]);
        }
        turns.remove(&id, discard, true).await.unwrap();
        assert!(turns.record(&id).is_none());
    }
}

/// Whoever writes something there as it goes, at whatever moment, finds it there, or cannot write it any more.
#[tokio::test]
async fn nothing_that_is_written_as_one_goes_is_lost() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let mut took = [Duration::ZERO; 2];
    for (reuses, forget) in [(true, false), (true, true), (false, false), (false, true)] {
        turns.reuses(reuses).await;
        for moment in 0..8 {
            let (id, _) = turns.begins().await;
            let at = PathBuf::from(turns.record(&id).unwrap().at());
            std::fs::write(at.join("draft.txt"), "agreed").unwrap();
            let told = Told::of(&turns.record(&id).unwrap()).await;
            let asked = Removal {
                discard: true,
                told: Some(told.unwrap()),
                forget,
                is_patient: true,
                by_itself: false,
            };
            // About as long as the one before took, in so many parts, and into the chat's own folder as well.
            let waits = took[usize::from(reuses)] * moment / 5;
            let own = PathBuf::from(turns.record(&id).unwrap().root);
            let late = [at.join("app/late.txt"), own.join("late.txt")][moment as usize % 2].clone();
            let writes = async {
                tokio::time::sleep(waits).await;
                std::fs::write(&late, "late").is_ok()
            };
            let begun = Instant::now();
            let (went, has_written) = tokio::join!(turns.removes(&id, asked), writes);
            took[usize::from(reuses)] = begun.elapsed();
            let what = format!("{reuses} {forget} {moment}: {went:?} {has_written}");
            assert_eq!(read(&late).is_some(), has_written, "{what}");
            // What its user agreed to lose is there as well, unless the late one came once all of it was over.
            let is_there = at.join("draft.txt").exists();
            assert_eq!(is_there, went.is_err(), "{what}");
            if has_written {
                std::fs::remove_file(&late).unwrap();
            }
            if turns.record(&id).is_some() {
                turns.remove(&id, true, true).await.unwrap();
            }
        }
    }
}

/// Git tells nothing of a file that lies where a submodule is to go.
#[tokio::test]
async fn half_of_one_with_something_in_the_place_of_a_submodule_is_somebody_s() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let _brings = submodule(&turns);
    turns.reuses(false).await;
    let (id, chat) = turns.begins().await;
    let at = PathBuf::from(&chat.at.path);
    let half = turns.but(&id, |own| {
        (own.removed, own.making, own.mark) = (true, true, None)
    });
    let file = turns.records().join(format!("{id}.json"));
    chats::save(&file, &half).unwrap();
    let kept = marks::kept(&at).unwrap();
    std::fs::write(kept.join("locked"), "initializing").unwrap();
    for file in [
        kept.join("index"),
        at.join(".env"),
        at.join("CMakeLists.txt"),
    ] {
        std::fs::remove_file(file).unwrap();
    }
    let theirs = at.join("small/theirs.txt");
    std::fs::write(&theirs, "theirs").unwrap();
    let why = turns.replies(&chat).await.unwrap_err();
    assert!(why.ends_with("holds something else now.") && theirs.exists());
    std::fs::remove_file(&theirs).unwrap();
    turns.replies(&chat).await.unwrap();
    assert_eq!(run(&at, &["status", "--porcelain"]), "");
}

/// A reply gets there by a link of its user's as it is given back.
#[tokio::test]
async fn one_a_reply_gets_to_as_it_is_given_back_stays_whole() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, chat) = turns.begins().await;
    let (at, own) = (turns.at(&id), PathBuf::from(&chat.at.path));
    std::fs::create_dir_all(at.join("notes")).unwrap();
    std::fs::write(at.join("notes/a.md"), "mine").unwrap();
    let file = turns.records().join(format!("{id}.json"));
    let leads = || std::fs::symlink_metadata(&own).is_ok_and(|own| own.is_symlink());
    let aside = PathBuf::from(super::super::looking(&at.to_string_lossy()));
    let is_leaving = || turns.record(&id).unwrap().leaving;
    let is_aside = || is_leaving() && aside.exists();
    // As it was looked whether anybody is there, and as it lies aside for that to be looked at once more.
    let comes: [&dyn Fn() -> bool; 2] = [&is_leaving, &is_aside];
    for comes in comes {
        let (mut record, pool) = (turns.record(&id).unwrap(), turns.pool());
        let mut back = std::pin::pin!(pool.takes_back(&file, &mut record, FINISHED));
        let mut hold = None;
        let given = loop {
            tokio::select! {
                biased;
                given = &mut back => break given,
                () = tokio::task::yield_now() => {}
            }
            if hold.is_none() && comes() {
                hold = Some(turns.makings.works_in("e", &at.to_string_lossy()));
            }
            // Nothing is taken from under one that came first.
            assert!(leads() || hold.is_none());
        };
        assert!(hold.is_some());
        assert_eq!(given, Err(chats::REPLIES.into()));
        assert_eq!(read(at.join("notes/a.md")).as_deref(), Some("mine"));
        assert!(is_link(&Place::Here, &chat.at.path).await);
        assert_eq!(run(&at, &["branch", "--show-current"]), chat.own.branch);
        assert!(!turns.record(&id).unwrap().leaving);
    }
    turns.closes(&id).await.unwrap();
}

/// The same of one with a submodule, which nothing brings back once it went.
#[tokio::test]
async fn one_a_reply_gets_to_as_its_submodule_goes_stays_its_chat_s() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let brings = submodule(&turns);
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    run(&at, &brings);
    let file = turns.records().join(format!("{id}.json"));
    let asked = Removal {
        by_itself: false,
        ..FINISHED
    };
    let (mut record, pool) = (turns.record(&id).unwrap(), turns.pool());
    let mut back = std::pin::pin!(pool.takes_back(&file, &mut record, asked));
    let aside = PathBuf::from(super::super::looking(&at.to_string_lossy()));
    let mut hold = None;
    let given = loop {
        tokio::select! {
            biased;
            given = &mut back => break given,
            () = tokio::task::yield_now() => {}
        }
        if hold.is_none() && turns.record(&id).unwrap().leaving && aside.exists() {
            hold = Some(turns.makings.works_in("e", &at.to_string_lossy()));
        }
    };
    assert!(hold.is_some());
    assert_eq!(given, Err(chats::REPLIES.into()));
    assert_eq!(run(&at, &["branch", "--show-current"]), chat.own.branch);
    assert!(turns.at(&id) == at && is_link(&Place::Here, &chat.at.path).await);
    let small = at.join("small");
    assert!(small.join("draft").exists() && small.join(".git").exists());
    drop(hold);
    // Another worktree that has it keeps it.
    let (other, _) = turns.begins().await;
    let there = turns.at(&other);
    run(&there, &brings);
    turns.closes(&id).await.unwrap();
    assert_eq!(run(&at, &["branch", "--show-current"]), "");
    assert!(small.is_dir() && !small.join("draft").exists());
    assert_eq!(run(&at, &["status", "--porcelain"]), "");
    let tells = run(&there, &["submodule", "status"]);
    assert!(
        tells.starts_with(|own: char| own.is_ascii_hexdigit()),
        "{tells}"
    );
}

/// Its user chose the folder of the worktree for another chat by hand, which whoever removes this one does not hear of.
#[tokio::test]
async fn one_another_chat_works_in_does_not_go_with_its_own() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    for reuses in [true, false] {
        turns.reuses(reuses).await;
        let (id, chat) = turns.begins().await;
        let own = PathBuf::from(&chat.at.path);
        let at = PathBuf::from(turns.record(&id).unwrap().at());
        let (app, elsewhere) = (at.join("app"), turns.data.join("elsewhere"));
        // Its first reply runs before it is saved.
        let hold = turns.makings.works_in("e", &at.to_string_lossy());
        let refused = turns.remove(&id, true, false).await;
        assert_eq!(refused, Err(chats::REPLIES.into()));
        assert_eq!(run(&at, &["branch", "--show-current"]), chat.own.branch);
        drop(hold);
        for forgets in [false, true] {
            turns.is_open_in(Some(&elsewhere), &[&app]);
            // Also where nobody can tell of a third one where it works.
            turns.open.lock().unwrap().is_whole = !forgets;
            let refused = turns.remove(&id, true, forgets).await;
            assert_eq!(refused, Err("Another chat works in it.".into()));
            assert_eq!(run(&at, &["branch", "--show-current"]), chat.own.branch);
            // Nor does its own folder tell that one has it. A fork, which was given the same, was asked about.
            turns.is_open_in(Some(&own), &[&own, &at]);
            let refused = turns.remove(&id, true, forgets).await;
            assert_eq!(refused, Err("Another chat works in it.".into()));
            turns.has_it(&id);
            turns.remove(&id, true, forgets).await.unwrap();
            if !forgets {
                turns.is_open_in(None, &[]);
                turns.replies(&chat).await.unwrap();
                assert_eq!(turns.record(&id).unwrap().at(), at.to_string_lossy());
            }
        }
        assert!(turns.record(&id).is_none());
        turns.is_open_in(None, &[]);
        turns.open.lock().unwrap().is_whole = true;
    }
}

/// Links lead from one worktree into another, also while that lies aside for a moment.
#[tokio::test]
async fn whoever_links_lead_to_one_works_there_too() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let (second, chat) = turns.begins().await;
    let (at, other) = (turns.at(&first), turns.at(&second));
    let (tools, app) = (other.join("tools"), at.join("app"));
    if crate::linking::make_link(&app, &tools, true).is_err() {
        return;
    }
    let named = |path: &Path| path.to_string_lossy().into_owned();
    let finds = async |chat: &str, path: &Path| {
        let asked = vec![(chat.to_owned(), named(path))];
        let found = super::super::guests::finds(&turns.data, (&Place::Here, "e"), asked);
        let found = found.await.unwrap().remove(chat).unwrap().unwrap();
        let found = found.into_iter().map(|own| (own.root, own.path));
        found.collect::<Vec<_>>()
    };
    let both = [(named(&other), named(&tools)), (named(&at), named(&app))];
    assert_eq!(finds("guest", &tools).await, both);
    let aside = super::super::looking(&named(&at));
    std::fs::rename(&at, &aside).unwrap();
    assert_eq!(finds("guest", &tools).await, both);
    std::fs::rename(&aside, &at).unwrap();
    // The worktree is that chat's own, by either of its names, and the other one is not.
    let own = Path::new(&chat.at.path).join("tools");
    for path in [&own, &tools] {
        assert_eq!(finds(&second, path).await, both[1..]);
    }
    // Windows has a second way to write each.
    if cfg!(windows) {
        for (path, there) in [(&tools, &both[..]), (&app, &both[1..])] {
            let long = PathBuf::from(format!(r"\\?\{}", named(path)));
            let found = finds("guest", &long).await;
            assert!(found
                .iter()
                .map(|own| &own.0)
                .eq(there.iter().map(|own| &own.0)));
        }
    }
    // One only passes through it, on the way to somewhere else.
    let (current, library) = (turns.data.join("current"), turns.data.join("library"));
    std::fs::create_dir_all(&library).unwrap();
    std::fs::create_dir_all(at.join("build")).unwrap();
    crate::linking::make_link(&at, &current, true).unwrap();
    crate::linking::make_link(&library, &at.join("build/sdk"), true).unwrap();
    let lib = |from: &Path| from.join("build").join("sdk").join("lib");
    let (passes, path) = ([(named(&at), named(&lib(&at)))], lib(&current));
    assert_eq!(finds("guest", &path).await, passes);
    std::fs::create_dir_all(library.join("lib")).unwrap();
    assert_eq!(finds("guest", &path).await, passes);
    // Links that lead to each other in a circle lead nowhere, which nobody can tell.
    let (one, two) = (turns.data.join("one"), turns.data.join("two"));
    std::fs::create_dir(&two).unwrap();
    crate::linking::make_link(&two, &one, true).unwrap();
    std::fs::remove_dir(&two).unwrap();
    crate::linking::make_link(&one, &two, true).unwrap();
    let asked = vec![("guest".to_owned(), named(&one))];
    let found = super::super::guests::finds(&turns.data, (&Place::Here, "e"), asked).await;
    assert_eq!(found.unwrap()["guest"], None);
}

/// Which checkout stands somewhere, and that this cannot be told while the disk its repository is on is away.
#[tokio::test]
async fn a_worktree_says_whose_it_is() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    let (root, own) = (at.to_string_lossy().into_owned(), at.join(".git"));
    let mark = turns.record(&id).unwrap().mark.unwrap();
    let says = async || marks::read(&Place::Here, &root).await;
    assert_eq!(says().await, marks::Says::Mark(mark.clone()));
    // It is put back only as itself.
    let aside = super::super::looking(&root);
    std::fs::rename(&at, &aside).unwrap();
    assert!(!is_left(&Place::Here, &root, Some("another")).await);
    assert!(!at.exists() && is_left(&Place::Here, &root, Some(&mark)).await);
    // Of one without a mark git says where it was.
    std::fs::rename(&at, &aside).unwrap();
    assert!(is_left(&Place::Here, &root, None).await && at.exists());
    let away = turns.data.join("away");
    std::fs::rename(&at, &away).unwrap();
    let another = ["worktree", "add", "-q", "--detach", &aside];
    run(&turns.repo, &another);
    assert!(!is_left(&Place::Here, &root, None).await && Path::new(&aside).exists());
    run(&turns.repo, &["worktree", "remove", &aside]);
    std::fs::rename(&away, &at).unwrap();
    // While nobody can read that, its chat goes on nowhere, and then where it was.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let mut alone = std::fs::File::options();
        let held = alone.read(true).share_mode(0).open(&own).unwrap();
        assert_eq!(says().await, marks::Says::Unread);
        let why = turns.replies(&chat).await.unwrap_err();
        assert!(why.contains("Cannot tell now whose worktree"), "{why}");
        drop(held);
    }
    turns.replies(&chat).await.unwrap();
    assert_eq!(turns.at(&id), at);
    // Nor does anybody take or remove a free one of which that is so.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        turns.closes(&id).await.unwrap();
        let kept = marks::kept(&at).unwrap().join("agent-studio");
        let mut alone = std::fs::File::options();
        let held = alone.read(true).share_mode(0).open(&kept).unwrap();
        let (other, _) = turns.begins().await;
        assert_ne!(turns.at(&other), at);
        for asked in [Asked::No, Asked::This(None)] {
            let removed = turns.pool().removes(&turns.slot(1), asked).await;
            assert_eq!(removed, Err(chats::untold(&root)));
        }
        drop(held);
        turns.replies(&chat).await.unwrap();
        assert_eq!(turns.at(&id), at);
    }
    let was = std::fs::read(&own).unwrap();
    for (writes, told) in [
        (Some("nothing git knows"), marks::Says::Nothing),
        (
            Some("gitdir: ../away/.git/worktrees/1"),
            marks::Says::Unread,
        ),
        (None, marks::Says::Nothing),
    ] {
        match writes {
            Some(writes) => std::fs::write(&own, writes).unwrap(),
            None => std::fs::remove_file(&own).unwrap(),
        }
        assert_eq!(says().await, told, "{writes:?}");
    }
    std::fs::write(&own, &was).unwrap();
    // Git let go of it.
    let kept = marks::kept(&at).unwrap();
    std::fs::remove_file(kept.join("agent-studio")).unwrap();
    assert_eq!(says().await, marks::Says::Nothing);
    std::fs::remove_dir_all(&kept).unwrap();
    assert_eq!(says().await, marks::Says::Nothing);
}

#[tokio::test]
async fn a_project_goes_from_one_way_to_the_other_and_back() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    turns.reuses(false).await;
    let (id, chat) = turns.begins().await;
    let own = PathBuf::from(&chat.at.path);
    // Each chat gets a worktree of its own, in its own folder, as ever.
    assert!(turns.record(&id).unwrap().at.is_none() && own.join(".git").is_file());
    std::fs::create_dir_all(own.join("notes")).unwrap();
    std::fs::write(own.join("notes/a.md"), "mine").unwrap();
    turns.commits(&own, "kept.txt");
    turns.closes(&id).await.unwrap();
    // It went, but for what is the chat's own.
    assert!(!own.join("app").exists() && !own.join(".git").exists());
    assert_eq!(read(own.join("notes/a.md")).unwrap(), "mine");
    let record = turns.record(&id).unwrap();
    assert!(record.removed && record.left && !record.leaving);

    // Its next message finds the project's chats with worktrees by turns.
    turns.reuses(true).await;
    turns.replies(&chat).await.unwrap();
    let at = turns.at(&id);
    assert!(is_link(&Place::Here, &chat.at.path).await);
    assert_eq!(read(at.join("notes/a.md")).unwrap(), "mine");
    assert_eq!(read(at.join("kept.txt")).unwrap(), "kept.txt\n");
    assert_eq!(turns.names(&chat).unwrap().at, at.to_string_lossy());

    // And back: the one it has stays, and the next one is its own again.
    turns.reuses(false).await;
    turns.replies(&chat).await.unwrap();
    assert_eq!(turns.at(&id), at);
    turns.closes(&id).await.unwrap();
    turns.replies(&chat).await.unwrap();
    assert!(turns.record(&id).unwrap().at.is_none());
    assert!(own.join(".git").is_file() && !is_link(&Place::Here, &chat.at.path).await);
    assert_eq!(read(own.join("notes/a.md")).unwrap(), "mine");
    assert_eq!(read(own.join("kept.txt")).unwrap(), "kept.txt\n");
    assert!(!Path::new(&format!("{}.own", chat.at.path)).exists());
    // It has a folder of one name again, and calls that name the one it had before are refused as ever.
    let names = turns.names(&chat).unwrap();
    assert_eq!((&names.own, &names.at), (&chat.at.path, &chat.at.path));
    let old = serde_json::json!({"file_path": at.join("app/main.txt")});
    assert!(names.refuses(&old, None).unwrap().contains(&chat.at.path));
}

/// A chat whose worktree was never one of these has a folder of one name, of which there is nothing to tell.
#[tokio::test]
async fn a_chat_that_never_had_one_has_no_names() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    turns.reuses(false).await;
    let (_, chat) = turns.begins().await;
    assert!(turns.names(&chat).is_none());
}

/// What somebody else keeps beside the folder of a chat is theirs, though the app gives folders of its own such names.
#[tokio::test]
async fn folders_beside_a_chat_s_that_the_app_did_not_make_stay() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    for reuses in [true, false] {
        turns.reuses(reuses).await;
        let (id, chat) = turns.begins().await;
        let beside = ["aside", "own"].map(|name| PathBuf::from(format!("{}.{name}", chat.at.path)));
        for folder in &beside {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("theirs.txt"), "theirs").unwrap();
        }
        // The chat's own note differs from one that comes to be committed in its place.
        let at = Path::new(&chat.at.path);
        std::fs::create_dir_all(at.join("notes")).unwrap();
        std::fs::write(at.join("notes/a.md"), "mine").unwrap();
        turns.closes(&id).await.unwrap();
        run(&turns.repo, &["switch", "-q", "-C", &chat.own.branch]);
        std::fs::create_dir_all(turns.repo.join("notes")).unwrap();
        std::fs::write(turns.repo.join("notes/a.md"), "theirs").unwrap();
        run(&turns.repo, &["add", "-f", "notes/a.md"]);
        run(
            &turns.repo,
            &["commit", "-q", "-m", "a note", "--", "notes/a.md"],
        );
        run(&turns.repo, &["switch", "-q", "main"]);
        turns.replies(&chat).await.unwrap();
        assert_eq!(read(at.join("notes/a.md")).unwrap(), "theirs");
        let aside = turns.record(&id).unwrap().aside.unwrap();
        assert!(aside.ends_with(".aside-2"), "{aside}");
        assert_eq!(read(Path::new(&aside).join("notes/a.md")).unwrap(), "mine");
        turns.remove(&id, true, true).await.unwrap();
        assert!(!Path::new(&aside).exists() && turns.record(&id).is_none());
        for folder in &beside {
            assert_eq!(read(folder.join("theirs.txt")).unwrap(), "theirs");
        }
    }
}

#[tokio::test]
async fn a_chat_comes_back_to_where_its_work_ended() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    turns.commits(&at, "first.txt");
    // Its work was merged, and its branch goes with the worktree.
    run(&turns.repo, &["stash", "-q", "--include-untracked"]);
    run(&turns.repo, &["merge", "-q", "--ff-only", &chat.own.branch]);
    let tip = run(&at, &["rev-parse", "HEAD"]);
    turns.closes(&id).await.unwrap();
    assert_eq!(turns.branches(), "");
    turns.replies(&chat).await.unwrap();
    assert_eq!(run(&turns.at(&id), &["rev-parse", "HEAD"]), tip);
    assert_eq!(
        run(&turns.at(&id), &["branch", "--show-current"]),
        chat.own.branch
    );

    // It had gone on on another branch, on which it is again.
    run(&turns.at(&id), &["switch", "-q", "-c", "topic"]);
    turns.commits(&turns.at(&id), "second.txt");
    turns.closes(&id).await.unwrap();
    turns.replies(&chat).await.unwrap();
    assert_eq!(run(&turns.at(&id), &["branch", "--show-current"]), "topic");
    assert!(turns.at(&id).join("second.txt").exists());
}

#[tokio::test]
async fn free_ones_make_room_for_a_new_one() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (first, _) = turns.begins().await;
    let (second, _) = turns.begins().await;
    let kept = turns.at(&second);
    for id in [&first, &second] {
        turns.closes(id).await.unwrap();
    }
    let keeps = |own: &mut Slot| own.kept = true;
    change(&turns.makings, &turns.data, &turns.slot_id(2), keeps).unwrap();
    // The disk of a test never gets any freer, so all but the one its user keeps go.
    let _disk = room::Disk::with(1, &turns.base);
    assert!(!turns.pool().makes_room(4096, &turns.base).await);
    assert!(turns.numbers() == [Some(2)] && kept.exists());
    // A chat still takes what is there, though nothing new fits.
    let frees = |own: &mut Slot| own.kept = false;
    change(&turns.makings, &turns.data, &turns.slot_id(2), frees).unwrap();
    let (third, _) = turns.begins().await;
    assert_eq!(turns.at(&third), kept);
    let id = id();
    let chat = turns.chat(&id, &turns.repo, Some("main")).await;
    let why = turns.replies(&chat).await.unwrap_err();
    assert!(why.contains("This worktree needs"), "{why}");
    assert!(turns.record(&id).is_none() && turns.numbers() == [Some(2)]);
}

#[tokio::test]
async fn a_branch_is_told_by_the_folder_of_its_chat() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, chat) = turns.begins().await;
    let record = turns.record(&id).unwrap();
    let own = branches::Own {
        root: record.root.clone(),
        at: record.at.clone(),
        branches: Vec::new(),
        is_busy: false,
    };
    let folder = turns.repo.to_string_lossy().into_owned();
    let listed = branches::list(&Place::Here, &folder, &[own]).await.unwrap();
    let branch = listed
        .branches
        .iter()
        .find(|own| own.name == chat.own.branch)
        .unwrap();
    assert!(Place::Here.is_same(branch.worktree.as_ref().unwrap(), &chat.at.path));
}

#[tokio::test]
async fn nothing_is_removed_through_the_folder_of_a_chat() {
    let Some(turns) = Turns::new().await else {
        return;
    };
    let (id, chat) = turns.begins().await;
    let at = turns.at(&id);
    // Even where all that is known of it is that folder, as an earlier release leaves the record.
    let file = turns.records().join(format!("{id}.json"));
    let forgot = turns.but(&id, |own| own.at = None);
    chats::save(&file, &forgot).unwrap();
    assert!(take_away(&Place::Here, &turns.base, &chat.at.path).await);
    assert!(std::fs::symlink_metadata(&chat.at.path).is_err());
    assert!(at.join("app/main.txt").exists());
    lead(&Place::Here, &chat.at.path, &at.to_string_lossy())
        .await
        .unwrap();
    forget_worktree(&Place::Here, &turns.repository(), &chat.at.path).await;
    assert!(at.join("app/main.txt").exists());
    turns.remove(&id, true, true).await.unwrap();
    assert!(at.join("app/main.txt").exists());
    // It is on a branch, and free all the same: nothing of it is only there but what git ignores.
    let (next, _) = turns.begins().await;
    assert_ne!(turns.at(&next), at);
    std::fs::remove_file(at.join(".env")).unwrap();
    let (last, _) = turns.begins().await;
    assert_eq!(turns.at(&last), at);
}

/// The same in a distribution, through wsl.exe, `ln` and the fixed scripts. Run with
/// AGENT_STUDIO_TEST_WSL=<distribution> and `--ignored`; everything it makes is under /tmp.
#[tokio::test]
#[ignore = "needs a WSL distribution named by AGENT_STUDIO_TEST_WSL"]
async fn wsl_chats_have_worktrees_by_turns_as_well() {
    let Ok(distribution) = std::env::var("AGENT_STUDIO_TEST_WSL") else {
        return;
    };
    let shell = |script: String| {
        let mut command = std::process::Command::new("wsl.exe");
        command.args([
            "--distribution",
            &distribution,
            "--exec",
            "bash",
            "-c",
            &script,
        ]);
        let output = command.output().unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{script}: {error}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let place = Place::Wsl(distribution.clone());
    let top = format!("/tmp/agent-studio-slots-{}", uuid::Uuid::new_v4().simple());
    // One on a disk that would have its folder there may be there again tomorrow.
    for (own, is_told) in [("/mnt/none/trees/1", false), (&*format!("{top}/1"), true)] {
        assert_eq!(super::super::is_gone(&place, own).await, is_told, "{own}");
    }
    let (repo, base) = (
        format!("{top}/repo"),
        format!("{top}/.local/share/studio/worktrees"),
    );
    shell(format!("set -e; mkdir -p {repo} && cd {repo} && git init -q -b main && git config user.email t@localhost && git config user.name T && printf 'one\\n' > a.txt && printf 'build/\\nnotes/\\n' > .gitignore && touch CMakeLists.txt && git add -A && git commit -qm first"));
    let data = tempfile::tempdir().unwrap();
    let records = data.path().join("chat-worktrees");
    let makings = Makings::default();
    let choice = Choice {
        projects: vec![Project {
            environment_id: "e".into(),
            repository: format!("{repo}/.git"),
        }],
        ..Choice::default()
    };
    choice.save(data.path()).unwrap();
    let pool = Pool {
        makings: &makings,
        records: &records,
        place: &place,
        base: &base,
        open: &(Arc::new(|| {
            let (works, is_whole) = (Vec::new(), true);
            std::future::ready(Open { works, is_whole }).boxed()
        }) as Asks),
    };
    let begins = async || {
        let id = id();
        let own =
            super::super::chats::tests::chat(&place, &base, &id, repo.clone(), Some("main")).await;
        let at = chats::records_of(&records, &id);
        chats::begins_for_test(&pool, &own.at, own.own)
            .await
            .unwrap();
        (at, own.at.path)
    };
    let record = |file: &Path| chats::read(file).unwrap().unwrap();
    let (first, own) = begins().await;
    let at = record(&first).at.unwrap();
    assert_eq!(at, format!("{base}/repo/1"));
    assert_eq!(shell(format!("readlink {own}")), at);
    shell(format!(
        "cd {own} && mkdir build notes && printf built > build/a && printf mine > notes/a"
    ));
    // A program works in it, and one looks at it from a folder within.
    // A program that says who it is once it is at work, by which it is ended, and nothing else.
    let begins_one = |says: &str, folder: &str, script: &str, args: &[&str]| {
        let says = format!("{top}/{says}");
        let works = std::process::Command::new("wsl.exe")
            .args(["--distribution", &distribution, "--cd", folder, "--exec"])
            .args(["sh", "-c", script, "sh", &says])
            .args(args)
            .spawn()
            .unwrap();
        shell(format!(
            "for i in $(seq 600); do [ -s {says} ] && exit 0; sleep 0.1; done; exit 1"
        ));
        (works, says)
    };
    let ends_one = |(mut works, says): (std::process::Child, String)| {
        shell(format!("kill $(cat {says})"));
        let _ = works.wait();
    };
    const RESTS: &str = r#"echo $$ > "$1.new"; mv "$1.new" "$1"; exec sleep 600"#;
    let works = begins_one("works", &format!("{at}/build"), RESTS, &[]);
    let mut given = record(&first);
    let refused = pool.takes_back(&first, &mut given, FINISHED).await;
    assert_eq!(refused, Err(chats::still_used(&at)));
    assert_eq!(shell(format!("readlink {own}")), at);
    ends_one(works);
    let mut given = record(&first);
    pool.takes_back(&first, &mut given, FINISHED).await.unwrap();
    assert_eq!(
        shell(format!("cat {own}/notes/a {at}/build/a; ls {own} | wc -l")),
        "minebuilt1"
    );
    // What somebody puts among its own files is told from these there too.
    shell(format!(
        "echo theirs > {own}/bill && mkdir {own}/.git && echo ref > {own}/.git/HEAD"
    ));
    let whose = (&*given.repository, &*chats::begins(&place, &given).await);
    let others = super::super::seen::others(&place, whose, &own)
        .await
        .unwrap();
    let others: Vec<_> = others
        .iter()
        .map(|(name, _)| String::from_utf8_lossy(name))
        .collect();
    assert_eq!(others, [".git/HEAD", "bill"]);
    shell(format!("rm -r {own}/bill {own}/.git"));
    let (second, _) = begins().await;
    assert_eq!(record(&second).at.unwrap(), at);
    assert_eq!(
        shell(format!(
            "cat {at}/build/a; ls {at}/notes 2>/dev/null | wc -l"
        )),
        "built0"
    );
    // The first one comes back to another.
    let mut again = record(&first);
    pool.take(&first, &mut again).await.unwrap();
    let now = record(&first).at.unwrap();
    assert_eq!(
        (now.as_str(), shell(format!("cat {own}/notes/a"))),
        (&*format!("{base}/repo/2"), "mine".into())
    );
    let names = named(&place, &record(&first)).unwrap();
    assert_eq!(names.before, std::slice::from_ref(&at));
    // Windows reaches it through the chat's own folder too, as a file its reader opens.
    let seen = format!(
        r"\\wsl.localhost\{distribution}{}\a.txt",
        own.replace('/', r"\")
    );
    let reached = crate::folders::reached(Path::new(&seen));
    assert_eq!(read(&reached).as_deref(), Some("one\n"), "{seen}");
    let repository = crate::reservations::named::repository(Path::new(&seen).parent().unwrap());
    assert!(repository.is_some_and(|own| own.ends_with("repo/.git") || own.ends_with(r"repo\.git")));
    let path = crate::folders::windows_path(&distribution, &own)
        .await
        .unwrap();
    assert!(path.ends_with(r"worktrees\repo\2"), "{}", path.display());
    // One that writes there from somewhere else is seen as well.
    shell(format!("mkdir -p {now}/build"));
    let opens = format!(r#"exec 3>>"$2/active.log"; {RESTS}"#);
    let writes = begins_one("writes", "/", &opens, &[&format!("{now}/build")]);
    assert!(is_in_use(&place, &now).await);
    ends_one(writes);
    assert!(!is_in_use(&place, &now).await);
    // So is one that has a file of it in its memory alone.
    const MAPS: &str = "
import ctypes, os, sys, time
own, call = os.open(sys.argv[1], os.O_RDWR), ctypes.CDLL(None).mmap
call.restype, call.argtypes = ctypes.c_void_p, [ctypes.c_void_p, ctypes.c_size_t] + [ctypes.c_int] * 3 + [ctypes.c_long]
assert call(None, 10, 3, 1, own, 0) not in (None, ctypes.c_void_p(-1).value)
os.close(own)
open(sys.argv[2] + '.new', 'w').write(str(os.getpid()))
os.rename(sys.argv[2] + '.new', sys.argv[2])
time.sleep(600)";
    shell(format!("printf 'some bytes' > {now}/build/mapped"));
    let runs = r#"exec python3 -c "$3" "$2" "$1""#;
    let mapped = format!("{now}/build/mapped");
    let maps = begins_one("maps", "/", runs, &[&mapped, MAPS]);
    assert!(is_in_use(&place, &now).await);
    ends_one(maps);
    assert!(!is_in_use(&place, &now).await);
    // Its user may have chosen it for a chat through a link of theirs, and has many others.
    shell(format!("ln -s {at} {top}/alias"));
    let many = (0..900).map(|own| (id(), format!("{top}/{own:0100}")));
    let mut many: Vec<_> = many.collect();
    let (guest, elsewhere) = (id(), id());
    many.push((guest.clone(), format!("{top}/alias/build")));
    many.push((elsewhere, format!("{top}/repo")));
    let finds = async |chats: Vec<(String, String)>| {
        let found = super::super::guests::finds(data.path(), (&place, "e"), chats).await;
        found.unwrap()
    };
    let found = finds(many).await;
    assert_eq!(found.len(), 902);
    let (own, others): (Vec<_>, Vec<_>) = found.iter().partition(|(id, _)| **id == guest);
    assert!(others
        .iter()
        .all(|(_, own)| own.as_ref() == Some(&Vec::new())));
    let there = super::super::guests::Found {
        path: format!("{at}/build"),
        root: at.clone(),
    };
    assert_eq!(own[0].1.as_ref(), Some(&vec![there.clone()]));
    // One only passes through it, on the way to somewhere else.
    shell(format!("mkdir {top}/library && ln -s ../../../../../../../library {at}/build/sdk && ls {at}/build/sdk/ && ln -s {top}/alias/build {top}/again"));
    let found = finds(vec![("guest".into(), format!("{top}/again/sdk/lib"))]).await;
    let passes = super::super::guests::Found {
        path: format!("{at}/build/sdk/lib"),
        root: at.clone(),
    };
    assert_eq!(found["guest"], Some(vec![passes]));
    shell(format!("rm {at}/build/sdk"));
    // Also while it lies aside for a moment, and not where links lead to each other in a circle.
    shell(format!(
        "mv {at} {at}.looking; ln -s {top}/one {top}/two; ln -s {top}/two {top}/one"
    ));
    let found = finds(vec![
        ("guest".into(), format!("{top}/alias/build")),
        ("lost".into(), format!("{top}/one")),
    ]);
    let found = found.await;
    assert_eq!(
        (&found["guest"], &found["lost"]),
        (&Some(vec![there]), &None)
    );
    assert_eq!(marks::read(&place, &at).await, marks::Says::Nothing);
    let mark = record(&second).mark.unwrap();
    assert!(
        !is_left(&place, &at, Some("another")).await && is_left(&place, &at, Some(&mark)).await
    );
    // Its checkout says whose it is, and that this cannot be told while its repository is away.
    assert_eq!(marks::read(&place, &at).await, marks::Says::Mark(mark));
    shell(format!("cp {at}/.git {top}/git; mv {repo} {repo}-away"));
    assert_eq!(marks::read(&place, &at).await, marks::Says::Unread);
    shell(format!("mv {repo}-away {repo}; echo nothing > {at}/.git"));
    assert_eq!(marks::read(&place, &at).await, marks::Says::Nothing);
    shell(format!("cp {top}/git {at}/.git"));
    // One that nobody has goes whole, and what somebody has beside it stays.
    shell(format!(
        "mkdir -p {at}.removing-20261229 {top}/ours && echo mine > {at}.removing-20261229/a && echo built > {top}/ours/a && sleep 0.1"
    ));
    let (ours, later) = (super::super::removing(&at), super::super::removing(&at));
    shell(format!(
        "mv {top}/ours {ours}; sleep 0.1; mkdir {later}; echo late > {later}/a"
    ));
    let mut given = record(&second);
    let gone = Removal {
        forget: true,
        is_patient: true,
        ..FINISHED
    };
    pool.takes_back(&second, &mut given, gone).await.unwrap();
    let (slot, _) = all(data.path())
        .into_iter()
        .find(|(_, own)| own.root == at)
        .unwrap();
    assert_eq!(pool.removes(&slot, Asked::No).await, Ok(Went::Yes));
    assert!(take_away(&place, &base, &at).await);
    assert_eq!(
        shell(format!(
            "cat {at}.removing-20261229/a {later}/a; ls -d {at}.removing-* | wc -l"
        )),
        "mine\nlate\n2"
    );
    shell(format!("rm -r {at}.removing-*"));
    assert_eq!(
        shell(format!(
            "ls {base}/repo; git -C {repo} worktree list | wc -l"
        ))
        .split_whitespace()
        .count(),
        3
    );
    shell(format!("rm -rf {top}"));
}
