//! Goes on with chats a stop of the computer or of Agent Studio cut off (cut_off.rs), once their user
//! says so: with one or with all of them, each with the chats its agent had started, which the same
//! stop cut off. The agent hears what stopped and when, that what it ran ended with it, and what its
//! user answers to what it had asked; a chat that still waits for an answer stays as it is.
//!
//! The computer that runs a chat's account alone tells whether the chat can go on, and has it do so: a
//! window on another one and the Viewer ask it through the relay (devices/jobs.rs). Each names the reply
//! it showed, since the chat may have gone on and been cut off again by the time it is asked.
use super::{deliver, letter, now_iso, remote_host, Letter, Own, Standing, Unsent, NOT_SAVED};
use crate::{
    chat_files::WORKSPACE,
    chats, cut_off,
    providers::questions::{self, Answer},
    relay_sync::json::{get, list, text, time, truthy},
    runner::Runs,
    started_chats,
    workspace_file::Edited,
    App,
};
use futures_util::future::{join_all, BoxFuture};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A chat to go on with.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoOn {
    pub chat: String,
    /// The reply that was cut off, as whoever asks saw the chat end.
    pub reply: String,
    /// What its user answers to what its agent had asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
    /// It goes on with the chat whose agent had started it, so no more once its user put it away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub started: bool,
    /// The settings it goes on with, as its user sees them where they ask for it: what they chose a moment
    /// before may have yet to come here. None takes the chat's as they are saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
}

/// A chat that did not go on, and why.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stayed {
    pub chat: String,
    pub error: String,
}

/// How far apart two stops of a chat may be to count together: what it ran may then be what stops
/// the computer, which its user and its agent should know before it goes on again.
const AGAIN: f64 = 60.0 * 60_000.0;
/// How often a chat is asked again whose reply that was cut off has yet to let go of its CLI, and for how
/// long, as long as any reply waits for the one before it (runner.rs).
const LETS_GO: Duration = Duration::from_millis(50);
const LETS_GO_WITHIN: Duration = Duration::from_secs(20);
const STILL_ENDS: &str = "Its last reply is still ending. Try again in a moment.";
const SINCE: &str = "This chat went on meanwhile, and was cut off again.";
const UNHEARD: &str = "This chat went on before your answer reached it.";
const PUT_AWAY: &str = "Its user put it away.";
const UNREAD: &str = "The saved chat could not be read.";

/// Goes on with these chats, all at once, and answers those that could not. One that went on
/// meanwhile needs nothing, and one whose agent had asked its user something goes on once they
/// answered all of it.
pub async fn go_on(app: &App, chats: Vec<GoOn>) -> Vec<Stayed> {
    let each = chats.into_iter().map(|asked| {
        let app = app.clone();
        async move {
            let chat = asked.chat.clone();
            let went = wherever(app, asked).await;
            went.err().map(|error| Stayed { chat, error })
        }
    });
    let stayed = join_all(each).await;
    stayed.into_iter().flatten().collect()
}

/// Goes on with a chat on the computer that runs its account.
async fn wherever(app: App, asked: GoOn) -> Result<(), String> {
    let Some(host) = remote_host(&app, &asked.chat).await? else {
        return one(app, asked).await;
    };
    let saved = crate::saved_conversation(&app, &asked.chat).await;
    let saved = saved.ok_or(NOT_SAVED)?;
    let args = json!({"connectionId": saved.settings["connectionId"], "chats": [asked]});
    let id = uuid::Uuid::new_v4().to_string();
    let stayed = crate::devices::routed::asked(&app, &host, "goOn", args, &id, |_| {}).await?;
    let stayed: Vec<Stayed> =
        serde_json::from_value(stayed).map_err(|_| "Its computer answered nothing of use.")?;
    // The chat shows here that it goes on.
    let _ = crate::relay_sync::poll(&app, false).await;
    stayed
        .into_iter()
        .next()
        .map_or(Ok(()), |one| Err(one.error))
}

/// Goes on with a chat whose agent had ended its reply `run` for a restart that was called off: only where
/// that reply is saved so and asks its user nothing, as one that failed is not, or that they stopped. Turns
/// its CLI began by itself since have its mark (`reply_record::left_before`).
pub async fn called_off(app: &App, chat: &str, run: &str) {
    loop {
        let Some(standing) = standing(app, chat).await else {
            return;
        };
        let messages = heads(app, chat).await.ok().flatten().unwrap_or_default();
        let its = messages.iter().rev();
        let its = its.filter(|own| text(own, "runId") == Some(run));
        let its = its.filter_map(cut_off::of).next();
        let last = &standing.last;
        let saved = cut_off::of(last).filter(|mark| truthy(mark.get("saved")));
        let saved = saved
            .zip(its)
            .is_some_and(|(mark, its)| mark["at"] == its["at"]);
        let is_it = saved && cut_off::asks(last).is_empty();
        if !is_it || standing.archived {
            return;
        }
        let words = "The restart was called off: the computer stays on, and what you had running runs on. Go on from where you saved.";
        let by = cut_off::CALLED_OFF;
        let letter = Letter::default();
        let sent = send(app, chat, last, by, words.into(), letter, false).await;
        if sent != Err(Unsent::Changed) {
            return;
        }
    }
}

/// How a saved chat ends.
async fn standing(app: &App, chat: &str) -> Option<Standing> {
    let root = app.path().app_local_data_dir().ok()?;
    let chat = chat.to_owned();
    crate::panics::spawn_blocking(move || Standing::of(&WORKSPACE.find(&root, &chat).ok()??))
        .await
        .ok()?
}

/// A saved chat's messages without their work, or none where it is not saved. It fails where the storage
/// cannot be read.
pub(crate) async fn heads(app: &App, chat: &str) -> Result<Option<Vec<Value>>, String> {
    let root = app.path().app_local_data_dir().map_err(|_| UNREAD)?;
    let chat = chat.to_owned();
    crate::panics::spawn_blocking(move || {
        let Some(text) = WORKSPACE.find(&root, &chat).map_err(|_| UNREAD)? else {
            return Ok(None);
        };
        letter::heads(&text).map(Some).ok_or_else(|| UNREAD.into())
    })
    .await
    .map_err(|_| UNREAD)?
}

/// Goes on with a chat, and first with those that worked for it, so that its agent finds them at
/// work when it waits for them again. What its user answers is taken once a file holds it, or refused:
/// whoever asks shows it as given from then on.
async fn one(app: App, asked: GoOn) -> Result<(), String> {
    let GoOn {
        chat,
        reply,
        mut answer,
        started,
        settings,
    } = asked;
    let letter = Letter {
        settings: settings.filter(Value::is_object),
        ..Letter::default()
    };
    let mut crew = None;
    let until = Instant::now() + LETS_GO_WITHIN;
    loop {
        if started && standing(&app, &chat).await.is_none_or(|own| own.archived) {
            return Err(PUT_AWAY.into());
        }
        let messages = heads(&app, &chat).await?.ok_or(NOT_SAVED)?;
        answer = answer.filter(|answer| !holds(&messages, &reply, answer));
        let last = messages.last();
        let Some((last, mark)) = last.and_then(|last| Some((last, cut_off::of(last)?))) else {
            // It goes on already.
            return answer.map_or(Ok(()), |_| Err(UNHEARD.into()));
        };
        if text(last, "id") != Some(&reply) {
            return Err(SINCE.into());
        }
        // Checked before anything goes on, and again as the chat is saved.
        let mut answered = last.clone();
        if let Some(answer) = &answer {
            letter::answer_late(&mut answered, answer)?;
        }
        if !cut_off::asks(&answered).is_empty() {
            // It waits for the rest of what it had asked.
            let Some(answer) = answer.take() else {
                return Ok(());
            };
            keep(&app, &chat, last, answer).await?;
            continue;
        }
        if crew.is_none() {
            crew = Some(with_its_own(&app, &chat, last).await);
        }
        let words = told(
            mark,
            times(&messages),
            &late(&answered),
            crew.as_deref().unwrap_or_default(),
        );
        let by = match cut_off::came(mark) {
            true => text(mark, "by").unwrap_or_default(),
            false => cut_off::CALLED_OFF,
        };
        let letter = Letter {
            answer: answer.clone(),
            ..letter.clone()
        };
        match send(&app, &chat, last, by, words, letter, started).await {
            Ok(()) => return Ok(()),
            // One that goes on already needs nothing, but for what its user answered: whatever else has it
            // go on is about to save it.
            Err(Unsent::Busy) if answer.is_none() => return Ok(()),
            Err(Unsent::Busy) if Instant::now() < until => tokio::time::sleep(LETS_GO).await,
            Err(Unsent::Busy) => return Err(UNHEARD.into()),
            Err(Unsent::Changed) => {}
            Err(Unsent::Failed(error)) => return Err(error),
        }
    }
}

/// Whether the reply `reply` keeps this answer already, as where it was given on two devices, or asked for
/// again since nobody heard that it came.
fn holds(messages: &[Value], reply: &str, answer: &Answer) -> bool {
    let own = messages.iter().find(|own| text(own, "id") == Some(reply));
    let mut asked = own.into_iter().flat_map(|own| list(own, "questions"));
    let asked = asked.find(|asked| text(asked, "id") == Some(&answer.request_id));
    let given = asked.and_then(|asked| Answer::deserialize(&asked["response"]).ok());
    given.as_ref() == Some(answer)
}

/// Goes on with the chats the agent of `chat` had started, which worked for its reply `last` as that was
/// cut off, all at once, and answers what became of each.
async fn with_its_own(app: &App, chat: &str, last: &Value) -> Vec<(String, Went)> {
    let (handle, starter) = (app.clone(), chat.to_owned());
    let since = time(Some(cut_off::since(last)));
    let started = crate::panics::spawn_blocking(move || {
        started_chats::cut_off_with(&handle, &starter, since)
    });
    let each = started.await.unwrap_or_default().into_iter().map(|other| {
        let named = |key: &str| text(&other, key).unwrap_or_default().to_owned();
        let name = format!("\"{}\" (id {})", named("title"), named("id"));
        let ended = list(&other, "messages").last();
        let asks = ended.is_some_and(|last| !cut_off::asks(last).is_empty());
        let reply = ended.and_then(|last| text(last, "id"));
        let asked = GoOn {
            chat: named("id"),
            reply: reply.unwrap_or_default().into(),
            answer: None,
            started: true,
            settings: None,
        };
        let goes = with_all_its_own(app.clone(), asked);
        async move {
            let went = match asks {
                true => Went::Waits,
                false => goes.await.map_or_else(Went::Not, |()| Went::On),
            };
            (name, went)
        }
    });
    join_all(each).await
}

/// `wherever` for a chat among those another goes on with, which goes on with its own in turn.
fn with_all_its_own(app: App, asked: GoOn) -> BoxFuture<'static, Result<(), String>> {
    Box::pin(wherever(app, asked))
}

/// Keeps one answer of several with the reply that had asked, which waits for the others.
async fn keep(app: &App, chat: &str, last: &Value, answer: Answer) -> Result<(), String> {
    let id = get(last, "id").cloned();
    let kept = chats::change_own(app, Some(chat), chats::By::App, move |text, _| {
        let standing = Standing::of(text).ok_or(super::request::UNREADABLE)?;
        if get(&standing.last, "id") != id.as_ref() {
            return Err(SINCE.into());
        }
        let edited = Edited {
            text: Some(letter::answered(text, &answer)?),
            index: None,
        };
        Ok((edited, ()))
    });
    kept.await?.ok_or(NOT_SAVED)?;
    crate::reply_record::publish_now(app);
    Ok(())
}

/// What its user answered to what a reply had asked, after that was cut off.
fn late(last: &Value) -> Vec<String> {
    let asked = list(last, "questions").iter();
    asked.filter_map(questions::late_answer).collect()
}

/// What became of a chat its agent had started.
enum Went {
    On,
    /// It had asked its user something, who has yet to answer.
    Waits,
    Not(String),
}

/// How often in a row a chat was cut off, each stop soon after the one before it, and within how
/// many minutes, where that is more than once.
fn times(messages: &[Value]) -> Option<(usize, i64)> {
    let stopped = |message: &Value| {
        cut_off::of(message)
            .filter(|mark| !truthy(mark.get("saved")))
            .map(|mark| time(text(mark, "at")))
    };
    let last = stopped(messages.last()?)?;
    let (mut first, mut count) = (last, 1);
    for pair in messages[..messages.len() - 1].rchunks(2) {
        // The message it went on with, and before that the reply the stop before cut off.
        let [reply, went_on] = pair else {
            break;
        };
        match (get(went_on, cut_off::MESSAGE), stopped(reply)) {
            (Some(_), Some(at)) if first - at <= AGAIN => {
                first = at;
                count += 1;
            }
            _ => break,
        }
    }
    let minutes = ((last - first) / 60_000.0).round().max(1.0) as i64;
    (count > 1).then_some((count, minutes))
}

/// When a stop was, on this computer's clock.
fn clock(mark: &Value) -> String {
    let at = text(mark, "at").and_then(|at| at.parse::<jiff::Timestamp>().ok());
    at.map_or_else(String::new, |at| {
        let zoned = at.to_zoned(crate::workflows::js::local_zone());
        format!(" at {} on {}", zoned.strftime("%H:%M"), zoned.date())
    })
}

/// What the agent of a chat hears of the stop that cut off the reply `messages` end in, where its user goes
/// on with words of their own: none where nothing did.
pub(super) fn note(messages: &[Value]) -> Option<String> {
    let last = messages.last()?;
    let mut parts = happened(cut_off::of(last)?, times(messages));
    parts.extend(answers(&late(last)));
    Some(parts.join("\n\n"))
}

/// What its user answered since, as the agent reads it.
fn answers(late: &[String]) -> Option<String> {
    (!late.is_empty()).then(|| {
        format!(
            "You had asked the user something, which they answer now:\n\n{}",
            late.join("\n\n")
        )
    })
}

/// What stopped, and what became of what the agent ran.
fn happened(mark: &Value, again: Option<(usize, i64)>) -> Vec<String> {
    let when = clock(mark);
    let came = cut_off::came(mark);
    let mut parts = Vec::new();
    if truthy(mark.get("saved")) {
        parts.push(match came {
            true => format!("The computer restarted{when}, as you had been told. What you had running ended with it."),
            false => format!("You ended your reply{when} for a restart of the computer that did not come: it stayed on. What you had running may have been stopped for it, so look before you start it again."),
        });
    } else {
        let stopped = match text(mark, "by") {
            Some("computer") if !came => {
                format!("The computer was to restart{when} and did not: it stayed on.")
            }
            Some("computer") if truthy(mark.get("asked")) => {
                format!("The computer restarted{when}, as your user had asked for.")
            }
            Some("computer") => format!("The computer stopped{when} and has started again since."),
            by => {
                let what = match by {
                    Some("quit") => "was closed",
                    _ => "stopped",
                };
                let then = match cut_off::restarted_since(mark) {
                    true => ", and the computer restarted after that.",
                    false => " and has started again since.",
                };
                format!("Agent Studio {what}{when}{then}")
            }
        };
        parts.push(format!("{stopped} That cut your reply off in the middle: the commands, sub-agents and background work you had running ended with it, your last command among them. They may have left their work half done, so look at what is there before you run them again."));
    }
    if let Some((count, minutes)) = again {
        let minutes = if minutes == 1 {
            "a minute".to_owned()
        } else {
            format!("{minutes} minutes")
        };
        parts.push(format!("This has happened {count} times within {minutes}. If something you ran could be what stops it, find that out before you run it again."));
    }
    parts
}

/// What the agent of a chat that goes on hears.
fn told(
    mark: &Value,
    again: Option<(usize, i64)>,
    late: &[String],
    crew: &[(String, Went)],
) -> String {
    let mut parts = happened(mark, again);
    let names = |which: fn(&Went) -> bool| -> Vec<&str> {
        let those = crew.iter().filter(|(_, went)| which(went));
        those.map(|(name, _)| name.as_str()).collect()
    };
    let on = names(|went| matches!(went, Went::On));
    if !on.is_empty() {
        parts.push(format!(
            "The chats you had started that were cut off go on too, and their replies come back to you as before: {}.",
            on.join(", ")
        ));
    }
    let waits = names(|went| matches!(went, Went::Waits));
    if !waits.is_empty() {
        parts.push(format!(
            "Still waiting for the user's answer: {}.",
            waits.join(", ")
        ));
    }
    for (name, went) in crew {
        if let Went::Not(error) = went {
            parts.push(format!(
                "The chat {name}, which you had started, could not go on: {error}"
            ));
        }
    }
    let answers = answers(late);
    let goes_on = match (&answers, truthy(mark.get("saved"))) {
        (Some(_), _) => "Go on from there.",
        (None, true) => "Go on from where you saved.",
        (None, false) => "Go on from where you stopped.",
    };
    parts.extend(answers);
    parts.push(goes_on.into());
    parts.join("\n\n")
}

/// Sends a chat on that ends in `last`, with the answer and the settings of `letter`, where it still ends in
/// that reply and what that had asked is as it was read: one `started` by an agent only while it is not put
/// away.
async fn send(
    app: &App,
    chat: &str,
    last: &Value,
    by: &str,
    words: String,
    letter: Letter,
    started: bool,
) -> Result<(), Unsent> {
    let at = now_iso();
    let mut message = letter::user_message(&words, &at);
    message.insert(cut_off::MESSAGE.into(), json!({"by": by}));
    let role = app.state::<super::Sends>().watch.role(chat);
    let letter = Letter {
        message: Some(Value::Object(message)),
        reply_id: uuid::Uuid::new_v4().to_string(),
        run_id: uuid::Uuid::new_v4().to_string(),
        at,
        mission: role.mission,
        assistant: role.assistant,
        ..letter
    };
    let until = Instant::now() + LETS_GO_WITHIN;
    loop {
        let read = last.clone();
        let own = Own {
            queued: None,
            still: Box::new(move |standing, _| {
                let same = |field: &str| get(&standing.last, field) == get(&read, field);
                let mut fields = ["id", "status", cut_off::MARK, "questions"].into_iter();
                !(started && standing.archived) && fields.all(same)
            }),
        };
        match deliver(app, chat, letter.clone(), Ok(own)).await {
            Ok(_) => return Ok(()),
            Err(Unsent::Busy) if lets_go(app, chat, last) => {
                if Instant::now() >= until {
                    return Err(Unsent::Failed(STILL_ENDS.into()));
                }
                tokio::time::sleep(LETS_GO).await;
            }
            Err(unsent) => return Err(unsent),
        }
    }
}

/// Whether nothing holds the chat but the reply it ends in, which is over and lets go of it in a moment.
fn lets_go(app: &App, chat: &str, last: &Value) -> bool {
    let runs = app.state::<Runs>().of(chat);
    let own = text(last, "runId");
    runs.iter().all(|(run, _)| own == Some(run.as_str()))
}
