use super::*;
use serde_json::{Value, json};

const FOLDER: &str = "C:\\work\\app";
/// The memories of a chat in that folder, as its account has them.
const KEPT: &str = "C:\\Users\\me\\.claude\\projects\\C--work-app\\memory";

fn with(mut fields: Value, more: Value) -> Value {
    let more = more.as_object().cloned().unwrap_or_default();
    fields.as_object_mut().unwrap().extend(more);
    fields
}

fn call(id: &str, start: u64, more: Value) -> Value {
    let tool = json!({ "id": id, "revision": 1, "category": "tool", "name": "Tool",
        "status": "complete", "startMs": start });
    json!({ "type": "activity", "text": "", "tool": with(tool, more) })
}

fn ran(id: &str, start: u64, command: &str) -> Value {
    let run = json!({ "name": "Run command", "operation": "command", "commandRun": true,
        "command": command, "shell": "bash" });
    call(id, start, run)
}

fn read(id: &str, start: u64, path: &str) -> Value {
    let read = json!({ "name": "Read", "operation": "read", "path": path });
    call(id, start, read)
}

fn patch(path: &str, kind: &str, lines: [&str; 2]) -> Value {
    let [less, more] = lines;
    let old = u64::from(!less.is_empty());
    let mut lines = vec![];
    if !less.is_empty() {
        lines.push(format!("-{less}"));
    }
    lines.push(format!("+{more}"));
    json!({ "path": path, "kind": kind, "hunks": [{ "oldStart": old, "oldLines": old,
        "newStart": 1, "newLines": 1, "lines": lines }] })
}

fn reply(provider: &str, blocks: Vec<Value>, more: Value) -> Message {
    let reply = json!({ "id": "reply", "role": "assistant", "status": "complete", "runId": "run",
        "createdAt": "2026-12-27T10:00:00.000Z", "blocks": blocks,
        "settings": { "provider": provider, "model": "x", "reasoning": "", "instructions": "" } });
    serde_json::from_value(with(reply, more)).unwrap()
}

fn within(root: Option<&str>) -> Place {
    Place {
        folder: Some(FOLDER.into()),
        root: root.map(|root| root.to_owned().into()),
    }
}

fn known(message: &Message) -> Known {
    Known::of(message, &within(None), || {
        given_to(std::slice::from_ref(message), 0)
    })
}

fn names(memories: &[Memory]) -> Vec<&str> {
    memories.iter().map(|own| own.name.as_ref()).collect()
}

fn memory(given: Value, wrote: Value) -> Value {
    json!({ "memory": { "version": 1, "revision": 1, "runId": "run", "given": given, "wrote": wrote } })
}

#[test]
fn a_skill_counts_once_however_it_was_used() {
    let skill = |name: &str| json!({ "category": "skill", "name": format!("Skill: {name}") });
    let file = |path: &str| json!({ "category": "skill", "name": "Read skill file", "operation": "read", "path": path });
    let blocks = vec![
        call("a", 6_000, skill("tools:draw")),
        call("b", 7_000, file("C:\\skills\\draw\\SKILL.md")),
        call("c", 8_000, file("/skills/review/SKILL.md")),
        call("d", 9_000, skill("review")),
        // Two plugins may each have one of that name.
        call("h", 9_200, skill("other:draw")),
        call(
            "e",
            9_500,
            with(skill("gone"), json!({ "status": "error" })),
        ),
        call(
            "f",
            9_900,
            json!({ "category": "skill", "name": "Load skill" }),
        ),
    ];
    let mut more = memory(json!([]), json!([]));
    more["memory"]["named"] = json!([{ "name": "asked", "path": "/skills/asked/SKILL.md" }]);
    let known = known(&reply("claude", blocks, more));
    let told: Vec<_> = known
        .skills
        .iter()
        .map(|own| (own.name.as_ref(), own.path.as_deref(), own.at))
        .collect();
    assert_eq!(
        told,
        [
            ("asked", Some("/skills/asked/SKILL.md"), None),
            (
                "tools:draw",
                Some("C:\\skills\\draw\\SKILL.md"),
                Some(6_000)
            ),
            ("review", Some("/skills/review/SKILL.md"), Some(8_000)),
            ("other:draw", None, Some(9_200)),
        ]
    );
    assert!(known.is_named() && known.read.is_empty());
}

#[test]
fn the_memories_it_opened() {
    let bash = KEPT.replace("C:", "/c").replace('\\', "/");
    let blocks = vec![
        read("a", 100, &format!("{KEPT}\\MEMORY.md")),
        ran(
            "b",
            200,
            &format!("cat \"{bash}/one.md\" && sed -n 1,20p \"{bash}/two.md\""),
        ),
        // The same by another of its names, a file that is no memory, and what only a shell can name.
        read("c", 300, &format!("{KEPT}\\one.md")),
        read("d", 400, "C:\\work\\app\\README.md"),
        ran("e", 500, &format!("cat \"{bash}\"/*.md")),
        ran("f", 600, &format!("grep -rn word \"{bash}\"")),
        // One that was not there, alone and beside others: which of these were nobody can tell.
        with_status(read("g", 700, &format!("{KEPT}\\gone.md")), "error"),
        with_status(
            ran(
                "h",
                800,
                &format!("cat \"{bash}/three.md\" \"{bash}/four.md\""),
            ),
            "error",
        ),
    ];
    let claude = known(&reply("claude", blocks.clone(), json!({})));
    assert_eq!(names(&claude.read), ["one", "two"]);
    assert_eq!(claude.read[0].at, Some(200));
    assert!(!claude.is_named() && !claude.is_empty());
    // Codex looks its list up itself.
    let codex = known(&reply("codex", blocks, json!({})));
    assert_eq!(names(&codex.read), ["MEMORY.md", "one", "two"]);
}

#[test]
fn all_that_the_replies_of_a_chat_knew() {
    let by = |id: &str, account: &str, blocks: Vec<Value>| {
        let mut own = reply("claude", blocks, json!({ "id": id }));
        own.settings.as_mut().unwrap().connection_id = Some(account.to_owned().into());
        own
    };
    let skill = |id: &str, name: &str| {
        let more = json!({ "category": "skill", "name": format!("Skill: {name}") });
        call(id, 1, more)
    };
    let first = by(
        "first",
        "windows",
        vec![skill("a", "draw"), read("b", 2, &format!("{KEPT}\\one.md"))],
    );
    let last = by(
        "last",
        "wsl",
        vec![
            skill("a", "tools:draw"),
            read("b", 2, &format!("{KEPT}\\one.md")),
            read("c", 3, &format!("{KEPT}\\two.md")),
        ],
    );
    let along = |replies: &[&Message], roots: &[Option<&str>]| {
        let known = replies.iter().zip(roots);
        let known = known.map(|(own, root)| Known::of(own, &within(*root), Vec::new));
        let known: Vec<Known> = known.collect();
        let all = replies.iter().zip(&known).zip(roots);
        Along::of(all.map(|((message, known), root)| along::Reply {
            message,
            known,
            place: within(*root),
        }))
    };
    let all = along(&[&first, &last], &[None, None]);
    assert_eq!(all.replies, ["first", "last"]);
    let told = all.things.iter().map(|own| {
        let account = own.account.as_deref().unwrap_or_default();
        let marks = own.marks.iter().map(|mark| (mark.reply, mark.moment.at));
        let marks: Vec<_> = marks.collect();
        (
            own.kind,
            own.name.as_ref(),
            own.reply.as_ref(),
            account,
            marks,
        )
    });
    // Each by its fullest name, with the last reply that used it and the account that ran that.
    assert_eq!(
        told.collect::<Vec<_>>(),
        [
            (
                Kind::Skill,
                "tools:draw",
                "last",
                "wsl",
                vec![(0, Some(1)), (1, Some(1))]
            ),
            (
                Kind::Memory,
                "one",
                "last",
                "wsl",
                vec![(0, Some(2)), (1, Some(2))]
            ),
            (Kind::Memory, "two", "last", "wsl", vec![(1, Some(3))]),
        ]
    );

    // Two accounts that keep to themselves each have one of that name.
    let alone = along(&[&first, &last], &[Some("b"), Some("a")]);
    let memories = alone.things.iter().filter(|own| own.kind == Kind::Memory);
    let marks: Vec<_> = memories.map(|own| own.marks.len()).collect();
    assert_eq!(marks, [1, 1, 1]);
    // A skill is one by whichever of its names it is told, unless two plugins have one of that name.
    let both = |id: &str, names: &[&str]| {
        let blocks = names.iter().enumerate();
        let blocks = blocks.map(|(at, name)| skill(&format!("s{at}"), name));
        by(id, "own", blocks.collect())
    };
    let (last, first) = (
        both("last", &["draw"]),
        both("first", &["a:draw", "b:draw"]),
    );
    let all = along(&[&first, &last], &[None, None]);
    let skills = all
        .things
        .iter()
        .map(|own| (own.name.as_ref(), own.marks.len()));
    assert_eq!(skills.collect::<Vec<_>>(), [("a:draw", 2), ("b:draw", 1)]);
}

/// A reply that used these skills, each by its name and its file.
fn uses(skills: &[(&str, &str)]) -> Message {
    let blocks = skills.iter().enumerate().map(|(at, (name, path))| {
        let own = json!({ "category": "skill", "name": format!("Skill: {name}"), "path": path });
        call(&format!("s{at}"), at as u64, own)
    });
    reply("claude", blocks.collect(), json!({}))
}

/// Every order of these.
fn orders<T: Clone>(all: &[T]) -> Vec<Vec<T>> {
    let each = (0..all.len()).flat_map(|at| {
        let mut rest = all.to_vec();
        let own = rest.remove(at);
        let rest = orders(&rest).into_iter();
        rest.map(move |rest| [vec![own.clone()], rest].concat())
    });
    if all.is_empty() {
        vec![vec![]]
    } else {
        each.collect()
    }
}

/// Two plugins may each have a skill of one name. Whichever way their replies call them, in whichever order, each is what
/// it is, also as its plugin came to another version.
#[test]
fn skills_of_one_name_are_told_apart() {
    let path = |of: &str| {
        format!("C:\\Users\\me\\.claude\\plugins\\cache\\market\\{of}\\skills\\draw\\SKILL.md")
    };
    let all = [
        ("alpha:draw", path("alpha\\1.0"), "alpha"),
        ("beta:draw", path("beta\\2.1"), "beta"),
        ("draw", path("alpha\\1.1"), "alpha"),
        ("draw", path("beta\\2.1"), "beta"),
    ];
    let orders = [orders(&all), orders(&all[2..])].concat();
    for order in orders {
        let messages: Vec<Message> = order
            .iter()
            .map(|(name, path, _)| uses(&[(name, path)]))
            .collect();
        let all = along(&messages);
        let told = order
            .iter()
            .map(|(name, path, _)| (*name, path))
            .collect::<Vec<_>>();
        assert_eq!(all.things.len(), 2, "{told:?}");
        assert_ne!(all.things[0].key, all.things[1].key, "{told:?}");
        for (reply, (name, path, plugin)) in order.iter().enumerate() {
            // By what its reply calls it, and by its file, whichever reply is asked.
            let (thing, file) = all.skill(Some(reply), name).unwrap();
            assert_eq!(
                (&*thing.name, file.unwrap().as_ref()),
                (&*format!("{plugin}:draw"), &**path),
                "{told:?}"
            );
            assert_eq!(all.skill(Some(reply), path).unwrap().0, thing);
            let mut of = order.iter().map(|(.., own)| own == plugin);
            let marks: Vec<usize> = thing.marks.iter().map(|own| own.reply).collect();
            let wants: Vec<usize> = (0..order.len()).filter(|_| of.next().unwrap()).collect();
            assert_eq!(marks, wants, "{told:?}");
            // In a reply that used the other alone it has the file it had last.
            let other = order.iter().position(|(.., own)| own != plugin).unwrap();
            assert_eq!(all.skill(Some(other), path).unwrap(), (thing, None));
        }
        // One reply may use all of them.
        let one: Vec<(&str, &str)> = order
            .iter()
            .map(|(name, path, _)| (*name, path.as_str()))
            .collect();
        assert_eq!(known(&uses(&one)).skills.len(), 2, "{told:?}");
    }
}

/// What a plugin is called is not told by a folder that is called alike, and what an agent keeps for its user and for a
/// project are two. What accounts share is one.
#[test]
fn a_skill_is_whose_it_lies_with() {
    let names = |skills: &[(&str, &str)]| {
        let all: Vec<Message> = skills.iter().map(|own| uses(&[*own])).collect();
        let all = along(&all).things.into_iter();
        all.map(|own| own.name.to_string()).collect::<Vec<_>>()
    };
    let project = "C:\\work\\app\\.claude\\skills\\review\\SKILL.md";
    let plugin = "C:\\Users\\me\\.claude\\plugins\\cache\\m\\review\\1.0\\skills\\review\\SKILL.md";
    let own = "C:\\Users\\me\\.claude\\skills\\review\\SKILL.md";
    let account =
        "C:\\Users\\me\\AppData\\Local\\app\\profiles\\claude\\a1b2\\skills\\review\\SKILL.md";
    assert_eq!(
        names(&[("review:review", plugin), ("review", project)]),
        ["review:review", "app:review"]
    );
    assert_eq!(
        names(&[("review", project), ("review", plugin)]),
        ["app:review", "review:review"]
    );
    assert_eq!(
        names(&[("review", own), ("review", project)]),
        ["review", "app:review"]
    );
    assert_eq!(names(&[("review", own), ("review", account)]), ["review"]);
    // One whose file calls itself otherwise is one by that file.
    assert_eq!(
        names(&[("look-again", own), ("review", own)]),
        ["look-again"]
    );
}

/// Of two accounts that keep to themselves each has skills of its own, and means those by their names. A project's are the
/// same for both.
#[test]
fn an_account_that_keeps_to_itself_has_its_own_skills() {
    let of = |account: &str| {
        format!(
            "C:\\Users\\me\\AppData\\Local\\app\\profiles\\claude\\{account}\\skills\\review\\SKILL.md"
        )
    };
    let (one, other) = (of("a1"), of("b2"));
    let project = "C:\\work\\app\\.claude\\skills\\deploy\\SKILL.md";
    let by_name = |name: &str| {
        let own = json!({ "category": "skill", "name": format!("Skill: {name}") });
        reply("claude", vec![call("n", 1, own)], json!({}))
    };
    let messages = [
        ("a", uses(&[("review", &one), ("deploy", project)])),
        ("b", uses(&[("review", &other)])),
        ("a", by_name("review")),
        ("b", by_name("review")),
        ("b", by_name("deploy")),
    ];
    let known = messages
        .iter()
        .map(|(root, own)| Known::of(own, &within(Some(root)), Vec::new));
    let known: Vec<Known> = known.collect();
    let all = Along::of(
        messages
            .iter()
            .zip(&known)
            .map(|((root, message), known)| along::Reply {
                message,
                known,
                place: within(Some(root)),
            }),
    );
    let told = all.things.iter().map(|own| {
        let marks: Vec<usize> = own.marks.iter().map(|own| own.reply).collect();
        (own.path.as_deref().unwrap(), marks)
    });
    let wants = [
        (&*one, vec![0, 2]),
        (project, vec![0, 4]),
        (&*other, vec![1, 3]),
    ];
    assert_eq!(told.collect::<Vec<_>>(), wants);
    for (reply, path) in [(2, &one), (3, &other)] {
        let own = all.skill(Some(reply), "review").unwrap().0;
        assert_eq!(own.path.as_deref(), Some(&**path));
    }
}

/// What two such accounts call alike before anybody named a file is two, and so is a plugin each has a version of.
#[test]
fn a_name_alone_is_the_accounts_own() {
    let of = |account: &str, rest: &str| {
        format!("C:\\Users\\me\\app\\profiles\\claude\\{account}\\{rest}\\SKILL.md")
    };
    let own = of("b2", "skills\\review");
    let plugin = |account: &str, version: &str| {
        of(
            account,
            &format!("plugins\\cache\\m\\alpha\\{version}\\skills\\draw"),
        )
    };
    let (old, new) = (plugin("a1", "1.0"), plugin("b2", "2.0"));
    let by_name = |name: &str| {
        let own = json!({ "category": "skill", "name": format!("Skill: {name}") });
        reply("claude", vec![call("n", 1, own)], json!({}))
    };
    let messages = [
        ("a", by_name("review")),
        ("b", by_name("review")),
        ("b", uses(&[("review", &own)])),
        ("a", uses(&[("alpha:draw", &old)])),
        ("b", uses(&[("alpha:draw", &new)])),
        ("a", by_name("alpha:draw")),
    ];
    let known = messages
        .iter()
        .map(|(root, own)| Known::of(own, &within(Some(root)), Vec::new));
    let known: Vec<Known> = known.collect();
    let all = Along::of(
        messages
            .iter()
            .zip(&known)
            .map(|((root, message), known)| along::Reply {
                message,
                known,
                place: within(Some(root)),
            }),
    );
    let told = all.things.iter().map(|own| {
        let marks: Vec<usize> = own.marks.iter().map(|own| own.reply).collect();
        (own.named(), own.path.as_deref(), marks)
    });
    let wants = [
        ("a/review", None, vec![0]),
        (&*own, Some(&*own), vec![1, 2]),
        (&*old, Some(&*old), vec![3, 5]),
        (&*new, Some(&*new), vec![4]),
    ];
    assert_eq!(told.collect::<Vec<_>>(), wants);
    // A card opens what it shows, whichever account's reply is lit.
    for (lit, thing) in [(1, 0), (0, 1), (5, 3), (4, 2)] {
        let open = &all.things[thing];
        assert_eq!(all.skill(Some(lit), open.named()).unwrap().0, open);
    }
}

/// Nor does it mean what lies in the project before that, though another account that keeps to itself read it there first.
#[test]
fn a_name_alone_is_the_accounts_own_before_the_projects() {
    let project = "C:\\work\\app\\.claude\\skills\\review\\SKILL.md";
    let own = "C:\\Users\\me\\app\\profiles\\claude\\a1\\skills\\review\\SKILL.md";
    let by_name = json!({ "category": "skill", "name": "Skill: review" });
    let messages = [
        ("b", uses(&[("review", project)])),
        ("a", uses(&[("review", own)])),
        ("a", reply("claude", vec![call("n", 1, by_name)], json!({}))),
    ];
    let known = messages
        .iter()
        .map(|(root, own)| Known::of(own, &within(Some(root)), Vec::new));
    let known: Vec<Known> = known.collect();
    let all = Along::of(
        messages
            .iter()
            .zip(&known)
            .map(|((root, message), known)| along::Reply {
                message,
                known,
                place: within(Some(root)),
            }),
    );
    assert_eq!(
        all.skill(Some(2), "a/review").unwrap().0.path.as_deref(),
        Some(own)
    );
}

/// A name with no plugin before it means what is called so rather than a plugin's, and what a record names a file of is that
/// one's, whichever version it was of.
#[test]
fn a_plain_name_is_no_plugins_where_another_is_called_so() {
    let plugin = |of: &str| format!("C:\\plugins\\{of}\\skills\\draw\\SKILL.md");
    let (alpha, beta, newer) = (
        plugin("alpha\\1.0"),
        plugin("beta\\1.0"),
        plugin("beta\\1.1"),
    );
    let project = "C:\\work\\app\\.claude\\skills\\draw\\SKILL.md";
    let by_name = json!({ "category": "skill", "name": "Skill: draw" });
    let all = along(&[
        uses(&[("alpha:draw", &alpha)]),
        uses(&[("draw", project)]),
        reply("claude", vec![call("n", 1, by_name)], json!({})),
    ]);
    assert_eq!(
        all.skill(Some(2), "draw").unwrap().0.path.as_deref(),
        Some(project)
    );
    let all = along(&[
        uses(&[("draw", &alpha), ("draw", &beta)]),
        uses(&[("draw", &newer)]),
    ]);
    let guide = beta.replace("SKILL.md", "references\\guide.md");
    for path in [&beta, &newer, &guide] {
        assert_eq!(
            all.skill_at(path).unwrap().path.as_deref(),
            Some(&*newer),
            "{path}"
        );
    }
    assert!(
        all.skill_at("C:\\plugins\\gamma\\1.0\\skills\\draw\\SKILL.md")
            .is_none()
    );
    // Two agents may each keep one of that name for one project.
    let both = [".claude", ".agents"].map(|of| project.replace(".claude", of));
    let names = names_of(
        known(&uses(&[("draw", &both[0]), ("draw", &both[1])]))
            .skills
            .iter(),
    );
    assert_eq!(names, [".claude:draw", ".agents:draw"]);
}

/// What is open stays what it is though its reply, which runs, calls another by the name it had.
#[test]
fn a_skill_is_known_by_its_file_whatever_it_is_called_later() {
    let path = |of: &str| format!("C:\\plugins\\{of}\\skills\\draw\\SKILL.md");
    let (alpha, beta) = (path("alpha"), path("beta"));
    let mut own = vec![("draw", &*alpha), ("draw", &*beta)];
    let all = along(&[uses(&own)]);
    let open = all.things[0].path.clone().unwrap();
    own.push(("alpha:draw", &*alpha));
    let all = along(&[uses(&own)]);
    let (thing, _) = all.skill(Some(0), &open).unwrap();
    assert_eq!(
        (&*thing.name, &**thing.path.as_ref().unwrap()),
        ("alpha:draw", &*alpha)
    );
    let names = names_of(known(&uses(&own)).skills.iter());
    assert_eq!(names, ["alpha:draw", "beta:draw"]);
}

/// The messages of a chat, as the tab Context has them.
fn along(messages: &[Message]) -> Along {
    let known = messages.iter().map(known);
    let known: Vec<Known> = known.collect();
    let all = messages.iter().zip(&known);
    Along::of(all.map(|(message, known)| along::Reply {
        message,
        known,
        place: within(None),
    }))
}

#[test]
fn each_time_something_was_looked_up_is_told_and_whose_context_has_it() {
    let one = format!("{KEPT}\\one.md");
    let aside = with(read("c", 300, &one), json!({}));
    let mut aside = aside;
    aside["tool"]["parentId"] = "task".into();
    let edits = json!({ "fileChanges": { "revision": 1, "edits": [
        { "id": "d", "files": [patch(&format!("{KEPT}\\two.md"), "modified", ["1", "2"])] },
        { "id": "e", "files": [patch(&format!("{KEPT}\\two.md"), "modified", ["3", "4"])] },
    ] } });
    let blocks = vec![
        read("a", 100, &one),
        read("b", 200, &format!("{KEPT}\\two.md")),
        aside,
        call("d", 400, json!({ "operation": "edit" })),
        call("e", 500, json!({ "operation": "edit" })),
        // Its file, read by the call that loads it.
        call(
            "f",
            600,
            json!({ "category": "skill", "name": "Skill: draw", "path": "/s/draw/SKILL.md" }),
        ),
        ran("g", 700, "cat /s/draw/SKILL.md"),
    ];
    let all = along(&[reply("claude", blocks, edits)]);
    let told = all.things.iter().map(|own| {
        let marks = own.marks.iter();
        let marks = marks.map(|own| (own.how, own.moment.at.unwrap(), own.moment.aside));
        (own.name.as_ref(), marks.collect::<Vec<_>>())
    });
    assert_eq!(
        told.collect::<Vec<_>>(),
        [
            (
                "draw",
                vec![(How::Used, 600, false), (How::Used, 700, false)]
            ),
            (
                "two",
                vec![
                    (How::Read, 200, false),
                    (How::Wrote, 400, false),
                    (How::Wrote, 500, false)
                ]
            ),
            ("one", vec![(How::Read, 100, false), (How::Read, 300, true)]),
        ]
    );
}

#[test]
fn what_a_model_had_by_itself_is_told_from_which_reply_to_which() {
    let given = |files: Value| {
        let mut own = reply("claude", vec![], memory(files, json!([])));
        own.id = "r".into();
        own
    };
    let base = json!({ "path": format!("{FOLDER}\\CLAUDE.md"), "tokens": 9 });
    let rule =
        json!({ "path": format!("{FOLDER}\\.claude\\rules\\work.md"), "by": "a.rs", "at": 70 });
    let first = given(json!([base]));
    let second = given(json!([rule]));
    let quiet = given(json!([]));
    let mut compacted = given(json!([base]));
    compacted.compactions = serde_json::from_value(json!([{ "id": "k", "revision": 2,
        "status": "complete", "trigger": "auto" }]))
    .unwrap();
    // One that only compacted the chat is none of its replies, and still takes what came by the way.
    let mut alone = compacted.clone();
    alone.compact = true;
    let all = along(&[
        first.clone(),
        second.clone(),
        quiet.clone(),
        compacted,
        second,
        alone,
        quiet,
    ]);
    assert_eq!(all.replies.len(), 6);
    let told = all.things.iter().map(|own| {
        let had = own.had.iter().map(|own| (own.from, own.at, own.to));
        (own.kind, own.name.as_ref(), had.collect::<Vec<_>>())
    });
    assert_eq!(
        told.collect::<Vec<_>>(),
        [
            (Kind::Told, "CLAUDE.md", vec![(0, None, 5)]),
            (Kind::Told, "work", vec![(1, Some(70), 2), (4, Some(70), 4)]),
        ]
    );
    assert_eq!(all.things[0].tokens, Some(9));
}

#[test]
fn a_command_reads_the_files_of_skills() {
    let blocks = vec![
        ran(
            "a",
            10,
            "cat .claude/skills/draw/SKILL.md ~/.codex/skills/build/SKILL.md",
        ),
        ran("b", 20, "ls .claude/skills/other"),
        ran("d", 25, "cat .claude/skills/*/SKILL.md"),
        with_status(ran("c", 30, "cat .claude/skills/gone/SKILL.md"), "error"),
    ];
    let known = known(&reply("claude", blocks, json!({})));
    let told = known.skills.iter();
    let told: Vec<_> = told
        .map(|own| (own.name.as_ref(), own.path.as_deref().unwrap(), own.at))
        .collect();
    assert_eq!(
        told,
        [
            (
                "draw",
                "C:\\work\\app/.claude/skills/draw/SKILL.md",
                Some(10)
            ),
            ("build", "~/.codex/skills/build/SKILL.md", Some(10)),
        ]
    );
    // They are no memories.
    assert!(known.read.is_empty());
}

#[test]
fn a_file_is_one_by_whichever_of_its_names() {
    let place = within(None);
    for alike in [
        [
            "~/.codex/memories/a.md",
            "$HOME/.codex/memories/a.md",
            "C:\\Users\\me\\.codex\\memories\\A.md",
        ],
        [
            ".claude/agent-memory/reviewer/a.md",
            "./.claude/agent-memory/reviewer/a.md",
            "C:\\work\\app\\.claude\\agent-memory\\reviewer\\a.md",
        ],
        [
            "~/.claude/CLAUDE.md",
            "c:/users/me/.claude/claude.md",
            "C:\\Users\\me\\.claude\\CLAUDE.md",
        ],
    ] {
        let keys = alike.map(|path| place.key(path));
        assert!(keys.iter().all(|key| *key == keys[0]), "{keys:?}");
    }
    // What a sub-agent keeps in the project is there for every account, and what Claude keeps of one not.
    let [one, other] = ["a", "b"].map(|root| within(Some(root)));
    let project = "C:\\work\\app\\.claude\\agent-memory\\reviewer\\a.md";
    assert_eq!(one.key(project), other.key(project));
    let kept = format!("{KEPT}\\a.md");
    assert_ne!(one.key(&kept), other.key(&kept));
}

#[test]
fn what_it_wrote_lies_in_the_chats_folder() {
    let edits = json!({ "fileChanges": { "revision": 1, "edits": [{ "id": "a", "files": [
        patch("CLAUDE.md", "modified", ["1", "2"]),
        patch(".claude/agent-memory/reviewer/note.md", "added", ["", "x"]),
    ] }] } });
    let known = known(&reply("claude", vec![], edits));
    let paths = known.wrote.iter().map(|own| own.memory.path.as_ref());
    let whole = ["CLAUDE.md", ".claude/agent-memory/reviewer/note.md"];
    let whole = whole.map(|path| format!("{FOLDER}/{path}"));
    assert_eq!(paths.collect::<Vec<_>>(), whole);
}

fn with_status(mut block: Value, status: &str) -> Value {
    block["tool"]["status"] = status.into();
    block
}

#[test]
fn instructions_count_only_where_its_model_did_not_have_them() {
    let blocks = vec![
        ran("a", 1, "cat CLAUDE.md && cat docs/CLAUDE.md"),
        read("b", 2, "D:\\other\\CLAUDE.md"),
        read("c", 3, "C:\\Users\\me\\.claude\\CLAUDE.md"),
        read("d", 4, "C:\\work\\app\\.claude\\rules\\a.md"),
    ];
    // Of an older reply nobody knows what it had, but Claude Code gives it those of its folder and above.
    let older = known(&reply("claude", blocks.clone(), json!({})));
    assert_eq!(names(&older.read), ["docs/CLAUDE.md", "other/CLAUDE.md"]);
    assert_eq!(older.read[0].path, "C:\\work\\app/docs/CLAUDE.md");
    let codex = known(&reply("codex", blocks.clone(), json!({})));
    assert_eq!(codex.read.len(), 4);
    let had = json!([{ "path": "C:\\work\\app\\CLAUDE.md" }, { "path": "D:\\other\\CLAUDE.md" }]);
    let told = known(&reply("claude", blocks, memory(had, json!([]))));
    assert_eq!(names(&told.read), ["docs/CLAUDE.md", ".claude/CLAUDE.md"]);
}

#[test]
fn the_memories_it_wrote_by_its_edits_and_its_commands() {
    let bash = KEPT.replace("C:", "/c").replace('\\', "/");
    let edits = json!({ "fileChanges": { "revision": 2, "edits": [
        { "id": "a", "files": [patch(&format!("{KEPT}\\one.md"), "modified", ["1", "2"])] },
        { "id": "b", "files": [patch("C:\\work\\app\\src\\a.rs", "added", ["", "x"])] },
        { "id": "d", "files": [
            patch(&format!("{KEPT}\\one.md"), "modified", ["3", "4"]),
            patch(&format!("{KEPT}\\MEMORY.md"), "modified", ["- a", "- b"]),
        ] },
    ] } });
    let wrote = json!([
        { "id": "c", "at": 3_000, "file": patch(&format!("{bash}/one.md"), "modified", ["2", "3"]) },
        { "id": "e", "at": 5_000, "file": patch(&format!("{bash}/new.md"), "added", ["", "hi"]) },
    ]);
    let blocks = vec![
        read("r", 500, &format!("{KEPT}\\one.md")),
        read("s", 600, &format!("{KEPT}\\seen.md")),
        call("a", 1_000, json!({ "operation": "edit" })),
        call("b", 2_000, json!({ "operation": "edit" })),
        ran("c", 3_000, "node change.mjs"),
        call("d", 4_000, json!({ "operation": "edit" })),
        ran("e", 5_000, "node change.mjs"),
    ];
    let message = reply("claude", blocks, with(edits, memory(json!([]), wrote)));
    let known = known(&message);
    let told: Vec<_> = known
        .wrote
        .iter()
        .map(|own| (own.memory.name.as_ref(), own.file.counts, own.memory.at))
        .collect();
    // The command's step stands between the two edits, so that the three are one change.
    assert_eq!(
        told,
        [
            ("one", Some((1, 1)), Some(1_000)),
            ("new", Some((1, 0)), Some(5_000)),
        ]
    );
    assert_eq!(*known.wrote[0].file.hunks[0].lines, ["-1", "+4"]);
    assert_eq!(names(&known.read), ["seen"]);
    assert_eq!(known.lists.len(), 1);
    // The list is named only where nothing else was written.
    let named: Vec<_> = known.named().map(|own| own.memory.name.as_ref()).collect();
    assert_eq!(named, ["one", "new"]);
    let list = Known {
        wrote: Vec::new(),
        ..known
    };
    let named: Vec<_> = list.named().map(|own| own.memory.name.as_ref()).collect();
    assert_eq!(named, ["MEMORY.md"]);

    // Undoing the reply's edits leaves what its commands did.
    let undone = Message {
        files_undone: true,
        ..message
    };
    let undone = super::tests::known(&undone);
    let named: Vec<_> = undone.named().map(|own| own.memory.name.as_ref()).collect();
    assert!(named.contains(&"new") && !named.contains(&"MEMORY.md"));
}

#[test]
fn names_that_are_alike_are_told_apart() {
    let paths = [
        "C:\\work\\app\\CLAUDE.md",
        "C:\\work\\app\\native\\CLAUDE.md",
        "/home/me/.claude/CLAUDE.md",
        "/rules/work.md",
    ];
    assert_eq!(
        called(&paths),
        [
            "app/CLAUDE.md",
            "native/CLAUDE.md",
            ".claude/CLAUDE.md",
            "work.md"
        ]
    );
    // The user's own instructions are not called by the id of the account that has them.
    let profile = "C:\\Users\\me\\AppData\\Local\\studio\\profiles\\claude\\38b7-06ab\\CLAUDE.md";
    assert_eq!(
        called(&[profile, paths[0]]),
        [".claude/CLAUDE.md", "app/CLAUDE.md"]
    );
    // The same path twice ends with all of it.
    assert_eq!(called(&["/a/b.md", "/a/b.md"]), ["a/b.md", "a/b.md"]);
}

fn given_in(messages: &[Message]) -> Vec<String> {
    let files = given_to(messages, messages.len() - 1).into_iter();
    files.map(|file| file_name(&file.path).to_owned()).collect()
}

#[test]
fn what_a_model_was_given_stays_until_its_context_is_compacted() {
    let base = |tokens: u64| json!([{ "path": "/w/CLAUDE.md", "tokens": tokens }]);
    let came = |name: &str, at: u64| json!({ "path": format!("/w/.claude/rules/{name}.md"), "by": "/w/a.rs", "at": at });
    let of = |provider: &str, blocks: Vec<Value>, given: Value| {
        reply(provider, blocks, memory(given, json!([])))
    };
    let mut first = base(9);
    first.as_array_mut().unwrap().push(came("a", 50));
    let first = of("claude", vec![], first);
    let second = of("claude", vec![], json!([came("b", 10), came("a", 20)]));
    let messages = [first.clone(), second.clone()];
    assert_eq!(given_in(&messages), ["CLAUDE.md", "a.md", "b.md"]);

    // One compacted on the way has what came after that, with what its session begins with again.
    let mut later = base(12);
    let more = later.as_array_mut().unwrap();
    more.extend([came("c", 100), came("d", 900)]);
    let mut third = of(
        "claude",
        vec![ran("x", 90, "ls"), ran("y", 800, "ls")],
        later,
    );
    third.compactions = serde_json::from_value(json!([{ "id": "k", "revision": 2,
        "status": "complete", "trigger": "auto", "after": 1 }]))
    .unwrap();
    let messages = [first.clone(), second.clone(), third.clone()];
    assert_eq!(given_in(&messages), ["CLAUDE.md", "d.md"]);
    assert_eq!(given_to(&messages, 2)[0].tokens, Some(12));
    // Nothing came after a compaction that is a reply of its own.
    third.compact = true;
    assert_eq!(given_in(&[first.clone(), third]), ["CLAUDE.md"]);

    // Another agent begins with its own.
    let codex = of("codex", vec![], json!([{ "path": "/w/AGENTS.md" }]));
    assert_eq!(given_in(&[first.clone(), codex]), ["AGENTS.md"]);
    let older = reply("codex", vec![], json!({}));
    assert!(given_in(&[first, older]).is_empty());
}

/// What the replies of the user's own chats knew, how long that takes to tell, and names that say something
/// was taken for a memory that is none. `REAL_CHATS` names the app's data, or a copy, of which this only reads.
#[test]
#[ignore = "reads the user's chats, which REAL_CHATS names"]
fn what_the_replies_of_real_chats_knew() {
    use crate::model::read;
    use std::{collections::BTreeMap, fs, path::PathBuf, time::Instant};
    #[derive(serde::Deserialize)]
    struct Saved {
        messages: Vec<Box<serde_json::value::RawValue>>,
        #[serde(default)]
        location: Value,
    }
    let folder = std::env::var("REAL_CHATS").expect("REAL_CHATS names the app's data");
    let many = std::env::var("REAL_CHATS_MANY")
        .ok()
        .and_then(|own| own.parse().ok());
    let files = fs::read_dir(PathBuf::from(folder).join("chats")).unwrap();
    // The app that has them may save one meanwhile, whose file is another then.
    let files = files.filter_map(|file| {
        let path = file.ok()?.path();
        Some((fs::metadata(&path).ok()?.modified().ok()?, path))
    });
    let mut files: Vec<_> = files.collect();
    files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    files.truncate(many.unwrap_or(200));
    let (mut replies, mut named, mut only_read, mut longest) = (0, 0, 0, (0., 0., 0));
    let (mut odd, mut seen) = (BTreeMap::new(), BTreeMap::new());
    for (_, file) in &files {
        let text = fs::read_to_string(file).unwrap_or_default();
        let Some(saved) = read::json::<Saved>(&text) else {
            continue;
        };
        let own = saved.messages.iter();
        let messages: Vec<Message> = own.filter_map(|own| read::json(own.get())).collect();
        let place = Place {
            folder: saved.location["path"]
                .as_str()
                .map(|path| path.to_owned().into()),
            root: None,
        };
        let tell = || {
            let began = Instant::now();
            let all = messages
                .iter()
                .enumerate()
                .filter(|(_, own)| own.is_reply());
            let all = all.map(|(at, own)| Known::of(own, &place, || given_to(&messages, at)));
            let all: Vec<Known> = all.collect();
            (began.elapsed().as_secs_f64() * 1000., all)
        };
        let (first, _) = tell();
        let (again, all) = tell();
        if first > longest.0 {
            longest = (first, again, all.len());
        }
        for known in &all {
            replies += 1;
            named += usize::from(known.is_named());
            only_read += usize::from(!known.is_named() && !known.read.is_empty());
            let wrote = known.wrote.iter().map(|own| &own.memory);
            for own in known.read.iter().chain(wrote) {
                *seen.entry(own.name.clone()).or_insert(0) += 1;
                let plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
                if !own.name.chars().all(plain) {
                    *odd.entry((own.name.clone(), own.path.clone())).or_insert(0) += 1;
                }
            }
            for own in &known.skills {
                *seen
                    .entry(format!("skill {}", own.name).into())
                    .or_insert(0) += 1;
            }
        }
    }
    println!(
        "{} chats, {replies} replies: {named} name something, {only_read} only read",
        files.len()
    );
    println!(
        "the longest took {:.1} ms at first and {:.2} ms again, over {} replies",
        longest.0, longest.1, longest.2
    );
    let mut most: Vec<_> = seen.into_iter().collect();
    most.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
    println!("most: {:?}", &most[..most.len().min(24)]);
    let skills: Vec<_> = most
        .iter()
        .filter(|(name, _)| name.starts_with("skill "))
        .collect();
    println!("skills: {:?}", &skills[..skills.len().min(24)]);
    for ((name, path), times) in odd {
        println!("odd {times} {name} | {path}");
    }
}
