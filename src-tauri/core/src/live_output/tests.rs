use super::*;
use std::time::Instant;

const RUN: &str = "run";
const CALL: &str = "claude:call";

/// Claude Code's file of a task, in a folder laid out as it lays out its temporary one.
struct Task {
    folder: tempfile::TempDir,
    path: PathBuf,
}

impl Task {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let tasks = folder.path().join("claude/0a1b/session-1/tasks");
        std::fs::create_dir_all(&tasks).unwrap();
        // Other folders it worked in, and what is not its own.
        std::fs::create_dir_all(folder.path().join("claude/ffff/session-2/tasks")).unwrap();
        std::fs::create_dir_all(folder.path().join("other/0a1b/session-1/tasks")).unwrap();
        let path = tasks.join("b1.output");
        std::fs::write(&path, "").unwrap();
        Self { folder, path }
    }

    fn prints(&self, text: &str) {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&self.path)
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }
}

fn printing(source: Source) -> Printing {
    Printing {
        tool_id: CALL.into(),
        source,
    }
}

/// The command of a call that prints into `task`.
fn runs(task: &Task) -> Arc<Live> {
    let live = Arc::new(Live::default());
    let source = Source::Task {
        session: "session-1".into(),
        task: "b1".into(),
    };
    live.begins(RUN, printing(source), None);
    let command = live.command(RUN, CALL).unwrap();
    *lock(&command.file) = Some(task.path.clone());
    live
}

fn place(from: u64, seen: u64) -> Place {
    Place {
        from,
        seen,
        known: true,
    }
}

#[test]
fn what_was_printed_reads_as_a_terminal_leaves_it() {
    for (printed, lines, line, from) in [
        ("one\ntwo\nthr", "one\ntwo\n", "thr", 8),
        ("one\r\ntwo\r\n", "one\ntwo\n", "", 10),
        ("\u{1b}[32mok\u{1b}[0m\nnext", "ok\n", "next", 12),
        // A progress bar goes on from where it was drawn last.
        ("10%\r50%\r90%", "", "90%", 7),
        ("10%\r50%\r", "", "50%", 3),
        ("done\n10%\r50%", "done\n", "50%", 8),
        // Its line may end with the next look.
        ("half\r", "", "half", 0),
        ("", "", "", 0),
    ] {
        let part = part(printed.as_bytes(), 0);
        assert_eq!(
            (part.lines.as_str(), part.line.as_str(), part.place.from),
            (lines, line, from),
            "{printed:?}"
        );
        assert_eq!(part.place.seen, printed.len() as u64);
    }
    // Read on from there, a bar that was drawn again is still one line.
    let on = part("\r50%\r100%\nend\n".as_bytes(), 3);
    assert_eq!(
        (on.lines.as_str(), on.place),
        ("100%\nend\n", place(17, 17))
    );
}

#[test]
fn a_letter_printed_in_part_waits_for_the_rest_of_it() {
    let text = "olá".as_bytes();
    let half = part(&text[..3], 0);
    assert_eq!((half.line.as_str(), half.place), ("ol", place(0, 3)));
    assert_eq!(part(text, 0).line, "olá");
    // What is no text at all shows as such, and keeps nothing back.
    assert_eq!(part(b"a\xffb", 0).line, "a\u{fffd}b");
}

#[test]
fn a_task_is_found_in_whatever_folder_its_chat_works() {
    let task = Task::new();
    let found = |session: &str, file: &str| find(task.folder.path(), session, file);
    assert_eq!(found("session-1", "b1.output"), Some(task.path.clone()));
    assert_eq!(found("session-2", "b1.output"), None);
    assert_eq!(found("session-1", "b2.output"), None);
    assert_eq!(find(Path::new("nowhere"), "session-1", "b1.output"), None);
    // An identity names nothing outside its folder.
    for name in ["", "..", "a/b", "a\\b", "a b", "a.b"] {
        assert!(!plain(name), "{name}");
    }
}

#[tokio::test]
async fn a_reader_gets_what_is_there_at_once_and_then_what_comes() {
    let task = Task::new();
    let live = runs(&task);
    // Known, though it printed nothing yet.
    let none = live.read(RUN, CALL, None).await;
    assert_eq!(none.place, place(0, 0));
    task.prints("one\ntw");
    let first = live.read(RUN, CALL, Some(none.place)).await;
    assert_eq!((first.lines.as_str(), first.line.as_str()), ("one\n", "tw"));
    assert!(!first.over);
    // The next is told as it is printed, from the line that was not whole on.
    let waits = {
        let (live, at) = (live.clone(), first.place);
        tokio::spawn(async move { live.read(RUN, CALL, Some(at)).await })
    };
    tokio::time::sleep(LOOKS * 3).await;
    assert!(!waits.is_finished(), "nothing came");
    task.prints("o\nthree\n");
    let second = waits.await.unwrap();
    assert_eq!(
        (second.lines.as_str(), second.line.as_str()),
        ("two\nthree\n", "")
    );
    assert_eq!(second.place, place(14, 14));
    // What Claude Code writes after that to tell how it ended is none of it.
    task.prints("\n[exited with code 0]\n");
    let last = live.read(RUN, CALL, Some(second.place)).await;
    assert_eq!((last.lines.as_str(), last.line.as_str()), ("", ""));
    assert_eq!(last.place, place(14, 36));
    // Whoever begins later has all of it.
    let all = live.read(RUN, CALL, None).await;
    assert_eq!(
        (all.lines.as_str(), all.place),
        ("one\ntwo\nthree\n", last.place)
    );
}

#[tokio::test]
async fn a_reader_hears_at_once_that_a_command_ended() {
    let task = Task::new();
    let live = runs(&task);
    task.prints("one\n");
    let first = live.read(RUN, CALL, None).await;
    let waits = {
        let (live, at) = (live.clone(), first.place);
        tokio::spawn(async move { live.read(RUN, CALL, Some(at)).await })
    };
    tokio::time::sleep(LOOKS / 2).await;
    task.prints("two\n");
    let began = Instant::now();
    live.ended(RUN, CALL);
    let last = waits.await.unwrap();
    assert!(began.elapsed() < Duration::from_secs(5));
    // With what it printed last, unless its file went first, as its result has all of it.
    assert_eq!((last.over, last.lines.as_str()), (true, "two\n"));
    // Whoever asks after that hears it too, and one who never saw anything, that it is not known.
    assert!(live.read(RUN, CALL, Some(last.place)).await.over);
    let unknown = live.read(RUN, CALL, None).await;
    assert_eq!((unknown.over, unknown.place.known), (false, false));
}

#[tokio::test]
async fn a_file_that_went_tells_nothing_more() {
    let task = Task::new();
    let live = runs(&task);
    task.prints("one\n");
    let first = live.read(RUN, CALL, None).await;
    std::fs::remove_file(&task.path).unwrap();
    live.ended(RUN, CALL);
    let last = live.read(RUN, CALL, Some(first.place)).await;
    assert_eq!((last.over, last.lines.as_str()), (true, ""));
    assert_eq!(last.place, first.place, "what they have stays theirs");
}

/// A command inside WSL, whose file is read from Windows while it prints there. Run with `--ignored` on a
/// computer with a WSL distribution (AGENT_STUDIO_TEST_WSL, Ubuntu by default).
#[cfg(windows)]
#[tokio::test]
#[ignore = "runs a command inside a WSL distribution"]
async fn a_command_inside_wsl_is_read_while_it_prints() {
    let distribution = std::env::var("AGENT_STUDIO_TEST_WSL").unwrap_or_else(|_| "Ubuntu".into());
    let session = uuid::Uuid::new_v4().to_string();
    // As Claude Code there has one print, into folders nobody else may read, and removes the file.
    let script = "set -eu\n\
        umask 077\n\
        own=\"/tmp/claude-studio-test-$1\"\n\
        mkdir -p \"$own/0a1b/$1/tasks\"\n\
        for at in 1 2 3 4; do printf 'line %s\\n' \"$at\"; sleep 0.7; done \\\n\
            > \"$own/0a1b/$1/tasks/b1.output\"\n\
        rm -r \"$own\"\n";
    let mut runs = tokio::process::Command::new("wsl.exe")
        .args(["--distribution", &distribution, "--exec", "bash", "-c"])
        .args([script, "agent-studio", &session])
        .stdin(std::process::Stdio::null())
        .creation_flags(0x08000000)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let live = Live::default();
    let task = "b1".to_owned();
    live.begins(
        RUN,
        printing(Source::Task { session, task }),
        Some(distribution),
    );
    let (mut at, mut printed, mut came) = (Place::default(), String::new(), 0);
    while !printed.contains("line 3\n") {
        let next = live.read(RUN, CALL, Some(at));
        let part = tokio::time::timeout(Duration::from_secs(60), next).await;
        let part = part.expect("it prints");
        came += usize::from(!part.lines.is_empty());
        printed.push_str(&part.lines);
        at = part.place;
    }
    assert!(runs.try_wait().unwrap().is_none(), "it still runs");
    assert!(came >= 2, "as it printed: {printed:?} in {came}");
    assert!(runs.wait().await.unwrap().success(), "its file could go");
    live.ended(RUN, CALL);
    let last = live.read(RUN, CALL, Some(at)).await;
    assert!(last.over && printed.starts_with("line 1\nline 2\nline 3\n"));
}

#[tokio::test]
async fn a_reader_who_came_early_hears_once_the_command_is_known() {
    let live = Arc::new(Live::default());
    let early = live.read(RUN, CALL, None).await;
    assert!(!early.place.known && !early.over);
    let waits = {
        let (live, at) = (live.clone(), early.place);
        tokio::spawn(async move { live.read(RUN, CALL, Some(at)).await })
    };
    tokio::time::sleep(LOOKS).await;
    let sent = Sent::default();
    live.begins(RUN, printing(Source::Sent(sent.clone())), None);
    let known = waits.await.unwrap();
    assert_eq!(known.place, place(0, 0));
    // Told of again, it is the same command.
    sent.push("one\n");
    live.begins(RUN, printing(Source::Sent(sent)), None);
    assert_eq!(live.read(RUN, CALL, None).await.lines, "one\n");
}

#[tokio::test]
async fn what_codex_sends_is_read_as_it_comes_however_much_it_is() {
    let live = Arc::new(Live::default());
    let sent = Sent::default();
    live.begins(RUN, printing(Source::Sent(sent.clone())), None);
    sent.push("tick 1");
    let first = live.read(RUN, CALL, None).await;
    assert_eq!((first.lines.as_str(), first.line.as_str()), ("", "tick 1"));
    // Its line ends with the next piece, and what a parked process sends goes there too.
    live.sent(RUN, CALL, "\r\ntick 2\r\n");
    let second = live.read(RUN, CALL, Some(first.place)).await;
    assert_eq!(second.lines, "tick 1\ntick 2\n");
    // Past what is held in memory it lies on disk, and reads the same.
    let line = "a line of a long output\n";
    let count = 2 * IN_MEMORY / line.len();
    for _ in 0..count {
        sent.push(line);
    }
    let more = live.read(RUN, CALL, Some(second.place)).await;
    assert_eq!(more.lines.len(), count * line.len());
    assert!(more.lines.ends_with(line));
    sent.push("end\n");
    let end = live.read(RUN, CALL, Some(more.place)).await;
    assert_eq!(end.lines, "end\n");
}

#[test]
fn a_result_without_its_middle_is_whole_again() {
    let sent = Sent::default();
    let line = |at: usize| format!("line {at} of a long output\n");
    let all: String = (0..400).map(line).collect();
    sent.push(&all);
    let cut = |from: usize, to: usize| {
        let all: Vec<String> = (0..400).map(line).collect();
        format!("{}…{}", all[..from].concat(), all[to..].concat())
    };
    assert_eq!(sent.completes(&cut(100, 300)), Some(all.clone()));
    // One that was told whole stays as it was told, and so does one Codex stopped sending.
    assert_eq!(sent.completes(&all), None);
    let other = all.replace("line 399", "line 999");
    assert_eq!(sent.completes(&other[..other.len() - 1]), None);
    assert_eq!(sent.completes(""), Some(all));
}

#[tokio::test]
async fn a_reply_that_ends_takes_its_commands_but_for_those_in_the_background() {
    let live = Arc::new(Live::default());
    let reply = Reply {
        live: live.clone(),
        run: RUN.into(),
        distribution: None,
    };
    let own = |call: &str| Printing {
        tool_id: format!("claude:{call}"),
        source: Source::Sent(Sent::default()),
    };
    reply.begin(vec![own("front"), own("server"), own("build")]);
    reply.tool(&ToolActivity::background_launch("server", false, None));
    let mut done = ToolActivity::background_launch("build", false, None);
    done.status = "complete".into();
    reply.tool(&done);
    let known = |call: &str| live.command(RUN, &format!("claude:{call}")).is_some();
    assert!(known("front") && known("server") && !known("build"));
    live.reply_ended("another");
    assert!(known("front"));
    live.reply_ended(RUN);
    assert!(!known("front") && known("server"));
    // One that hands its process over leaves what runs to go on.
    reply.begin(vec![own("child")]);
    reply.goes_on();
    live.reply_ended(RUN);
    assert!(known("child"));
}
