use super::*;
use crate::protocol::activity::ToolDecoder;

pub(super) fn broker_with(
    background: Vec<BackgroundWork>,
    history: Option<PathBuf>,
) -> Arc<Broker> {
    let broker = lulling(background, history);
    broker
        .set_settings(Settings {
            lull_minutes: 0.0,
            ..Default::default()
        })
        .unwrap();
    broker
}

/// A broker whose reservations wait for a lull as this computer's setting says.
fn lulling(background: Vec<BackgroundWork>, history: Option<PathBuf>) -> Arc<Broker> {
    Broker::new(
        Box::new(|_| {}),
        Box::new(|c| match c {
            "bench" => Some("Chunk benchmark".into()),
            "ui" => Some("Fix inventory UI".into()),
            _ => None,
        }),
        Box::new(move || background.clone()),
        history,
    )
}

/// A wait for the computer that does not tell what it waits for.
pub(super) fn quiet(_: Option<&'static str>) {}
/// The random days to play: as many as `AGENT_STUDIO_DAYS` says, or those from one to another, as
/// `2345-2345`. None where it says nothing.
pub(super) fn random_days() -> Option<std::ops::RangeInclusive<u64>> {
    let days = std::env::var("AGENT_STUDIO_DAYS").ok()?;
    let (first, last) = days.split_once('-').unwrap_or(("1", &days));
    Some(first.parse().unwrap()..=last.parse().unwrap())
}

/// A Claude command `id` that runs `command`, then the same call once it ended.
pub(crate) fn command(id: &str, command: &str) -> (ToolActivity, ToolActivity) {
    let mut decoder = ToolDecoder::default();
    let started = decoder
        .decode(
            "claude",
            &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":"Bash","input":{"command":command}}]}}),
        )
        .pop()
        .unwrap();
    let ended = decoder
        .decode(
            "claude",
            &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"content":"done"}]}}),
        )
        .pop()
        .unwrap();
    assert_eq!(started.status, "running");
    assert_ne!(ended.status, "running");
    (started, ended)
}

#[tokio::test]
async fn the_window_opens_once_other_chats_commands_finish() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "Build.bat BluevoxEditor Win64 Development");
    let (status, _) = command("status", "git status");
    broker.tool("run-ui", &build);
    broker.tool("run-ui", &status);
    broker.run_started("run-bench", "bench");
    let text = broker.reserve(
        "run-bench",
        "bench",
        "Benchmark of chunk meshing",
        Some(5.0),
    );
    assert!(
        text.starts_with("Reserved: from now on other chats start only what usually ends within five minutes, and nothing but light commands"),
        "{text}"
    );
    assert!(
        text.contains(
            "- the chat \"Fix inventory UI\": `Build.bat BluevoxEditor Win64 Development`"
        ),
        "{text}"
    );
    // A light command never keeps the window closed.
    assert!(!text.contains("`git status`"), "{text}");
    let view = &broker.snapshot().reservations[0];
    assert_eq!(view.phase, "draining");
    assert_eq!(view.waiting_for.len(), 1);
    assert_eq!(view.waiting_for[0].conversation_id, "ui");
    // The holder's own commands never keep its window closed.
    let (own, _) = command("own", "cargo build");
    broker.tool("run-bench", &own);
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    // The window opens when the build ends, and the holder's wait returns.
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move {
            broker
                .wait("bench", &CancellationToken::new(), &quiet)
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!waiting.is_finished());
    broker.tool("run-ui", &built);
    let opened = waiting.await.unwrap().unwrap();
    assert!(opened.starts_with("The window is open"), "{opened}");
    assert!(
        opened.contains("Before it opened: the chat \"Fix inventory UI\" `Build.bat"),
        "{opened}"
    );
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
}

#[tokio::test]
async fn the_gate_counts_refusals_and_the_report_tells_what_happened() {
    let broker = broker_with(vec![], None);
    broker.reserve("run-bench", "bench", "Profile", None);
    assert!(broker
        .gate("bench", "cargo build", None, "pc_wait")
        .is_none());
    assert!(broker.gate("ui", "git log -3", None, "pc_wait").is_none());
    let reason = broker
        .gate("ui", "Build.bat Game Win64 Shipping", None, "pc_wait")
        .unwrap();
    assert!(reason.contains("it has been measuring for"), "{reason}");
    assert!(reason.contains("pc_wait"), "{reason}");
    // A command another chat runs anyway, such as a Codex chat's, is in the report.
    broker.run_started("run-codex", "codex");
    let (test, _) = command("test", "npm test");
    broker.tool("run-codex", &test);
    let report = broker.release("bench").unwrap();
    assert!(
        report
            .text
            .contains("The window opened 0.0s after the reservation"),
        "{}",
        report.text
    );
    assert!(
        report
            .text
            .contains("Other chats' work that ran during it anyway: another chat `npm test`"),
        "{}",
        report.text
    );
    assert!(
        report.text.contains("1 command or tool call waited"),
        "{}",
        report.text
    );
    assert_eq!(report.record["held"]["refused"], 1);
    assert_eq!(report.record["endedBy"], "release");
    assert!(broker.release("bench").is_none());
    // Its own build ended meanwhile.
    broker.lock().grants.clear();
    assert!(broker.gate("ui", "Build.bat", None, "pc_wait").is_none());
}

#[tokio::test]
async fn the_window_waits_for_work_in_progress_but_not_for_work_left_running() {
    let background = vec![
        BackgroundWork {
            conversation: "srv".into(),
            id: "claude:server".into(),
            label: "npm run dev".into(),
            ..Default::default()
        },
        BackgroundWork {
            conversation: "ui".into(),
            id: "claude:cook".into(),
            label: "Cook the game".into(),
            ..Default::default()
        },
    ];
    let broker = broker_with(background, None);
    // Chat "ui" still replies, waiting for its background cook; chat "srv" left a server.
    broker.run_started("run-ui", "ui");
    let text = broker.reserve("run-bench", "bench", "Benchmark", None);
    assert!(text.contains("Still running in other chats (the window waits for these):\n- the chat \"Fix inventory UI\": background Cook the game"), "{text}");
    assert!(
        text.contains("Left running by other chats whose replies ended"),
        "{text}"
    );
    assert!(
        text.contains("- another chat: background npm run dev"),
        "{text}"
    );
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    // Its reply ended: the cook is left running now, and the window opens.
    broker.run_ended("run-ui");
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    let status = broker.status("other", None);
    assert!(
        status.starts_with(
            "The chat \"Chunk benchmark\" (id bench) holds the computer (Benchmark); its window is open."
        ),
        "{status}"
    );
    assert!(
        status.contains("background Cook the game (left running after its reply ended)"),
        "{status}"
    );
}

#[tokio::test]
async fn reservations_take_turns_and_a_reply_that_ends_releases_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("reservations").join("history.jsonl");
    let broker = broker_with(vec![], Some(history.clone()));
    broker.reserve("run-bench", "bench", "First", None);
    let second = broker.reserve("run-ui", "ui", "Second", Some(2.0));
    assert!(
        second.starts_with("Reserved, after the chat \"Chunk benchmark\" (First)"),
        "{second}"
    );
    let view = broker.snapshot();
    assert_eq!(
        view.reservations
            .iter()
            .map(|r| r.phase)
            .collect::<Vec<_>>(),
        ["open", "queued"]
    );
    // The queued chat's own commands wait for the first too.
    assert!(broker.gate("ui", "cargo build", None, "pc_wait").is_some());
    // Reserving again only brings the reservation up to date.
    broker.reserve("run-ui-2", "ui", "Second, again", None);
    assert_eq!(broker.snapshot().reservations.len(), 2);
    assert_eq!(broker.snapshot().reservations[1].purpose, "Second, again");
    assert_eq!(broker.snapshot().reservations[1].minutes, Some(2.0));
    broker.run_ended("run-bench");
    let view = broker.snapshot();
    assert_eq!(view.reservations.len(), 1);
    assert_eq!(view.reservations[0].conversation_id, "ui");
    assert_eq!(view.reservations[0].phase, "open");
    // The run id moved with the update: the old reply's end leaves it.
    broker.run_ended("run-ui");
    assert_eq!(broker.snapshot().reservations.len(), 1);
    broker.run_ended("run-ui-2");
    assert!(broker.snapshot().reservations.is_empty());
    let lines: Vec<Value> = std::fs::read_to_string(&history)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["purpose"], "First");
    assert_eq!(lines[0]["endedBy"], "reply");
    assert_eq!(lines[1]["purpose"], "Second, again");
    // The window reads them back, leaving out a line the app did not finish writing.
    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&history)
            .unwrap();
        write!(file, "{{\"id\":\"pc-9\",\"purp").unwrap();
    }
    let kept = broker.history();
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0]["purpose"], "First");
    assert!(broker_with(vec![], None).history().is_empty());
}

#[tokio::test]
async fn a_wait_ends_when_its_call_stops() {
    let broker = broker_with(vec![], None);
    broker.reserve("run-bench", "bench", "Benchmark", None);
    let cancel = CancellationToken::new();
    let waiting = {
        let (broker, cancel) = (broker.clone(), cancel.clone());
        tokio::spawn(async move { broker.wait("ui", &cancel, &quiet).await })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(broker.snapshot().reservations[0].held, 1);
    cancel.cancel();
    assert!(waiting.await.unwrap().unwrap_err().contains("Stopped"));
    assert_eq!(broker.snapshot().reservations[0].held, 0);
    // Not reserved: a wait returns at once.
    broker.release("bench");
    assert_eq!(
        broker
            .wait("ui", &CancellationToken::new(), &quiet)
            .await
            .unwrap(),
        "The computer is not reserved: run your command or tool call now."
    );
}

#[tokio::test]
async fn a_call_takes_its_command_once_claude_streams_it() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let mut decoder = ToolDecoder::default();
    let mut call = |input: Value| {
        decoder
            .decode(
                "claude",
                &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"b1","name":"Bash","input":input}]}}),
            )
            .pop()
            .unwrap()
    };
    broker.tool("run-ui", &call(json!({})));
    broker.reserve("run-bench", "bench", "Benchmark", None);
    assert_eq!(
        broker.snapshot().reservations[0].waiting_for[0].label,
        "Run command"
    );
    broker.tool(
        "run-ui",
        &call(json!({"command":"Build.bat Game Win64 Development"})),
    );
    assert_eq!(
        broker.snapshot().reservations[0].waiting_for[0].label,
        "`Build.bat Game Win64 Development`"
    );
}

#[tokio::test]
async fn a_command_the_gate_refused_never_counts_as_run() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    // Claude Code reports the call as started before it asks the gate, which refuses it.
    let (build, built) = command("late", "cargo build");
    broker.tool("run-ui", &build);
    assert!(broker
        .gate("ui", "cargo build", Some(&build.id), "pc_wait")
        .is_some());
    // A call that asks again is still one command that waited.
    assert!(broker
        .gate("ui", "cargo build", Some(&build.id), "pc_wait")
        .is_some());
    broker.tool("run-ui", &build);
    broker.tool("run-ui", &built);
    let report = broker.release("bench").unwrap();
    assert!(
        report
            .text
            .contains("During it, no other chat ran a command or an MCP tool call."),
        "{}",
        report.text
    );
    assert!(
        report.text.contains("1 command or tool call waited"),
        "{}",
        report.text
    );
    assert!(broker.lock().refused.is_empty());
}

/// A Claude call `id` of the MCP tool `name`, then the same call once it ended.
fn mcp_call(id: &str, name: &str) -> (ToolActivity, ToolActivity) {
    let mut decoder = ToolDecoder::default();
    let started = decoder
        .decode(
            "claude",
            &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":{"code":"print(1)"}}]}}),
        )
        .pop()
        .unwrap();
    let ended = decoder
        .decode(
            "claude",
            &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"content":"done"}]}}),
        )
        .pop()
        .unwrap();
    (started, ended)
}

#[tokio::test]
async fn other_chats_mcp_calls_wait_and_keep_the_window_closed_while_they_run() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    // A call that drives a program here, such as an editor through unreal-mcp, runs while the
    // reservation begins; one of claude.ai's connectors runs elsewhere.
    let (editor, edited) = mcp_call("e1", "mcp__unreal-mcp__execute_python");
    let (linear, _) = mcp_call("l1", "mcp__claude_ai_Linear__list_issues");
    assert_eq!(editor.connected(), Some(("unreal-mcp", "execute_python")));
    broker.tool("run-ui", &editor);
    broker.tool("run-ui", &linear);
    broker.reserve("run-bench", "bench", "Benchmark", None);
    let view = &broker.snapshot().reservations[0];
    assert_eq!(view.phase, "draining");
    assert_eq!(view.waiting_for.len(), 1);
    assert_eq!(view.waiting_for[0].label, "execute_python of unreal-mcp");
    broker.tool("run-ui", &edited);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    // New calls wait like commands, but for the holder's own, Agent Studio's and connectors'.
    let reason = broker
        .gate_call("ui", "unreal-mcp", "execute_python", None, "pc_wait")
        .unwrap();
    assert!(reason.starts_with("This tool call did not run: the chat \"Chunk benchmark\""));
    assert!(reason.contains("then make the same call again"), "{reason}");
    assert!(broker
        .gate_call("bench", "unreal-mcp", "execute_python", None, "pc_wait")
        .is_none());
    for server in ["agent_studio", "claude_ai_Linear", "codex_apps"] {
        assert!(broker
            .gate_call("ui", server, "list_issues", None, "pc_wait")
            .is_none());
    }
    let report = broker.release("bench").unwrap();
    assert!(
        report.text.contains("1 command or tool call waited"),
        "{}",
        report.text
    );
    // Agent Studio's own tools are no MCP server's.
    let (own, _) = mcp_call("s1", "mcp__agent_studio__pc_status");
    assert_eq!(own.connected(), None);
}

#[test]
fn held_time_goes_to_what_kept_the_window_closed() {
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let span = |label: &str, from: u64, until: u64| Span {
        key: label.into(),
        conversation: "ui".into(),
        label: label.into(),
        background: false,
        idle: false,
        woke: false,
        from: at(from),
        until: Some(at(until)),
        older: true,
        let_in: false,
    };
    let mut reservation = Reservation {
        agent: None,
        id: "pc-1".into(),
        conversation: "bench".into(),
        run_id: "run".into(),
        purpose: "Benchmark".into(),
        scope: Scope::Computer,
        minutes: None,
        asked: t0,
        asked_at: 0,
        first: Some(t0),
        holding: Some(at(3)),
        lets: Lets::default(),
        rounds: HashMap::new(),
        round: 1,
        age: None,
        seen: HashMap::new(),
        ended: HashMap::new(),
        looked: HashMap::new(),
        had_opened: true,
        opened: Some(at(6)),
        opened_at: None,
        told: None,
        own_heard: None,
        blockers: vec![span("build", 0, 4), span("cook", 2, 6)],
        others: vec![],
        refused: 0,
        refused_calls: HashSet::new(),
        wanted: HashMap::new(),
        asks: vec![],
        stopped: vec![],
        frozen: vec![],
        measure: machine::Window::default(),
        stuck: Stuck::default(),
    };
    let waits = vec![
        Wait {
            id: 1,
            conversation: "other".into(),
            from: at(1),
            until: Some(at(8)),
        },
        // The holder's own waits never count.
        Wait {
            id: 2,
            conversation: "bench".into(),
            from: at(0),
            until: Some(at(8)),
        },
    ];
    let causes = |held: &Held| -> Vec<(String, u64)> {
        let each = held.causes.iter();
        each.map(|(_, label, time)| (label.clone(), time.as_secs()))
            .collect()
    };
    let shared = held(&reservation, &waits, at(10));
    assert_eq!(shared.chats, 1);
    assert_eq!(shared.total, Duration::from_secs(7));
    // 1–2 the build alone, 2–4 both, 4–6 the cook alone; 6–8 the window itself.
    assert_eq!(causes(&shared), [("cook".into(), 3), ("build".into(), 2)]);
    // A cook let in since others were held kept nothing closed until the build had ended.
    reservation.holding = Some(at(1));
    reservation.blockers[1].older = false;
    let later = held(&reservation, &waits, at(10));
    assert_eq!(later.total, Duration::from_secs(7));
    assert_eq!(causes(&later), [("build".into(), 3), ("cook".into(), 2)]);
}

#[test]
fn durations_read_as_the_app_writes_them() {
    assert_eq!(duration(Duration::from_millis(4_640)), "4.6s");
    assert_eq!(duration(Duration::from_millis(59_990)), "59.9s");
    assert_eq!(duration(Duration::from_secs(60)), "1m 0s");
    assert_eq!(duration(Duration::from_secs(28 * 60 + 31)), "28m 31s");
    assert_eq!(
        duration(Duration::from_secs(3600 + 7 * 60 + 32)),
        "1h 7m 32s"
    );
}

#[test]
fn labels_name_a_call_by_its_description_and_command() {
    let mut decoder = ToolDecoder::default();
    let tool = decoder
        .decode(
            "claude",
            &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"t","name":"Bash","input":{"command":"\n  RunUAT.bat BuildCookRun -project=game.uproject\nnext line","description":"Cook the game"}}]}}),
        )
        .pop()
        .unwrap();
    assert_eq!(
        label_of(&tool),
        "Cook the game `RunUAT.bat BuildCookRun -project=game.uproject`"
    );
    assert_eq!(shortened("abcdef", 3), "abc…");
    assert_eq!(shortened("ab", 3), "ab");
}

#[tokio::test]
async fn a_chat_asked_to_hand_over_works_on_and_the_window_waits_for_it() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    broker.attach("run-ui", "ui", None);
    broker.reserve("run-bench", "bench", "Benchmark", None);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    // Only the chat holding the computer asks another to hand over.
    let refused = broker
        .message("ui", "bench", "Mine first", true)
        .unwrap_err();
    assert!(
        refused.starts_with("Only the chat holding the computer"),
        "{refused}"
    );
    let sent = broker
        .message(
            "bench",
            "Fix inventory UI",
            "Close the editor once you are done.",
            true,
        )
        .unwrap();
    assert!(
        sent.contains("Your window stays closed until it hands over"),
        "{sent}"
    );
    // The open window closes again until it does.
    let view = &broker.snapshot().reservations[0];
    assert_eq!(view.phase, "draining");
    assert_eq!(view.waiting_for[0].conversation_id, "ui");
    assert_eq!(view.waiting_for[0].label, HANDING_OVER);
    // Its commands still run; other chats' wait.
    assert!(broker.gate("ui", "cargo build", None, "pc_wait").is_none());
    assert!(broker
        .gate("other", "cargo build", None, "pc_wait")
        .is_some());
    // A chat waiting for the computer reads the request at once.
    let read = broker
        .wait("ui", &CancellationToken::new(), &quiet)
        .await
        .unwrap();
    assert!(
        read.starts_with("The chat \"Chunk benchmark\" (id bench), another agent working on this computer (not the user), holds it for a performance measurement (Benchmark) and asks you to hand over what you hold: Close the editor once you are done."),
        "{read}"
    );
    assert!(
        read.ends_with(
            "Your commands and tool calls run again until you hand over with pc_release."
        ),
        "{read}"
    );
    let status = broker.status("bench", None);
    assert!(
        status.contains("Asked the chat \"Fix inventory UI\" (id ui) to hand over: it read the request and has not handed over yet."),
        "{status}"
    );
    // Handing over opens the window, and its commands wait from then on.
    let handed = broker.hand_over("ui").await.unwrap().unwrap();
    assert!(
        handed.starts_with("Handed over to the chat \"Chunk benchmark\" (id bench) for its measurement (Benchmark). This chat left nothing running. From now on your commands and MCP tool calls wait"),
        "{handed}"
    );
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    assert!(broker.gate("ui", "cargo build", None, "pc_wait").is_some());
    assert!(broker.hand_over("ui").await.is_none());
    let report = broker.release("bench").unwrap();
    assert!(
        report
            .text
            .contains("Before it opened: the chat \"Fix inventory UI\" handing over for"),
        "{}",
        report.text
    );
    assert!(
        report
            .text
            .contains("Asked the chat \"Fix inventory UI\" to hand over: it handed over"),
        "{}",
        report.text
    );
    assert_eq!(report.record["asks"][0]["ended"], HANDED_OVER);
    assert_eq!(report.record["asks"][0]["conversationId"], "ui");
}

#[tokio::test]
async fn an_ask_ends_with_the_reply_and_a_message_it_never_read_goes_back() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    broker
        .message("bench", "ui", "Hand over, please.", true)
        .unwrap();
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    broker.run_ended("run-ui");
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    let notice = broker.deliver("bench").unwrap();
    assert!(
        notice.starts_with(
            "Agent Studio: Your message to the chat \"Fix inventory UI\" (id ui) was not read: its reply ended first. pc_status lists what it left running, which pc_stop stops.\n\n"
        ),
        "{notice}"
    );
    // Its window opened meanwhile, which its agent, not waiting in pc_wait, hears with it.
    assert!(
        notice.ends_with(
            "Agent Studio: The window of your reservation (Benchmark) is open: no other chat runs busy work now, and their new commands and MCP tool calls wait until you call pc_release. Run every measured run of the series now, then release at once."
        ),
        "{notice}"
    );
    let report = broker.release("bench").unwrap();
    assert!(
        report
            .text
            .contains("Asked the chat \"Fix inventory UI\" to hand over: its reply ended"),
        "{}",
        report.text
    );
    assert_eq!(report.record["asks"][0]["ended"], REPLY_ENDED);
}

#[tokio::test]
async fn a_chat_that_read_an_ask_hears_when_the_measurement_no_longer_needs_it() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    broker
        .message("bench", "ui", "Hand over, please.", true)
        .unwrap();
    assert!(broker.deliver("ui").is_some());
    broker.release("bench");
    let notice = broker.deliver("ui").unwrap();
    assert!(
        notice.ends_with("no longer needs you to hand over: its measurement ended."),
        "{notice}"
    );
}

#[tokio::test]
async fn a_message_ends_a_wait_and_says_where_the_computer_stands() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("ui", &CancellationToken::new(), &quiet).await })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!waiting.is_finished());
    broker
        .message("bench", "ui", "About ten minutes.", false)
        .unwrap();
    let read = waiting.await.unwrap().unwrap();
    assert!(read.contains("About ten minutes."), "{read}");
    assert!(
        read.ends_with(
            "The computer is still reserved: call pc_wait again before running what waits for it."
        ),
        "{read}"
    );
    // Read once.
    assert!(broker.deliver("ui").is_none());
}

/// The app finds the chat a message goes to and asks whether that replies here (started_chats/rest.rs), and
/// leaves a job's name to the broker, which says that jobs read none (`workflow_calls::Session::for_a_chat`).
#[tokio::test]
async fn whether_a_chat_replies_here_goes_by_its_id_and_a_job_is_told_by_its_name() {
    let broker = broker_with(vec![], None);
    let job = "workflow:run-1:job-1";
    for (run, chat) in [("run-ui", "ui"), ("run-job", job)] {
        assert!(!broker.replies(chat));
        broker.run_started(run, chat);
        assert!(broker.replies(chat));
    }
    assert!(!broker.replies("UI") && !broker.replies("nobody"));
    assert!(broker.names_a_job(job));
    assert!(!broker.names_a_job("ui") && !broker.names_a_job("nobody"));
    broker.run_ended("run-ui");
    assert!(!broker.replies("ui"));
}

/// Messages chats send each other show in the window until their readers read them, so the
/// sidebar can show each travel from its sender's row to its reader's (requested 2026-12-06).
#[tokio::test]
async fn the_window_shows_a_chats_message_until_its_reader_reads_it() {
    let published = Arc::new(Mutex::new(vec![]));
    let record = published.clone();
    let broker = Broker::new(
        Box::new(move |snapshot: &Snapshot| record.lock().unwrap().push(snapshot.messages.clone())),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    let last = || published.lock().unwrap().last().cloned();
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    broker
        .message("bench", "ui", "About ten minutes.", false)
        .unwrap();
    let mail = broker.snapshot().messages;
    assert_eq!(mail.len(), 1);
    assert_eq!(
        (
            mail[0].from.as_str(),
            mail[0].to.as_str(),
            mail[0].hand_over
        ),
        ("bench", "ui", false)
    );
    assert!(mail[0].sent_at > 0);
    assert_eq!(last(), Some(mail.clone()));
    // Its reader's next tool call reads it, and it leaves the window.
    assert!(broker.deliver("ui").is_some());
    assert!(broker.snapshot().messages.is_empty());
    assert_eq!(last(), Some(vec![]));
    // One its reader never reads leaves once the reader's reply ends, and the notice its sender
    // hears instead is Agent Studio's, which the window does not show.
    broker.message("ui", "bench", "Done yet?", false).unwrap();
    let unread = broker.snapshot().messages;
    assert!(unread[0].id > mail[0].id);
    broker.run_ended("run-bench");
    assert!(broker.snapshot().messages.is_empty());
    assert_eq!(last(), Some(vec![]));
    assert!(broker.deliver("ui").unwrap().contains("was not read"));
}

#[tokio::test]
async fn only_what_a_chat_that_no_longer_replies_left_running_is_stopped() {
    let background = vec![BackgroundWork {
        conversation: "srv".into(),
        id: "claude:server".into(),
        label: "npm run dev".into(),
        ..Default::default()
    }];
    let broker = broker_with(background, None);
    let released = Arc::new(Mutex::new(vec![]));
    let record = released.clone();
    broker.set_release(Box::new(move |conversation| {
        record.lock().unwrap().push(conversation);
        Box::pin(async { true })
    }));
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    // A chat that replies hands over instead.
    let replying = broker.stop("bench", "ui", &[7], false).await.unwrap_err();
    assert!(
        replying.contains("is replying now: ask it to hand over"),
        "{replying}"
    );
    // A chat's own background work is its own to stop.
    let own = broker.stop("bench", "bench", &[], true).await.unwrap_err();
    assert!(
        own.starts_with("Stop this chat's own background work"),
        "{own}"
    );
    let nothing = broker.stop("bench", "srv", &[], false).await.unwrap_err();
    assert!(
        nothing.starts_with("Name the programs to stop"),
        "{nothing}"
    );
    let unknown = broker
        .stop("bench", "srv", &[4242], false)
        .await
        .unwrap_err();
    assert_eq!(
        unknown,
        "Another chat (id srv) left no program 4242 running. It left none."
    );
    // Its background work stops with its CLI.
    let stopped = broker.stop("bench", "srv", &[], true).await.unwrap();
    assert_eq!(
        stopped,
        "Its background work stopped with its CLI, which starts again with its next reply."
    );
    assert_eq!(*released.lock().unwrap(), ["srv"]);
    // What a chat stopped before reserving belongs to the reservation it makes next.
    broker.reserve("run-bench", "bench", "Benchmark", None);
    let report = broker.release("bench").unwrap();
    assert!(
        report.text.contains(
            "This chat stopped what another chat left running: its background work stopped with its CLI."
        ),
        "{}",
        report.text
    );
    assert_eq!(report.record["stopped"][0]["background"], true);
    assert_eq!(report.record["stopped"][0]["conversationId"], "srv");
}

/// A chat's CLI whose command started a program and let it go, as an editor started from a
/// command is: the program stays in the chat's job, outside its CLI's tree.
#[cfg(windows)]
#[tokio::test]
async fn handing_over_ends_the_programs_a_chat_left_running() {
    use std::os::windows::process::CommandExt;
    let broker = broker_with(vec![], None);
    let mut cli = std::process::Command::new("cmd.exe");
    cli.raw_arg("/C \"cmd /C start /B ping -n 120 127.0.0.1 >NUL & ping -n 120 127.0.0.2 >NUL\"")
        .stdout(std::process::Stdio::null())
        .creation_flags(0x08000000);
    let mut cli = tokio::process::Command::from(cli).spawn().unwrap();
    broker.jobs.adopt("ui", &cli, None);
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    let mut left = vec![];
    for _ in 0..100 {
        left = programs::now(broker.jobs.members())
            .await
            .remove("ui")
            .unwrap_or_default();
        if !left.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].name.to_lowercase(), "ping.exe");
    assert!(!left[0].window);
    // The chat measuring reads it, with what to do about it.
    let now = machine::now(broker.jobs.members()).await.unwrap();
    let status = broker.status("bench", Some(&now));
    assert!(
        status.contains(&format!(
            "- the chat \"Fix inventory UI\" (id ui), replying (to have them closed, ask it to hand over with chat_message and hand_over: true): {} (program {}), ",
            left[0].name, left[0].pid
        )),
        "{status}"
    );
    broker.reserve("run-bench", "bench", "Benchmark", None);
    broker
        .message("bench", "ui", "Hand over, please.", true)
        .unwrap();
    let handed = broker.hand_over("ui").await.unwrap().unwrap();
    assert!(
        handed
            .to_lowercase()
            .contains("what this chat left running: ping.exe ended."),
        "{handed}"
    );
    assert!(programs::now(broker.jobs.members())
        .await
        .remove("ui")
        .unwrap_or_default()
        .is_empty());
    let report = broker.release("bench").unwrap();
    assert_eq!(report.record["asks"][0]["programs"][0]["outcome"], "ended");
    crate::runner::kill_tree(&mut cli).await;
}

/// A chat's CLI running `command` through a command of its own.
#[cfg(windows)]
fn cli_running(command: &str) -> tokio::process::Child {
    use std::os::windows::process::CommandExt;
    let mut cli = std::process::Command::new("cmd.exe");
    cli.raw_arg(format!("/C cmd /C \"{command}\""))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .creation_flags(0x08000000);
    tokio::process::Command::from(cli).spawn().unwrap()
}

/// Background work a chat started, which says that it runs, and starts a ping once it `goes_on`.
#[cfg(windows)]
const BACKGROUND: &str = "echo ready & set /p go= & ping -n 2 127.0.0.2 >NUL";
#[cfg(windows)]
async fn is_ready(cli: &mut tokio::process::Child) {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut said = BufReader::new(cli.stdout.take().unwrap()).lines();
    assert!(said.next_line().await.unwrap().is_some());
}
#[cfg(windows)]
async fn goes_on(cli: &mut tokio::process::Child) {
    use tokio::io::AsyncWriteExt;
    let input = cli.stdin.as_mut().unwrap();
    input.write_all(b"go\r\n").await.unwrap();
}

/// Waits until that is so, however late a full computer gets to it.
async fn until(what: &str, is_so: impl Fn() -> bool) {
    for _ in 0..400 {
        if is_so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never: {what}");
}

#[cfg(windows)]
async fn ends_within(child: &mut tokio::process::Child, time: Duration) -> bool {
    tokio::time::timeout(time, child.wait()).await.is_ok()
}

/// How long what comes or ends by itself may take here: on a full computer a program of a second took more
/// than ten.
const IN_TIME: Duration = Duration::from_secs(60);

/// Waits until `there`, and fails with what `missing` says where that never comes.
async fn comes(there: impl Fn() -> bool, missing: impl Fn() -> String) {
    let asked = Instant::now();
    while !there() {
        assert!(asked.elapsed() < IN_TIME, "{}", missing());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// What work a chat that no longer replies began before the window opened starts while another
/// chat measures waits, frozen at birth, until the measurement ends.
#[cfg(windows)]
#[tokio::test]
async fn a_process_a_chat_s_work_starts_while_another_measures_waits_for_the_measurement() {
    let broker = broker_with(vec![], None);
    let folder = tempfile::tempdir().unwrap();
    let (runs, stop) = (folder.path().join("runs"), folder.path().join("stop"));
    // Ping after ping until it is told to stop, so that one begins beside the window however late that opens.
    let mut cli = cli_running(&format!(
        "type NUL > \"{}\" & for /L %i in (1,1,60) do @if not exist \"{}\" ping -n 2 127.0.0.1 >NUL",
        runs.display(),
        stop.display()
    ));
    broker.jobs.adopt("ui", &cli, None);
    comes(|| runs.exists(), || "it never ran".into()).await;
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    let status = || broker.status("bench", None).to_lowercase();
    let waits = "processes other chats' programs started while your window is open wait for it to end: ping.exe (the chat \"fix inventory ui\")";
    comes(|| status().contains(waits), status).await;
    // It takes a second, and is held past three.
    std::fs::write(&stop, "").unwrap();
    assert!(!ends_within(&mut cli, Duration::from_secs(3)).await);
    let report = broker.release("bench").unwrap();
    assert!(
        report.text.to_lowercase().contains(
            "processes other chats' programs started while the window was open waited for it to end: ping.exe (the chat \"fix inventory ui\")."
        ),
        "{}",
        report.text
    );
    assert_eq!(report.record["frozen"][0]["conversationId"], "ui");
    assert_eq!(report.record["frozen"][0]["processes"], 1);
    // Released, the ping finishes.
    assert!(ends_within(&mut cli, IN_TIME).await);
}

/// A replying chat's commands are its gate's to hold, and what a chat's CLI starts itself while
/// another measures, such as an MCP server, is its own: both run.
#[cfg(windows)]
#[tokio::test]
async fn what_a_chat_s_cli_starts_runs_while_another_measures() {
    let broker = broker_with(vec![], None);
    let mut replying = cli_running(BACKGROUND);
    broker.jobs.adopt("ui", &replying, None);
    broker.run_started("run-ui", "ui");
    is_ready(&mut replying).await;
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    goes_on(&mut replying).await;
    let mut started = cli_running("ping -n 2 127.0.0.1 >NUL");
    broker.jobs.adopt("srv", &started, None);
    assert!(ends_within(&mut replying, IN_TIME).await);
    assert!(ends_within(&mut started, IN_TIME).await);
    let report = broker.release("bench").unwrap();
    assert_eq!(report.record["frozen"].as_array().map(Vec::len), Some(0));
}

/// So do they through Git Bash, whose programs start theirs from copies of themselves that end as
/// they begin: what a script there starts still comes from the chat's CLI.
#[cfg(windows)]
#[tokio::test]
async fn what_a_replying_chat_runs_in_git_bash_goes_on_while_another_measures() {
    use std::os::windows::process::CommandExt;
    let Some(bash) = crate::console::installed_git_bash() else {
        eprintln!("Git for Windows is not installed: nothing to check");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    write(
        "script.sh",
        "#!/usr/bin/env bash\nping -n 2 127.0.0.1 > /dev/null\ntrue\n",
    );
    let command = write("command.sh", "sleep 2\n./script.sh | cat\n");
    let mut cli = std::process::Command::new("cmd.exe");
    cli.raw_arg(format!(
        "/S /C \"\"{}\" \"{}\"\"",
        bash.display(),
        command.display()
    ))
    .current_dir(folder.path())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null())
    .creation_flags(0x08000000);
    let mut cli = tokio::process::Command::from(cli).spawn().unwrap();
    let broker = broker_with(vec![], None);
    broker.jobs.adopt("ui", &cli, None);
    broker.run_started("run-ui", "ui");
    tokio::time::sleep(Duration::from_millis(500)).await;
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    assert!(ends_within(&mut cli, IN_TIME).await);
    let report = broker.release("bench").unwrap();
    assert_eq!(report.record["frozen"].as_array().map(Vec::len), Some(0));
}

fn reading(
    at: Instant,
    total_ms: u64,
    cores: u32,
    free: u64,
    processes: Vec<machine::Process>,
) -> machine::Reading {
    machine::Reading {
        at,
        busy_ms: 0,
        total_ms,
        memory_total: 64 << 30,
        memory_available: free,
        commit_available: Some(free),
        cores,
        processes,
    }
}
/// Eight cores, one build at a time, and room for it.
/// Memory for one build at a time, since one beside it needs `builds::BESIDE_FREE`.
pub(super) fn room_for_one() -> Option<machine::Reading> {
    Some(reading(Instant::now(), 0, 32, 9 << 30, vec![]))
}
/// What work that asks finds with `free` memory and no build running.
pub(super) fn free_room(free: u64) -> Room {
    Room::new(0, Some(free), Some(free), 32)
}
/// What a build of a kind that takes `bytes` without straying usually takes.
fn steady(bytes: u64) -> Usual {
    Usual {
        bytes,
        spread: 0,
        threads: 0,
        measured: true,
    }
}
/// Thirty-two cores with little memory left.
pub(super) fn little_memory() -> Option<machine::Reading> {
    Some(reading(Instant::now(), 0, 32, 6 << 30, vec![]))
}
/// Thirty-two cores with room.
pub(super) fn roomy() -> Option<machine::Reading> {
    Some(reading(Instant::now(), 0, 32, 40 << 30, vec![]))
}

/// What a wait told its reply, in order.
pub(super) type Told = Arc<Mutex<Vec<Option<&'static str>>>>;

/// What a wait told its reply it waits for, in order.
pub(super) fn heard() -> (Told, impl Fn(Option<&'static str>) + Send + Sync + 'static) {
    let heard = Arc::new(Mutex::new(vec![]));
    let tell = heard.clone();
    (heard, move |reason| tell.lock().unwrap().push(reason))
}

#[tokio::test]
async fn a_reservation_waits_for_a_lull_before_it_holds_other_chats() {
    let broker = lulling(vec![], None);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "Build.bat BluevoxEditor Win64 Development");
    broker.tool("run-ui", &build);
    let text = broker.reserve("run-bench", "bench", "Frame timing", None);
    assert!(
        text.starts_with("Reserved: your window opens at the first moment no other chat runs"),
        "{text}"
    );
    assert!(text.contains("within 3m 0s"), "{text}");
    let view = &broker.snapshot().reservations[0];
    assert_eq!(view.phase, "lull");
    assert!(view
        .holds_at
        .is_some_and(|at| at >= view.asked_at + 180_000));
    // Other chats work on meanwhile, and their waits return at once.
    assert!(broker.gate("ui", "npm test", None, "pc_wait").is_none());
    let free = broker
        .wait("ui", &CancellationToken::new(), &quiet)
        .await
        .unwrap();
    assert!(
        free.starts_with("A measurement waits for a moment"),
        "{free}"
    );
    let status = broker.status("ui", None);
    assert!(
        status.contains("waits for a moment when no other chat runs heavy work"),
        "{status}"
    );
    // The first moment nothing runs, the window opens and holds their new work.
    broker.tool("run-ui", &built);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    assert!(broker.gate("ui", "npm test", None, "pc_wait").is_some());
    let report = broker.release("bench").unwrap();
    assert!(
        report
            .text
            .contains("at a moment no other chat ran heavy work"),
        "{}",
        report.text
    );
    assert!(
        report
            .text
            .contains("Measurement: clean, no other heavy work ran"),
        "{}",
        report.text
    );
    assert_eq!(report.record["contaminated"], false);
}

#[tokio::test]
async fn without_a_lull_in_time_a_reservation_holds_other_chats_new_work() {
    let broker = lulling(vec![], None);
    // 30 milliseconds.
    broker
        .set_settings(Settings {
            lull_minutes: 0.0005,
            ..Default::default()
        })
        .unwrap();
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "Build.bat BluevoxEditor Win64 Development");
    broker.tool("run-ui", &build);
    broker.reserve("run-bench", "bench", "Frame timing", None);
    assert_eq!(broker.snapshot().reservations[0].phase, "lull");
    assert!(broker.gate("ui", "npm test", None, "pc_wait").is_none());
    tokio::time::sleep(Duration::from_millis(80)).await;
    broker.changed();
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    assert!(broker.gate("ui", "npm test", None, "pc_wait").is_some());
    broker.tool("run-ui", &built);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    let report = broker.release("bench").unwrap();
    assert!(
        report.text.contains("waiting for a lull, then"),
        "{}",
        report.text
    );
    assert!(report.record["lullMs"].as_u64().unwrap() >= 30);
    // A wait is a number of minutes, zero or more.
    assert!(broker
        .set_settings(Settings {
            lull_minutes: -1.0,
            ..Default::default()
        })
        .is_err());
    assert!(broker
        .set_settings(Settings {
            lull_minutes: f64::NAN,
            ..Default::default()
        })
        .is_err());
}

#[tokio::test]
async fn the_setting_is_kept_beside_the_history() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("reservations").join("history.jsonl");
    let broker = lulling(vec![], Some(history.clone()));
    assert_eq!(broker.settings(), Settings::default());
    assert_eq!(Settings::default().lull_minutes, 3.0);
    broker
        .set_settings(Settings {
            lull_minutes: 10.0,
            ..Default::default()
        })
        .unwrap();
    let again = lulling(vec![], Some(history));
    assert_eq!(again.settings().lull_minutes, 10.0);
}

#[tokio::test]
async fn a_measurement_beside_other_heavy_work_says_so_and_whose() {
    let broker = broker_with(vec![], None);
    broker.reserve("run-bench", "bench", "Frame timing", None);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    // A command another chat runs anyway, such as a Codex chat's without its gate.
    broker.run_started("run-codex", "codex");
    let (test, _) = command("test", "npm test");
    broker.tool("run-codex", &test);
    // And a program of the user's, busy over two readings of four cores.
    {
        let members = jobs::Members::default();
        let start = Instant::now();
        let mut state = broker.lock();
        for (second, chrome) in [(0, 0), (2, 3_000), (4, 6_000)] {
            let processes = vec![machine::Process {
                pid: 20,
                parent: 1,
                name: "chrome.exe".into(),
                cpu_ms: chrome,
                memory: 1 << 30,
                private: 1 << 30,
                began: 20,
                system: false,
                wants: None,
            }];
            let r = reading(
                start + Duration::from_secs(second),
                second * 4_000,
                4,
                32 << 30,
                processes,
            );
            let owners = machine::Owners::new(&r, &members, 1);
            state.queue[0].measure.add(r, &owners, "bench", false);
        }
    }
    tokio::time::sleep(Duration::from_millis(10)).await;
    let report = broker.release("bench").unwrap();
    assert!(
        report.text.contains(
            "Measurement: ran beside other heavy work, so its numbers may be off: another chat ran `npm test` for"
        ),
        "{}",
        report.text
    );
    assert!(
        report
            .text
            .contains("programs of yours (chrome.exe) at 38% of the CPU, 38% at most, for 4.0s"),
        "{}",
        report.text
    );
    assert!(
        report
            .text
            .ends_with("Tell the user, and offer to measure again.")
            || report
                .text
                .contains("Tell the user, and offer to measure again.\n"),
        "{}",
        report.text
    );
    assert_eq!(report.record["contaminated"], true);
    assert_eq!(report.record["ranBeside"][0]["conversationId"], "codex");
    assert_eq!(report.record["ranBeside"][1]["owner"], "user");
    assert_eq!(report.record["ranBeside"][1]["name"], "chrome.exe");
    // A reservation whose window never opened measured nothing.
    broker.run_started("run-ui", "ui");
    let (build, _) = command("build", "Build.bat Game Win64 Shipping");
    broker.tool("run-ui", &build);
    broker.reserve("run-bench", "bench", "Frame timing", None);
    let unopened = broker.release("bench").unwrap();
    assert!(!unopened.text.contains("Measurement:"), "{}", unopened.text);
    assert!(unopened.record["contaminated"].is_null());
}

/// Settles the first reservation as it stands at `now`.
fn settle_at(broker: &Broker, now: Instant) {
    let mut state = broker.lock();
    let items = items(&state, &[], now);
    settle(&mut state, &items, now, broker.settings().lull());
}

/// A reading of `chat`'s work on this computer, `cores` busy from `from` to `until`.
fn read_work(broker: &Broker, chat: &str, cores: f64, from: Instant, until: Instant) {
    let mut state = broker.lock();
    let work = HashMap::from([(chat.to_string(), cores)]);
    heard_work(&mut state, false, [chat.to_string()], &work, from, until);
}

/// Ends the first reservation at `now`, as releasing it does, on a test's own timeline.
fn release_at(broker: &Broker, now: Instant) -> Report {
    let mut state = broker.lock();
    broker.end(&mut state, 0, now, "release")
}

#[tokio::test]
async fn idle_work_never_keeps_a_window_closed_and_stays_out_of_its_measurement() {
    let broker = lulling(vec![], None);
    broker.run_started("run-ui", "ui");
    let (watch, _) = command(
        "watch",
        "python3 watch-pr-comments.py 5201 --max-hours 3 --poll 90",
    );
    broker.tool("run-ui", &watch);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    assert_eq!(broker.snapshot().reservations[0].phase, "lull");
    // A reading that found the watcher busy, then idle ones: the window waits until it has
    // stayed idle for ten seconds.
    read_work(&broker, "ui", 0.6, t0, at(2));
    read_work(&broker, "ui", 0.01, at(2), at(4));
    settle_at(&broker, at(4));
    assert_eq!(broker.snapshot().reservations[0].phase, "lull");
    for second in [6, 8, 10, 12] {
        read_work(&broker, "ui", 0.0, at(second - 2), at(second));
    }
    {
        let state = broker.lock();
        let standing = broker.standing(&state, "bench", &items(&state, &[], at(12)));
        assert!(
            standing.contains("Idle in other chats (the window does not wait for these while they stay idle):\n- the chat \"Fix inventory UI\": `python3 watch-pr-comments.py"),
            "{standing}"
        );
    }
    settle_at(&broker, at(12));
    let view = &broker.snapshot().reservations[0];
    assert_eq!(view.phase, "open");
    assert!(view.waiting_for.is_empty());
    // It stays idle while the window is open, so the measurement is clean.
    read_work(&broker, "ui", 0.0, at(12), at(14));
    settle_at(&broker, at(14));
    let report = release_at(&broker, at(16));
    assert!(
        report.text.contains(
            "It opened beside other chats' work that stayed idle: the chat \"Fix inventory UI\" `python3 watch-pr-comments.py"
        ),
        "{}",
        report.text
    );
    assert!(
        report
            .text
            .contains("Measurement: clean, no other heavy work ran"),
        "{}",
        report.text
    );
    assert_eq!(report.record["contaminated"], false);
    assert_eq!(report.record["idle"][0]["conversationId"], "ui");
    assert_eq!(report.record["idle"][0]["ms"], 4_000);
    assert_eq!(report.record["others"].as_array().map(Vec::len), Some(0));
    // pc_status says which of other chats' work is idle.
    broker.run_started("run-x", "x");
    let (serve, _) = command("serve", "npm run dev");
    broker.tool("run-x", &serve);
    let now = Instant::now();
    let earlier = now.checked_sub(Duration::from_secs(12)).unwrap_or(now);
    read_work(&broker, "x", 0.0, earlier, now);
    // As long as it has run.
    broker.lock().began.clear();
    let status = broker.status("bench", None);
    assert!(
        status.contains("`npm run dev` (idle, so a reservation's window does not wait for it)"),
        "{status}"
    );
}

#[tokio::test]
async fn idle_work_that_wakes_while_a_window_is_open_ran_beside_it() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let (serve, _) = command("serve", "npm run dev");
    broker.tool("run-ui", &serve);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    for second in [2, 4, 6, 8, 10, 12] {
        read_work(&broker, "ui", 0.02, at(second - 2), at(second));
    }
    settle_at(&broker, at(12));
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    // Then it works: it ran beside the measurement.
    read_work(&broker, "ui", 1.5, at(12), at(14));
    settle_at(&broker, at(14));
    let report = release_at(&broker, at(16));
    assert!(
        report.text.contains(
            "Other chats' work that ran during it anyway: the chat \"Fix inventory UI\" `npm run dev`"
        ),
        "{}",
        report.text
    );
    assert!(
        report.text.contains(
            "Measurement: ran beside other heavy work, so its numbers may be off: the chat \"Fix inventory UI\" ran `npm run dev`"
        ),
        "{}",
        report.text
    );
    assert_eq!(report.record["contaminated"], true);
}

#[tokio::test]
async fn a_wsl_chat_s_work_is_idle_only_by_fresh_readings_inside_wsl() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let (watch, _) = command("watch", "python3 watch.py");
    broker.tool("run-ui", &watch);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    broker.lock().in_wsl.insert("ui".into());
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let inside = |cores: Option<f64>, from: u64, until: u64| {
        let mut state = broker.lock();
        let work: HashMap<String, f64> = cores.map(|c| ("ui".to_string(), c)).into_iter().collect();
        heard_work(
            &mut state,
            true,
            ["ui".to_string()],
            &work,
            at(from),
            at(until),
        );
    };
    // This computer sees only the chat's wsl.exe, which does nothing.
    for second in (2..=16).step_by(2) {
        read_work(&broker, "ui", 0.0, at(second - 2), at(second));
    }
    settle_at(&broker, at(16));
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    // Inside WSL: a reading that found it busy, one that could not read it, which tells nothing,
    // then an idle one.
    inside(Some(0.6), 0, 5);
    inside(None, 5, 9);
    inside(Some(0.03), 9, 13);
    settle_at(&broker, at(14));
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    // Readings that stopped coming tell nothing.
    settle_at(&broker, at(40));
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    // Once both have found it idle for ten seconds, the window opens.
    for second in (42..=52).step_by(2) {
        read_work(&broker, "ui", 0.0, at(second - 2), at(second));
        inside(Some(0.03), second - 2, second);
    }
    settle_at(&broker, at(52));
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
}

#[tokio::test]
async fn an_open_window_reads_inside_wsl_only_the_idle_work_it_opened_beside_and_rarely() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let (watch, _) = command("watch", "python3 watch.py");
    broker.tool("run-ui", &watch);
    broker.run_started("run-api", "api");
    let (test, tested) = command("test", "npm test");
    broker.tool("run-api", &test);
    broker.run_started("run-bench", "bench");
    let (own, _) = command("own", "cargo build");
    broker.tool("run-bench", &own);
    broker.reserve("run-bench", "bench", "Frame timing", None);
    broker.lock().in_wsl.insert("ui".into());
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let wanted = |now: Instant| {
        let state = broker.lock();
        let items = items(&state, &[], now);
        let mut wanted: Vec<String> = wanted_inside(&state, &items, now).into_iter().collect();
        wanted.sort();
        wanted
    };
    // While the window waits: every other chat with work in progress, never the holder.
    assert_eq!(wanted(at(0)), ["api", "ui"]);
    broker.lock().reading_wsl = true;
    assert!(wanted(at(0)).is_empty(), "one reading at a time");
    broker.lock().reading_wsl = false;
    // The tests end and the watcher stays idle: the window opens beside it.
    broker.tool("run-api", &tested);
    for second in (2..=12).step_by(2) {
        read_work(&broker, "ui", 0.0, at(second - 2), at(second));
        let mut state = broker.lock();
        let idle = HashMap::from([("ui".to_string(), 0.02)]);
        heard_work(
            &mut state,
            true,
            ["ui".to_string()],
            &idle,
            at(second - 2),
            at(second),
        );
    }
    settle_at(&broker, at(12));
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    // While it is open: the chat whose idle work it opened beside, every ten seconds.
    assert_eq!(wanted(at(12)), ["ui"]);
    broker.lock().read_wsl_at = Some(at(12));
    assert!(wanted(at(15)).is_empty());
    assert_eq!(wanted(at(22)), ["ui"]);
    // A reading inside WSL finds it working: it ran beside the measurement.
    {
        let mut state = broker.lock();
        let busy = HashMap::from([("ui".to_string(), 1.0)]);
        heard_work(&mut state, true, ["ui".to_string()], &busy, at(22), at(23));
    }
    settle_at(&broker, at(23));
    assert!(
        wanted(at(40)).is_empty(),
        "work that woke is no longer idle"
    );
    let report = release_at(&broker, at(25));
    assert!(
        report.text.contains(
            "Measurement: ran beside other heavy work, so its numbers may be off: the chat \"Fix inventory UI\" ran `python3 watch.py`"
        ),
        "{}",
        report.text
    );
    assert_eq!(report.record["contaminated"], true);
}

/// A broker whose first reservation, `bench`'s, waits for `ui`, a WSL chat whose command looks
/// for pull requests, as the workflow command that kept two windows closed on 2026-12-05 did.
fn waiting_on_wsl() -> Arc<Broker> {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let (look, _) = command("look", "gh api graphql -f query=@review-requests.graphql");
    broker.tool("run-ui", &look);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    broker.lock().in_wsl.insert("ui".into());
    broker
}

#[tokio::test]
async fn a_wsl_chat_s_work_is_judged_by_wsl_s_machine_when_no_reading_inside_answers() {
    let broker = waiting_on_wsl();
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let ubuntu = HashSet::from(["Ubuntu".to_string()]);
    // Every reading inside WSL gets no answer. This computer sees the chat's wsl.exe, idle, and
    // WSL's virtual machine.
    let read = |machine: f64, from: u64, until: u64| {
        read_work(&broker, "ui", 0.0, at(from), at(until));
        let mut state = broker.lock();
        heard_inside(
            &mut state,
            ["ui".to_string()],
            &HashMap::new(),
            &ubuntu,
            &ubuntu,
            at(from),
            at(until),
        );
        heard_machine(&mut state, machine, at(from), at(until));
    };
    // A busy machine leaves the chat's work untold: the window waits for it.
    for second in (2..=12).step_by(2) {
        read(0.6, second - 2, second);
    }
    settle_at(&broker, at(12));
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    // pc_status says the distribution gives no answer, and how its chats' work is judged then.
    let status = broker.status("bench", None);
    assert!(
        status.contains(
            "WSL's Ubuntu has not answered Agent Studio's readings of chats' work there for"
        ),
        "{status}"
    );
    assert!(
        status.contains("that work counts as idle while WSL's virtual machine, read on this computer, stays idle"),
        "{status}"
    );
    // Once the machine has kept under a quarter of a core for ten seconds, nothing inside it
    // worked more, and the window opens.
    for second in (14..=20).step_by(2) {
        read(0.08, second - 2, second);
    }
    settle_at(&broker, at(20));
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    read(0.08, 20, 22);
    settle_at(&broker, at(22));
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    // The distribution answers again: nothing says it is silent any more.
    {
        let mut state = broker.lock();
        let work = HashMap::from([("ui".to_string(), 0.02)]);
        heard_inside(
            &mut state,
            ["ui".to_string()],
            &work,
            &ubuntu,
            &HashSet::new(),
            at(22),
            at(23),
        );
    }
    let status = broker.status("bench", None);
    assert!(!status.contains("has not answered"), "{status}");
}

#[tokio::test]
async fn a_fresh_reading_inside_wsl_outweighs_wsl_s_machine() {
    let broker = waiting_on_wsl();
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let ubuntu = HashSet::from(["Ubuntu".to_string()]);
    let here = |from: u64, until: u64| {
        read_work(&broker, "ui", 0.0, at(from), at(until));
        heard_machine(&mut broker.lock(), 0.05, at(from), at(until));
    };
    for second in (2..=24).step_by(2) {
        here(second - 2, second);
    }
    // A reading inside WSL that answered found the chat's work busy: the window waits for it.
    {
        let mut state = broker.lock();
        let work = HashMap::from([("ui".to_string(), 0.9)]);
        heard_inside(
            &mut state,
            ["ui".to_string()],
            &work,
            &ubuntu,
            &HashSet::new(),
            at(20),
            at(21),
        );
    }
    settle_at(&broker, at(24));
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    // Once that reading is too old to tell, the machine judges the work again.
    for second in (26..=38).step_by(2) {
        here(second - 2, second);
    }
    settle_at(&broker, at(38));
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
}

#[tokio::test]
async fn the_holder_hears_what_its_closed_window_waits_for_and_may_wait_again() {
    let broker = broker_with(vec![], None);
    broker.lock().hold_report = Some(Duration::from_millis(150));
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    // Another chat's command waits meanwhile.
    assert!(broker.gate("api", "npm test", None, "pc_wait").is_some());
    let wait = || {
        let broker = broker.clone();
        async move {
            broker
                .wait("bench", &CancellationToken::new(), &quiet)
                .await
        }
    };
    let report = tokio::time::timeout(Duration::from_secs(10), wait())
        .await
        .expect("pc_wait reports while it holds the others")
        .unwrap();
    assert!(
        report.starts_with("Your window has not opened yet: for "),
        "{report}"
    );
    assert!(report.contains("(1 command refused, "), "{report}");
    assert!(
        report.contains("Call pc_wait again to keep waiting for it, or pc_release if the measurement can wait: the other chats go on"),
        "{report}"
    );
    assert!(
        report.contains("Still running in other chats (the window waits for these):\n- the chat \"Fix inventory UI\": `cargo build --release`"),
        "{report}"
    );
    // Nothing ended: it still holds the others, and a wait again returns once the window opens.
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    assert!(broker.gate("api", "npm test", None, "pc_wait").is_some());
    broker.lock().hold_report = Some(Duration::from_secs(60));
    let again = tokio::spawn(wait());
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!again.is_finished());
    broker.tool("run-ui", &built);
    let opened = again.await.unwrap().unwrap();
    assert!(opened.starts_with("The window is open"), "{opened}");
    // While a reservation only waits for a lull, it holds no one, and has nothing to report.
    let lulling = lulling(vec![], None);
    lulling.lock().hold_report = Some(Duration::from_millis(50));
    lulling.run_started("run-ui", "ui");
    lulling.tool("run-ui", &build);
    lulling.reserve("run-bench", "bench", "Frame timing", None);
    assert_eq!(lulling.snapshot().reservations[0].phase, "lull");
    let quiet_wait = tokio::time::timeout(
        Duration::from_millis(400),
        lulling.wait("bench", &CancellationToken::new(), &quiet),
    )
    .await;
    assert!(quiet_wait.is_err(), "{quiet_wait:?}");
}

/// What Claude Code prints of one message of `parent`'s agent (the chat's own without one) that
/// asks for `pc_wait` and then runs `command` as call `id`, which it holds back until the wait
/// ends: the command's record, then the same once the wait ended.
fn queued_behind_a_wait(
    parent: Option<&str>,
    id: &str,
    command: &str,
) -> (ToolActivity, ToolActivity) {
    let mut decoder = ToolDecoder::default();
    if parent.is_none() {
        // A sub-agent's messages come whole, with no line for their beginning.
        decoder.decode("claude", &json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"msg"}}}));
    }
    let mut call = |id: &str, name: &str, input: Value| {
        decoder.decode("claude", &json!({"type":"assistant","parent_tool_use_id":parent,"message":{"id":"msg","content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}))
    };
    call("wait", "mcp__agent_studio__pc_wait", json!({}));
    let queued = call(id, "Bash", json!({"command":command}));
    let released = decoder.decode("claude", &json!({"type":"user","parent_tool_use_id":parent,"message":{"content":[{"type":"tool_result","tool_use_id":"wait","content":"A build slot is free."}]}}));
    let of = |records: Vec<ToolActivity>| {
        let id = format!("claude:{id}");
        records.into_iter().rfind(|tool| tool.id == id).unwrap()
    };
    let (queued, released) = (of(queued), of(released));
    assert!(queued.waiting && !released.waiting);
    assert_eq!(
        (queued.status.as_str(), released.status.as_str()),
        ("running", "running")
    );
    (queued, released)
}

/// Found on 2026-12-22: agents sent `pc_wait` and their build in one message, and Claude Code,
/// which runs a message's calls in order, reported the build at once. It counted as running, so it
/// held the slot its own wait waited for, and no build of this computer started for two hours.
#[tokio::test]
async fn a_build_queued_behind_its_own_wait_takes_no_slot() {
    for parent in [None, Some("launch")] {
        let broker = broker_with(vec![], None);
        broker.read_with(room_for_one);
        broker.run_started("run-ui", "ui");
        let (build, built) = command("build", "cargo build --release");
        broker.tool("run-ui", &build);
        broker.run_started("run-art", "art");
        assert!(broker
            .gate("art", "cargo test", Some("claude:first"), "pc_wait")
            .is_some());
        let (queued, released) = queued_behind_a_wait(parent, "again", "cargo test");
        broker.tool("run-art", &queued);
        let works = broker.snapshot().works;
        assert_eq!(works.len(), 1, "only the build that runs is under way");
        let waiting = {
            let broker = broker.clone();
            tokio::spawn(async move { broker.wait("art", &CancellationToken::new(), &quiet).await })
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!waiting.is_finished());
        broker.tool("run-ui", &built);
        let free = tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .expect("the slot comes though the build is queued")
            .unwrap()
            .unwrap();
        assert!(free.starts_with("A build slot is free"), "{free}");
        // Then it begins, and takes the slot kept for it.
        broker.tool("run-art", &released);
        assert!(broker
            .gate("art", "cargo test", Some("claude:again"), "pc_wait")
            .is_none());
        assert_eq!(broker.snapshot().works[0].conversation_id, "art");
    }
}

/// The same evening a commit queued behind its chat's `pc_wait` kept a measurement's window closed
/// for 31 minutes, while that wait waited for the measurement to end and 18 chats with it.
#[tokio::test]
async fn a_command_queued_behind_its_own_wait_keeps_no_window_closed() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.reserve("run-bench", "bench", "Frame timing", None);
    assert!(broker
        .gate("ui", "npm test", Some("claude:first"), "pc_wait")
        .is_some());
    let (queued, _) = queued_behind_a_wait(None, "again", "npm test");
    broker.tool("run-ui", &queued);
    broker.tool("run-ui", &built);
    let first = &broker.snapshot().reservations[0];
    assert_eq!(first.phase, "open", "waits for {:?}", first.waiting_for);
}

/// `agent`, a sub-agent of `chat`.
pub(super) fn sub<'a>(chat: &'a str, agent: &'a str) -> Asker<'a> {
    Asker {
        chat,
        agent: Some(agent),
    }
}
/// Asks the gate to start `command` for `asker`, as its call `call`.
pub(super) fn asks(broker: &Broker, asker: Asker, command: &str, call: &str) -> Option<Refusal> {
    broker.start(&Start {
        asker,
        command,
        folders: &[],
        call: Some(call),
        wait: "pc_wait",
        awaited: false,
    })
}

/// A chat's sub-agents shared one place in line until 2026-12-24: a slot that came told them all,
/// and in a month one in five was refused again after its wait had said that a slot was free.
#[tokio::test]
async fn each_agent_of_a_chat_waits_in_a_place_of_its_own_and_a_slot_wakes_one() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    let (one, two) = (sub("art", "one"), sub("art", "two"));
    let first = asks(&broker, one, "cargo test", "claude:1").unwrap();
    let second = asks(&broker, two, "cargo check", "claude:2").unwrap();
    let own = asks(&broker, "art".into(), "cargo clippy", "claude:3").unwrap();
    assert!(
        own.reason.contains("2 builds wait their turns before it"),
        "{}",
        own.reason
    );
    let places = [first.place, second.place, own.place];
    assert!(places.iter().all(Option::is_some) && places[0] != places[1]);
    // One that asks again keeps its place, ahead of the others.
    let again = asks(&broker, one, "cargo test", "claude:4").unwrap();
    assert_eq!(again.place, first.place);
    let line: Vec<String> = broker
        .snapshot()
        .slots
        .iter()
        .map(|s| s.label.clone())
        .collect();
    assert_eq!(line, ["`cargo test`", "`cargo check`", "`cargo clippy`"]);
    let ids: HashSet<String> = broker.snapshot().slots.into_iter().map(|s| s.id).collect();
    assert_eq!(ids.len(), 3);
    // The slot that comes ends the wait of the first in line alone.
    let waits = |agent: Option<&'static str>| {
        let broker = broker.clone();
        tokio::spawn(async move {
            let asker = Asker { chat: "art", agent };
            broker.wait(asker, &CancellationToken::new(), &quiet).await
        })
    };
    let (first, second, own) = (waits(Some("one")), waits(Some("two")), waits(None));
    tokio::time::sleep(Duration::from_millis(30)).await;
    broker.tool("run-ui", &built);
    let free = tokio::time::timeout(Duration::from_secs(5), first).await;
    let free = free.unwrap().unwrap().unwrap();
    assert!(
        free.starts_with("A build slot is free for you after"),
        "{free}"
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!second.is_finished() && !own.is_finished());
    // It is that agent's own: another's build does not take it.
    assert!(asks(&broker, two, "cargo check", "claude:5").is_some());
    assert!(asks(&broker, one, "cargo test", "claude:6").is_none());
    assert_eq!(broker.snapshot().slots.len(), 2);
    second.abort();
    own.abort();
}

#[tokio::test]
async fn a_sub_agent_s_build_waits_for_no_turn_its_chat_is_in_line_for() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    broker.run_started("run-art", "art");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    for (run, chat) in [("run-ui", "ui"), ("run-art", "art")] {
        broker.take_turn(run, chat, "main", "the landing of my/game", true, "Push");
    }
    assert!(asks(&broker, sub("art", "one"), "cargo test", "claude:1").is_some());
    let waits = |agent: Option<&'static str>| {
        let broker = broker.clone();
        tokio::spawn(async move {
            let asker = Asker { chat: "art", agent };
            broker.wait(asker, &CancellationToken::new(), &quiet).await
        })
    };
    let (own, its) = (waits(None), waits(Some("one")));
    tokio::time::sleep(Duration::from_millis(30)).await;
    broker.tool("run-ui", &built);
    let free = tokio::time::timeout(Duration::from_secs(5), its).await;
    let free = free.unwrap().unwrap().unwrap();
    assert!(free.starts_with("A build slot is free for you"), "{free}");
    assert!(!own.is_finished(), "its chat's turn has not come");
    own.abort();
}

#[tokio::test]
async fn a_sub_agent_hears_of_the_slot_kept_for_it_and_its_chat_s_own_agent_does_not() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    let one = sub("art", "one");
    assert!(asks(&broker, one, "cargo test", "claude:1").is_some());
    broker
        .message("ui", "art", "How far are you?", false)
        .unwrap();
    broker.tool("run-ui", &built);
    let kept = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(news) = broker.deliver(one) {
                break news;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let kept = kept.await.unwrap();
    assert!(
        kept.starts_with("Agent Studio: A build slot is free for you: run your build now."),
        "{kept}"
    );
    // What another chat wrote is for the chat's own agent, which hears of no slot of its own.
    assert!(!kept.contains("How far are you?"), "{kept}");
    let own = broker.deliver("art").unwrap();
    assert!(
        own.contains("How far are you?") && !own.contains("slot"),
        "{own}"
    );
}

#[tokio::test]
async fn the_work_of_each_agent_holds_its_own_memory_and_only_a_lone_one_teaches_its_kind() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("reservations").join("history.jsonl");
    let broker = broker_with(vec![], Some(history));
    broker.read_with(roomy);
    let kinds = ["cargo test", "cargo check"].map(|c| format!("{c} in github.com/me/game"));
    for (kind, took) in kinds.iter().zip([4u64 << 30, 2 << 30]) {
        broker.lock().peaks.insert(kind.clone(), vec![took]);
    }
    let granting = |bytes: u64, kind: &str| Granting {
        weight: builds::Weight::Build,
        names: None,
        in_wsl: false,
        bytes,
        usual: steady(bytes),
        waited: Duration::ZERO,
        stood: Duration::ZERO,
        signature: Some(kind.into()),
        pace: None,
        base: Some(1 << 30),
    };
    let (one, two) = (sub("art", "one"), sub("art", "two"));
    let file = grant_file(folder.path(), "art");
    let read = || -> Value { serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap() };
    let began = Instant::now();
    {
        let mut state = broker.lock();
        broker.hold_grant(&mut state, one, granting(6 << 30, &kinds[0]), began);
        broker.hold_grant(&mut state, two, granting(3 << 30, &kinds[1]), began);
        // What both will take is not free, and the chat's build scripts read the newest.
        let left = available(&state, roomy().as_ref(), None);
        assert_eq!(left, Some((31 << 30, 31 << 30)));
        assert_eq!(read()["bytes"], 3u64 << 30);
        // The second ends while the first builds on: its memory is free at once, though the chat's
        // compilers run, and what it took nobody can tell.
        state.grants[1].ended = true;
        state.grants[1].peak = 9 << 30;
        state.grants[1].compiled = true;
        let compiler = machine::Process {
            pid: 20,
            parent: 10,
            name: "rustc.exe".into(),
            cpu_ms: 0,
            memory: 5 << 30,
            private: 5 << 30,
            began: 20,
            system: false,
            wants: None,
        };
        let cargo = machine::Process {
            pid: 10,
            parent: 1,
            name: "cargo.exe".into(),
            memory: 0,
            private: 0,
            began: 10,
            ..compiler.clone()
        };
        let reading = reading(began, 0, 32, 40 << 30, vec![cargo, compiler]);
        let members = jobs::Members {
            chats: HashMap::from([(10, "art".to_string()), (20, "art".to_string())]),
            ..Default::default()
        };
        let owners = machine::Owners::new(&reading, &members, 999);
        let later = began + builds::RAMP;
        assert!(broker.settle_grants(&mut state, Some(&reading), Some(&owners), later));
        assert_eq!(state.grants.len(), 1);
        assert_eq!(state.peaks[&kinds[1]], [2 << 30]);
        assert_eq!(read()["bytes"], 6u64 << 30);
        // The first holds on until its compilers stop, and no longer: they were seen.
        state.grants[0].ended = true;
        assert!(!broker.settle_grants(&mut state, Some(&reading), Some(&owners), later));
        assert!(broker.settle_grants(&mut state, None, None, began));
        assert_eq!(state.peaks[&kinds[0]], [4 << 30]);
    }
    assert!(!file.exists());
}

/// An agent's build right after its last one found that one's memory still set aside, and started
/// with room for one compiler.
#[tokio::test]
async fn an_agent_s_next_build_has_the_memory_its_last_one_held() {
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    broker.run_started("run-ui", "ui");
    let unreal = r".\Tools\Build.ps1 -Target Bluevox";
    for id in ["one", "two"] {
        let (build, built) = command(id, unreal);
        broker.tool("run-ui", &build);
        assert!(broker
            .gate("ui", unreal, Some(&build.id), "pc_wait")
            .is_none());
        assert_eq!(held_by(&broker.lock(), "ui").bytes, builds::GRANT_MOST);
        broker.tool("run-ui", &built);
        assert_eq!(broker.snapshot().grants.len(), 1);
    }
}

/// The second of two builds of one chat counted what the first had taken as its chat's own from
/// before it: once the first ended, what the second took was hidden, and its whole grant was set
/// aside beside the memory it used already.
#[tokio::test]
async fn what_an_agent_s_work_takes_counts_from_before_its_chat_s_other_work() {
    let broker = broker_with(vec![], None);
    let granting = |base: u64| Granting {
        weight: builds::Weight::Build,
        names: None,
        in_wsl: false,
        bytes: 6 << 30,
        usual: steady(6 << 30),
        waited: Duration::ZERO,
        stood: Duration::ZERO,
        signature: None,
        pace: None,
        base: Some(base << 30),
    };
    let mut state = broker.lock();
    let now = Instant::now();
    broker.hold_grant(&mut state, sub("art", "one"), granting(1), now);
    broker.hold_grant(&mut state, sub("ui", "one"), granting(3), now);
    broker.hold_grant(&mut state, sub("art", "two"), granting(7), now);
    let bases: Vec<Option<u64>> = state.grants.iter().map(|g| g.base).collect();
    assert_eq!(bases, [Some(1 << 30), Some(3 << 30), Some(1 << 30)]);
}

#[tokio::test]
async fn a_place_in_line_is_held_for_a_while_and_given_up_with_its_call() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    let (test, _) = command("test", "cargo test");
    broker.tool("run-art", &test);
    let refused = asks(&broker, "art".into(), "cargo test", &test.id).unwrap();
    let place = refused.place.unwrap();
    // Held, it counts as no build that runs: it would wait for itself.
    assert_eq!(under_way(&broker).len(), 1);
    let from = Instant::now();
    assert!(broker.room(place, Duration::from_millis(60)).await);
    assert!(from.elapsed() >= Duration::from_millis(60));
    // Asked again, it still waits, in its place and as it was reported.
    let again = asks(&broker, "art".into(), "cargo test", &test.id).unwrap();
    assert_eq!(again.place, Some(place));
    // Once there is a slot it begins as the call it was reported as, with how long it waited.
    let held = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.room(place, Duration::from_secs(60)).await })
    };
    broker.tool("run-ui", &built);
    tokio::time::timeout(Duration::from_secs(5), held)
        .await
        .expect("the slot comes")
        .unwrap();
    assert!(asks(&broker, "art".into(), "cargo test", &test.id).is_none());
    let works = broker.snapshot().works;
    assert_eq!(works.len(), 1);
    assert_eq!(
        (works[0].conversation_id.as_str(), works[0].label.as_str()),
        ("art", "`cargo test`")
    );
    assert!(works[0].bytes.is_some());
    // A call given up leaves the line, and a wait at a place that is gone ends.
    broker.run_started("run-bench", "bench");
    let other = asks(&broker, "bench".into(), "cargo check", "claude:9").unwrap();
    let place = other.place.unwrap();
    broker.give_up(place, false);
    assert!(broker.snapshot().slots.is_empty());
    assert!(!broker.room(place, Duration::from_secs(60)).await);
}

/// Codex runs the command of a hook that ran out of its time, and a build of its that started so
/// counted for nothing: it took no slot, and a window opened beside it.
#[tokio::test]
async fn a_build_whose_question_ran_out_of_time_counts_as_it_runs_all_the_same() {
    for reported_before in [true, false] {
        let broker = broker_with(vec![], None);
        broker.read_with(room_for_one);
        broker.run_started("run-ui", "ui");
        let (build, built) = command("build", "cargo build --release");
        broker.tool("run-ui", &build);
        broker.run_started("run-art", "art");
        let (test, tested) = command("test", "cargo test");
        if reported_before {
            broker.tool("run-art", &test);
        }
        let refused = asks(&broker, "art".into(), "cargo test", &test.id).unwrap();
        broker.give_up(refused.place.unwrap(), true);
        assert!(broker.snapshot().slots.is_empty());
        broker.tool("run-art", &test);
        broker.tool("run-ui", &built);
        assert_eq!(
            under_way(&broker)
                .iter()
                .map(|work| work.0.as_str())
                .collect::<Vec<_>>(),
            ["art"]
        );
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        assert_eq!(broker.snapshot().reservations[0].phase, "draining");
        broker.tool("run-art", &tested);
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
    }
}

/// On 2026-12-22 a measuring chat asked for a build with four others in line, which its own window
/// held: it waited behind them until it gave its measurement up, while 19 chats waited for it.
#[tokio::test]
async fn a_measuring_chat_builds_whatever_waits_in_line_before_it() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    for (run, chat) in [("run-art", "art"), ("run-x", "x")] {
        broker.run_started(run, chat);
        assert!(asks(
            &broker,
            chat.into(),
            "cargo test",
            &format!("claude:{chat}")
        )
        .is_some());
    }
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    // The slot that comes is kept for none of those its window holds.
    broker.tool("run-ui", &built);
    let kept = |broker: &Broker| -> Vec<(String, bool)> {
        let slots = broker.snapshot().slots;
        slots
            .into_iter()
            .map(|s| (s.conversation_id, s.granted))
            .collect()
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let waiting = |art: bool| vec![("art".to_string(), art), ("x".to_string(), false)];
    assert_eq!(kept(&broker), waiting(false));
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    let (bench, benched) = command("bench", "cargo bench");
    broker.tool("run-bench", &bench);
    assert!(asks(&broker, "bench".into(), "cargo bench", &bench.id).is_none());
    // Its next one waits for its own alone.
    broker.lock().last_build = None;
    let again = asks(&broker, "bench".into(), "cargo build", "claude:again").unwrap();
    assert!(!again.reason.contains("before it"), "{}", again.reason);
    broker.tool("run-bench", &benched);
    let place = again.place.unwrap();
    let came = broker.room(place, Duration::from_secs(5));
    assert!(tokio::time::timeout(Duration::from_secs(5), came)
        .await
        .unwrap());
    assert!(asks(&broker, "bench".into(), "cargo build", "claude:again").is_none());
    // Once it ends, the first in line is the first again.
    broker.release("bench");
    broker.run_ended("run-bench");
    broker.lock().grants.clear();
    broker.regrant();
    let first = tokio::time::timeout(Duration::from_secs(5), async {
        while kept(&broker) != waiting(true) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    assert!(first.await.is_ok(), "{:?}", kept(&broker));
}

/// A slot kept as a measurement begins to hold its chat waits for nobody: that chat has its place
/// again once it may build.
#[tokio::test]
async fn a_slot_kept_for_a_chat_a_measurement_holds_is_given_back_and_its_place_stays() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_some());
    broker.tool("run-ui", &built);
    let kept = || broker.snapshot().slots[0].granted;
    let came = tokio::time::timeout(Duration::from_secs(5), async {
        while !kept() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    came.await.unwrap();
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    let mut state = broker.lock();
    let mut room = free_room(40 << 30);
    assert!(Broker::grant_slots(&mut state, &mut room, Instant::now()));
    assert_eq!(
        (
            state.slots.len(),
            state.slots[0].granted,
            state.slots[0].bytes
        ),
        (1, None, 0)
    );
}

/// A build held at the gate waited out its two minutes behind a measurement that had begun to hold
/// it, before its agent heard of that.
#[tokio::test]
async fn a_held_build_hears_at_once_of_a_measurement_that_holds_it() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, _) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    let refused = asks(&broker, "art".into(), "cargo test", "claude:1").unwrap();
    let place = refused.place.unwrap();
    let held = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.room(place, Duration::from_secs(60)).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!held.is_finished());
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    let ended = tokio::time::timeout(Duration::from_secs(5), held).await;
    assert!(ended.unwrap().unwrap(), "its place is still there");
    let told = asks(&broker, "art".into(), "cargo test", "claude:1").unwrap();
    assert!(
        told.reason
            .contains("reserved this computer for a performance measurement"),
        "{}",
        told.reason
    );
    assert_eq!(told.place, None);
}

/// A sub-agent waited for its build as its chat's turn came, and nobody told the chat's own agent,
/// which held it without knowing.
#[tokio::test]
async fn what_comes_for_a_chat_reaches_its_own_agent_whatever_its_sub_agents_wait_for() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    broker.run_started("run-art", "art");
    let (build, _) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    for (run, chat) in [("run-ui", "ui"), ("run-art", "art")] {
        broker.take_turn(run, chat, "main", "the landing of my/game", true, "Push");
    }
    assert!(asks(&broker, sub("art", "one"), "cargo test", "claude:1").is_some());
    let builds = {
        let broker = broker.clone();
        tokio::spawn(async move {
            let asker = sub("art", "one");
            broker.wait(asker, &CancellationToken::new(), &quiet).await
        })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(broker.deliver("art").is_none());
    broker.release_turns("ui", Some("main")).unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!builds.is_finished());
    let own = broker.deliver("art").expect("its own agent hears it");
    assert!(own.contains("Your turn came: this chat holds"), "{own}");
    assert!(broker.deliver("art").is_none(), "once");
    builds.abort();
}

/// A chat that had been thinking counted as idle in the second its test run began, and the window
/// opened beside it.
#[tokio::test]
async fn a_call_is_idle_by_what_was_read_since_it_began_alone() {
    let broker = lulling(vec![], None);
    broker.run_started("run-ui", "ui");
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let earlier = t0.checked_sub(Duration::from_secs(20)).unwrap_or(t0);
    read_work(&broker, "ui", 0.0, earlier, t0);
    let (tests, _) = command("tests", "npm test");
    broker.tool("run-ui", &tests);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    assert_eq!(broker.snapshot().reservations[0].phase, "lull");
    // It is judged by its own readings, ten seconds of them.
    for second in [2, 4, 6, 8] {
        read_work(&broker, "ui", 0.0, at(second - 2), at(second));
        settle_at(&broker, at(second));
    }
    assert_eq!(broker.snapshot().reservations[0].phase, "lull");
    for second in [10, 12] {
        read_work(&broker, "ui", 0.0, at(second - 2), at(second));
    }
    settle_at(&broker, at(12));
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
}

/// Two moments in which a window opened beside a build that began: one held for nearly as long as a
/// call must run to be called idle, and one the gate still looked for room for.
#[tokio::test]
async fn no_window_opens_beside_a_build_that_begins() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    let reported = Instant::now()
        .checked_sub(Duration::from_secs(9))
        .unwrap_or_else(Instant::now);
    {
        let mut state = broker.lock();
        state.began.insert("claude:held".into(), reported);
        began(&mut state, "claude:held");
        assert!(state.began["claude:held"] > reported, "from when it began");
    }
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Benchmark", None);
    broker.run_started("run-art", "art");
    let start = Start {
        asker: "art".into(),
        command: "cargo test",
        folders: &[],
        call: Some("claude:1"),
        wait: "pc_wait",
        awaited: false,
    };
    // It had asked just before the window opened.
    let build = Weighed {
        weight: builds::Weight::Build,
        names: None,
        in_wsl: false,
        renders: false,
        load: Load::Heavy,
        kind: None,
        pace: None,
    };
    let found = broker.slot(&start, "cargo test", &build);
    assert!(found.is_err());
    assert!(broker.snapshot().slots.is_empty() && broker.snapshot().grants.is_empty());
}

/// A build was refused, its agent went on with tests that had room, and those took the build's place
/// with them; what waited in one place was then taken for the other kind.
#[tokio::test]
async fn an_agent_s_builds_and_runs_wait_in_places_of_their_own() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    for (run, chat) in [("run-art", "art"), ("run-x", "x")] {
        broker.run_started(run, chat);
    }
    let suite = "pwsh -File Tools/Run-Tests.ps1";
    let art = || Asker::from("art");
    let first = asks(&broker, art(), "cargo test", "claude:1").unwrap();
    assert!(asks(&broker, "x".into(), "cargo check", "claude:x").is_some());
    // The tests have room beside them, and leave the build its place.
    assert!(asks(&broker, art(), suite, "claude:2").is_none());
    let line = |broker: &Broker| -> Vec<(String, &'static str)> {
        let slots = broker.snapshot().slots;
        slots
            .into_iter()
            .map(|slot| (slot.conversation_id, slot.weight))
            .collect()
    };
    // The chat that has nothing running goes before the one that has its tests.
    assert_eq!(
        line(&broker),
        [("x".into(), "build"), ("art".into(), "build")]
    );
    // Without room they wait in a place of their own, and its wait hears of whichever comes.
    broker.read_with(little_memory);
    let run = asks(&broker, art(), suite, "claude:3").unwrap();
    assert_ne!(run.place, first.place);
    assert!(
        run.reason.starts_with("This run did not start"),
        "{}",
        run.reason
    );
    assert_eq!(line(&broker).len(), 3);
    assert_eq!(line(&broker)[2], ("art".into(), "run"));
    let waits = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("art", &CancellationToken::new(), &quiet).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    broker.lock().slots[2].granted = Some(Instant::now());
    broker.version.send_modify(|version| *version += 1);
    let came = tokio::time::timeout(Duration::from_secs(5), waits).await;
    let came = came.unwrap().unwrap().unwrap();
    assert!(
        came.starts_with("Room for your game or test run is free"),
        "{came}"
    );
    // A build takes no room kept for a run.
    assert!(asks(&broker, art(), "cargo test", "claude:4").is_some());
    assert!(broker.lock().slots[2].granted.is_some());
    broker.tool("run-ui", &built);
}

/// A build refused for a slot beside a measurement of GPU work alone, which holds no build, waited
/// for that measurement to end: its slot came and went unused.
#[tokio::test]
async fn a_build_waits_for_its_slot_beside_a_measurement_of_gpu_work_alone() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-bench", "bench");
    broker.reserve_scoped("run-bench", "bench", "What a pass costs", None, Scope::Gpu);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    broker.run_started("run-art", "art");
    assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_some());
    let waits = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("art", &CancellationToken::new(), &quiet).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    broker.tool("run-ui", &built);
    let came = tokio::time::timeout(Duration::from_secs(5), waits).await;
    let came = came.expect("its slot comes").unwrap().unwrap();
    assert!(came.starts_with("A build slot is free for you"), "{came}");
    // What draws waits for it still.
    let game = asks(
        &broker,
        "ui".into(),
        "UnrealEditor.exe game.uproject -game",
        "claude:2",
    );
    assert!(game
        .unwrap()
        .reason
        .contains("reserved this computer's GPU"));
    let waits = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("ui", &CancellationToken::new(), &quiet).await })
    };
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!waits.is_finished());
    waits.abort();
}

/// A sub-agent that measures hears that its window opened, and its chat's own agent does not: it was
/// told to measure at once and release, in the middle of the other's measurement.
#[tokio::test]
async fn what_an_agent_asked_for_is_told_to_it_and_to_its_chat_s_own_once_it_ended() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-art", "art");
    let bench = sub("art", "bench");
    broker.reserve("run-art", bench, "Benchmark", None);
    let opened = broker.wait(bench, &CancellationToken::new(), &quiet).await;
    assert!(opened.unwrap().starts_with("The window is open"));
    assert!(broker.deliver("art").is_none());
    broker.release("art").unwrap();
    // With no wait running as it opens, the one that asked hears it with its next call.
    let opens = |broker: &Arc<Broker>| {
        broker.reserve("run-art", bench, "Benchmark", None);
        assert!(broker.snapshot().reservations[0].opened_at.is_some());
        broker.lock().queue[0].told = None;
    };
    opens(&broker);
    assert!(broker.deliver("art").is_none());
    let told = broker.deliver(bench).expect("the one that asked");
    assert!(told.contains("The window of your reservation"), "{told}");
    broker.release("art").unwrap();
    // One that is gone without a word leaves it to its chat's own agent after a while.
    opens(&broker);
    let while_ago = Instant::now().checked_sub(UNHEARD).unwrap();
    broker.lock().queue[0].opened = Some(while_ago);
    let told = broker.deliver("art").expect("its chat's own agent");
    assert!(
        told.contains("The window that another agent of this chat reserved (Benchmark) is open:"),
        "{told}"
    );
    // One that was only busy hears it all the same.
    let told = broker.deliver(bench).expect("the one that asked");
    assert!(told.contains("The window of your reservation"), "{told}");
    assert!(broker.deliver("art").is_none());
    broker.release("art").unwrap();
    // One that ends before its turn comes leaves it to its chat's own agent.
    broker.run_started("run-ui", "ui");
    broker.take_turn(
        "run-ui",
        "ui",
        "main",
        "the landing of my/game",
        true,
        "Push",
    );
    broker.take_turn(
        "run-art",
        bench,
        "main",
        "the landing of my/game",
        true,
        "Push",
    );
    broker.agent_ended(bench);
    broker.release_turns("ui", Some("main")).unwrap();
    let told = broker.deliver("art").expect("its chat's own agent hears");
    assert!(told.contains("Your turn came"), "{told}");
}

/// Until 2026-12-24 a measurement held every command from the moment its wait for a lull ran out:
/// a third of the time it kept chats waiting passed before its window opened.
#[tokio::test]
async fn until_older_work_ends_a_measurement_holds_only_what_would_delay_it() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let (suite, passed) = command("suite", "npm run verify");
    broker.tool("run-ui", &suite);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    broker.run_started("run-art", "art");
    let asked = |command: &str, call: &str, awaited: bool| {
        broker
            .start(&Start {
                asker: "art".into(),
                command,
                folders: &[],
                call: Some(call),
                wait: "pc_wait",
                awaited,
            })
            .map(|refusal| refusal.reason)
    };
    // The suite keeps the window closed whatever else starts meanwhile, if that ends sooner.
    let run = "node patch.mjs && git commit -am x";
    let (commit, committed) = command("1", run);
    broker.tool("run-art", &commit);
    assert!(asked(run, "claude:1", true).is_none());
    broker.tool("run-art", &committed);
    // A whole suite of an engine, which nobody measured, waits, as does what no agent waits for.
    for (heavy, awaited) in [
        ("pwsh -File Tools/Run-Tests.ps1", true),
        ("node soak.mjs", false),
    ] {
        let reason = asked(heavy, "claude:2", awaited).unwrap();
        assert!(
            reason.contains(
                "what may take other chats more than five minutes waits for now, this among it"
            ) && reason
                .contains("commands, builds and tests that usually end sooner still run for now"),
            "{reason}"
        );
    }
    assert!(broker
        .gate_call("art", "unreal-mcp", "execute_python", None, "pc_wait")
        .is_some());
    let status = broker.status("art", None);
    assert!(
        status.contains("What may take other chats more than five minutes waits for now: call pc_wait before running that."),
        "{status}"
    );
    // One that runs as the older work ends keeps the window closed until it ends, and no other
    // begins.
    let (patch, patched) = command("patch", "node patch.mjs");
    broker.tool("run-art", &patch);
    broker.tool("run-ui", &passed);
    assert_eq!(broker.snapshot().reservations[0].phase, "draining");
    let reason = asked("node other.mjs", "claude:4", true).unwrap();
    assert!(
        reason.contains("other chats' commands and MCP tool calls wait for now")
            && reason.contains("light commands such as git status, ls and rg still run"),
        "{reason}"
    );
    broker.tool("run-art", &patched);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    assert!(asked("node other.mjs", "claude:5", true).is_some());
    assert!(asked("sed -n 1,40p notes.md", "claude:6", true).is_none());
}

#[tokio::test]
async fn a_build_new_in_its_repository_is_sized_by_the_same_command_elsewhere() {
    let folder = tempfile::tempdir().unwrap();
    // A clone without a remote is a repository of its own, whose builds none has measured.
    let clone = folder.path().join("clone");
    std::fs::create_dir_all(clone.join(".git")).unwrap();
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    let took: Vec<u64> = [1u64, 1, 2, 2, 2, 2, 2, 2, 2, 4, 4]
        .map(|gb| gb << 30)
        .into();
    {
        let mut state = broker.lock();
        for (i, took) in took.chunks(3).enumerate() {
            state
                .peaks
                .insert(format!("cargo test in github.com/me/{i}"), took.to_vec());
        }
        state
            .peaks
            .insert("cargo build in github.com/me/0".into(), vec![9 << 30]);
    }
    broker.run_started("run-ui", "ui");
    assert!(broker
        .gate_in("ui", "cargo test", &[clone.as_path()], None, "pc_wait")
        .is_none());
    let usual = Usual::of(&took, &[], &[]).unwrap();
    assert_eq!(held_by(&broker.lock(), "ui").usual, usual);
    // One other build by its command tells too little of the next, which goes by its program's.
    broker.run_started("run-art", "art");
    assert!(broker
        .gate_in("art", "cargo build", &[clone.as_path()], None, "pc_wait")
        .is_none());
    let mut all = took.clone();
    all.push(9 << 30);
    let program = Usual::of(&all, &[], &[]).unwrap();
    assert_eq!(held_by(&broker.lock(), "art").usual, program);
    // With none of that program measured either, it is granted as a build that sizes itself.
    broker.lock().last_build = None;
    broker.run_started("run-bench", "bench");
    assert!(broker
        .gate_in("bench", "dotnet build", &[clone.as_path()], None, "pc_wait")
        .is_none());
    let state = broker.lock();
    let grant = held_by(&state, "bench");
    let left = 40.0 - (usual.bytes + program.bytes) as f64 / (1u64 << 30) as f64;
    assert!(grant.usual.bytes == grant.bytes && grant.usual.spread == 0);
    assert!(grant.bytes > 20 << 30 && (grant.bytes as f64) < left * (1u64 << 30) as f64);
}

/// Forty gigabytes of commit free, and eighteen of RAM.
fn less_ram() -> Option<machine::Reading> {
    let mut reading = reading(Instant::now(), 0, 32, 40 << 30, vec![]);
    reading.memory_available = 18 << 30;
    Some(reading)
}

/// What a build script was granted counted against RAM as it did against commit: on a computer with 40 GB
/// of commit free and 18 of RAM, no other build started beside one until it ended (found 2026-12-26, in
/// a review of the rule that lets builds start as they fit).
#[tokio::test]
async fn builds_start_beside_a_script_while_it_leaves_them_memory() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join(".git")).unwrap();
    let broker = broker_with(vec![], None);
    broker.read_with(less_ram);
    let kind = build_kind("cargo check", &[folder.path()]).unwrap();
    broker.lock().peaks.insert(kind, vec![2 << 30; 8]);
    for (run, chat) in [("run-ui", "ui"), ("run-art", "art"), ("run-bench", "bench")] {
        broker.run_started(run, chat);
    }
    let script = r".\Tools\Build.ps1 -Target Bluevox";
    assert!(broker.gate("ui", script, None, "pc_wait").is_none());
    let grant = held_by(&broker.lock(), "ui").bytes;
    assert_eq!(grant, builds::GRANT_MOST);
    let folders = [folder.path()];
    assert!(broker
        .gate_in("art", "cargo check", &folders, None, "pc_wait")
        .is_none());
    // One that sizes itself by its grant still waits for commit of its own.
    let reason = broker.gate("bench", script, None, "pc_wait").unwrap();
    assert!(
        reason.contains("needs 10.0 GB of free memory (commit)"),
        "{reason}"
    );
}

/// An agent told that a slot was free for its `cargo check` runs `cargo test` on it, which taught the
/// check what the tests take, and started on what the check does.
#[tokio::test]
async fn a_slot_is_sized_for_the_build_its_agent_runs_on_it() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join(".git")).unwrap();
    let folders = [folder.path()];
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    let kind = |command: &str| build_kind(command, &folders).unwrap();
    for (command, peak) in [("cargo check", 6u64 << 30), ("cargo test", 2 << 30)] {
        let peaks = vec![peak; 8];
        broker.lock().peaks.insert(kind(command), peaks);
    }
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", r".\Tools\Build.ps1 -Target Bluevox");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    let asks = |command: &str| broker.gate_in("art", command, &folders, None, "pc_wait");
    assert!(asks("cargo check").is_some());
    broker.tool("run-ui", &built);
    let reading = room_for_one();
    broker.grant(&mut broker.lock(), reading.as_ref(), None, Instant::now());
    assert!(broker.snapshot().slots[0].granted);
    assert!(asks("cargo test").is_none());
    let state = broker.lock();
    let tests = Broker::usual(&state, Some(&kind("cargo test"))).unwrap();
    let grant = held_by(&state, "art");
    assert_eq!((grant.usual, grant.bytes), (tests, tests.bytes));
    assert_eq!(grant.signature, Some(kind("cargo test")));
    assert!(state.slots.is_empty());
}

/// Codex reports a command a moment after its hook let it start: the second of two builds one agent
/// began together took the first one's memory for free.
#[tokio::test]
async fn builds_an_agent_begins_together_each_hold_their_memory() {
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    broker.run_started("run-ui", "ui");
    for call in ["codex:root:1", "codex:root:2"] {
        broker.lock().last_build = None;
        assert!(asks(&broker, "ui".into(), "cargo build", call).is_none());
    }
    let held = |broker: &Broker| -> Vec<Option<String>> {
        let state = broker.lock();
        state.grants.iter().map(|g| g.asked.clone()).collect()
    };
    let both = [Some("codex:root:1".into()), Some("codex:root:2".into())];
    assert_eq!(held(&broker), both);
    assert!(broker.lock().grants[1..].iter().all(|g| !g.alone));
    // What it runs next, once both have ended, holds memory alone.
    for grant in &mut broker.lock().grants {
        grant.ended = true;
    }
    assert!(asks(&broker, "ui".into(), "cargo build", "codex:root:3").is_none());
    assert_eq!(held(&broker), [Some("codex:root:3".into())]);
}

#[tokio::test]
async fn a_build_waits_for_a_slot_and_takes_the_one_its_turn_brings() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    // Another chat's build waits: one build at a time on eight cores.
    broker.run_started("run-art", "art");
    let reason = broker
        .gate(
            "art",
            "pwsh -File Tools/Build.ps1 -Target Bluevox",
            Some("claude:art-build"),
            "pc_wait",
        )
        .unwrap();
    assert!(
        reason.starts_with(
            "This build did not run: 1 build runs on this computer now (the chat \"Fix inventory UI\": `cargo build --release`), and a build beside them needs 10.0 GB of free memory (commit) and 9.0 GB is free"
        ),
        "{reason}"
    );
    assert!(reason.contains("Call pc_wait"), "{reason}");
    // A command that is not a build runs, and no name calls this one heavy, by which a Mac goes.
    assert!(broker
        .gate("art", "node scripts/patch.mjs", None, "pc_wait")
        .is_none());
    // A third chat's build waits behind it.
    broker.run_started("run-bench", "bench");
    let behind = broker.gate("bench", "cargo test", None, "pc_wait").unwrap();
    assert!(
        behind.contains("1 build waits its turn before it"),
        "{behind}"
    );
    let waiting: Vec<String> = broker
        .snapshot()
        .slots
        .iter()
        .map(|s| s.conversation_id.clone())
        .collect();
    assert_eq!(waiting, ["art", "bench"]);
    assert!(broker
        .status("art", None)
        .contains("waits for a slot (1 in line"));
    // Its wait tells the reply it waits for a slot, and returns once the build ends.
    let (told, tell) = heard();
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("art", &CancellationToken::new(), &tell).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    broker.tool("run-ui", &built);
    let free = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        free.starts_with("A build slot is free for you after"),
        "{free}"
    );
    assert_eq!(*told.lock().unwrap(), [None, Some("slot"), None]);
    // The slot is its build's, ahead of the chat behind it.
    assert!(broker
        .gate("bench", "cargo test", None, "pc_wait")
        .is_some());
    assert!(broker
        .gate(
            "art",
            "pwsh -File Tools/Build.ps1 -Target Bluevox",
            None,
            "pc_wait"
        )
        .is_none());
    assert_eq!(broker.snapshot().slots.len(), 1);
    // A chat whose reply ends no longer waits.
    broker.run_ended("run-bench");
    assert!(broker.snapshot().slots.is_empty());
}

/// Its user has a build that waits start at once, out of its turn and beside whatever runs, but not
/// while a measurement holds the computer.
#[tokio::test]
async fn a_build_that_waits_starts_once_its_user_asks() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, _) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    for (run, chat) in [("run-art", "art"), ("run-bench", "bench")] {
        broker.run_started(run, chat);
        assert!(broker.gate(chat, "cargo build", None, "pc_wait").is_some());
    }
    let slot = |chat: &str| {
        let slots = broker.snapshot().slots;
        slots.into_iter().find(|slot| slot.conversation_id == chat)
    };
    let (_, tell) = heard();
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("bench", &CancellationToken::new(), &tell).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    let last = slot("bench").unwrap().id;
    broker.run_now(&last).unwrap();
    assert!(slot("bench").unwrap().granted);
    let came = tokio::time::timeout(Duration::from_secs(5), waiting);
    let came = came.await.unwrap().unwrap().unwrap();
    assert!(came.starts_with("A build slot is free for you"), "{came}");
    assert!(broker
        .gate("bench", "cargo build", None, "pc_wait")
        .is_none());
    // The one before it waits on, and what is gone cannot be asked for.
    assert!(!slot("art").unwrap().granted);
    assert_eq!(broker.run_now(&last).unwrap_err(), "It no longer waits.");
}

#[tokio::test]
async fn a_build_beside_others_needs_free_memory_and_time_for_the_last_to_grow() {
    let (build, _) = command("build", "cargo build");
    let broker = broker_with(vec![], None);
    broker.read_with(little_memory);
    broker.run_started("run-ui", "ui");
    broker.tool("run-ui", &build);
    let reason = broker.gate("art", "dotnet build", None, "pc_wait").unwrap();
    assert!(
        reason.contains(
            "a build beside them needs 10.0 GB of free memory (commit) and 6.0 GB is free"
        ),
        "{reason}"
    );
    // With room, one starts beside it, and the next waits while that one grows.
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    broker.run_started("run-ui", "ui");
    broker.tool("run-ui", &build);
    assert!(broker
        .gate("art", "dotnet build", None, "pc_wait")
        .is_none());
    let reason = broker.gate("bench", "cargo test", None, "pc_wait").unwrap();
    assert!(reason.contains("the last build started"), "{reason}");
    // A build alone always starts.
    let broker = broker_with(vec![], None);
    broker.read_with(little_memory);
    assert!(broker
        .gate("art", "dotnet build", None, "pc_wait")
        .is_none());
}

#[tokio::test]
async fn named_reservations_take_turns_and_outlive_their_reply_a_few_minutes() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("history.jsonl");
    let broker = broker_with(vec![], Some(history.clone()));
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    let key = named::key(r"D:\bluevox-server-build");
    let held = broker.take_turn(
        "run-bench",
        "bench",
        &key,
        r"D:\bluevox-server-build",
        false,
        "Server build",
    );
    assert!(
        held.starts_with(r"This chat holds D:\bluevox-server-build now"),
        "{held}"
    );
    let asked = broker.take_turn(
        "run-ui",
        "ui",
        &named::key("d:/BLUEVOX-server-build/"),
        "d:/BLUEVOX-server-build/",
        false,
        "Mirror sources",
    );
    assert!(
        asked.starts_with(
            "Asked for d:/BLUEVOX-server-build/: the chat \"Chunk benchmark\" (id bench) holds it (Server build)"
        ),
        "{asked}"
    );
    // A turn holds nothing else.
    assert!(broker.gate("ui", "npm test", None, "pc_wait").is_none());
    let status = broker.status("ui", None);
    assert!(
        status.contains(
            r#"Named reservation, D:\bluevox-server-build: held by the chat "Chunk benchmark" (id bench) (Server build)"#
        ),
        "{status}"
    );
    assert!(status.contains("waiting: this chat"), "{status}");
    let turns = broker.snapshot().turns;
    assert_eq!(turns.len(), 2);
    assert!(turns[0].granted_at.is_some() && turns[1].granted_at.is_none());
    let (told, tell) = heard();
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("ui", &CancellationToken::new(), &tell).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    let released = broker.release_turns("bench", Some(&key)).unwrap();
    assert!(
        released.starts_with(r"Released D:\bluevox-server-build (Server build): this chat held it"),
        "{released}"
    );
    assert!(
        released.ends_with("The chat \"Fix inventory UI\" (id ui) has it now."),
        "{released}"
    );
    let came = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        came.starts_with("Your turn came after") && came.contains("d:/BLUEVOX-server-build/"),
        "{came}"
    );
    assert_eq!(*told.lock().unwrap(), [None, Some("turn"), None]);
    // The reply that took it ends, as a message the user sends ends one: the turn waits a few
    // minutes for its chat's next reply, which takes it on (requested 2026-11-26).
    broker.run_ended("run-ui");
    let kept = broker.snapshot().turns;
    assert_eq!(kept.len(), 1);
    assert!(kept[0].granted_at.is_some() && kept[0].kept_until.is_some());
    let status = broker.status("bench", None);
    assert!(
        status.contains("whose reply ended")
            && status.contains("unless a reply of that chat takes it on"),
        "{status}"
    );
    broker.watch_at(None, &[], Instant::now() + TURN_KEEP / 2);
    broker.run_started("run-ui-2", "ui");
    let taken = broker.snapshot().turns;
    assert_eq!(taken.len(), 1);
    assert!(taken[0].granted_at.is_some() && taken[0].kept_until.is_none());
    broker.watch_at(None, &[], Instant::now() + TURN_KEEP * 2);
    assert_eq!(broker.snapshot().turns.len(), 1);
    // That reply ends too, and none takes the turn on in time: it ends, which the history keeps.
    broker.run_ended("run-ui-2");
    broker.watch_at(
        None,
        &[],
        Instant::now() + TURN_KEEP - Duration::from_secs(1),
    );
    assert_eq!(broker.snapshot().turns.len(), 1);
    broker.watch_at(None, &[], Instant::now() + TURN_KEEP);
    assert!(broker.snapshot().turns.is_empty());
    let records = read_history(&history);
    assert_eq!(records.len(), 2);
    assert!(records.iter().all(|r| r["kind"] == "turn"));
    assert_eq!(records[1]["endedBy"], "reply");
    assert_eq!(records[1]["conversationId"], "ui");
    assert!(broker.release_turns("ui", None).is_none());
}

/// A chat holding `key`'s landing turn, and another in line for it.
fn two_in_line(broker: &Broker, key: &str) {
    broker.run_started("run-bench", "bench");
    broker.take_turn(
        "run-bench",
        "bench",
        key,
        "the landing of github.com/simpx-tech/bluevox",
        true,
        "Final check and push",
    );
    broker.run_started("run-ui", "ui");
    broker.take_turn(
        "run-ui",
        "ui",
        key,
        "the landing of github.com/simpx-tech/bluevox",
        true,
        "Final check and push",
    );
}

#[tokio::test]
async fn a_turn_whose_holder_runs_work_that_uses_no_cpu_goes_to_the_next_in_line() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("history.jsonl");
    let broker = broker_with(vec![], Some(history.clone()));
    let key = named::key("landing:github.com/simpx-tech/bluevox");
    two_in_line(&broker, &key);
    // Its holder builds, and the build stops using the CPU, as one did for 94 minutes on a full
    // page file while four chats waited (requested 2026-11-26).
    let (build, built) = command("build", r".\Tools\Build.ps1 -Candidate");
    broker.tool("run-bench", &build);
    let quiet: HashMap<String, f64> = [("bench".to_string(), 0.02), ("ui".to_string(), 0.0)].into();
    let start = Instant::now();
    broker.watch_at(Some(&quiet), &[], start);
    broker.watch_at(
        Some(&quiet),
        &[],
        start + STALL_WARN - Duration::from_secs(1),
    );
    assert!(broker.deliver("bench").is_none());
    assert!(broker.snapshot().turns[0].stalled_at.is_none());
    // After a while its holder hears it may have stalled, once.
    broker.watch_at(Some(&quiet), &[], start + STALL_WARN);
    let warned = broker.deliver("bench").unwrap();
    assert!(
        warned.starts_with("Agent Studio: this chat holds the landing of github.com/simpx-tech/bluevox (Final check and push), and the work it runs (")
            && warned.contains("has used no CPU for 10m 0s: it may have stalled")
            && warned.contains("pc_release (landing: true) if you cannot go on soon: 1 chat waits for it.")
            && warned.contains("Once that work has used no CPU for 20m 0s, the turn goes to the next chat in line"),
        "{warned}"
    );
    assert!(broker.snapshot().turns[0].stalled_at.is_some());
    assert!(broker.status("ui", None).contains("it may have stalled"));
    broker.watch_at(
        Some(&quiet),
        &[],
        start + STALL_WARN + Duration::from_secs(10),
    );
    assert!(broker.deliver("bench").is_none());
    // Work that uses the CPU again starts the count afresh.
    let busy: HashMap<String, f64> = [("bench".to_string(), 3.5)].into();
    broker.watch_at(
        Some(&busy),
        &[],
        start + STALL_WARN + Duration::from_secs(20),
    );
    assert!(broker.snapshot().turns[0].stalled_at.is_none());
    broker.watch_at(Some(&quiet), &[], start + STALL_RELEASE);
    assert_eq!(broker.snapshot().turns[0].conversation_id, "bench");
    // Quiet long enough, it goes to the next chat in line, and its holder hears why.
    let again = start + STALL_RELEASE + Duration::from_secs(1);
    broker.watch_at(Some(&quiet), &[], again + STALL_RELEASE);
    let turns = broker.snapshot().turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].conversation_id, "ui");
    assert!(turns[0].granted_at.is_some());
    let told = broker.deliver("bench").unwrap();
    assert!(
        told.contains("the landing of github.com/simpx-tech/bluevox went to the next chat in line")
            && told.contains("used no CPU for 20m 1s, and 1 chat waited for it"),
        "{told}"
    );
    let records = read_history(&history);
    assert_eq!(records[0]["endedBy"], "stalled");
    assert_eq!(records[0]["conversationId"], "bench");
    broker.tool("run-bench", &built);
}

/// A rest of the agent of a Codex reply in Persistent mode, then the same rest once it ended.
fn rest(id: &str, parent: bool) -> (ToolActivity, ToolActivity) {
    let mut decoder = ToolDecoder::default();
    let thread = if parent { "root" } else { "child" };
    // The sub-agent the thread that is not the chat's own belongs to.
    decoder.codex_server(
        &json!({"method":"item/completed","params":{"threadId":"root","turnId":"turn","item":{"type":"subAgentActivity","id":"spawn","kind":"started","agentThreadId":"child","agentPath":"/root/child"}}}),
        "root",
    );
    let mut line = |method: &str| {
        decoder
            .codex_server(
                &json!({"method":method,"params":{"threadId":thread,"turnId":"turn","item":{"type":"sleep","id":id,"durationMs":43_200_000,"startedAtMs":1,"completedAtMs":2}}}),
                "root",
            )
            .pop()
            .unwrap()
    };
    (line("item/started"), line("item/completed"))
}

#[tokio::test]
async fn an_agent_that_rests_while_others_wait_for_what_its_chat_holds_hears_so_once() {
    let broker = broker_with(vec![], None);
    let key = named::key("landing:github.com/simpx-tech/bluevox");
    two_in_line(&broker, &key);
    let at = |seconds: u64| Instant::now() + Duration::from_secs(seconds);
    // A sub-agent's rest leaves its parent at work.
    broker.tool("run-bench", &rest("child", false).0);
    broker.watch_at(None, &[], at(120));
    assert!(broker.deliver("bench").is_none());
    // A short rest, as between two looks at its own work, passes by itself.
    let (resting, rested) = rest("short", true);
    broker.tool("run-bench", &resting);
    broker.watch_at(None, &[], at(30));
    assert!(broker.deliver("bench").is_none());
    broker.tool("run-bench", &rested);
    broker.watch_at(None, &[], at(120));
    assert!(broker.deliver("bench").is_none());
    // One that goes on is told, once.
    broker.tool("run-bench", &rest("long", true).0);
    broker.watch_at(None, &[], at(61));
    let told = broker.deliver("bench").unwrap();
    assert!(
        told.starts_with("Agent Studio: you sleep while this chat holds the landing of github.com/simpx-tech/bluevox (Final check and push), and 1 chat waits for it.")
            && told.contains("Release it with pc_release (landing: true)"),
        "{told}"
    );
    broker.watch_at(None, &[], at(600));
    assert!(broker.deliver("bench").is_none());
    // The chat in line for the turn rests too, and holds nothing.
    broker.tool("run-ui", &rest("other", true).0);
    broker.watch_at(None, &[], at(600));
    assert!(broker.deliver("ui").is_none());
    // It hears that its turn came, which wakes it. With nobody in line after it, it may sleep on.
    broker.release_turns("bench", None).unwrap();
    assert!(broker.deliver("ui").unwrap().contains("Your turn came"));
    broker.watch_at(None, &[], at(600));
    assert!(broker.deliver("ui").is_none());
    // The computer held for a measurement holds every other chat's heavy work.
    broker.reserve("run-ui", "ui", "Chunk benchmark", None);
    broker.watch_at(None, &[], at(600));
    let told = broker.deliver("ui").unwrap();
    assert!(
        told.contains("you sleep while this chat holds this computer for its measurement (Chunk benchmark), and other chats' heavy work waits until that ends."),
        "{told}"
    );
    // Its reply's end takes its rest along.
    broker.run_ended("run-ui");
    assert!(broker.lock().resting.keys().all(|run| run == "run-bench"));
}

#[tokio::test]
async fn a_turn_is_kept_while_its_holder_waits_thinks_or_works_and_nobody_waits_for_it() {
    let broker = broker_with(vec![], None);
    let key = named::key("landing:github.com/simpx-tech/bluevox");
    broker.run_started("run-bench", "bench");
    broker.take_turn(
        "run-bench",
        "bench",
        &key,
        "the landing of github.com/simpx-tech/bluevox",
        true,
        "Final check and push",
    );
    let quiet: HashMap<String, f64> = [("bench".to_string(), 0.0)].into();
    let start = Instant::now();
    // No build or run, nor background work, so its agent thinks: nothing to watch.
    broker.watch_at(Some(&quiet), &[], start);
    broker.watch_at(Some(&quiet), &[], start + STALL_RELEASE * 2);
    assert!(broker.deliver("bench").is_none());
    // A test run in the background that stops using the CPU is warned of, and kept while
    // nobody waits for the name.
    let tests = BackgroundWork {
        conversation: "bench".into(),
        id: "tests".into(),
        label: "Run the test suite".into(),
        ..Default::default()
    };
    broker.watch_at(Some(&quiet), std::slice::from_ref(&tests), start);
    broker.watch_at(
        Some(&quiet),
        std::slice::from_ref(&tests),
        start + STALL_RELEASE * 2,
    );
    let warned = broker.deliver("bench").unwrap();
    assert!(
        warned.contains("the work it runs (Run the test suite) has used no CPU"),
        "{warned}"
    );
    assert!(!warned.contains("waits for it"), "{warned}");
    assert_eq!(broker.snapshot().turns.len(), 1);
}

#[tokio::test]
async fn a_closed_chat_lets_go_of_its_turns_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("history.jsonl");
    let broker = broker_with(vec![], Some(history.clone()));
    let key = named::key("landing:github.com/simpx-tech/bluevox");
    two_in_line(&broker, &key);
    broker.run_ended("run-bench");
    assert!(broker.snapshot().turns[0].kept_until.is_some());
    broker.chat_closed("bench");
    let turns = broker.snapshot().turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].conversation_id, "ui");
    assert!(turns[0].granted_at.is_some());
    assert_eq!(read_history(&history)[0]["endedBy"], "closed");
    // Closing a chat that holds nothing changes nothing.
    broker.chat_closed("bench");
    assert_eq!(read_history(&history).len(), 1);
}

#[tokio::test]
async fn reserving_again_soon_after_releasing_asks_for_one_reservation_a_series() {
    let broker = broker_with(vec![], None);
    broker.reserve("run-bench", "bench", "Run 1 of 5", None);
    broker.release("bench");
    let again = broker.reserve("run-bench", "bench", "Run 2 of 5", None);
    assert!(
        again.contains("keep one reservation for a whole series of measured runs"),
        "{again}"
    );
    // Another reply's reservation begins another series.
    broker.release("bench");
    let next = broker.reserve("run-bench-2", "bench", "After the fix", None);
    assert!(!next.contains("whole series"), "{next}");
}

/// Twenty gigabytes free on thirty-two cores.
fn twenty_free() -> Option<machine::Reading> {
    Some(reading(Instant::now(), 0, 32, 20 << 30, vec![]))
}

#[tokio::test]
async fn work_holds_the_memory_it_was_granted_and_a_run_beside_it_needs_room() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("reservations").join("history.jsonl");
    let broker = broker_with(vec![], Some(history));
    broker.read_with(twenty_free);
    broker.run_started("run-ui", "ui");
    // A build is granted what is left after a few gigabytes, and its script reads it from the
    // file its chat's environment names (requested 2026-11-26).
    let candidate = r".\Tools\Build.ps1 -Candidate";
    assert!(broker
        .gate("ui", candidate, Some("claude:build"), "pc_wait")
        .is_none());
    let (build, built) = command("build", candidate);
    broker.tool("run-ui", &build);
    let file = grant_file(folder.path(), "ui");
    let read = || -> Value { serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap() };
    let grant = read();
    assert_eq!(grant["bytes"], 17u64 << 30);
    assert_eq!(grant["weight"], "build");
    // A checker beside it asks for a place alone: nobody touches the build's file, which that may read any time.
    let lint = "npx eslint src";
    std::fs::write(&file, "as it was").unwrap();
    assert!(broker
        .gate("ui", lint, Some("claude:lint"), "pc_wait")
        .is_none());
    let checks =
        |grant: &Grant| grant.conversation == "ui" && grant.weight == builds::Weight::Heavy;
    broker.end_grants(&mut broker.lock(), checks);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "as it was");
    broker.write_grant(&broker.lock(), "ui");
    assert_eq!(read(), grant);
    broker.run_started("run-web", "web");
    assert!(broker
        .gate("web", lint, Some("claude:web"), "pc_wait")
        .is_none());
    assert!(!grant_file(folder.path(), "web").exists());
    broker.run_ended("run-web");
    broker
        .lock()
        .grants
        .retain(|grant| grant.weight != builds::Weight::Heavy);
    let granted = broker.snapshot().grants;
    assert_eq!(granted.len(), 1);
    assert_eq!(
        (granted[0].conversation_id.as_str(), granted[0].weight),
        ("ui", "build")
    );
    // A game run beside it waits: the build has not taken its memory yet, and holds it.
    broker.run_started("run-art", "art");
    let game = r#"& "D:\p\Tools\Run-Game.ps1" -Mode net"#;
    let reason = broker.gate("art", game, None, "pc_wait").unwrap();
    assert!(
        reason.starts_with(
            "This run did not start: 1 build runs on this computer now (the chat \"Fix inventory UI\""
        ),
        "{reason}"
    );
    assert!(
        reason.contains(
            "a game or test run needs 8.0 GB of free memory (commit) and 3.0 GB is free beside the 17.0 GB the work under way may still take"
        ),
        "{reason}"
    );
    assert!(
        reason.contains("returns once there is room for it"),
        "{reason}"
    );
    let waiting = broker.snapshot().slots;
    assert_eq!(
        (waiting[0].conversation_id.as_str(), waiting[0].weight),
        ("art", "run")
    );
    // A dry run builds nothing and never waits; a build of a few files needs room of its own.
    assert!(broker
        .gate(
            "bench",
            r".\Tools\Build.ps1 -Candidate -WhatIf",
            None,
            "pc_wait"
        )
        .is_none());
    let check = broker
        .gate("bench", r".\Tools\Build.ps1 -Check", None, "pc_wait")
        .unwrap();
    assert!(
        check.contains(
            "a build of a few files needs 4.0 GB of free memory (commit) and 3.0 GB is free"
        ),
        "{check}"
    );
    // The grant ends once its call ended, the chat compiles no more and the build had time to
    // grow; its file goes with it.
    broker.tool("run-ui", &built);
    {
        let mut state = broker.lock();
        let now = Instant::now();
        assert!(!broker.settle_grants(&mut state, None, None, now));
        assert!(broker.settle_grants(&mut state, None, None, now + builds::RAMP));
    }
    assert!(!file.exists());
    assert!(broker.snapshot().grants.is_empty());
    // Then the run starts, granted what it needs.
    assert!(broker.gate("art", game, None, "pc_wait").is_none());
    let run: Value =
        serde_json::from_slice(&std::fs::read(grant_file(folder.path(), "art")).unwrap()).unwrap();
    assert_eq!(
        (run["weight"].as_str(), run["bytes"].as_u64()),
        (Some("run"), Some(8 << 30))
    );
    assert!(broker
        .snapshot()
        .slots
        .iter()
        .all(|s| s.conversation_id != "art"));
    // A grant whose work never started ends too, and a reply that ends ends its work's grant.
    {
        let mut state = broker.lock();
        let now = Instant::now();
        assert!(broker.settle_grants(&mut state, None, None, now + GRANT + builds::RAMP));
    }
    assert!(broker.snapshot().grants.is_empty());
}

/// The chat, weight and label of each build and run the window shows under way.
fn under_way(broker: &Broker) -> Vec<(String, &'static str, String)> {
    broker
        .snapshot()
        .works
        .into_iter()
        .map(|work| (work.conversation_id, work.weight, work.label))
        .collect()
}

#[tokio::test]
async fn a_build_shows_under_way_until_it_ends_and_a_call_claude_reported_first_holds_its_grant() {
    // Requested 2026-12-16, after a chat whose wait for a slot had ended showed nothing while its
    // build ran: "add both the icon and the info card while running the thing".
    let folder = tempfile::tempdir().unwrap();
    let broker = broker_with(vec![], Some(folder.path().join("history.jsonl")));
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    // Claude Code reports a call as started before it asks the gate.
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    assert!(broker
        .gate("ui", "cargo build --release", Some(&build.id), "pc_wait")
        .is_none());
    let view = broker.snapshot();
    assert_eq!(view.works.len(), 1);
    let work = &view.works[0];
    assert_eq!(
        (work.conversation_id.as_str(), work.weight, work.run),
        ("ui", "build", None)
    );
    assert_eq!(work.label, "`cargo build --release`");
    assert_eq!(work.bytes, Some(view.grants[0].bytes));
    assert_eq!(work.since, view.grants[0].since);
    assert_eq!(work.waited_ms, None);
    // One slot on eight cores: another chat's build is refused, and never ran.
    broker.run_started("run-art", "art");
    let (other, _) = command("other", "dotnet build");
    broker.tool("run-art", &other);
    assert!(broker
        .gate("art", "dotnet build", Some(&other.id), "pc_wait")
        .is_some());
    assert_eq!(under_way(&broker).len(), 1);
    // It ends: nothing is under way, though its grant holds its memory a little longer, and no
    // longer than that.
    broker.tool("run-ui", &built);
    assert!(under_way(&broker).is_empty());
    assert_eq!(broker.snapshot().grants.len(), 1);
    {
        let mut state = broker.lock();
        let now = Instant::now();
        assert!(!broker.settle_grants(&mut state, None, None, now));
        assert!(broker.settle_grants(&mut state, None, None, now + builds::RAMP));
        // The other chat waited for its slot 21 seconds by now.
        let waiting = &mut state.slots[0];
        waiting.since = now.checked_sub(Duration::from_secs(21)).unwrap();
        waiting.granted = None;
    }
    let (again, _) = command("again", "dotnet build");
    broker.tool("run-art", &again);
    assert!(broker
        .gate("art", "dotnet build", Some(&again.id), "pc_wait")
        .is_none());
    let work = broker.snapshot().works.remove(0);
    assert_eq!(work.conversation_id, "art");
    let waited = work.waited_ms.unwrap();
    assert!((21_000..22_000).contains(&waited), "{waited}");
}

#[tokio::test]
async fn a_run_holds_its_grant_for_as_long_as_it_runs() {
    // Found 2026-12-16: a test suite of a Claude chat had let go of its memory while it still ran,
    // two minutes after it began, as if it had never started.
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    broker.run_started("run-ui", "ui");
    let suite = r#"& "D:\p\Tools\Run-Tests.ps1" -Name all"#;
    let (tests, tested) = command("tests", suite);
    broker.tool("run-ui", &tests);
    assert!(broker
        .gate("ui", suite, Some(&tests.id), "pc_wait")
        .is_none());
    let work = broker.snapshot().works.remove(0);
    assert_eq!((work.weight, work.run), ("run", Some("tests")));
    let later = Instant::now() + GRANT + Duration::from_secs(3600);
    assert!(!broker.settle_grants(&mut broker.lock(), None, None, later));
    assert_eq!(broker.snapshot().works[0].bytes, Some(builds::RUN_FREE));
    broker.tool("run-ui", &tested);
    assert!(broker.settle_grants(&mut broker.lock(), None, None, later));
    assert!(broker.snapshot().grants.is_empty());
}

#[tokio::test]
async fn a_build_s_grant_ends_soon_after_it_or_with_the_reply_that_reported_it() {
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    let start = |run: &str| {
        broker.lock().last_build = None;
        broker.run_started(run, "ui");
        // Claude Code reports a call as started before it asks the gate.
        let (build, built) = command(run, "cargo build");
        broker.tool(run, &build);
        assert!(broker
            .gate("ui", "cargo build", Some(&build.id), "pc_wait")
            .is_none());
        built
    };
    let built = start("run-1");
    broker.tool("run-1", &built);
    let later = Instant::now() + builds::RAMP;
    assert!(broker.settle_grants(&mut broker.lock(), None, None, later));
    // A message that takes a waiting reply over ends it while its chat goes on.
    start("run-2");
    broker.run_started("run-3", "ui");
    broker.run_ended("run-2");
    let later = Instant::now() + builds::RAMP;
    assert!(broker.settle_grants(&mut broker.lock(), None, None, later));
}

#[tokio::test]
async fn every_build_a_chat_runs_side_by_side_shows() {
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    broker.run_started("run-ui", "ui");
    let (check, checked) = command("check", "cargo check");
    let (test, _) = command("test", "cargo test -p view");
    for (call, asked) in [(&check, "cargo check"), (&test, "cargo test -p view")] {
        // The build before had its half minute to grow.
        broker.lock().last_build = None;
        broker.tool("run-ui", call);
        assert!(broker
            .gate("ui", asked, Some(&call.id), "pc_wait")
            .is_none());
    }
    let mut works = broker.snapshot().works;
    works.sort_by(|a, b| a.label.cmp(&b.label));
    assert_eq!(
        works.iter().map(|w| w.label.as_str()).collect::<Vec<_>>(),
        ["`cargo check`", "`cargo test -p view`"]
    );
    // Each holds the memory it was granted: until 2026-12-24 the second build of a chat let go of
    // the first one's, which other chats' builds then started on.
    assert!(works[0].bytes.is_some() && works[1].bytes.is_some());
    broker.tool("run-ui", &checked);
    assert_eq!(
        under_way(&broker),
        [("ui".into(), "build", "`cargo test -p view`".into())]
    );
}

#[tokio::test]
async fn a_command_a_measurement_refused_is_not_under_way() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    broker.run_started("run-ui", "ui");
    let (build, _) = command("build", "cargo build");
    broker.tool("run-ui", &build);
    assert_eq!(under_way(&broker).len(), 1);
    assert!(broker
        .gate("ui", "cargo build", Some(&build.id), "pc_wait")
        .is_some());
    assert!(under_way(&broker).is_empty());
}

#[tokio::test]
async fn the_window_hears_as_work_begins_and_ends_with_nothing_reserved() {
    let told: Arc<Mutex<Vec<usize>>> = Arc::default();
    let left: Arc<Mutex<Vec<BackgroundWork>>> = Arc::default();
    let (record, background) = (told.clone(), left.clone());
    let broker = Broker::new(
        Box::new(move |snapshot: &Snapshot| record.lock().unwrap().push(snapshot.works.len())),
        Box::new(|_| None),
        Box::new(move || background.lock().unwrap().clone()),
        None,
    );
    let heard = || std::mem::take(&mut *told.lock().unwrap());
    broker.run_started("run-ui", "ui");
    let (status, seen) = command("status", "git status");
    broker.tool("run-ui", &status);
    broker.tool("run-ui", &seen);
    assert!(heard().is_empty(), "a light command changes nothing here");
    let (build, _) = command("build", "cargo build");
    broker.tool("run-ui", &build);
    // The same call reported again, as its time passes, says nothing new.
    broker.tool("run-ui", &build);
    let (tests, _) = command("tests", "pwsh -File Tools/Run-Tests.ps1");
    broker.tool("run-ui", &tests);
    assert_eq!(heard(), [1, 2]);
    // Its reply ends with both left in the background: the build goes on for its chat until the
    // CLI no longer lists it, and the tests are no work of its chat's any more.
    *left.lock().unwrap() = [&build, &tests]
        .map(|call| BackgroundWork {
            conversation: "ui".into(),
            id: call.id.clone(),
            label: "left".into(),
            ..Default::default()
        })
        .to_vec();
    broker.run_ended("run-ui");
    assert_eq!(heard(), [1]);
    assert_eq!(
        under_way(&broker),
        [("ui".into(), "build", "`cargo build`".into())]
    );
    broker.changed();
    assert!(heard().is_empty());
    left.lock().unwrap().clear();
    broker.changed();
    assert_eq!(heard(), [0]);
    // A reply that ends with its command, as one stopped does, leaves nothing.
    broker.run_started("run-ui-2", "ui");
    broker.tool("run-ui-2", &build);
    broker.run_ended("run-ui-2");
    assert_eq!(heard(), [1, 0]);
}

#[tokio::test]
async fn what_a_taken_over_reply_waited_for_stays_its_chat_s_and_lets_go_of_its_memory_as_it_ends()
{
    // A message the user sends takes over a reply that only waits for background work, whose end
    // the reply that goes on never reports here.
    let left: Arc<Mutex<Vec<BackgroundWork>>> = Arc::default();
    let background = left.clone();
    let broker = Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(move || background.lock().unwrap().clone()),
        None,
    );
    broker.read_with(roomy);
    broker.run_started("run-1", "ui");
    let suite = "pwsh -File Tools/Run-Tests.ps1";
    let (build, _) = command("build", "cargo build");
    let (tests, _) = command("tests", suite);
    for (call, asked) in [(&tests, suite), (&build, "cargo build")] {
        broker.tool("run-1", call);
        assert!(broker
            .gate("ui", asked, Some(&call.id), "pc_wait")
            .is_none());
    }
    let running = |calls: &[&ToolActivity]| {
        *left.lock().unwrap() = calls
            .iter()
            .map(|call| BackgroundWork {
                conversation: "ui".into(),
                id: call.id.clone(),
                label: "left".into(),
                ..Default::default()
            })
            .collect();
        broker.changed();
    };
    running(&[&build, &tests]);
    broker.run_started("run-2", "ui");
    broker.run_ended("run-1");
    let weights = || {
        let mut weights: Vec<_> = under_way(&broker).into_iter().map(|w| w.1).collect();
        weights.sort();
        weights
    };
    assert_eq!(weights(), ["build", "run"]);
    // The build holds its memory until it ends, then for the rest of its half minute at most.
    let later = Instant::now() + builds::RAMP;
    assert!(!broker.settle_grants(&mut broker.lock(), None, None, later));
    // A chat whose reply ended holds it on, and so does what its next reply asks for.
    broker.run_ended("run-2");
    assert_eq!(weights(), ["build"]);
    broker.run_started("run-3", "ui");
    assert!(broker
        .gate("ui", "cargo check", Some("claude:check"), "pc_wait")
        .is_none());
    let on = |state: &State| {
        let mut on = state.grants.iter();
        on.any(|g| g.call.as_ref() == Some(&build.id))
    };
    assert!(on(&broker.lock()));
    broker.end_grants(&mut broker.lock(), |g| {
        g.asked.as_deref() == Some("claude:check")
    });
    broker.run_started("run-2", "ui");
    broker.run_ended("run-3");
    running(&[&tests]);
    assert!(broker.settle_grants(&mut broker.lock(), None, None, later));
    assert!(weights().is_empty(), "its chat's reply had ended meanwhile");
    // Reported again by the reply that goes on, it shows once.
    broker.tool("run-2", &tests);
    assert_eq!(weights(), ["run"]);
    // Left running once its chat no longer replies, it is no work of its chat's.
    broker.run_ended("run-2");
    assert!(weights().is_empty());
}

/// A build a reply left in the background compiles on beside the next reply's, and what it built
/// may run on for hours, as `cargo run` left open for its user does: that holds no memory of a build.
#[tokio::test]
async fn a_build_left_running_holds_its_memory_while_it_compiles_and_no_longer() {
    let left: Arc<Mutex<Vec<BackgroundWork>>> = Arc::default();
    let background = left.clone();
    let broker = Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(move || background.lock().unwrap().clone()),
        None,
    );
    broker.read_with(roomy);
    broker.run_started("run-1", "ui");
    let (app, _) = command("app", "cargo run -p app");
    broker.tool("run-1", &app);
    assert!(asks(&broker, "ui".into(), "cargo run -p app", &app.id).is_none());
    left.lock().unwrap().push(BackgroundWork {
        conversation: "ui".into(),
        id: app.id.clone(),
        label: "left".into(),
        ..Default::default()
    });
    broker.changed();
    broker.run_ended("run-1");
    // The next reply builds as well: the first one's grant is not given up for it.
    broker.run_started("run-2", "ui");
    let (check, _) = command("check", "cargo check");
    broker.tool("run-2", &check);
    assert!(asks(&broker, "ui".into(), "cargo check", &check.id).is_none());
    let process = |pid: u32, parent: u32, name: &str| machine::Process {
        pid,
        parent,
        name: name.into(),
        cpu_ms: 0,
        memory: 1 << 30,
        private: 1 << 30,
        began: 20,
        system: false,
        wants: None,
    };
    let began = Instant::now();
    let later = began + builds::RAMP;
    let members = jobs::Members {
        chats: HashMap::from([(10, "ui".to_string()), (20, "ui".to_string())]),
        ..Default::default()
    };
    let settle = |processes: Vec<machine::Process>| {
        let reading = reading(began, 0, 32, 40 << 30, processes);
        let owners = machine::Owners::new(&reading, &members, 999);
        let mut state = broker.lock();
        broker.settle_grants(&mut state, Some(&reading), Some(&owners), later);
        let calls = state.grants.iter().filter_map(|g| g.call.clone());
        calls.collect::<Vec<String>>()
    };
    let compiles = vec![process(10, 1, "cargo.exe"), process(20, 10, "rustc.exe")];
    assert_eq!(settle(compiles), [app.id.clone(), check.id.clone()]);
    // It has compiled and runs: its CLI lists it on, and its memory is free.
    let runs = vec![process(10, 1, "cargo.exe"), process(20, 10, "app.exe")];
    assert_eq!(settle(runs), vec![check.id.clone()]);
    assert_eq!(broker.lock().left.len(), 1);
}

#[tokio::test]
async fn the_window_names_the_chats_waiting_for_the_computer() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Frame timing", None);
    broker.run_started("run-ui", "ui");
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("ui", &CancellationToken::new(), &quiet).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    // Its row in the sidebar marks it (requested 2026-11-26).
    assert_eq!(broker.snapshot().waiting, ["ui"]);
    broker.release("bench");
    let free = waiting.await.unwrap().unwrap();
    assert!(free.starts_with("The computer is free again"), "{free}");
    assert!(broker.snapshot().waiting.is_empty());
    assert!(broker.snapshot().waits.is_empty());
}

#[tokio::test]
async fn the_window_says_what_waits_and_on_whose_work() {
    // Requested 2026-11-28: "I can't know what they're waiting or who they're waiting".
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    let before = epoch_ms();
    broker.reserve("run-bench", "bench", "Frame timing", None);
    // The window waits for the build, since it began.
    let view = broker.snapshot();
    let blocker = &view.reservations[0].waiting_for[0];
    assert_eq!(
        (blocker.conversation_id.as_str(), blocker.label.as_str()),
        ("ui", "`cargo build --release`")
    );
    assert!(blocker.since >= before.saturating_sub(1000) && blocker.since <= epoch_ms());
    // A chat whose command waits says which: as Claude Code reported it, with its description,
    // or as the gate read it.
    broker.run_started("run-art", "art");
    let mut decoder = ToolDecoder::default();
    let tests = decoder
        .decode(
            "claude",
            &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"npm test","description":"Run the unit tests"}}]}}),
        )
        .pop()
        .unwrap();
    broker.tool("run-art", &tests);
    assert!(broker
        .gate("art", "npm test", Some(&tests.id), "pc_wait")
        .is_some());
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("art", &CancellationToken::new(), &quiet).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    let view = broker.snapshot();
    assert_eq!(view.waits.len(), 1);
    assert_eq!(view.waits[0].conversation_id, "art");
    assert_eq!(
        view.waits[0].label.as_deref(),
        Some("Run the unit tests `npm test`")
    );
    assert!(view.waits[0].since >= before.saturating_sub(1000));
    // A tool call names its tool and server.
    assert!(broker
        .gate_call("art", "unreal-mcp", "execute_python", None, "pc_wait")
        .is_some());
    assert_eq!(
        broker.snapshot().waits[0].label.as_deref(),
        Some("execute_python of unreal-mcp")
    );
    broker.tool("run-ui", &built);
    broker.release("bench");
    waiting.await.unwrap().unwrap();
    assert!(broker.snapshot().waits.is_empty());
}

#[tokio::test]
async fn a_build_waiting_for_a_slot_says_why_and_which_builds_hold_them() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, _) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    assert!(broker
        .gate(
            "art",
            "pwsh -File Tools/Build.ps1 -Target Bluevox",
            None,
            "pc_wait"
        )
        .is_some());
    let view = broker.snapshot();
    let slot = &view.slots[0];
    assert_eq!(slot.label, "`pwsh -File Tools/Build.ps1 -Target Bluevox`");
    assert_eq!((slot.why, slot.need), ("memory", Some(builds::BESIDE_FREE)));
    let builds = view.builds.as_ref().unwrap();
    assert_eq!(builds.available, Some(9 << 30));
    assert_eq!(
        builds
            .running
            .iter()
            .map(|b| (b.conversation_id.as_deref(), b.label.as_str()))
            .collect::<Vec<_>>(),
        [(Some("ui"), "`cargo build --release`")]
    );
}

#[tokio::test]
async fn a_chat_in_line_for_its_turn_waits_for_its_turn_while_another_measures() {
    let broker = broker_with(vec![], None);
    let key = named::key("github.com/simpx-tech/bluevox");
    broker.run_started("run-bench", "bench");
    broker.take_turn(
        "run-bench",
        "bench",
        &key,
        "github.com/simpx-tech/bluevox",
        true,
        "Final pipeline and push",
    );
    broker.run_started("run-ui", "ui");
    broker.take_turn(
        "run-ui",
        "ui",
        &key,
        "github.com/simpx-tech/bluevox",
        true,
        "Final pipeline and push",
    );
    // A third chat measures, and holds other chats' commands meanwhile.
    broker.run_started("run-perf", "perf");
    broker.reserve("run-perf", "perf", "Frame timing", None);
    let (told, tell) = heard();
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("ui", &CancellationToken::new(), &tell).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    // Its wait is for its turn, as its time report says, and no wait the measurement caused.
    assert_eq!(*told.lock().unwrap(), [None, Some("turn")]);
    assert!(broker.snapshot().waiting.is_empty());
    assert_eq!(broker.snapshot().reservations[0].held, 0);
    // Its turn comes while the measurement still holds the computer: it hears so at once, since Git's
    // landing steps run beside that, and that the rest of its work waits on.
    broker.release_turns("bench", Some(&key));
    let came = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        came.starts_with("Your turn came after")
            && came.ends_with("The computer is still reserved (Git's landing steps run all the same): call pc_wait again before running what waits for it."),
        "{came}"
    );
    assert!(broker
        .gate("ui", "git push origin main", None, "pc_wait")
        .is_none());
    let (told, tell) = heard();
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("ui", &CancellationToken::new(), &tell).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(*told.lock().unwrap(), [None, Some("held")]);
    broker.release("perf");
    let free = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(free.starts_with("The computer is free again"), "{free}");
}

/// A grant a chat's work took `ago` from now, as `hold_grant` makes one.
fn grant_of(weight: builds::Weight, bytes: u64, ago: Duration, signature: Option<&str>) -> Grant {
    let now = Instant::now();
    Grant {
        id: 0,
        conversation: String::new(),
        agent: None,
        alone: true,
        top: None,
        names: None,
        command: String::new(),
        sure: false,
        in_wsl: false,
        weight,
        bytes,
        usual: steady(bytes),
        used: Use::default(),
        at: now.checked_sub(ago).unwrap_or(now),
        at_ms: epoch_ms(),
        waited: Duration::ZERO,
        stood: Duration::ZERO,
        asked: None,
        call: None,
        ended: false,
        train: false,
        compiled: false,
        signature: signature.map(String::from),
        base: Some(0),
        peak: 0,
        pace: None,
        label: None,
    }
}

/// Has `chat`'s work hold `grant`, in place of what it held.
fn hold_for(state: &mut State, chat: &str, grant: Grant) {
    state.grants.retain(|g| g.conversation != chat);
    state.grants.push(Grant {
        conversation: chat.into(),
        ..grant
    });
}
/// What `chat`'s newest work holds.
fn held_by<'a>(state: &'a State, chat: &str) -> &'a Grant {
    let newest = state.grants.iter().rfind(|g| g.conversation == chat);
    newest.unwrap_or_else(|| panic!("{chat} holds nothing"))
}

/// Thirty-two cores with five gigabytes free.
fn five_free() -> Option<machine::Reading> {
    Some(reading(Instant::now(), 0, 32, 5 << 30, vec![]))
}
/// Thirty-two cores with nine gigabytes free: room for one compiler beside what a grant keeps.
fn nine_free() -> Option<machine::Reading> {
    Some(reading(Instant::now(), 0, 32, 9 << 30, vec![]))
}

#[tokio::test]
async fn a_run_needs_what_runs_of_its_kind_took_at_their_most_and_each_run_s_peak_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("history.jsonl");
    let broker = broker_with(vec![], Some(history.clone()));
    broker.read_with(five_free);
    {
        let mut state = broker.lock();
        // Filtered test runs took 2 GB at their most: one needs 3 GB free.
        state
            .peaks
            .insert("run-tests -filter".into(), vec![2 << 30]);
        // Another chat's work holds memory, so a run needs room of its own.
        hold_for(
            &mut state,
            "bench",
            grant_of(builds::Weight::Build, 0, Duration::ZERO, None),
        );
    }
    broker.run_started("run-ui", "ui");
    assert!(broker
        .gate(
            "ui",
            "pwsh -File Tools/Run-Tests.ps1 -Filter Bluevox.Water -Name water",
            None,
            "pc_wait"
        )
        .is_none());
    assert_eq!(held_by(&broker.lock(), "ui").bytes, 3 << 30);
    assert_eq!(
        held_by(&broker.lock(), "ui").signature.as_deref(),
        Some("run-tests -filter")
    );
    // A kind of run never measured still asks for 8 GB, and only 2 GB are left beside the first.
    broker.run_started("run-art", "art");
    let reason = broker
        .gate(
            "art",
            "pwsh -File Tools/Run-Game.ps1 -Mode net -Timeline t.txt",
            None,
            "pc_wait",
        )
        .unwrap();
    assert!(
        reason
            .contains("a game or test run needs 8.0 GB of free memory (commit) and 2.0 GB is free"),
        "{reason}"
    );
    // A run's peak, the most its chat used beyond what it used as it began, is kept with its kind
    // once its grant ends, and saved beside the history.
    {
        let mut state = broker.lock();
        let mut ran = grant_of(
            builds::Weight::Run,
            3 << 30,
            Duration::from_secs(60),
            Some("run-tests -filter"),
        );
        ran.peak = 6 << 30;
        hold_for(&mut state, "ui", ran);
        broker.end_grants(&mut state, |g| g.conversation == "ui");
        assert_eq!(state.peaks["run-tests -filter"], [2 << 30, 6 << 30]);
        // One that ended at once was never read, and counts for nothing.
        let mut short = grant_of(
            builds::Weight::Run,
            3 << 30,
            Duration::ZERO,
            Some("run-editor"),
        );
        short.peak = 1 << 30;
        hold_for(&mut state, "ui", short);
        broker.end_grants(&mut state, |g| g.conversation == "ui");
        assert!(!state.peaks.contains_key("run-editor"));
    }
    let saved: HashMap<String, Vec<u64>> =
        serde_json::from_slice(&std::fs::read(folder.path().join(PEAKS)).unwrap()).unwrap();
    assert_eq!(saved["run-tests -filter"], [2 << 30, 6 << 30]);
    // A broker started later reads them back.
    let again = broker_with(vec![], Some(history));
    assert_eq!(again.lock().peaks["run-tests -filter"].len(), 2);
}

#[tokio::test]
async fn a_build_short_of_room_for_two_compilers_waits_a_while_and_its_wait_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("history.jsonl");
    let broker = broker_with(vec![], Some(history.clone()));
    broker.read_with(nine_free);
    // Alone, a build starts with what there is.
    assert!(broker.gate("ui", "cargo build", None, "pc_wait").is_none());
    broker.lock().grants.clear();
    // Beside other chats' work holding memory, one compiler's room makes it wait for a second.
    hold_for(
        &mut broker.lock(),
        "bench",
        grant_of(builds::Weight::Run, 0, Duration::ZERO, None),
    );
    broker.run_started("run-ui", "ui");
    let reason = broker
        .gate("ui", "cargo build", Some("claude:b1"), "pc_wait")
        .unwrap();
    assert!(
        reason.contains("it would start with memory for 1 compiler")
            && reason.contains("waits up to 3m 0s since it first asked for room for two"),
        "{reason}"
    );
    assert_eq!(broker.lock().slots[0].why, "compilers");
    // Once it has waited that long, it starts with what there is, and its wait is kept.
    {
        let mut state = broker.lock();
        let now = Instant::now();
        state.slots[0].since = now
            .checked_sub(builds::FEW_WAIT + Duration::from_secs(1))
            .unwrap_or(now);
    }
    assert!(broker
        .gate("ui", "cargo build", Some("claude:b2"), "pc_wait")
        .is_none());
    assert!(broker.snapshot().slots.is_empty());
    // Another chat's build waits for room beside the first, and its reply ends.
    let (build, _) = command("build", "cargo build");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    broker.read_with(little_memory);
    assert!(broker
        .gate("art", "dotnet build", None, "pc_wait")
        .is_some());
    broker.run_ended("run-art");
    let waits: Vec<Value> = read_history(&history)
        .into_iter()
        .filter(|r| r["kind"] == "wait")
        .collect();
    assert_eq!(waits.len(), 2, "{waits:?}");
    assert_eq!(waits[0]["conversationId"], "ui");
    assert_eq!(waits[0]["why"], "compilers");
    assert_eq!(waits[0]["endedBy"], "started");
    assert_eq!(waits[0]["weight"], "build");
    assert!(waits[0]["waitedMs"].as_u64().unwrap() >= ms(builds::FEW_WAIT));
    assert_eq!(waits[1]["conversationId"], "art");
    assert_eq!(waits[1]["why"], "memory");
    assert_eq!(waits[1]["endedBy"], "reply");
}

#[tokio::test]
async fn a_build_of_a_measured_kind_asks_what_its_kind_took_and_starts_beside_others_at_once() {
    // Requested 2026-12-06, after an incremental `cargo build` in one repository was granted the
    // 26 GB an Unreal build in another could have used, and held that build back for 42 seconds.
    let folder = tempfile::tempdir().unwrap();
    let (main, worktrees) = repository_with_train(folder.path(), &["sizes"]);
    let kind = "cargo build in github.com/simpx-tech/bluevox";
    // Every checkout and worktree of a repository shares its kinds of build, and a folder this
    // computer does not read, such as a chat's inside WSL, gives way to the next.
    assert_eq!(
        build_kind("cargo build", &[main.as_path()]).as_deref(),
        Some(kind)
    );
    assert_eq!(
        build_kind(
            "cargo build",
            &[Path::new("/home/me/bluevox"), worktrees[0].as_path()]
        )
        .as_deref(),
        Some(kind)
    );
    assert_eq!(
        build_kind("cargo build", &[Path::new("/home/me/bluevox")]),
        None
    );
    assert_eq!(build_kind(r".\Tools\Build.ps1", &[main.as_path()]), None);
    // A kind never measured is granted as every build was, and its peak is read for next time.
    let unreal = r".\Tools\Build.ps1 -Target Bluevox";
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    broker.run_started("run-art", "art");
    assert!(broker
        .gate_in("art", "cargo build", &[main.as_path()], None, "pc_wait")
        .is_none());
    {
        let state = broker.lock();
        let grant = held_by(&state, "art");
        assert_eq!(
            (grant.bytes, grant.signature.as_deref()),
            (builds::GRANT_MOST, Some(kind))
        );
        assert!(state.last_build.is_some());
    }
    // Builds of it took 1 GB at their most and held half of one on average: one is granted that, and
    // leaves no last build to give time to grow.
    let held = vec![1u64 << 28, 3 << 28];
    let usual = Usual::of(&[1 << 29, 1 << 30], &held, &[]).unwrap();
    assert_eq!(usual.bytes, 1 << 29);
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    let measured = |broker: &Broker| {
        let mut state = broker.lock();
        state.peaks.insert(kind.into(), vec![1 << 29, 1 << 30]);
        state.means.insert(kind.into(), held.clone());
    };
    measured(&broker);
    broker.run_started("run-art", "art");
    assert!(broker
        .gate_in(
            "art",
            "cargo build",
            &[worktrees[0].as_path()],
            Some("claude:cargo"),
            "pc_wait"
        )
        .is_none());
    let (cargo, _) = command("cargo", "cargo build");
    broker.tool("run-art", &cargo);
    {
        let state = broker.lock();
        let grant = held_by(&state, "art");
        assert_eq!(
            (grant.bytes, grant.usual, grant.signature.as_deref()),
            (usual.bytes, usual, Some(kind))
        );
        assert!(state.last_build.is_none());
    }
    // So an Unreal build of another chat starts beside it at once, granted the rest.
    broker.run_started("run-ui", "ui");
    assert!(broker.gate("ui", unreal, None, "pc_wait").is_none());
    assert_eq!(held_by(&broker.lock(), "ui").bytes, builds::GRANT_MOST);
    // And beside an Unreal build that just began, one starts at once on what it needs.
    let broker = broker_with(vec![], None);
    broker.read_with(twenty_free);
    measured(&broker);
    broker.run_started("run-ui", "ui");
    assert!(broker
        .gate("ui", unreal, Some("claude:build"), "pc_wait")
        .is_none());
    let (build, built) = command("build", unreal);
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    assert!(broker
        .gate_in("art", "cargo build", &[main.as_path()], None, "pc_wait")
        .is_none());
    assert_eq!(held_by(&broker.lock(), "art").bytes, usual.bytes);
    // Unless what it needs is not free: then it waits, told what builds of its kind take.
    broker.lock().peaks.insert(
        "cargo test in github.com/simpx-tech/bluevox".into(),
        vec![4 << 30],
    );
    broker.run_started("run-bench", "bench");
    let reason = broker
        .gate_in("bench", "cargo test", &[main.as_path()], None, "pc_wait")
        .unwrap();
    assert!(
        reason.contains(
            "builds like it (`cargo test in github.com/simpx-tech/bluevox`) usually hold 2.2 GB and may need 10.4 GB of free memory, and 1.3 GB is free"
        ),
        "{reason}"
    );
    {
        let view = broker.snapshot();
        let tests = Usual::of(&[4 << 30], &[], &[]).unwrap();
        assert_eq!(
            (view.slots[0].why, view.slots[0].need),
            ("memory", Some(tests.need()))
        );
    }
    // Once the Unreal build ended, the slot kept for it holds what its kind takes.
    broker.tool("run-ui", &built);
    {
        let mut state = broker.lock();
        let reading = twenty_free();
        broker.grant(
            &mut state,
            reading.as_ref(),
            None,
            Instant::now() + builds::RAMP,
        );
        assert!(state.grants.iter().all(|g| g.conversation != "ui"));
        let kept = &state.slots[0];
        assert!(kept.granted.is_some());
        assert_eq!(Some(kept.bytes), kept.usual.map(|usual| usual.bytes));
    }
    assert!(broker
        .gate_in("bench", "cargo test", &[main.as_path()], None, "pc_wait")
        .is_none());
    let tests = Usual::of(&[4 << 30], &[], &[]).unwrap();
    assert_eq!(held_by(&broker.lock(), "bench").usual, tests);
    // A build's peak is kept once its chat's compilers were seen: one inside WSL, whose
    // compilers this computer does not see, or one that compiled nothing would teach its kind
    // to ask too little.
    let mut state = broker.lock();
    let mut unseen = grant_of(
        builds::Weight::Build,
        usual.bytes,
        Duration::from_secs(60),
        Some(kind),
    );
    unseen.peak = 200 << 20;
    hold_for(&mut state, "art", unseen);
    broker.end_grants(&mut state, |g| g.conversation == "art");
    assert_eq!(state.peaks[kind], [1 << 29, 1 << 30]);
    let mut seen = grant_of(
        builds::Weight::Build,
        usual.bytes,
        Duration::from_secs(60),
        Some(kind),
    );
    seen.peak = 5 << 30;
    seen.compiled = true;
    // Read to hold 5 GB for 10 seconds and 1 GB for 30, and to want six threads.
    let now = Instant::now();
    seen.used.reads(0, now);
    seen.used.reads(5 << 30, now + Duration::from_secs(10));
    seen.used.reads(1 << 30, now + Duration::from_secs(40));
    seen.used.wants(6.0, Duration::from_secs(40));
    hold_for(&mut state, "art", seen);
    broker.end_grants(&mut state, |g| g.conversation == "art");
    assert_eq!(state.peaks[kind], [1 << 29, 1 << 30, 5 << 30]);
    assert_eq!(state.means[kind][2..], [2 << 30]);
    assert_eq!(state.threads[kind], [6000]);
}

#[tokio::test]
async fn a_grant_counts_as_taken_only_what_its_chat_uses_beyond_what_it_used_as_it_began() {
    let broker = broker_with(vec![], None);
    let mut grant = grant_of(
        builds::Weight::Build,
        4 << 30,
        Duration::ZERO,
        Some("cargo build in github.com/simpx-tech/bluevox"),
    );
    // Its chat's CLI used 3 GB as its build began.
    grant.base = Some(3 << 30);
    hold_for(&mut broker.lock(), "art", grant);
    let members = jobs::Members {
        chats: HashMap::from([(10, "art".to_string())]),
        ..Default::default()
    };
    let using = |memory: u64| {
        let cli = machine::Process {
            pid: 10,
            parent: 1,
            name: "claude.exe".into(),
            cpu_ms: 0,
            memory,
            private: memory,
            began: 10,
            system: false,
            wants: None,
        };
        reading(Instant::now(), 0, 32, 10 << 30, vec![cli])
    };
    let state = broker.lock();
    // The build took nothing yet: all of its grant is held.
    let began = using(3 << 30);
    let owners = machine::Owners::new(&began, &members, 999);
    assert_eq!(
        available(&state, Some(&began), Some(&owners)),
        Some((6 << 30, 6 << 30))
    );
    // It took 1 GB of it.
    let later = using(4 << 30);
    let owners = machine::Owners::new(&later, &members, 999);
    assert_eq!(
        available(&state, Some(&later), Some(&owners)),
        Some((7 << 30, 7 << 30))
    );
    // Its chat's checker, which was given no memory, makes none of what the CLI uses the build's.
    drop(state);
    let mut state = broker.lock();
    state.grants.push(Grant {
        conversation: "art".into(),
        base: None,
        ..grant_of(builds::Weight::Heavy, 0, Duration::ZERO, None)
    });
    assert_eq!(
        available(&state, Some(&later), Some(&owners)),
        Some((7 << 30, 7 << 30))
    );
}

/// A checker was given a place and no memory: a game beside it starts as one alone does, and is told of no memory
/// that a checker holds.
#[tokio::test]
async fn what_was_given_no_memory_holds_none_back() {
    let broker = broker_with(vec![], None);
    broker.read_with(five_free);
    broker.run_started("run-web", "web");
    broker.run_started("run-art", "art");
    assert!(broker
        .gate("web", "npx eslint .", None, "pc_wait")
        .is_none());
    assert_eq!(broker.snapshot().grants, []);
    let game = "UnrealEditor.exe Game.uproject -game";
    assert!(broker.gate("art", game, None, "pc_wait").is_none());
    assert_eq!(broker.snapshot().grants.len(), 1);
}

/// Two changes can be told in either order: the older one, told last, left the chat that had measured running
/// beside the user's own programs until something else changed.
#[tokio::test]
async fn a_chat_that_measured_gives_way_again_whatever_is_told_late() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Pass times", None);
    let open = broker.snapshot();
    assert_eq!(open.reservations[0].phase, "open");
    broker.publish(open.clone());
    assert_eq!(broker.jobs.measured().as_deref(), Some("bench"));
    broker.release("bench").unwrap();
    assert_eq!(broker.jobs.measured(), None);
    broker.publish(open);
    assert_eq!(broker.jobs.measured(), None);
}

#[tokio::test]
async fn a_measurement_of_gpu_work_alone_holds_only_what_renders() {
    let broker = broker_with(vec![], None);
    broker.read_with(roomy);
    broker.run_started("run-ui", "ui");
    let (build, _) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-bench", "bench");
    let text = broker.reserve_scoped("run-bench", "bench", "Frame timing", None, Scope::Gpu);
    assert!(
        text.contains("This reservation is of GPU work alone"),
        "{text}"
    );
    // Another chat's build renders nothing: the window opens beside it.
    let first = broker.snapshot().reservations[0].clone();
    assert_eq!((first.scope, first.phase), ("gpu", "open"));
    // Builds and headless runs go on; a game waits.
    assert!(broker.gate("ui", "cargo test", None, "pc_wait").is_none());
    assert!(broker
        .gate(
            "ui",
            "UnrealEditor-Cmd.exe Game.uproject -ExecCmds=\"Automation RunTests Bluevox\" -nullrhi",
            None,
            "pc_wait"
        )
        .is_none());
    let held = broker
        .gate(
            "ui",
            "UnrealEditor.exe Game.uproject -game",
            None,
            "pc_wait",
        )
        .unwrap();
    assert!(
        held.contains("reserved this computer's GPU for a measurement of GPU work"),
        "{held}"
    );
    let status = broker.status("ui", None);
    assert!(status.contains("It reserved GPU work alone"), "{status}");
    let report = broker.release("bench").unwrap();
    assert_eq!(report.record["scope"], "gpu");
}

/// The repository github.com/simpx-tech/bluevox with a merge train: its main checkout, and a
/// worktree for each of `branches`, each branch on a commit of its own (`a…`, `b…`).
pub(super) fn repository_with_train(root: &Path, branches: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let main = root.join("main");
    let git = main.join(".git");
    std::fs::create_dir_all(git.join("refs").join("heads")).unwrap();
    std::fs::write(
        git.join("config"),
        "[remote \"origin\"]\n\turl = https://github.com/simpx-tech/bluevox.git\n",
    )
    .unwrap();
    std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::create_dir_all(main.join(".agent-studio")).unwrap();
    std::fs::write(
        main.join(train::CONFIG),
        r#"{"branch":"main","command":["land-train"],"maxCars":4}"#,
    )
    .unwrap();
    let worktrees = branches
        .iter()
        .enumerate()
        .map(|(index, branch)| {
            let own = git.join("worktrees").join(branch);
            std::fs::create_dir_all(&own).unwrap();
            std::fs::write(own.join("commondir"), "../..\n").unwrap();
            std::fs::write(own.join("HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
            std::fs::write(
                git.join("refs").join("heads").join(branch),
                format!("{:x}", index + 10).repeat(40),
            )
            .unwrap();
            let worktree = root.join("worktrees").join(branch);
            std::fs::create_dir_all(&worktree).unwrap();
            std::fs::write(
                worktree.join(".git"),
                format!("gitdir: {}\n", own.display()),
            )
            .unwrap();
            worktree
        })
        .collect();
    (main, worktrees)
}

/// A runner that hands each train it is given to the test, then reports what the test says.
pub(super) struct Rails {
    rides: tokio::sync::mpsc::UnboundedReceiver<train::Ride>,
    pub outcomes: tokio::sync::mpsc::UnboundedSender<Result<train::Outcome, String>>,
}
pub(super) fn rails(broker: &Broker) -> Rails {
    let (ride_tx, rides) = tokio::sync::mpsc::unbounded_channel();
    let (outcomes, outcome_rx) = tokio::sync::mpsc::unbounded_channel();
    let outcome_rx = Arc::new(tokio::sync::Mutex::new(outcome_rx));
    broker.run_trains_with(Arc::new(move |ride| {
        let (ride_tx, outcome_rx) = (ride_tx.clone(), outcome_rx.clone());
        Box::pin(async move {
            let _ = ride_tx.send(ride);
            outcome_rx
                .lock()
                .await
                .recv()
                .await
                .unwrap_or_else(|| Err("the test ended".into()))
        })
    }));
    Rails { rides, outcomes }
}
impl Rails {
    pub async fn next(&mut self) -> train::Ride {
        tokio::time::timeout(Duration::from_secs(10), self.rides.recv())
            .await
            .expect("a train left")
            .unwrap()
    }
}

#[tokio::test]
async fn a_merge_train_lands_the_branches_queued_and_gives_back_the_one_it_left_out() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("data").join("history.jsonl");
    let broker = broker_with(vec![], Some(history.clone()));
    let mut rails = rails(&broker);
    let (_, worktrees) =
        repository_with_train(folder.path(), &["worktree-rivers", "worktree-inventory"]);
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    let queued = broker
        .land("bench", &worktrees[0].join("Source"), "Fed rivers")
        .unwrap();
    assert!(
        queued.starts_with("Queued worktree-rivers (aaaaaaaaaa) on the merge train of github.com/simpx-tech/bluevox, to land on main"),
        "{queued}"
    );
    let second = broker
        .land("ui", &worktrees[1], "Inventory sorting")
        .unwrap();
    assert!(second.contains("1 car waits before it"), "{second}");
    // The train takes the landing turn, then a build slot, then both cars.
    broker.regrant();
    let ride = rails.next().await;
    let train_id = "train:github.com/simpx-tech/bluevox";
    assert_eq!(ride.conversation, train_id);
    assert_eq!(ride.config.branch, "main");
    let cars: Vec<(&str, &str)> = ride
        .cars
        .iter()
        .map(|c| (c.conversation.as_str(), c.branch.as_str()))
        .collect();
    assert_eq!(
        cars,
        [("bench", "worktree-rivers"), ("ui", "worktree-inventory")]
    );
    assert_eq!(ride.cars[0].title, "Chunk benchmark");
    assert_eq!(ride.cars[1].sha, "b".repeat(40));
    assert!(ride.env.iter().any(|(name, value)| name == GRANT_ENV
        && value.ends_with("train_github_com_simpx-tech_bluevox.json")));
    let snapshot = broker.snapshot();
    assert_eq!(snapshot.trains.len(), 1);
    assert!(snapshot.trains[0].started_at.is_some());
    assert!(snapshot.trains[0].cars.iter().all(|c| c.riding));
    assert_eq!(snapshot.turns[0].conversation_id, train_id);
    assert_eq!(snapshot.turns[0].purpose, "merge train of 2 branches");
    assert!(snapshot
        .grants
        .iter()
        .any(|g| g.conversation_id == train_id));
    let works = &snapshot.works;
    assert_eq!(works.len(), 1);
    assert_eq!(
        (works[0].conversation_id.as_str(), works[0].weight),
        (train_id, "build")
    );
    assert_eq!(
        works[0].label,
        "the merge train of github.com/simpx-tech/bluevox"
    );
    // The same commit again is no second car.
    let again = broker.land("bench", &worktrees[0], "Fed rivers").unwrap();
    assert!(
        again.starts_with("worktree-rivers (aaaaaaaaaa) is on the merge train of github.com/simpx-tech/bluevox running now"),
        "{again}"
    );
    assert_eq!(broker.snapshot().trains[0].cars.len(), 2);
    // A chat landing by hand waits behind the train.
    broker.run_started("run-art", "art");
    let asked = broker.take_turn(
        "run-art",
        "art",
        "landing:github.com/simpx-tech/bluevox",
        "the landing of github.com/simpx-tech/bluevox",
        true,
        "Final check and push",
    );
    assert!(
        asked.contains(
            "the merge train of github.com/simpx-tech/bluevox holds it (merge train of 2 branches)"
        ),
        "{asked}"
    );
    let status = broker.status("bench", None);
    assert!(
        status.contains("Merge train of github.com/simpx-tech/bluevox: on its way for")
            && status.contains("worktree-rivers (this chat: Fed rivers)"),
        "{status}"
    );
    // The chat whose branch rides waits for it, as for its turn.
    let (told, tell) = heard();
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("bench", &CancellationToken::new(), &tell).await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    assert_eq!(*told.lock().unwrap(), [None, Some("turn")]);
    rails
        .outcomes
        .send(Ok(train::Outcome {
            landed: vec![ride.cars[0].id.clone()],
            sha: Some("c".repeat(40)),
            ejected: vec![train::Ejected {
                id: ride.cars[1].id.clone(),
                reason: "it conflicts with main in Source/Inventory.cpp".into(),
                log: Some("merge.log".into()),
            }],
            requeue: vec![],
            note: Some("1 landed, 1 ejected".into()),
        }))
        .unwrap();
    let landed = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        landed.contains("your branch worktree-rivers (aaaaaaaaaa) landed on main of github.com/simpx-tech/bluevox at cccccccccc, on a merge train of 2 branches")
            && landed.contains("(1 landed, 1 ejected)")
            && landed.ends_with("nothing more to wait for."),
        "{landed}"
    );
    let ejected = broker.deliver("ui").unwrap();
    assert!(
        ejected.contains("your branch worktree-inventory (bbbbbbbbbb) left the merge train of github.com/simpx-tech/bluevox without landing: it conflicts with main in Source/Inventory.cpp (log: merge.log)"),
        "{ejected}"
    );
    // The chat landing by hand has the turn now, and hears that main moved.
    let moved = broker.deliver("art").unwrap();
    assert!(
        moved.contains("main of github.com/simpx-tech/bluevox moved to cccccccccc"),
        "{moved}"
    );
    let snapshot = broker.snapshot();
    assert!(snapshot.trains.is_empty());
    assert_eq!(snapshot.turns.len(), 1);
    assert_eq!(snapshot.turns[0].conversation_id, "art");
    assert!(snapshot.grants.is_empty());
    assert!(snapshot.works.is_empty());
    assert!(broker
        .status("art", None)
        .contains("Landed on github.com/simpx-tech/bluevox"));
    // The history keeps the train, its turn and its wait for a slot, once the train has written that.
    let written = || read_history(&history);
    comes(
        || written().iter().any(|r| r["kind"] == "train"),
        || std::fs::read_to_string(&history).unwrap_or_default(),
    )
    .await;
    let records = written();
    let train = records.iter().find(|r| r["kind"] == "train").unwrap();
    assert_eq!(train["repository"], "github.com/simpx-tech/bluevox");
    assert_eq!(train["cars"][0]["outcome"], "landed");
    assert_eq!(train["cars"][1]["outcome"], "ejected");
    assert!(records.iter().any(|r| r["kind"] == "turn"
        && r["conversationId"] == train_id
        && r["endedBy"] == "train"));
    assert!(records.iter().any(|r| r["kind"] == "wait"
        && r["conversationId"] == train_id
        && r["endedBy"] == "started"));
}

/// What arrives and what ends at the same moment is written by different threads.
#[test]
fn records_written_at_the_same_moment_are_all_kept() {
    let folder = tempfile::tempdir().unwrap();
    let history = folder.path().join("history.jsonl");
    let broker = broker_with(vec![], Some(history.clone()));
    let record = |thread: u64, n: u64| Report {
        text: String::new(),
        record: json!({"kind": "turn", "thread": thread, "n": n, "cars": [{"id": n}, {"id": thread}]}),
    };
    std::thread::scope(|scope| {
        for thread in 0..4 {
            let (broker, record) = (&broker, &record);
            scope.spawn(move || (0..200).for_each(|n| broker.keep(&record(thread, n))));
        }
    });
    assert_eq!(read_history(&history).len(), 800);
}

#[tokio::test]
async fn a_train_that_fails_gives_its_cars_back_and_twice_in_a_row_to_their_chats() {
    let folder = tempfile::tempdir().unwrap();
    let broker = broker_with(vec![], None);
    let mut rails = rails(&broker);
    let (_, worktrees) = repository_with_train(folder.path(), &["worktree-rivers"]);
    broker.run_started("run-bench", "bench");
    broker.land("bench", &worktrees[0], "Fed rivers").unwrap();
    broker.regrant();
    let _ = rails.next().await;
    rails.outcomes.send(Err("git fetch failed".into())).unwrap();
    // It goes first on the next train.
    let ride = rails.next().await;
    assert_eq!(ride.cars[0].conversation, "bench");
    let back = broker.deliver("bench").unwrap();
    assert!(
        back.contains("waits for the next merge train of github.com/simpx-tech/bluevox: the train failed: git fetch failed. It goes first."),
        "{back}"
    );
    rails.outcomes.send(Err("git fetch failed".into())).unwrap();
    for _ in 0..50 {
        if broker.snapshot().trains.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let given = broker.deliver("bench").unwrap();
    assert!(
        given.contains("the merge train failed 2 times in a row")
            && given.contains("Land by hand with pc_reserve and landing: true"),
        "{given}"
    );
    assert!(broker.snapshot().trains.is_empty());
    assert!(broker.snapshot().turns.is_empty());
}

#[tokio::test]
async fn a_car_waiting_for_its_train_can_be_brought_up_to_date_or_taken_off() {
    let folder = tempfile::tempdir().unwrap();
    let broker = broker_with(vec![], None);
    let (main, worktrees) = repository_with_train(folder.path(), &["worktree-rivers"]);
    broker.run_started("run-bench", "bench");
    // A chat holding the landing turn of the repository gives it to its own train.
    broker.take_turn(
        "run-bench",
        "bench",
        "landing:github.com/simpx-tech/bluevox",
        "the landing of github.com/simpx-tech/bluevox",
        true,
        "Push",
    );
    let queued = broker.land("bench", &worktrees[0], "Fed rivers").unwrap();
    assert!(
        queued.contains("The landing turn this chat held or waited for was released"),
        "{queued}"
    );
    // A new commit: the car carries it, in its place.
    std::fs::write(
        main.join(".git")
            .join("refs")
            .join("heads")
            .join("worktree-rivers"),
        "d".repeat(40),
    )
    .unwrap();
    let again = broker
        .land("bench", &worktrees[0], "Fed rivers, banks")
        .unwrap();
    assert!(
        again.starts_with("Brought up to date: worktree-rivers (dddddddddd)"),
        "{again}"
    );
    let cars = broker.snapshot().trains[0].cars.clone();
    assert_eq!(cars.len(), 1);
    assert_eq!(cars[0].purpose, "Fed rivers, banks");
    // Taken off before it left, the train gives back its turn.
    let off = broker.withdraw("bench").unwrap();
    assert!(
        off.starts_with("Took worktree-rivers (dddddddddd) off the merge train"),
        "{off}"
    );
    assert!(broker.snapshot().trains.is_empty());
    assert!(broker.snapshot().turns.is_empty());
    assert!(broker.withdraw("bench").is_none());
    // A branch on main itself, or a repository without a train, is refused.
    let on_main = broker.land("bench", &main, "x").unwrap_err();
    assert!(on_main.contains("is on main itself"), "{on_main}");
    std::fs::remove_file(main.join(train::CONFIG)).unwrap();
    let none = broker.land("bench", &worktrees[0], "x").unwrap_err();
    assert!(none.contains("has no merge train"), "{none}");
}

/// A Claude SDK call of `pc_land` with `arguments`, and its answer: whether it is an error, and its text.
fn land_call(arguments: serde_json::Value) -> serde_json::Value {
    json!({"type":"control_request","request_id":"r-1","request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":tools::LAND,"arguments":arguments}}}})
}
fn answered(value: &serde_json::Value) -> (bool, String) {
    let result = &value["response"]["response"]["mcp_response"]["result"];
    (
        result["isError"] == true,
        result["content"][0]["text"].as_str().unwrap().to_string(),
    )
}

/// Claude asks before each call. The chat worked in another worktree before, which another chat can have by now.
#[tokio::test]
async fn a_call_of_claude_s_on_an_earlier_worktree_is_refused() {
    use crate::worktrees::{names::Names, Place};
    let (own, one, two) = ("C:/trees/app/fix", "C:/trees/app/1", "C:/trees/app/2");
    let names = Names::new(&Place::Here, own, two, &[one.into()]).unwrap();
    let (names, chat) = (Arc::new(names), uuid::Uuid::new_v4().to_string());
    names.are_of(&chat);
    let session = tools::Session::new(broker_with(vec![], None), &chat, "run-moved");
    let why = |tool: &str, cwd: &str, input: serde_json::Value| {
        let asked = json!({"hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input,
            "tool_use_id": "toolu_1", "cwd": cwd});
        let hook = json!({"type": "control_request", "request_id": "hook-1",
            "request": {"subtype": "hook_callback", "callback_id": "studio-pc-gate", "input": asked}});
        let answer = session.answers(&hook).unwrap();
        let output = &answer["response"]["response"]["hookSpecificOutput"];
        output["permissionDecisionReason"]
            .as_str()
            .map(String::from)
    };
    let status = json!({"command": "git status"});
    for (tool, cwd, input) in [
        ("Read", two, json!({"file_path": format!("{one}/a.md")})),
        ("Bash", two, json!({"command": format!("cat {one}/a.md")})),
        ("Bash", two, json!({"command": "cat ../1/a.md"})),
        ("Bash", one, status.clone()),
        (
            "mcp__files__move",
            two,
            json!({"source": "a.md", "destination": format!("{one}/a.md")}),
        ),
    ] {
        let why = why(tool, cwd, input.clone()).unwrap_or_default();
        assert!(
            why.contains("no longer this chat's worktree") && why.contains(two),
            "{input}: {why}"
        );
    }
    let goes = json!({"file_path": format!("{two}/a.md"), "content": format!("It was in {one}.")});
    for (tool, input) in [("Write", goes), ("Bash", status)] {
        assert_eq!(why(tool, two, input), None);
    }
}

#[tokio::test]
async fn a_chat_begun_in_the_main_checkout_lands_the_worktree_it_works_in() {
    let folder = tempfile::tempdir().unwrap();
    let broker = broker_with(vec![], None);
    let (main, worktrees) = repository_with_train(folder.path(), &["worktree-rivers"]);
    broker.run_started("run-bench", "bench");
    let mut session = tools::Session::new(broker.clone(), "bench", "run-bench");
    session.folder(Some(main.clone()));
    // Nothing reported yet: the chat's folder, on main itself, is refused, with how to name a worktree.
    session
        .claude(&land_call(json!({"purpose":"Fed rivers"})))
        .unwrap();
    let (error, refused) = answered(&session.rx.recv().await.unwrap());
    assert!(
        error && refused.contains("is on main itself") && refused.contains("with path set to"),
        "{refused}"
    );
    // The session entered the worktree, as each hook of its own agent says (a sub-agent's does
    // not count), and pc_land lands that worktree's branch.
    let hook = |cwd: &Path, agent: Option<&str>| {
        let mut input = json!({"hook_event_name":"PreToolUse","tool_name":"mcp__agent_studio__pc_land","tool_input":{"purpose":"Fed rivers"},"tool_use_id":"toolu_1","cwd":cwd.to_string_lossy()});
        if let Some(agent) = agent {
            input["agent_id"] = json!(agent);
        }
        json!({"type":"control_request","request_id":"hook-1","request":{"subtype":"hook_callback","callback_id":"studio-pc-gate","input":input,"tool_use_id":"toolu_1"}})
    };
    let allowed = session.answers(&hook(&worktrees[0], None)).unwrap();
    assert_eq!(allowed["response"]["response"], json!({}));
    session.answers(&hook(&main, Some("agent-1"))).unwrap();
    session
        .claude(&land_call(json!({"purpose":"Fed rivers"})))
        .unwrap();
    let (error, queued) = answered(&session.rx.recv().await.unwrap());
    assert!(
        !error && queued.starts_with("Queued worktree-rivers (aaaaaaaaaa) on the merge train of github.com/simpx-tech/bluevox"),
        "{queued}"
    );
    assert_eq!(
        broker.snapshot().trains[0].cars[0].branch,
        "worktree-rivers"
    );
    // A path names the checkout instead: the main checkout is still on main, and a folder that is
    // not there is no checkout.
    session
        .claude(&land_call(
            json!({"purpose":"Fed rivers","path":main.to_string_lossy()}),
        ))
        .unwrap();
    let (error, named) = answered(&session.rx.recv().await.unwrap());
    assert!(error && named.contains("is on main itself"), "{named}");
    session
        .claude(&land_call(
            json!({"purpose":"Fed rivers","path":folder.path().join("gone").to_string_lossy()}),
        ))
        .unwrap();
    let (error, gone) = answered(&session.rx.recv().await.unwrap());
    assert!(
        error && gone.contains("is no folder on this computer"),
        "{gone}"
    );
}

#[tokio::test]
async fn a_chat_holding_its_landing_turn_runs_git_s_landing_steps_while_another_measures() {
    let broker = broker_with(vec![], None);
    broker.reserve("run-bench", "bench", "Profile", None);
    let push = "git fetch origin; git merge-base --is-ancestor origin/main HEAD; if ($LASTEXITCODE -eq 0) { git push origin HEAD:main }";
    // Without the landing turn a landing step waits, and its chat hears how to land; other work
    // hears nothing of it.
    let refused = broker.gate("ui", push, None, "pc_wait").unwrap();
    assert!(
        refused.contains("take it with pc_reserve and landing: true"),
        "{refused}"
    );
    let build = broker.gate("ui", "cargo build", None, "pc_wait").unwrap();
    assert!(!build.contains("landing"), "{build}");
    // Holding the turn, its landing steps run, and nothing else of its does, nor another chat's.
    broker.run_started("run-ui", "ui");
    broker.take_turn(
        "run-ui",
        "ui",
        "landing:github.com/simpx-tech/bluevox",
        "the landing of github.com/simpx-tech/bluevox",
        true,
        "Push",
    );
    assert!(broker.gate("ui", push, None, "pc_wait").is_none());
    assert!(broker
        .gate(
            "ui",
            "git push origin HEAD:main; cargo test",
            None,
            "pc_wait"
        )
        .is_some());
    assert!(broker
        .gate("art", "git push origin HEAD:main", None, "pc_wait")
        .is_some());
    // Running, the push is light, so it is no work that ran beside the measurement, unlike
    // another chat's test run.
    let (pushing, _) = command("push", "git push origin HEAD:main");
    broker.tool("run-ui", &pushing);
    broker.run_started("run-art", "art");
    let (testing, _) = command("test", "npm test");
    broker.tool("run-art", &testing);
    // Its turn given back, the steps wait again.
    broker.release_turns("ui", Some("landing:github.com/simpx-tech/bluevox"));
    assert!(broker
        .gate("ui", "git push origin HEAD:main", None, "pc_wait")
        .is_some());
    let report = broker.release("bench").unwrap();
    assert!(
        report.text.contains("`npm test`") && !report.text.contains("git push"),
        "{}",
        report.text
    );
}

#[tokio::test]
async fn a_workflow_s_command_waits_for_a_measurement_and_keeps_its_window_closed_while_it_runs() {
    let broker = broker_with(vec![], None);
    let tests = broker.ticket("workflow:run-1:job-1");
    assert_eq!(tests.admit("npm test", ""), Ok(()));
    // A measurement waits for it as for a chat's command, and names it.
    broker.run_started("run-bench", "bench");
    let text = broker.reserve("run-bench", "bench", "Frame timing", None);
    assert!(
        text.contains("- a workflow's command: `npm test`"),
        "{text}"
    );
    let view = &broker.snapshot().reservations[0];
    assert_eq!(view.phase, "draining");
    assert_eq!(view.waiting_for[0].conversation_id, "workflow:run-1:job-1");
    // Chats cannot write to it, nor stop it while it runs.
    let refused = broker
        .message("bench", "workflow:run-1:job-1", "hand over", false)
        .unwrap_err();
    assert!(
        refused.starts_with("A workflow's command (id workflow:run-1:job-1) reads no messages"),
        "{refused}"
    );
    let refused = broker
        .stop("bench", "workflow:run-1:job-1", &[1], false)
        .await
        .unwrap_err();
    assert!(
        refused.contains("still runs: it ends by itself"),
        "{refused}"
    );
    // Its end opens the window, and the next command waits for the measurement.
    drop(tests);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    let build = broker.ticket("workflow:run-1:job-2");
    assert_eq!(build.admit("cargo build", ""), Err("computer"));
    // A light one runs.
    assert_eq!(
        broker
            .ticket("workflow:run-1:job-3")
            .admit("git status", ""),
        Ok(())
    );
    let told = Arc::new(Mutex::new(vec![]));
    let waiting = {
        let told = told.clone();
        tokio::spawn(async move {
            let waited = build
                .wait(&CancellationToken::new(), &|what| {
                    told.lock().unwrap().push(what)
                })
                .await;
            (build, waited)
        })
    };
    for _ in 0..100 {
        if !broker.snapshot().waiting.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(broker.snapshot().waiting, ["workflow:run-1:job-2"]);
    assert_eq!(
        broker.snapshot().waits[0].label.as_deref(),
        Some("`cargo build`")
    );
    let report = broker.release("bench").unwrap();
    assert!(
        report.text.contains("a workflow's command"),
        "{}",
        report.text
    );
    let (build, waited) = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap();
    assert!(
        waited.unwrap().starts_with("The computer is free again"),
        "the wait returns once the measurement ends"
    );
    assert_eq!(*told.lock().unwrap(), ["computer"]);
    assert_eq!(build.admit("cargo build", ""), Ok(()));
    assert!(broker.lock().runs.contains_key("workflow:run-1:job-2"));
    drop(build);
    assert!(!broker.lock().runs.contains_key("workflow:run-1:job-2"));
}

#[tokio::test]
async fn a_workflow_s_build_waits_for_a_slot_holds_its_grant_and_gives_up_its_wait_when_stopped() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    // One build at a time on eight cores: the workflow's waits for a slot.
    let ticket = broker.ticket("workflow:run-2:job-1");
    assert_eq!(ticket.admit("cargo build", ""), Err("build"));
    assert_eq!(
        broker.snapshot().slots[0].conversation_id,
        "workflow:run-2:job-1"
    );
    let told = Arc::new(Mutex::new(vec![]));
    let waiting = {
        let told = told.clone();
        tokio::spawn(async move {
            let waited = ticket
                .wait(&CancellationToken::new(), &|what| {
                    told.lock().unwrap().push(what)
                })
                .await;
            (ticket, waited)
        })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    broker.tool("run-ui", &built);
    let (ticket, waited) = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap();
    assert!(waited.unwrap().starts_with("A build slot is free"));
    assert_eq!(*told.lock().unwrap(), ["build"]);
    // It takes its slot and holds the memory it was granted, named by its command.
    assert_eq!(ticket.admit("cargo build", ""), Ok(()));
    let grants = broker.snapshot().grants;
    assert_eq!(grants[0].conversation_id, "workflow:run-2:job-1");
    assert_eq!(grants[0].weight, "build");
    assert_eq!(grants[0].label.as_deref(), Some("`cargo build`"));
    let works = broker.snapshot().works;
    assert_eq!(works.len(), 1);
    assert_eq!(works[0].conversation_id, "workflow:run-2:job-1");
    assert_eq!(works[0].bytes, Some(grants[0].bytes));
    assert!(broker.snapshot().slots.is_empty());
    // A chat's build now waits for the workflow's.
    let reason = broker.gate("ui", "cargo build", None, "pc_wait").unwrap();
    assert!(
        reason.contains("1 build runs on this computer now (a workflow's command: `cargo build`)"),
        "{reason}"
    );
    drop(ticket);
    // Its grant ends with its work, as a chat's does.
    assert!(held_by(&broker.lock(), "workflow:run-2:job-1").ended);
    assert!(broker.snapshot().works.is_empty());
    // One stopped while it waits leaves the line.
    broker.run_started("run-art", "art");
    let (art, _) = command("art", "dotnet build");
    broker.tool("run-art", &art);
    let stopped = broker.ticket("workflow:run-2:job-2");
    assert_eq!(stopped.admit("cargo build", ""), Err("build"));
    let stop = CancellationToken::new();
    stop.cancel();
    assert!(stopped.wait(&stop, &|_| {}).await.is_err());
    drop(stopped);
    assert!(broker
        .snapshot()
        .slots
        .iter()
        .all(|s| s.conversation_id != "workflow:run-2:job-2"));
}

/// Two chats' Claude sessions, each taking other sessions' messages on a pipe of its own, as their
/// CLIs' `init` lines name them (`peers`).
fn peered(broker: &Broker) {
    for (chat, session) in [("bench", "s-bench"), ("ui", "s-ui")] {
        broker.peer(
            chat,
            peers::Peer {
                session: session.into(),
                socket: Some(format!(r"\\.\pipe\LOCAL\cc-msg-{chat}")),
            },
        );
    }
}

fn pipe(chat: &str) -> peers::Target {
    peers::Target::Socket(format!(r"\\.\pipe\LOCAL\cc-msg-{chat}"))
}

/// What the reply reading `chat`'s messages shows.
fn shown(broker: &Broker, run_id: &str, chat: &str) -> Arc<Mutex<Vec<ToolActivity>>> {
    let records = Arc::new(Mutex::new(vec![]));
    let sink = records.clone();
    broker.attach(
        run_id,
        chat,
        Some(Arc::new(move |tool: ToolActivity| {
            sink.lock().unwrap().push(tool)
        })),
    );
    records
}

fn received(id: &str, from: Option<&str>, name: Option<&str>, text: &str) -> peers::Received {
    peers::Received {
        uuid: format!("uuid-{id}"),
        id: id.into(),
        from: from.map(|chat| format!(r"\\.\pipe\LOCAL\cc-msg-{chat}")),
        name: name.map(Into::into),
        texts: vec![text.into()],
    }
}

/// A message a chat's Claude session sends another with Claude Code's own SendMessage travels in
/// the sidebar as a chat_message does, and shows in the reply that reads it (requested
/// 2026-12-07, after neither showed anything).
#[tokio::test]
async fn a_message_one_chats_session_sends_another_shows_until_its_reader_takes_it() {
    let broker = broker_with(vec![], None);
    peered(&broker);
    broker.native_sent("bench", "m1", &[pipe("ui")]);
    let mail = broker.snapshot().messages;
    assert_eq!(mail.len(), 1);
    assert_eq!(
        (
            mail[0].from.as_str(),
            mail[0].to.as_str(),
            mail[0].hand_over
        ),
        ("bench", "ui", false)
    );
    assert!(mail[0].sent_at > 0);
    assert!(
        broker
            .status("bench", None)
            .contains("Your message to the chat \"Fix inventory UI\" (id ui) is not read yet."),
        "{}",
        broker.status("bench", None)
    );
    // Its reader's CLI takes it during a reply, which shows it.
    let records = shown(&broker, "run-ui", "ui");
    broker.native_read(
        "ui",
        &received("m1", Some("bench"), Some("bench-09"), "About ten minutes."),
    );
    let records = records.lock().unwrap().clone();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].id, "peer-message:m1");
    assert_eq!(records[0].name, "Message from another chat");
    assert_eq!(
        records[0].detail(),
        Some("the chat \"Chunk benchmark\" (id bench)")
    );
    assert_eq!(
        serde_json::to_value(&records[0]).unwrap()["facts"][0],
        json!({"label": "Message", "value": "About ten minutes."})
    );
    assert!(!broker.status("bench", None).contains("is not read yet"));
    // It stays in the window while the sidebar shows it arrive, then goes.
    assert_eq!(broker.snapshot().messages.len(), 1);
    until("it goes", || broker.snapshot().messages.is_empty()).await;
    // Its sender's report of it coming late adds nothing.
    broker.native_sent("bench", "m1", &[pipe("ui")]);
    assert!(broker.snapshot().messages.is_empty());
}

#[tokio::test]
async fn a_message_read_before_its_sending_was_seen_still_travels_from_its_sender() {
    let published = Arc::new(Mutex::new(vec![]));
    let record = published.clone();
    let broker = Broker::new(
        Box::new(move |snapshot: &Snapshot| record.lock().unwrap().push(snapshot.messages.clone())),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    peered(&broker);
    // An idle reader's CLI takes it at once, before its sender's CLI reports it.
    broker.native_read("ui", &received("m2", Some("bench"), None, "Done."));
    let mail = broker.snapshot().messages;
    assert_eq!(mail.len(), 1);
    assert_eq!(
        (mail[0].from.as_str(), mail[0].to.as_str()),
        ("bench", "ui")
    );
    broker.native_sent("bench", "m2", &[pipe("ui")]);
    assert_eq!(broker.snapshot().messages.len(), 1);
    let told = || published.lock().unwrap().last() == Some(&vec![]);
    until("the window hears that it goes", told).await;
    assert!(broker.snapshot().messages.is_empty());
    // One from a session that is no chat here shows nothing travel, and reads by its name.
    let records = shown(&broker, "run-ui", "ui");
    broker.native_read(
        "ui",
        &received("m3", Some("terminal"), Some("notes-3f"), "Hi."),
    );
    assert!(broker.snapshot().messages.is_empty());
    assert_eq!(
        records.lock().unwrap()[0].detail(),
        Some("the Claude session \"notes-3f\"")
    );
    // And one to a session that is no chat here, or to the sender itself, shows nothing.
    broker.native_sent("bench", "m4", &[pipe("terminal")]);
    broker.native_sent("bench", "m5", &[pipe("bench")]);
    assert!(broker.snapshot().messages.is_empty());
}

/// Two messages a chat's session read together stayed in its row but for the first, the only one
/// Claude Code names, and only the first showed in the reply (seen 2026-12-08).
#[tokio::test]
async fn messages_read_together_all_show_and_all_leave() {
    let broker = broker_with(vec![], None);
    peered(&broker);
    broker.run_started("run-ui", "ui");
    let records = shown(&broker, "run-ui", "ui");
    for id in ["m1", "m2", "m3"] {
        broker.native_sent("bench", id, &[pipe("ui")]);
    }
    // Each but the last comes on a line of its own, then the line of the turn they begin.
    for (id, text) in [("m1", "One."), ("m2", "Two.")] {
        broker.native_read("ui", &received(id, Some("bench"), None, text));
    }
    let mut together = received("m1", Some("bench"), None, "One.");
    together.uuid = "uuid-m3".into();
    together.texts.extend(["Two.".into(), "Three.".into()]);
    broker.native_read("ui", &together);
    let said = |records: &Mutex<Vec<ToolActivity>>| -> Vec<Value> {
        let records = records.lock().unwrap();
        let facts = |r| serde_json::to_value(r).unwrap()["facts"][0]["value"].clone();
        records.iter().map(facts).collect()
    };
    assert_eq!(said(&records), ["One.", "Two.", "Three."]);
    let ids: HashSet<String> = records
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.id.clone())
        .collect();
    assert_eq!(ids.len(), 3, "{ids:?}");
    until("all go", || broker.snapshot().messages.is_empty()).await;
    // Read together without lines of their own, as a CLI of another version may, they show too.
    let mut unseen = received("m4", Some("bench"), None, "Four.");
    unseen.texts.push("Five.".into());
    broker.native_read("ui", &unseen);
    assert_eq!(said(&records)[3..], ["Four.", "Five."]);
    assert_eq!(broker.snapshot().messages.len(), 1);
    until("both go", || broker.snapshot().messages.is_empty()).await;
}

/// A CLI takes a session's messages in the order they came: one it passed over, as it passes over
/// one that repeats the last, does not wait any more. Another chat's still does.
#[tokio::test]
async fn a_message_passed_over_leaves_with_the_next_one_read() {
    let broker = broker_with(vec![], None);
    peered(&broker);
    broker.peer(
        "art",
        peers::Peer {
            session: "s-art".into(),
            socket: Some(r"\\.\pipe\LOCAL\cc-msg-art".into()),
        },
    );
    broker.run_started("run-ui", "ui");
    broker.native_sent("bench", "m1", &[pipe("ui")]);
    broker.native_sent("art", "m2", &[pipe("ui")]);
    broker.native_sent("bench", "m3", &[pipe("ui")]);
    broker.native_sent("bench", "m4", &[pipe("ui")]);
    broker.native_read("ui", &received("m3", Some("bench"), None, "Three."));
    let senders = || {
        let messages = broker.snapshot().messages.into_iter();
        messages.map(|m| m.from).collect::<Vec<_>>()
    };
    until("only those that wait stay", || {
        senders() == ["art", "bench"]
    })
    .await;
}

/// Whatever becomes of a message, it does not wait in the row of a chat with no reply to read it.
#[tokio::test]
async fn a_message_nobody_is_left_to_read_leaves_the_window() {
    let broker = broker_with(vec![], None);
    peered(&broker);
    // An idle chat's CLI takes a message at once, unless it turned it away.
    broker.native_sent("bench", "m1", &[pipe("ui")]);
    assert_eq!(broker.snapshot().messages.len(), 1);
    until("it goes", || broker.snapshot().messages.is_empty()).await;
    // A reply reads it whenever its agent comes to it, however long that takes.
    broker.run_started("run-ui", "ui");
    broker.native_sent("bench", "m2", &[pipe("ui")]);
    tokio::time::sleep(UNREAD_KEPT * 2).await;
    assert_eq!(broker.snapshot().messages.len(), 1);
    // Its end leaves the CLI a moment to begin a turn with it, as the chat's next reply may.
    broker.run_ended("run-ui");
    broker.run_started("run-ui-2", "ui");
    tokio::time::sleep(UNREAD_KEPT * 2).await;
    assert_eq!(broker.snapshot().messages.len(), 1);
    broker.run_ended("run-ui-2");
    assert_eq!(broker.snapshot().messages.len(), 1);
    tokio::time::sleep(UNREAD_KEPT * 2).await;
    assert!(broker.snapshot().messages.is_empty());
}

#[tokio::test]
async fn a_message_to_a_cli_that_went_no_longer_waits_for_it() {
    let broker = broker_with(vec![], None);
    peered(&broker);
    // By the session's id, as a call that names it reaches it.
    broker.native_sent("bench", "m1", &[peers::Target::Session("s-ui".into())]);
    assert_eq!(broker.snapshot().messages.len(), 1);
    broker.peer_ended("ui", Some(r"\\.\pipe\LOCAL\cc-msg-ui"));
    assert!(broker.snapshot().messages.is_empty());
    // A new CLI of the chat takes messages on another pipe: what went to its last never arrives.
    peered(&broker);
    broker.native_sent("bench", "m2", &[pipe("ui")]);
    broker.peer(
        "ui",
        peers::Peer {
            session: "s-ui".into(),
            socket: Some(r"\\.\pipe\LOCAL\cc-msg-ui-2".into()),
        },
    );
    assert!(broker.snapshot().messages.is_empty());
    // The CLI before it ending later leaves the new one's pipe known.
    broker.peer_ended("ui", Some(r"\\.\pipe\LOCAL\cc-msg-ui"));
    assert_eq!(
        broker
            .chat_of_socket(r"\\.\pipe\LOCAL\cc-msg-ui-2")
            .as_deref(),
        Some("ui")
    );
    // Closing the chat drops what waits for it.
    broker.native_sent(
        "bench",
        "m3",
        &[peers::Target::Socket(r"\\.\pipe\LOCAL\cc-msg-ui-2".into())],
    );
    assert_eq!(broker.snapshot().messages.len(), 1);
    broker.chat_closed("ui");
    assert!(broker.snapshot().messages.is_empty());
    assert_eq!(broker.chat_of_socket(r"\\.\pipe\LOCAL\cc-msg-ui-2"), None);
}

/// How many messages each state the window was told shows unread, in the order it was told them,
/// where the window takes `slow` over a state that shows one.
fn telling(slow: Duration) -> (Arc<Broker>, Arc<Mutex<Vec<usize>>>) {
    let told = Arc::new(Mutex::new(vec![]));
    let record = told.clone();
    let broker = Broker::new(
        Box::new(move |snapshot: &Snapshot| {
            if !snapshot.messages.is_empty() {
                std::thread::sleep(slow);
            }
            record.lock().unwrap().push(snapshot.messages.len());
        }),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    broker.run_started("run-bench", "bench");
    broker.run_started("run-ui", "ui");
    (broker, told)
}

/// A chat waiting in pc_wait reads a message the moment it is sent. The window then heard that it
/// was read before it heard that it was sent, and its envelope stayed until something else changed
/// (reported 2026-12-08: "one time the message icon stayed there forever").
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_window_hears_that_a_message_was_sent_before_it_hears_that_it_was_read() {
    let (broker, told) = telling(Duration::from_millis(100));
    // The UI chat waits for the landing turn the benchmark holds.
    for (run, chat) in [("run-bench", "bench"), ("run-ui", "ui")] {
        broker.take_turn(run, chat, "land", "the landing turn", true, "Landing");
    }
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.wait("ui", &CancellationToken::new(), &quiet).await })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    told.lock().unwrap().clear();
    let sender = broker.clone();
    tokio::task::spawn_blocking(move || sender.message("bench", "ui", "Main moved.", false))
        .await
        .unwrap()
        .unwrap();
    let heard = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(heard.contains("Main moved."), "{heard}");
    assert_eq!(*told.lock().unwrap(), [1, 0]);
}

/// A state is made while nothing else changes it, and the window told afterwards, some after
/// writing to disk: one overtaken meanwhile must not replace the newer one.
#[test]
fn the_window_is_never_told_a_state_older_than_the_one_it_has() {
    let (broker, told) = telling(Duration::ZERO);
    broker.message("bench", "ui", "Main moved.", false).unwrap();
    let overtaken = broker.view(&broker.lock());
    assert_eq!(overtaken.messages.len(), 1);
    assert!(broker.deliver("ui").unwrap().contains("Main moved."));
    broker.publish(overtaken);
    assert_eq!(*told.lock().unwrap(), [1, 0]);
    // A page that starts meanwhile reads the state by itself, and tells by its number which of
    // the two that reach it is newer.
    let read = broker.snapshot();
    broker.message("bench", "ui", "And again.", false).unwrap();
    assert!(read.revision < broker.snapshot().revision);
    assert_eq!(*told.lock().unwrap(), [1, 0, 1]);
}

/// pc_status names the chats chat_message reaches, since one that does not reply reads none.
#[tokio::test]
async fn the_status_names_the_chats_replying_now() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-bench", "bench");
    assert!(!broker
        .status("bench", None)
        .contains("Other chats replying now"));
    broker.run_started("run-ui", "ui");
    broker.run_started("run-art", "art");
    let status = broker.status("bench", None);
    assert!(
        status.contains("\nOther chats replying now, which read a chat_message as they work: another chat (id art), the chat \"Fix inventory UI\" (id ui)."),
        "{status}"
    );
}

/// The messages `conversation` reads with its next tool call, once something comes for it.
async fn next_messages(broker: &Broker, conversation: &str) -> String {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(text) = broker.deliver(conversation) {
                break text;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a message within five seconds")
}

#[tokio::test]
async fn a_chat_that_does_not_wait_hears_its_window_and_its_turn_with_its_next_call() {
    let broker = broker_with(vec![], None);
    broker.run_started("run-ui", "ui");
    broker.run_started("run-bench", "bench");
    // Its window opens once another chat's build ends, while its agent works on rather than wait,
    // as a Codex agent does beside a wait it left running.
    let (build, built) = command("build", "Build.bat BluevoxEditor Win64 Development");
    broker.tool("run-ui", &build);
    let reserved = broker.reserve("run-bench", "bench", "Benchmark of chunk meshing", None);
    assert!(reserved.starts_with("Reserved: from now on"), "{reserved}");
    let away = broker.went_on_status("bench".into());
    assert!(
        away.starts_with("Your window has not opened yet: call pc_wait again to wait for it. Meanwhile your reservation holds other chats' new work"),
        "{away}"
    );
    // Nor does it end its turn instead of waiting, as a Claude chat's held turn cannot.
    assert!(
        away.ends_with("Do not end your turn while you still wait: once nothing else is left to do, call pc_wait and wait for its answer."),
        "{away}"
    );
    assert!(broker.deliver("bench").is_none());
    broker.tool("run-ui", &built);
    assert_eq!(broker.snapshot().reservations[0].phase, "open");
    let opened = next_messages(&broker, "bench").await;
    assert!(
        opened.starts_with("Agent Studio: The window of your reservation (Benchmark of chunk meshing) is open: no other chat runs busy work now"),
        "{opened}"
    );
    // Once.
    assert!(broker.deliver("bench").is_none());
    broker.release("bench").unwrap();
    // Its turn comes while it works on. The turn its holder took at once, its answer told it.
    let key = named::key(r"D:\bluevox-server-build");
    let folder = r"D:\bluevox-server-build";
    broker.take_turn("run-bench", "bench", &key, folder, false, "Server build");
    let asked = broker.take_turn("run-ui", "ui", &key, folder, false, "Mirror sources");
    assert!(asked.starts_with("Asked for"), "{asked}");
    assert!(broker.deliver("bench").is_none());
    assert!(broker.deliver("ui").is_none());
    broker.release_turns("bench", Some(&key)).unwrap();
    let came = next_messages(&broker, "ui").await;
    assert!(
        came.starts_with(r#"Agent Studio: Your turn came: this chat holds D:\bluevox-server-build now (Mirror sources). Release it with pc_release (name: "D:\bluevox-server-build") as soon as you are done."#),
        "{came}"
    );
    assert!(broker.deliver("ui").is_none());
    // A chat that waits in pc_wait hears it from its wait, and no message says it again.
    broker.take_turn(
        "run-bench",
        "bench",
        &key,
        folder,
        false,
        "Server build again",
    );
    let waiting = {
        let broker = broker.clone();
        tokio::spawn(async move {
            broker
                .wait("bench", &CancellationToken::new(), &quiet)
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    broker.release_turns("ui", Some(&key)).unwrap();
    let came = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(came.starts_with("Your turn came after"), "{came}");
    assert!(broker.deliver("bench").is_none());
    // What came before its wait began, a wait hears at once.
    broker.take_turn("run-ui", "ui", &key, folder, false, "Mirror again");
    broker.release_turns("bench", Some(&key)).unwrap();
    let came = broker
        .wait("ui", &CancellationToken::new(), &quiet)
        .await
        .unwrap();
    assert!(
        came.starts_with("Agent Studio: Your turn came: this chat holds"),
        "{came}"
    );
    assert!(broker.deliver("ui").is_none());
}

#[tokio::test]
async fn a_chat_that_does_not_wait_hears_a_slot_kept_for_it_with_its_next_call() {
    let broker = broker_with(vec![], None);
    broker.read_with(room_for_one);
    broker.run_started("run-ui", "ui");
    let (build, built) = command("build", "cargo build --release");
    broker.tool("run-ui", &build);
    broker.run_started("run-art", "art");
    assert!(broker
        .gate(
            "art",
            "pwsh -File Tools/Build.ps1 -Target Bluevox",
            Some("claude:art-build"),
            "pc_wait",
        )
        .is_some());
    assert!(broker.deliver("art").is_none());
    broker.tool("run-ui", &built);
    let kept = next_messages(&broker, "art").await;
    assert!(
        kept.starts_with(
            "Agent Studio: A build slot is free for you: run your build now. The slot waits"
        ),
        "{kept}"
    );
    assert!(broker.deliver("art").is_none());
}
