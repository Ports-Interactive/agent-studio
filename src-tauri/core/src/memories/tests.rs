use super::*;
use crate::protocol::activity::{ToolActivity, ToolDecoder};
use serde_json::json;

const PROJECT: &str = "projects/C--Users-me-code/memory";

#[test]
fn which_files_are_memories_and_which_is_which() {
    for memory in [
        r"C:\Users\me\.claude\projects\C--Users-me-code\memory\a-note.md",
        "/home/me/.claude/projects/-home-me-code/memory/a-note.md",
        "/home/me/.local/share/x/profiles/claude/one/agent-memory/reviewer/a.md",
        "/home/me/.codex/memories/rules.md",
        r"D:\code\CLAUDE.md",
        "sub/claude.local.md",
    ] {
        assert!(is_memory(memory), "{memory}");
    }
    for other in [
        r"C:\code\docs\memory\a.md",
        "/home/me/code/projects/one/memory/a.md",
        "/home/me/.claude/projects/-home-me-code/memory",
        "/home/me/code/AGENTS.md",
        "/home/me/code/.claude/rules/a.md",
    ] {
        assert!(!is_memory(other), "{other}");
    }
    assert!(is_list(&format!("/home/me/.claude/{PROJECT}/MEMORY.md")));
    assert!(!is_list("/home/me/code/MEMORY.md"));
    // Two accounts that share their projects name one memory by paths of their own.
    let shared = format!("C:/Users/me/.claude/{PROJECT}/A.md");
    let linked = format!(r"C:\data\profiles\claude\one\{PROJECT}\a.md").replace('/', "\\");
    assert_eq!(key_of(&shared), key_of(&linked));
    assert_ne!(
        key_of(&shared),
        key_of(&shared.replace("me-code", "me-other"))
    );
    assert_eq!(key_of(r"C:\\code\\CLAUDE.md"), "c:/code/claude.md");
    assert_eq!(key_of("/c/code/CLAUDE.md"), "/c/code/claude.md");
    // Where a file is another by its case, so is its memory.
    let own = |name: &str| format!("/home/me/.claude/projects/-home-me-code/memory/{name}.md");
    assert_ne!(key_of(&own("Note")), key_of(&own("note")));
    assert_ne!(
        key_of("/home/me/A/CLAUDE.md"),
        key_of("/home/me/a/CLAUDE.md")
    );
}

#[test]
fn what_a_memory_says_of_itself() {
    let text = "---\nname: a\ndescription: \"Says \\\"so\\\": twice\"\nmetadata:\n  type: user\n---\n\nThe text.\n";
    assert_eq!(
        told(text),
        (Some("Says \"so\": twice".into()), "The text.\n")
    );
    let plain = "---\r\ndescription: In a word\r\n---\r\nText";
    assert_eq!(told(plain), (Some("In a word".into()), "Text"));
    assert_eq!(told("# Title\n---\n"), (None, "# Title\n---\n"));
    assert_eq!(told("---\nnever ends"), (None, "---\nnever ends"));
}

/// A reply that is told of, with what it recorded each time.
fn follows(run: &str) -> (Reply, Arc<Mutex<Vec<Record>>>) {
    let told: Arc<Mutex<Vec<Record>>> = Arc::default();
    let heard = told.clone();
    let reply = Reply::new(run, None, None, Instant::now(), move |event| {
        if let RunEvent::Memory { memory } = event {
            lock(&heard).push(memory);
        }
    });
    (reply, told)
}

fn answer(files: Value) -> Value {
    json!({"type":"control_response","response":{"subtype":"success","request_id":"studio-window-1-1",
        "response":{"rawMaxTokens":1000,"memoryFiles":files}}})
}

fn loads(path: &str, by: Option<&str>, agent: Option<&str>) -> Value {
    let reason = if by.is_some() {
        "path_glob_match"
    } else {
        "compact"
    };
    json!({"type":"control_request","request_id":"h","request":{"subtype":"hook_callback","callback_id":LOADED,
        "input":{"hook_event_name":"InstructionsLoaded","file_path":path,"memory_type":"Project",
            "load_reason":reason,"trigger_file_path":by,"agent_id":agent}}})
}

#[tokio::test]
async fn a_reply_records_what_its_model_was_given() {
    let (reply, told) = follows("run");
    // As Claude Code 2.1.358 answered and called on 2026-12-27.
    let first = json!([{"path":"C:\\code\\CLAUDE.md","type":"Project","tokens":23},
        {"path":"C:\\h\\MEMORY.md","type":"AutoMem","tokens":7}]);
    reply.claude(&answer(first.clone()));
    reply.claude(&answer(first.clone()));
    assert_eq!(lock(&told).len(), 1, "the same answer tells of nothing new");
    let rule = |name: &str| format!("C:\\code\\.claude\\rules\\{name}.md");
    reply.claude(&loads(&rule("a"), Some("C:\\code\\src\\a.rs"), None));
    reply.claude(&loads(&rule("a"), Some("C:\\code\\src\\b.rs"), None));
    // A sub-agent's own context, and what came again with a compaction.
    reply.claude(&loads(
        &rule("b"),
        Some("C:\\code\\src\\a.rs"),
        Some("agent"),
    ));
    reply.claude(&loads("C:\\code\\CLAUDE.md", None, None));
    // Another hook of the app's, and an answer that names no files.
    let mut other = loads(&rule("c"), Some("x"), None);
    other["request"]["callback_id"] = "studio-pc-gate".into();
    reply.claude(&other);
    reply.claude(&json!({"type":"control_response","response":{"subtype":"success","request_id":"1","response":{}}}));
    let last = lock(&told).last().cloned().unwrap();
    assert_eq!(
        (last.version, last.revision, last.run_id.as_str()),
        (1, 2, "run")
    );
    let given: Vec<_> = last
        .given
        .iter()
        .map(|own| {
            (
                own.path.rsplit('\\').next().unwrap(),
                own.tokens,
                own.by.is_some(),
            )
        })
        .collect();
    assert_eq!(
        given,
        [
            ("CLAUDE.md", Some(23), false),
            ("MEMORY.md", Some(7), false),
            ("a.md", None, true)
        ]
    );
    // An answer after a compaction takes the place of the first, and what came by the way stays.
    let later = json!([{"path":"C:\\code\\CLAUDE.md","type":"Project","tokens":30}]);
    reply.claude(&answer(later));
    let last = lock(&told).last().cloned().unwrap();
    assert_eq!(last.given.len(), 2);
    assert_eq!(last.given[0].tokens, Some(30));
    let written = serde_json::to_value(&last).unwrap();
    assert_eq!(written["runId"], "run");
    assert_eq!(
        written["given"][0],
        json!({"path":"C:\\code\\CLAUDE.md","kind":"Project","tokens":30})
    );
}

#[tokio::test]
async fn a_codex_thread_says_which_files_it_began_with() {
    let (reply, told) = follows("run");
    reply.codex(&json!([]));
    reply.codex(&Value::Null);
    assert!(lock(&told).is_empty());
    reply.codex(&json!(["/home/me/.codex/AGENTS.md", "/code/AGENTS.md"]));
    assert_eq!(lock(&told)[0].given.len(), 2);
}

#[tokio::test]
async fn a_skill_its_user_names_is_told_where_the_cli_has_it() {
    let begins = json!({"type":"system","subtype":"init","skills":["review","build"],
        "slash_commands":["review","build","compact"]});
    let named = |told: &Arc<Mutex<Vec<Record>>>| {
        let last = lock(told).last().cloned();
        let named = last.map(|own| own.named).unwrap_or_default();
        named
            .into_iter()
            .map(|own| (own.name, own.path))
            .collect::<Vec<_>>()
    };
    let (reply, told) = follows("run");
    reply.asked("/review the change\nwith care");
    reply.claude(&begins);
    reply.claude(&begins);
    assert_eq!(named(&told), [("review".to_owned(), None)]);
    assert_eq!(lock(&told).len(), 1);
    // A command that is no skill, and a slash that begins no word of its own.
    for text in ["/compact", "/", "see /review", "/unknown now"] {
        let (reply, told) = follows("run");
        reply.asked(text);
        reply.claude(&begins);
        assert!(lock(&told).is_empty(), "{text}");
    }
    // Codex is given them by their files, with the message or while it works.
    let (reply, told) = follows("run");
    let skill = SkillReference {
        name: "build".into(),
        path: "/skills/build/SKILL.md".into(),
    };
    reply.skills(&[]);
    assert!(lock(&told).is_empty());
    reply.skills(std::slice::from_ref(&skill));
    reply.skills(&[skill]);
    let path = Some("/skills/build/SKILL.md".to_owned());
    assert_eq!(named(&told), [("build".to_owned(), path)]);
    let written = serde_json::to_value(lock(&told).last().unwrap()).unwrap();
    assert_eq!(written["named"][0]["name"], "build");
}

/// A Bash call of Claude's that begins with `command`, or ends without one.
fn ran(decoder: &mut ToolDecoder, id: &str, command: Option<&str>) -> Vec<ToolActivity> {
    let line = match command {
        Some(command) => {
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":"Bash","input":{"command":command}}]}})
        }
        None => {
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"content":"ok"}]}})
        }
    };
    decoder.decode("claude", &line)
}

fn tells(reply: &Reply, tools: Vec<ToolActivity>) {
    tools.iter().for_each(|tool| reply.tool(tool));
}

/// Once all the reply was told so far was looked at.
async fn looked(reply: &Reply) {
    let (heard, hears) = oneshot::channel();
    assert!(reply.looks.send(Told::Last(heard)).is_ok());
    hears.await.unwrap();
}

#[tokio::test]
async fn a_reply_records_the_memories_its_commands_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(PROJECT);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("kept.md"), "one\n").unwrap();
    let (reply, told) = follows("run");
    reply.claude(&json!({"type":"system","subtype":"init",
        "memory_paths":{"auto":folder.to_string_lossy()}}));
    let mut decoder = ToolDecoder::default();
    // One that only reads is not looked at.
    tells(&reply, ran(&mut decoder, "r", Some("cat memory/kept.md")));
    assert!(lock(&reply.running).is_empty());
    tells(&reply, ran(&mut decoder, "r", None));
    let edits = "node -e 'edit(\"kept.md\")'";
    tells(&reply, ran(&mut decoder, "w", Some(edits)));
    looked(&reply).await;
    std::fs::write(folder.join("kept.md"), "two\n").unwrap();
    tells(&reply, ran(&mut decoder, "w", None));
    reply.ends().await;
    let last = lock(&told).last().cloned().unwrap();
    assert_eq!(last.wrote.len(), 1);
    assert_eq!(last.wrote[0].id, "claude:w");
    assert_eq!(last.wrote[0].file.kind, "modified");
    assert!(last.wrote[0].file.path.ends_with("memory/kept.md"));
}

#[tokio::test]
async fn a_command_a_reply_ends_during_is_looked_at_too() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(PROJECT);
    std::fs::create_dir_all(&folder).unwrap();
    let (reply, told) = follows("run");
    let mut decoder = ToolDecoder::default();
    // Its folder is known by the command alone, as in a Codex chat.
    let named = folder.to_string_lossy().replace('\\', "/");
    let writes = format!("cat > \"{named}/new.md\" <<E\nhi\nE");
    tells(&reply, ran(&mut decoder, "w", Some(&writes)));
    looked(&reply).await;
    std::fs::write(folder.join("new.md"), "hi\n").unwrap();
    reply.ends().await;
    let wrote = lock(&told).last().cloned().unwrap().wrote;
    assert_eq!((wrote.len(), wrote[0].file.kind.as_str()), (1, "added"));
}

mod of_files {
    use super::super::files::{answer, Request};
    use super::*;
    use std::path::PathBuf;

    async fn ask(request: Value) -> Result<Value, String> {
        let request: Request = serde_json::from_value(request).unwrap();
        answer(None, request).await
    }

    #[tokio::test]
    async fn a_memory_is_read_changed_forgotten_and_brought_back() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(PROJECT);
        std::fs::create_dir_all(&folder).unwrap();
        let at = |name: &str| folder.join(name).to_string_lossy().into_owned();
        let text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        std::fs::write(
            folder.join("a.md"),
            "---\ndescription: About a\n---\n\nText.\n",
        )
        .unwrap();
        std::fs::write(folder.join("b.md"), "No head\n").unwrap();
        let two = "- Two: [first](a.md), [second](b.md) — both";
        let list = format!("- [A](a.md) — one\n{two}\n- [B](b.md) — b\n");
        std::fs::write(folder.join("MEMORY.md"), &list).unwrap();

        let all = json!([at("a.md"), at("b.md"), at("gone.md")]);
        let read = ask(json!({"op":"read","paths":all})).await.unwrap();
        assert_eq!(read[0]["about"], "About a");
        assert!(read[0]["text"].is_null() && read[0]["modified"].as_u64().unwrap() > 0);
        assert!(read[1]["about"].is_null() && read[1]["error"].is_null());
        assert!(read[2]["error"].is_string());
        let read = ask(json!({"op":"read","paths":[at("a.md")],"whole":true}))
            .await
            .unwrap();
        assert!(read[0]["text"].as_str().unwrap().ends_with("Text.\n"));

        // As a command names it.
        let there = std::env::var_os("USERPROFILE").or(std::env::var_os("HOME"));
        let there = PathBuf::from(there.unwrap());
        if let Ok(rest) = folder.strip_prefix(&there) {
            let short = format!("~/{}/a.md", rest.to_string_lossy());
            let read = ask(json!({"op":"read","paths":[short]})).await.unwrap();
            assert_eq!(read[0]["about"], "About a");
        }

        let was = read[0]["version"].clone();
        let write =
            |text: &str, was: &Value| json!({"op":"write","path":at("a.md"),"text":text,"was":was});
        let now = ask(write("Other\n", &was)).await.unwrap();
        assert_eq!(text("a.md"), "Other\n");
        let late = ask(write("Late\n", &was)).await.unwrap_err();
        assert!(late.contains("changed meanwhile"));

        let forget = |name: &str, was: &Value| json!({"op":"forget","path":at(name),"was":was});
        assert!(ask(forget("a.md", &was)).await.is_err());
        let gone = ask(forget("a.md", &now["version"])).await.unwrap();
        assert!(!folder.join("a.md").exists());
        // A line that names it goes, and of one that names another too its link alone.
        let left = "- Two: [second](b.md) — both";
        assert_eq!(text("MEMORY.md"), format!("{left}\n- [B](b.md) — b\n"));
        assert_eq!(
            gone,
            json!({"text": "Other\n", "listed": [
                {"at": 0, "was": "- [A](a.md) — one"},
                {"at": 1, "was": two, "now": left},
            ]})
        );
        let back =
            json!({"op":"restore","path":at("a.md"),"text":gone["text"],"listed":gone["listed"]});
        let file = ask(back.clone()).await.unwrap();
        assert_eq!(
            (&file["version"], &file["trouble"]),
            (&now["version"], &Value::Null)
        );
        assert_eq!((text("a.md"), text("MEMORY.md")), ("Other\n".into(), list));
        // It is there already, and stays as it is.
        std::fs::write(folder.join("a.md"), "Newer\n").unwrap();
        assert!(ask(back).await.is_err());
        assert_eq!(text("a.md"), "Newer\n");

        // One of two that stand in a line leaves the other there.
        std::fs::write(folder.join("MEMORY.md"), format!("{two}\n")).unwrap();
        let b = ask(json!({"op":"read","paths":[at("b.md")]}))
            .await
            .unwrap();
        let gone = ask(forget("b.md", &b[0]["version"])).await.unwrap();
        assert_eq!(text("MEMORY.md"), "- Two: [first](a.md) — both\n");
        let back =
            json!({"op":"restore","path":at("b.md"),"text":gone["text"],"listed":gone["listed"]});
        ask(back).await.unwrap();
        assert_eq!(text("MEMORY.md"), format!("{two}\n"));
    }

    /// Reads the memory at `path` and has it forgotten.
    async fn forgets(path: &str) -> Result<Value, String> {
        let read = ask(json!({"op":"read","paths":[path]})).await?;
        ask(json!({"op":"forget","path":path,"was":read[0]["version"]})).await
    }

    #[tokio::test]
    async fn a_list_that_cannot_be_read_stays_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(PROJECT);
        std::fs::create_dir_all(&folder).unwrap();
        let (list, file) = (folder.join("MEMORY.md"), folder.join("a.md"));
        let path = file.to_string_lossy().into_owned();
        let odd = b"- [A](a.md) \xff\n";
        std::fs::write(&list, odd).unwrap();
        std::fs::write(&file, "text\n").unwrap();
        let gone = forgets(&path).await.unwrap();
        assert!(!file.exists());
        assert_eq!(
            gone,
            json!({"text": "text\n", "listed": [], "trouble": "MEMORY.md still names it."})
        );
        assert_eq!(std::fs::read(&list).unwrap(), odd);
        // The memory itself comes back whatever becomes of the list.
        let listed = json!([{"at": 0, "was": "- [A](a.md)"}]);
        let back = json!({"op":"restore","path":path,"text":"text\n","listed":listed});
        let back = ask(back).await.unwrap();
        assert_eq!(back["trouble"], "MEMORY.md does not name it.");
        assert_eq!(
            (
                std::fs::read(&list).unwrap(),
                std::fs::read_to_string(&file).unwrap()
            ),
            (odd.to_vec(), "text\n".into())
        );
        // One there is no list of is on none, and comes back as it was.
        std::fs::remove_file(&list).unwrap();
        let gone = forgets(&path).await.unwrap();
        assert_eq!(gone, json!({"text": "text\n", "listed": []}));
        assert!(!list.exists());
    }

    #[tokio::test]
    async fn a_link_out_of_the_folder_leads_to_no_memory() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(PROJECT);
        let (out, whole) = (dir.path().join("out"), dir.path().join("whole"));
        for folder in [&folder, &out, &whole] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("a.md"), "text\n").unwrap();
        }
        crate::linking::make_link(&out, &folder.join("linked"), true).unwrap();
        let named = |folder: &std::path::Path| folder.join("a.md").to_string_lossy().into_owned();
        let linked = named(&folder.join("linked"));
        let read = ask(json!({"op":"read","paths":[linked]})).await.unwrap();
        let was = read[0]["version"].clone();
        let write = |path: &str| json!({"op":"write","path":path,"text":"other\n","was":was});
        assert!(ask(write(&linked)).await.is_err());
        assert!(forgets(&linked).await.is_err());
        let new = linked.replace("a.md", "new.md");
        let back = json!({"op":"restore","path":new,"text":"x"});
        assert!(ask(back).await.is_err());
        let left = std::fs::read_dir(&out).unwrap().count();
        assert_eq!(
            (left, std::fs::read_to_string(out.join("a.md")).unwrap()),
            (1, "text\n".into())
        );
        // Nor does a path that does not say where it begins, wherever the app runs.
        assert!(ask(write(&format!("{PROJECT}/a.md"))).await.is_err());

        // Two accounts share a folder of memories by a link, or its user keeps it elsewhere: what lies
        // in it does all the same.
        let own = dir
            .path()
            .join("profiles/claude/one/projects/C--Users-me-code");
        std::fs::create_dir_all(&own).unwrap();
        crate::linking::make_link(&whole, &own.join("memory"), true).unwrap();
        let shared = named(&own.join("memory"));
        ask(write(&shared)).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(whole.join("a.md")).unwrap(),
            "other\n"
        );
        forgets(&shared).await.unwrap();
        assert!(!whole.join("a.md").exists());
    }

    #[tokio::test]
    async fn a_memory_within_a_folder_is_on_the_list_of_all() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(PROJECT);
        std::fs::create_dir_all(folder.join("more")).unwrap();
        std::fs::write(folder.join("more/a.md"), "text\n").unwrap();
        let list = "- [A](a.md)\n- [Deep](more/a.md)\n";
        std::fs::write(folder.join("MEMORY.md"), list).unwrap();
        let path = folder.join("more/a.md").to_string_lossy().into_owned();
        let gone = forgets(&path).await.unwrap();
        assert_eq!(
            gone["listed"],
            json!([{"at": 1, "was": "- [Deep](more/a.md)"}])
        );
        let text = std::fs::read_to_string(folder.join("MEMORY.md")).unwrap();
        assert_eq!(text, "- [A](a.md)\n");
    }

    #[tokio::test]
    async fn no_other_file_is_read_or_written() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(PROJECT);
        std::fs::create_dir_all(&folder).unwrap();
        let named = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        for name in ["secret.txt", "notes.md", "CLAUDE.md", "AGENTS.md"] {
            std::fs::write(dir.path().join(name), "text\n").unwrap();
        }
        std::fs::write(folder.join("MEMORY.md"), "- list\n").unwrap();
        let up = format!("{}/../../../notes.md", folder.to_string_lossy());
        let paths = json!([
            named("secret.txt"),
            named("notes.md"),
            up,
            named("CLAUDE.md"),
            named("AGENTS.md")
        ]);
        let read = ask(json!({"op":"read","whole":true,"paths":paths}))
            .await
            .unwrap();
        let told: Vec<bool> = read
            .as_array()
            .unwrap()
            .iter()
            .map(|file| file["text"].is_string())
            .collect();
        assert_eq!(told, [false, false, false, true, true]);
        // What an agent is told of a project is its user's own to write.
        let version = read[3]["version"].clone();
        let write = json!({"op":"write","path":named("CLAUDE.md"),"text":"x","was":version});
        assert!(ask(write).await.is_err());
        let restore = json!({"op":"restore","path":named("other.md"),"text":"x"});
        assert!(ask(restore).await.is_err());
        let list = folder.join("MEMORY.md").to_string_lossy().into_owned();
        let read = ask(json!({"op":"read","paths":[list]})).await.unwrap();
        let forget = json!({"op":"forget","path":list,"was":read[0]["version"]});
        assert!(ask(forget).await.is_err());
    }

    #[tokio::test]
    async fn a_skill_is_found_beside_its_project() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("code/.claude/skills/draws");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::create_dir_all(dir.path().join("code/app")).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: draws\ndescription: Draws things\n---\nHow.\n",
        )
        .unwrap();
        let folder = dir.path().join("code/app").to_string_lossy().into_owned();
        let names = json!(["draws", "no-such-skill-here", "../draws"]);
        let found = ask(json!({"op":"skills","names":names,"folder":folder}))
            .await
            .unwrap();
        assert_eq!(found[0]["about"], "Draws things");
        let path = found[0]["path"].as_str().unwrap();
        assert!(path.ends_with("code/.claude/skills/draws/SKILL.md"));
        assert_eq!(
            (&found[1]["path"], &found[2]["path"]),
            (&json!(""), &json!(""))
        );
    }
}
