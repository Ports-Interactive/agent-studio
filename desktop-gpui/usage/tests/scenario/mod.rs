//! Exercise the same public API on a native worker and in a browser Worker.
use serde_json::json;
use std::{collections::HashMap, sync::Arc};
use studio_domain::{Chat, Fleet, Location, Message, Provider, Settings, Status};
use studio_usage::*;

const START: u64 = 1_789_334_400_000;
const REPLIES: usize = 303;
const REPORT: u64 = (1u64 << 63) + 1325;

fn history() -> Chat {
    let settings = Settings {
        provider: Provider::Claude,
        model: "claude-sonnet-5".into(),
        connection_id: Some("c".into()),
        instructions: "isolated worker marker".into(),
        ..Default::default()
    };
    let mut chat = Chat::new(
        settings.clone(),
        Some(Location {
            path: "/project".into(),
            ..Default::default()
        }),
        START,
    );
    for i in 0..REPLIES {
        let at = START + (i as u64) * 120_000;
        let mut message = Message::reply(settings.clone(), at);
        message.finish(Status::Complete, None, Some(100_000));
        message.extra.insert("usage".into(),json!({"scope":"reply","input":100,"output":200,"costUsd":1.0,"costFrom":0,"model":"claude-sonnet-5"}));
        let reading = |t: u64, pct: f64| json!({"checkedAt":t/1000,"windows":[{"id":"weekly","label":"Weekly","usedPercent":pct,"resetsAt":START/1000+604800}]});
        message.extra.insert(
            "accountUsage".into(),
            json!({"before":reading(at,i as f64/4.),"after":reading(at+100_000,(i+1) as f64/4.)}),
        );
        let runs = if i == REPLIES - 1 {
            (0..500).flat_map(|_| [0, 60, 1, 140]).collect::<Vec<u64>>()
        } else {
            vec![0, 30000, 1, 70000]
        };
        message.extra.insert("timeSpent".into(),json!({
            "spent":{"thinking":30000,"commands":70000},"timeline":{"kinds":["thinking","commands"],"runs":runs},
            "steps":[{"at":1000,"title":format!("Step {i}")}],"notes":[{"at":5000,"id":"update"}],
            "requests":2,"retries":1
        }));
        message.blocks=serde_json::from_value(json!([
            {"type":"activity","text":"**Progress**\nDetails","progress":{"id":"update","revision":1}},
            {"type":"activity","text":"Read","tool":{"name":"Read","path":format!("/project/src/{i}.rs"),"elapsedMs":45000,"writeMs":1000,"output":"isolated worker marker"}},
            {"type":"activity","text":"Agents","tool":{"name":"Agents","category":"agent","agents":[{"id":"a","name":"Test","elapsedMs":12000,"startMs":10000}]}},
            {"type":"activity","text":"Release","tool":{"name":"Release the computer","facts":[{"label":"Measurement","value":"Clean"}]}},
            {"type":"markdown","text":"isolated worker marker"}
        ])).unwrap();
        chat.messages.push(Arc::new(Message::user(
            format!("Question {i}\nisolated worker marker"),
            at,
        )));
        chat.messages.push(Arc::new(message));
    }
    chat
}
fn sync(id: u64, changed: Vec<Arc<Chat>>, order: Vec<String>) -> ReportAction {
    let fleet:Fleet=serde_json::from_value(json!({"computers":[],"environments":[],
        "accounts":[{"id":"a","name":"Work","provider":"claude","purpose":"isolated worker marker"}],
        "connections":[{"id":"c","environmentId":"computer","accountId":"a","profile":"isolated worker marker"}]
    })).unwrap();
    ReportAction::Sync {
        id,
        changed,
        order,
        fleet: Arc::new(fleet),
        live: vec![],
        now_ms: START + 86400000,
    }
}
fn cost(id: u64, account: &str) -> ReportAction {
    ReportAction::Cost {
        id,
        choices: CostChoices {
            account: account.into(),
            ..Default::default()
        },
        colors: HashMap::from([("a".into(), "teal".into())]),
        plot_width: 620,
    }
}
fn check(ok: bool, message: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(message.into()) }
}

pub async fn run() -> Result<String, String> {
    let (worker, events) = ReportWorker::new()?;
    let recv = || async {
        events
            .recv()
            .await
            .map_err(|_| "Missing worker answer".to_string())
    };
    worker.send(cost(1, ""))?;
    check(
        matches!(recv().await?, ReportEvent::Error { id: 1, .. }),
        "Expected initial sync gate",
    )?;

    let mut chat = Arc::new(history());
    let mut fork = (*chat).clone();
    fork.id = "fork".into();
    let fork = Arc::new(fork);
    let first = chat.id.clone();
    let order = vec![first.clone(), fork.id.clone()];
    let mut usage = LimitUseEstimate::default();
    worker.send(sync(2, vec![chat.clone(), fork.clone()], order.clone()))?;
    worker.send(cost(REPORT, ""))?;
    worker.send(cost(REPORT + 1, "claude:work"))?;
    let ReportEvent::Limits { id: 2, changes } = recv().await? else {
        return Err("Missing initial usage".into());
    };
    changes.apply(&mut usage);
    check(
        usage.by_run.len() == REPLIES && usage.by_chat.len() == 2,
        "Expected copied runs on both chats",
    )?;
    check(
        usage.chat(&first) == usage.chat("fork"),
        "Different estimates in a fork",
    )?;
    for (i, key) in ["", "claude:work"].into_iter().enumerate() {
        let ReportEvent::Cost { id, report } = recv().await? else {
            return Err("Missing costs".into());
        };
        check(id == REPORT + i as u64, "Large report ID changed")?;
        check(report.choices.account == key, "Wrong selected account")?;
        check(
            (report.total.usd - REPLIES as f64).abs() < 1e-6,
            "Duplicated fork cost or missed charges",
        )?;
        check(
            (report.total.hours - REPLIES as f64 / 120.).abs() < 1e-6,
            "Unexcluded wait time",
        )?;
        check(
            !report.columns.is_empty() && report.accounts.len() == 1,
            "Empty cost rows",
        )?;
    }
    worker.send(sync(3, vec![chat.clone()], order.clone()))?;
    let ReportEvent::Limits { id: 3, changes } = recv().await? else {
        return Err("Missing no-op sync".into());
    };
    check(
        changes.runs.is_empty() && changes.chats.is_empty(),
        "Idle estimates changed",
    )?;

    worker.send(ReportAction::Time {
        id: 4,
        chat: chat.clone(),
        reply_id: None,
    })?;
    let last = chat.messages.last().unwrap().id.clone();
    worker.send(ReportAction::Time {
        id: 5,
        chat: chat.clone(),
        reply_id: Some(last.clone()),
    })?;
    let ReportEvent::Time { id: 4, report } = recv().await? else {
        return Err("Missing whole-chat time".into());
    };
    check(
        report.replies == REPLIES && report.list.len() == REPLIES && report.timeline.is_none(),
        "Lost replies or retained full timeline",
    )?;
    check(
        report.list[203].label == "Question 203"
            && report.measurements.len() == REPLIES
            && report.agents.len() == REPLIES,
        "Wrong whole-chat time sequence",
    )?;
    check(
        report.notes.len() == 2 * REPLIES
            && report.steps.len() == 2 * REPLIES
            && report.notes[1].title == "Progress",
        "Missing progress or plan spans",
    )?;
    check(
        report.ran.len() == REPLIES && report.ran[202].detail.as_deref() == Some("src/202.rs"),
        "Incorrect file projection",
    )?;
    let ReportEvent::Time { id: 5, report } = recv().await? else {
        return Err("Missing scoped time".into());
    };
    check(
        report.list[0].id == last && report.list[0].label == format!("Question {}", REPLIES - 1),
        "Wrong question for last reply",
    )?;
    check(
        report
            .timeline
            .as_ref()
            .is_some_and(|s| s.len() == 1000 && s.last().unwrap().start == 99860),
        "Lost timeline chunks",
    )?;

    let row = Arc::make_mut(&mut chat).messages.last_mut().unwrap();
    Arc::make_mut(row).extra.get_mut("usage").unwrap()["costUsd"] = json!(3.);
    worker.send(sync(6, vec![chat.clone()], vec![first.clone()]))?;
    worker.send(cost(7, ""))?;
    let ReportEvent::Limits { id: 6, changes } = recv().await? else {
        return Err("Missing deletion delta".into());
    };
    changes.apply(&mut usage);
    check(
        usage.chat("fork").is_empty() && !usage.chat(&first).is_empty(),
        "Stale fork",
    )?;
    let ReportEvent::Cost { id: 7, report } = recv().await? else {
        return Err("Missing refreshed costs".into());
    };
    check(
        (report.total.usd - REPLIES as f64 - 2.).abs() < 1e-6,
        "Edited charge missing",
    )?;

    let settings = Settings {
        provider: Provider::Codex,
        ..Default::default()
    };
    let mut codex = Chat::new(settings.clone(), None, START);
    for input in [125, 300] {
        let mut item = Message::reply(settings.clone(), START);
        item.finish(Status::Complete, None, Some(1_000));
        item.extra.insert("usage".into(), json!({
            "scope":"reply","input":input,"output":80,"sessionCostUsd":0.125,"sessionCredits":3.125
        }));
        codex.messages.push(Arc::new(item));
    }
    for (id, source) in [(11, chat.clone()), (12, Arc::new(codex))] {
        let expected = chat_spend(&source);
        worker.send(ReportAction::Spend { id, chat: source })?;
        let ReportEvent::Spend { id: ticket, spend } = recv().await? else {
            return Err("Missing active chat spend".into());
        };
        check(
            ticket == id && spend == expected,
            "A projected usage record changed the active chat totals",
        )?;
        if id == 12 {
            check(
                spend.input == Some(300)
                    && spend.output == Some(80)
                    && spend.credits == Some(3.125)
                    && spend.cost == Some(0.125),
                "Codex session totals were lost or counted twice",
            )?;
        }
    }
    worker.send(ReportAction::Clear)?;
    worker.send(cost(8, ""))?;
    check(
        matches!(recv().await?, ReportEvent::Error { id: 8, .. }),
        "Prior account was retained",
    )?;
    worker.send(sync(9, vec![], vec![]))?;
    worker.send(cost(10, ""))?;
    let ReportEvent::Limits { id: 9, changes } = recv().await? else {
        return Err("Missing clean estimates".into());
    };
    check(
        changes.runs.is_empty() && changes.chats.is_empty(),
        "Stale deltas crossed sign-out",
    )?;
    let ReportEvent::Cost { id: 10, report } = recv().await? else {
        return Err("Missing clean costs".into());
    };
    check(report.total.usd == 0., "Stale charges crossed sign-out")?;
    drop(worker);
    check(events.recv().await.is_err(), "Worker did not close")?;
    Ok("passed".into())
}
