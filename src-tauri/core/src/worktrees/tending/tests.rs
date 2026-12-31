use super::super::chats::tests::{id, submodule, Stage};
use super::super::tests::run;
use super::*;
use serde_json::{json, Value};

/// The app with a project whose chats have worktrees by turns, unless it says otherwise.
struct Kept {
    stage: Stage,
    chats: Mutex<Vec<Value>>,
}

impl std::ops::Deref for Kept {
    type Target = Stage;
    fn deref(&self) -> &Stage {
        &self.stage
    }
}

fn ago(milliseconds: u64) -> String {
    let at = std::time::SystemTime::now() - Duration::from_millis(milliseconds);
    chrono::DateTime::<chrono::Utc>::from(at).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

impl Kept {
    async fn new(reuses: bool) -> Option<Self> {
        let stage = Stage::new()?;
        slots::tests::builds(&stage.test.repo);
        let kept = Self {
            stage,
            chats: Mutex::default(),
        };
        // Nothing depends on how full the disk of whoever runs the tests is.
        kept.asks_for(json!({"op": "limits", "keepFree": 0, "days": 3}))
            .await;
        kept.reuses(reuses).await;
        Some(kept)
    }

    fn app(&self) -> &App {
        &self.theater.app
    }

    async fn tries(&self, request: Value) -> Result<Value, String> {
        manage(self.app().clone(), serde_json::from_value(request).unwrap()).await
    }

    async fn asks_for(&self, request: Value) -> Value {
        self.tries(request).await.unwrap()
    }

    fn repository(&self) -> String {
        let asked = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        run(&self.test.repo, &asked)
    }

    async fn reuses(&self, on: bool) {
        let (environment, repository) = (&self.theater.computer, self.repository());
        self.asks_for(json!({
            "op": "reuse", "environmentId": environment, "repository": repository, "on": on,
        }))
        .await;
    }

    /// A chat in a worktree that sent its first message, saved with what is `beside`.
    async fn begins(&self, beside: Value) -> String {
        self.begins_as(id(), beside).await
    }

    async fn begins_as(&self, id: String, beside: Value) -> String {
        let (path, own) = self.chat(&id).await;
        let mut chat = json!({
            "id": id, "title": "Fix the login", "settings": {"provider": "claude", "model": ""},
            "createdAt": ago(1000), "updatedAt": ago(0), "location": self.at(&path),
            "worktree": own, "messages": [],
        });
        for (name, value) in beside.as_object().unwrap() {
            chat[name] = value.clone();
        }
        self.chats.lock().unwrap().push(chat);
        self.saves_all();
        let made = self.replies(&id, &path, own).unwrap();
        made.await.unwrap().unwrap();
        id
    }

    fn saves_all(&self) {
        self.theater.save(&self.chats.lock().unwrap(), |_| {});
    }

    fn changes(&self, id: &str, name: &str, value: Value) {
        let mut chats = self.chats.lock().unwrap();
        chats.iter_mut().find(|chat| chat["id"] == id).unwrap()[name] = value;
        drop(chats);
        self.saves_all();
    }

    /// Its user moves it to History, `before` milliseconds ago.
    fn closes(&self, id: &str, before: u64) {
        self.changes(id, "updatedAt", json!(ago(before)));
        self.changes(id, "archived", json!(true));
    }

    fn record(&self, id: &str) -> Record {
        let file = self.records().join(format!("{id}.json"));
        chats::read(&file).unwrap().unwrap()
    }

    /// Where its CLI works.
    fn works_in(&self, id: &str) -> PathBuf {
        self.record(id).at().into()
    }

    fn slots(&self) -> Vec<(PathBuf, Slot)> {
        slots::all(self.records().parent().unwrap())
    }

    fn free(&self) -> usize {
        let records = chats::all(&self.records());
        let slots = self.slots();
        let free = slots
            .iter()
            .filter(|(_, own)| slots::holder(&records, own).is_none());
        free.count()
    }

    /// Its next reply.
    async fn goes_on(&self, id: &str) -> crate::worktrees::Ready {
        self.changes(id, "archived", json!(false));
        let path = self.record(id).root;
        let made = self.replies(id, &path, Value::Null).unwrap();
        made.await.unwrap().unwrap()
    }

    /// A chat of this folder that its user chose by hand.
    fn by_hand(&self, folder: &Path) -> String {
        let id = id();
        self.chats.lock().unwrap().push(json!({
            "id": id, "title": "By hand", "settings": {"provider": "claude", "model": ""},
            "createdAt": ago(1000), "updatedAt": ago(0),
            "location": self.at(&folder.to_string_lossy()), "messages": [],
        }));
        self.saves_all();
        id
    }

    fn slot_id(&self, number: u32) -> String {
        let mut slots = self.slots().into_iter();
        let found = slots.find(|(_, own)| own.number() == Some(number));
        id_of(&found.expect("it is there").0).unwrap()
    }

    /// A remote of the project that has all it has.
    fn remote(&self) {
        let remote = self.test.data.join("remote.git");
        std::fs::create_dir_all(&remote).unwrap();
        run(&remote, &["init", "-q", "--bare", "-b", "main"]);
        let repo = &self.test.repo;
        run(
            repo,
            &["remote", "add", "origin", &remote.to_string_lossy()],
        );
        run(repo, &["push", "-q", "-u", "origin", "main"]);
    }

    fn commits(&self, at: &Path, file: &str) {
        std::fs::write(at.join(file), file).unwrap();
        run(at, &["add", "-A"]);
        run(at, &["commit", "-q", "-m", file]);
    }

    /// What is told once all of it was read.
    async fn told(&self) -> Value {
        self.asks_for(json!({"op": "look"})).await;
        for _ in 0..3000 {
            if !self.is_reading() {
                return self.asks_for(json!({"op": "look"})).await;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("it is read for good");
    }

    /// The file of the chat `id` is gone for a while, until what this answers is written again.
    fn misses(&self, id: &str) -> (PathBuf, Vec<u8>) {
        let list = self.records().with_file_name("workspace.json");
        let whole = std::fs::read(&list).unwrap();
        let mut lists: Value = serde_json::from_slice(&whole).unwrap();
        let chats = lists["chats"].as_array_mut().unwrap();
        let of = chats.iter().position(|own| own["id"] == id).unwrap();
        let missing = json!([chats.remove(of)]);
        let (saves, chats, rest) = (&lists["saves"], &lists["chats"], &lists["rest"]);
        // As the app writes one, by which it knows a list.
        let gone = format!(
            r#"{{"version":4,"saves":{saves},"chats":{chats},"missing":{missing},"rest":{rest}}}"#
        );
        std::fs::write(&list, gone).unwrap();
        (list, whole)
    }

    /// Where the chat `id` is noted as a guest.
    fn guest(&self, id: &str) -> Option<String> {
        let noted = guests::read(self.records().parent().unwrap());
        noted.get(id)?.as_ref().map(|own| own.paths[0].clone())
    }

    /// What is known of them was read a while ago.
    fn ages(&self) {
        let tending = self.app().state::<Tending>();
        let mut known = tending.known();
        known.values_mut().for_each(|own| own.at -= 40_000);
    }

    fn is_reading(&self) -> bool {
        self.app().state::<Tending>().looks.try_lock().is_err()
    }

    /// What a window tells of as finished, by what it names each.
    async fn finished(&self) -> Vec<Value> {
        let told = self.told().await;
        let mut named = Vec::new();
        for project in told["projects"].as_array().unwrap() {
            for tree in project["worktrees"].as_array().unwrap() {
                let mut ids = [&tree["id"], &tree["slot"]].into_iter();
                let id = ids.find(|id| !id.is_null());
                named.extend(id.filter(|_| tree["goes"] == true).cloned());
            }
        }
        named
    }

    /// Its user cleans up.
    async fn cleans(&self) -> Value {
        let named = self.finished().await;
        self.asks_for(json!({"op": "clean", "worktrees": named}))
            .await
    }
}

#[tokio::test]
async fn a_closed_chat_whose_work_is_safe_gives_its_worktree_back() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    kept.remote();
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    // One that is in use keeps it, whatever it holds.
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    // So does a closed one with a file nobody committed, and with a commit nobody pushed.
    std::fs::write(at.join("new.txt"), "new").unwrap();
    kept.closes(&id, 0);
    tend(kept.app()).await;
    assert_eq!(
        (kept.free(), read(at.join("new.txt")).as_deref()),
        (0, Some("new"))
    );
    kept.commits(&at, "new.txt");
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    // Its user keeps it, though all is safe.
    run(&at, &["push", "-q", "origin", "HEAD:main"]);
    let keeps = |on: bool| chats::Request::Keep {
        id: id.clone(),
        kept: on,
    };
    kept.asks(keeps(true)).await.unwrap();
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    let about = kept
        .asks(chats::Request::Own { id: id.clone() })
        .await
        .unwrap();
    assert_eq!(about, json!({"kept": true, "goes": true, "number": 1}));
    kept.asks(keeps(false)).await.unwrap();
    // A reply of it runs.
    let path = kept.record(&id).root;
    let request = kept.request(&id, &path, Value::Null);
    let hold = crate::worktrees::hold(kept.app(), &request).unwrap();
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    drop(hold);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
    assert!(at.join("new.txt").exists() && !Path::new(&path).exists());
    // Its chat comes back to it as it was.
    kept.changes(&id, "archived", json!(false));
    kept.replies(&id, &path, Value::Null)
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert_eq!((kept.works_in(&id), kept.free()), (at.clone(), 0));
    assert_eq!(read(at.join("new.txt")).as_deref(), Some("new.txt"));
}

/// Its work was pushed, and its remote made one commit of it and let go of the branch. What was committed there since is
/// only here.
#[tokio::test]
async fn a_branch_whose_remote_is_gone_is_done_once_its_work_was_merged() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    kept.remote();
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    let branch = kept.record(&id).branch;
    kept.commits(&at, "one.txt");
    kept.commits(&at, "two.txt");
    run(&at, &["push", "-q", "-u", "origin", &branch]);
    run(&at, &["push", "-q", "origin", "--delete", &branch]);
    let follows = [
        "for-each-ref",
        "--format=%(upstream:track)",
        &format!("refs/heads/{branch}"),
    ];
    assert_eq!(run(&at, &follows), "[gone]");
    kept.closes(&id, 0);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0, "nobody merged it");
    // As a merge on the remote does that makes one commit of all.
    let repo = &kept.test.repo;
    run(repo, &["stash", "-q", "--include-untracked"]);
    run(repo, &["merge", "-q", "--squash", &branch]);
    run(repo, &["commit", "-q", "-m", "both"]);
    kept.commits(repo, "of-another.txt");
    run(repo, &["push", "-q", "origin", "main"]);
    kept.commits(&at, "three.txt");
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0, "the last one was never pushed");
    run(&at, &["reset", "-q", "--hard", "HEAD~"]);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
    // Its branch stays, and the chat goes on there.
    let ready = kept.goes_on(&id).await;
    assert!(ready.note.unwrap().contains(&branch));
    assert!(kept.works_in(&id).join("two.txt").exists());
}

/// Whoever is not named then may be there all the same, as one is whose file a virus scanner took for a while.
#[tokio::test]
async fn a_list_that_cannot_be_read_makes_nobody_deleted() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    std::fs::create_dir_all(at.join("notes")).unwrap();
    std::fs::write(at.join("notes/mine.md"), "mine").unwrap();
    let file = kept.records().join(format!("{id}.json"));
    let long_ago = || {
        let file = std::fs::File::options().write(true).open(&file).unwrap();
        let before = std::time::SystemTime::now() - Duration::from_secs(7200);
        file.set_modified(before).unwrap();
    };
    let list = kept.records().with_file_name("workspace.json");
    let whole: Value = serde_json::from_slice(&std::fs::read(&list).unwrap()).unwrap();
    // As the app writes one, by which it knows a list.
    let lists = |chats: Value, missing: Value| {
        let (saves, rest) = (&whole["saves"], &whole["rest"]);
        format!(
            r#"{{"version":4,"saves":{saves},"chats":{chats},"missing":{missing},"rest":{rest}}}"#
        )
    };
    let gone = lists(json!([]), whole["chats"].clone());
    for said in ["{".into(), String::new(), gone] {
        std::fs::write(&list, &said).unwrap();
        long_ago();
        tend(kept.app()).await;
        let clean = json!({"op": "clean", "worktrees": [id]});
        let _ = kept.tries(clean).await;
        assert!(file.exists() && kept.free() == 0, "{said}");
        assert_eq!(read(at.join("notes/mine.md")).as_deref(), Some("mine"));
    }
    std::fs::remove_file(&list).unwrap();
    tend(kept.app()).await;
    assert!(file.exists() && kept.free() == 0);
    // One that nobody names any more is free, and what was its own stays for whoever looks for it.
    std::fs::write(&list, lists(json!([]), json!([]))).unwrap();
    long_ago();
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
    let own = PathBuf::from(kept.record(&id).root);
    assert_eq!(read(own.join("notes/mine.md")).as_deref(), Some("mine"));
}

/// In a project whose chats have them by turns no longer, a free one waits for its user to agree as any other does.
#[tokio::test]
async fn a_free_one_goes_by_itself_only_as_its_user_said_so() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    tend(kept.app()).await;
    let (file, mut slot) = kept.slots().pop().unwrap();
    slot.since = slots::now() - 4 * DAY;
    std::fs::write(file, serde_json::to_vec(&slot).unwrap()).unwrap();
    kept.reuses(false).await;
    tend(kept.app()).await;
    assert!(at.exists());
    // Nor where what they said cannot be read.
    let said = kept.records().with_file_name("worktree-reuse.json");
    let whole = std::fs::read(&said).unwrap();
    std::fs::write(&said, "{").unwrap();
    tend(kept.app()).await;
    assert!(at.exists());
    std::fs::write(&said, whole).unwrap();
    let named = kept.finished().await;
    assert_eq!(named, [json!(kept.slot_id(1))]);
    let cleaned = kept.cleans().await;
    assert_eq!(cleaned["removed"], 1);
    assert!(!at.exists());
}

/// It goes on on the branch it was on last, of which its agent is told by its name.
#[tokio::test]
async fn a_chat_is_told_of_the_branch_it_is_on() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    let own = kept.record(&id).branch;
    let note = async || kept.goes_on(&id).await.note.unwrap();
    assert!(note().await.contains(&format!("on branch {own},")));
    run(&at, &["switch", "-q", "-c", "investigation"]);
    kept.commits(&at, "found.md");
    kept.closes(&id, 0);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
    let told = note().await;
    assert!(told.contains("on branch investigation,"), "{told}");
    run(&at, &["switch", "-q", "--detach"]);
    let told = note().await;
    assert!(told.contains("on no branch,"), "{told}");
}

#[tokio::test]
async fn chats_that_share_one_give_it_back_together() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let path = kept.record(&id).root;
    let beside = |starter: Value| {
        let mut chat = json!({
            "id": super::super::chats::tests::id(), "title": "Review", "settings": {"provider": "codex", "model": ""},
            "createdAt": ago(1000), "updatedAt": ago(0), "location": kept.at(&path), "messages": [],
        });
        chat["startedBy"] = starter;
        chat
    };
    // A fork of it is in use.
    let mut fork = beside(Value::Null);
    fork.as_object_mut().unwrap().remove("startedBy");
    let fork_id = fork["id"].as_str().unwrap().to_owned();
    kept.chats.lock().unwrap().push(fork);
    // One its agent started works for it, which nobody puts away by itself.
    let started = beside(json!({"chatId": id, "runId": "r"}));
    let started_id = started["id"].as_str().unwrap().to_owned();
    kept.chats.lock().unwrap().push(started);
    kept.closes(&id, 0);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    kept.closes(&fork_id, 0);
    let runs = json!([{"id": "m", "role": "assistant", "status": "running", "blocks": []}]);
    kept.changes(&started_id, "messages", runs);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    kept.changes(&started_id, "messages", json!([]));
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
}

#[tokio::test]
async fn an_ordinary_one_goes_a_day_after_its_chat_once_the_user_agreed() {
    let Some(kept) = Kept::new(false).await else {
        return;
    };
    let old = kept.begins(json!({})).await;
    let new = kept.begins(json!({})).await;
    let busy = kept.begins(json!({})).await;
    let open = kept.begins(json!({})).await;
    let (old_at, new_at) = (kept.works_in(&old), kept.works_in(&new));
    std::fs::create_dir_all(old_at.join("notes")).unwrap();
    std::fs::write(old_at.join("notes/a.md"), "mine").unwrap();
    std::fs::create_dir_all(old_at.join("build")).unwrap();
    std::fs::write(old_at.join("build/a"), vec![0; 100_000]).unwrap();
    std::fs::write(kept.works_in(&busy).join("new.txt"), "new").unwrap();
    for (id, before) in [(&old, 2 * DAY), (&new, 1000), (&busy, 2 * DAY)] {
        kept.closes(id, before);
    }
    // Nothing goes before its user looked at what would.
    tend(kept.app()).await;
    assert!(old_at.join("app").exists() && new_at.join("app").exists());
    let first = kept.asks_for(json!({"op": "look"})).await;
    assert_eq!(first["hasRead"], false);
    let told = kept.told().await;
    assert_eq!(told["hasRead"], true);
    assert_eq!(
        (&told["agreed"], &told["keepFree"], &told["days"]),
        (&json!(false), &json!(0), &json!(3))
    );
    let project = &told["projects"][0];
    assert_eq!(
        (&project["name"], &project["reuses"]),
        (&json!("project"), &json!(false))
    );
    let trees = project["worktrees"].as_array().unwrap();
    let of = |id: &str| trees.iter().find(|own| own["id"] == id).unwrap();
    assert_eq!(of(&old)["state"], "finished");
    assert_eq!(of(&new)["state"], "finished");
    assert_eq!(
        (&of(&busy)["state"], &of(&busy)["files"]),
        (&json!("holds"), &json!(1))
    );
    assert_eq!(of(&open)["state"], "used");
    assert_eq!(of(&old)["chats"], json!([old]));
    let (bytes, own) = (
        of(&old)["bytes"].as_u64().unwrap(),
        of(&old)["own"].as_u64().unwrap(),
    );
    assert!(bytes > 100_000 && own == 4096, "{bytes} {own}");

    // They agree: all that are finished go, a day old or not.
    let cleaned = kept.cleans().await;
    assert_eq!(
        (&cleaned["removed"], &cleaned["left"]),
        (&json!(2), &json!(0))
    );
    assert!(cleaned["bytes"].as_u64().unwrap() >= bytes - own);
    assert!(!old_at.join("app").exists() && !new_at.exists());
    assert_eq!(read(old_at.join("notes/a.md")).as_deref(), Some("mine"));
    assert!(kept.works_in(&busy).join("new.txt").exists());
    // From then on they go by themselves, a day after they were used last.
    let told = kept.told().await;
    assert_eq!(told["agreed"], true);
    kept.closes(&open, DAY - 60_000);
    tend(kept.app()).await;
    assert!(kept.works_in(&open).join("app").exists());
    kept.closes(&open, DAY + 1000);
    tend(kept.app()).await;
    assert!(!kept.works_in(&open).exists());
    // The next message of such a chat makes it again, with what is its own.
    let path = kept.record(&old).root;
    kept.replies(&old, &path, Value::Null)
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert!(old_at.join("app/main.txt").exists() && old_at.join("notes/a.md").exists());
}

/// Nothing goes that they were not told of, and what is in use again by then stays.
#[tokio::test]
async fn a_clean_up_takes_what_its_user_was_told_of() {
    let Some(kept) = Kept::new(false).await else {
        return;
    };
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(kept.begins(json!({})).await);
    }
    let is_there = |id: &str| kept.works_in(id).join("app").exists();
    for id in &ids[..2] {
        kept.closes(id, 2 * DAY);
    }
    let named = kept.finished().await;
    assert_eq!(named.len(), 2);
    // Another is finished, and one of those told of goes on, before they press.
    kept.closes(&ids[2], 2 * DAY);
    kept.changes(&ids[0], "archived", json!(false));
    let clean = json!({"op": "clean", "worktrees": named});
    let cleaned = kept.asks_for(clean.clone()).await;
    assert_eq!(
        (&cleaned["removed"], &cleaned["left"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(
        [is_there(&ids[0]), is_there(&ids[1]), is_there(&ids[2])],
        [true, false, true]
    );
    let told = kept.told().await;
    assert_eq!(
        (&told["cleans"], &told["agreed"]),
        (&json!(false), &json!(true))
    );
    // What is gone by then is none that is left.
    let cleaned = kept.asks_for(clean).await;
    assert_eq!(
        (&cleaned["removed"], &cleaned["left"]),
        (&json!(0), &json!(1))
    );
    // The one that was finished meanwhile is as any other from then on.
    tend(kept.app()).await;
    assert!(!is_there(&ids[2]));
}

/// What is told of one is what it holds now: once its chat went on it is read anew, and while it is left alone
/// it is not.
#[tokio::test]
async fn one_is_read_again_as_its_chat_went_on() {
    let Some(kept) = Kept::new(false).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    kept.closes(&id, 1000);
    assert_eq!(kept.finished().await, [json!(id)]);
    kept.asks_for(json!({"op": "look"})).await;
    assert!(!kept.is_reading(), "it was read a moment ago");
    std::fs::write(kept.works_in(&id).join("new.txt"), "new").unwrap();
    kept.changes(&id, "archived", json!(false));
    kept.told().await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    kept.closes(&id, 0);
    let told = kept.told().await;
    let tree = &told["projects"][0]["worktrees"][0];
    assert_eq!(
        (&tree["state"], &tree["files"]),
        (&json!("holds"), &json!(1))
    );
}

/// The next chat takes a free one, so it is told soon that somebody left something there, or began something.
#[tokio::test]
async fn a_free_one_is_read_again_soon() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    tend(kept.app()).await;
    let state = async || {
        let told = kept.told().await;
        let tree = &told["projects"][0]["worktrees"][0];
        let own = ["state", "files", "begun"].map(|name| tree[name].clone());
        json!(own)
    };
    // It is not one a chat left since it was looked at.
    let data = kept.records().parent().unwrap().to_path_buf();
    let rested = |own: &mut Slot| own.since = 0;
    slots::change(&kept.test.makings, &data, &kept.slot_id(1), rested).unwrap();
    assert_eq!(state().await, json!(["free", 0, false]));
    let asked = [
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "MERGE_HEAD",
    ];
    let merges = PathBuf::from(run(&at, &asked));
    let head = run(&at, &["rev-parse", "HEAD"]);
    std::fs::write(&merges, format!("{head}\n")).unwrap();
    kept.ages();
    assert_eq!(state().await, json!(["holds", 0, true]));
    std::fs::remove_file(&merges).unwrap();
    std::fs::write(at.join("new.txt"), "new").unwrap();
    kept.ages();
    assert_eq!(state().await, json!(["holds", 1, false]));
}

/// The folder of one can be deleted by hand, or no worktree any more.
#[tokio::test]
async fn one_whose_folder_is_gone_is_none() {
    for reuses in [false, true] {
        let Some(kept) = Kept::new(reuses).await else {
            return;
        };
        let (gone, broken) = (kept.begins(json!({})).await, kept.begins(json!({})).await);
        std::fs::remove_dir_all(kept.works_in(&gone)).unwrap();
        std::fs::remove_file(kept.works_in(&broken).join(".git")).unwrap();
        for id in [&gone, &broken] {
            kept.closes(id, 2 * DAY);
        }
        let told = kept.told().await;
        let trees = told["projects"][0]["worktrees"].as_array().unwrap();
        assert_eq!(trees.len(), 1, "{trees:?}");
        assert_eq!(
            (&trees[0]["id"], &trees[0]["state"], &trees[0]["broken"]),
            (&json!(broken), &json!("holds"), &json!(true))
        );
        // What stands where git cannot tell is somebody's, and the other one's chat has one again with its next message.
        kept.asks_for(json!({"op": "clean", "worktrees": []})).await;
        tend(kept.app()).await;
        let record = kept.record(&gone);
        assert!(record.removed && record.at.is_none(), "{record:?}");
        assert!(kept.works_in(&broken).join("app/main.txt").exists());
        let path = record.root.clone();
        kept.replies(&gone, &path, Value::Null)
            .unwrap()
            .await
            .unwrap()
            .unwrap();
        assert!(Path::new(&path).join("app/main.txt").exists());
    }
    // A disk that is not there now is none of somebody's doing.
    let place = Place::Here;
    if cfg!(windows) {
        assert!(!is_gone(&place, r"B:\trees\app\fix-1a2b3c").await);
    } else if cfg!(target_os = "linux") {
        assert!(!is_gone(&place, "/mnt/none/trees/app/fix-1a2b3c").await);
    }
}

/// It says so as its user turns that on, and not to each chat that begins.
#[cfg(windows)]
#[tokio::test]
async fn none_are_reused_on_a_disk_without_links() {
    let Some(kept) = Kept::new(false).await else {
        return;
    };
    let base = super::super::new_base(kept.app(), &Place::Here).await;
    let base = PathBuf::from(base.unwrap());
    slots::tests::has_no_links(&base, true);
    let turns_on = json!({
        "op": "reuse", "environmentId": kept.theater.computer, "repository": kept.repository(), "on": true,
    });
    let why = kept.tries(turns_on).await.unwrap_err();
    let base_name = base.display();
    assert_eq!(
        why,
        format!("Reuse needs folder links, which the disk of {base_name} does not have.")
    );
    let data = kept.app().path().app_local_data_dir().unwrap();
    assert!(Choice::read(&data).projects.is_empty());
    kept.reuses(false).await;
    slots::tests::has_no_links(&base, false);
    kept.reuses(true).await;
    assert_eq!(Choice::read(&data).projects.len(), 1);
}

/// So that its next chats can have theirs by turns, whatever a clean-up took.
#[tokio::test]
async fn a_project_is_listed_without_a_worktree_as_well() {
    let Some(kept) = Kept::new(false).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    kept.closes(&id, 90 * DAY);
    let cleaned = kept.cleans().await;
    assert_eq!(cleaned["removed"], 1);
    let project = &kept.told().await["projects"][0];
    let folder = kept.test.repo.to_string_lossy().replace('\\', "/");
    let own = project["folder"].as_str().unwrap().replace('\\', "/");
    assert_eq!(
        (
            &project["name"],
            &project["worktrees"],
            own.contains(&folder)
        ),
        (&json!("project"), &json!([]), true)
    );
    kept.reuses(true).await;
    assert_eq!(kept.told().await["projects"][0]["reuses"], true);
}

#[tokio::test]
async fn free_ones_go_as_their_time_comes_and_as_the_disk_fills_up() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let mut ids = Vec::new();
    for _ in 0..4 {
        ids.push(kept.begins(json!({})).await);
    }
    for id in &ids {
        kept.closes(id, 0);
    }
    tend(kept.app()).await;
    assert_eq!(kept.free(), 4);
    let since = |number: u32, before: u64| {
        let (file, mut slot) = kept
            .slots()
            .into_iter()
            .find(|(_, own)| own.number() == Some(number))
            .unwrap();
        slot.since = slots::now() - before;
        std::fs::write(file, serde_json::to_vec(&slot).unwrap()).unwrap();
    };
    let numbers = || {
        let mut numbers: Vec<_> = kept
            .slots()
            .iter()
            .filter_map(|(_, own)| own.number())
            .collect();
        numbers.sort();
        numbers
    };
    since(1, 3 * DAY + 1000);
    since(2, 3 * DAY - 60_000);
    since(3, 10 * DAY);
    let (file, _) = kept
        .slots()
        .into_iter()
        .find(|(_, own)| own.number() == Some(3))
        .unwrap();
    let third = id_of(&file).unwrap();
    kept.asks_for(json!({"op": "keep", "slot": third, "kept": true}))
        .await;
    tend(kept.app()).await;
    assert_eq!(numbers(), [2, 3, 4]);
    // The disk is full whatever goes, so all go but the one its user keeps, and one a chat has by hand.
    let by_hand = kept.works_in(&ids[0]).with_file_name("4");
    let hand = kept.by_hand(&by_hand);
    kept.asks_for(json!({"op": "limits", "keepFree": 1, "days": 30}))
        .await;
    let base = kept
        .records()
        .with_file_name("worktrees")
        .to_string_lossy()
        .into_owned();
    let disk = room::Disk::with(1 << 20, &base);
    tend(kept.app()).await;
    assert_eq!(numbers(), [3, 4]);
    drop(disk);
    // That one is told of as the chat's, no clean-up takes it, and nobody else has it.
    let told = kept.told().await;
    let trees = &told["projects"][0]["worktrees"];
    assert_eq!(
        (&trees[1]["state"], &trees[1]["chats"]),
        (&json!("used"), &json!([hand]))
    );
    let slot = trees[1]["slot"].clone();
    kept.asks_for(json!({"op": "clean", "worktrees": [slot]}))
        .await;
    let gone = kept.tries(json!({"op": "remove", "slot": slot})).await;
    assert_eq!(gone, Err("A chat works in it now.".into()));
    let begins = json!({"op": "next", "slot": slot, "chat": id(), "begins": true});
    assert_eq!(
        kept.tries(begins).await,
        Err("A chat works in it now.".into())
    );
    // Its user removes one themselves, which holds nothing.
    assert_eq!(
        (&trees[0]["number"], &trees[0]["state"], &trees[0]["kept"]),
        (&json!(3), &json!("free"), &json!(true))
    );
    assert!(ids.iter().any(|id| trees[0]["after"] == json!(id)));
    let removed = kept.asks_for(json!({"op": "remove", "slot": third})).await;
    assert_eq!((removed, numbers()), (json!({}), vec![4]));
    let gone = kept.tries(json!({"op": "remove", "slot": third})).await;
    assert_eq!(gone, Err("This worktree is not there any more.".into()));
}

/// What a window shows of it may be of a while ago, and more may come to it while its user is asked.
#[tokio::test]
async fn one_goes_with_no_more_than_its_user_was_told_of() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    tend(kept.app()).await;
    let told = kept.told().await;
    assert_eq!(told["projects"][0]["worktrees"][0]["state"], "free");
    let slot = kept.slot_id(1);
    let removes = async |told: Value| {
        kept.asks_for(json!({"op": "remove", "slot": slot, "told": told}))
            .await
    };
    std::fs::write(at.join("sketch.txt"), "last").unwrap();
    let holds = removes(Value::Null).await["holds"].clone();
    assert_eq!((&holds["files"], &holds["commits"]), (&json!(1), &json!(0)));
    std::fs::write(at.join("more.txt"), "more").unwrap();
    let more = removes(holds["mark"].clone()).await["holds"].clone();
    assert!(more["files"] == 2 && more["mark"] != holds["mark"]);
    assert!(at.join("sketch.txt").exists());
    // Git names a folder it ignores as one, and a file by its name alone, whatever is written there since.
    std::fs::create_dir_all(at.join("notes")).unwrap();
    let mut told = more["mark"].clone();
    for (file, says, count) in [
        ("notes/one.md", "one", 3),
        ("notes/two.md", "two", 4),
        ("sketch.txt", "another", 4),
    ] {
        std::fs::write(at.join(file), says).unwrap();
        let holds = removes(told.clone()).await["holds"].clone();
        assert_eq!(holds["files"], json!(count), "{file}");
        assert!(at.join(file).exists() && holds["mark"] != told);
        told = holds["mark"].clone();
    }
    assert_eq!(removes(told).await, json!({}));
    assert!(!at.exists());
}

/// Its user begins a chat in a free one, which waits for that whoever else comes first, unless they leave it again.
#[tokio::test]
async fn one_waits_for_the_chat_its_user_begins_there() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    tend(kept.app()).await;
    let (slot, meant) = (kept.slot_id(1), self::id());
    let begins = async |chat: &str, begins: bool| {
        let asked = json!({"op": "next", "slot": slot, "chat": chat, "begins": begins});
        kept.asks_for(asked).await;
    };
    begins(&meant, true).await;
    let other = kept.begins(json!({})).await;
    assert_ne!(kept.works_in(&other), at);
    // It is told of as such, is for no second one, and stays however long that takes.
    let told = kept.told().await;
    assert_eq!(told["projects"][0]["worktrees"][0]["state"], "next");
    let second = json!({"op": "next", "slot": slot, "chat": self::id(), "begins": true});
    let why = kept.tries(second).await.unwrap_err();
    assert!(why.contains("Another new chat"), "{why}");
    let removes = json!({"op": "remove", "slot": slot});
    assert_eq!(kept.tries(removes).await.unwrap_err(), USED);
    // Also where somebody left something in it.
    std::fs::write(at.join("left.txt"), "left").unwrap();
    kept.ages();
    let told = kept.told().await;
    assert_eq!(told["projects"][0]["worktrees"][0]["state"], "next");
    let known = kept.app().state::<Tending>().known().clone();
    let reads = |own: &Known| matches!(&own.work, Some(Ok(Some(work))) if work.files == 1);
    assert!(known.values().any(reads));
    std::fs::remove_file(at.join("left.txt")).unwrap();
    let rested = |own: &mut Slot| own.since = 0;
    let data = kept.records().parent().unwrap().to_path_buf();
    slots::change(&kept.test.makings, &data, &slot, rested).unwrap();
    tend(kept.app()).await;
    assert!(at.exists());
    slots::change(&kept.test.makings, &data, &slot, |own| {
        own.since = slots::now()
    })
    .unwrap();
    // Another new chat that is left lets go of nothing but its own.
    begins(&self::id(), false).await;
    let another = kept.begins(json!({})).await;
    assert_ne!(kept.works_in(&another), at);
    begins(&meant, false).await;
    let next = kept.begins(json!({})).await;
    assert_eq!(kept.works_in(&next), at);
    // Nobody waits for a chat that was being written as the app ended.
    kept.closes(&next, 0);
    tend(kept.app()).await;
    begins(&meant, true).await;
    slots::nobody_begins(&kept.test.makings, kept.records().parent().unwrap());
    let last = kept.begins(json!({})).await;
    assert_eq!(kept.works_in(&last), at);
    let wrong = json!({"op": "next", "slot": slot, "chat": "../a", "begins": true});
    assert!(kept.tries(wrong).await.is_err());
}

/// Its user has a link of their own to the folder worktrees are in, by which they chose one for a chat: no path tells of
/// that but the chat's own, and nothing where that chat's file is gone for a while.
#[tokio::test]
async fn one_an_open_chat_works_in_by_a_link_is_that_chat_s() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
    let data = kept.records().parent().unwrap().to_path_buf();
    let link = data.join("trees");
    if crate::linking::make_link(at.parent().unwrap(), &link, true).is_err() {
        return;
    }
    // It sent no message yet.
    let guest = kept.by_hand(&link.join("1/app"));
    let is_its = async || {
        let told = kept.told().await;
        let tree = &told["projects"][0]["worktrees"][0];
        assert_eq!(
            (&tree["number"], &tree["state"]),
            (&json!(1), &json!("used"))
        );
        let slot = kept.slot_id(1);
        for asked in [
            json!({"op": "remove", "slot": slot}),
            json!({"op": "next", "slot": slot, "chat": self::id(), "begins": true}),
        ] {
            assert_eq!(kept.tries(asked).await.unwrap_err(), USED);
        }
    };
    is_its().await;
    let next = kept.begins(json!({})).await;
    assert_ne!(kept.works_in(&next), at);
    // The file of that chat is gone for a while, of which it was noted where it works.
    let removes = json!({"op": "remove", "slot": kept.slot_id(1)});
    kept.misses(&guest);
    assert_eq!(kept.tries(removes.clone()).await.unwrap_err(), USED);
    is_its().await;
    // Nobody can read that any more, so it may work in any.
    let noted = data.join("worktree-guests.json");
    std::fs::write(&noted, "{").unwrap();
    assert_eq!(kept.tries(removes.clone()).await.unwrap_err(), USED);
    let told = kept.told().await;
    let why = told["stuck"].as_str().unwrap();
    assert!(
        why.contains(&*guest) && why.ends_with("no free one is reused or removed."),
        "{why}"
    );
    kept.closes(&next, 0);
    let (list, whole) = kept.misses(&guest);
    tend(kept.app()).await;
    let has = |id: &str| kept.record(id).at.is_some();
    assert!(at.exists() && has(&next));
    std::fs::write(&list, whole).unwrap();
    is_its().await;
    assert_eq!(kept.told().await.get("stuck"), None);
    assert!(kept.guest(&guest).is_some());
    // It works somewhere else, and then nobody does.
    let repo = kept.test.repo.to_string_lossy().into_owned();
    kept.changes(&guest, "location", kept.at(&repo));
    assert_eq!(kept.asks_for(removes).await, json!({}));
    assert!(!at.exists() && kept.guest(&guest).is_none());
}

/// Where a chat works whose file is gone for a while is known where that was looked at before, also that it is no guest.
#[tokio::test]
async fn one_nobody_looked_at_yet_may_work_in_any() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    let elsewhere = kept.by_hand(&kept.test.repo);
    let noted = kept.records().with_file_name("worktree-guests.json");
    let _ = std::fs::remove_file(&noted);
    let (list, whole) = kept.misses(&elsewhere);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    let told = kept.told().await;
    assert!(told["stuck"].as_str().unwrap().contains(&*elsewhere));
    std::fs::write(&list, whole).unwrap();
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
    kept.misses(&elsewhere);
    assert_eq!(kept.told().await.get("stuck"), None);
    let removes = json!({"op": "remove", "slot": kept.slot_id(1)});
    assert_eq!(kept.asks_for(removes).await, json!({}));
    assert!(!at.exists());
}

/// Where a closed chat works is looked at now and then alone, and at once as it is open again.
#[tokio::test]
async fn one_a_chat_comes_back_to_by_a_link_is_that_chat_s() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    let data = kept.records().parent().unwrap().to_path_buf();
    let (link, library) = (data.join("link"), data.join("library"));
    std::fs::create_dir(&library).unwrap();
    if crate::linking::make_link(&library, &link, true).is_err() {
        return;
    }
    let guest = kept.by_hand(&link);
    kept.closes(&guest, 0);
    tend(kept.app()).await;
    assert_eq!((kept.free(), kept.guest(&guest)), (1, None));
    crate::linking::remove_link(&link).unwrap();
    crate::linking::make_link(&at.join("app"), &link, true).unwrap();
    kept.changes(&guest, "archived", json!(false));
    let removes = json!({"op": "remove", "slot": kept.slot_id(1)});
    assert_eq!(kept.tries(removes.clone()).await.unwrap_err(), USED);
    assert!(kept.guest(&guest).is_some() && at.exists());
    kept.closes(&guest, 0);
    assert_eq!(kept.asks_for(removes).await, json!({}));
    assert!(!at.exists());
}

/// What a window hears as it asks what goes with the worktree `id`: how many files, and the mark of all that.
async fn asks(kept: &Kept, id: &str) -> (u64, Option<String>) {
    let asked = kept.asks(chats::Request::Inspect { id: id.into() }).await;
    let held = asked.unwrap();
    let mark = held["mark"].as_str().map(String::from);
    (held["files"].as_u64().unwrap(), mark)
}

const HOLDS: &str = "It holds work that is not committed.";

/// Its user agrees to lose what one question told them of, and an editor writes more while they are asked.
#[tokio::test]
async fn an_agreement_covers_what_was_told_and_nothing_else() {
    for (reuses, forget) in [(true, false), (true, true), (false, false), (false, true)] {
        let Some(kept) = Kept::new(reuses).await else {
            return;
        };
        let id = kept.begins(json!({})).await;
        let at = kept.works_in(&id);
        let removes = async |told: Option<String>| {
            let (id, discard) = (id.clone(), true);
            let asked = chats::Request::Remove {
                id,
                discard,
                forget,
                told,
            };
            kept.asks(asked).await
        };
        std::fs::write(at.join("draft.txt"), "agreed").unwrap();
        let (files, first) = asks(&kept, &id).await;
        assert!(files == 1 && first.is_some());
        std::fs::write(at.join("later.txt"), "later").unwrap();
        // Another window asks as well, and the first one is pressed twice.
        let (files, second) = asks(&kept, &id).await;
        assert_eq!(files, 2);
        for _ in 0..2 {
            assert_eq!(removes(first.clone()).await.unwrap_err(), HOLDS);
        }
        assert!(removes(Some("no mark".into())).await.is_err());
        assert!(at.join("draft.txt").exists() && at.join("later.txt").exists());
        assert!(!kept.record(&id).ending);
        removes(second).await.unwrap();
        assert!(!at.join("draft.txt").exists() && !at.join("later.txt").exists());
    }
}

/// Its user saves something into the folder in which a finished chat has its notes.
#[tokio::test]
async fn what_came_to_the_folder_of_a_finished_chat_is_told_of() {
    for reuses in [true, false] {
        let Some(kept) = Kept::new(reuses).await else {
            return;
        };
        let id = kept.begins(json!({})).await;
        let at = kept.works_in(&id);
        std::fs::create_dir_all(at.join("notes")).unwrap();
        std::fs::write(at.join("notes/a.md"), "mine").unwrap();
        let own = PathBuf::from(&kept.record(&id).root);
        let removes = async |forget: bool, told: Option<String>| {
            let (id, discard) = (id.clone(), told.is_some());
            let asked = chats::Request::Remove {
                id,
                discard,
                forget,
                told,
            };
            kept.asks(asked).await
        };
        removes(false, None).await.unwrap();
        assert_eq!(read(own.join("notes/a.md")).as_deref(), Some("mine"));
        // The chat's own notes go with it, of which nobody is asked.
        assert_eq!(asks(&kept, &id).await.0, 0);
        std::fs::write(own.join("bill.md"), "theirs").unwrap();
        // That is told of however often its worktree is asked to go, which is gone.
        removes(false, None).await.unwrap();
        let (files, told) = asks(&kept, &id).await;
        assert_eq!(files, 1);
        // Nobody agreed to anything, and then to less than there is, whatever git itself would pass over: a repository
        // somebody made of it or of a folder of the project's, and what a new rule hides.
        assert_eq!(removes(true, None).await.unwrap_err(), HOLDS);
        let later = [".git/HEAD", "app/.git/HEAD", ".gitignore", "bill.memo"];
        let mut told = told;
        for (count, file) in later.into_iter().enumerate() {
            std::fs::create_dir_all(own.join(file).parent().unwrap()).unwrap();
            std::fs::write(own.join(file), "*.memo").unwrap();
            assert_eq!(removes(true, told).await.unwrap_err(), HOLDS, "{file}");
            for file in ["notes/a.md", "bill.md", file] {
                assert!(own.join(file).exists(), "{file}");
            }
            let (files, now) = asks(&kept, &id).await;
            assert_eq!(files as usize, count + 2, "{file}");
            told = now;
        }
        if cfg!(windows) && reuses {
            // A program keeps it until the next start.
            let works = std::fs::File::open(own.join("bill.md")).unwrap();
            let used = chats::still_used(&own.to_string_lossy());
            assert_eq!(removes(true, told).await.unwrap_err(), used);
            assert!(kept.record(&id).ending && own.join("bill.md").exists());
            kept.chats
                .lock()
                .unwrap()
                .retain(|own| own["id"] != id.as_str());
            kept.saves_all();
            drop(works);
            chats::finish(kept.app().clone()).await;
        } else {
            removes(true, told).await.unwrap();
        }
        assert!(!own.exists() && chats::all(&kept.records()).is_empty());
    }
}

/// Its user saves a file of the project's into the folder a finished chat kept, and the chat goes on: the checkout has its own
/// in that place, so the other waits beside it. What git ignores by the chat's own last commit is no such file.
#[tokio::test]
async fn what_waits_beside_a_worktree_is_told_of_as_well() {
    for reuses in [true, false] {
        let Some(kept) = Kept::new(reuses).await else {
            return;
        };
        let id = kept.begins(json!({})).await;
        let at = kept.works_in(&id);
        std::fs::write(at.join(".env"), "mine").unwrap();
        let rules = read(at.join(".gitignore")).unwrap_or_default();
        std::fs::write(at.join(".gitignore"), format!("{rules}reports/\n")).unwrap();
        std::fs::create_dir_all(at.join("reports")).unwrap();
        std::fs::write(at.join("reports/a.md"), "one").unwrap();
        run(&at, &["add", "-f", ".gitignore", "reports/a.md"]);
        run(&at, &["commit", "-q", "-m", "reports"]);
        let removes = async |forget: bool| {
            let asked = chats::Request::Remove {
                id: id.clone(),
                discard: false,
                forget,
                told: None,
            };
            kept.asks(asked).await
        };
        removes(false).await.unwrap();
        let own = PathBuf::from(&kept.record(&id).root);
        for file in ["app/main.txt", "reports/a.md"] {
            std::fs::create_dir_all(own.join(file).parent().unwrap()).unwrap();
            std::fs::write(own.join(file), "theirs").unwrap();
        }
        assert_eq!(asks(&kept, &id).await.0, 1);
        // It goes on, and its worktree goes once more.
        for _ in 0..2 {
            kept.goes_on(&id).await;
            assert_eq!(asks(&kept, &id).await.0, 1);
            removes(false).await.unwrap();
            assert_eq!(asks(&kept, &id).await.0, 1);
        }
        assert_eq!(removes(true).await.unwrap_err(), HOLDS);
        let aside = PathBuf::from(kept.record(&id).aside.unwrap());
        for file in ["app/main.txt", "reports/a.md"] {
            assert_eq!(read(aside.join(file)).as_deref(), Some("theirs"));
        }
        std::fs::remove_dir_all(aside.join("app")).unwrap();
        removes(true).await.unwrap();
        assert!(!aside.exists() && !own.exists());
    }
}

/// Another chat works in a folder of a finished one, in which that has its notes, or what waits beside it: by a link that
/// leads there or by its own path. A fork of the first one was given the same, of which whoever deletes that knows.
#[tokio::test]
async fn the_folder_of_a_finished_chat_stays_while_another_works_there() {
    for reuses in [true, false] {
        let Some(kept) = Kept::new(reuses).await else {
            return;
        };
        let id = kept.begins(json!({})).await;
        let at = kept.works_in(&id);
        std::fs::create_dir_all(at.join("notes")).unwrap();
        std::fs::write(at.join("notes/a.md"), "mine").unwrap();
        let removes = async |forget: bool| {
            let asked = chats::Request::Remove {
                id: id.clone(),
                discard: false,
                forget,
                told: None,
            };
            kept.asks(asked).await
        };
        removes(false).await.unwrap();
        let own = PathBuf::from(&kept.record(&id).root);
        // The app keeps what differs from a checkout's own beside it.
        let aside = PathBuf::from(format!("{}.aside", own.display()));
        std::fs::create_dir_all(aside.join("notes")).unwrap();
        std::fs::write(aside.join("notes/a.md"), "mine").unwrap();
        let file = kept.records().join(format!("{id}.json"));
        let mut record = serde_json::to_value(kept.record(&id)).unwrap();
        record["aside"] = json!(aside);
        std::fs::write(&file, record.to_string()).unwrap();
        let link = kept.records().with_file_name("link");
        if crate::linking::make_link(&own.join("notes"), &link, true).is_err() {
            return;
        }
        for folder in [link, own.join("notes"), aside.join("notes")] {
            let guest = kept.by_hand(&folder);
            let refused = removes(true).await.unwrap_err();
            assert_eq!(refused, "Another chat works in it.", "{}", folder.display());
            assert!(folder.join("a.md").exists() && !kept.record(&id).ending);
            let mut chats = kept.chats.lock().unwrap();
            chats.retain(|own| own["id"] != guest.as_str());
            drop(chats);
            kept.saves_all();
        }
        let fork = kept.by_hand(&own.join("app"));
        kept.changes(
            &fork,
            "worktree",
            json!({ "id": id, "folder": "", "branch": "" }),
        );
        removes(true).await.unwrap();
        assert!(!aside.exists());
        assert!(!own.exists());
    }
}

/// Links can lead to each other in a circle, and a disk can tell nothing for a while.
#[tokio::test]
async fn a_chat_whose_folder_cannot_be_read_is_told_of() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    kept.closes(&id, 0);
    let data = kept.records().parent().unwrap().to_path_buf();
    let (one, two) = (data.join("one"), data.join("two"));
    std::fs::create_dir(&two).unwrap();
    if crate::linking::make_link(&two, &one, true).is_err() {
        return;
    }
    std::fs::remove_dir(&two).unwrap();
    crate::linking::make_link(&one, &two, true).unwrap();
    let lost = kept.by_hand(&one);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    let told = kept.told().await["stuck"].as_str().unwrap().to_owned();
    assert!(told.contains(&*one.to_string_lossy()), "{told}");
    let here = if cfg!(windows) { " on Windows" } else { "" };
    let ends = format!("no free one{here} is reused or removed.");
    assert!(told.ends_with(&ends), "{told}");
    // Once that one is closed it is in nobody's way.
    kept.closes(&lost, 0);
    tend(kept.app()).await;
    assert_eq!((kept.free(), kept.told().await.get("stuck")), (1, None));
}

/// Its user chose the folder of the worktree itself for another chat, which the window that has this one removed does not
/// know of. The same folder in another environment is another one.
#[tokio::test]
async fn one_another_chat_was_given_by_hand_is_not_removed() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    let guest = kept.by_hand(&at.join("app"));
    let removes = async || {
        let (discard, forget) = (true, false);
        let id = id.clone();
        let asked = chats::Request::Remove {
            id,
            discard,
            forget,
            told: None,
        };
        kept.asks(asked).await
    };
    assert_eq!(removes().await.unwrap_err(), "Another chat works in it.");
    // Also while the list of chats cannot be read, by what was noted of that one.
    let list = kept.records().with_file_name("workspace.json");
    let whole = std::fs::read(&list).unwrap();
    std::fs::write(&list, "{").unwrap();
    assert_eq!(removes().await.unwrap_err(), "Another chat works in it.");
    std::fs::write(&list, whole).unwrap();
    assert!(at.join("app/main.txt").exists() && kept.free() == 0);
    let mut there = kept.at(&at.join("app").to_string_lossy());
    there["environmentId"] = json!(self::id());
    kept.changes(&guest, "location", there);
    removes().await.unwrap();
    assert_eq!(kept.free(), 1);
}

/// Its chat was deleted with a draft in it, which another one there keeps it from, or a program, until the next start.
#[tokio::test]
async fn a_deletion_takes_nothing_that_came_after_it() {
    for reuses in [true, false] {
        let Some(kept) = Kept::new(reuses).await else {
            return;
        };
        let id = kept.begins(json!({})).await;
        let at = kept.works_in(&id);
        let file = kept.records().join(format!("{id}.json"));
        std::fs::write(at.join("draft.txt"), "agreed").unwrap();
        let link = kept.records().with_file_name("link");
        if crate::linking::make_link(&at.join("app"), &link, true).is_err() {
            return;
        }
        let guest = kept.by_hand(&link);
        let deletes = async || {
            let (discard, forget) = (true, true);
            let id = id.clone();
            let asked = chats::Request::Remove {
                id,
                discard,
                forget,
                told: None,
            };
            kept.asks(asked).await
        };
        assert_eq!(deletes().await.unwrap_err(), "Another chat works in it.");
        assert!(!kept.record(&id).ending);
        kept.chats.lock().unwrap().retain(|own| own["id"] != id);
        kept.closes(&guest, 0);
        std::fs::write(at.join("later.txt"), "of that one").unwrap();
        chats::finish(kept.app().clone()).await;
        assert!(at.join("draft.txt").exists() && at.join("later.txt").exists());
        // Where a program kept it, it goes as its user agreed, and with no more than lay there then.
        let ends = async |lost: Option<chats::Told>| {
            let mut record = serde_json::to_value(kept.record(&id)).unwrap();
            (record["ending"], record["agreed"]) = (json!(true), json!(true));
            record["lost"] = json!(lost.map(chats::Told::written));
            std::fs::write(&file, record.to_string()).unwrap();
        };
        let lost = chats::Told::of(&kept.record(&id)).await.unwrap();
        // An earlier app did not say what that was.
        ends(None).await;
        chats::finish(kept.app().clone()).await;
        assert!(at.join("draft.txt").exists() && !kept.record(&id).ending);
        ends(Some(lost)).await;
        std::fs::write(at.join("last.txt"), "last").unwrap();
        chats::finish(kept.app().clone()).await;
        assert!(at.join("last.txt").exists() && !kept.record(&id).ending);
        std::fs::remove_file(at.join("last.txt")).unwrap();
        match cfg!(windows) && !reuses {
            // Windows moves no folder in which a program has a file open.
            true => {
                let works = std::fs::File::open(at.join("draft.txt")).unwrap();
                let used = chats::still_used(&at.to_string_lossy());
                assert_eq!(deletes().await.unwrap_err(), used);
                drop(works);
            }
            false => ends(Some(lost)).await,
        }
        assert!(kept.record(&id).ending);
        chats::finish(kept.app().clone()).await;
        assert!(!at.join("draft.txt").exists() && !file.exists());
    }
}

/// A reply begins in a folder that leads to one, just as that goes.
#[tokio::test]
async fn one_a_reply_gets_to_by_a_link_as_it_goes_stays() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    tend(kept.app()).await;
    let data = kept.records().parent().unwrap().to_path_buf();
    let link = data.join("trees");
    if crate::linking::make_link(at.parent().unwrap(), &link, true).is_err() {
        return;
    }
    let (makings, root) = (Makings::of(kept.app()), at.to_string_lossy().into_owned());
    let of = kept.theater.computer.clone();
    let is_held = || makings.is_held(&of, &root);
    let is_claimed = || {
        let mut is = false;
        let _none = makings.claims::<()>(|claimed| {
            is = claimed(&of, &root);
            None
        });
        is
    };
    // That one is saved a moment later than it begins.
    let path = link.join("1/app").to_string_lossy().into_owned();
    let request = kept.request(&self::id(), &path, Value::Null);
    let removes = kept.tries(json!({"op": "remove", "slot": kept.slot_id(1)}));
    let mut removes = std::pin::pin!(removes);
    let mut hold = None;
    let removed = loop {
        tokio::select! {
            biased;
            removed = &mut removes => break removed,
            () = tokio::task::yield_now() => {}
        }
        if hold.is_none() && is_claimed() {
            hold = crate::worktrees::hold(kept.app(), &request);
            assert!(is_held());
        }
    };
    assert_eq!(removed.unwrap_err(), USED);
    assert!(at.join("app/main.txt").exists());
    // One that works elsewhere is in nobody's way once that is known.
    makings.knows(&of, None, Duration::from_secs(60)).await;
    assert!(is_held());
    let repo = kept.test.repo.to_string_lossy().into_owned();
    hold = crate::worktrees::hold(kept.app(), &kept.request(&self::id(), &repo, Value::Null));
    makings.knows(&of, None, Duration::from_secs(60)).await;
    assert!(hold.is_some() && !is_held());
    let removes = json!({"op": "remove", "slot": kept.slot_id(1)});
    assert_eq!(kept.asks_for(removes).await, json!({}));
    assert!(!at.exists());
}

/// What is known of a distribution says nothing of the worktrees of this computer's own system.
#[cfg(windows)]
#[tokio::test]
async fn a_distribution_that_does_not_answer_keeps_no_other_s_worktrees() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    kept.closes(&id, 0);
    let environment = self::id();
    let own = json!({
        "id": environment, "computerId": kept.theater.computer, "platform": "wsl", "name": "Asleep",
        "discoveredOn": kept.theater.computer, "distribution": "Asleep",
    });
    let mut chat = kept.chats.lock().unwrap()[0].clone();
    (chat["id"], chat["worktree"]) = (json!(self::id()), Value::Null);
    chat["location"]["environmentId"] = json!(environment);
    chat["location"]["path"] = json!("/home/me/app");
    kept.chats.lock().unwrap().push(chat);
    kept.theater.save(&kept.chats.lock().unwrap(), |workspace| {
        let environments = &mut workspace["fleet"]["environments"];
        match environments.as_array_mut() {
            Some(all) => all.push(own),
            None => *environments = json!([own]),
        }
    });
    // It has a worktree there, and nobody noted anything yet.
    let mut record = serde_json::to_value(kept.record(&id)).unwrap();
    record["distribution"] = json!("Asleep");
    record["environmentId"] = json!(environment);
    record["root"] = json!("/home/me/trees/app/fix-login-1a2b3c");
    let file = kept.records().join(format!("{}.json", self::id()));
    std::fs::write(&file, record.to_string()).unwrap();
    let noted = kept.records().with_file_name("worktree-guests.json");
    let _ = std::fs::remove_file(&noted);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
    assert_eq!(kept.told().await.get("stuck"), None);
    let _ = std::fs::remove_file(&noted);
    let removes = json!({"op": "remove", "slot": kept.slot_id(1)});
    assert_eq!(kept.asks_for(removes).await, json!({}));
    assert!(!at.exists() && file.exists());
    // One that is open there may work in any there is, and in none here.
    let there = kept.chats.lock().unwrap()[1]["id"].clone();
    kept.changes(there.as_str().unwrap(), "archived", json!(false));
    let people = read_people(kept.app(), Anew::All).await.unwrap();
    let computer = &kept.theater.computer;
    assert!(is_in_doubt(&people, &environment) && !is_in_doubt(&people, computer));
    // Which nobody has to mend, as nothing goes on there.
    assert_eq!(kept.told().await.get("stuck"), None);
    // Also where it was no guest as that was looked at last: links may lead elsewhere by now.
    std::fs::write(&noted, json!({(there.as_str().unwrap()): null}).to_string()).unwrap();
    let people = read_people(kept.app(), Anew::All).await.unwrap();
    assert!(is_in_doubt(&people, &environment));
    let place = Place::Wsl("Asleep".into());
    let asked = vec![(self::id(), "/home/me/trees/app/fix-login-1a2b3c/app".into())];
    let data = noted.parent().unwrap();
    assert!(guests::finds(data, (&place, &environment), asked)
        .await
        .is_none());
}

/// A submodule was brought there, which may hold anything.
#[tokio::test]
async fn one_with_a_submodule_stays_its_chat_s_and_says_why() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let brings = submodule(&kept.test);
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    run(&at, &brings);
    kept.closes(&id, 4 * DAY);
    let named = kept.finished().await;
    assert_eq!(named, [] as [Value; 0]);
    let told = kept.told().await;
    let tree = &told["projects"][0]["worktrees"][0];
    let said = ["state", "submodules", "files", "begun"].map(|name| tree[name].clone());
    assert_eq!(json!(said), json!(["holds", true, 0, false]));
    tend(kept.app()).await;
    let clean = json!({"op": "clean", "worktrees": [id]});
    let _ = kept.tries(clean).await;
    assert_eq!((kept.free(), kept.works_in(&id)), (0, at));
}

/// Its user chose the folder of another chat for one by hand, or it is a fork of that: where its file is gone for a while,
/// only its reply can have told of it.
#[tokio::test]
async fn one_a_second_chat_works_in_stays_while_that_is_gone_for_a_while() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let (at, own) = (kept.works_in(&id), kept.record(&id).root);
    let second = kept.by_hand(Path::new(&own));
    let noted = async |chat: &str, own: Value| {
        let request = kept.request(chat, &kept.record(&id).root, own);
        let _hold = crate::worktrees::hold(kept.app(), &request);
        for _ in 0..500 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            if let Some(guest) = kept.guest(chat) {
                return Some(guest);
            }
            if chat == id {
                return None;
            }
        }
        None
    };
    // The first look at all of them begins to note who works where.
    tend(kept.app()).await;
    // The chat whose worktree it is is no guest there, whatever its request says of that.
    assert_eq!(noted(&id, Value::Null).await, None);
    let fork = json!({"id": id, "folder": "", "branch": ""});
    assert_eq!(noted(&second, fork).await.as_deref(), Some(&*own));
    kept.closes(&id, 0);
    let (list, whole) = kept.misses(&second);
    tend(kept.app()).await;
    assert_eq!((kept.free(), kept.works_in(&id)), (0, at));
    std::fs::write(&list, whole).unwrap();
    kept.closes(&second, 0);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
}

/// Another chat works in the worktree of one that was deleted elsewhere while the app did not run.
#[tokio::test]
async fn the_start_leaves_what_another_chat_works_in() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    std::fs::create_dir_all(at.join("notes")).unwrap();
    std::fs::write(at.join("notes/open.md"), "open").unwrap();
    let file = kept.records().join(format!("{id}.json"));
    let rests = || {
        let before = std::time::SystemTime::now() - Duration::from_secs(7200);
        let file = std::fs::File::options().write(true).open(&file).unwrap();
        file.set_modified(before).unwrap();
    };
    // The chat it was made for is there, wherever that is said to work.
    let elsewhere = kept.at(&kept.test.repo.to_string_lossy());
    kept.changes(&id, "location", elsewhere);
    rests();
    chats::prune(kept.app().clone(), Vec::new()).await;
    assert!(file.exists() && at.join("notes/open.md").exists());
    let second = kept.by_hand(&at.join("app"));
    // Also one that is closed, whose next message goes on there.
    kept.closes(&second, 0);
    let deletes = |chat: &str| {
        kept.chats.lock().unwrap().retain(|own| own["id"] != chat);
        kept.saves_all();
        rests();
    };
    deletes(&id);
    chats::prune(kept.app().clone(), Vec::new()).await;
    assert_eq!(read(at.join("notes/open.md")).as_deref(), Some("open"));
    assert!(file.exists());
    // Nor does it go while it cannot be told of a closed one where that works: links lead in a circle there.
    let data = kept.records().parent().unwrap().to_path_buf();
    let (one, two) = (data.join("one"), data.join("two"));
    std::fs::create_dir(&two).unwrap();
    if crate::linking::make_link(&two, &one, true).is_err() {
        return;
    }
    std::fs::remove_dir(&two).unwrap();
    crate::linking::make_link(&one, &two, true).unwrap();
    let lost = kept.by_hand(&one);
    kept.closes(&lost, 0);
    deletes(&second);
    chats::prune(kept.app().clone(), Vec::new()).await;
    assert!(file.exists() && at.join("notes/open.md").exists());
    deletes(&lost);
    chats::prune(kept.app().clone(), Vec::new()).await;
    assert!(!file.exists() && !at.join("notes").exists());
}

/// Whoever hears of a look asks again, so one that finds nothing out says nothing.
#[tokio::test]
async fn one_in_a_distribution_that_does_not_run_is_not_asked_for_without_end() {
    let Some(kept) = Kept::new(false).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let mut record = serde_json::to_value(kept.record(&id)).unwrap();
    record["distribution"] = json!("Asleep");
    record["root"] = json!("/home/me/trees/app/fix-login-1a2b3c");
    let file = kept.records().join(format!("{}.json", self::id()));
    std::fs::write(file, record.to_string()).unwrap();
    assert_eq!(kept.told().await["hasRead"], true);
    let heard = || kept.theater.heard(EVENT).len();
    let count = heard();
    for _ in 0..3 {
        kept.told().await;
    }
    assert_eq!(heard(), count);
}

/// One whose record cannot be read may have any of them: nothing is taken or goes, and it says so.
#[tokio::test]
async fn a_record_that_cannot_be_read_is_told_of() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    kept.closes(&id, 0);
    tend(kept.app()).await;
    assert_eq!(kept.told().await.get("stuck"), None);
    let file = kept.records().join(format!("{}.json", self::id()));
    std::fs::write(&file, "{").unwrap();
    let told = kept.told().await;
    let why = told["stuck"].as_str().unwrap();
    assert!(why.contains(&*file.to_string_lossy()), "{why}");
    assert!(why.ends_with("no free one is reused or removed."), "{why}");
    kept.asks_for(json!({"op": "limits", "keepFree": 1_u64 << 40, "days": 1}))
        .await;
    tend(kept.app()).await;
    assert_eq!(kept.slots().len(), 1);
    std::fs::remove_file(&file).unwrap();
    tend(kept.app()).await;
    assert_eq!(kept.slots().len(), 0);
}

/// A fork goes on in the worktree of a chat that is closed: it is the one that works there.
#[tokio::test]
async fn who_works_in_one_is_told_first() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let fork = kept.by_hand(Path::new(&kept.record(&id).root));
    let first = async || {
        let told = kept.told().await;
        told["projects"][0]["worktrees"][0]["chats"][0].clone()
    };
    assert_eq!(first().await, json!(id));
    kept.closes(&id, 0);
    assert_eq!(first().await, json!(fork));
}

/// None of its chats is left to tell where new ones begin.
#[tokio::test]
async fn a_project_whose_chats_are_gone_has_its_checkout() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let gone = chats::Request::Remove {
        id,
        discard: true,
        forget: true,
        told: None,
    };
    kept.asks(gone).await.unwrap();
    kept.chats.lock().unwrap().clear();
    kept.saves_all();
    let told = kept.told().await;
    let project = &told["projects"][0];
    let real = |path: &Path| std::fs::canonicalize(path).unwrap();
    let folder = project["folder"].as_str().unwrap();
    assert_eq!(real(Path::new(folder)), real(&kept.test.repo));
    assert_eq!(project["worktrees"][0]["state"], "free");
    for (repository, checkout) in [
        ("/home/me/app/.git", Some("/home/me/app")),
        (r"C:\app\.git", Some(r"C:\app")),
        ("/srv/app.git", None),
        ("/.git", None),
        (r"C:\.git", None),
    ] {
        assert_eq!(checkout_of(repository).as_deref(), checkout, "{repository}");
    }
}

/// By a window here or on another device: the next look does not wait for its time, and whoever shows them hears it.
#[tokio::test]
async fn they_are_looked_at_as_a_chat_is_closed_or_in_use_again() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let wakes = async || {
        let tending = kept.app().state::<Tending>();
        let woken = tending.woken.notified();
        let woken = tokio::time::timeout(Duration::from_millis(20), woken).await;
        woken.is_ok()
    };
    wakes().await;
    let heard = || kept.theater.heard(EVENT).len();
    let count = heard();
    // It may have been closed as the app began. Only one that is closed leaves something to do.
    for (is_closed, tells, is_due) in [
        (false, true, false),
        (false, false, false),
        (true, true, true),
        (true, false, false),
        (false, true, false),
    ] {
        let before = heard();
        saved(kept.app(), [(id.clone(), is_closed)]);
        assert_eq!((heard() > before, wakes().await), (tells, is_due));
    }
    assert_eq!(heard(), count + 3);
    kept.closes(&id, 0);
    synced(kept.app(), &["another".into()]);
    assert!(!wakes().await);
    synced(kept.app(), std::slice::from_ref(&id));
    assert!(wakes().await);
}

#[tokio::test]
async fn nothing_goes_while_a_chat_cannot_be_read() {
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let id = kept.begins(json!({})).await;
    let other = kept.begins(json!({})).await;
    kept.closes(&id, 0);
    // The other one was saved anew, and works where nobody can tell.
    kept.changes(&other, "title", json!("Read the log"));
    let data = kept.records().parent().unwrap().to_path_buf();
    let found = crate::chat_files::WORKSPACE.read(&data).unwrap();
    let crate::chat_files::Found::Listed(listed) = found else {
        panic!("it is a list")
    };
    let entry = listed.chats.iter().find(|entry| entry.id == other).unwrap();
    let file = crate::chat_files::WORKSPACE.path(&data, entry);
    let whole = std::fs::read(&file).unwrap();
    std::fs::write(&file, "{").unwrap();
    tend(kept.app()).await;
    assert_eq!(kept.free(), 0);
    std::fs::write(&file, whole).unwrap();
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
}

#[tokio::test]
async fn what_a_window_asks_is_read_strictly() {
    let parse = |value: Value| serde_json::from_value::<Request>(value);
    assert!(!parse(json!({"op": "look"})).unwrap().acts());
    let clean = json!({"op": "clean", "worktrees": []});
    assert!(parse(clean).unwrap().acts());
    for wrong in [
        json!({"op": "clean"}),
        json!({"op": "remove"}),
        json!({"op": "remove", "slot": "s", "path": "/p"}),
        json!({"op": "next", "slot": "s", "chat": "c"}),
        json!({"op": "limits", "keepFree": -1, "days": 3}),
        json!({"op": "anything"}),
    ] {
        assert!(parse(wrong.clone()).is_err(), "{wrong}");
    }
}

/// What a chat undoes later is in its own files, wherever those are by then, and never in another chat's.
#[tokio::test]
async fn undo_goes_where_the_chat_works_and_never_where_it_did() {
    use crate::protocol::file_changes::{Edit, FilePatch, Hunk, Snapshot};
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let data = kept.records().parent().unwrap().to_path_buf();
    let id = kept.begins(json!({})).await;
    let (own, at) = (PathBuf::from(kept.record(&id).root), kept.works_in(&id));
    let file = own.join("app/main.txt");
    std::fs::write(&file, "after\n").unwrap();
    let hunk = Hunk {
        old_start: 1,
        old_lines: 1,
        new_start: 1,
        new_lines: 1,
        lines: vec!["-one".into(), "+after".into()],
    };
    let snapshot = Snapshot {
        revision: 1,
        edits: vec![Edit {
            id: "edit".into(),
            files: vec![FilePatch {
                path: file.to_string_lossy().into_owned(),
                previous_path: None,
                kind: "modified".into(),
                hunks: Some(vec![hunk]),
            }],
        }],
    };
    // The reply names the chat's own folder, as all that is told of its edits does.
    let path = own.join("app").to_string_lossy().into_owned();
    let request = kept.request(&id, &path, Value::Null);
    crate::undo::capture(kept.app(), &request, &snapshot)
        .await
        .unwrap();
    let run_id = request.run_id.clone();
    let checkpoint = read(data.join("undo").join(format!("{run_id}.json"))).unwrap();
    let saved: Value = serde_json::from_str(&checkpoint).unwrap();
    for at in [&saved["root"], &saved["files"][0]["path"]] {
        let at = at.as_str().unwrap();
        assert!(Place::Here.inside(at, &own.to_string_lossy()), "{at}");
    }
    let scope = crate::providers::sessions::location_scope("claude", request.location.as_ref());
    let scopes = [scope.unwrap()];
    let undoes = |commit: bool| {
        let runs = [run_id.clone()];
        let ask = crate::undo::Ask {
            runs: &runs,
            files: None,
            back: None,
            commit,
        };
        crate::undo::apply(&data, &id, &scopes, &ask).map(|done| done.undone)
    };
    assert_eq!(undoes(false), Ok(false));

    // Its work is committed and merged, and the worktree goes to another chat, whose file is the same.
    run(&at, &["commit", "-qam", "after"]);
    kept.closes(&id, 0);
    tend(kept.app()).await;
    assert_eq!(kept.free(), 1);
    assert_eq!(
        undoes(true),
        Err("The working folder is unavailable".into())
    );
    let other = kept.begins(json!({})).await;
    assert_eq!(kept.works_in(&other), at);
    std::fs::write(at.join("app/main.txt"), "after\n").unwrap();
    assert_eq!(
        undoes(true),
        Err("The working folder is unavailable".into())
    );
    assert_eq!(read(at.join("app/main.txt")).as_deref(), Some("after\n"));

    // The chat comes back to another one, where its file is as it left it.
    kept.changes(&id, "archived", json!(false));
    kept.replies(&id, &path, Value::Null)
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert_ne!(kept.works_in(&id), at);
    assert_eq!(undoes(true), Ok(true));
    assert_eq!(read(&file).as_deref(), Some("one\n"));
    assert_eq!(read(at.join("app/main.txt")).as_deref(), Some("after\n"));
}

/// One of a worktree of its own, in the folder that leads to one of those chats have by turns since.
#[tokio::test]
async fn undo_goes_on_where_a_chat_began_before_its_project_reused_any() {
    use crate::protocol::file_changes::{Edit, FilePatch, Hunk, Snapshot};
    let Some(kept) = Kept::new(false).await else {
        return;
    };
    let data = kept.records().parent().unwrap().to_path_buf();
    let id = kept.begins(json!({})).await;
    let own = PathBuf::from(kept.record(&id).root);
    let file = own.join("app/main.txt");
    std::fs::write(&file, "after\n").unwrap();
    let hunk = Hunk {
        old_start: 1,
        old_lines: 1,
        new_start: 1,
        new_lines: 1,
        lines: vec!["-one".into(), "+after".into()],
    };
    let snapshot = Snapshot {
        revision: 1,
        edits: vec![Edit {
            id: "edit".into(),
            files: vec![FilePatch {
                path: file.to_string_lossy().into_owned(),
                previous_path: None,
                kind: "modified".into(),
                hunks: Some(vec![hunk]),
            }],
        }],
    };
    let request = kept.request(&id, &own.to_string_lossy(), Value::Null);
    crate::undo::capture(kept.app(), &request, &snapshot)
        .await
        .unwrap();
    run(&own, &["commit", "-qam", "after"]);
    kept.closes(&id, 0);
    assert_eq!(kept.cleans().await["removed"], 1);
    kept.reuses(true).await;
    kept.goes_on(&id).await;
    let at = kept.works_in(&id);
    assert_ne!(at, own);
    let scope = crate::providers::sessions::location_scope("claude", request.location.as_ref());
    let scopes = [scope.unwrap()];
    let runs = [request.run_id.clone()];
    for (commit, undone) in [(false, false), (true, true)] {
        let ask = crate::undo::Ask {
            runs: &runs,
            files: None,
            back: None,
            commit,
        };
        let done = crate::undo::apply(&data, &id, &scopes, &ask).map(|done| done.undone);
        assert_eq!(done, Ok(undone));
    }
    assert_eq!(read(at.join("app/main.txt")).as_deref(), Some("one\n"));
    // It is kept by the chat's own folder from then on.
    let saved = read(data.join("undo").join(format!("{}.json", request.run_id))).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    let (root, real) = (
        Path::new(saved["root"].as_str().unwrap()),
        std::fs::canonicalize,
    );
    assert_eq!(
        real(root.parent().unwrap()).unwrap(),
        real(own.parent().unwrap()).unwrap()
    );
    assert_eq!(root.file_name(), own.file_name(), "{}", root.display());
}

/// A screen runs its commands where the chat's files are by then, and so does a file a draft mentions lead there.
#[tokio::test]
async fn what_is_kept_of_a_chat_leads_to_its_own_files() {
    use crate::screens::{mcp::Unlaunched, tools, Screens};
    let Some(kept) = Kept::new(true).await else {
        return;
    };
    let data = kept.records().parent().unwrap().to_path_buf();
    let id = kept.begins(json!({})).await;
    let at = kept.works_in(&id);
    let path = Path::new(&kept.record(&id).root).join("app");
    let request = kept.request(&id, &path.to_string_lossy(), Value::Null);
    let names = || {
        let location = request.location.as_ref().unwrap();
        crate::worktrees::names_of(&data, location).unwrap()
    };
    let real = |at: &Path| at.join("app/main.txt").to_string_lossy().into_owned();
    let mention = names().outward(&real(&at)).into_owned();

    let screens = Arc::new(Screens::default());
    let context = tools::Context::for_test(data.clone(), screens.clone(), &request);
    let (shell, script) = match cfg!(windows) {
        true => (
            "powershell",
            r"Get-Content -LiteralPath .\main.txt; (Get-Location).Path",
        ),
        false => ("bash", "cat main.txt; pwd"),
    };
    let screen = json!({"title": "The file", "html": "<p>Here</p>",
        "actions": [{"name": "read", "shell": shell, "script": script}]});
    let screen = tools::saves_for_test(&context, &screen).await.unwrap();
    let prints = async || {
        let asked = json!({"op": "run", "id": screen, "action": "read", "params": {}});
        let asked = serde_json::from_value(asked).unwrap();
        let root = data.join("screens");
        let done = screens
            .handle(root, "test".into(), &Unlaunched, asked)
            .await;
        let said = done.unwrap()["stdout"].as_str().unwrap().to_owned();
        let mut lines = said.lines().map(|line| line.trim().to_owned());
        (lines.next().unwrap(), PathBuf::from(lines.next().unwrap()))
    };
    // It runs by the worktree's own name: a build that is told the chat's name of it builds everything again.
    let runs_in = |there: &Path, at: &Path| {
        let app = Path::new(at.file_name().unwrap()).join("app");
        let real = |path: &Path| std::fs::canonicalize(path).unwrap();
        there.ends_with(app) && real(there) == real(&at.join("app"))
    };
    let (says, there) = prints().await;
    assert_eq!(says, "one");
    assert!(runs_in(&there, &at), "{}", there.display());

    // Another chat has the worktree, and this one another.
    kept.closes(&id, 0);
    tend(kept.app()).await;
    let other = kept.begins(json!({})).await;
    assert_eq!(kept.works_in(&other), at);
    std::fs::write(at.join("app/main.txt"), "another's\n").unwrap();
    kept.goes_on(&id).await;
    let now = kept.works_in(&id);
    assert_ne!(now, at);
    let (says, there) = prints().await;
    assert_eq!(says, "one");
    assert!(runs_in(&there, &now), "{}", there.display());
    assert_eq!(names().inward(&mention), real(&now));
}

/// What a clean-up finds of the worktrees somebody really has, as if all their chats were closed, and how long the
/// look at them takes. It changes nothing.
#[tokio::test]
#[ignore = "reads the worktrees of the app data AGENT_STUDIO_WORKTREES_PROBE names"]
async fn real_worktrees_tell_what_they_hold() {
    use futures_util::StreamExt;
    let Ok(data) = std::env::var("AGENT_STUDIO_WORKTREES_PROBE") else {
        return;
    };
    let began = Instant::now();
    let records = chats::all(&Path::new(&data).join("chat-worktrees")).into_iter();
    let there = records.filter(|(_, own)| is_there(own) && own.place() == Place::Here);
    let read = there.map(|(_, record)| async move {
        let (place, at, began) = (record.place(), record.at().to_owned(), Instant::now());
        let work = chats::work(&place, &at, Some(&record)).await;
        let own = chats::own_of(&place, &record, &at).await;
        let own = own.map(|own| own.files).unwrap_or_default();
        let bytes = room::taken(&place, &at, own.clone()).await;
        (at, work, own, bytes, began.elapsed())
    });
    let read: Vec<_> = futures_util::stream::iter(read)
        .buffer_unordered(4)
        .collect()
        .await;
    let (mut finished, mut frees) = (0, 0);
    for (at, work, own, bytes, took) in &read {
        let (bytes, stays) = bytes.unwrap_or_default();
        if work == &Ok(None) {
            (finished, frees) = (finished + 1, frees + bytes - stays);
        }
        let name = at.rsplit(['/', '\\']).next().unwrap_or(at);
        println!(
            "{name}: {work:?}, {} MB, {} MB stay ({}), {took:?}",
            bytes >> 20,
            stays >> 20,
            own.join(", ")
        );
    }
    println!(
        "{finished} of {} hold nothing, {} MB, in {:?}",
        read.len(),
        frees >> 20,
        began.elapsed()
    );
}
