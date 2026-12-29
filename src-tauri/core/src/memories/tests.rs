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
        (1, 3, "run")
    );
    // One that came again, as after a compaction, stands where it came last.
    assert_eq!(last.given[2].by.as_deref(), Some("C:\\code\\src\\b.rs"));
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
    looked(&reply).await;
    std::thread::sleep(std::time::Duration::from_millis(60));
    let mut decoder = ToolDecoder::default();
    // One that only reads is not looked at.
    tells(&reply, ran(&mut decoder, "r", Some("cat memory/kept.md")));
    assert!(lock(&reply.running).is_empty());
    tells(&reply, ran(&mut decoder, "r", None));
    let edits = "node -e 'edit(memory, \"kept.md\")'";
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
async fn what_a_command_read_is_known_to_the_next_that_deletes_it() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(PROJECT);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("old.md"), "bye\n").unwrap();
    // As of Codex, which tells of no folder of its own.
    let (reply, told) = follows("run");
    let mut decoder = ToolDecoder::default();
    let named = folder.to_string_lossy().replace('\\', "/");
    let reads = format!("cat \"{named}/old.md\"");
    tells(&reply, ran(&mut decoder, "r", Some(&reads)));
    tells(&reply, ran(&mut decoder, "r", None));
    looked(&reply).await;
    std::thread::sleep(std::time::Duration::from_millis(60));
    // It is gone before anybody looks at it.
    let begins = ran(&mut decoder, "w", Some(&format!("rm \"{named}/old.md\"")));
    std::fs::remove_file(folder.join("old.md")).unwrap();
    tells(&reply, begins);
    tells(&reply, ran(&mut decoder, "w", None));
    reply.ends().await;
    let wrote = lock(&told).last().cloned().unwrap().wrote;
    assert_eq!((wrote.len(), wrote[0].file.kind.as_str()), (1, "deleted"));
    assert_eq!(wrote[0].file.hunks.as_ref().unwrap()[0].lines, ["-bye"]);
}

#[tokio::test]
async fn what_is_found_once_the_reply_ended_changes_it_no_more() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(PROJECT);
    std::fs::create_dir_all(&folder).unwrap();
    let (reply, told) = follows("run");
    reply.claude(&json!({"type":"system","subtype":"init",
        "memory_paths":{"auto":folder.to_string_lossy()}}));
    reply.ends().await;
    // As a look is that took longer than the end of the reply waits.
    let mut decoder = ToolDecoder::default();
    let writes = ran(&mut decoder, "w", Some("cd memory; echo hi > new.md"));
    tells(&reply, writes);
    looked(&reply).await;
    std::fs::write(folder.join("new.md"), "hi\n").unwrap();
    tells(&reply, ran(&mut decoder, "w", None));
    let (heard, hears) = oneshot::channel();
    let _ = reply.looks.send(Told::Last(heard));
    let _ = hears.await;
    assert!(lock(&told).is_empty());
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

    /// What a window shows of one before it is opened, and of its folder once it is.
    #[tokio::test]
    async fn a_memory_tells_how_large_it_is_and_which_lead_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(PROJECT);
        std::fs::create_dir_all(&folder).unwrap();
        let at = |name: &str| folder.join(name).to_string_lossy().into_owned();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(
            "a.md",
            &format!(
                "---\ndescription: Of a\n---\n\nFirst. {}",
                "word ".repeat(400)
            ),
        );
        write("b.md", "As [[a]] says.\n");
        write("c.md", "See [A](a.md).\n");
        write("d.md", "Not `aa.md`, nor [[aa]].\n");
        write("MEMORY.md", "- [A](a.md)\n");
        write("notes.txt", "[[a]]\n");
        let read = |name: &str, whole: bool| json!({"op":"read","paths":[at(name)],"whole":whole});
        let own = ask(read("a.md", false)).await.unwrap()[0].clone();
        let begins = own["begins"].as_str().unwrap();
        assert!(begins.starts_with("First. word") && begins.chars().count() == 600);
        assert_eq!(own["among"], 4);
        let tokens = own["tokens"].as_u64().unwrap();
        assert!((400..700).contains(&tokens), "{tokens}");
        assert!(own["named"].is_null());
        let own = ask(read("a.md", true)).await.unwrap()[0].clone();
        assert_eq!(
            (&own["named"], &own["begins"]),
            (&json!(["b", "c"]), &Value::Null)
        );
        // As the web of all memories has it, links mind no case, and whatever names it elsewhere is none of these.
        write("E.md", "[[A]], and ./A.md\n");
        std::fs::write(dir.path().join("out.md"), "[[a]]\n").unwrap();
        // Windows makes such a link only for those who may.
        let link = (dir.path().join("out.md"), folder.join("f.md"));
        #[cfg(unix)]
        std::os::unix::fs::symlink(link.0, link.1).unwrap();
        #[cfg(windows)]
        let _ = std::os::windows::fs::symlink_file(link.0, link.1);
        let own = ask(read("a.md", true)).await.unwrap()[0].clone();
        let mut named = own["named"].as_array().unwrap().clone();
        named.sort_by_key(|own| own.as_str().unwrap().to_lowercase());
        assert_eq!(
            (&own["among"], named),
            (&json!(5), vec![json!("b"), json!("c"), json!("E")])
        );
        std::fs::remove_file(folder.join("E.md")).unwrap();
        // The list of them is none, and one that is gone has nobody that leads to it.
        let list = ask(read("MEMORY.md", true)).await.unwrap()[0].clone();
        assert_eq!((&list["among"], &list["named"]), (&json!(4), &json!([])));
        let gone = ask(read("gone.md", true)).await.unwrap()[0].clone();
        assert_eq!((&gone["among"], &gone["named"]), (&json!(4), &Value::Null));
        // What lies in no such folder has none beside it.
        let own = dir.path().join("CLAUDE.md");
        std::fs::write(&own, "Rules.\n").unwrap();
        let path = own.to_string_lossy();
        let own = ask(json!({"op":"read","paths":[path]})).await.unwrap()[0].clone();
        assert!(own["among"].is_null() && own["tokens"].as_u64().unwrap() > 0);
    }

    /// Reads the memory at `path` and has it forgotten.
    async fn forgets(path: &str) -> Result<Value, String> {
        let read = ask(json!({"op":"read","paths":[path]})).await?;
        let was = read[0]["version"].as_str().unwrap_or("0");
        ask(json!({"op":"forget","path":path,"was":was})).await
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
        let read = json!({"op":"read","whole":true,"paths":[linked, named(&folder)]});
        let read = ask(read).await.unwrap();
        assert_eq!(
            read[0],
            json!({"path": linked, "error": "This file is no memory."})
        );
        // The two say the same.
        let was = read[1]["version"].clone();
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
        // It is told by the one place it has, and so is one that is gone.
        let gone = shared.replace("a.md", "gone.md");
        let read = ask(json!({"op":"read","paths":[shared, gone]}))
            .await
            .unwrap();
        let there = std::fs::canonicalize(&whole).unwrap();
        for (at, (asked, name)) in [(&shared, "a.md"), (&gone, "gone.md")].iter().enumerate() {
            let there = there.join(name);
            let there = there.to_string_lossy().replace(r"\\?\", "");
            assert_eq!(read[at]["path"], json!(asked));
            assert_eq!(read[at]["lies"], json!(there));
        }
        assert!(read[0]["error"].is_null() && read[1]["error"].is_string());
        // One that is a link to another of its folder is told by its own name, which is what a change
        // is written over. Windows alone lets not everyone make such a link.
        let made = crate::linking::make_link(&whole.join("a.md"), &whole.join("same.md"), false);
        assert!(made.is_ok() || cfg!(windows), "{made:?}");
        if made.is_ok() {
            let same = shared.replace("a.md", "same.md");
            let read = ask(json!({"op":"read","paths":[same]})).await.unwrap();
            let own = there.join("same.md");
            let own = own.to_string_lossy().replace(r"\\?\", "");
            assert_eq!(
                (&read[0]["error"], &read[0]["lies"]),
                (&Value::Null, &json!(own))
            );
            std::fs::remove_file(whole.join("same.md")).unwrap();
        }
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

    /// What a window and a reply do with the memories of a WSL distribution, in a folder of the check's
    /// own among those of its Claude Code, which goes with it.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "needs a WSL distribution named by AGENT_STUDIO_TEST_WSL"]
    async fn the_memories_of_a_distribution() {
        let distribution = std::env::var("AGENT_STUDIO_TEST_WSL").unwrap();
        let named = distribution.clone();
        let run = move |script: &str| {
            let mut wsl = std::process::Command::new("wsl.exe");
            wsl.args(["--distribution", &named, "--exec", "sh", "-c", script]);
            let output = wsl.output().unwrap();
            let said = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(output.status.success(), "{script}: {said}");
            String::from_utf8(output.stdout).unwrap()
        };
        const KEY: &str = "-studio-memory-check";
        let clean = format!("cd && rm -rf .studio-memory-check .claude/projects/{KEY}");
        run(&format!(
            "set -e; cd; test ! -e .studio-memory-check; test ! -e .claude/projects/{KEY}
             m=.claude/projects/{KEY}/memory; c=.studio-memory-check
             mkdir -p $m $c/out $c/profiles/claude/one
             printf -- '---\\ndescription: About a\\n---\\nText\\n' > $m/a.md; echo one > $m/b.md
             printf -- '- [A](a.md)\\n- [B](b.md), [A](a.md)\\n' > $m/MEMORY.md
             echo secret > $c/out/x.md; ln -s \"$PWD/$c/out\" $m/out
             ln -s \"$PWD/.claude/projects\" $c/profiles/claude/one/projects"
        ));
        let check = std::panic::AssertUnwindSafe(async {
            let home = run("cd; pwd").trim().to_owned();
            let folder = format!("{home}/.claude/projects/{KEY}/memory");
            let place = distribution.as_str();
            let ask = |request: Value| async move {
                let request: Request = serde_json::from_value(request).unwrap();
                answer(Some(place), request).await
            };
            let linked = folder.replace(".claude/", ".studio-memory-check/profiles/claude/one/");
            let paths = json!([
                format!("{folder}/a.md"),
                format!("~/.claude/projects/{KEY}/memory/a.md"),
                format!("{linked}/a.md"),
                format!("{folder}/gone.md"),
            ]);
            let read = ask(json!({"op":"read","whole":true,"paths":paths}))
                .await
                .unwrap();
            for at in 0..3 {
                assert_eq!(read[at]["about"], "About a", "{read:#}");
                assert_eq!(read[at]["version"], read[0]["version"]);
                assert_eq!(
                    read[at]["lies"],
                    json!(format!("{folder}/a.md")),
                    "{read:#}"
                );
            }
            assert!(read[3]["error"].is_string());
            assert_eq!(read[3]["lies"], json!(format!("{folder}/gone.md")));

            // Changed by the name another account gives it, and never over what is newer.
            let path = format!("{linked}/a.md");
            let write = |was: &Value| json!({"op":"write","path":path,"text":"Other\n","was":was});
            let now = ask(write(&read[0]["version"])).await.unwrap();
            assert_eq!(run(&format!("cat {folder}/a.md")), "Other\n");
            assert!(ask(write(&read[0]["version"])).await.is_err());
            let forget = json!({"op":"forget","path":path,"was":now["version"]});
            let gone = ask(forget).await.unwrap();
            assert_eq!(gone["trouble"], Value::Null, "{gone:#}");
            let names = || {
                run(&format!(
                    "cd {folder} && LC_ALL=C ls -A | tr '\\n' ' ' && cat MEMORY.md"
                ))
            };
            assert_eq!(names(), "MEMORY.md b.md out - [B](b.md)\n");
            let back =
                json!({"op":"restore","path":path,"text":gone["text"],"listed":gone["listed"]});
            ask(back.clone()).await.unwrap();
            let list = "- [A](a.md)\n- [B](b.md), [A](a.md)\n";
            assert_eq!(names(), format!("MEMORY.md a.md b.md out {list}"));
            assert!(ask(back).await.is_err(), "it is there already");
            // What a link in the folder leads out to is no memory, whichever way it is named.
            for path in [format!("{folder}/out/x.md"), format!("{linked}/out/x.md")] {
                let read = ask(json!({"op":"read","whole":true,"paths":[path]})).await;
                assert_eq!(read.unwrap()[0]["error"], "This file is no memory.");
                let out = json!({"op":"forget","path":path,"was":"0"});
                assert!(ask(out).await.is_err());
            }
            assert_eq!(run("cat ~/.studio-memory-check/out/x.md"), "secret\n");

            // What is a link there, and what is none any more.
            let own = format!("{home}/.studio-memory-check");
            run(&format!(
                "cd {own}; ln -s nowhere/gone broken; ln -s out/x.md was; cp -L was new; mv new was; ln -s out/x.md is"
            ));
            let asked = ["is", "broken", "was", "none"].map(|name| format!("{own}/{name}"));
            let leads = files::links(place, &asked).await;
            let to = files::shared(place, &format!("{own}/out/x.md"));
            assert_eq!(leads, [Some(to), Some(None), None, None]);

            // All that is asked for goes there in one question, with what is not there among it.
            let skills =
                json!({"op":"skills","names":["no-such-skill","../x"],"folder":"/usr/share/doc"});
            let skills = ask(skills).await.unwrap();
            assert_eq!(
                (&skills[0]["path"], &skills[1]["path"]),
                (&json!(""), &json!(""))
            );
            let many =
                (0..700).map(|at| format!("/usr/no-such-folder-{at}/.claude/{KEY}/memory/a.md"));
            let many: Vec<String> = many.chain([format!("{folder}/b.md")]).collect();
            let read = ask(json!({"op":"read","paths":many})).await.unwrap();
            let read = read.as_array().unwrap();
            let there = read.iter().filter(|file| file["error"].is_null()).count();
            assert_eq!((read.len(), there), (701, 1));

            // What a command there makes of them, which names them as a shell does.
            let told: Arc<Mutex<Vec<Record>>> = Arc::default();
            let tell = {
                let told = told.clone();
                move |event| {
                    if let RunEvent::Memory { memory } = event {
                        lock(&told).push(memory);
                    }
                }
            };
            let began = Instant::now();
            let reply = Reply::new("run", Some(distribution.clone()), None, began, tell);
            let mut decoder = ToolDecoder::default();
            let command = format!(
                "M=~/.claude/projects/{KEY}/memory; echo two > \"$M/b.md\"; echo hi > \"$M/new.md\"; rm $M/a.md"
            );
            tells(&reply, ran(&mut decoder, "w", Some(&command)));
            looked(&reply).await;
            run(&command);
            tells(&reply, ran(&mut decoder, "w", None));
            reply.ends().await;
            let wrote = lock(&told).last().cloned().unwrap().wrote;
            let wrote = wrote.iter().map(|own| {
                let lines = own.file.hunks.as_ref().unwrap()[0].lines.join(" ");
                (own.file.path.clone(), own.file.kind.clone(), lines)
            });
            let mut wrote: Vec<_> = wrote.collect();
            wrote.sort();
            let of = |name: &str, kind: &str, lines: &str| {
                (
                    format!("{folder}/{name}.md"),
                    kind.to_owned(),
                    lines.to_owned(),
                )
            };
            let all = [
                of("a", "deleted", "-Other"),
                of("b", "modified", "-one +two"),
                of("new", "added", "+hi"),
            ];
            assert_eq!(wrote, all);
        });
        let failed = futures_util::FutureExt::catch_unwind(check).await.err();
        run(&clean);
        if let Some(failed) = failed {
            std::panic::resume_unwind(failed);
        }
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
        // One that is there and is no text says so, and where it lies.
        std::fs::write(skill.join("SKILL.md"), b"How\xff\n").unwrap();
        let asked = json!({"op":"skills","names":["draws"],"folder":folder});
        let found = ask(asked).await.unwrap();
        assert_eq!(found[0]["error"], "This file is no text.");
        assert_eq!(found[0]["path"], path);
        assert!(found[0]["lies"].as_str().unwrap().ends_with("SKILL.md"));
    }
}
