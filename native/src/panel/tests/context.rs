//! What the chat's context holds and what was used in it, over the files and the record a stand-in for the app
//! keeps.
use super::*;
use std::{
    collections::BTreeMap as Files,
    sync::{Arc, Mutex},
    time::Duration,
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
    let (about, body) = agent_studio_core::memories::told(text);
    let mut own = json!({ "path": path, "version": text, "modified": 1, "begins": body.trim(),
        "tokens": text.len() / 3 });
    if let Some(about) = about {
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

/// The chat's place, where what is opened of its context stands.
fn chats_place() -> Rc<Main> {
    Rc::new(|id, window, cx| {
        let chat = panels::whole(id, cx);
        let large = chat.and_then(|chat| crate::panel::large(&chat, window, cx));
        Vec::from_iter(large.map(|large| large.into_any_element()))
    })
}

/// The app as it has the files of `disk` and no record of what a chat held.
fn has_files(disk: &Disk) -> impl FnOnce(&Staged) + use<> {
    let kept = disk.clone();
    move |staged| {
        staged.answers("manage_memories", answers(kept));
        staged.answers("manage_context_files", |_| Ok(Value::Null));
    }
}

fn open_over<'a>(disk: &Disk, messages: Value, cx: &'a mut TestAppContext) -> Desk<'a> {
    let chats = vec![chat("first", "First", messages)];
    let answers = has_files(disk);
    let all = workspace(chats, json!({}));
    let mut desk = open_with(all, "first", answers, chats_place(), cx);
    desk.click("tab/Context");
    desk
}

fn memory(reply: &str, name: &str) -> At {
    At::of("memory", format!("{reply}/{KEPT}\\{name}.md"))
}

/// The page of a memory of the chat's project.
fn page(name: &str) -> String {
    format!("context/page/c--harbour/{}.md", name.to_lowercase())
}

fn lit(reply: &str) -> Option<At> {
    Some(At::of("reply", reply.to_owned()))
}

/// The buttons that show, as assistive technology is told of them.
fn buttons(desk: &mut Desk) -> Vec<String> {
    let read = reads(desk.cx).into_iter();
    let buttons = read.filter_map(|line| line.strip_prefix("Button ").map(str::to_owned));
    buttons.collect()
}

/// These buttons show, whatever they hold beside their names.
#[track_caller]
fn has(desk: &mut Desk, lines: &[&str]) {
    let told = buttons(desk);
    for line in lines {
        let is_it = |own: &String| {
            let rest = own.strip_prefix(line);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        };
        assert!(told.iter().any(is_it), "{line}: {told:#?}");
    }
}

fn leads_to(desk: &mut Desk, at: At) {
    desk.cx
        .update(|_, cx| crate::frame::show_in_panel(Tab::Context, Some(at), cx));
    settle(desk.cx);
}

/// All the chat used is there at once, and one of its replies is lit in it.
#[gpui_kit::test]
fn a_reply_is_lit_in_all_the_chat_used(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    // The last one, whose own stand first.
    has(
        &mut desk,
        &[
            "wind, Read by this reply",
            "tides, Read by this reply",
            "harbours, Read by this reply",
            "draw, Still in its context",
            "boats, Given",
            "MEMORY.md, Given",
        ],
    );
    for text in ["harbour", "Every project", "Reply 3", "No head here."] {
        desk.is_seen(text);
    }
    desk.is_told("what a chat used");
    // The one before it, by the arrow beside its name.
    desk.click("context/before");
    assert_eq!(desk.at(), (Tab::Context, lit("one")));
    has(
        &mut desk,
        &[
            "draw, Used by this reply",
            "wind, Written by this reply",
            "tides, Written by this reply",
            "harbours, Later in this chat",
        ],
    );
    desk.is_seen("Reply 2");
    // The line under a reply leads there too, and the last one is none that was chosen.
    leads_to(&mut desk, At::of("reply", "none"));
    desk.is_seen("Reply 1");
    for _ in 0..2 {
        desk.click("context/after");
    }
    assert_eq!(desk.at(), (Tab::Context, None));
    desk.click("context/after");
    assert_eq!(
        desk.at(),
        (Tab::Context, None),
        "nothing comes after the last"
    );
}

/// The same along the replies, where each says how large it is.
#[gpui_kit::test]
fn what_a_chat_used_stands_along_its_replies(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    desk.click("context/used");
    for text in ["This reply", "Given", "The rest of this chat"] {
        desk.is_seen(text);
    }
    desk.is_told("what a chat used, along its replies");
    let track = page("harbours").replace("/page/", "/track/");
    desk.click(&track);
    assert_eq!(desk.at().1, Some(memory("two", "harbours")));
    desk.is_seen("No head here.");
    // It stays so for whoever comes back to the tab.
    desk.click("opened/close");
    desk.click("tab/Work");
    desk.click("tab/Context");
    assert!(desk.is_shown(&track));
    desk.click("context/used");
    assert!(desk.is_shown(&page("harbours")));
}

#[gpui_kit::test]
fn a_memory_opens_where_the_chat_is_and_leads_to_others(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    desk.click(&page("wind"));
    assert_eq!(desk.at(), (Tab::Context, Some(memory("two", "wind"))));
    // The tab stays beside it, with the reply lit that it was opened from.
    assert!(desk.is_shown(&page("tides")) && desk.is_shown("opened"));
    let (own, panel) = (place("opened", desk.cx), place("panel", desk.cx));
    assert!(own.unwrap().right() <= panel.unwrap().left() + px(1.));
    for text in ["Where it blows", "Ask tides or lost.", "When looked up"] {
        desk.is_seen(text);
    }
    // The system takes no control of its head for the bar that moves the window.
    for name in ["opened/back", "opened/close"] {
        let on = place(name, desk.cx).unwrap().center();
        desk.cx.simulate_mouse_move(on, None, Modifiers::default());
        desk.cx.run_until_parked();
        let is = desk.cx.update(|window, _| window.hovered_window_control());
        assert_eq!(is, None, "{name}");
    }
    // The replies that used it, and when the lit one did.
    has(&mut desk, &["Reply 2, written", "Reply 3", "9s in"]);
    desk.is_told("a memory");
    // What it says of itself and where it really lies in full are chosen as its text is.
    let lies = format!("{LIES}\\wind.md");
    for (part, text) in [("about", "Where it blows"), ("path", lies.as_str())] {
        let own = crate::testing::chosen(
            &format!(
                "opened/{part}/{}",
                "c:/users/me/.claude/projects/c--harbour/memory/wind.md"
            ),
            desk.cx,
        );
        assert_eq!(own.as_deref(), Some(text));
    }
    // The one that is there is a link, and what is gone a word.
    let links = |desk: &mut Desk| {
        let read = reads(desk.cx).into_iter();
        read.filter(|line| line.starts_with("Link"))
            .collect::<Vec<_>>()
    };
    assert_eq!(links(&mut desk), ["Link tides"]);
    assert!(desk.is_shown("opened/Leads to/tides") && !desk.is_shown("opened/Leads to/lost"));
    let link = crate::testing::places("", desk.cx);
    let link = link.into_iter().find(|(name, _)| name.ends_with("link 0"));
    let (name, _) = link.expect("the link lies somewhere");
    desk.click(&name);
    assert_eq!(desk.at().1, Some(memory("two", "tides")));
    desk.is_seen("Twice a day.");
    // Another reply is lit, and what is open stays so.
    desk.click("context/before");
    assert_eq!(desk.at().1, Some(memory("one", "tides")));
    desk.is_seen("Written by this reply");
    // Back where the link was, and then to the chat.
    desk.click("opened/back");
    assert_eq!(desk.at().1, Some(memory("one", "wind")));
    keys("escape", desk.cx);
    assert_eq!(desk.at().1, lit("one"));
    assert!(!desk.is_shown("opened"));

    // One that is gone is still told by where it lay.
    leads_to(&mut desk, memory("two", "gone"));
    desk.is_seen("This file is not there any more.");
    let gone = "opened/path/c:/users/me/.claude/projects/c--harbour/memory/gone.md";
    let own = crate::testing::chosen(gone, desk.cx);
    assert_eq!(own, Some(format!("{LIES}\\gone.md")));

    // A skill has its own text, and says when it was used.
    leads_to(&mut desk, At::of("reply", "one"));
    crate::testing::wheel("panel/in", 300., desk.cx);
    desk.click("context/page/skill draw");
    for text in ["6s in", "Take a soft one.", "When used", "How to draw"] {
        desk.is_seen(text);
    }
    desk.is_told("a skill");
    desk.click("opened/close");
    assert_eq!(desk.at().1, lit("one"));
    // A project's own instructions are not changed here.
    desk.click("tab/Work");
    desk.click("tab/Context");
    desk.click("context/page/d:/other/claude.md");
    desk.is_seen("Be kind.");
    assert!(!desk.is_shown("memory/edit") && !desk.is_shown("memory/forget"));
    // Where nobody says better it lies as its reply named it.
    let own = crate::testing::chosen("opened/path/d:/other/claude.md", desk.cx);
    assert_eq!(own.as_deref(), Some("D:\\other\\CLAUDE.md"));
}

/// What a reply wrote in a memory shows by its lines, also where that is gone since.
#[gpui_kit::test]
fn what_a_reply_wrote_shows_in_what_it_wrote(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    leads_to(&mut desk, memory("one", "wind"));
    desk.is_seen("Written by this reply");
    desk.click(&format!("file/{}/wind.md", KEPT.replace('\\', "/")));
    desk.is_seen("wind.md: +one\n+two");
    desk.is_told("what a reply wrote");
    // The other reply only read it.
    desk.click("opened/reply/2");
    assert_eq!(desk.at().1, Some(memory("two", "wind")));
    assert!(
        !desk
            .sees()
            .iter()
            .any(|line| line.contains("Written by this reply"))
    );
}

/// In a window with no room for it beside the panel it opens in that.
#[gpui_kit::test]
fn a_narrow_window_opens_a_memory_in_the_panel(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    desk.is_wide(700.);
    desk.click(&page("wind"));
    assert!(!desk.is_shown("opened") && !desk.is_shown(&page("wind")));
    desk.is_seen("Ask tides or lost.");
    desk.is_told("a memory in the panel");
    desk.click("panel/back");
    assert!(desk.is_shown(&page("wind")));
}

/// A skill that is there and that nobody can read says why, and where it lies.
#[gpui_kit::test]
fn a_skill_that_is_no_text_says_so(cx: &mut TestAppContext) {
    let chats = vec![chat("first", "First", chat_that_knew())];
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
    let all = workspace(chats, json!({}));
    let mut desk = open_with(all, "first", answers, chats_place(), cx);
    leads_to(&mut desk, At::of("skill", "one/draw"));
    desk.is_seen("This file is no text.");
    desk.is_seen(lies);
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
    // Nothing is read again by the clock alone, but as the tab is drawn again.
    let at = |desk: &mut Desk, seconds: i64| {
        desk.cx.update(|_, cx| {
            let clock = cx.model().clock.clone();
            clock.update(cx, |clock, cx| clock.put(NOW + seconds * 1_000, cx));
        });
    };
    at(&mut desk, 20);
    let page = format!("context/page/skill {path}");
    desk.click(&page);
    desk.is_seen("Slow.");
    writes(says("New ink", "Quick."));
    at(&mut desk, 31);
    desk.click("opened/back");
    desk.is_seen("New ink");
    desk.click(&page);
    desk.is_seen("Quick.");
}

#[gpui_kit::test]
fn a_memory_is_changed_and_never_over_what_another_wrote(cx: &mut TestAppContext) {
    let disk = disk();
    let own = format!("{KEPT}\\wind.md");
    let mut desk = open_over(&disk, chat_that_knew(), cx);
    desk.click(&page("wind"));
    desk.click("memory/edit");
    desk.is_told("a memory that is changed");
    let types = |desk: &mut Desk, text: &str| {
        desk.click("memory/text");
        crate::testing::choose_all(desk.cx);
        desk.cx.simulate_input(text);
        settle(desk.cx);
    };
    types(&mut desk, "All day.");
    // What was typed stays while its reader is elsewhere.
    desk.click("opened/back");
    desk.click(&page("wind"));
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
    let forgets = |desk: &mut Desk| {
        desk.click(&page("wind"));
        desk.click("memory/forget");
    };
    // The list agents keep of theirs stays.
    forgets(&mut desk);
    desk.is_seen("\u{201c}wind\u{201d} is deleted from the memories of its project.");
    assert!(disk.lock().unwrap().contains_key(&own), "it asks first");
    desk.click("sure/yes");
    assert!(!disk.lock().unwrap().contains_key(&own));
    // The chat is back, and what it used still names it.
    assert_eq!(desk.at().1, lit("two"));
    assert!(!desk.is_shown("opened") && desk.is_shown(&page("wind")));
    desk.click("toast-way");
    assert_eq!(disk.lock().unwrap()[&own], was);
    let asked = desk.staged.asked("manage_memories").into_iter();
    let mut asked = asked.filter(|asked| asked["request"]["op"] == "restore");
    let asked = asked.next().expect("it was brought back");
    assert_eq!(asked["request"]["listed"][0]["was"], "- [Wind](wind.md)");

    // What was typed over it and not saved comes back with it.
    desk.click(&page("wind"));
    desk.click("memory/edit");
    desk.click("memory/text");
    crate::testing::choose_all(desk.cx);
    desk.cx.simulate_input("Mine, unsaved.");
    settle(desk.cx);
    desk.click("memory/cancel");
    desk.click("memory/edit");
    desk.click("memory/text");
    crate::testing::choose_all(desk.cx);
    desk.cx.simulate_input("Mine, again.");
    settle(desk.cx);
    desk.click("opened/back");
    leads_to(&mut desk, memory("two", "wind"));
    desk.is_seen("Mine, again.");
    desk.click("memory/cancel");
    assert_eq!(disk.lock().unwrap()[&own], was);
    desk.click("opened/close");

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
    forgets(&mut desk);
    desk.click("sure/yes");
    desk.is_seen("Forgotten. MEMORY.md still names it.");
    desk.click("toast-way");

    // One that is written anew while its reader is asked stays: they never saw that.
    forgets(&mut desk);
    disk.lock()
        .unwrap()
        .insert(own.clone(), "Meanwhile.".into());
    desk.arranges(|own| own.tabs.reverse());
    desk.click("sure/yes");
    desk.is_seen("This memory was changed meanwhile.");
    assert_eq!(disk.lock().unwrap()[&own], "Meanwhile.");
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
    let mut desk = open_with(all, "first", has_files(&disk), chats_place(), cx);
    desk.click("tab/Context");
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
    for name in ["wind", "tides"] {
        is_asked("here", &[format!("{KEPT}\\{name}.md")]);
    }
    is_asked("here", &["draw".to_owned()]);
    // Its text comes from there as well, whichever reply is lit.
    let before = all.len();
    leads_to(&mut desk, At::of("memory", format!("one/{linux}")));
    desk.is_seen("Of Linux.");
    let whole = ("ubuntu".to_owned(), vec![linux.to_owned()]);
    assert!(asked(&desk)[before..].contains(&whole));
}

/// Where all chats have the one panel, what is open of one is not looked for on the computer of another.
#[gpui_kit::test]
fn a_memory_of_one_chat_is_not_opened_in_another(cx: &mut TestAppContext) {
    let disk = disk();
    let far = json!([reply("far", json!({})), reply("off", json!({}))]);
    let mut elsewhere = chat("second", "Second", far);
    elsewhere["location"]["environmentId"] = "away".into();
    // One that two devices changed at once is there twice, with the same replies.
    let copy = chat("copy", "First (copy)", chat_that_knew());
    let chats = vec![chat("first", "First", chat_that_knew()), elsewhere, copy];
    let all = workspace(chats, json!({}));
    let mut desk = open_with(all, "first", has_files(&disk), chats_place(), cx);
    desk.arranges(|own| own.acts.panel = crate::look::arranged::PanelOf::All);
    desk.click("tab/Context");
    desk.click(&page("wind"));
    desk.is_seen("Where it blows");
    let before = desk.staged.asked("manage_memories").len();
    desk.goes_to("second");
    desk.is_seen("No skill or memory was used.");
    assert!(!desk.is_shown("opened"));
    // Nothing lies over the message box there, for whoever writes from anywhere.
    let covers = |desk: &mut Desk, chat: &str| {
        desk.cx
            .update(|window, cx| crate::panel::at_large(chat, window, cx).is_some())
    };
    assert!(covers(&mut desk, "first") && !covers(&mut desk, "second"));
    // Nor once another of its replies is lit.
    desk.click("context/before");
    assert_eq!(desk.at().1, lit("far"));
    assert!(!desk.is_shown("opened") && !covers(&mut desk, "second"));
    assert_eq!(desk.staged.asked("manage_memories").len(), before);
    let mut asked = desk.staged.asked("ask_computer").into_iter();
    assert!(!asked.any(|asked| asked["method"] == "memories"));
    desk.goes_to("first");
    desk.click(&page("wind"));
    desk.goes_to("copy");
    assert!(!desk.is_shown("opened") && !covers(&mut desk, "copy"));
    assert_eq!(desk.at(), (Tab::Context, None));
    // Closed and opened again there it is where it was opened, for whoever comes back.
    desk.click("panel/close");
    desk.cx
        .update(|window, cx| crate::frame::toggle_panel(window, cx));
    settle(desk.cx);
    assert!(desk.is_shown("context/plot") && !desk.is_shown("opened"));
    desk.goes_to("first");
    assert!(desk.is_shown("opened") && covers(&mut desk, "first"));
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
    desk.arranges(|own| own.tabs.retain(|tab| *tab != Tab::Context));
    assert!(desk.is_shown(&row));
    desk.is_seen("Memories");
    // The names under a reply lead there all the same.
    for at in [At::of("reply", "two"), memory("two", "wind")] {
        leads_to(&mut desk, at.clone());
        assert_eq!(desk.at(), (Tab::Context, Some(at)));
        desk.is_seen("Where it blows");
    }
    desk.click("opened/back");
    assert_eq!(desk.at().1, lit("two"));
    desk.click("tab/Work");
    assert_eq!(desk.at(), (Tab::Work, None));
    // So does all else that leads to the context, as the meter and `/context` do.
    desk.cx
        .update(|_, cx| crate::frame::show_in_panel(Tab::Context, None, cx));
    settle(desk.cx);
    assert_eq!(desk.at().0, Tab::Context);
    desk.is_seen("Reply 3");
    desk.click("context/before");
    desk.is_seen("Reply 2");
    desk.click("context/after");
    desk.is_seen("Reply 3");
    desk.click("tab/Work");
    assert_eq!(desk.at(), (Tab::Work, None));
}

/// What a reply used is what its own link opens, whatever later ones call by that name or read of the same.
#[gpui_kit::test]
fn a_link_opens_what_its_reply_used(cx: &mut TestAppContext) {
    let theirs = "C:\\Users\\me\\AppData\\Local\\studio\\profiles\\claude\\a1b2\\projects\\C--harbour\\memory";
    let own = "C:\\harbour\\.claude\\skills\\draw\\SKILL.md";
    let other = "C:\\tools\\skills\\draw\\SKILL.md";
    let reads = json!({ "category": "skill", "name": "Read skill file", "path": other });
    let mut wrote = writes("wind", "modified", &["-one", "+two"]);
    wrote["path"] = format!("{theirs}\\wind.md").into();
    let messages = json!([
        reply(
            "one",
            json!({ "fileChanges": { "revision": 1, "edits": [{ "id": "w", "files": [wrote] }] },
                "blocks": [call("s", 1_000, json!({ "category": "skill", "name": "Skill: draw", "path": own }))] })
        ),
        reply(
            "two",
            json!({ "blocks": [
                call("t", 1_000, json!({ "category": "skill", "name": "Skill: tools:draw", "path": other })),
                opens("r", 2_000, "wind"),
            ] })
        ),
        // It calls that by its plain name, as it reads its file.
        reply("three", json!({ "blocks": [call("u", 1_000, reads)] })),
    ]);
    let disk = disk();
    let text = disk.lock().unwrap()[&format!("{KEPT}\\wind.md")].clone();
    disk.lock().unwrap().extend([
        (
            own.to_owned(),
            "---\nname: draw\n---\n\nWith a pen.\n".to_owned(),
        ),
        (other.to_owned(), "With a brush.\n".to_owned()),
        (format!("{theirs}\\wind.md"), text),
    ]);
    let mut desk = open_over(&disk, messages, cx);
    // The skill of the first one, which the next called by its whole name and that of another place.
    leads_to(&mut desk, At::of("skill", "one/draw"));
    desk.is_seen("With a pen.");
    desk.is_seen(own);
    leads_to(&mut desk, At::of("skill", "two/tools:draw"));
    desk.is_seen("With a brush.");
    // Whoever goes on from there to the first has the same before them: that one used another, which is called alike.
    desk.click("context/before");
    assert_eq!(desk.at().1, Some(At::of("skill", format!("one/{other}"))));
    desk.is_seen("With a brush.");
    // A page opens what it shows, whatever the lit reply calls so.
    desk.click("opened/close");
    leads_to(&mut desk, At::of("reply", "three"));
    desk.click(&format!("context/page/skill {own}"));
    desk.is_seen("With a pen.");
    desk.is_seen(own);
    leads_to(&mut desk, At::of("skill", "three/draw"));
    desk.is_seen("With a brush.");
    // The memory, by the way to it of the account that wrote it.
    leads_to(
        &mut desk,
        At::of("memory", format!("one/{theirs}\\wind.md")),
    );
    desk.is_seen("Written by this reply");
    has(&mut desk, &["Reply 1, written", "Reply 2"]);
}

/// What a reply answers that goes on after a stop is what its user had asked for.
#[test]
fn what_was_asked_is_no_word_of_the_apps() {
    let said = |id: &str, more: Value| {
        let mut own = json!({ "id": id, "role": "user", "createdAt": "2026-12-29T10:00:00.000Z" });
        let more = more.as_object().unwrap().clone();
        own.as_object_mut().unwrap().extend(more);
        own
    };
    let text = |text: &str| json!([{ "type": "markdown", "text": text }]);
    let messages = json!([
        said("u", json!({ "blocks": text("Build it.") })),
        reply("one", json!({ "status": "error" })),
        said(
            "s",
            json!({ "blocks": text("The computer restarted."), "afterStop": { "by": "computer" } })
        ),
        reply("two", json!({})),
    ]);
    let messages: Vec<crate::model::Message> = serde_json::from_value(messages).unwrap();
    for reply in ["one", "two"] {
        assert_eq!(crate::panel::context::asked(&messages, reply), "Build it.");
    }
}

/// What the context is made of leads to what the lit reply called so, though another reply called another one so before it.
#[gpui_kit::test]
fn a_piece_leads_to_what_its_reply_used(cx: &mut TestAppContext) {
    let path = |of: &str| format!("C:\\{of}\\skills\\draw\\SKILL.md");
    let reads = |id: &str, of: &str| {
        let own = json!({ "category": "skill", "name": "Read skill file", "path": path(of) });
        reply(id, json!({ "blocks": [call(id, 500, own)] }))
    };
    let kept = disk();
    for of in ["pens", "ink"] {
        kept.lock()
            .unwrap()
            .insert(path(of), format!("This is {of}.\n"));
    }
    let answers = move |staged: &Staged| {
        staged.answers("manage_memories", answers(kept));
        staged.answers("manage_context_files", |_| {
            let along = json!({ "requests": 1, "cuts": [],
                "points": [[0.5, 900, [30_000, 0, 2_000, 0, 0, 0, 0]]] });
            // The record says of a skill what its agent called it alone.
            let part = json!({ "kind": 2, "name": "draw", "size": 2_000, "count": 1, "at": 500 });
            Ok(json!({ "window": 1_000_000, "replies": [along, along],
                "one": { "begins": [], "before": [], "parts": [part] } }))
        });
    };
    let messages = json!([reads("one", "pens"), reads("two", "ink")]);
    let all = workspace(vec![chat("first", "First", messages)], json!({}));
    let mut desk = open_with(all, "first", answers, chats_place(), cx);
    desk.click("tab/Context");
    desk.click("context/kind/skills");
    for (reply, of) in [("two", "ink"), ("one", "pens")] {
        leads_to(&mut desk, At::of("reply", reply));
        desk.click("context/part/skills/0");
        let at = At::of("skill", format!("{reply}/{}", path(of)));
        assert_eq!(desk.at().1, Some(at));
        desk.click("opened/close");
    }
}

/// Two plugins may each have a skill of one name: the page of the one never tells what the other says, whichever the
/// lit reply used.
#[gpui_kit::test]
fn a_skill_is_never_taken_for_that_of_another_plugin(cx: &mut TestAppContext) {
    let path = |plugin: &str| format!("C:\\plugins\\{plugin}\\skills\\draw\\SKILL.md");
    let uses = |id: &str, name: &str, plugin: &str| {
        let own =
            json!({ "category": "skill", "name": format!("Skill: {name}"), "path": path(plugin) });
        reply(id, json!({ "blocks": [call(id, 1_000, own)] }))
    };
    let disk = disk();
    for plugin in ["alpha", "beta"] {
        let says = format!("This is {plugin}.\n");
        disk.lock().unwrap().insert(path(plugin), says);
    }
    let own = [
        ("one", "alpha:draw", "alpha"),
        ("two", "beta:draw", "beta"),
        // Called by its plain name it is the one whose file it is.
        ("three", "draw", "alpha"),
        ("four", "draw", "beta"),
    ];
    // Also where one was called so before anybody had named its plugin.
    let turned = [own[0], own[3], own[1], own[2]];
    for uses_of in [own, turned] {
        let messages = uses_of.map(|(id, name, plugin)| uses(id, name, plugin));
        let mut desk = open_over(&disk, messages.to_vec().into(), cx);
        for plugin in ["alpha", "beta"] {
            // Each was used by its own replies and by no other.
            let of = uses_of.map(|(.., own)| own == plugin);
            let is_it = |desk: &mut Desk| {
                desk.is_seen(&format!("This is {plugin}."));
                desk.is_seen(&path(plugin));
                let own = [0, 1, 2, 3].map(|at| desk.is_shown(&format!("opened/reply/{at}")));
                assert_eq!(own, of, "{plugin}");
            };
            for (reply, ..) in uses_of {
                leads_to(&mut desk, At::of("skill", format!("{reply}/{plugin}:draw")));
                is_it(&mut desk);
            }
            // The name under a reply leads to its own, by whichever name, and that stays open as another is lit.
            for (reply, name, _) in uses_of.iter().filter(|(.., own)| *own == plugin) {
                leads_to(&mut desk, At::of("skill", format!("{reply}/{name}")));
                is_it(&mut desk);
                let others = desk.is_shown("context/before");
                assert!(others);
                for step in ["context/before", "context/before", "context/after"] {
                    desk.click(step);
                    is_it(&mut desk);
                }
            }
        }
    }
}

#[gpui_kit::test]
fn a_chat_that_used_none_says_so(cx: &mut TestAppContext) {
    let disk = disk();
    let mut desk = open_over(&disk, json!([]), cx);
    desk.is_seen("Send a message to get the first provider reading.");
    desk.is_seen("What the model reads");
    desk.is_told("a chat without a reply");
    assert!(desk.staged.asked("manage_memories").is_empty());
    assert!(desk.staged.asked("manage_context_files").is_empty());
}

// ── What its context held ───────────────────────────────────────────────

/// The same chat with what each reply measured, on an account that compacts at 367K of 400K.
fn chat_that_grew() -> Value {
    let mut messages = chat_that_knew();
    for (at, tokens) in [60_000, 180_000, 240_000].into_iter().enumerate() {
        let own = &mut messages[at];
        own["usage"] = json!({ "revision": 1, "scope": "reply", "model": "opus",
            "input": tokens, "contextInput": tokens, "contextWindow": 1_000_000,
            "compactWindow": 400_000, "compactAt": 367_000, "output": 900 });
        own["durationMs"] = 20_000.into();
    }
    messages
}

/// What its computer tells of the record: three replies, the second of which was compacted.
fn record(one: usize) -> Value {
    let point = |share: f64, ms: i64, commands: u64| {
        json!([share, ms, [30_000, 6_000, 0, 4_000, 0, commands, 20_000]])
    };
    let part = |kind: usize, name: &str, size: u64, more: Value| {
        let mut own = json!({ "kind": kind, "name": name, "size": size, "count": 1 });
        own.as_object_mut()
            .unwrap()
            .extend(more.as_object().cloned().unwrap_or_default());
        own
    };
    let begins = [
        part(0, "System prompt and tools", 30_000, json!({})),
        part(
            1,
            "CLAUDE.md",
            6_000,
            json!({ "path": "C:\\harbour\\CLAUDE.md" }),
        ),
    ];
    let wind = json!({ "path": format!("{KEPT}\\wind.md"), "at": 9_100 });
    let mut own = vec![
        part(3, "wind", 4_000, wind),
        part(
            5,
            "npm run check",
            90_000,
            json!({ "at": 13_000, "count": 3 }),
        ),
        part(6, "Answers", 20_000, json!({ "at": 500 })),
    ];
    // The first one ran nothing.
    let ran = if one == 0 { 0 } else { 90_000 };
    own.retain(|own| own["kind"] != 5 || ran > 0);
    json!({
        "window": 1_000_000,
        "replies": [
            { "requests": 1, "points": [point(0.5, 900, 0)], "cuts": [] },
            { "requests": 4, "points": [point(0.25, 0, 60_000), point(0.75, 9_000, 120_000)],
                "cuts": [{ "at": 0.5, "from": 300_000, "to": 66_000 }] },
            { "requests": 2, "points": [point(0.25, 0, 130_000), point(0.75, 19_000, 180_000)],
                "cuts": [] },
        ],
        "one": { "begins": begins, "before": [[one.saturating_sub(1), [0, 0, 0, 0, 0, ran, 0]]],
            "parts": own },
    })
}

/// The window over chats that grew so, the first of which shows.
fn grown<'a>(ids: &[&'static str], cx: &'a mut TestAppContext) -> Desk<'a> {
    let chats = ids.iter().map(|id| chat(id, id, chat_that_grew()));
    let (kept, known) = (disk(), ids.to_vec());
    let answers = move |staged: &Staged| {
        staged.answers("manage_memories", answers(kept));
        staged.answers("manage_context_files", move |asked| {
            let id = asked["request"]["conversationId"].as_str().unwrap();
            assert!(known.contains(&id), "{id}");
            Ok(record(asked["request"]["one"].as_u64().unwrap() as usize))
        });
    };
    let all = workspace(chats.collect(), json!({}));
    open_with(all, ids[0], answers, chats_place(), cx)
}

fn open_grown<'a>(cx: &'a mut TestAppContext) -> Desk<'a> {
    let mut desk = grown(&["first"], cx);
    desk.click("tab/Context");
    settle(desk.cx);
    desk
}

/// It says how full it is, of what, and each kind opens into its pieces, which lead on.
#[gpui_kit::test]
fn a_context_shows_what_it_is_made_of(cx: &mut TestAppContext) {
    let mut desk = open_grown(cx);
    for text in ["240K", "of 400K", "60%", "Compacts at 367K"] {
        desk.is_seen(text);
    }
    has(
        &mut desk,
        &[
            "Agent and tools, 30K",
            "Memories, 4K",
            "Commands, 180K",
            "Conversation, 20K",
        ],
    );
    desk.is_seen("+114K");
    desk.is_told("a context over time");
    desk.click("context/kind/commands");
    has(&mut desk, &["npm run check \u{d7}3, 90K", "Reply 2, 90K"]);
    desk.is_told("a kind that is looked into");
    // What another reply left leads to that, whose own is told of then.
    desk.click("context/part/commands/0");
    assert_eq!(desk.at().1, lit("one"));
    let asked = desk.asked("manage_context_files");
    assert_eq!(asked["request"]["one"], 1);
    assert_eq!(asked["request"]["replies"].as_array().unwrap().len(), 3);
    // A memory opens, whichever way one comes to it.
    desk.click("context/kind/memory");
    desk.click("context/part/memory/0");
    assert_eq!(desk.at().1, Some(memory("one", "wind")));
    desk.click("opened/close");
    desk.click("context/inside/close");
    assert!(!desk.is_shown("context/part/memory/0"));
    // How full it was then, and no more of what it is now.
    desk.is_seen("180K");
}

/// The picture is pressed to light a reply, and tells what was there as the pointer is on it.
#[gpui_kit::test]
fn the_picture_over_time_is_pointed_at_and_pressed(cx: &mut TestAppContext) {
    let mut desk = open_grown(cx);
    let plot = place("context/plot", desk.cx).expect("the picture shows");
    let at = |share: f32| plot.origin + point(plot.size.width * share, px(100.));
    let none = Modifiers::default();
    desk.cx.simulate_mouse_move(at(0.97), None, none);
    settle(desk.cx);
    let told = desk.sees();
    let is_told = |text: &str| told.iter().any(|line| line.contains(text));
    assert!(is_told("Reply 3") && is_told("Commands"), "{told:#?}");
    desk.cx.simulate_click(at(0.03), none);
    settle(desk.cx);
    assert_eq!(desk.at().1, lit("none"));
    desk.click("context/reply/2");
    assert_eq!(desk.at().1, None);
    // As areas, where a kind that is pressed has all of the picture.
    desk.click("context/picture");
    assert!(!desk.is_shown("context/plot"));
    desk.is_told("a context as areas");
    desk.click("context/piece/commands/0");
    has(&mut desk, &["npm run check, 90K"]);
    desk.click("context/area/commands");
    has(&mut desk, &["npm run check, 90K. Commands"]);
    // A reply that has none of the kind that is looked into shows all there is, and the next has it again.
    desk.click("context/piece/commands/0");
    for _ in 0..2 {
        desk.click("context/before");
    }
    has(&mut desk, &["CLAUDE.md, 6K. Instructions"]);
    assert!(!desk.is_shown("context/area/commands"));
    desk.click("context/after");
    has(&mut desk, &["npm run check, 90K"]);
    desk.click("context/area/commands");
    desk.click("context/picture");
    assert!(desk.is_shown("context/plot"));
    // Whoever is told of the picture hears how full it was, and of its compactions.
    has(
        &mut desk,
        &["Reply 1, 60K", "Reply 2, 180K, compacted from 300K to 66K"],
    );
}

/// What the pointer goes over on the picture has that alone drawn again, and scrolling the tab none of its parts.
#[gpui_kit::test]
fn its_parts_are_drawn_again_for_a_change_of_their_own(cx: &mut TestAppContext) {
    let mut desk = open_grown(cx);
    let (plot, panel) = (
        place("context/plot", desk.cx).unwrap(),
        place("panel", desk.cx).unwrap(),
    );
    let none = Modifiers::default();
    // How often the tab, what the pointer tells on its picture, that itself and what was used were drawn as these happened.
    let drew = |desk: &mut Desk, does: &mut dyn FnMut(&mut VisualTestContext)| {
        for _ in 0..3 {
            desk.cx.update(|window, cx| window.simulate_next_frame(cx));
            desk.cx.run_until_parked();
        }
        crate::ui::drawn();
        does(desk.cx);
        let drew = crate::ui::drawn();
        ["", "/picture", "/plot", "/used"].map(|part| {
            let own = drew.get(&format!("panel/context{part}"));
            own.copied().unwrap_or(0)
        })
    };
    let [_, picture, plot_drew, used] = drew(&mut desk, &mut |cx| {
        for at in 0..12 {
            let on = plot.origin + point(px(20. + 9. * at as f32), px(90.));
            cx.simulate_mouse_move(on, None, none);
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
    });
    assert!(picture >= 10, "it tells of each place: {picture}");
    assert_eq!((plot_drew, used), (0, 0));
    // Beside them, where nothing answers the pointer.
    let beside = point(panel.left() + px(9.), px(500.));
    desk.cx.simulate_mouse_move(beside, None, none);
    settle(desk.cx);
    let scrolls = |by: f32| {
        move |cx: &mut VisualTestContext| {
            for _ in 0..12 {
                cx.simulate_event(gpui_kit::ScrollEvent {
                    position: beside,
                    delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-by))),
                    ..Default::default()
                });
                cx.run_until_parked();
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.run_until_parked();
            }
        }
    };
    let before = place("context/used", desk.cx).unwrap();
    let parts = drew(&mut desk, &mut scrolls(11.));
    assert!(place("context/used", desk.cx).unwrap().top() < before.top() - px(40.));
    assert!(parts.iter().all(|drew| *drew <= 1), "{parts:?}");
}

/// Compacting shows what stays and what goes first, and is done only then.
#[gpui_kit::test]
fn compacting_shows_what_it_leaves_before_it_is_done(cx: &mut TestAppContext) {
    let mut desk = open_grown(cx);
    desk.click("context/before");
    desk.click("compact-now");
    // Of what there is now, whichever reply was lit.
    assert_eq!(desk.at().1, None);
    for text in [
        "Stays",
        "about 66K",
        "Goes",
        "204K",
        "A summary",
        "was 240K",
    ] {
        desk.is_seen(text);
    }
    // Not the skill, which comes along by itself.
    desk.is_seen("wind, tides, harbours, other/CLAUDE.md are read again when needed.");
    desk.is_told("what compacting leaves");
    assert!(desk.staged.asked("send_message").is_empty() && !desk.is_shown("compact-now"));
    desk.click("compact/cancel");
    assert!(desk.staged.asked("send_message").is_empty() && desk.is_shown("compact-now"));
    // Whoever looks at another tab meanwhile comes back to the chat as it is.
    desk.click("compact-now");
    desk.click("tab/Work");
    desk.click("tab/Context");
    assert!(desk.is_shown("compact-now") && !desk.is_shown("compact/do"));
    // So does whoever is led to a reply or to what one used, also to the last, which nothing names there.
    let is_as_it_is =
        |desk: &mut Desk| desk.is_shown("compact-now") && !desk.is_shown("compact/do");
    for at in [lit("one"), lit("three"), None] {
        desk.click("compact-now");
        assert!(desk.is_shown("compact/do"));
        desk.cx
            .update(|_, cx| crate::frame::show_in_panel(Tab::Context, at.clone(), cx));
        settle(desk.cx);
        assert!(is_as_it_is(&mut desk), "{at:?}");
    }
    desk.click("compact-now");
    leads_to(&mut desk, memory("two", "wind"));
    desk.is_seen("Reply 2");
    desk.click("opened/close");
    assert!(is_as_it_is(&mut desk));
    desk.click("compact-now");
    desk.click("compact/do");
    let asked = desk.staged.asked("send_message");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["ask"]["message"]["blocks"][0]["text"], "/compact");
    assert!(!desk.is_shown("compact/do"));
}

/// What a chat was made of before it was compacted by itself is nothing that another compaction would take, nor what is
/// there now, also where a message sent since was stopped before its agent had it.
#[gpui_kit::test]
fn compacting_twice_tells_nothing_of_what_went_at_first(cx: &mut TestAppContext) {
    let ended = |status: &str, stopped: bool| {
        let mut messages = chat_that_grew();
        let cut = json!({ "id": "c", "revision": 1, "status": status, "trigger": "manual" });
        let more = json!({ "compact": true, "compactions": [cut] });
        let all = messages.as_array_mut().unwrap();
        all.push(reply("four", more));
        if stopped {
            all.push(reply("five", json!({ "status": "cancelled" })));
        }
        messages
    };
    let chats = vec![
        chat("first", "First", ended("complete", false)),
        chat("second", "Second", ended("failed", false)),
        chat("third", "Third", ended("complete", true)),
    ];
    let kept = disk();
    let answers = move |staged: &Staged| {
        staged.answers("manage_memories", answers(kept));
        staged.answers("manage_context_files", move |asked| {
            let one = asked["request"]["one"].as_u64().unwrap() as usize;
            let count = asked["request"]["replies"].as_array().unwrap().len();
            let mut own = record(one.min(2));
            if asked["request"]["conversationId"] != "second" {
                own["replies"][2]["cuts"] = json!([{ "at": 1, "from": 240_000 }]);
            }
            // The fourth asked nothing after that, of which nobody knows what it had.
            for _ in 3..count {
                let none = json!({ "requests": 0, "points": [], "cuts": [] });
                own["replies"].as_array_mut().unwrap().push(none);
            }
            if one > 2 {
                own.as_object_mut().unwrap().remove("one");
            }
            Ok(own)
        });
    };
    let all = workspace(chats, json!({}));
    let mut desk = open_with(all, "first", answers, chats_place(), cx);
    desk.click("tab/Context");
    desk.click("compact-now");
    let tells = |desk: &mut Desk| {
        let sees = desk.sees();
        let any = |text: &str| sees.iter().any(|line| line.contains(text));
        (any("Stays"), any("Reading"))
    };
    assert!(desk.is_shown("compact/do"));
    assert_eq!(tells(&mut desk), (false, false));
    // Nobody knows what is there now by its kinds, though what the reply before left is known.
    let kinds = |desk: &mut Desk| {
        let own = buttons(desk).into_iter();
        own.filter(|line| line.starts_with("Commands"))
            .collect::<Vec<_>>()
    };
    desk.click("compact/cancel");
    assert_eq!(kinds(&mut desk), ["Commands"]);
    assert!(!desk.is_shown("context/picture"));
    desk.click("context/before");
    assert_eq!(kinds(&mut desk), ["Commands, 180K"]);
    assert!(desk.is_shown("context/picture"));
    // One that failed took nothing.
    desk.goes_to("second");
    desk.click("tab/Context");
    desk.click("compact-now");
    assert_eq!(tells(&mut desk), (true, false));
    desk.goes_to("third");
    desk.click("tab/Context");
    desk.click("compact-now");
    assert!(desk.is_shown("compact/do"));
    assert_eq!(tells(&mut desk), (false, false));
    desk.click("compact/cancel");
    assert_eq!(kinds(&mut desk), ["Commands"]);
    // As areas neither, also while it is on its way: whoever comes from a reply before has asked of that alone.
    desk.goes_to("first");
    assert_eq!(desk.at(), (Tab::Context, lit("one")));
    desk.click("context/picture");
    assert!(desk.is_shown("context/area/commands"));
    desk.staged.holds("manage_context_files");
    desk.click("compact-now");
    assert!(desk.is_shown("compact/do") && !desk.is_shown("context/area/commands"));
}

/// What was there by its kinds goes as a chat is compacted, also where the computer that would tell more does not answer.
#[gpui_kit::test]
fn what_was_compacted_away_is_not_shown_while_nobody_answers(cx: &mut TestAppContext) {
    let mut desk = open_grown(cx);
    desk.click("context/picture");
    assert!(desk.is_shown("context/area/commands"));
    desk.staged
        .answers("manage_context_files", |_| Err("It is off.".into()));
    let run = desk.ask("first");
    let compaction = |revision: u64, status: &str| {
        json!({ "kind": "compaction", "compaction": { "id": "c", "revision": revision,
            "status": status, "trigger": "auto" } })
    };
    desk.says(&run, vec![compaction(1, "running")]);
    // Nothing went yet.
    desk.is_seen("Reply 4");
    has(&mut desk, &["Commands, 180K", "wind, Still in its context"]);
    assert!(desk.is_shown("context/area/commands"));
    desk.says(&run, vec![compaction(2, "complete")]);
    has(&mut desk, &["Commands", "wind, Gone from its context"]);
    assert!(!desk.is_shown("context/area/commands") && !desk.is_shown("context/picture"));
    // What the reply before that left is known all the same.
    desk.click("context/before");
    has(&mut desk, &["Commands, 180K"]);
    assert!(desk.is_shown("context/area/commands"));
    // Of one between, which nobody told of, nothing is said that the one before it left.
    desk.ends(&run, "complete");
    let next = desk.ask("first");
    desk.ends(&next, "complete");
    leads_to(&mut desk, At::of("reply", "two"));
    has(&mut desk, &["Commands, 180K"]);
    for name in ["Reply 4", "Reply 5"] {
        desk.click("context/after");
        desk.is_seen(name);
        has(&mut desk, &["Commands"]);
    }
}

/// What was told of a reply before it was compacted is not shown beside what is told of the chat since.
#[gpui_kit::test]
fn what_a_reply_had_before_it_was_compacted_goes_with_that(cx: &mut TestAppContext) {
    let mut desk = open_grown(cx);
    let run = desk.ask("first");
    has(&mut desk, &["Commands, 180K"]);
    desk.click("context/before");
    // Of the reply that runs alone nobody tells in full from now on.
    desk.staged.answers("manage_context_files", |asked| {
        let one = asked["request"]["one"].as_u64().unwrap() as usize;
        let mut own = record(one);
        let after = json!([0.75, 9_000, [30_000, 6_000, 0, 0, 0, 9_000, 1_000]]);
        own["replies"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "requests": 2, "points": [after],
            "cuts": [{ "at": 0.5, "from": 240_000, "to": 46_000 }] }));
        match one {
            3 => Err("It is off.".into()),
            _ => Ok(own),
        }
    });
    let compaction = json!({ "id": "c", "revision": 1, "status": "complete", "trigger": "auto" });
    desk.says(
        &run,
        vec![json!({ "kind": "compaction", "compaction": compaction })],
    );
    desk.cx.executor().advance_clock(Duration::from_secs(2));
    settle(desk.cx);
    has(&mut desk, &["Commands, 180K"]);
    desk.click("context/after");
    desk.is_seen("Reply 4");
    has(&mut desk, &["Commands, 9K"]);
}

/// What compacting would leave is looked at until its reader does something else in the panel of that chat, whatever they
/// do in that of another.
#[gpui_kit::test]
fn a_look_before_compacting_is_of_one_chat(cx: &mut TestAppContext) {
    let mut desk = grown(&["first", "second"], cx);
    desk.click("tab/Context");
    desk.click("compact-now");
    desk.goes_to("second");
    desk.click("tab/Context");
    assert!(desk.is_shown("compact-now") && !desk.is_shown("compact/do"));
    // That one is looked at so as well.
    desk.click("compact-now");
    desk.goes_to("first");
    assert!(desk.is_shown("compact/do"));
    desk.goes_to("second");
    assert!(desk.is_shown("compact/do"));
    desk.click("panel/close");
    desk.goes_to("first");
    assert!(desk.is_shown("compact/do"));
    desk.click("compact/cancel");
    assert!(desk.is_shown("compact-now") && !desk.is_shown("compact/do"));
}

/// It says that it reads only as long as it does, and not until the next question may be asked.
#[gpui_kit::test]
fn nothing_is_read_once_nobody_knows(cx: &mut TestAppContext) {
    let chats = vec![chat("first", "First", chat_that_grew())];
    let all = workspace(chats, json!({}));
    let mut desk = open_with(all, "first", has_files(&disk()), chats_place(), cx);
    leads_to(&mut desk, At::of("reply", "one"));
    desk.click("compact-now");
    desk.is_seen("Reading\u{2026}");
    // As soon as the last answer had its time it is asked, and nobody knows.
    desk.cx
        .executor()
        .advance_clock(Duration::from_millis(1_600));
    settle(desk.cx);
    assert_eq!(desk.staged.asked("manage_context_files").len(), 2);
    assert!(!desk.sees().iter().any(|line| line.contains("Reading")));
    assert!(desk.is_shown("compact/do"));
}

/// Also for whoever came to the tab by one of the replies before, whose own is all that is known by then.
#[gpui_kit::test]
fn compacting_shows_what_it_leaves_from_any_reply(cx: &mut TestAppContext) {
    let mut desk = grown(&["first"], cx);
    leads_to(&mut desk, At::of("reply", "one"));
    assert_eq!(
        desk.asked("manage_context_files")["request"]["one"],
        1,
        "nothing asked of the last one"
    );
    // What it asks next waits a while after each answer: until then it says so.
    desk.click("compact-now");
    desk.is_seen("Reading\u{2026}");
    assert!(desk.staged.asked("send_message").is_empty());
    desk.cx.executor().advance_clock(Duration::from_secs(2));
    settle(desk.cx);
    desk.is_seen("was 240K");
    assert!(desk.is_shown("compact/do") && !desk.is_shown("compact-now"));
}

/// The line of a chat that another takes the place of is let go of, and neither has another size.
#[gpui_kit::test]
fn a_line_is_let_go_of_with_its_chat(cx: &mut TestAppContext) {
    let mut desk = grown(&["first", "second"], cx);
    let size = |desk: &mut Desk| {
        desk.cx
            .update(|_, cx| cx.model().next.read(cx).settings(cx).auto_compact_tokens)
    };
    let (left, none) = (MouseButton::Left, Modifiers::default());
    // The next chat has the same tab, or another one.
    for tab in ["tab/Context", "tab/Work"] {
        desk.goes_to("second");
        desk.click(tab);
        desk.goes_to("first");
        desk.click("tab/Context");
        let line = place("context/limit", desk.cx).unwrap().center();
        let to = |by: f32| line + point(px(0.), px(by));
        desk.cx.simulate_mouse_down(line, left, none);
        desk.cx.simulate_mouse_move(to(-42.), Some(left), none);
        desk.is_seen("Compacts at 567K");
        desk.goes_to("second");
        desk.cx.simulate_mouse_move(to(-60.), Some(left), none);
        desk.cx.simulate_mouse_up(to(-60.), left, none);
        settle(desk.cx);
        assert_eq!(size(&mut desk), None);
        desk.goes_to("first");
        assert_eq!(size(&mut desk), None);
        desk.is_seen("Compacts at 367K");
        // Its picture may stand yet while its reader is on the way to the next.
        desk.cx.simulate_mouse_down(line, left, none);
        desk.cx.simulate_mouse_move(to(-42.), Some(left), none);
        desk.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Chat("second".into()), cx));
        });
        desk.cx.simulate_mouse_up(to(-42.), left, none);
        settle(desk.cx);
        assert_eq!(size(&mut desk), None);
        desk.goes_to("first");
        assert_eq!(size(&mut desk), None);
        // Nor is where it was taken to what a press on it gives the chat that moves it nowhere.
        let line = place("context/limit", desk.cx).unwrap().center();
        desk.cx.simulate_mouse_down(line, left, none);
        desk.cx.simulate_mouse_up(line, left, none);
        settle(desk.cx);
        assert_eq!(size(&mut desk), None);
        desk.is_seen("Compacts at 367K");
    }
}

/// The line it compacts at is dragged, and the chat has the size once it is let go of.
#[gpui_kit::test]
fn the_line_it_compacts_at_is_dragged(cx: &mut TestAppContext) {
    let mut desk = open_grown(cx);
    let size = |desk: &mut Desk| {
        desk.cx
            .update(|_, cx| cx.model().next.read(cx).settings(cx).auto_compact_tokens)
    };
    let line = |desk: &mut Desk| place("context/limit", desk.cx).unwrap().center().y;
    let before = line(&mut desk);
    // A tenth of its height is as much of the window of a million.
    desk.drags("context/limit", [0., -42.]);
    assert_eq!(size(&mut desk), Some(600_000));
    desk.is_seen("Compacts at 567K");
    desk.is_seen("This chat compacts at 567K.");
    assert!(line(&mut desk) < before - px(30.));
    // The pictures share it, and so do the arrows.
    desk.click("context/picture");
    assert!(desk.is_shown("context/limit/flat"));
    desk.drags("context/limit/flat", [-100., 0.]);
    let less = size(&mut desk).unwrap();
    assert!((250_000..450_000).contains(&less), "{less}");
    desk.click("context/picture");
    desk.click("compact/automatic");
    assert_eq!(size(&mut desk), None);
    desk.is_seen("Compacts at 367K");
    assert!(!desk.is_shown("compact/automatic"));
    // Near where its agent does it, it is as if nobody had touched it.
    desk.drags("context/limit", [0., -30.]);
    assert!(size(&mut desk).is_some());
    desk.drags("context/limit", [0., 30.]);
    assert_eq!(size(&mut desk), None);
    // Beside the page of a sub-agent it is its chat's all the same.
    desk.goes(Place::Agent {
        chat: "first".into(),
        id: "anyone".into(),
    });
    desk.drags("context/limit", [0., -42.]);
    desk.goes_to("first");
    assert_eq!(size(&mut desk), Some(600_000));
    // One that a workflow's run started is compacted where that says.
    assert!(desk.is_shown("compact-now") && desk.is_shown("compact/automatic"));
    desk.is_of_a_run("first");
    for act in ["context/limit", "compact-now", "compact/automatic"] {
        assert!(!desk.is_shown(act), "{act}");
    }
    desk.is_seen("Compacts at 567K");
}

/// Prints how long a frame of it takes over a real chat: `REAL_CHAT` names its saved file, and `REAL_HISTORY` what
/// its computer tells of that (`a_real_chat_tells_what_it_held` in the core).
#[gpui_kit::test]
#[ignore = "draws the chat of this computer that REAL_CHAT names"]
fn a_real_chat_is_drawn(cx: &mut TestAppContext) {
    let read = |name: &str| -> Value {
        let path = std::env::var(name).unwrap_or_else(|_| panic!("{name} names nothing"));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    let (mut real, history) = (read("REAL_CHAT"), read("REAL_HISTORY"));
    // As one of the computer that shows it.
    real["location"]["environmentId"] = "here".into();
    real["settings"]["connectionId"] = "own".into();
    for message in real["messages"].as_array_mut().unwrap() {
        if message["settings"].is_object() {
            message["settings"]["connectionId"] = "own".into();
        }
    }
    let id: SharedString = real["id"].as_str().unwrap().to_owned().into();
    let answers = move |staged: &Staged| {
        staged.answers("manage_memories", answers(disk()));
        staged.answers("manage_context_files", move |_| Ok(history.clone()));
    };
    let all = workspace(vec![real], json!({}));
    let mut desk = open_with(all, &id, answers, chats_place(), cx);
    let frames: u32 = std::env::var("FRAMES").map_or(60, |own| own.parse().unwrap());
    let took = |desk: &mut Desk, what: &str, does: &dyn Fn(f32, &mut VisualTestContext)| {
        let began = std::time::Instant::now();
        for at in 0..frames {
            does((at % 60) as f32 / 60., desk.cx);
            desk.cx.update(|window, cx| window.simulate_next_frame(cx));
            desk.cx.run_until_parked();
        }
        println!("{what}: {:?} a frame", began.elapsed() / frames);
    };
    // Those before it, which a panel so narrow shows beside it.
    for tab in ["Work", "Changes", "Context"] {
        desk.click(&format!("tab/{tab}"));
        settle(desk.cx);
        took(&mut desk, &format!("all of {tab}"), &|_, cx| {
            cx.update(|window, _| window.refresh())
        });
    }
    let asks = |desk: &mut Desk, what: &str, does: &dyn Fn(&mut App)| {
        let began = std::time::Instant::now();
        for _ in 0..200 {
            desk.cx.update(|_, cx| does(cx));
        }
        println!("{what}: {:?} each time", began.elapsed() / 200);
    };
    asks(&mut desk, "how full it is", &|cx| {
        let shown = crate::usage::panel::Shown::now(cx).expect("a chat shows");
        std::hint::black_box(shown.fill(cx));
    });
    asks(&mut desk, "what it used", &|cx| {
        let chat = panels::whole(&id, cx).expect("the chat is held");
        std::hint::black_box(crate::work::known::along(&chat, cx));
    });
    let plot = place("context/plot", desk.cx).unwrap();
    took(&mut desk, "the pointer over the picture", &|at, cx| {
        let on = plot.origin + point(plot.size.width * at, px(90.));
        cx.simulate_mouse_move(on, None, Modifiers::default());
    });
    took(&mut desk, "scrolled", &|_, cx| {
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: plot.origin + point(px(-6.), px(300.)),
            delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-7.))),
            ..Default::default()
        });
    });
}

/// Of a chat whose record is gone the sizes its replies saved tell how full it was, without the kinds.
#[gpui_kit::test]
fn without_a_record_its_replies_tell_how_full_it_was(cx: &mut TestAppContext) {
    let chats = vec![chat("first", "First", chat_that_grew())];
    let kept = disk();
    let answers = move |staged: &Staged| {
        staged.answers("manage_memories", answers(kept));
        staged.answers("manage_context_files", |_| Ok(Value::Null));
    };
    let all = workspace(chats, json!({}));
    let mut desk = open_with(all, "first", answers, chats_place(), cx);
    desk.click("tab/Context");
    desk.is_seen("240K");
    assert!(desk.is_shown("context/plot") && !desk.is_shown("context/kind/commands"));
    desk.is_told("a context nobody recorded");
    let plot = place("context/plot", desk.cx).unwrap();
    let on = plot.origin + point(plot.size.width * 0.99, px(100.));
    desk.cx.simulate_mouse_move(on, None, Modifiers::default());
    settle(desk.cx);
    assert!(!desk.sees().iter().any(|line| line.contains("Conversation")));
    // Nobody knows what would go, and it is asked all the same.
    desk.click("compact-now");
    assert!(!desk.is_shown("compact-now") && desk.staged.asked("send_message").is_empty());
    let sees = desk.sees();
    assert!(
        !sees
            .iter()
            .any(|line| line.contains("Stays") || line.contains("Reading"))
    );
    desk.click("compact/do");
    assert_eq!(desk.staged.asked("send_message").len(), 1);
}

/// A first answer that takes its time leaves the picture empty for a moment, and then to what was saved. One
/// that fails says why.
#[gpui_kit::test]
fn a_first_answer_may_take_its_time(cx: &mut TestAppContext) {
    let chats = vec![chat("first", "First", chat_that_grew())];
    let kept = disk();
    let answers = move |staged: &Staged| {
        staged.answers("manage_memories", answers(kept));
        staged.holds("manage_context_files");
    };
    let all = workspace(chats, json!({}));
    let mut desk = open_with(all, "first", answers, chats_place(), cx);
    // The kinds have their place at once: what each takes is on its way.
    desk.cx
        .update(|_, cx| crate::frame::show_in_panel(Tab::Context, None, cx));
    assert!(desk.is_shown("context/plot") && desk.is_shown("context/kind/commands"));
    settle(desk.cx);
    assert!(desk.is_shown("context/plot") && !desk.is_shown("context/kind/commands"));
    // The pointer is on its end, where what its replies saved is told.
    let plot = place("context/plot", desk.cx).unwrap();
    let on = plot.origin + point(plot.size.width * 0.99, px(100.));
    desk.cx.simulate_mouse_move(on, None, Modifiers::default());
    settle(desk.cx);
    let told = desk.sees().into_iter();
    let told = told.filter(|line| line.contains("240K")).count();
    assert!(
        told > 1,
        "beside how full it is it is told of the last reply"
    );
    desk.staged.release(
        "manage_context_files",
        Err("The connection was lost.".into()),
    );
    settle(desk.cx);
    desk.is_seen("The connection was lost.");
    assert!(desk.is_shown("context/plot"));
    // It is asked again after a while, without anything new in the chat.
    desk.staged
        .answers("manage_context_files", |_| Ok(record(2)));
    desk.cx.executor().advance_clock(Duration::from_secs(17));
    settle(desk.cx);
    assert!(desk.is_shown("context/kind/commands"));
    assert!(
        !desk
            .sees()
            .iter()
            .any(|line| line.contains("connection was lost"))
    );
}
