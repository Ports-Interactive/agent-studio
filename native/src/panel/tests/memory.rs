//! The skills and memories of a reply and of its chat, over the files a stand-in for the app keeps.
use super::*;
use std::{
    collections::BTreeMap as Files,
    sync::{Arc, Mutex},
};

/// Where the chat's agent keeps its memories.
const KEPT: &str = "C:\\Users\\me\\.claude\\projects\\C--harbour\\memory";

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

/// Three replies: one that used a skill and wrote two memories, one that opened four, and one that used
/// nothing.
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
                call("d", 13_000, json!({ "path": "D:\\other\\CLAUDE.md" })), done.clone(),
            ] })
        ),
        reply("three", json!({ "blocks": [done] })),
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
    let Some(text) = disk.get(path) else {
        return json!({ "path": path, "error": "This file is not there any more." });
    };
    let mut own = json!({ "path": path, "version": text, "modified": 1 });
    if let (Some(about), _) = agent_studio_core::memories::told(text) {
        own["about"] = about.into();
    }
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
                json!({ "text": gone, "listed": { "at": 0, "was": "- [Wind](wind.md)" } })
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
    // The last reply used nothing, so the one before it shows, which wrote nothing.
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

    // A skill has its own text, and says when it was used.
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Memory, Some(At::of("reply", "one")), cx);
    });
    settle(desk.cx);
    desk.click("knew/draw");
    for text in ["How to draw", "6s in", "Take a soft one."] {
        desk.is_seen(text);
    }
    desk.is_told("a skill");
    desk.click("panel/back");
    assert_eq!(desk.at().1, Some(At::of("reply", "one")));
    // A project's own instructions are not changed here.
    desk.click("tab/This reply");
    desk.click("knew/CLAUDE.md");
    desk.is_seen("Be kind.");
    assert!(!desk.is_shown("memory/edit") && !desk.is_shown("memory/forget"));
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
    // Let go of, nothing of it is written.
    desk.click("memory/edit");
    types(&mut desk, "No.");
    desk.click("memory/cancel");
    desk.is_seen("Mine.");
    assert_eq!(disk.lock().unwrap()[&own], "Mine.");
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
    assert_eq!(asked["request"]["listed"]["was"], "- [Wind](wind.md)");
    assert!(desk.is_shown("knew/wind/forget"));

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
    assert_eq!(desk.at(), (Tab::Memory, None));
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
    desk.cx.simulate_input("s of steel");
    settle(desk.cx);
    desk.is_seen("Nothing found.");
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
