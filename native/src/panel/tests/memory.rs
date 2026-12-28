//! The skills and memories of a reply and of its chat, over the files a stand-in for the app keeps.
use super::*;
use std::{
    collections::BTreeMap as Files,
    sync::{Arc, Mutex},
};

/// Where the chat's agent keeps its memories.
const KEPT: &str = "C:\\Users\\me\\.claude\\projects\\C--harbour\\memory";
const LIES: &str = "D:\\kept\\C--harbour\\memory";

type Disk = Arc<Mutex<Files<String, String>>>;

fn call(id: &str, start: u64, more: Value) -> Value {
    let mut tool = json!({ "id": id, "revision": 1, "category": "tool", "name": "Read",
        "status": "complete", "operation": "read", "startMs": start, "elapsedMs": 100 });
    let more = more.as_object().cloned().unwrap_or_default();
    tool.as_object_mut().unwrap().extend(more);
    json!({ "type": "activity", "text": "", "tool": tool })
}

fn opens(id: &str, start: u64, name: &str) -> Value {
    call(id, start, json!({ "path": format!("{KEPT}\\{name}.md") }))
}

fn skill(id: &str, start: u64, name: &str) -> Value {
    let more = json!({ "category": "skill", "name": format!("Skill: {name}"), "operation": null });
    call(id, start, more)
}

fn writes(name: &str, kind: &str, lines: &[&str]) -> Value {
    let count = |sign: char| lines.iter().filter(|line| !line.starts_with(sign)).count();
    json!({ "path": format!("{KEPT}\\{name}.md"), "kind": kind, "hunks": [{
        "oldStart": count('+').min(1), "oldLines": count('+'), "newStart": 1,
        "newLines": count('-'), "lines": lines }] })
}

/// Three replies: one that used nothing, one that used a skill and wrote two memories, and one that opened
/// four.
fn chat_that_knew() -> Value {
    let done = json!({ "type": "markdown", "text": "Done." });
    let written = json!({ "revision": 1, "edits": [{ "id": "w", "files": [
        writes("wind", "added", &["+one", "+two"]),
        writes("tides", "modified", &[" a", "-b", "+c"]),
        writes("MEMORY", "modified", &["+- [Wind](wind.md)"]),
    ] }] });
    let given = json!({ "version": 1, "revision": 1, "runId": "run-two", "wrote": [], "given": [
        { "path": "C:\\harbour\\CLAUDE.md", "kind": "Project", "tokens": 5600 },
        { "path": format!("{KEPT}\\MEMORY.md"), "kind": "AutoMem", "tokens": 1 },
        { "path": "C:\\harbour\\.claude\\rules\\boats.md", "by": "C:\\harbour\\src\\boats.ts", "at": 20 },
    ] });
    json!([
        reply("none", json!({ "blocks": [done.clone()] })),
        reply(
            "one",
            json!({ "fileChanges": written, "blocks": [
                skill("s", 6_000, "draw"), opens("r", 3_000, "tides"), done.clone(),
            ] })
        ),
        reply(
            "two",
            json!({ "memory": given, "blocks": [
                opens("a", 9_100, "wind"), opens("b", 9_400, "tides"), opens("c", 12_000, "harbours"),
                call("d", 13_000, json!({ "path": "D:\\other\\CLAUDE.md" })), done,
            ] })
        ),
    ])
}

fn disk() -> Disk {
    let about = |about: &str, text: &str| format!("---\ndescription: {about}\n---\n\n{text}\n");
    let files = [
        (
            "wind",
            about("Where it blows", "Ask [[tides]] or [[lost]]."),
        ),
        ("tides", about("When they turn", "Twice a day.")),
        ("harbours", "No head here.\n".to_owned()),
        ("MEMORY", "- [Wind](wind.md)\n".to_owned()),
    ];
    let files = files.map(|(name, text)| (format!("{KEPT}\\{name}.md"), text));
    let other = ("D:\\other\\CLAUDE.md".to_owned(), "Be kind.\n".to_owned());
    Arc::new(Mutex::new(files.into_iter().chain([other]).collect()))
}

/// A file as the app answers it: its version is its text.
fn file(disk: &Files<String, String>, path: &str, whole: bool) -> Value {
    // The folder a reply names is a link to where they are kept. Of others an app of before says nothing.
    let lies = path.strip_prefix(KEPT).map(|name| format!("{LIES}{name}"));
    let Some(text) = disk.get(path) else {
        return json!({ "path": path, "lies": lies, "error": "This file is not there any more." });
    };
    let mut own = json!({ "path": path, "version": text, "modified": 1 });
    if let (Some(about), _) = agent_studio_core::memories::told(text) {
        own["about"] = about.into();
    }
    own["lies"] = lies.into();
    if whole {
        own["text"] = text.as_str().into();
    }
    own
}

fn answers(disk: Disk) -> impl Fn(&Value) -> Result<Value, String> + Send + Sync + 'static {
    move |asked| {
        let (request, mut disk) = (&asked["request"], disk.lock().unwrap());
        let text = |name: &str| request[name].as_str().unwrap_or_default().to_owned();
        let same = |disk: &Files<String, String>| match disk.get(&text("path")) {
            Some(own) if *own == text("was") => Ok(()),
            Some(_) => Err("This memory was changed meanwhile.".to_owned()),
            None => Err("This file is not there any more.".to_owned()),
        };
        Ok(match text("op").as_str() {
            "read" => {
                let whole = request["whole"] == true;
                let paths = request["paths"].as_array().unwrap().iter();
                paths
                    .map(|path| file(&disk, path.as_str().unwrap(), whole))
                    .collect()
            }
            "skills" => {
                let names = request["names"].as_array().unwrap().iter();
                names
                    .map(|name| {
                        json!({ "path": "C:\\skills\\draw\\SKILL.md", "version": "1",
                            "lies": "D:\\kept\\draw\\SKILL.md",
                            "about": format!("How to {}", name.as_str().unwrap()),
                            "text": "---\nname: draw\n---\n# Pens\n\nTake a soft one." })
                    })
                    .collect()
            }
            "write" => {
                same(&disk)?;
                disk.insert(text("path"), text("text"));
                file(&disk, &text("path"), true)
            }
            "forget" => {
                same(&disk)?;
                let gone = disk.remove(&text("path"));
                json!({ "text": gone, "listed": [{ "at": 0, "was": "- [Wind](wind.md)" }] })
            }
            _ => {
                disk.insert(text("path"), text("text"));
                file(&disk, &text("path"), true)
            }
        })
    }
}

fn open_over<'a>(disk: &Disk, messages: Value, cx: &'a mut TestAppContext) -> Desk<'a> {
    let chats = vec![chat("first", "First", messages)];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let kept = disk.clone();
    let answers = move |staged: &Staged| staged.answers("manage_memories", answers(kept));
    let mut desk = open_with(workspace(chats, json!({})), "first", answers, nothing, cx);
    desk.click("tab/Memory");
    desk
}

fn memory(reply: &str, name: &str) -> At {
    At::of("memory", format!("{reply}/{KEPT}\\{name}.md"))
}

/// The buttons that show, as assistive technology is told of them.
fn lines(desk: &mut Desk) -> Vec<String> {
    let read = reads(desk.cx).into_iter();
    let buttons = read.filter_map(|line| line.strip_prefix("Button ").map(str::to_owned));
    buttons.collect()
}

#[gpui_kit::test]
fn a_reply_tells_the_skills_and_memories_it_knew(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    for text in [
        "Read",
        "Given",
        "When they turn",
        "Where it blows",
        "9s in",
        "12s in",
    ] {
        desk.is_seen(text);
    }
    let told = lines(&mut desk);
    for line in [
        "wind, Where it blows",
        "tides, When they turn",
        "harbours",
        // Another project's instructions say nothing of themselves: where they lie tells of them.
        "CLAUDE.md, D:/other/CLAUDE.md",
    ] {
        assert!(told.contains(&line.to_owned()), "{line}: {told:#?}");
    }
    // Which one a button beside a row is of is told with what it does.
    for line in ["Edit wind", "Forget wind", "Edit tides"] {
        assert!(told.contains(&line.to_owned()), "{line}: {told:#?}");
    }
    // Two that were opened in the same second say it once.
    assert_eq!(told.iter().filter(|line| *line == "9s in").count(), 1);
    // What it was given stands apart, by name alone.
    assert!(!told.iter().any(|line| line == "boats.md"));
    desk.is_seen("boats.md");
    desk.is_told("what a reply read and was given");

    // That of an earlier one, to which the line under it leads.
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Memory, Some(At::of("reply", "one")), cx);
    });
    settle(desk.cx);
    let told = lines(&mut desk);
    for line in [
        "draw, How to draw",
        "6s in",
        "wind, New, +2",
        "tides, +1 \u{2212}1",
    ] {
        assert!(told.contains(&line.to_owned()), "{line}: {told:#?}");
    }
    assert!(told.contains(&"MEMORY.md, +1".to_owned()));
    // What it wrote is named once, though it was opened before.
    assert!(!told.iter().any(|line| line.starts_with("tides, When")));
    desk.click(&format!("file/{}/wind.md", KEPT.replace('\\', "/")));
    desk.is_seen("wind.md: +one\n+two");
    desk.is_told("what a reply used and wrote");
}

#[gpui_kit::test]
fn a_memory_opens_with_its_text_and_leads_to_others(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    desk.click("knew/wind");
    assert_eq!(desk.at(), (Tab::Memory, Some(memory("two", "wind"))));
    desk.is_seen("Where it blows");
    desk.is_seen("Ask tides or lost.");
    desk.is_told("a memory");
    // What it says of itself and where it really lies in full are chosen as its text is.
    let (path, lies) = (format!("{KEPT}\\wind.md"), format!("{LIES}\\wind.md"));
    for (part, text) in [("about", "Where it blows"), ("path", lies.as_str())] {
        let own = crate::testing::chosen(&format!("memory/{part}/{path}"), desk.cx);
        assert_eq!(own.as_deref(), Some(text));
    }
    // The one that is there is a link, and what is gone a word.
    let links = |desk: &mut Desk| {
        let read = reads(desk.cx).into_iter();
        read.filter(|line| line.starts_with("Link"))
            .collect::<Vec<_>>()
    };
    assert_eq!(links(&mut desk), ["Link tides"]);
    let link = crate::testing::places("", desk.cx);
    let link = link.into_iter().find(|(name, _)| name.ends_with("link 0"));
    let (name, _) = link.expect("the link lies somewhere");
    desk.click(&name);
    assert_eq!(desk.at().1, Some(memory("two", "tides")));
    desk.is_seen("Twice a day.");
    // Back where the link was, and then to what the reply knew.
    desk.click("panel/back");
    assert_eq!(desk.at().1, Some(memory("two", "wind")));
    keys("escape", desk.cx);
    assert_eq!(desk.at().1, Some(At::of("reply", "two")));

    // One that is gone is still told by where it lay.
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Memory, Some(memory("two", "gone")), cx);
    });
    settle(desk.cx);
    desk.is_seen("This file is not there any more.");
    let (gone, lies) = (format!("{KEPT}\\gone.md"), format!("{LIES}\\gone.md"));
    let own = crate::testing::chosen(&format!("memory/path/{gone}"), desk.cx);
    assert_eq!(own.as_deref(), Some(lies.as_str()));

    // A skill has its own text, and says when it was used.
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Memory, Some(At::of("reply", "one")), cx);
    });
    settle(desk.cx);
    desk.click("knew/skill/draw");
    for text in ["6s in", "Take a soft one."] {
        desk.is_seen(text);
    }
    let lies = "D:\\kept\\draw\\SKILL.md";
    for (part, text) in [("about", "How to draw"), ("path", lies)] {
        let part = format!("memory/{part}/C:\\skills\\draw\\SKILL.md");
        assert_eq!(
            crate::testing::chosen(&part, desk.cx).as_deref(),
            Some(text)
        );
    }
    desk.is_told("a skill");
    desk.click("panel/back");
    assert_eq!(desk.at().1, Some(At::of("reply", "one")));
    // A project's own instructions are not changed here.
    desk.click("tab/Work");
    desk.click("tab/Memory");
    desk.click("knew/CLAUDE.md");
    desk.is_seen("Be kind.");
    assert!(!desk.is_shown("memory/edit") && !desk.is_shown("memory/forget"));
    // Where nobody says better it lies as its reply named it.
    let own = crate::testing::chosen("memory/path/D:\\other\\CLAUDE.md", desk.cx);
    assert_eq!(own.as_deref(), Some("D:\\other\\CLAUDE.md"));
}

/// A skill that is there and that nobody can read says why, and where it lies, and is none that went.
#[gpui_kit::test]
fn a_skill_that_is_no_text_is_not_called_deleted(cx: &mut TestAppContext) {
    let chats = vec![chat("first", "First", chat_that_knew())];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let lies = "D:\\kept\\draw\\SKILL.md";
    let answers = move |staged: &Staged| {
        let others = answers(disk());
        staged.answers("manage_memories", move |asked| {
            if asked["request"]["op"] != "skills" {
                return others(asked);
            }
            Ok(json!([{ "path": "C:\\skills\\draw\\SKILL.md", "lies": lies,
                "error": "This file is no text." }]))
        })
    };
    let mut desk = open_with(workspace(chats, json!({})), "first", answers, nothing, cx);
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Memory, Some(At::of("reply", "one")), cx);
    });
    settle(desk.cx);
    let told = lines(&mut desk);
    assert!(told.contains(&"draw".to_owned()), "{told:#?}");
    desk.click("knew/skill/draw");
    desk.is_seen("This file is no text.");
    let own = crate::testing::chosen("memory/path/C:\\skills\\draw\\SKILL.md", desk.cx);
    assert_eq!(own.as_deref(), Some(lies));
}

/// What a skill is about was read again beside others, with its file another by then: its text was not,
/// and nothing asked for it for half a minute.
#[gpui_kit::test]
fn a_skill_that_became_another_is_read_as_it_is_opened_again(cx: &mut TestAppContext) {
    let path = "C:\\Users\\me\\.claude\\skills\\ink\\SKILL.md";
    let says = |about: &str, text: &str| format!("---\ndescription: {about}\n---\n{text}\n");
    let disk = disk();
    let writes = |text: String| disk.lock().unwrap().insert(path.to_owned(), text);
    writes(says("Old ink", "Slow."));
    let done = json!({ "type": "markdown", "text": "Done." });
    let opened = call("i", 1_000, json!({ "category": "skill", "path": path }));
    let reply = reply("one", json!({ "blocks": [opened, done] }));
    let mut desk = open_over(&disk, json!([reply]), cx);
    let at = |desk: &mut Desk, seconds: i64| {
        desk.cx.update(|_, cx| {
            let clock = cx.model().clock.clone();
            clock.update(cx, |clock, cx| clock.put(NOW + seconds * 1_000, cx));
        });
        settle(desk.cx);
    };
    at(&mut desk, 20);
    desk.click("knew/skill/ink");
    desk.is_seen("Slow.");
    writes(says("New ink", "Quick."));
    at(&mut desk, 31);
    desk.click("panel/back");
    desk.is_seen("New ink");
    desk.click("knew/skill/ink");
    desk.is_seen("Quick.");
}

#[gpui_kit::test]
fn a_memory_is_changed_and_never_over_what_another_wrote(cx: &mut TestAppContext) {
    let disk = disk();
    let own = format!("{KEPT}\\wind.md");
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    desk.click("knew/wind/edit");
    assert_eq!(desk.at().1, Some(memory("two", "wind")));
    desk.is_told("a memory that is changed");
    let types = |desk: &mut Desk, text: &str| {
        desk.click("memory/text");
        crate::testing::choose_all(desk.cx);
        desk.cx.simulate_input(text);
        settle(desk.cx);
    };
    types(&mut desk, "All day.");
    // What was typed stays while its reader is elsewhere.
    desk.click("panel/back");
    desk.click("knew/wind");
    desk.is_seen("All day.");
    desk.click("memory/save");
    assert_eq!(disk.lock().unwrap()[&own], "All day.");
    desk.is_seen("Saved.");
    assert!(desk.is_shown("memory/edit") && !desk.is_shown("memory/save"));

    // An agent wrote it meanwhile: that is said, and only a second press writes over it.
    desk.click("memory/edit");
    types(&mut desk, "Mine.");
    disk.lock().unwrap().insert(own.clone(), "Theirs.".into());
    desk.click("memory/save");
    desk.is_seen("This memory was changed meanwhile. Save puts yours in its place.");
    assert_eq!(disk.lock().unwrap()[&own], "Theirs.");
    desk.click("memory/save");
    assert_eq!(disk.lock().unwrap()[&own], "Mine.");
    // What is typed while it is being saved stays, to be saved over that.
    desk.click("memory/edit");
    types(&mut desk, "One.");
    desk.staged.holds("manage_memories");
    desk.click("memory/save");
    desk.is_seen("Saving\u{2026}");
    types(&mut desk, "One. Two.");
    desk.staged.lets_go("manage_memories");
    settle(desk.cx);
    assert_eq!(disk.lock().unwrap()[&own], "One.");
    desk.is_seen("One. Two.");
    desk.click("memory/save");
    assert_eq!(disk.lock().unwrap()[&own], "One. Two.");
    assert!(!desk.is_shown("memory/save"));

    // Let go of, nothing of it is written.
    desk.click("memory/edit");
    types(&mut desk, "No.");
    desk.click("memory/cancel");
    desk.is_seen("One. Two.");
    assert_eq!(disk.lock().unwrap()[&own], "One. Two.");
}

#[gpui_kit::test]
fn a_memory_is_forgotten_and_brought_back(cx: &mut TestAppContext) {
    let disk = disk();
    let own = format!("{KEPT}\\wind.md");
    let was = disk.lock().unwrap()[&own].clone();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    // The list agents keep of theirs stays.
    desk.click("knew/wind/forget");
    desk.is_seen("\u{201c}wind\u{201d} is deleted from the memories of its project.");
    assert!(disk.lock().unwrap().contains_key(&own), "it asks first");
    desk.click("sure/yes");
    assert!(!disk.lock().unwrap().contains_key(&own));
    let told = lines(&mut desk);
    assert!(told.contains(&"wind, Deleted".to_owned()), "{told:#?}");
    assert!(!desk.is_shown("knew/wind/forget"));
    desk.click("toast-way");
    assert_eq!(disk.lock().unwrap()[&own], was);
    let asked = desk.asked("manage_memories");
    assert_eq!(asked["request"]["op"], "restore");
    assert_eq!(asked["request"]["listed"][0]["was"], "- [Wind](wind.md)");
    assert!(desk.is_shown("knew/wind/forget"));

    // What was typed over it and not saved comes back with it.
    desk.click("knew/wind/edit");
    desk.click("memory/text");
    crate::testing::choose_all(desk.cx);
    desk.cx.simulate_input("Mine, unsaved.");
    settle(desk.cx);
    desk.click("panel/back");
    desk.click("knew/wind/forget");
    desk.click("sure/yes");
    desk.click("toast-way");
    desk.click("knew/wind");
    desk.is_seen("Mine, unsaved.");
    desk.click("memory/cancel");
    desk.click("panel/back");
    assert_eq!(disk.lock().unwrap()[&own], was);

    // An agent may write one anew that was forgotten.
    desk.click("knew/wind/forget");
    desk.click("sure/yes");
    assert!(!desk.is_shown("knew/wind/forget"));
    let anew = "---\ndescription: Where it blows now\n---\nNorth.\n";
    disk.lock().unwrap().insert(own.clone(), anew.into());
    desk.click("tab/Work");
    desk.cx.update(|_, cx| {
        let clock = cx.model().clock.clone();
        clock.update(cx, |clock, cx| clock.put(NOW + 60_000, cx));
    });
    desk.click("tab/Memory");
    desk.is_seen("Where it blows now");
    assert!(desk.is_shown("knew/wind/forget"));

    // A list that could not be changed is told of, with the way back beside it.
    desk.staged.answers("manage_memories", {
        let answers = answers(disk.clone());
        move |asked| {
            let mut answer = answers(asked)?;
            if asked["request"]["op"] == "forget" {
                answer["listed"] = json!([]);
                answer["trouble"] = "MEMORY.md still names it.".into();
            }
            Ok(answer)
        }
    });
    desk.click("knew/wind/forget");
    desk.click("sure/yes");
    desk.is_seen("Forgotten. MEMORY.md still names it.");
    desk.click("toast-way");

    // One that is written anew while its reader is asked stays: they never saw that.
    desk.click("knew/wind/forget");
    disk.lock()
        .unwrap()
        .insert(own.clone(), "Meanwhile.".into());
    desk.arranges(|own| own.tabs.reverse());
    desk.click("sure/yes");
    desk.is_seen("This memory was changed meanwhile.");
    assert_eq!(disk.lock().unwrap()[&own], "Meanwhile.");
    settle(desk.cx);

    // One that was changed since it was read stays, and says why.
    disk.lock().unwrap().insert(own.clone(), "Theirs.".into());
    desk.click("knew/wind/forget");
    desk.click("sure/yes");
    desk.is_seen("This memory was changed meanwhile.");
    assert!(disk.lock().unwrap().contains_key(&own));
}

#[gpui_kit::test]
fn all_that_a_chat_knew_is_there_once(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    // Its tab counts the memories, each once: wind, tides, harbours and another project's instructions.
    desk.is_read("Memory 4");
    desk.click("tab/Whole chat");
    let told = lines(&mut desk);
    assert!(told.contains(&"draw, How to draw".to_owned()), "{told:#?}");
    for text in ["Written", "Read", "2 replies"] {
        desk.is_seen(text);
    }
    assert!(!desk.is_shown("area/Find a memory"));
    desk.is_told("all a chat knew");
    // From here one goes back to all of it.
    desk.click("knew/harbours");
    desk.is_seen("No head here.");
    desk.click("panel/back");
    assert_eq!(desk.at(), (Tab::Memory, Some(At::new("whole"))));
    desk.is_seen("2 replies");
    // It stays so for whoever comes back to the tab.
    desk.click("tab/Work");
    desk.click("tab/Memory");
    desk.is_seen("2 replies");
    // One that is forgotten is gone from here.
    desk.click("knew/harbours/forget");
    desk.click("sure/yes");
    assert!(!desk.is_shown("knew/harbours"));
}

#[gpui_kit::test]
fn a_long_list_is_found_through(cx: &mut TestAppContext) {
    let disk = disk();
    let blocks = (0..12).map(|at| opens(&format!("o{at}"), at * 1000, &format!("note-{at}")));
    let blocks = blocks.chain([skill("s", 90, "draw")]);
    for at in 0..12 {
        let about = if at == 7 { "Of anchors" } else { "Of ropes" };
        let text = format!("---\ndescription: {about}\n---\nText\n");
        disk.lock()
            .unwrap()
            .insert(format!("{KEPT}\\note-{at}.md"), text);
    }
    let messages = json!([reply(
        "one",
        json!({ "blocks": blocks.collect::<Vec<_>>() })
    )]);
    let mut desk = open_over(&disk, messages, cx);
    desk.click("tab/Whole chat");
    let find = crate::testing::places("field", desk.cx);
    let (field, _) = find.first().expect("there is a field").clone();
    desk.click(&field);
    desk.cx.simulate_input("anchor");
    settle(desk.cx);
    assert!(desk.is_shown("knew/note-7") && !desk.is_shown("knew/note-6"));
    assert!(!desk.is_shown("knew/skill/draw"));
    desk.cx.simulate_input("s of steel");
    settle(desk.cx);
    desk.is_seen("Nothing found.");
    // A skill is found as well, by its name and by what it is about.
    crate::testing::choose_all(desk.cx);
    desk.cx.simulate_input("how to dr");
    settle(desk.cx);
    assert!(desk.is_shown("knew/skill/draw") && !desk.is_shown("knew/note-7"));
}

/// A chat that went on with an account of WSL: each reply's files are those of the environment that ran it.
#[gpui_kit::test]
fn a_reply_names_the_files_of_the_account_that_ran_it(cx: &mut TestAppContext) {
    let (disk, linux) = (
        disk(),
        "/home/me/.claude/projects/-mnt-c-harbour/memory/wind.md",
    );
    disk.lock()
        .unwrap()
        .insert(linux.into(), "Of Linux.".into());
    let with = |id: &str, account: &str, blocks: Value| {
        let mut own = reply(id, json!({ "blocks": blocks }));
        own["settings"]["connectionId"] = account.into();
        own
    };
    let messages = json!([
        with(
            "one",
            "own",
            json!([opens("a", 1_000, "wind"), skill("s", 900, "draw")])
        ),
        with(
            "two",
            "linux",
            json!([call("b", 2_000, json!({ "path": linux }))])
        ),
        // Its account is gone: the chat's own environment has them.
        with("three", "gone", json!([opens("c", 3_000, "tides")])),
    ]);
    let mut all = workspace(vec![chat("first", "First", messages)], json!({}));
    let add = |all: &mut Value, list: &str, own: Value| {
        all["fleet"][list].as_array_mut().unwrap().push(own);
    };
    let ubuntu = json!({ "id": "ubuntu", "computerId": "here", "name": "Ubuntu",
        "platform": "wsl", "discoveredOn": "here" });
    add(&mut all, "environments", ubuntu);
    let linux_account = json!({ "id": "linux", "environmentId": "ubuntu", "accountId": ACCOUNT,
        "profile": "existing" });
    add(&mut all, "connections", linux_account);
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let kept = disk.clone();
    let answers = move |staged: &Staged| staged.answers("manage_memories", answers(kept));
    let mut desk = open_with(all, "first", answers, nothing, cx);
    desk.click("tab/Memory");
    desk.click("tab/Whole chat");
    let asked = |desk: &Desk| {
        let asked = desk.staged.asked("manage_memories").into_iter();
        let asked = asked.map(|asked| {
            let request = &asked["request"];
            let named = request["paths"].as_array().or(request["names"].as_array());
            let named = named
                .unwrap()
                .iter()
                .map(|own| own.as_str().unwrap().to_owned());
            let environment = asked["environmentId"].as_str().unwrap().to_owned();
            (environment, named.collect::<Vec<_>>())
        });
        asked.collect::<Vec<_>>()
    };
    let all = asked(&desk);
    let is_asked = |environment: &str, names: &[String]| {
        let of = |own: &(String, Vec<String>)| own.0 == environment && own.1 == names;
        assert!(all.iter().any(of), "{environment} {names:?}: {all:#?}");
    };
    is_asked("ubuntu", &[linux.to_owned()]);
    is_asked(
        "here",
        &["tides", "wind"].map(|name| format!("{KEPT}\\{name}.md")),
    );
    is_asked("here", &["draw".to_owned()]);
    // Two of one name, each with its own text.
    assert!(
        !all.iter()
            .any(|(_, names)| names.contains(&linux.to_owned()) && names.len() > 1)
    );
    desk.cx.update(|_, cx| {
        let at = At::of("memory", format!("two/{linux}"));
        crate::frame::show_in_panel(Tab::Memory, Some(at), cx);
    });
    settle(desk.cx);
    desk.is_seen("Of Linux.");
    let last = asked(&desk).pop().unwrap();
    assert_eq!(last, ("ubuntu".to_owned(), vec![linux.to_owned()]));
}

/// Where all chats have the one panel, what is open of one is not looked for on the computer of another.
#[gpui_kit::test]
fn a_memory_of_one_chat_is_not_opened_in_another(cx: &mut TestAppContext) {
    let disk = disk();
    let mut elsewhere = chat("second", "Second", json!([reply("far", json!({}))]));
    elsewhere["location"]["environmentId"] = "away".into();
    let chats = vec![chat("first", "First", chat_that_knew()), elsewhere];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let kept = disk.clone();
    let answers = move |staged: &Staged| staged.answers("manage_memories", answers(kept));
    let mut desk = open_with(workspace(chats, json!({})), "first", answers, nothing, cx);
    desk.arranges(|own| own.acts.panel = crate::look::arranged::PanelOf::All);
    desk.click("tab/Memory");
    desk.click("knew/wind");
    desk.is_seen("Where it blows");
    let before = desk.staged.asked("manage_memories").len();
    desk.goes_to("second");
    desk.is_seen("No skill or memory was used.");
    assert!(!desk.is_shown("memory/edit") && !desk.is_shown("memory/forget"));
    assert_eq!(desk.staged.asked("manage_memories").len(), before);
    let mut asked = desk.staged.asked("ask_computer").into_iter();
    assert!(!asked.any(|asked| asked["method"] == "memories"));
    desk.goes_to("first");
    desk.is_seen("Where it blows");
}

/// The last reply shows, whether it used something or not: what it was given is there too.
#[gpui_kit::test]
fn a_last_reply_that_used_nothing_says_so(cx: &mut TestAppContext) {
    let mut messages = chat_that_knew();
    let given = json!({ "version": 1, "revision": 1, "runId": "run-four", "wrote": [], "given": [
        { "path": "C:\\harbour\\.claude\\rules\\ropes.md", "by": "C:\\harbour\\a.ts", "at": 20 },
    ] });
    let last = reply("four", json!({ "memory": given }));
    messages.as_array_mut().unwrap().push(last);
    let disk = disk();
    let mut desk = open_over(&disk, messages, cx);
    for text in [
        "No skill or memory was used.",
        "Given",
        "ropes.md",
        "boats.md",
    ] {
        desk.is_seen(text);
    }
    assert!(!desk.is_shown("knew/wind"));
    desk.is_read("Memory 4");
}

/// After all of the chat the reply shows again that was chosen before, and not the last one.
#[gpui_kit::test]
fn all_of_a_chat_leads_back_to_the_reply_that_was_chosen(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Memory, Some(At::of("reply", "one")), cx);
    });
    settle(desk.cx);
    desk.click("tab/Whole chat");
    assert_eq!(desk.at(), (Tab::Memory, Some(At::new("whole"))));
    // Again it changes nothing.
    desk.click("tab/Whole chat");
    desk.click("tab/This reply");
    assert_eq!(desk.at(), (Tab::Memory, Some(At::of("reply", "one"))));
    // One goes back to where one was, whatever showed before: from a reply to that one.
    desk.click("tab/Whole chat");
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Memory, Some(At::of("reply", "two")), cx);
    });
    settle(desk.cx);
    desk.click("knew/harbours");
    desk.click("panel/back");
    assert_eq!(desk.at().1, Some(At::of("reply", "two")));
    // With none chosen it is the last.
    desk.click("tab/Work");
    desk.click("tab/Memory");
    desk.is_seen("harbours");
}

/// A reader who took the tab away has the memories that were written among the changes, as before.
#[gpui_kit::test]
fn without_its_tab_memories_stand_among_the_changes(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    desk.click("tab/Changes");
    desk.is_seen("No file has changed.");
    let row = format!("file/{}/wind.md", KEPT.replace('\\', "/"));
    assert!(!desk.is_shown(&row));
    desk.arranges(|own| own.tabs.retain(|tab| *tab != Tab::Memory));
    assert!(desk.is_shown(&row));
    desk.is_seen("Memories");
    // The names under a reply lead there all the same, and closing that to the tabs there are.
    for at in [At::of("reply", "two"), memory("two", "wind")] {
        desk.cx.update(|_, cx| {
            crate::frame::show_in_panel(Tab::Memory, Some(at.clone()), cx);
        });
        settle(desk.cx);
        assert_eq!(desk.at(), (Tab::Memory, Some(at)));
        desk.is_seen("Where it blows");
    }
    // From there to all of the chat, and to its last reply.
    desk.click("panel/back");
    assert_eq!(desk.at().1, Some(At::of("reply", "two")));
    desk.click("tab/Whole chat");
    desk.is_seen("2 replies");
    desk.click("knew/harbours");
    desk.click("panel/back");
    desk.is_seen("2 replies");
    desk.click("tab/This reply");
    assert_eq!(desk.at(), (Tab::Memory, Some(At::of("reply", "two"))));
    desk.click("tab/Work");
    assert_eq!(desk.at(), (Tab::Work, None));
}

#[gpui_kit::test]
fn a_chat_that_used_none_says_so(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, json!([]), cx);
    desk.is_seen("No skill or memory was used.");
    desk.click("tab/Whole chat");
    desk.is_seen("No skill or memory was used.");
    desk.is_told("a chat that used none");
    assert!(desk.staged.asked("manage_memories").is_empty());
}
