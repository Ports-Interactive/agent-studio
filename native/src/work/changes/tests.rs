use super::*;
use crate::model::{Activity, Block, Fact, FileEdit, Role, Tool};

fn text(lines: &[&str], sign: char) -> impl Iterator<Item = SharedString> {
    let lines: Vec<_> = lines.iter().map(|line| format!("{sign}{line}")).collect();
    lines.into_iter().map(SharedString::from)
}

fn hunk(old_start: u64, new_start: u64, before: &[&str], after: &[&str]) -> Hunk {
    Hunk {
        old_start,
        new_start,
        old_lines: before.len() as u64,
        new_lines: after.len() as u64,
        lines: text(before, '-').chain(text(after, '+')).collect(),
    }
}

fn patch(path: &str, kind: &'static str, hunks: Vec<Hunk>) -> FilePatch {
    FilePatch {
        path: path.to_owned().into(),
        kind: kind.into(),
        hunks: Some(hunks),
        ..FilePatch::default()
    }
}

fn edited(before: &str, after: &str) -> FilePatch {
    patch(
        "src/app.ts",
        "modified",
        vec![hunk(1, 1, &[before], &[after])],
    )
}

fn reply(files: Vec<FilePatch>) -> Message {
    Message {
        role: Role::Assistant,
        file_changes: Some(Box::new(FileChanges {
            revision: 1,
            edits: vec![FileEdit {
                id: "edit".into(),
                files,
            }],
            limited: None,
        })),
        ..Message::default()
    }
}

fn older(tool: Tool) -> Message {
    Message {
        role: Role::Assistant,
        blocks: vec![Block::Activity(Box::new(Activity {
            tool: Some(Box::new(tool)),
            ..Activity::default()
        }))],
        ..Message::default()
    }
}

fn edit_of(path: &str) -> Tool {
    Tool {
        id: "old".into(),
        name: "Edit".into(),
        operation: Some("edit".into()),
        status: ActivityStatus::Complete,
        path: Some(path.to_owned().into()),
        ..Tool::default()
    }
}

fn all(messages: &[Message]) -> Changes {
    summarized(&messages.iter().map(Edits::of).collect::<Vec<_>>())
}

#[test]
fn undone_edits_are_told_apart_and_count_for_nothing() {
    let other = patch(
        "src/other.ts",
        "modified",
        vec![hunk(1, 1, &["one"], &["two"])],
    );
    let mut first = reply(vec![edited("one", "two"), other]);
    let undone = |revision: u64, files: &[&str], all: bool| {
        let files = files.iter().map(|file| (*file).to_owned().into()).collect();
        Some(crate::model::UndoneEdits {
            revision,
            files,
            all,
        })
    };
    let told = |messages: &[Message]| -> Vec<(String, bool)> {
        let files = all(messages).files.into_iter();
        files
            .map(|file| (file.path.to_string(), file.undone))
            .collect()
    };
    let of = |app: bool, other: bool| {
        vec![
            ("src/app.ts".to_owned(), app),
            ("src/other.ts".to_owned(), other),
        ]
    };
    assert_eq!(told(&[first.clone()]), of(false, false));
    first.undone_edits = undone(1, &["src/app.ts"], false);
    assert_eq!(told(&[first.clone()]), of(true, false));
    assert_eq!(
        super::edited(&[first.clone()]),
        Edited {
            files: 1,
            added: 1,
            removed: 1
        }
    );
    // A later reply edited it again: what stands of it is that.
    let again = reply(vec![edited("one", "three")]);
    let changes = all(&[first.clone(), again]);
    let app = &changes.files[0];
    assert!(!app.undone && app.hunks[0].lines.iter().any(|line| line == "+three"));
    // What an older release still says counts for nothing beside what was told since.
    first.files_undone = true;
    first.undone_edits = undone(2, &[], false);
    assert_eq!(told(&[first.clone()]), of(false, false));
    first.undone_edits = None;
    assert_eq!(told(&[first]), of(true, true));
}

#[test]
fn a_path_shows_within_its_project_or_a_folder_several_share() {
    let folder = |paths: &[&str], project| shared_folder(paths.iter().copied(), project);
    let paths = [
        r"C:\Projects\studio\src\a.ts",
        "c:/Projects/studio/docs/new.md",
    ];
    let base = folder(&paths, None);
    let within = |path, base: &Option<String>| relative_path(path, base.as_deref());
    assert_eq!(within(paths[0], &base), "src/a.ts");
    assert_eq!(within(paths[1], &base), "docs/new.md");
    assert_eq!(
        folder(&paths, Some(r"C:\Projects\")).unwrap(),
        "C:/Projects"
    );
    let project = folder(&paths, Some("c:/projects/studio/"));
    assert_eq!(within(paths[0], &project), "src/a.ts");
    let beside = "C:/Projects/studio-other/a.ts";
    assert_eq!(within(beside, &base), beside);
    let other_case = "/home/test/Studio/a.ts";
    assert_eq!(
        relative_path(other_case, Some("/home/test/studio")),
        other_case
    );
    assert_eq!(within("./src/a.ts", &base), "src/a.ts");
    assert_eq!(folder(&paths[..1], None), None);
    assert_eq!(folder(&["C:/a.ts", "D:/b.ts"], None), None);
    assert_eq!(folder(&["/home/a.ts", "/tmp/b.ts"], None), None);
    assert_eq!(folder(&["src/a.ts", "/home/test/b.ts"], None), None);
    let share = [
        r"\\server\share\project\a.ts",
        "//server/share/project/src/b.ts",
    ];
    assert_eq!(within(share[1], &folder(&share, None)), "src/b.ts");
    let bare = ["//server/share/a.ts", "//server/share/b.ts"];
    assert_eq!(folder(&bare, None), None);
    // A Standalone chat has no folder of its own.
    assert_eq!(relative_path("/tmp/a.ts", Some("")), "/tmp/a.ts");
}

#[test]
fn an_older_reply_names_the_files_it_edited_and_no_diff_of_them() {
    let old = older(edit_of("src/app.ts"));
    let changes = all(std::slice::from_ref(&old));
    assert_eq!(changes.files[0].path, "src/app.ts");
    assert!(changes.files[0].unavailable.is_some() && !changes.recorded);
    let then = all(&[old, reply(vec![edited("middle", "final")])]);
    assert!(then.files[0].hunks.is_empty(), "the gap before it stays");
    let failed = older(Tool {
        status: ActivityStatus::Error,
        ..edit_of("src/app.ts")
    });
    assert!(all(&[failed]).files.is_empty());
    let codex = older(Tool {
        path: None,
        facts: vec![Fact {
            label: "Files".into(),
            value: "a.ts\nb.ts".into(),
        }],
        ..edit_of("")
    });
    assert_eq!(all(&[codex]).files.len(), 2);
}

/// Many overlapping edits come to the file they left.
#[test]
fn edits_over_one_another_come_to_the_file_they_left() {
    let mut state = 73_u32;
    let mut pick = |below: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        state as usize % below
    };
    for trial in 0..80 {
        let original = ["zero", "one", "two", "three", "four", "five"];
        let mut current = original.to_vec();
        let mut messages = Vec::new();
        for _ in 0..12 {
            let at = pick(current.len() + 1);
            let count = pick(3.min(current.len() - at) + 1);
            let words = ["zero", "one", "new", "changed"];
            let after: Vec<&str> = (0..pick(4)).map(|_| words[pick(4)]).collect();
            let before: Vec<&str> = current.splice(at..at + count, after.clone()).collect();
            let begins = |lines: &[&str]| (at + usize::from(!lines.is_empty())) as u64;
            let hunk = hunk(begins(&before), begins(&after), &before, &after);
            messages.push(reply(vec![patch("random.txt", "modified", vec![hunk])]));
        }
        let changes = all(&messages);
        let mut rebuilt: Vec<&str> = original.to_vec();
        let mut offset = 0;
        if let Some(file) = changes.files.first() {
            assert_eq!(file.unavailable, None, "trial {trial}");
            for hunk in &file.hunks {
                let start = hunk.old_start as i64 - i64::from(hunk.old_lines > 0) + offset;
                let added = hunk.lines.iter().filter_map(|line| line.strip_prefix('+'));
                let start = start as usize;
                rebuilt.splice(start..start + hunk.old_lines as usize, added);
                offset += hunk.new_lines as i64 - hunk.old_lines as i64;
            }
        }
        assert_eq!(rebuilt, current, "trial {trial}");
    }
}

#[test]
fn a_chat_shows_what_its_replies_came_to_and_not_each_edit_again() {
    let (a, b) = (
        reply(vec![edited("first", "middle")]),
        reply(vec![edited("middle", "final")]),
    );
    let one = all(std::slice::from_ref(&b));
    assert_eq!(one.files[0].hunks[0].lines, ["-middle", "+final"]);
    let both = all(&[a.clone(), b.clone()]);
    assert_eq!(both.files.len(), 1);
    assert_eq!(both.files[0].counts, Some((1, 1)));
    assert_eq!(both.files[0].hunks[0].lines, ["-first", "+final"]);
    let back = reply(vec![edited("final", "first")]);
    assert!(all(&[a, b, back]).files.is_empty(), "as it was");
}

#[test]
fn lines_keep_their_numbers_after_an_insertion_and_beside_what_nobody_touched() {
    let of = |hunk| reply(vec![patch("a", "modified", vec![hunk])]);
    let changes = all(&[
        of(hunk(1, 2, &[], &["inserted"])),
        of(hunk(4, 4, &["third"], &["updated"])),
    ]);
    assert_eq!(
        changes.files[0].hunks,
        [
            hunk(1, 2, &[], &["inserted"]),
            hunk(3, 4, &["third"], &["updated"]),
        ]
    );
    let with_context = Hunk {
        old_start: 1,
        old_lines: 2,
        new_start: 1,
        new_lines: 3,
        lines: vec![
            " context".into(),
            "-old".into(),
            "+one".into(),
            "+two".into(),
        ],
    };
    let first = patch(
        "a",
        "modified",
        vec![with_context.clone(), hunk(5, 6, &["five"], &["changed"])],
    );
    let changes = all(&[
        reply(vec![first]),
        of(hunk(2, 2, &["one", "two"], &["old"])),
    ]);
    assert_eq!(
        changes.files[0].hunks,
        [hunk(5, 5, &["five"], &["changed"])]
    );
    let lines: Vec<_> = diff_lines(&with_context)
        .map(|line| (line.old, line.new))
        .collect();
    assert_eq!(
        lines,
        [
            (Some(1), Some(1)),
            (Some(2), None),
            (None, Some(2)),
            (None, Some(3))
        ]
    );
}

#[test]
fn files_come_go_move_and_come_back() {
    let create = patch("new.ts", "added", vec![hunk(0, 1, &[], &["created"])]);
    let rename = FilePatch {
        previous_path: Some("new.ts".into()),
        ..patch("renamed.ts", "renamed", Vec::new())
    };
    let edit = patch(
        "new.ts",
        "modified",
        vec![hunk(1, 1, &["created"], &["updated"])],
    );
    let edited = reply(vec![edit]);
    assert_eq!(
        all(std::slice::from_ref(&edited)).files[0].kind,
        ChangeKind::Modified
    );
    let file = &all(&[reply(vec![create.clone()]), edited]).files[0];
    assert_eq!((file.kind, file.counts), (ChangeKind::Added, Some((1, 0))));
    assert_eq!(file.hunks[0].lines, ["+updated"]);
    let moved = reply(vec![create, rename]);
    let file = &all(std::slice::from_ref(&moved)).files[0];
    assert_eq!((&*file.path, file.kind), ("renamed.ts", ChangeKind::Added));
    let remove = patch("renamed.ts", "deleted", vec![hunk(1, 0, &["created"], &[])]);
    assert!(all(&[moved, reply(vec![remove])]).files.is_empty());
    let deleted = patch("a", "deleted", vec![hunk(1, 0, &["old"], &[])]);
    let recreated = patch("a", "added", vec![hunk(0, 1, &[], &["new"])]);
    let file = &all(&[reply(vec![deleted]), reply(vec![recreated])]).files[0];
    assert_eq!(
        (file.kind, file.counts),
        (ChangeKind::Modified, Some((1, 1)))
    );
    let empty = reply(vec![patch("empty", "added", Vec::new())]);
    let file = &all(&[empty]).files[0];
    assert_eq!((file.kind, file.counts), (ChangeKind::Added, Some((0, 0))));
    let only_moved = FilePatch {
        previous_path: Some("b".into()),
        ..patch("c", "renamed", Vec::new())
    };
    let file = &all(&[reply(vec![only_moved])]).files[0];
    assert_eq!(file.kind, ChangeKind::Renamed);
    assert_eq!(file.previous.as_deref(), Some("b"));
}

#[test]
fn a_diff_is_never_made_up() {
    let external = all(&[
        reply(vec![edited("a", "b")]),
        reply(vec![edited("external", "c")]),
    ]);
    assert_eq!(external.files[0].unavailable, Some(DISCONTINUOUS));
    assert!(external.files[0].hunks.is_empty());
    let binary = FilePatch {
        hunks: None,
        ..patch("binary.png", "modified", Vec::new())
    };
    assert_eq!(all(&[reply(vec![binary])]).files[0].counts, None);
    // One that does not hold the lines it counts is no diff.
    let mut wrong = edited("a", "b");
    wrong.hunks.as_mut().unwrap()[0].old_lines = 5;
    let file = &all(&[reply(vec![wrong])]).files[0];
    assert_eq!(file.unavailable, Some(INCOMPLETE));
    // An edit far into a long file keeps its diff.
    let far = patch(
        "large",
        "modified",
        vec![hunk(200_000, 200_000, &["a"], &["b"])],
    );
    let file = &all(&[reply(vec![far])]).files[0];
    assert_eq!(file.unavailable, None);
    assert_eq!(file.hunks, [hunk(200_000, 200_000, &["a"], &["b"])]);
    let many = (0..250).map(|at| FilePatch {
        path: format!("src/{at}.ts").into(),
        ..edited("a", "b")
    });
    assert_eq!(all(&[reply(many.collect())]).files.len(), 250);
    // A rename onto a file that has edits of its own hides neither.
    let onto = FilePatch {
        previous_path: Some("b.ts".into()),
        ..patch("src/app.ts", "renamed", Vec::new())
    };
    let file = &all(&[reply(vec![edited("a", "b"), onto])]).files[0];
    assert_eq!(file.unavailable, Some(INCOMPLETE));
}

#[test]
fn no_changes_are_told_from_changes_nobody_recorded() {
    let bare = Message {
        role: Role::Assistant,
        ..Message::default()
    };
    assert!(!all(&[bare]).recorded);
    assert!(all(&[reply(Vec::new())]).recorded);
    let no_break = Hunk {
        lines: vec!["-a".into(), NO_BREAK.into(), "+b".into(), NO_BREAK.into()],
        ..hunk(1, 1, &["a"], &["b"])
    };
    let file = patch("a", "modified", vec![no_break.clone()]);
    assert_eq!(all(&[reply(vec![file])]).files[0].hunks, [no_break]);
}

#[test]
fn the_agents_memory_stands_apart() {
    let profile = "C:/Users/Ana/AppData/Local/com.vinicius.agentstudio/profiles";
    let memory = [
        r"C:\Users\Ana\.claude\projects\C--Users-Ana-repo\memory\MEMORY.md".to_owned(),
        format!("{profile}/claude/1a6b/projects/D--Unreal-Projects-game/memory/feedback.md"),
        "/home/ana/.claude/projects/-home-ana-repo/memory/notes/topic.md".into(),
        "C:/Users/Ana/.claude/agent-memory/reviewer/MEMORY.md".into(),
        "D:/repo/.claude/agent-memory-local/reviewer/MEMORY.md".into(),
        "/home/ana/.codex/memories/MEMORY.md".into(),
        format!("{profile}/codex/c3/memories/memory_summary.md"),
    ];
    let instructions = [
        r"C:\repo\CLAUDE.md",
        "C:/repo/src/claude.local.md",
        "C:/repo/.claude/CLAUDE.md",
        "/home/ana/.claude/CLAUDE.md",
    ];
    let other = [
        "C:/repo/src/app.ts",
        "D:/Unreal Projects/game/.claude/worktrees/agent-a92/Source/World.cpp",
        "C:/Users/Ana/Documents/agent-studio/artifacts/relay-memory/heap.md",
        "C:/Users/Ana/.claude/projects/C--Users-Ana-repo/scratch/notes.md",
        "C:/repo/projects/app/memory/notes.md",
        "C:/repo/AGENTS.md",
        "C:/repo/docs/MY-CLAUDE.md",
        "C:/repo/CLAUDE.md.bak",
        "C:/repo/src/agent-memory/store.ts",
        "C:/repo/memories/MEMORY.md",
    ];
    for path in &memory {
        assert!(memory_folder(&slashed(path)).is_some(), "{path}");
    }
    for path in instructions.iter().chain(&other) {
        assert!(memory_folder(&slashed(path)).is_none(), "{path}");
    }
    assert!(memory.iter().all(|path| is_memory(path)));
    assert!(instructions.iter().all(|path| is_memory(path)));
    assert!(other.iter().all(|path| !is_memory(path)));
    let changed = |path: &str| Changed {
        path: path.to_owned().into(),
        ..Changed::default()
    };
    let some = memory.iter().map(String::as_str);
    let some = some
        .chain(instructions[..3].iter().copied())
        .chain(["C:/repo/src/app.ts"]);
    let some: Vec<Changed> = some.map(changed).collect();
    let base = base(some.iter(), None);
    assert_eq!(
        base.as_deref(),
        Some("C:/repo"),
        "memory folders widen nothing"
    );
    let shown: Vec<_> = memory
        .iter()
        .map(String::as_str)
        .chain(instructions)
        .map(|path| shown_path(path, base.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            "MEMORY.md",
            "feedback.md",
            "notes/topic.md",
            "reviewer/MEMORY.md",
            "reviewer/MEMORY.md",
            "MEMORY.md",
            "memory_summary.md",
            "CLAUDE.md",
            "src/claude.local.md",
            ".claude/CLAUDE.md",
            "/home/ana/.claude/CLAUDE.md",
        ]
    );
    let edits = memory
        .iter()
        .map(String::as_str)
        .chain(instructions)
        .chain(other);
    let edits = edits.map(|path| FilePatch {
        path: path.to_owned().into(),
        ..edited("a", "b")
    });
    let (files, memories) = all(&[reply(edits.collect())]).parted();
    assert_eq!(files.files.len(), other.len());
    assert_eq!(memories.files.len(), memory.len() + instructions.len());
    assert!(memories.recorded && !memories.limited);
    assert_eq!(files.counts(), (10, 10));
}
