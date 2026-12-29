//! What a change must not do: lose a text on its way, reach what is somebody else's, or take back what came
//! since. Each of these a review of 2026-12-27 found.
use super::*;
use crate::linking::{make_link, remove_link};

const CHANGED: &str = "Changed meanwhile.";
const THERE: &str = "There is one of this name.";
const LINK: &str = "It is a link to a file elsewhere.";
const UNREAD: &str = "It could not be read.";
const MORE: &str = "There are other changes by now.";
const DRAWS: &str = "home/.claude/skills/draw/SKILL.md";

impl Computer {
    fn path(&self, path: &str) -> std::path::PathBuf {
        let path = path.replace('/', std::path::MAIN_SEPARATOR_STR);
        self.dir.path().join(path)
    }

    /// What a change left as it is, and why.
    fn left(done: &Value) -> Vec<&str> {
        names(&done["left"], "why")
    }

    /// The steps of a change as they were written down.
    fn steps(&self, id: &Value) -> Vec<Value> {
        let folder = self.path("data/context-undo").join(id.as_str().unwrap());
        let text = std::fs::read_to_string(folder.join("steps.jsonl")).unwrap();
        let lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
        lines.collect()
    }

    async fn undo(&self, id: &Value) -> Value {
        self.ask(json!({"op": "undo", "id": id})).await.unwrap()
    }

    /// The memories of the project that is gone, as a look told them.
    fn gone(look: &Value) -> Value {
        json!({"path": look["gone"][0]["path"], "was": look["gone"][0]["version"]})
    }

    fn settings(&self) -> Value {
        serde_json::from_str(&self.read("home/.claude/settings.json").unwrap()).unwrap()
    }

    /// Has an agent asked about all of a project, and answers the id of that with the folder of its copies.
    async fn asks(&self, request: Value) -> (String, std::path::PathBuf) {
        let asked = self.ask(request).await.unwrap();
        let id = asked["id"].as_str().unwrap().to_owned();
        let folder = Path::new(asked["folder"].as_str().unwrap()).join(&id);
        (id, folder)
    }

    async fn accepts(&self, id: &str, read: &Value) -> Result<Value, String> {
        let changes: Vec<&Value> = read["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|own| &own["id"])
            .collect();
        self.ask(json!({"op": "accept", "id": id, "changes": changes}))
            .await
    }
}

/// A memory joined with another would be lost, were its text gone where the other could not be written.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_fails_on_its_way_leaves_all_as_it_was() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let copy = |name: &str| folder.join("files/app/memory").join(name);
    std::fs::write(copy("builds.md"), "Run make and make test.").unwrap();
    std::fs::write(copy("new.md"), "New.").unwrap();
    std::fs::remove_file(copy("tests.md")).unwrap();
    std::fs::write(
        folder.join("proposal.json"),
        json!({"changes": [{"title": "Join them", "files": ["app/memory/builds.md", "app/memory/new.md", "app/memory/tests.md"], "skills": {"draw": "off"}}]}).to_string(),
    )
    .unwrap();
    // The last part of it cannot be made: somebody is in the middle of writing the settings.
    own.write("home/.claude/settings.json", "{ \"model\"");
    let new = own.memory("work/app", "new.md");
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let done = own.accepts(&id, &read).await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (
            &json!(0),
            vec!["The settings of the agent could not be read."]
        )
    );
    assert_eq!(own.read(&new), None);
    for (name, text) in [
        ("builds.md", BUILDS),
        ("tests.md", TESTS),
        ("MEMORY.md", LIST),
    ] {
        assert_eq!(
            own.read(&own.memory("work/app", name)).as_deref(),
            Some(text)
        );
    }
    let look = own.look().await;
    assert!(look["undo"].is_null(), "{}", look["undo"]);
    // Nor is any of it where one part is refused before.
    own.write("home/.claude/settings.json", SETTINGS);
    std::fs::create_dir_all(own.path(&new)).unwrap();
    let done = own.accepts(&id, &read).await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(0), vec![UNREAD])
    );
    // Once it can be made, all of it is, and all of it is taken back.
    std::fs::remove_dir(own.path(&new)).unwrap();
    let done = own.accepts(&id, &read).await.unwrap();
    assert_eq!((&done["done"], done["left"].is_null()), (&json!(1), true));
    assert_eq!(own.read(&new).as_deref(), Some("New."));
    assert_eq!(own.read(&own.memory("work/app", "tests.md")), None);
    assert_eq!(own.settings()["skillOverrides"], json!({"draw": "off"}));
    own.ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    for (name, text) in [
        ("builds.md", BUILDS),
        ("tests.md", TESTS),
        ("MEMORY.md", LIST),
    ] {
        assert_eq!(
            own.read(&own.memory("work/app", name)).as_deref(),
            Some(text)
        );
    }
    assert_eq!(own.read(&new), None);
    assert_eq!(
        own.read("home/.claude/settings.json").as_deref(),
        Some(SETTINGS)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_changes_whose_way_back_cannot_be_kept() {
    let own = Computer::new();
    let look = own.look().await;
    // As with a disk that takes nothing more.
    own.write("data/context-undo", "in the way");
    let builds = own.memory("work/app", "builds.md");
    let files = [own.seen(&look, &builds), own.opened(DRAWS).await];
    let done = own
        .ask(json!({"op": "delete", "files": files}))
        .await
        .unwrap();
    assert_eq!(done["done"], 0);
    let left = Computer::left(&done);
    assert!(
        left.len() == 2 && left.iter().all(|why| why.contains("could not be kept")),
        "{done}"
    );
    let seen = own.seen(&look, &builds);
    let written = own
        .ask(json!({"op": "write", "path": seen["path"], "text": "x", "was": seen["was"]}))
        .await;
    assert!(written.unwrap_err().contains("could not be kept"));
    assert_eq!(own.read(&builds).as_deref(), Some(BUILDS));
    assert_eq!(own.read(DRAWS).as_deref(), Some(DRAW));
}

/// On its way to another disk, and back, a folder is copied. An app that ends at any step of that leaves all of
/// it at one of the two places that were written down.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_comes_back_from_whichever_step_it_was_at() {
    let own = Computer::new();
    let there = own.path("home/.claude/skills/draw");
    for step in [
        "copied",
        "half gone",
        "half copied",
        "written since",
        "back",
    ] {
        own.look().await;
        let seen = own.opened(DRAWS).await;
        let done = own.ask(json!({"op": "delete", "files": [seen]})).await;
        let done = done.unwrap();
        assert_eq!((&done["done"], there.exists()), (&json!(1), false));
        let took = own.steps(&done["undo"]).remove(0);
        let kept = own
            .path("data/context-undo")
            .join(done["undo"].as_str().unwrap());
        let kept = kept.join(took[1]["at"].as_str().unwrap());
        let aside = there.with_file_name(took[1]["aside"].as_str().unwrap());
        match step {
            // All of it was there, and what it was copied from yet to go.
            "half gone" => {
                std::fs::create_dir_all(aside.join("more")).unwrap();
                std::fs::write(aside.join("more").join("pens.md"), "Pens.").unwrap();
            }
            "half copied" => std::fs::rename(&kept, &aside).unwrap(),
            // What somebody made of that since is theirs.
            "written since" => {
                std::fs::create_dir(&aside).unwrap();
                std::fs::write(aside.join("SKILL.md"), "Mine by now.").unwrap();
            }
            // It came back whole, and the app ended before what was kept of it went.
            "back" => {
                std::fs::create_dir_all(there.join("more")).unwrap();
                for name in ["SKILL.md", "more/pens.md"] {
                    std::fs::copy(kept.join(name), there.join(name)).unwrap();
                }
                let undone = own.undo(&done["undo"]).await;
                assert_eq!(
                    (&undone["done"], undone["left"].is_null()),
                    (&json!(1), true)
                );
                assert_eq!(own.read(DRAWS).as_deref(), Some(DRAW));
                assert!(!kept.exists() && own.look().await["undo"].is_null());
                continue;
            }
            _ => {}
        }
        // One somebody made there since stays, and what was there can still come back.
        own.write(DRAWS, "Theirs.");
        let undone = own.undo(&done["undo"]).await;
        assert_eq!(
            (&undone["done"], Computer::left(&undone)),
            (&json!(0), vec![THERE]),
            "{step}"
        );
        assert_eq!(own.read(DRAWS).as_deref(), Some("Theirs."), "{step}");
        std::fs::remove_dir_all(&there).unwrap();
        let undone = own.undo(&done["undo"]).await;
        assert_eq!(
            (&undone["done"], undone["left"].is_null()),
            (&json!(1), true),
            "{step}"
        );
        assert_eq!(own.read(DRAWS).as_deref(), Some(DRAW), "{step}");
        let pens = own.read("home/.claude/skills/draw/more/pens.md");
        assert_eq!(pens.as_deref(), Some("Pens."), "{step}");
        assert!(!kept.exists(), "{step}");
        assert_eq!(aside.exists(), step == "written since", "{step}");
        if aside.exists() {
            // It is no skill of its own meanwhile.
            let look = own.look().await;
            let skills = names(&look["items"], "path").into_iter();
            assert_eq!(skills.filter(|path| path.contains("/skills/.")).count(), 0);
            std::fs::remove_dir_all(&aside).unwrap();
        }
    }
    // Where it is at neither, that is said, and nothing passes for taken back.
    own.look().await;
    let seen = own.opened(DRAWS).await;
    let done = own.ask(json!({"op": "delete", "files": [seen]})).await;
    let done = done.unwrap();
    let kept = own
        .path("data/context-undo")
        .join(done["undo"].as_str().unwrap());
    std::fs::remove_dir_all(kept.join("0")).unwrap();
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        Computer::left(&undone),
        ["What was there is not to be found."]
    );
    assert_eq!(own.look().await["undo"][0]["id"], done["undo"]);
}

/// A file nobody can read just now, as one another program holds, is not gone.
#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_read_is_not_taken_for_gone() {
    let own = Computer::new();
    let look = own.look().await;
    let (here, there) = (
        own.memory("work/app", "builds.md"),
        own.memory("work/other", "builds.md"),
    );
    let files = [own.seen(&look, &here)];
    let done = own
        .ask(json!({"op": "move", "files": files, "to": own.at("work/other")}))
        .await
        .unwrap();
    // A folder is read by nobody as a file.
    std::fs::remove_file(own.path(&there)).unwrap();
    std::fs::create_dir(own.path(&there)).unwrap();
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        (&undone["done"], Computer::left(&undone)),
        (&json!(0), vec![UNREAD])
    );
    assert_eq!(own.read(&here), None);
    std::fs::remove_dir(own.path(&there)).unwrap();
    own.write(&there, BUILDS);
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        (&undone["done"], undone["left"].is_null()),
        (&json!(1), true)
    );
    assert_eq!(own.read(&here).as_deref(), Some(BUILDS));
    assert_eq!(own.read(&there), None);
}

/// Neither are the steps of a change that say nothing any more.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_whose_steps_are_broken_stays_to_be_taken_back() {
    let own = Computer::new();
    let look = own.look().await;
    let (builds, tests) = (
        own.memory("work/app", "builds.md"),
        own.memory("work/app", "tests.md"),
    );
    let files = [own.seen(&look, &builds), own.seen(&look, &tests)];
    let done = own.ask(json!({"op": "delete", "files": files})).await;
    let id = done.unwrap()["undo"].clone();
    let steps = own.path("data/context-undo").join(id.as_str().unwrap());
    let steps = steps.join("steps.jsonl");
    let text = std::fs::read_to_string(&steps).unwrap();
    std::fs::write(&steps, format!("broken\n{text}")).unwrap();
    let undone = own.ask(json!({"op": "undo", "id": id})).await;
    assert_eq!(undone.unwrap_err(), "This change is not known.");
    assert_eq!(own.read(&builds), None);
    std::fs::write(&steps, text).unwrap();
    assert_eq!(own.undo(&id).await["done"], 2);
}

/// What was the user's own may be somebody else's by now, by a link in its place.
#[tokio::test(flavor = "multi_thread")]
async fn undo_writes_nothing_a_link_leads_to_since() {
    let own = Computer::new();
    let look = own.look().await;
    let seen = own.seen(&look, DRAWS);
    let done = own
        .ask(json!({"op": "write", "path": seen["path"], "text": "Mine.", "was": seen["was"]}))
        .await
        .unwrap();
    let (skill, elsewhere) = (own.path("home/.claude/skills/draw"), own.path("elsewhere"));
    std::fs::rename(&skill, &elsewhere).unwrap();
    make_link(&elsewhere, &skill, true).unwrap();
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        (&undone["done"], Computer::left(&undone)),
        (&json!(0), vec![LINK])
    );
    assert_eq!(own.read("elsewhere/SKILL.md").as_deref(), Some("Mine."));
}

/// A folder on the way to a file may be another's by now, whose files are not the project's.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_folder_on_the_way_leads_to_since_is_not_written() {
    let own = Computer::new();
    let look = own.look().await;
    let further = "work/app/src/CLAUDE.md";
    let seen = own.seen(&look, further);
    let write = |text: &str, was: &Value| {
        own.ask(json!({"op": "write", "path": seen["path"], "text": text, "was": was}))
    };
    let done = write("Mine.", &seen["was"]).await.unwrap();
    let (src, elsewhere) = (own.path("work/app/src"), own.path("elsewhere"));
    std::fs::rename(&src, &elsewhere).unwrap();
    make_link(&elsewhere, &src, true).unwrap();
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        (&undone["done"], Computer::left(&undone)),
        (&json!(0), vec![LINK])
    );
    assert_eq!(write("More.", &done["version"]).await.unwrap_err(), LINK);
    assert_eq!(own.read("elsewhere/CLAUDE.md").as_deref(), Some("Mine."));
    // Nor is one that is gone put where another folder of the project is by now.
    remove_link(&src).unwrap();
    std::fs::rename(&elsewhere, &src).unwrap();
    let request = json!({"op": "delete", "files": [own.seen(&own.look().await, further)]});
    let done = own.ask(request).await.unwrap();
    std::fs::rename(&src, &elsewhere).unwrap();
    std::fs::create_dir(own.path("work/app/shared")).unwrap();
    make_link(&own.path("work/app/shared"), &src, true).unwrap();
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(Computer::left(&undone), [LINK]);
    assert_eq!(own.read("work/app/shared/CLAUDE.md"), None);
    // What an agent has for itself in a project may lie elsewhere, as in a repository of its own.
    let rules = "work/app/.claude/CLAUDE.md";
    own.write(rules, "Ours.");
    std::fs::rename(own.path("work/app/.claude"), own.path("dotfiles")).unwrap();
    make_link(&own.path("dotfiles"), &own.path("work/app/.claude"), true).unwrap();
    let seen = own.seen(&own.look().await, rules);
    let request = json!({"op": "write", "path": seen["path"], "text": "x", "was": seen["was"]});
    own.ask(request).await.unwrap();
    assert_eq!(own.read("dotfiles/CLAUDE.md").as_deref(), Some("x"));
}

/// A file that is a link is another by another name, also where that lies beside it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_a_link_is_never_written() {
    let own = Computer::new();
    let look = own.look().await;
    let (claude, other) = ("work/app/CLAUDE.md", "work/app/docs/other.md");
    let seen = own.seen(&look, claude);
    let write = |text: &str, was: &Value| {
        own.ask(json!({"op": "write", "path": seen["path"], "text": text, "was": was}))
    };
    let done = write("Mine.", &seen["was"]).await.unwrap();
    std::fs::create_dir(own.path("work/app/docs")).unwrap();
    std::fs::rename(own.path(claude), own.path(other)).unwrap();
    // Windows lets only some make a link to a file, and everybody one to a folder, which is no file to write.
    let file = make_link(&own.path(other), &own.path(claude), false);
    let why = match file {
        Ok(()) => LINK,
        Err(_) => "This file is not there any more.",
    };
    if why != LINK {
        make_link(&own.path("work/app/docs"), &own.path(claude), true).unwrap();
    }
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        (&undone["done"], Computer::left(&undone)),
        (&json!(0), vec![LINK])
    );
    assert_eq!(write("Yours.", &done["version"]).await.unwrap_err(), why);
    assert_eq!(own.read(other).as_deref(), Some("Mine."));
}

/// Taking a switch back goes to the settings that were changed and to no others.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_is_taken_back_where_it_was_made() {
    let own = Computer::new();
    let look = own.look().await;
    let files = json!([own.shown(&look, DRAWS)]);
    let done = own
        .ask(json!({"op": "switch", "files": files, "to": "off"}))
        .await
        .unwrap();
    // The folder of another computer's stands in its place since, with the same in it.
    std::fs::rename(own.path("home/.claude"), own.path("theirs")).unwrap();
    make_link(&own.path("theirs"), &own.path("home/.claude"), true).unwrap();
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        Computer::left(&undone),
        ["The settings of the agent are another file by now."]
    );
    assert_eq!(own.settings()["skillOverrides"], json!({"draw": "off"}));
}

/// Settings that were made for a switch are the same ones once they are there.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_that_made_the_settings_is_taken_back() {
    let own = Computer::new();
    std::fs::remove_file(own.path("home/.claude/settings.json")).unwrap();
    let files = json!([own.shown(&own.look().await, DRAWS)]);
    let request = json!({"op": "switch", "files": files, "to": "off"});
    let done = own.ask(request).await.unwrap();
    assert_eq!(own.settings(), json!({"skillOverrides": {"draw": "off"}}));
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        (&undone["done"], undone["left"].is_null()),
        (&json!(1), true),
        "{undone}"
    );
    assert_eq!(own.settings(), json!({}));
}

/// What was let go of for a project that is gone comes back to its own folder, and to no other project's.
#[tokio::test(flavor = "multi_thread")]
async fn memories_come_back_to_their_own_folder_alone() {
    let own = Computer::new();
    let gone = Computer::gone(&own.look().await);
    let done = own.ask(json!({"op": "drop", "folders": [gone]})).await;
    let done = done.unwrap();
    assert_eq!(done["done"], 1);
    let list = own.memory("work/gone", "MEMORY.md");
    let folder = own.path(list.rsplit_once("/memory/").unwrap().0);
    let theirs = folder.with_file_name("another-project");
    std::fs::create_dir(&theirs).unwrap();
    std::fs::remove_dir(&folder).unwrap();
    make_link(&theirs, &folder, true).unwrap();
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        (&undone["done"], Computer::left(&undone)),
        (&json!(0), vec![LINK])
    );
    assert_eq!(std::fs::read_dir(&theirs).unwrap().count(), 0);
    remove_link(&folder).unwrap();
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
    let builds = own.memory("work/gone", "builds.md");
    assert_eq!(own.read(&builds).as_deref(), Some(BUILDS));
}

/// A link to what is kept of a folder is not that folder, and what is kept stays.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_kept_is_not_taken_for_what_leads_to_it() {
    let own = Computer::new();
    own.look().await;
    let request = json!({"op": "delete", "files": [own.opened(DRAWS).await]});
    let done = own.ask(request).await.unwrap();
    let kept = own.path("data/context-undo");
    let kept = kept.join(done["undo"].as_str().unwrap()).join("0");
    own.write(DRAWS, DRAW);
    let more = own.path("home/.claude/skills/draw/more");
    make_link(&kept.join("more"), &more, true).unwrap();
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        (&undone["done"], Computer::left(&undone)),
        (&json!(0), vec![THERE])
    );
    let pens = std::fs::read_to_string(kept.join("more/pens.md"));
    assert_eq!(pens.unwrap(), "Pens.");
}

/// Nobody takes back a change that is yet to end, and none is told to have been cut short for that.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_under_way_waits_for_its_end() {
    let own = Computer::new();
    let look = own.look().await;
    let seen = own.seen(&look, "home/.claude/CLAUDE.md");
    let request = json!({"op": "write", "path": seen["path"], "text": "x", "was": seen["was"]});
    let done = own.ask(request).await.unwrap();
    // As it is called until it ends.
    let folder = format!("data/context-undo/{}", done["undo"].as_str().unwrap());
    let head = own.read(&format!("{folder}/change.json")).unwrap();
    let head = head.replace("Changed CLAUDE.md", change::CUT_SHORT);
    own.write(&format!("{folder}/change.json"), &head);
    let of = Where::new(own.app.clone(), own.id.clone()).unwrap();
    let turn = Turn::new(&of).await;
    assert!(own.look().await["undo"].is_null());
    let undo = tokio::time::timeout(Duration::from_millis(200), own.undo(&done["undo"]));
    assert!(undo.await.is_err());
    drop(turn);
    let look = own.look().await;
    assert_eq!(names(&look["undo"], "says"), [change::CUT_SHORT]);
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
}

/// The memories a link leads to are of the project they lie with, whatever the link is called.
#[tokio::test(flavor = "multi_thread")]
async fn memories_behind_a_link_are_nobody_s_to_drop() {
    let own = Computer::new();
    let look = own.look().await;
    let gone = Computer::gone(&look);
    let folder = |project: &str| {
        let list = own.memory(project, "MEMORY.md");
        own.path(list.rsplit_once("/memory/").unwrap().0)
    };
    let (left, theirs) = (folder("work/gone"), folder("work/app"));
    std::fs::rename(&left, own.path("elsewhere")).unwrap();
    make_link(&theirs, &left, true).unwrap();
    let done = own.ask(json!({"op": "drop", "folders": [gone]})).await;
    assert_eq!(done.unwrap()["done"], 0);
    assert!(own.look().await["gone"].as_array().unwrap().is_empty());
    assert_eq!(
        own.read(&own.memory("work/app", "builds.md")).as_deref(),
        Some(BUILDS)
    );
}

/// Whoever lets go of memories knows what else lies with them.
#[tokio::test(flavor = "multi_thread")]
async fn what_lies_with_the_memories_of_a_project_is_told() {
    let own = Computer::new();
    own.write(&own.memory("work/gone", "deep/plan.pdf"), "%PDF");
    let look = own.look().await;
    let gone = &look["gone"][0];
    assert_eq!((&gone["files"], &gone["others"]), (&json!(2), &json!(1)));
}

/// What a file says is taken out, saved, and gone on with.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_says_nothing_is_written_in_again() {
    let own = Computer::new();
    let builds = own.memory("work/app", "builds.md");
    let seen = own.seen(&own.look().await, &builds);
    let write = |text: &str, was: &Value| {
        own.ask(json!({"op": "write", "path": seen["path"], "text": text, "was": was}))
    };
    let done = write("", &seen["was"]).await.unwrap();
    own.look().await;
    write("Anew.", &done["version"]).await.unwrap();
    assert_eq!(own.read(&builds).as_deref(), Some("Anew."));
}

/// The list of a sub-agent is read as that begins: no chat has it.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_of_a_sub_agent_is_no_part_of_a_start() {
    let own = Computer::new();
    let before = own.look().await["projects"][0]["claudeStart"]["lists"].clone();
    let list = "work/app/.claude/agent-memory/helper/MEMORY.md";
    own.write(list, LIST);
    let look = own.look().await;
    assert_eq!(own.file(&look, list)["loads"], "look");
    assert_eq!(look["projects"][0]["claudeStart"]["lists"], before);
}

/// What came into a folder after its reader saw it goes with nothing they said yes to.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_goes_with_what_its_reader_saw_and_no_more() {
    let own = Computer::new();
    let look = own.look().await;
    let (seen, gone) = (own.opened(DRAWS).await, Computer::gone(&look));
    // Nobody saw all it holds.
    let unseen = own.seen(&look, DRAWS);
    let (pens, note) = (
        "home/.claude/skills/draw/more/pens.md",
        own.memory("work/gone", "deep/three.md"),
    );
    let delete = |files: Value| own.ask(json!({"op": "delete", "files": files}));
    assert_eq!(
        Computer::left(&delete(json!([unseen])).await.unwrap()),
        [CHANGED]
    );
    own.write(pens, "More pens.");
    own.write(&note, "Three.");
    // Files that are looked through anew once more were changed all the same.
    let after = own.look().await;
    let done = delete(json!([seen])).await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(0), vec![CHANGED])
    );
    let done = own.ask(json!({"op": "drop", "folders": [gone]})).await;
    let done = done.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(0), vec![CHANGED])
    );
    assert_eq!(own.read(pens).as_deref(), Some("More pens."));
    assert_eq!(own.read(&note).as_deref(), Some("Three."));
    let done = delete(json!([own.opened(DRAWS).await])).await.unwrap();
    assert_eq!((&done["done"], done["left"].is_null()), (&json!(1), true));
    let gone = Computer::gone(&after);
    let done = own.ask(json!({"op": "drop", "folders": [gone]})).await;
    assert_eq!(done.unwrap()["done"], 1);
    assert_eq!(own.read(&note), None);
}

/// An app that ends in the middle of a change left the steps it was at behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_was_cut_short_is_taken_back_as_far_as_it_came() {
    let own = Computer::new();
    let look = own.look().await;
    let (builds, tests) = (
        own.memory("work/app", "builds.md"),
        own.memory("work/app", "tests.md"),
    );
    let files = [own.seen(&look, &builds), own.seen(&look, &tests)];
    let done = own
        .ask(json!({"op": "delete", "files": files}))
        .await
        .unwrap();
    let id = done["undo"].as_str().unwrap();
    // The last of its steps was only written down, and one more not even that.
    let steps = own.path("data/context-undo").join(id).join("steps.jsonl");
    let mut text = std::fs::read_to_string(&steps).unwrap();
    text.push_str("[2,{\"did\":\"dele");
    std::fs::write(&steps, text).unwrap();
    own.write(&tests, TESTS);
    let undone = own.ask(json!({"op": "undo", "id": id})).await.unwrap();
    assert_eq!(
        (&undone["done"], undone["left"].is_null()),
        (&json!(2), true)
    );
    for (name, text) in [
        ("builds.md", BUILDS),
        ("tests.md", TESTS),
        ("MEMORY.md", LIST),
    ] {
        assert_eq!(
            own.read(&own.memory("work/app", name)).as_deref(),
            Some(text)
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_link_leads_to_elsewhere_stays_as_it_is() {
    let own = Computer::new();
    own.write("elsewhere/one/SKILL.md", "---\nname: one\n---\nTheirs.");
    make_link(
        &own.path("elsewhere/one"),
        &own.path("home/.claude/skills/one"),
        true,
    )
    .unwrap();
    // All of them may lie elsewhere together, as those kept in a repository do.
    std::fs::rename(own.path("home/.claude"), own.path("dotfiles")).unwrap();
    make_link(&own.path("dotfiles"), &own.path("home/.claude"), true).unwrap();
    let look = own.look().await;
    let linked = "home/.claude/skills/one/SKILL.md";
    let seen = own.seen(&look, linked);
    let done = own
        .ask(json!({"op": "delete", "files": [seen, own.opened(DRAWS).await]}))
        .await
        .unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(1), vec![LINK])
    );
    let written = own
        .ask(json!({"op": "write", "path": seen["path"], "text": "x", "was": seen["was"]}))
        .await;
    assert_eq!(written.unwrap_err(), LINK);
    assert!(own
        .read("elsewhere/one/SKILL.md")
        .unwrap()
        .ends_with("Theirs."));
    assert!(own.path(linked).exists() && !own.path("dotfiles/skills/draw").exists());
    own.ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    assert_eq!(
        own.read("dotfiles/skills/draw/SKILL.md").as_deref(),
        Some(DRAW)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_memories_of_a_project_that_is_back_stay() {
    let own = Computer::new();
    let folder = Computer::gone(&own.look().await);
    let gone = own.memory("work/gone", "builds.md");
    std::fs::create_dir_all(own.path("work/gone")).unwrap();
    // The look they were told in is still the last one.
    let done = own.ask(json!({"op": "drop", "folders": [folder]})).await;
    let done = done.unwrap();
    assert_eq!((&done["done"], Computer::left(&done).len()), (&json!(0), 1));
    assert_eq!(own.read(&gone).as_deref(), Some(BUILDS));
}

/// What belongs together is taken back whole or not at all, and the rest of a change without it.
#[tokio::test(flavor = "multi_thread")]
async fn undo_takes_back_what_nobody_changed_since() {
    let own = Computer::new();
    let look = own.look().await;
    let here = |name: &str| own.memory("work/app", name);
    let there = |name: &str| own.memory("work/other", name);
    let files = [
        own.seen(&look, &here("builds.md")),
        own.seen(&look, &here("tests.md")),
    ];
    let done = own
        .ask(json!({"op": "move", "files": files, "to": own.at("work/other")}))
        .await
        .unwrap();
    assert_eq!(done["done"], 2);
    own.write(&there("tests.md"), "Theirs.");
    let undo = json!({"op": "undo", "id": done["undo"]});
    let undone = own.ask(undo.clone()).await.unwrap();
    assert_eq!(
        (&undone["done"], Computer::left(&undone)),
        (&json!(1), vec![CHANGED])
    );
    assert_eq!(own.read(&here("builds.md")).as_deref(), Some(BUILDS));
    assert_eq!(
        (own.read(&there("builds.md")), own.read(&here("tests.md"))),
        (None, None)
    );
    assert_eq!(own.read(&there("tests.md")).as_deref(), Some("Theirs."));
    let lists = (own.read(&here("MEMORY.md")), own.read(&there("MEMORY.md")));
    let tests = "- [Tests](tests.md) \u{2014} how to test\n";
    assert_eq!(lists.0, Some(LIST.replace(tests, "")));
    assert_eq!(lists.1, Some(format!("- [One](one.md)\n{tests}")));
    // The rest of it can still be, once nothing stands in its way.
    own.write(&there("tests.md"), TESTS);
    let undone = own.ask(undo.clone()).await.unwrap();
    assert_eq!(
        (&undone["done"], undone["left"].is_null()),
        (&json!(1), true)
    );
    assert_eq!(own.read(&here("tests.md")).as_deref(), Some(TESTS));
    // Whichever of the two came back first.
    let list = own.read(&here("MEMORY.md")).unwrap();
    assert_eq!((list.len(), list.contains(tests)), (LIST.len(), true));
    let list = own.read(&there("MEMORY.md")).unwrap();
    assert_eq!(list.trim_end(), "- [One](one.md)");
    assert!(own.ask(undo).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_gets_no_line_it_has() {
    let own = Computer::new();
    let look = own.look().await;
    let builds = own.memory("work/app", "builds.md");
    let done = own
        .ask(json!({"op": "list", "files": [own.seen(&look, &builds)]}))
        .await
        .unwrap();
    assert_eq!((&done["done"], done["undo"].is_null()), (&json!(0), true));
    assert_eq!(Computer::left(&done), ["It is in the list by now."]);
    let list = own.memory("work/app", "MEMORY.md");
    assert_eq!(own.read(&list).as_deref(), Some(LIST));
    // What it says of a memory is what that said as its reader saw it, and the lists of Codex are its own.
    let (lost, theirs) = (
        own.memory("work/app", "lost.md"),
        "home/.codex/memories/note.md",
    );
    own.write(theirs, "Theirs.");
    let look = own.look().await;
    let files = [
        own.seen(&look, &lost),
        own.seen(&look, theirs),
        own.seen(&look, &list),
    ];
    own.write(&lost, "---\ndescription: Another by now\n---\n");
    let done = own.ask(json!({"op": "list", "files": files})).await;
    assert_eq!(
        Computer::left(&done.unwrap()),
        [
            crate::memories::files::CHANGED,
            "Its agent keeps the list of these.",
            "Its agent keeps the list of these."
        ]
    );
    assert_eq!(own.read(&list).as_deref(), Some(LIST));
    assert_eq!(own.read("home/.codex/memories/MEMORY.md"), None);
}

/// A memory that says nothing yet is there all the same: what names it leads somewhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_to_a_file_that_says_nothing_yet_stays() {
    let own = Computer::new();
    let (list, new) = (
        own.memory("work/app", "MEMORY.md"),
        own.memory("work/app", "new.md"),
    );
    own.write(&new, "");
    let named = format!("{LIST}- [New](new.md) \u{2014} to be written\n- [Gone](gone.md)\n");
    own.write(&list, &named);
    let look = own.look().await;
    assert_eq!(own.file(&look, &list)["flags"], json!(["dead"]));
    let opened = own.ask(json!({"op": "open", "path": own.at(&list)})).await;
    assert_eq!(opened.unwrap()["dead"], json!(["gone.md"]));
    let done = own
        .ask(json!({"op": "mend", "files": [own.seen(&look, &list)]}))
        .await
        .unwrap();
    assert_eq!(done["done"], 1);
    assert_eq!(
        own.read(&list).unwrap(),
        named.replace("- [Gone](gone.md)\n", "")
    );
}

/// A line that leads to nothing and to a memory there is keeps that one, however it is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_that_leads_to_another_memory_too_stays() {
    let own = Computer::new();
    let list = own.memory("work/app", "MEMORY.md");
    own.write(&list, "- [Old](gone.md), [[builds]]\n- [[gone-note]]\n");
    let seen = own.seen(&own.look().await, &list);
    let done = own.ask(json!({"op": "mend", "files": [seen]})).await;
    assert_eq!(done.unwrap()["done"], 1);
    assert_eq!(own.read(&list).as_deref(), Some("- Old, [[builds]]\n"));
}

/// What a writer types while it is saved goes over what they saved, and never over what another wrote since.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_says_which_version_it_wrote() {
    let own = Computer::new();
    let look = own.look().await;
    let builds = own.memory("work/app", "builds.md");
    let seen = own.seen(&look, &builds);
    let write = |text: &str, was: &Value| {
        own.ask(json!({"op": "write", "path": seen["path"], "text": text, "was": was}))
    };
    let done = write("Mine.", &seen["was"]).await.unwrap();
    own.write(&builds, "Theirs.");
    let late = write("Mine once more.", &done["version"])
        .await
        .unwrap_err();
    assert!(late.contains("changed meanwhile"), "{late}");
    own.write(&builds, "Mine.");
    write("Mine once more.", &done["version"]).await.unwrap();
    assert_eq!(own.read(&builds).as_deref(), Some("Mine once more."));
}

// ── Switches ────────────────────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_changes_the_entries_of_its_own_and_gives_them_back() {
    let own = Computer::new();
    let settings = json!({
        "skillOverrides": {"anthropic-skills:draw": "off", "draw": "name-only", "mine": "off"},
        "claudeMdExcludes": ["**/tone.md", "**/.claude/rules/*.md"],
        "model": "opus",
    });
    own.write("home/.claude/settings.json", &settings.to_string());
    let look = own.look().await;
    let web = "work/app/.claude/rules/web.md";
    assert_eq!(own.file(&look, web)["off"], "off");
    let files = [
        own.shown(&look, DRAWS),
        own.shown(&look, web),
        json!({"path": own.at("none.md"), "name": "none"}),
    ];
    let done = own
        .ask(json!({"op": "switch", "files": files}))
        .await
        .unwrap();
    // The pattern is for more than this rule, so that it is its user's to change.
    let left = Computer::left(&done);
    assert_eq!(
        left[0],
        "Left out by \u{201c}**/.claude/rules/*.md\u{201d} in the settings."
    );
    assert_eq!((&done["done"], left.len()), (&json!(1), 2));
    let mut now = settings.clone();
    now["skillOverrides"] = json!({"mine": "off"});
    assert_eq!(own.settings(), now);
    own.ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    assert_eq!(own.settings(), settings);
}

#[tokio::test(flavor = "multi_thread")]
async fn skills_of_one_name_are_switched_together_or_not_at_all() {
    let own = Computer::new();
    let skill = |project: &str| format!("work/{project}/.claude/skills/deploy/SKILL.md");
    for project in ["app", "other"] {
        own.write(
            &skill(project),
            "---\nname: deploy\ndescription: Deploys.\n---\n",
        );
    }
    let look = own.look().await;
    let seen = |project: &str| own.shown(&look, &skill(project));
    let off = |files: Value| own.ask(json!({"op": "switch", "files": files, "to": "off"}));
    let done = off(json!([seen("app")])).await.unwrap();
    assert_eq!(done["done"], 0);
    assert_eq!(
        Computer::left(&done),
        ["Another skill of this name would be switched with it."]
    );
    assert_eq!(
        own.read("home/.claude/settings.json").as_deref(),
        Some(SETTINGS)
    );
    let both = json!([seen("app"), seen("other")]);
    let done = off(both).await.unwrap();
    assert_eq!((&done["done"], done["left"].is_null()), (&json!(2), true));
    assert_eq!(own.settings()["skillOverrides"], json!({"deploy": "off"}));
}

/// A skill is what its text calls it: called otherwise since, it is another than its reader would switch.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_is_switched_by_the_name_its_reader_saw() {
    let own = Computer::new();
    let seen = own.shown(&own.look().await, DRAWS);
    own.write(DRAWS, &DRAW.replace("draw", "sketch"));
    assert_eq!(own.file(&own.look().await, DRAWS)["name"], "sketch");
    let done = own
        .ask(json!({"op": "switch", "files": [seen], "to": "off"}))
        .await
        .unwrap();
    assert_eq!(Computer::left(&done), ["It is called otherwise by now."]);
    assert_eq!(
        own.read("home/.claude/settings.json").as_deref(),
        Some(SETTINGS)
    );
    // Some have named it by its folder, which goes too as it is switched on.
    let theirs = json!({"skillOverrides": {"draw": "off", "other": "off"}});
    own.write("home/.claude/settings.json", &theirs.to_string());
    let look = own.look().await;
    assert_eq!(own.file(&look, DRAWS)["off"], "off");
    let files = json!([own.shown(&look, DRAWS)]);
    let done = own.ask(json!({"op": "switch", "files": files})).await;
    let done = done.unwrap();
    assert_eq!((&done["done"], done["left"].is_null()), (&json!(1), true));
    assert_eq!(own.settings()["skillOverrides"], json!({"other": "off"}));
    let undone = own.undo(&done["undo"]).await;
    assert_eq!((&undone["done"], own.settings()), (&json!(1), theirs));
}

/// Of several switched at once only those that are what their reader saw count as chosen together.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_called_as_another_by_now_is_not_switched_with_it() {
    let own = Computer::new();
    let look = own.look().await;
    let other = "home/.claude/skills/other/SKILL.md";
    let files = json!([own.shown(&look, DRAWS), own.shown(&look, other)]);
    own.write(other, "---\nname: draw\ndescription: Another.\n---\n");
    own.look().await;
    let done = own
        .ask(json!({"op": "switch", "files": files, "to": "off"}))
        .await
        .unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (
            &json!(0),
            vec![
                "Another skill of this name would be switched with it.",
                "It is called otherwise by now."
            ]
        )
    );
    assert_eq!(
        own.read("home/.claude/settings.json").as_deref(),
        Some(SETTINGS)
    );
}

/// A skill may come, or be called otherwise, since the last look, which stands for some seconds.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_called_so_a_moment_ago_is_not_switched_with_it() {
    const OTHER: &str = "Another skill of this name would be switched with it.";
    let own = Computer::new();
    let look = own.look().await;
    let files = json!([own.shown(&look, DRAWS)]);
    let new = "home/.claude/skills/new/SKILL.md";
    own.write(new, "---\nname: draw\ndescription: Another.\n---\n");
    let request = json!({"op": "switch", "files": files, "to": "off"});
    let done = own.ask(request).await.unwrap();
    assert_eq!(Computer::left(&done), [OTHER]);
    // Nor by what an agent proposes.
    std::fs::remove_dir_all(own.path("home/.claude/skills/new")).unwrap();
    own.look().await;
    let (id, folder) = own.asks(json!({"op": "ask"})).await;
    let says = json!({"changes": [{"title": "Off", "skills": {"draw": "off"}}]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    own.write(new, "---\nname: draw\ndescription: Another.\n---\n");
    let done = own.accepts(&id, &read).await.unwrap();
    assert_eq!(Computer::left(&done), [OTHER]);
    let settings = own.read("home/.claude/settings.json");
    assert_eq!(settings.as_deref(), Some(SETTINGS));
}

/// A folder may be a link by now, whose files are somebody else's, though it is the one all of its kind lie in.
#[tokio::test(flavor = "multi_thread")]
async fn undo_follows_no_link_that_stands_there_since() {
    let own = Computer::new();
    let look = own.look().await;
    let (folder, rule) = ("work/app/.claude/rules", "work/app/.claude/rules/web.md");
    let files = json!([own.seen(&look, rule)]);
    let done = own.ask(json!({"op": "delete", "files": files})).await;
    let done = done.unwrap();
    std::fs::rename(own.path(folder), own.path("work/rules")).unwrap();
    std::fs::create_dir_all(own.path("elsewhere")).unwrap();
    make_link(&own.path("elsewhere"), &own.path(folder), true).unwrap();
    let undone = own.undo(&done["undo"]).await;
    let why = "Its folder leads elsewhere by now.";
    assert_eq!(Computer::left(&undone), [why]);
    assert_eq!(own.read("elsewhere/web.md"), None);
    remove_link(&own.path(folder)).unwrap();
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
    assert!(own.read(rule).is_some());
}

/// Nor does taking a switch back turn a skill on that came since under that name, whatever the last look knew.
#[tokio::test(flavor = "multi_thread")]
async fn undo_turns_no_skill_on_that_came_since() {
    let own = Computer::new();
    let files = json!([own.shown(&own.look().await, DRAWS)]);
    let request = json!({"op": "switch", "files": files, "to": "off"});
    let done = own.ask(request).await.unwrap();
    let off = own.settings();
    let new = "work/app/.claude/skills/draw/SKILL.md";
    // It comes a moment after a look that stands for a while.
    own.look().await;
    own.write(new, DRAW);
    let undone = own.undo(&done["undo"]).await;
    let why = "Another skill is called so by now.";
    assert_eq!(Computer::left(&undone), [why]);
    assert_eq!(own.settings(), off);
    std::fs::remove_file(own.path(new)).unwrap();
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
}

/// What a skill's folder is called may be another skill's name by the time that is taken back.
#[tokio::test(flavor = "multi_thread")]
async fn undo_switches_no_skill_that_came_since() {
    let own = Computer::new();
    own.write(DRAWS, &DRAW.replace("draw", "sketch"));
    let theirs = json!({"skillOverrides": {"draw": "off"}});
    own.write("home/.claude/settings.json", &theirs.to_string());
    let files = json!([own.shown(&own.look().await, DRAWS)]);
    let done = own.ask(json!({"op": "switch", "files": files})).await;
    let done = done.unwrap();
    assert_eq!((&done["done"], own.settings()), (&json!(1), json!({})));
    own.write("home/.claude/skills/new/SKILL.md", DRAW);
    own.look().await;
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        Computer::left(&undone),
        ["Another skill is called so by now."]
    );
    assert_eq!(own.settings(), json!({}));
    std::fs::remove_dir_all(own.path("home/.claude/skills/new")).unwrap();
    own.look().await;
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
    assert_eq!(own.settings(), theirs);
}

/// A proposal may bring a skill called as one it switches: that would be switched with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_a_proposal_brings_is_not_switched_with_another() {
    const OTHER: &str = "Another skill of this name would be switched with it.";
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own.asks(json!({"op": "ask"})).await;
    let new = folder.join("files/app/skills/draw/SKILL.md");
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::write(new, DRAW).unwrap();
    let there = "work/app/.claude/skills/draw/SKILL.md";
    let brings = json!(["app/skills/draw/SKILL.md"]);
    for (says, count) in [
        (
            json!([{"title": "Both", "files": brings, "skills": {"draw": "off"}}]),
            0,
        ),
        (
            json!([{"title": "One", "files": brings}, {"title": "Two", "skills": {"draw": "off"}}]),
            1,
        ),
    ] {
        let says = json!({"changes": says}).to_string();
        std::fs::write(folder.join("proposal.json"), says).unwrap();
        let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
        let done = own.accepts(&id, &read).await.unwrap();
        assert_eq!(
            (&done["done"], Computer::left(&done)),
            (&json!(count), vec![OTHER])
        );
        assert_eq!(own.read(there).is_some(), count == 1);
        let settings = own.read("home/.claude/settings.json");
        assert_eq!(settings.as_deref(), Some(SETTINGS));
    }
}

/// Nor does it come once another of its name was switched: it would be off from its first chat on.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_does_not_come_switched_with_another() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own.asks(json!({"op": "ask"})).await;
    let new = folder.join("files/app/skills/draw/SKILL.md");
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::write(new, DRAW).unwrap();
    let says = json!({"changes": [
        {"title": "Two", "skills": {"draw": "off"}},
        {"title": "One", "files": ["app/skills/draw/SKILL.md"]},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let why = "Another skill is called draw and switched, and so would this one be.";
    for count in [1, 0] {
        let done = own.accepts(&id, &read().await.unwrap()).await.unwrap();
        assert_eq!(done["done"], count);
        assert_eq!(Computer::left(&done), [why]);
        assert_eq!(own.read("work/app/.claude/skills/draw/SKILL.md"), None);
    }
}

/// The same of one that is there and would be called so from then on, and of one whose folder is called so.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_takes_no_switched_name() {
    let own = Computer::new();
    let sketch = "home/.claude/skills/other/SKILL.md";
    own.look().await;
    let (id, folder) = own.asks(json!({"op": "ask"})).await;
    let copy = "files/every project/skills/other/SKILL.md";
    let text = std::fs::read_to_string(folder.join(copy)).unwrap();
    std::fs::write(folder.join(copy), text.replace("name: other", "name: draw")).unwrap();
    let new = folder.join("files/app/skills/draw/SKILL.md");
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::write(new, DRAW.replace("name: draw", "name: sketch")).unwrap();
    let says = json!({"changes": [
        {"title": "Off", "skills": {"draw": "off"}},
        {"title": "Called so", "files": ["every project/skills/other/SKILL.md"]},
        {"title": "In its folder", "files": ["app/skills/draw/SKILL.md"]},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let done = own.accepts(&id, &read).await.unwrap();
    let why = "Another skill is called draw and switched, and so would this one be.";
    // That folder is another skill's name, which the settings mean.
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(2), vec![why])
    );
    assert_eq!(own.read(sketch).as_deref(), Some(text.as_str()));
    assert!(own.read("work/app/.claude/skills/draw/SKILL.md").is_some());
}

/// Nor is a switch taken back that a skill by its folder would have by then.
#[tokio::test(flavor = "multi_thread")]
async fn undo_switches_no_skill_by_its_folder() {
    let own = Computer::new();
    let theirs = json!({"skillOverrides": {"draw": "off"}});
    own.write("home/.claude/settings.json", &theirs.to_string());
    let files = json!([own.shown(&own.look().await, DRAWS)]);
    let done = own.ask(json!({"op": "switch", "files": files})).await;
    let done = done.unwrap();
    std::fs::remove_dir_all(own.path("home/.claude/skills/draw")).unwrap();
    let new = "work/app/.claude/skills/draw/SKILL.md";
    own.write(new, &DRAW.replace("name: draw", "name: sketch"));
    let undone = own.undo(&done["undo"]).await;
    let why = "Another skill is called so by now.";
    assert_eq!(Computer::left(&undone), [why]);
    assert_eq!(own.settings(), json!({}));
    // While the one that was switched is there, that is the one the settings mean, whatever another's folder is called.
    own.write(DRAWS, DRAW);
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
    assert_eq!(own.settings(), theirs);
}

/// Two of one name may each have been named by its own folder, and neither stays off for that.
#[tokio::test(flavor = "multi_thread")]
async fn skills_of_one_name_are_both_switched_on() {
    let own = Computer::new();
    let skill = |folder: &str| format!("work/app/.claude/skills/{folder}/SKILL.md");
    let text = "---\nname: deploy\ndescription: Deploys.\n---\n";
    own.write(&skill("one"), text);
    own.write(&skill("two"), text);
    let theirs = json!({"model": "opus", "skillOverrides": {"one": "off", "two": "off"}});
    own.write("home/.claude/settings.json", &theirs.to_string());
    let look = own.look().await;
    let files = ["one", "two"].map(|folder| own.shown(&look, &skill(folder)));
    let done = own.ask(json!({"op": "switch", "files": files})).await;
    let done = done.unwrap();
    assert_eq!((&done["done"], done["left"].is_null()), (&json!(2), true));
    assert_eq!(own.settings(), json!({"model": "opus"}));
    let look = own.look().await;
    for folder in ["one", "two"] {
        assert!(own.file(&look, &skill(folder))["off"].is_null());
    }
}

/// A pattern for a folder of checkouts was for one project's file alone, until another project came there.
#[tokio::test(flavor = "multi_thread")]
async fn a_pattern_another_project_came_under_is_not_put_back() {
    is_not_put_back(|pattern| pattern).await;
}

/// Its user may have written it as Windows has a path.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_pattern_of_windows_is_not_put_back_over_another_project() {
    is_not_put_back(|pattern| pattern.replace('/', "\\")).await;
}

async fn is_not_put_back(written: impl Fn(String) -> String) {
    let own = Computer::new();
    let trees = own.at("trees/app");
    let app = own.path("work/app");
    assert!(git(&app, &["worktree", "add", "-q", "-b", "one", &trees]));
    own.worked_in(&["trees/app"]);
    let file = "work/app/CLAUDE.md";
    let around = written(own.at("trees/*/CLAUDE.md"));
    let theirs = json!({"claudeMdExcludes": [own.at(file), around]});
    own.write("home/.claude/settings.json", &theirs.to_string());
    let look = own.look().await;
    assert_eq!(own.file(&look, file)["off"], "off");
    let files = json!([own.shown(&look, file)]);
    let done = own.ask(json!({"op": "switch", "files": files})).await;
    let done = done.unwrap();
    assert_eq!((&done["done"], own.settings()), (&json!(1), json!({})));
    own.write("trees/new/CLAUDE.md", "Another's.");
    assert!(git(&own.path("trees/new"), &["init", "-q"]));
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        Computer::left(&undone),
        ["Another project has a file of this name there by now."]
    );
    assert_eq!(own.settings(), json!({}));
    // Also where the file it was for is there no more.
    std::fs::remove_file(own.path(file)).unwrap();
    std::fs::remove_file(own.path("trees/app/CLAUDE.md")).unwrap();
    own.look().await;
    let undone = own.undo(&done["undo"]).await;
    assert_eq!(
        Computer::left(&undone),
        ["Another project has a file of this name there by now."]
    );
    std::fs::rename(own.path("trees/new"), own.path("elsewhere")).unwrap();
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
    assert_eq!(own.settings(), theirs);
}

/// A name with the signs of a pattern may mean the checkout of another project, wherever that has its folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_reads_as_a_pattern_leaves_no_checkout_out() {
    let own = Computer::new();
    let slug = "work/[ab]/CLAUDE.md";
    own.write(slug, "In brackets.");
    let near = own.at("work/a");
    let app = own.path("work/app");
    assert!(git(&app, &["worktree", "add", "-q", "-b", "one", &near]));
    own.worked_in(&["work/[ab]", "work/a"]);
    let files = json!([own.shown(&own.look().await, slug)]);
    let request = json!({"op": "switch", "files": files, "to": "off"});
    let done = own.ask(request).await.unwrap();
    assert_eq!(
        Computer::left(&done),
        [format!("{near}/CLAUDE.md would be left out with it.")]
    );
    assert!(own.settings()["claudeMdExcludes"].is_null());
}

/// What one skill's folder is called may be another skill's name, and means that one.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_called_as_another_skill_is_not_meant() {
    let own = Computer::new();
    own.write(DRAWS, &DRAW.replace("draw", "sketch"));
    let other = "home/.claude/skills/other/SKILL.md";
    own.write(other, "---\nname: draw\ndescription: Another.\n---\n");
    let settings = json!({"skillOverrides": {"draw": "off"}});
    own.write("home/.claude/settings.json", &settings.to_string());
    let look = own.look().await;
    assert_eq!(own.file(&look, other)["off"], "off");
    assert!(own.file(&look, DRAWS)["off"].is_null());
}

/// A name with the signs of a pattern is left out by its letters, and by what they mean: found with a real Claude
/// Code, which has no way to say them as they are.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_reads_as_a_pattern_leaves_nothing_else_out() {
    let own = Computer::new();
    let (slug, near) = ("work/app/src/[ab]/CLAUDE.md", "work/app/src/a/CLAUDE.md");
    own.write(slug, "In brackets.");
    let app = own.path("work/app");
    let adds = || assert!(git(&app, &["add", "-A"]));
    adds();
    let switch = |look: &Value, to: Value| {
        let files = json!([own.shown(look, slug)]);
        own.ask(json!({"op": "switch", "files": files, "to": to}))
    };
    let look = own.look().await;
    let done = switch(&look, json!("off")).await.unwrap();
    assert_eq!(done["done"], 1, "{done}");
    let look = own.look().await;
    assert_eq!(own.file(&look, slug)["off"], "off");
    switch(&look, Value::Null).await.unwrap();
    own.write(near, "Beside it.");
    adds();
    let look = own.look().await;
    let done = switch(&look, json!("off")).await.unwrap();
    assert_eq!(
        Computer::left(&done),
        [format!("{} would be left out with it.", own.at(near))]
    );
    assert!(own.settings()["claudeMdExcludes"].is_null());
}

/// Codex switches its own skills: where it does not, nothing of it is there to be taken back.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_of_codex_nobody_can_switch_is_left() {
    let own = Computer::new();
    let skill = "home/.codex/skills/paint/SKILL.md";
    own.write(skill, "---\nname: paint\ndescription: Paints.\n---\n");
    let look = own.look().await;
    let files = json!([own.shown(&look, skill)]);
    let off = || own.ask(json!({"op": "switch", "files": files, "to": "off"}));
    let done = off().await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(0), vec!["No Codex account is connected there."])
    );
    // It is on already, which is nothing to do.
    let done = own.ask(json!({"op": "switch", "files": files})).await;
    assert_eq!(done.unwrap()["done"], 1);
    own.write("home/.codex/config.toml", "broken [");
    own.look().await;
    let done = off().await.unwrap();
    assert_eq!(
        Computer::left(&done),
        ["The settings of the agent could not be read."]
    );
    assert!(own.look().await["undo"].is_null());
    let kept = std::fs::read_dir(own.path("data/context-undo"));
    assert_eq!(kept.map_or(0, |own| own.count()), 0);
}

/// One that comes with its agent has no file, and nobody lists it while it is off.
#[tokio::test(flavor = "multi_thread")]
async fn a_skill_without_a_file_is_switched_on_again() {
    let own = Computer::new();
    let theirs = json!({"model": "opus", "skillOverrides": {"loop": "off"}});
    own.write("home/.claude/settings.json", &theirs.to_string());
    let look = own.look().await;
    let mut items = look["items"].as_array().unwrap().iter();
    let found = items.find(|item| item["path"] == "skill:loop");
    assert_eq!(found.unwrap()["off"], "off");
    let files = json!([{"path": "skill:loop", "name": "loop"}]);
    let done = own.ask(json!({"op": "switch", "files": files})).await;
    assert_eq!(done.unwrap()["done"], 1);
    assert_eq!(own.settings(), json!({"model": "opus"}));
}

/// What somebody else has in the settings is written over by no switch.
#[tokio::test(flavor = "multi_thread")]
async fn settings_nobody_knows_stay_as_they_are() {
    let own = Computer::new();
    let theirs = "{\"skillOverrides\": \"all\", \"claudeMdExcludes\": [5]}";
    own.write("home/.claude/settings.json", theirs);
    let look = own.look().await;
    let files = [
        own.shown(&look, DRAWS),
        own.shown(&look, "work/app/.claude/rules/web.md"),
    ];
    let done = own
        .ask(json!({"op": "switch", "files": files, "to": "off"}))
        .await
        .unwrap();
    assert_eq!((&done["done"], Computer::left(&done).len()), (&json!(0), 2));
    assert_eq!(
        own.read("home/.claude/settings.json").as_deref(),
        Some(theirs)
    );
}

/// An account that shares nothing has settings and memories of its own.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_of_its_own_is_changed_in_its_own_folder() {
    let own = Computer::new();
    let id = "11111111-1111-4111-8111-111111111111";
    let root = format!("data/profiles/claude/{id}");
    own.write(
        &format!("{root}/skills/mine/SKILL.md"),
        "---\nname: mine\n---\nMine.",
    );
    own.write(&format!("{root}/settings.json"), "{\"model\": \"fable\"}");
    let shared = own.memory("work/app", "builds.md");
    let theirs = shared.replace("home/.claude", &root);
    own.write(&theirs, "Theirs.");
    let fleet = json!({
        "accounts": [{"id": "a", "provider": "claude", "name": "Theirs"}],
        "connections": [{"id": id, "accountId": "a", "environmentId": own.id, "profile": "isolated", "sharedContext": "none"}],
        "environments": [{"id": own.id, "computerId": "pc", "platform": "windows"}],
    });
    let rest = Map::from_iter([("fleet".to_owned(), fleet)]);
    let chats = [("one", None), ("two", None)];
    WORKSPACE
        .save(
            &own.path("data"),
            &rest,
            &chats,
            &Chats::default(),
            &HashSet::new(),
        )
        .unwrap();
    let look = own.look().await;
    let skill = format!("{root}/skills/mine/SKILL.md");
    assert_eq!(own.file(&look, &skill)["account"], id);
    let done = own
        .ask(json!({"op": "switch", "files": [own.shown(&look, &skill)], "to": "off"}))
        .await
        .unwrap();
    assert_eq!(done["done"], 1, "{done}");
    let settings = own.read(&format!("{root}/settings.json")).unwrap();
    let settings: Value = serde_json::from_str(&settings).unwrap();
    assert_eq!(
        settings,
        json!({"model": "fable", "skillOverrides": {"mine": "off"}})
    );
    assert_eq!(
        own.read("home/.claude/settings.json").as_deref(),
        Some(SETTINGS)
    );
    let look = own.look().await;
    assert_eq!(own.file(&look, &skill)["off"], "off");
    // Two of one name, each of an account of its own: each account's settings say it.
    let theirs_too = format!("{root}/skills/draw/SKILL.md");
    own.write(&theirs_too, DRAW);
    let look = own.look().await;
    let files = [own.shown(&look, DRAWS), own.shown(&look, &theirs_too)];
    let done = own
        .ask(json!({"op": "switch", "files": files, "to": "off"}))
        .await
        .unwrap();
    assert_eq!(done["done"], 2, "{done}");
    assert_eq!(own.settings()["skillOverrides"], json!({"draw": "off"}));
    let settings = own.read(&format!("{root}/settings.json")).unwrap();
    let settings: Value = serde_json::from_str(&settings).unwrap();
    assert_eq!(
        settings["skillOverrides"],
        json!({"mine": "off", "draw": "off"})
    );
    own.undo(&done["undo"]).await;
    // Its memory goes to the other project's of its own folder.
    let done = own
        .ask(json!({"op": "move", "files": [own.seen(&look, &theirs)], "to": own.at("work/other")}))
        .await
        .unwrap();
    assert_eq!(done["done"], 1, "{done}");
    let there = own.memory("work/other", "builds.md");
    assert_eq!(own.read(&there), None);
    let there = there.replace("home/.claude", &root);
    assert_eq!(own.read(&there).as_deref(), Some("Theirs."));
    assert_eq!(own.read(&shared).as_deref(), Some(BUILDS));
}

// ── What an agent proposes ──────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn a_proposal_is_of_its_own_computer() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let data = own.path("data");
    let other = "22222222-2222-4222-8222-222222222222";
    let gone = "This proposal is not there any more.";
    let began = propose::has_begun(&data, other, &id, "chat");
    assert_eq!(began.unwrap_err(), gone);
    let away = |environment: &str| propose::dismiss(&data, environment, &id, &[], false);
    assert_eq!(away(other).unwrap_err(), gone);
    assert!(folder.join("facts.json").exists());
    propose::has_begun(&data, &own.id, &id, "chat").unwrap();
    away(&own.id).unwrap();
    assert!(!folder.exists());
}

/// A copy nobody can read would pass for one its agent deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_cannot_be_read_is_no_deletion() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let copy = folder.join("files/app/memory/builds.md");
    std::fs::write(&copy, "Shorter.").unwrap();
    // What else an agent or a system leaves there says nothing.
    std::fs::write(folder.join("files/app/.DS_Store"), [0xff, 0, 1]).unwrap();
    let before = read().await.unwrap();
    assert_eq!(names(&before["changes"][0]["files"], "kind"), ["updated"]);
    // As Windows PowerShell writes one unless it is told not to.
    std::fs::write(&copy, [0xff, 0xfe, b'S', 0]).unwrap();
    let told = "The copy app/memory/builds.md is no UTF-8 text.";
    assert_eq!(read().await.unwrap_err(), told);
    assert_eq!(own.accepts(&id, &before).await.unwrap_err(), told);
    let builds = own.memory("work/app", "builds.md");
    assert_eq!(own.read(&builds).as_deref(), Some(BUILDS));
    // Nor is one in whose place a folder is.
    std::fs::remove_file(&copy).unwrap();
    std::fs::create_dir(&copy).unwrap();
    let told = "The copy app/memory/builds.md is a folder.";
    assert_eq!(read().await.unwrap_err(), told);
    // It can still be put away by whoever knows that.
    let away = own.ask(json!({"op": "dismiss", "id": id})).await;
    assert_eq!(away.unwrap_err(), told);
    own.ask(json!({"op": "dismiss", "id": id, "unread": true}))
        .await
        .unwrap();
    assert!(!folder.exists());
}

/// What an agent would have go together is made with all its parts or not at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_lacks_a_part_is_not_made() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let copy = |name: &str| folder.join("files").join(name);
    let gone = |name: &str| std::fs::remove_file(copy(name)).unwrap();
    let write = |name: &str, text: &str| {
        std::fs::create_dir_all(copy(name).parent().unwrap()).unwrap();
        std::fs::write(copy(name), text).unwrap();
    };
    gone("app/rules/web.md");
    write("app/rules/style.mdc", "No classes.");
    gone("app/memory/tests.md");
    write("somewhere/tests.md", "Run make test.");
    write("app/memory/builds.md", "Run make.");
    write("app/memory/lost.txt", "Nobody is told of it.");
    gone("app/memory/lost.md");
    let says = json!({"changes": [
        {"title": "Another ending", "files": ["app/rules/web.md", "app/rules/style.mdc"]},
        {"title": "Nowhere", "files": ["app/memory/tests.md", "somewhere/tests.md"]},
        {"title": "Not there", "files": ["app/memory/builds.md", "app/memory/more.md"]},
        {"title": "Twice", "files": ["app/memory/builds.md"]},
        {"title": "No text", "files": ["app/memory/lost.md", "app/memory/lost.txt"]},
        {"title": "No such state", "skills": {"draw": "maybe"}},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let changes = read["changes"].as_array().unwrap();
    let why: Vec<_> = changes.iter().map(|own| own["trouble"].as_str()).collect();
    let told = [
        "Nobody knows where somewhere/tests.md would go.",
        "There is no copy app/memory/more.md.",
        "app/memory/builds.md is of another change.",
        "app/memory/lost.txt is none of the files an agent is told by.",
        "Nobody knows how to have draw maybe.",
    ];
    assert_eq!(why[0], None);
    assert_eq!(why[1..], told.map(Some));
    let done = own.accepts(&id, &read).await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(1), told.to_vec())
    );
    for (name, text) in [
        ("tests.md", Some(TESTS)),
        ("builds.md", Some(BUILDS)),
        ("lost.md", Some("Nobody leads here.")),
        ("MEMORY.md", Some(LIST)),
    ] {
        assert_eq!(own.read(&own.memory("work/app", name)).as_deref(), text);
    }
    let rule = |name: &str| own.read(&format!("work/app/.claude/rules/{name}"));
    assert_eq!(rule("web.md"), None);
    assert_eq!(rule("style.mdc").as_deref(), Some("No classes."));
    // Of an answer that says nothing nobody can tell what belongs together.
    std::fs::write(folder.join("proposal.json"), "{ broken").unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let trouble = read["trouble"].as_str().unwrap();
    assert!(trouble.starts_with("Its proposal.json says nothing"));
    assert_eq!(read["ready"], true);
    let changes = read["changes"].as_array().unwrap();
    assert!(
        changes.iter().all(|own| own["trouble"] == trouble),
        "{read}"
    );
    let done = own.accepts(&id, &read).await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(0), vec![trouble])
    );
    assert_eq!(
        own.read(&own.memory("work/app", "tests.md")).as_deref(),
        Some(TESTS)
    );
    // Nor of one nobody can read, which is not one there is none of.
    std::fs::remove_file(folder.join("proposal.json")).unwrap();
    std::fs::create_dir(folder.join("proposal.json")).unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert!(read["trouble"].is_string(), "{read}");
}

/// As a real agent did on 2026-12-29: what it put together could not be made, though nobody could mean another.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_is_known_without_the_folder_of_its_project() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let copy = |name: &str| folder.join("files/app").join(name);
    std::fs::remove_file(copy("memory/tests.md")).unwrap();
    for (name, text) in [
        ("memory/new.md", "New."),
        ("memory/builds.md", "Run make."),
        ("memory/lost.txt", "Nobody is told of it."),
        ("CLAUDE.md", "Make."),
    ] {
        std::fs::write(copy(name), text).unwrap();
    }
    let says = |first: Value| {
        let says = json!({"changes": [
            {"title": "Join two, for what a rule says", "files": first},
            {"title": "Half of a name", "files": ["app/memory/builds.md", "uilds.md"]},
            {"title": "No text", "files": ["memory/lost.txt"]},
            {"title": "One of two", "files": ["CLAUDE.md"]},
        ]});
        std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    };
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    says(json!([
        "app/memory/tests.md",
        "app/memory/new.md",
        "app/rules/web.md"
    ]));
    let whole = read().await.unwrap();
    says(json!([
        "memory/tests.md",
        "files/memory/NEW.md",
        "rules/web.md"
    ]));
    assert_eq!(read().await.unwrap(), whole);
    let changes = whole["changes"].as_array().unwrap();
    let why: Vec<_> = changes.iter().map(|own| own["trouble"].as_str()).collect();
    let told = [
        None,
        Some("There is no copy uilds.md."),
        Some("app/memory/lost.txt is none of the files an agent is told by."),
        Some("There is no copy CLAUDE.md."),
        None,
    ];
    assert_eq!(why, told);
    assert_eq!(changes[4]["title"], "Also changed");
}

/// What goes or comes by itself with a change is shown with it, and is what its reader said yes to.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_changes_with_its_memories_as_its_reader_saw_it() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let copy = |name: &str| folder.join("files/app/memory").join(name);
    std::fs::remove_file(copy("tests.md")).unwrap();
    let new = "---\ndescription: Something new\n---\nNew.";
    std::fs::write(copy("new.md"), new).unwrap();
    let says = json!({"changes": [
        {"title": "Forget one", "files": ["app/memory/tests.md"]},
        {"title": "Add one", "files": ["app/memory/new.md"]},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let first = read().await.unwrap();
    let lines = |read: &Value, at: usize| -> Vec<String> {
        let own = &read["changes"][at]["files"][1];
        let lines = own["hunks"][0]["lines"].as_array().unwrap().iter();
        let lines = lines.filter_map(Value::as_str);
        let lines = lines.filter(|line| line.starts_with(['+', '-']));
        lines.map(str::to_owned).collect()
    };
    assert_eq!(
        lines(&first, 0),
        ["-- [Tests](tests.md) \u{2014} how to test"]
    );
    assert_eq!(
        lines(&first, 1),
        ["+- [new](new.md) \u{2014} Something new"]
    );
    // What else the list says is nothing of it, and what that line says is.
    let list = own.memory("work/app", "MEMORY.md");
    own.write(&list, &format!("{LIST}- More\n"));
    let same = read().await.unwrap();
    assert_eq!(
        names(&same["changes"], "id"),
        names(&first["changes"], "id")
    );
    let changed = LIST.replace("how to test", "never without the lamp");
    own.write(&list, &changed);
    assert_eq!(own.accepts(&id, &first).await.unwrap_err(), MORE);
    assert_eq!(own.read(&list).as_deref(), Some(changed.as_str()));
    let now = read().await.unwrap();
    assert_eq!(
        lines(&now, 0),
        ["-- [Tests](tests.md) \u{2014} never without the lamp"]
    );
    let done = own.accepts(&id, &now).await.unwrap();
    assert_eq!(
        (&done["done"], done["left"].is_null()),
        (&json!(2), true),
        "{done}"
    );
    let builds = "- [Builds](builds.md) \u{2014} how to build";
    let after = format!("# Memories\n\n{builds}\n- [new](new.md) \u{2014} Something new\n");
    assert_eq!(own.read(&list).as_deref(), Some(after.as_str()));
}

/// Each of two changes was shown by itself: where the first makes the second another, that is asked about again.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_two_changes_share_goes_as_its_reader_saw_it() {
    let own = Computer::new();
    let list = own.memory("work/app", "MEMORY.md");
    let both =
        "# Memories\n\n- [Builds](builds.md), [Tests](tests.md) \u{2014} never without the lamp\n";
    own.write(&list, both);
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    for name in ["builds.md", "tests.md"] {
        std::fs::remove_file(folder.join("files/app/memory").join(name)).unwrap();
    }
    let says = json!({"changes": [
        {"title": "One", "files": ["app/memory/builds.md"]},
        {"title": "Two", "files": ["app/memory/tests.md"]},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let done = own.accepts(&id, &read().await.unwrap()).await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(1), vec![MORE])
    );
    let one = "# Memories\n\n- [Tests](tests.md) \u{2014} never without the lamp\n";
    assert_eq!(own.read(&list).as_deref(), Some(one));
    let tests = own.memory("work/app", "tests.md");
    assert_eq!(own.read(&tests).as_deref(), Some(TESTS));
    // Shown as it is by now, it can be made.
    let now = read().await.unwrap();
    let lines = &now["changes"][1]["files"][1]["hunks"][0]["lines"];
    let told = "-- [Tests](tests.md) \u{2014} never without the lamp";
    assert!(lines.as_array().unwrap().contains(&json!(told)), "{lines}");
    let done = own.accepts(&id, &now).await.unwrap();
    assert_eq!((&done["done"], done["left"].is_null()), (&json!(1), true));
    assert_eq!(own.read(&list).as_deref(), Some("# Memories\n\n"));
}

/// A note that takes another's place has its line by the end, whatever the old one's line named.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_note_is_listed_as_its_reader_saw_it() {
    let own = Computer::new();
    let list = own.memory("work/app", "MEMORY.md");
    for (was, after) in [
        // It goes with a line that names it alone.
        (
            "- [Tests](tests.md) \u{2014} see new.md",
            "- [new](new.md)\n",
        ),
        (
            "- [Tests](tests.md), [[new]] \u{2014} how",
            "- [[new]] \u{2014} how\n",
        ),
    ] {
        own.write(&list, &format!("{was}\n"));
        own.look().await;
        let (id, folder) = own
            .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
            .await;
        let copy = |name: &str| folder.join("files/app/memory").join(name);
        std::fs::remove_file(copy("tests.md")).unwrap();
        std::fs::write(copy("new.md"), "New.").unwrap();
        let files = ["app/memory/new.md", "app/memory/tests.md"];
        let says = json!({"changes": [{"title": "One for the other", "files": files}]});
        std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
        let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
        let hunks = &read["changes"][0]["files"][2]["hunks"][0]["lines"];
        let done = own.accepts(&id, &read).await.unwrap();
        assert_eq!((&done["done"], done["left"].is_null()), (&json!(1), true));
        assert_eq!(own.read(&list).as_deref(), Some(after), "{hunks}");
        let told = format!("+{}", after.trim_end());
        assert!(hunks.as_array().unwrap().contains(&json!(told)), "{hunks}");
        own.undo(&done["undo"]).await;
        assert_eq!(own.read(&list), Some(format!("{was}\n")));
    }
}

/// An agent that writes the line of a new memory itself has it once, whichever of the two it names first.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_its_agent_wrote_is_written_first() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let copy = |name: &str| folder.join("files/app/memory").join(name);
    let list = format!("{LIST}- [New](new.md) \u{2014} by its agent\n");
    std::fs::write(copy("new.md"), "New.").unwrap();
    std::fs::write(copy("MEMORY.md"), &list).unwrap();
    let says = json!({"changes": [{"title": "One more", "files": ["app/memory/new.md", "app/memory/MEMORY.md"]}]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert_eq!(
        read["changes"][0]["files"].as_array().map(Vec::len),
        Some(2)
    );
    let done = own.accepts(&id, &read).await.unwrap();
    assert_eq!(
        (&done["done"], done["left"].is_null()),
        (&json!(1), true),
        "{done}"
    );
    assert_eq!(own.read(&own.memory("work/app", "MEMORY.md")), Some(list));
}

/// A memory goes because another says all of it: not once that does no longer.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_rests_on_what_it_names_and_leaves() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    std::fs::remove_file(folder.join("files/app/memory/tests.md")).unwrap();
    let says = json!({"changes": [{"title": "Said twice", "files": ["app/memory/tests.md", "app/memory/builds.md"]}]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let first = read().await.unwrap();
    assert!(first["changes"][0]["trouble"].is_null());
    let builds = own.memory("work/app", "builds.md");
    own.write(&builds, "Run make.");
    let done = own.accepts(&id, &first).await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(0), vec!["Changed since the agent looked at it."])
    );
    let tests = own.memory("work/app", "tests.md");
    assert_eq!(own.read(&tests).as_deref(), Some(TESTS));
    assert_eq!(
        read().await.unwrap()["changes"][0]["trouble"],
        "app/memory/builds.md was changed since, on which it rests."
    );
}

/// Whatever a list says and a change does with it, it is made as it was shown, and taken back to the letter.
#[tokio::test(flavor = "multi_thread")]
async fn lists_come_back_to_the_letter() {
    let own = Computer::new();
    let mut seed = 5u64;
    let mut next = |below: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) as usize) % below
    };
    let all = ["builds", "tests", "lost", "more"];
    let list = own.memory("work/app", "MEMORY.md");
    for turn in 0..40 {
        let says = |next: &mut dyn FnMut(usize) -> usize| {
            let ends = ["\n", "\n", "\r\n"][next(3)];
            let lines = (0..next(5)).map(|_| {
                let (one, two) = (all[next(4)], all[next(4)]);
                match next(8) {
                    0 => "# Memories".to_owned(),
                    1 => String::new(),
                    2 => format!("- [[{one}]]"),
                    3 => format!("- [One](./{one}.md#x), [[{two}]] \u{2014} both"),
                    4 => format!("- [One]({one}.md), [Two]({two}.md) \u{2014} both"),
                    5 => "- words alone".into(),
                    _ => format!("- [{one}]({one}.md) \u{2014} how"),
                }
            });
            let text = lines.collect::<Vec<_>>().join(ends);
            match next(2) {
                0 => text,
                _ => text + ends,
            }
        };
        // There may be none yet.
        let before = (next(5) > 0).then(|| says(&mut next));
        match &before {
            Some(text) => own.write(&list, text),
            None => drop(std::fs::remove_file(own.at(&list))),
        }
        for name in all {
            own.write(&own.memory("work/app", &format!("{name}.md")), name);
        }
        let known = own.look().await["undo"].as_array().map_or(0, Vec::len);
        let (id, folder) = own
            .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
            .await;
        let copy = |name: &str| folder.join("files/app/memory").join(name);
        let mut files: Vec<String> = Vec::new();
        for name in all.iter().filter(|_| next(2) == 0) {
            std::fs::remove_file(copy(&format!("{name}.md"))).unwrap();
            files.push(format!("app/memory/{name}.md"));
        }
        if next(2) == 0 {
            std::fs::write(copy("new.md"), "New.").unwrap();
            files.push("app/memory/new.md".into());
        }
        let edited = says(&mut next);
        if next(3) == 0 && before.as_ref() != Some(&edited) {
            std::fs::write(copy("MEMORY.md"), &edited).unwrap();
            files.push("app/memory/MEMORY.md".into());
        }
        // Together, or each by itself.
        let groups: Vec<Value> = match next(2) {
            0 => vec![json!({"title": "All", "files": files})],
            _ => files
                .iter()
                .map(|own| json!({"title": own, "files": [own]}))
                .collect(),
        };
        let says = json!({"changes": groups}).to_string();
        std::fs::write(folder.join("proposal.json"), says).unwrap();
        let told = format!("{turn}: {before:?} {files:?} {edited:?}");
        // One that another made different is asked about again.
        for _ in 0..files.len() {
            let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
            let done = own.accepts(&id, &read).await.unwrap();
            let left = Computer::left(&done);
            assert!(left.iter().all(|why| *why == MORE), "{told} {done}");
        }
        let undo = own.look().await["undo"].clone();
        let undo = undo.as_array().cloned().unwrap_or_default();
        let mut undo: Vec<&Value> = undo.iter().take(undo.len() - known).collect();
        // From the last on, or in any order where none of them wrote the list whole.
        let is_whole = files.iter().any(|own| own.ends_with("MEMORY.md"));
        let in_order = is_whole || next(3) > 0;
        while !undo.is_empty() {
            let at = if in_order { 0 } else { next(undo.len()) };
            let undone = own.undo(&undo.remove(at)["id"]).await;
            assert!(undone["left"].is_null(), "{told} {undone}");
        }
        let now = own.read(&list);
        if in_order {
            assert_eq!(now, before, "{told}");
        }
        // Two that shared a line may have one each by then.
        let names = |text: &Option<String>| {
            let text = text.as_deref().unwrap_or_default();
            let named = |name: &&str| crate::memories::files::names(text, &format!("{name}.md"));
            let all = all.into_iter().chain(["new"]);
            all.filter(named).collect::<Vec<_>>()
        };
        assert_eq!(names(&now), names(&before), "{told}");
        for name in all {
            let text = own.read(&own.memory("work/app", &format!("{name}.md")));
            assert_eq!(text.as_deref(), Some(name), "{told}");
        }
        assert_eq!(own.read(&own.memory("work/app", "new.md")), None, "{told}");
    }
}

/// What an agent makes of a list goes over what became of that by itself since, once its reader saw what that comes to.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_its_agent_wrote_goes_over_what_became_of_it_by_itself() {
    let list =
        |builds: &str, tests: &str| format!("- [builds](builds.md) \u{2014} {builds}\n{tests}");
    let tests = "- [tests](tests.md) \u{2014} when\n";
    // Whether it takes the line off as well that goes by itself, and what is left to be asked about again then.
    for (tests_after, left) in [(tests, vec![]), ("", vec![MORE])] {
        let own = Computer::new();
        let at = own.memory("work/app", "MEMORY.md");
        own.write(&at, &list("how", tests));
        own.look().await;
        let (id, folder) = own
            .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
            .await;
        let copy = |name: &str| folder.join("files/app/memory").join(name);
        std::fs::remove_file(copy("tests.md")).unwrap();
        std::fs::write(copy("MEMORY.md"), list("how to", tests_after)).unwrap();
        let says = json!({"changes": [
            {"title": "Forget the tests", "files": ["app/memory/tests.md"]},
            {"title": "Say more", "files": ["app/memory/MEMORY.md"]},
        ]});
        std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
        let read = || own.ask(json!({"op": "proposal", "id": id}));
        let done = own.accepts(&id, &read().await.unwrap()).await.unwrap();
        assert_eq!(Computer::left(&done), left);
        let builds = if left.is_empty() { "how to" } else { "how" };
        assert_eq!(own.read(&at), Some(list(builds, "")));
        let now = read().await.unwrap();
        let change = &now["changes"][1];
        assert!(change["trouble"].is_null(), "{now}");
        if !left.is_empty() {
            let lines = ["how", "how to"].map(|own| list(own, "").trim_end().to_owned());
            let lines = json!([format!("-{}", lines[0]), format!("+{}", lines[1])]);
            assert_eq!(change["files"][0]["hunks"][0]["lines"], lines, "{now}");
            let done = own.accepts(&id, &now).await.unwrap();
            assert_eq!((&done["done"], Computer::left(&done).len()), (&json!(1), 0));
        }
        assert_eq!(own.read(&at), Some(list("how to", "")));
        for _ in 0..2 {
            let undo = own.look().await["undo"][0]["id"].clone();
            assert_eq!(own.undo(&undo).await["done"], 1);
        }
        assert_eq!(own.read(&at), Some(list("how", tests)));
    }
}

/// A list somebody put in another order says something else, and one its agent did is a change as any.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_in_another_order_is_another() {
    let list = |one: &str, other: &str| {
        format!("# Current\n- [{one}]({one}.md)\n# Obsolete\n- [{other}]({other}.md)\n")
    };
    let own = Computer::new();
    let at = own.memory("work/app", "MEMORY.md");
    own.write(&at, &list("builds", "tests"));
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let copy = |name: &str| folder.join("files/app/memory").join(name);
    let says = |files: Value| {
        let says = json!({"changes": [{"title": "One", "files": files}]}).to_string();
        std::fs::write(folder.join("proposal.json"), says).unwrap();
    };
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let both = json!(["app/memory/tests.md", "app/memory/MEMORY.md"]);
    let gone = std::fs::read_to_string(copy("tests.md")).unwrap();
    std::fs::remove_file(copy("tests.md")).unwrap();
    says(both);
    let before = read().await.unwrap();
    own.write(&at, &list("tests", "builds"));
    let done = own.accepts(&id, &before).await.unwrap();
    assert_eq!(done["done"], 0);
    assert!(own.read(&own.memory("work/app", "tests.md")).is_some());
    let why = "app/memory/MEMORY.md was changed since, on which it rests.";
    assert_eq!(read().await.unwrap()["changes"][0]["trouble"], why);
    // Now its agent does so.
    own.write(&at, &list("builds", "tests"));
    std::fs::write(copy("tests.md"), gone).unwrap();
    std::fs::write(copy("MEMORY.md"), list("tests", "builds")).unwrap();
    says(json!(["app/memory/MEMORY.md"]));
    let done = own.accepts(&id, &read().await.unwrap()).await.unwrap();
    assert_eq!(
        (&done["done"], own.read(&at)),
        (&json!(1), Some(list("tests", "builds")))
    );
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
    assert_eq!(own.read(&at), Some(list("builds", "tests")));
}

/// Several changes of one list are taken back in any order, each line to where it stood.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_comes_back_under_its_own_heading() {
    let own = Computer::new();
    let at = own.memory("work/app", "MEMORY.md");
    let before = "# Old\n- [tests](tests.md)\n# Current\n- [builds](builds.md) \u{2014} how\n";
    own.write(&at, before);
    let look = own.look().await;
    let mut undo = Vec::new();
    for name in ["tests.md", "builds.md"] {
        let files = json!([own.seen(&look, &own.memory("work/app", name))]);
        let done = own.ask(json!({"op": "delete", "files": files})).await;
        undo.push(done.unwrap()["undo"].clone());
    }
    assert_eq!(own.read(&at).as_deref(), Some("# Old\n# Current\n"));
    for id in undo {
        assert_eq!(own.undo(&id).await["done"], 1);
    }
    assert_eq!(own.read(&at).as_deref(), Some(before));
    // What was made of all of it is taken back while it stands as that left it, and waits for what came since.
    let look = own.look().await;
    let text = before.replace("how", "how to");
    let seen = own.seen(&look, &at);
    let write = json!({"op": "write", "path": seen["path"], "text": text, "was": seen["was"]});
    let wrote = own.ask(write).await.unwrap();
    let files = json!([own.seen(&look, &own.memory("work/app", "tests.md"))]);
    let done = own.ask(json!({"op": "delete", "files": files})).await;
    let undone = own.undo(&wrote["undo"]).await;
    assert_eq!(Computer::left(&undone), [CHANGED]);
    assert_eq!(own.undo(&done.unwrap()["undo"]).await["done"], 1);
    assert_eq!(own.read(&at).as_deref(), Some(text.as_str()));
    assert_eq!(own.undo(&wrote["undo"]).await["done"], 1);
    assert_eq!(own.read(&at).as_deref(), Some(before));
}

/// A change rests on a list as its agent read it, also once a line of that went by itself with another change.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_rests_on_a_list_whatever_became_of_it_by_itself() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let copy = |name: &str| folder.join("files/app/memory").join(name);
    std::fs::remove_file(copy("tests.md")).unwrap();
    std::fs::write(copy("builds.md"), "Run make.").unwrap();
    let says = json!({"changes": [
        {"title": "Forget the tests", "files": ["app/memory/tests.md"]},
        {"title": "Shorter", "files": ["app/memory/builds.md", "app/memory/MEMORY.md"]},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let done = own.accepts(&id, &read().await.unwrap()).await.unwrap();
    assert_eq!((&done["done"], Computer::left(&done).len()), (&json!(2), 0));
    // Somebody else's line is another matter.
    let undo = own.look().await["undo"][0]["id"].clone();
    assert_eq!(own.undo(&undo).await["done"], 1);
    let list = own.memory("work/app", "MEMORY.md");
    let text = own.read(&list).unwrap();
    own.write(&list, &format!("{text}\n- [new](new.md)"));
    let now = read().await.unwrap();
    let why = "app/memory/MEMORY.md was changed since, on which it rests.";
    assert_eq!(now["changes"][1]["trouble"], why);
}

/// A file that says nothing yet is there, and no other one for that.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_says_nothing_yet_is_written_in() {
    let own = Computer::new();
    own.write("work/other/CLAUDE.md", "");
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/other")]}))
        .await;
    std::fs::write(folder.join("files/other/CLAUDE.md"), "Build with make.").unwrap();
    let says = json!({"changes": [{"title": "Say how", "files": ["other/CLAUDE.md"]}]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert!(read["changes"][0]["trouble"].is_null(), "{read}");
    let done = own.accepts(&id, &read).await.unwrap();
    assert_eq!((&done["done"], Computer::left(&done).len()), (&json!(1), 0));
    let text = own.read("work/other/CLAUDE.md");
    assert_eq!(text.as_deref(), Some("Build with make."));
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
    assert_eq!(own.read("work/other/CLAUDE.md").as_deref(), Some(""));
}

/// What was made of a proposal is made, however its agent puts the rest together after.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_made_already_stands_in_no_way() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    std::fs::write(folder.join("files/app/CLAUDE.md"), "Build with make.").unwrap();
    std::fs::remove_file(folder.join("files/app/memory/tests.md")).unwrap();
    let says = |changes: Value| {
        let says = json!({"changes": changes}).to_string();
        std::fs::write(folder.join("proposal.json"), says).unwrap();
    };
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    says(json!([{"title": "Shorter", "files": ["app/CLAUDE.md"]}]));
    let first = json!([read().await.unwrap()["changes"][0]["id"]]);
    let request = json!({"op": "accept", "id": id, "changes": first});
    assert_eq!(own.ask(request).await.unwrap()["done"], 1);
    // Whoever lists it hears of that, by nothing else where a file said so already.
    assert_eq!(own.look().await["proposals"][0]["done"], 1);
    // Asked for something else, it has both in one change.
    let both = ["app/CLAUDE.md", "app/memory/tests.md"];
    says(json!([{"title": "Both", "files": both}]));
    let now = read().await.unwrap();
    let change = &now["changes"][0];
    assert!(
        change["trouble"].is_null() && change["done"] == false,
        "{now}"
    );
    let done = own.accepts(&id, &now).await.unwrap();
    assert_eq!((&done["done"], done["left"].is_null()), (&json!(1), true));
    assert_eq!(own.read(&own.memory("work/app", "tests.md")), None);
    assert_eq!(own.undo(&done["undo"]).await["done"], 1);
    assert_eq!(
        own.read("work/app/CLAUDE.md").as_deref(),
        Some("Build with make.")
    );
    // One whose file somebody wrote since is told of, and nothing of it is counted.
    let list = own.memory("work/app", "tests.md");
    own.write(&list, "Theirs.");
    let now = read().await.unwrap();
    let why = "app/memory/tests.md was changed since its agent read it.";
    assert_eq!(now["changes"][0]["trouble"], why);
    assert!(now["less"].is_null(), "{now}");
}

/// Somebody may go on with its chat while the first of several changes is made: the next is not.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_more_is_made_once_its_agent_works_again() {
    use crate::context_files::{look, propose};
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let copy = |name: &str| folder.join("files/app/memory").join(name);
    for name in ["tests.md", "lost.md"] {
        std::fs::remove_file(copy(name)).unwrap();
    }
    let says = json!({"changes": [
        {"title": "One", "files": ["app/memory/tests.md"]},
        {"title": "Two", "files": ["app/memory/lost.md"]},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let begun = json!({"op": "begun", "id": id, "chat": "one"});
    own.ask(begun).await.unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let changes = names(&read["changes"], "id").into_iter();
    let changes: Vec<String> = changes.map(str::to_owned).collect();
    let of = look::Where::new(own.app.clone(), own.id.clone()).unwrap();
    let known = look::look(&of, true).await.unwrap();
    let done = look::change(&of, move |files, environment, data| {
        // It is asked as this begins, and before each of the two.
        let asked = std::cell::Cell::new(0);
        let works = |_: &str| {
            asked.set(asked.get() + 1);
            asked.get() > 2
        };
        let of = (files, environment, data);
        propose::accept(of.0, of.1, of.2, &id, &changes, &known.overview, &works)
    });
    let done = json!(done.await.unwrap().unwrap());
    assert_eq!(done["done"], 1);
    assert_eq!(Computer::left(&done), ["Its agent still looks into it."]);
    let there = |name: &str| own.read(&own.memory("work/app", name)).is_some();
    assert_eq!([there("tests.md"), there("lost.md")], [false, true]);
}

/// What an agent is still at work on may be half of what it is about to be.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_made_while_its_agent_works() {
    let own = Computer::new();
    own.app.manage(crate::runner::Runs::default());
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    std::fs::remove_file(folder.join("files/app/memory/tests.md")).unwrap();
    let begun = json!({"op": "begun", "id": id, "chat": "one"});
    own.ask(begun).await.unwrap();
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let before = read().await.unwrap();
    assert!(before["works"].is_null());
    let runs = own.app.state::<crate::runner::Runs>();
    let run = crate::runner::Run::new(Some("one"), Default::default());
    runs.0.lock().unwrap().insert("r".into(), run);
    assert_eq!(read().await.unwrap()["works"], true);
    let refused = own.accepts(&id, &before).await.unwrap_err();
    assert_eq!(refused, "Its agent still looks into it.");
    runs.0.lock().unwrap().clear();
    assert_eq!(own.accepts(&id, &before).await.unwrap()["done"], 1);
}

/// What a change rests on, and that its agent put it together, is a part of what its reader said yes to.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_its_agent_put_together_otherwise_is_another() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    std::fs::remove_file(folder.join("files/app/memory/tests.md")).unwrap();
    let says = |files: Value| {
        let says = json!({"changes": [{"title": "Said twice", "files": files}]});
        std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    };
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    says(json!(["app/memory/tests.md", "app/memory/builds.md"]));
    let first = read().await.unwrap();
    let alone = json!(["app/memory/tests.md"]);
    says(alone.clone());
    assert_eq!(own.accepts(&id, &first).await.unwrap_err(), MORE);
    let second = read().await.unwrap();
    // Nobody says any more what belongs together.
    std::fs::remove_file(folder.join("proposal.json")).unwrap();
    assert_eq!(own.accepts(&id, &second).await.unwrap_err(), MORE);
    let tests = own.memory("work/app", "tests.md");
    assert_eq!(own.read(&tests).as_deref(), Some(TESTS));
    says(alone);
    assert_eq!(own.accepts(&id, &second).await.unwrap()["done"], 1);
}

/// A new file goes where its kind lies, whatever else its agent was given.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_file_goes_where_its_kind_lies() {
    let own = Computer::new();
    own.look().await;
    let one = own.at(&own.memory("work/app", "builds.md"));
    let (id, folder) = own.asks(json!({"op": "ask", "files": [one]})).await;
    let files = [
        (
            "app/folders/src/lib/CLAUDE.md",
            "work/app/src/lib/CLAUDE.md",
        ),
        ("app/rules/new.md", "work/app/.claude/rules/new.md"),
        (
            "app/skills/new/SKILL.md",
            "work/app/.claude/skills/new/SKILL.md",
        ),
        ("every project/rules/all.md", "home/.claude/rules/all.md"),
        ("app/memory/deep/new.md", ""),
    ];
    let deep = own.memory("work/app", "deep/new.md");
    for (copy, _) in files {
        let copy = folder.join("files").join(copy);
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(copy, "New.").unwrap();
    }
    let named: Vec<&str> = files.iter().map(|(copy, _)| *copy).collect();
    let says = json!({"changes": [{"title": "Five", "files": named}]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let paths = names(&read["changes"][0]["files"], "path");
    let expected = files.map(|(_, path)| own.at(if path.is_empty() { &deep } else { path }));
    assert_eq!(paths[..5], expected.each_ref().map(String::as_str));
    // The one of a very name goes where that is, whichever file lies beside its copy.
    let claude = own.at("home/.claude/CLAUDE.md");
    let (id, folder) = own.asks(json!({"op": "ask", "files": [claude]})).await;
    std::fs::write(folder.join("files/every project/AGENTS.md"), "New.").unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert_eq!(
        names(&read["changes"][0]["files"], "path"),
        [own.at("home/.codex/AGENTS.md")]
    );
}

/// Elsewhere than on Windows a name may read as a way to another folder.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_reads_as_a_path_is_none() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    std::fs::write(folder.join("files/app\\folders\\..\\other\\CLAUDE.md"), "x").unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await;
    assert!(read
        .unwrap_err()
        .ends_with("a name that is none of a file."));
}

/// A new note goes to the project beside whose notes its agent wrote it, whichever others have that name.
#[tokio::test(flavor = "multi_thread")]
async fn projects_of_one_name_have_copies_of_their_own() {
    let own = Computer::new();
    own.write("else/other/a.txt", "a");
    own.write(&own.memory("else/other", "two.md"), "Two.");
    let look = own.look().await;
    let mut called = names(&look["projects"], "name");
    called.sort_unstable();
    assert_eq!(called, ["app", "else/other", "work/other"]);
    let both = [own.at("work/other"), own.at("else/other")];
    let (id, folder) = own.asks(json!({"op": "ask", "projects": both})).await;
    let files = folder.join("files");
    assert!(files.join("work-other/memory/one.md").exists());
    std::fs::write(files.join("else-other/memory/new.md"), "New.").unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let new = own.memory("else/other", "new.md");
    assert_eq!(
        read["changes"][0]["files"][0]["path"],
        own.at(&new).as_str()
    );
    own.accepts(&id, &read).await.unwrap();
    assert_eq!(own.read(&new).as_deref(), Some("New."));
    assert_eq!(own.read(&own.memory("work/other", "new.md")), None);
}

/// What each change takes off a start, or puts on it.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_says_what_it_takes_off_every_start() {
    let own = Computer::new();
    let settings = json!({"skillOverrides": {"other": "off"}});
    own.write("home/.claude/settings.json", &settings.to_string());
    let look = own.look().await;
    let listed = |path: &str| own.file(&look, path)["listed"].as_i64().unwrap();
    let (draw, other) = (listed(DRAWS), listed("home/.claude/skills/other/SKILL.md"));
    let (id, folder) = own.asks(json!({"op": "ask"})).await;
    let copy = |name: &str| folder.join("files/app").join(name);
    let skill = folder.join("files/every project/skills/draw/SKILL.md");
    std::fs::write(skill, "---\nname: draw\ndescription: Draws.\n---\n").unwrap();
    std::fs::write(copy("CLAUDE.md"), "Build with make.").unwrap();
    std::fs::write(copy("folders/src/CLAUDE.md"), "Here.").unwrap();
    std::fs::write(copy("folders/src/AGENTS.md"), "Here too.").unwrap();
    std::fs::write(
        copy("rules/web.md"),
        "---\npaths:\n  - \"src/**/*.ts\"\n---\nNo.",
    )
    .unwrap();
    std::fs::write(copy("rules/all.md"), "For every file.").unwrap();
    std::fs::remove_file(copy("memory/tests.md")).unwrap();
    let says = json!({"changes": [
        {"title": "Shorter", "files": ["app/CLAUDE.md"]},
        {"title": "Further down", "files": ["app/folders/src/CLAUDE.md", "app/folders/src/AGENTS.md"]},
        {"title": "For some files", "files": ["app/rules/web.md"]},
        {"title": "A rule for all", "files": ["app/rules/all.md"]},
        {"title": "A memory", "files": ["app/memory/tests.md"]},
        {"title": "Off", "skills": {"draw": "off"}},
        {"title": "By name", "skills": {"draw": "name-only"}},
        {"title": "On", "skills": {"other": "on"}},
        // One that is both shortened and switched off takes what it took, and no more than that.
        {"title": "Both", "files": ["every project/skills/draw/SKILL.md"], "skills": {"draw": "off"}},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let told = read().await.unwrap();
    let less = |told: &Value, at: usize| told["changes"][at]["less"].as_i64().unwrap_or(0);
    assert!(less(&told, 0) > 0 && less(&told, 3) < 0, "{told}");
    for at in [1, 2] {
        assert_eq!(less(&told, at), 0, "{}", told["changes"][at]);
    }
    // Every chat reads the line of a memory, and none all of it before it looks.
    assert!((1..40).contains(&less(&told, 4)), "{}", told["changes"][4]);
    assert_eq!((less(&told, 5), less(&told, 7)), (draw, -other));
    assert_eq!(less(&told, 8), draw);
    assert!((1..draw).contains(&less(&told, 6)));
    // Once it is made it takes nothing more off.
    let first = json!([told["changes"][0]["id"]]);
    own.ask(json!({"op": "accept", "id": id, "changes": first}))
        .await
        .unwrap();
    assert_eq!(less(&read().await.unwrap(), 0), 0);
    // Of two that are for every chat and one project all together, and of those of two projects nothing: no chat
    // has both.
    let says = |files: Value| {
        let text = json!({"changes": [
            {"title": "All", "skills": {"other": "on"}},
            {"title": "One", "files": files},
        ]});
        std::fs::write(folder.join("proposal.json"), text.to_string()).unwrap();
    };
    std::fs::write(folder.join("files/other/AGENTS.md"), "Less.").unwrap();
    says(json!(["app/rules/all.md"]));
    let told = read().await.unwrap();
    assert!(told["less"].is_null(), "{told}");
    std::fs::write(folder.join("files/other/AGENTS.md"), "Another.").unwrap();
    std::fs::remove_file(folder.join("files/app/rules/all.md")).unwrap();
    std::fs::write(copy("rules/none.md"), "For every file.").unwrap();
    says(json!(["app/rules/none.md"]));
    let told = read().await.unwrap();
    let all: i64 = (0..3).map(|at| less(&told, at)).sum();
    assert_eq!((less(&told, 0), told["less"].as_i64()), (-other, Some(all)));
    assert!(less(&told, 1) < 0 && less(&told, 2) > 0, "{told}");
    // Of two that shorten one skill and switch it off, together no more than it takes.
    let (id, folder) = own.asks(json!({"op": "ask"})).await;
    let skill = "every project/skills/draw/SKILL.md";
    let text = "---\nname: draw\ndescription: Draws.\n---\n";
    std::fs::write(folder.join("files").join(skill), text).unwrap();
    let says = json!({"changes": [
        {"title": "Shorter", "files": [skill]},
        {"title": "Off", "skills": {"draw": "off"}},
    ]});
    std::fs::write(folder.join("proposal.json"), says.to_string()).unwrap();
    let told = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert!(less(&told, 0) > 0 && less(&told, 1) == draw, "{told}");
    assert_eq!(told["less"].as_i64(), Some(draw));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_skill_an_agent_would_delete_says_what_goes_with_it() {
    let own = Computer::new();
    own.look().await;
    let draw = "home/.claude/skills/draw/SKILL.md";
    let opened = own.ask(json!({"op": "open", "path": own.at(draw)})).await;
    assert_eq!(opened.unwrap()["others"], 1);
    let (id, folder) = own
        .asks(json!({"op": "ask", "files": [own.at(draw)]}))
        .await;
    let facts = std::fs::read_to_string(folder.join("facts.json")).unwrap();
    let facts: Value = serde_json::from_str(&facts).unwrap();
    let fact = &facts["files"][0];
    assert_eq!(
        (&fact["switchedAs"], &fact["otherFiles"]),
        (&json!("draw"), &json!(1))
    );
    std::fs::remove_file(folder.join("files").join(fact["file"].as_str().unwrap())).unwrap();
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    let first = read().await.unwrap();
    // One more lies there since: its reader is asked anew.
    own.write("home/.claude/skills/draw/more/ink.md", "Ink.");
    assert_eq!(own.accepts(&id, &first).await.unwrap_err(), MORE);
    assert!(own.path(DRAWS).exists());
    let before = read().await.unwrap();
    let file = &before["changes"][0]["files"][0];
    assert_eq!(
        (&file["kind"], &file["others"]),
        (&json!("deleted"), &json!(2))
    );
    let done = own.accepts(&id, &before).await.unwrap();
    assert_eq!(
        (&done["done"], own.path("home/.claude/skills/draw").exists()),
        (&json!(1), false)
    );
    // What was made is no file somebody changed since.
    let after = read().await.unwrap();
    assert_eq!(
        (
            &after["changes"][0]["done"],
            after["changes"][0]["files"][0]["changed"].is_null()
        ),
        (&json!(true), true)
    );
    own.ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    assert_eq!(
        own.read("home/.claude/skills/draw/more/pens.md").as_deref(),
        Some("Pens.")
    );
    let again = read().await.unwrap();
    assert_eq!(again["changes"][0]["done"], false);
    // What else its folder holds by now is nothing its agent did, for whoever puts it away.
    own.write("home/.claude/skills/draw/more/oil.md", "Oil.");
    let late = own.ask(json!({"op": "dismiss", "id": id}));
    assert_eq!(late.await.unwrap_err(), MORE);
    let known = [&again["changes"][0]["id"]];
    own.ask(json!({"op": "dismiss", "id": id, "changes": known}))
        .await
        .unwrap();
    assert!(!folder.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_skill_an_agent_would_switch_is_one_there_is() {
    let own = Computer::new();
    own.look().await;
    let (id, folder) = own
        .asks(json!({"op": "ask", "projects": [own.at("work/app")]}))
        .await;
    let says = |skills: Value| {
        let text = json!({"changes": [{"title": "Fewer skills", "skills": skills}]});
        std::fs::write(folder.join("proposal.json"), text.to_string()).unwrap();
    };
    let read = || own.ask(json!({"op": "proposal", "id": id}));
    // All of a change or none of it.
    says(json!({"draw": "off", "gone": "off"}));
    let done = own.accepts(&id, &read().await.unwrap()).await.unwrap();
    assert_eq!(
        (&done["done"], Computer::left(&done)),
        (&json!(0), vec!["There is no skill of this name."])
    );
    assert_eq!(
        own.read("home/.claude/settings.json").as_deref(),
        Some(SETTINGS)
    );
    says(json!({"draw": "off", "other": "name-only"}));
    let done = own.accepts(&id, &read().await.unwrap()).await.unwrap();
    assert_eq!((&done["done"], done["left"].is_null()), (&json!(1), true));
    assert_eq!(
        own.settings()["skillOverrides"],
        json!({"draw": "off", "other": "name-only"})
    );
}

// ── What there is ───────────────────────────────────────────────────────

/// Codex reads one of the two alone, as it does in a project.
#[tokio::test(flavor = "multi_thread")]
async fn of_two_instructions_of_codex_one_is_read() {
    let own = Computer::new();
    own.write("home/.codex/AGENTS.md", "Mine.");
    own.write("home/.codex/AGENTS.override.md", "");
    let there = |look: &Value, name: &str| {
        let path = own.at(&format!("home/.codex/{name}"));
        names(&look["items"], "path").contains(&path.as_str())
    };
    let look = own.look().await;
    assert!(there(&look, "AGENTS.md") && !there(&look, "AGENTS.override.md"));
    own.write("home/.codex/AGENTS.override.md", "In its place.");
    let look = own.look().await;
    assert!(!there(&look, "AGENTS.md") && there(&look, "AGENTS.override.md"));
}

/// A rule may be for what nobody has committed yet, and never is for what git ignores.
#[tokio::test(flavor = "multi_thread")]
async fn a_rule_for_new_files_is_for_something() {
    let own = Computer::new();
    own.write("work/app/nowhere/new.ts", "let b;");
    let look = own.look().await;
    assert!(own.file(&look, "work/app/.claude/rules/none.md")["flags"].is_null());
    let own = Computer::new();
    own.write("work/app/nowhere/new.ts", "let b;");
    own.write("work/app/.gitignore", "nowhere\n");
    let look = own.look().await;
    assert_eq!(
        own.file(&look, "work/app/.claude/rules/none.md")["flags"],
        json!(["nowhere"])
    );
}

/// A file may be written twice in a second and be as long as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_text_as_long_as_the_last_one_is_read_again() {
    let own = Computer::new();
    let tests = own.memory("work/app", "tests.md");
    own.write(&tests, "Run one.");
    let before = own.look().await;
    own.write(&tests, "Run two.");
    let after = own.look().await;
    let version = |look: &Value| own.file(look, &tests)["version"].clone();
    assert_ne!(version(&before), version(&after));
}
