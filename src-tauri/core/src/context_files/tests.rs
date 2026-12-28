//! The whole of it over folders of a computer made up for it, and over this computer's own for whoever
//! asks.
use super::{kinds::project_key, look::*, *};
use crate::{chat_files::WORKSPACE, parts::Chats, App};
use serde_json::{json, value::RawValue, Map, Value};
use std::{
    collections::HashSet,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

mod changes;

/// A computer with a home folder, two projects and an app that knows a chat of one of them.
struct Computer {
    dir: tempfile::TempDir,
    base: String,
    app: App,
    id: String,
}

const DRAW: &str = "---\nname: draw\ndescription: Draws pictures.\n---\nDraw.";
const SETTINGS: &str = "{\n  \"model\": \"opus\",\n  \"tui\": \"fullscreen\"\n}\n";
const LIST: &str = "# Memories\n\n- [Builds](builds.md) \u{2014} how to build\n- [Tests](tests.md) \u{2014} how to test\n";
const BUILDS: &str = "---\nname: builds\ndescription: How to build it; the long way\nmetadata:\n  type: project\n---\n\nRun make.\n\n**Why:** The script is slow.\n\nSee [[tests]] and [[gone-note]].\n";
const TESTS: &str = "---\nname: tests\ndescription: How to test it\n---\n\nRun make test.\n";

fn git(folder: &Path, args: &[&str]) -> bool {
    let mut git = Command::new("git");
    git.arg("-C")
        .arg(folder)
        .args(["-c", "user.name=T", "-c", "user.email=t@t.t"])
        .args(args);
    git.output().is_ok_and(|output| output.status.success())
}

impl Computer {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(dir.path()).unwrap();
        let base = super::kinds::slashed(&real.to_string_lossy());
        let base = base.strip_prefix("//?/").unwrap_or(&base).to_owned();
        // By the name the folder has, which that of a temporary one may cut short.
        let data = std::path::PathBuf::from(format!("{base}/data"));
        std::fs::create_dir_all(&data).unwrap();
        let app = App::headless(&data);
        app.manage(Places::default());
        serves(&data);
        app.manage(Home(format!("{base}/home")));
        let id = crate::profiles::installation(&app).unwrap().id;
        let own = Self { dir, base, app, id };
        for (path, text) in [
            ("home/.claude/CLAUDE.md", "Be brief."),
            ("home/.claude/settings.json", SETTINGS),
            ("home/.claude/skills/draw/SKILL.md", DRAW),
            ("home/.claude/skills/draw/more/pens.md", "Pens."),
            (
                "home/.claude/skills/other/SKILL.md",
                "---\nname: other\ndescription: Another.\n---\n",
            ),
            (
                "work/app/CLAUDE.md",
                "Build with make. The rules are in `web.md`.",
            ),
            (
                "work/app/.claude/rules/web.md",
                "---\npaths:\n  - \"src/**/*.ts\"\n---\nNo classes.",
            ),
            (
                "work/app/.claude/rules/none.md",
                "---\npaths:\n  - \"nowhere/**\"\n---\nNothing.",
            ),
            ("work/app/src/a.ts", "let a;"),
            ("work/app/src/CLAUDE.md", "In here."),
            ("work/other/AGENTS.md", "Another."),
        ] {
            own.write(path, text);
        }
        let app = own.dir.path().join("work/app");
        assert!(
            git(&app, &["init", "-q"]) && git(&app, &["add", "-A"]),
            "git is there"
        );
        assert!(git(&app, &["commit", "-qm", "docs: the first rules"]));
        for (name, text) in [
            ("MEMORY.md", LIST),
            ("builds.md", BUILDS),
            ("tests.md", TESTS),
            ("lost.md", "Nobody leads here."),
        ] {
            own.write(&own.memory("work/app", name), text);
        }
        own.write(&own.memory("work/other", "MEMORY.md"), "- [One](one.md)");
        own.write(&own.memory("work/other", "one.md"), "One.");
        own.write(&own.memory("work/gone", "builds.md"), BUILDS);
        own.write(&own.memory("work/gone", "deep/two.md"), "Two.");
        own.chats();
        own
    }

    fn memory(&self, project: &str, name: &str) -> String {
        let path = self.at(project).replace('/', std::path::MAIN_SEPARATOR_STR);
        format!("home/.claude/projects/{}/memory/{name}", project_key(&path))
    }

    fn at(&self, path: &str) -> String {
        format!("{}/{path}", self.base)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.path().join(path)).ok()
    }

    /// Two chats: one of an app that wrote a memory for words of its user's, and one that read it.
    fn chats(&self) {
        let call = |path: String| json!({"type": "activity", "text": "", "tool": {"id": path, "revision": 1, "category": "tool", "name": "Read", "status": "complete", "operation": "read", "path": path}});
        let builds = self.at(&self.memory("work/app", "builds.md"));
        let chat = |id: &str, title: &str, asked: &str, blocks: Value, edits: Value| {
            let chat = json!({
                "id": id, "title": title, "settings": {"provider": "claude"},
                "location": {"computerId": "pc", "environmentId": self.id, "path": self.at("work/app").replace('/', "\\")},
                "messages": [
                    {"id": "u", "role": "user", "createdAt": "2026-12-01T10:00:00.000Z", "blocks": [{"type": "markdown", "text": asked}]},
                    {"id": format!("{id}-r"), "runId": if id == "one" { "00000001-1" } else { "00000002-1" }, "role": "assistant", "createdAt": "2026-12-01T10:00:00.000Z", "blocks": blocks, "fileChanges": {"revision": 1, "edits": edits}},
                ],
            });
            RawValue::from_string(chat.to_string()).unwrap()
        };
        let hunk = json!([{"oldStart": 0, "oldLines": 0, "newStart": 1, "newLines": 2, "lines": ["+a", "+b"]}]);
        let one = chat(
            "one",
            "Make it build",
            "Remember how to build",
            json!([{"type": "activity", "text": "", "tool": {"id": "s", "revision": 1, "category": "skill", "name": "Skill: draw", "status": "complete"}}]),
            json!([{"id": "e", "files": [{"path": builds, "kind": "added", "hunks": hunk}]}]),
        );
        let two = chat(
            "two",
            "Fix a test",
            "Fix it",
            json!([call(builds), call(self.at("work/app/src/a.ts"))]),
            json!([]),
        );
        let named = [("one", Some(&*one)), ("two", Some(&*two))];
        let data = self.dir.path().join("data");
        WORKSPACE
            .save(
                &data,
                &Map::new(),
                &named,
                &Chats::default(),
                &HashSet::new(),
            )
            .unwrap();
    }

    /// A chat more for each of these folders, which it worked in.
    fn worked_in(&self, folders: &[&str]) {
        let more = folders.iter().enumerate().map(|(at, folder)| {
            let id = format!("more-{at}");
            let chat = json!({
                "id": id, "title": "More", "settings": {"provider": "claude"},
                "location": {"computerId": "pc", "environmentId": self.id, "path": self.at(folder).replace('/', "\\")},
                "messages": [
                    {"id": "u", "role": "user", "createdAt": "2026-12-01T10:00:00.000Z", "blocks": [{"type": "markdown", "text": "Go on"}]},
                    {"id": format!("{id}-r"), "runId": format!("0000000{}-1", at + 3), "role": "assistant", "createdAt": "2026-12-01T10:00:00.000Z", "blocks": []},
                ],
            });
            (id, RawValue::from_string(chat.to_string()).unwrap())
        });
        let more: Vec<_> = more.collect();
        let more = more.iter().map(|(id, chat)| (id.as_str(), Some(&**chat)));
        let named: Vec<_> = [("one", None), ("two", None)]
            .into_iter()
            .chain(more)
            .collect();
        let (data, none) = (self.dir.path().join("data"), HashSet::new());
        WORKSPACE
            .save(&data, &Map::new(), &named, &Chats::default(), &none)
            .unwrap();
    }

    async fn ask(&self, request: Value) -> Result<Value, String> {
        let request = serde_json::from_value(request).unwrap();
        manage(self.app.clone(), self.id.clone(), request).await
    }

    /// A look once the chats are read.
    async fn look(&self) -> Value {
        self.ask(json!({"op": "look"})).await.unwrap();
        while self.app.state::<Places>().is_reading() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        self.ask(json!({"op": "look", "again": true}))
            .await
            .unwrap()
    }

    fn file(&self, look: &Value, path: &str) -> Value {
        let path = self.at(path);
        let items = look["items"].as_array().unwrap();
        let own = items.iter().find(|item| item["path"] == path.as_str());
        own.unwrap_or_else(|| panic!("{path} is not there")).clone()
    }

    /// A file as its reader saw it, for a change of it.
    fn seen(&self, look: &Value, path: &str) -> Value {
        let own = self.file(look, path);
        json!({"path": own["path"], "was": own["version"]})
    }

    /// The same of a skill, which goes with all its folder held as it was opened.
    async fn opened(&self, path: &str) -> Value {
        let own = self.ask(json!({"op": "open", "path": self.at(path)}));
        let own = own.await.unwrap();
        json!({"path": own["path"], "was": own["version"], "holds": own["holds"]})
    }

    /// The same for a switch, which goes by what it is called.
    fn shown(&self, look: &Value, path: &str) -> Value {
        let own = self.file(look, path);
        json!({"path": own["path"], "name": own["name"]})
    }
}

fn names<'a>(of: &'a Value, field: &str) -> Vec<&'a str> {
    of.as_array()
        .into_iter()
        .flatten()
        .filter_map(|own| own[field].as_str())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_look_tells_all_there_is_and_how_it_is_used() {
    let own = Computer::new();
    let look = own.look().await;
    assert_eq!(names(&look["projects"], "name"), ["app", "other"]);
    // The home folder of whoever runs the tests lies above this one.
    let here = |item: &&Value| {
        item["path"]
            .as_str()
            .is_some_and(|path| path.starts_with(&own.base))
    };
    let mut names: Vec<_> = look["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(here)
        .map(|item| {
            format!(
                "{} {} {} {}",
                item["kind"].as_str().unwrap(),
                item["name"].as_str().unwrap(),
                item["loads"].as_str().unwrap(),
                item["used"]["chats"]
            )
        })
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "instructions AGENTS.md start 0",
            "instructions CLAUDE.md start 2",
            "instructions CLAUDE.md start 2",
            "instructions src/CLAUDE.md touch 1",
            "list MEMORY.md start 0",
            "list MEMORY.md start 2",
            "memory builds look 1",
            "memory lost look 0",
            "memory one look 0",
            "memory tests look 0",
            "rule none touch 0",
            "rule web touch 1",
            "skill draw use 1",
            "skill other use 0",
        ]
    );
    let builds = own.file(&look, &own.memory("work/app", "builds.md"));
    assert_eq!(
        (builds["writer"]["title"].as_str(), builds["flags"].clone()),
        (Some("Make it build"), json!(["dead"]))
    );
    assert_eq!(
        own.file(&look, &own.memory("work/app", "lost.md"))["flags"],
        json!(["lost"])
    );
    assert_eq!(
        own.file(&look, "work/app/.claude/rules/none.md")["flags"],
        json!(["nowhere"])
    );
    assert_eq!(
        own.file(&look, "home/.claude/skills/other/SKILL.md")["flags"],
        json!(["unused"])
    );
    let start = &look["projects"][0]["claudeStart"];
    assert!(
        start["instructions"].as_u64() > Some(5)
            && start["lists"].as_u64() > Some(5)
            && start["skills"].as_u64() > Some(5)
    );
    // The project whose folder is not there left two memories, one of which another project has too.
    let gone = &look["gone"][0];
    assert_eq!(
        (gone["files"].as_u64(), gone["same"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(look["gone"].as_array().unwrap().len(), 1);

    // One of them opened: who wrote it and for which words, who read it, and where it leads.
    let opened = own
        .ask(json!({"op": "open", "path": builds["path"]}))
        .await
        .unwrap();
    assert_eq!(
        (opened["text"].as_str(), opened["why"].as_str()),
        (Some(BUILDS), Some("The script is slow."))
    );
    let event = &opened["story"][0];
    assert_eq!(
        (
            event["asked"].as_str(),
            event["added"].as_u64(),
            event["fresh"].as_bool()
        ),
        (Some("Remember how to build"), Some(2), Some(true))
    );
    assert_eq!(
        (event["chat"]["id"].as_str(), event["reply"].as_str()),
        (Some("one"), Some("one-r"))
    );
    assert_eq!(self::names(&opened["readers"], "title"), ["Fix a test"]);
    assert_eq!(
        (
            self::names(&opened["leads"], "name"),
            opened["dead"].clone()
        ),
        (vec!["tests"], json!(["gone-note"]))
    );
    // A file of the repository has its commits, and leads to the rule it names.
    let opened = own
        .ask(json!({"op": "open", "path": own.at("work/app/CLAUDE.md")}))
        .await
        .unwrap();
    assert_eq!(opened["story"][0]["commit"], "docs: the first rules");
    assert_eq!(
        (
            opened["story"][0]["fresh"].as_bool(),
            self::names(&opened["leads"], "name")
        ),
        (Some(true), vec!["web"])
    );
    let none = own
        .ask(json!({"op": "open", "path": own.at("work/app/src/a.ts")}))
        .await;
    assert!(none.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_goes_over_what_was_seen_and_is_taken_back() {
    let own = Computer::new();
    let look = own.look().await;
    let builds = own.memory("work/app", "builds.md");
    let list = own.memory("work/app", "MEMORY.md");

    // Its text, over the version its reader saw and no other.
    let web = "work/app/.claude/rules/web.md";
    let seen = own.seen(&look, web);
    let write = |text: &str, was: &Value| json!({"op": "write", "path": was["path"], "text": text, "was": was["was"]});
    let done = own.ask(write("New.", &seen)).await.unwrap();
    assert_eq!(own.read(web).as_deref(), Some("New."));
    let late = own.ask(write("Late.", &seen)).await.unwrap_err();
    assert!(late.contains("changed meanwhile"), "{late}");
    let none = own
        .ask(write(
            "x",
            &json!({"path": own.at("work/app/src/a.ts"), "was": "0"}),
        ))
        .await;
    assert!(none.is_err());
    let undone = own
        .ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    assert_eq!(
        (
            undone["done"].as_u64(),
            own.read(web).unwrap().contains("No classes.")
        ),
        (Some(1), true)
    );
    assert!(own
        .ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .is_err());

    // A memory goes with its line, a skill with all its folder holds.
    let files = [
        own.seen(&look, &builds),
        own.opened("home/.claude/skills/draw/SKILL.md").await,
        own.seen(&look, &list),
    ];
    let done = own
        .ask(json!({"op": "delete", "files": files}))
        .await
        .unwrap();
    assert_eq!(
        (done["done"].as_u64(), done["left"].as_array().map(Vec::len)),
        (Some(2), Some(1))
    );
    assert_eq!(
        (
            own.read(&builds),
            own.read("home/.claude/skills/draw/more/pens.md")
        ),
        (None, None)
    );
    assert_eq!(
        own.read(&list).unwrap(),
        LIST.replace("- [Builds](builds.md) \u{2014} how to build\n", "")
    );
    let after = own.look().await;
    assert_eq!(after["undo"][0]["says"], "Deleted 2 files");
    own.ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    assert_eq!(
        (own.read(&builds).as_deref(), own.read(&list).as_deref()),
        (Some(BUILDS), Some(LIST))
    );
    assert_eq!(
        own.read("home/.claude/skills/draw/more/pens.md").as_deref(),
        Some("Pens.")
    );

    // To another project, with what its list said of it.
    let to = own.memory("work/other", "builds.md");
    let done = own
        .ask(json!({"op": "move", "files": [own.seen(&look, &builds)], "to": own.at("work/other")}))
        .await
        .unwrap();
    assert_eq!(
        (
            done["done"].as_u64(),
            own.read(&builds),
            own.read(&to).as_deref()
        ),
        (Some(1), None, Some(BUILDS)),
        "{done}"
    );
    let theirs = own.memory("work/other", "MEMORY.md");
    assert_eq!(
        own.read(&theirs).unwrap(),
        "- [One](one.md)\n- [Builds](builds.md) \u{2014} how to build\n"
    );
    own.ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    assert_eq!(
        (
            own.read(&builds).as_deref(),
            own.read(&to),
            own.read(&list).as_deref()
        ),
        (Some(BUILDS), None, Some(LIST))
    );
    assert_eq!(own.read(&theirs).as_deref(), Some("- [One](one.md)"));

    // What its list does not name gets a line, and a link to nothing goes, its words not.
    let lost = own.memory("work/app", "lost.md");
    let done = own
        .ask(json!({"op": "list", "files": [own.seen(&look, &lost)]}))
        .await
        .unwrap();
    assert_eq!(
        (done["done"].as_u64(), own.read(&list).unwrap()),
        (Some(1), format!("{LIST}- [lost](lost.md)\n"))
    );
    let done = own
        .ask(json!({"op": "mend", "files": [own.seen(&look, &builds)]}))
        .await
        .unwrap();
    assert_eq!(done["done"], 1);
    assert_eq!(
        own.read(&builds).unwrap(),
        BUILDS.replace("[[gone-note]]", "gone-note")
    );

    // The memories of a project that is gone go together, and come back so.
    let gone = own.memory("work/gone", "builds.md");
    let folder = json!({"path": look["gone"][0]["path"], "was": look["gone"][0]["version"]});
    let kept = json!({"path": own.at(builds.rsplit_once('/').unwrap().0), "was": "0"});
    let done = own
        .ask(json!({"op": "drop", "folders": [folder, kept]}))
        .await
        .unwrap();
    assert_eq!(
        (
            done["done"].as_u64(),
            done["left"].as_array().map(Vec::len),
            own.read(&gone)
        ),
        (Some(1), Some(1), None)
    );
    assert!(own.read(&builds).is_some());
    own.ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    assert_eq!(
        own.read(&own.memory("work/gone", "deep/two.md")).as_deref(),
        Some("Two.")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn skills_and_rules_are_switched_in_the_settings_and_back() {
    let own = Computer::new();
    let look = own.look().await;
    let (web, all) = (
        own.at("work/app/.claude/rules/web.md"),
        own.at("home/.claude/CLAUDE.md"),
    );
    let files = [
        own.shown(&look, "home/.claude/skills/draw/SKILL.md"),
        own.shown(&look, "work/app/.claude/rules/web.md"),
        own.shown(&look, "home/.claude/CLAUDE.md"),
    ];
    let settings = "home/.claude/settings.json";
    let done = own
        .ask(json!({"op": "switch", "files": files, "to": "off"}))
        .await
        .unwrap();
    assert_eq!(done["done"], 3);
    let text = own.read(settings).unwrap();
    assert!(
        text.starts_with("{\n  \"model\": \"opus\",\n  \"tui\": \"fullscreen\",\n"),
        "{text}"
    );
    let set: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(set["skillOverrides"], json!({"draw": "off"}));
    let excludes: Vec<&str> = set["claudeMdExcludes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        excludes,
        [
            web.clone(),
            all.clone(),
            own.at("data/profiles/claude/*/CLAUDE.md"),
        ]
    );
    let look = own.look().await;
    for path in [
        "home/.claude/skills/draw/SKILL.md",
        "work/app/.claude/rules/web.md",
        "home/.claude/CLAUDE.md",
    ] {
        assert_eq!(own.file(&look, path)["off"], "off", "{path}");
    }
    let name = own
        .ask(json!({"op": "switch", "files": [files[0]], "to": "name"}))
        .await
        .unwrap();
    assert_eq!(
        own.file(&own.look().await, "home/.claude/skills/draw/SKILL.md")["off"],
        "name"
    );
    own.ask(json!({"op": "undo", "id": name["undo"]}))
        .await
        .unwrap();
    assert_eq!(own.read(settings).unwrap(), text);
    own.ask(json!({"op": "undo", "id": done["undo"]}))
        .await
        .unwrap();
    assert_eq!(own.read(settings).as_deref(), Some(SETTINGS));
    // On again by hand leaves nothing behind either.
    own.ask(json!({"op": "switch", "files": files, "to": "off"}))
        .await
        .unwrap();
    own.ask(json!({"op": "switch", "files": files}))
        .await
        .unwrap();
    assert_eq!(own.read(settings).as_deref(), Some(SETTINGS));
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_an_agent_proposes_reaches_a_file_before_a_yes() {
    let own = Computer::new();
    own.look().await;
    let asked = own
        .ask(json!({"op": "ask", "projects": [own.at("work/app")], "words": "Make it shorter"}))
        .await
        .unwrap();
    let (id, folder) = (
        asked["id"].as_str().unwrap(),
        asked["folder"].as_str().unwrap(),
    );
    assert_eq!(asked["title"], "Tidy up the context of app");
    let message = asked["message"].as_str().unwrap();
    assert!(is_proposal(folder) && message.ends_with("Make it shorter") && message.contains(id));
    let at = |name: &str| Path::new(folder).join(id).join(name);
    own.ask(json!({"op": "begun", "id": id, "chat": "one"}))
        .await
        .unwrap();
    let guide = std::fs::read_to_string(at("HOW-TO.md")).unwrap();
    assert!(guide.contains("proposal.json") && guide.ends_with("Make it shorter\n"));
    let facts: Value =
        serde_json::from_str(&std::fs::read_to_string(at("facts.json")).unwrap()).unwrap();
    let mut copies = names(&facts["files"], "file");
    copies.sort_unstable();
    assert_eq!(
        copies,
        [
            "app/CLAUDE.md",
            "app/folders/src/CLAUDE.md",
            "app/memory/MEMORY.md",
            "app/memory/builds.md",
            "app/memory/lost.md",
            "app/memory/tests.md",
            "app/rules/none.md",
            "app/rules/web.md"
        ]
    );
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert_eq!(
        (
            read["ready"].as_bool(),
            read["changes"].as_array().map(Vec::len)
        ),
        (Some(false), Some(0))
    );

    // What its agent makes of the copies.
    let copy = |name: &str| at("files").join(name);
    std::fs::write(copy("app/memory/builds.md"), "Run make. Run make test.").unwrap();
    std::fs::remove_file(copy("app/memory/tests.md")).unwrap();
    std::fs::write(
        copy("app/memory/new.md"),
        "---\ndescription: Something new\n---\nNew.",
    )
    .unwrap();
    std::fs::write(copy("app/rules/web.md"), "Shorter.").unwrap();
    std::fs::remove_file(copy("app/rules/none.md")).unwrap();
    std::fs::write(at("proposal.json"), json!({"summary": "Less to read.", "changes": [
        {"title": "Join two memories", "why": "They belong together.", "files": ["app/memory/builds.md", "files/app/memory/tests.md", "app/memory/lost.md"]},
        {"title": "A new memory", "why": "Nobody had it.", "files": ["app/memory/new.md"]},
        {"title": "Shorten a rule", "why": "Said twice.", "files": ["app/rules/web.md"], "skills": {"draw": "name-only"}},
        {"title": "Nothing at all", "why": "", "files": ["app/CLAUDE.md"]},
    ]}).to_string()).unwrap();
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert_eq!(
        (read["ready"].as_bool(), read["summary"].as_str()),
        (Some(true), Some("Less to read."))
    );
    let changes = read["changes"].as_array().unwrap();
    assert_eq!(
        names(&read["changes"], "title"),
        [
            "Join two memories",
            "A new memory",
            "Shorten a rule",
            "Also changed"
        ]
    );
    let files = &changes[0]["files"];
    // With what is done to their list by itself.
    assert_eq!(
        (names(files, "kind"), names(files, "name")),
        (
            vec!["updated", "deleted", "updated"],
            vec!["memory/builds.md", "memory/tests.md", "memory/MEMORY.md"]
        )
    );
    assert_eq!(
        (&files[2]["itself"], &files[2]["hunks"][0]["lines"][3]),
        (
            &json!(true),
            &json!("-- [Tests](tests.md) \u{2014} how to test")
        )
    );
    assert_eq!(
        files[0]["path"],
        own.at(&own.memory("work/app", "builds.md")).as_str()
    );
    assert!(files[0]["was"].as_u64() > files[0]["now"].as_u64() && files[0]["changed"].is_null());
    assert_eq!(
        changes[2]["skills"],
        json!([{"name": "draw", "to": "name"}])
    );
    assert_eq!(names(&changes[3]["files"], "name"), ["rules/none.md"]);
    // Nothing of it is in the files yet.
    let (builds, tests, new) = (
        own.memory("work/app", "builds.md"),
        own.memory("work/app", "tests.md"),
        own.memory("work/app", "new.md"),
    );
    assert_eq!(
        (
            own.read(&builds).as_deref(),
            own.read(&tests).as_deref(),
            own.read(&new)
        ),
        (Some(BUILDS), Some(TESTS), None)
    );

    // Two of the changes, and no other.
    let accept = |ids: &[&Value]| json!({"op": "accept", "id": id, "changes": ids});
    let done = own
        .ask(accept(&[&changes[0]["id"], &changes[1]["id"]]))
        .await
        .unwrap();
    assert_eq!(
        (done["done"].as_u64(), done["left"].as_array()),
        (Some(2), None)
    );
    assert_eq!(
        (own.read(&builds).as_deref(), own.read(&tests)),
        (Some("Run make. Run make test."), None)
    );
    let list = own.read(&own.memory("work/app", "MEMORY.md")).unwrap();
    assert_eq!(list, "# Memories\n\n- [Builds](builds.md) \u{2014} how to build\n- [new](new.md) \u{2014} Something new\n");
    assert!(own
        .read("work/app/.claude/rules/web.md")
        .unwrap()
        .contains("No classes."));
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let state: Vec<_> = read["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|own| own["done"].as_bool().unwrap())
        .collect();
    assert_eq!(state, [true, true, false, false]);

    // One is taken back, and may be made again.
    own.ask(json!({"op": "undo", "id": read["changes"][0]["undo"]}))
        .await
        .unwrap();
    assert_eq!(
        (own.read(&builds).as_deref(), own.read(&tests).as_deref()),
        (Some(BUILDS), Some(TESTS))
    );
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert_eq!(read["changes"][0]["done"], false);

    // Somebody changed the rule since: all of that change stays undone, its skill too.
    own.write("work/app/.claude/rules/web.md", "Theirs.");
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    let theirs = read["changes"][2]["files"][0]["changed"].as_bool();
    let done = own.ask(accept(&[&changes[2]["id"]])).await.unwrap();
    assert_eq!(
        (done["done"].as_u64(), done["left"].as_array().map(Vec::len)),
        (Some(0), Some(1))
    );
    assert_eq!(
        (
            own.read("work/app/.claude/rules/web.md").as_deref(),
            own.read("home/.claude/settings.json").as_deref()
        ),
        (Some("Theirs."), Some(SETTINGS))
    );
    assert_eq!(theirs, Some(true));

    // The chat it is of wrote a memory itself, before it was one of a proposal: that is told of.
    let look = own.look().await;
    assert_eq!(names(&look["proposals"], "about"), ["the context of app"]);
    assert_eq!(look["proposals"][0]["chat"], "one");
    let read = own.ask(json!({"op": "proposal", "id": id})).await.unwrap();
    assert_eq!(read["strays"], json!([own.at(&builds)]));
    // Whoever puts it away knows of all it still has.
    let late = own.ask(json!({"op": "dismiss", "id": id, "changes": [read["changes"][0]["id"]]}));
    assert_eq!(late.await.unwrap_err(), "There are other changes by now.");
    let known: Vec<&Value> = read["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|own| &own["id"])
        .collect();
    own.ask(json!({"op": "dismiss", "id": id, "changes": known}))
        .await
        .unwrap();
    assert!(
        !at("facts.json").exists() && own.ask(json!({"op": "proposal", "id": id})).await.is_err()
    );
}

/// Prints what there is on this computer, read alone: `CONTEXT_DATA` names a copy of the app's data that
/// has `workspace.json`, `installation.json` and the chats, and gets the ledger.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "reads the files of this computer's own CLIs"]
async fn this_computers_own() {
    let data = std::path::PathBuf::from(std::env::var_os("CONTEXT_DATA").expect("CONTEXT_DATA"));
    let app = App::headless(&data);
    app.manage(Places::default());
    let id = match std::env::var("CONTEXT_ENVIRONMENT") {
        Ok(id) => id,
        Err(_) => crate::profiles::installation(&app).unwrap().id,
    };
    let of = Where::new(app.clone(), id).unwrap();
    let began = Instant::now();
    let first = look(&of, false).await.unwrap();
    println!(
        "first look {:?}, {} files, {} projects",
        began.elapsed(),
        first.overview.items.len(),
        first.overview.projects.len()
    );
    while app.state::<Places>().is_reading() {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    println!("chats read after {:?}", began.elapsed());
    tokio::time::sleep(Duration::from_secs(12)).await;
    let began = Instant::now();
    let own = look(&of, true).await.unwrap();
    println!("second look {:?}", began.elapsed());
    let text = serde_json::to_string(&own).unwrap();
    println!("{} KB", text.len() / 1000);
    if let Some(out) = std::env::var_os("CONTEXT_OUT") {
        std::fs::write(out, text).unwrap();
    }
    if let Some(path) = std::env::var_os("CONTEXT_OPEN") {
        let began = Instant::now();
        let own = open(&of, &path.to_string_lossy()).await.unwrap();
        println!(
            "opened in {:?}: {}",
            began.elapsed(),
            serde_json::to_string_pretty(&own).unwrap()
        );
    }
}
