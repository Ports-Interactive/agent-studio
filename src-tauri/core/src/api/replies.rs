//! Replies: sending a message, following the reply by its run, stopping, steering and answering it,
//! writing to one of its sub-agents, taking back the files it edited, and a new chat's title and folder
//! icon.
use super::{arguments, entries, json, Answer, Call, Entry, Sink};
use crate::{
    background_work::tells, chats::By, devices, providers, reply_feed, requests, runner, sends,
    server, workflows, App,
};
use std::{sync::Arc, time::Duration};

pub(super) const CALLS: &[Entry] = entries![
    Acts send_message,
    Acts hold_queued,
    Acts go_on_after_stop,
    Reads workflow_chats,
    Acts run_agent,
    Reads live_runs,
    Acts follow_run,
    Reads cancel_run,
    Acts end_abandoned_reply,
    Reads release_conversation,
    Acts undo_files,
    Acts answer_question,
    Acts manage_elicitation,
    Acts answer_workflow_call,
    Reads pending_workflow_calls,
    Acts steer_run,
    Acts tell_sub_agent,
    Acts take_back_told,
    Acts generate_title,
    Reads cancel_title,
    Acts generate_folder_icon,
];

/// Adds a message and the reply that answers it to a chat as it is saved, and starts the reply
/// (sends.rs). It answers at once, with both as the chat holds them, and the interface follows the
/// reply by its run (`follow_run`); every other interface hears of both.
async fn send_message(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, ask: sends::Ask);
    json(sends::send(&app, call.interface(), ask).await)
}

/// Goes on with chats a stop of the computer or of the app cut off, as their user says
/// (sends/after_stop.rs), and answers those that could not, each with why.
async fn go_on_after_stop(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, chats: Vec<sends::after_stop::GoOn>);
    json(Ok(sends::after_stop::go_on(&app, chats).await))
}

/// Holds queued messages an interface takes back into a composer, and answers those it held: one
/// the app sent meanwhile is in its chat.
async fn hold_queued(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, ids: Vec<String>);
    json(sends::hold_queued(&app, ids).await)
}

/// That what this window's start changed is saved: from then on the app goes on with chats by
/// itself (sends/watch.rs) and ends the replies of its workflows' chats that no run carries any more
/// (workflows/studio.rs). The chats it names are those the window's workflows drive, which the app,
/// running them itself, knows already.
async fn workflow_chats(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, chats: sends::WorkflowChats);
    let _ = chats;
    sends::window_started(&app);
    workflows::window_started(&app);
    json(Ok(()))
}

/// How a reply's events reach the interface following it: each delivery a message of the call's
/// sink.
fn follower(sink: Sink) -> reply_feed::Window {
    Arc::new(move |delivery| {
        let message = serde_json::value::to_raw_value(&delivery).map_err(|e| e.to_string())?;
        sink(message)
    })
}

/// Runs a request an interface made itself, for one that does not know that the app sends or that
/// it answers other devices. Its events go to the call's sink, and its answer is the reply's end.
async fn run_agent(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        request: providers::RunRequest,
        connection_id: Option<String>,
        job: Option<bool>,
    );
    let interface = call.interface();
    // The document that asked: a reload before the reply joins those its interface follows
    // refuses it.
    let document = app.state::<runner::Runs>().document(interface);
    let window = follower(call.sink()?);
    json(
        sends::requested(
            app,
            request,
            connection_id,
            job.unwrap_or(false),
            (interface, document),
            window,
        )
        .await,
    )
}

/// The replies this app runs that an interface may follow (reply_feed.rs): a reloaded window takes
/// up each one its document saved as running.
async fn live_runs(app: App, _call: Call) -> Result<Answer, String> {
    let mut live = app.state::<runner::Runs>().2.live();
    live.extend(devices::upcoming(&app));
    json(Ok(live))
}

/// Follows a reply this app runs, from an interface that reloaded since it began, whose events
/// stopped arriving, or that did not ask for it: what the reply reported after the number `after`
/// it holds, or all of it, comes again to the call's sink, then the rest as it comes, and the
/// answer is the reply's end. Each interface follows on its own.
async fn follow_run(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, after: Option<u64>);
    let interface = call.interface();
    let feeds = app.state::<runner::Runs>().2.clone();
    let feed = devices::feed(&app, &run_id)
        .await
        .ok_or("This response is no longer running.")?;
    let window = follower(call.sink()?);
    let end = feed.follow(interface, window.clone(), after).await;
    feeds.release(&feed, interface, &window);
    json(end)
}

/// Stops a reply, and with `waitForCompletion` waits until it let go of its chat.
async fn cancel_run(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, wait_for_completion: Option<bool>);
    requests::cancel_run(&app, &run_id)?;
    if wait_for_completion.unwrap_or(false) {
        let runs = app.state::<runner::Runs>();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while runs
            .0
            .lock()
            .map_err(|_| "Run registry lock failed")?
            .contains_key(&run_id)
        {
            if std::time::Instant::now() >= deadline {
                return Err("The response has not stopped yet. Try deleting again.".into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    json(Ok(()))
}

/// Ends a reply its user stopped that this computer was to run and nothing runs any more, which no
/// `cancel_run` reaches (server/abandoned.rs). Answers whether it did: one that runs ends by itself
/// once it is cancelled.
async fn end_abandoned_reply(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, conversation_id: String, run_id: String);
    json(server::abandoned::stop(&app, &conversation_id, &run_id).await)
}

async fn release_conversation(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, conversation_id: String, closed: Option<bool>);
    json(requests::release(&app, &conversation_id, closed == Some(true)).await)
}

/// Takes back files a reply edited, brings them back, or tells which it would. The interface that asked
/// marks its own copy of the chat; the others hear of it.
async fn undo_files(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        conversation_id: String,
        run_id: String,
        connection_id: Option<String>,
        commit: bool,
        files: Option<Vec<String>>,
        whole: Option<bool>,
        back: Option<String>,
    );
    let by = By::Interface(call.interface());
    let undo = requests::Undo {
        conversation_id,
        run_id,
        connection_id,
        commit,
        files,
        whole,
        back,
    };
    json(requests::undo_files(app, undo, by).await)
}

async fn answer_question(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        run_id: String,
        connection_id: Option<String>,
        answer: providers::questions::Answer,
    );
    let questions = app.state::<providers::questions::Questions>();
    json(
        questions
            .answer(&run_id, connection_id.as_deref(), answer)
            .await,
    )
}

async fn manage_elicitation(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        run_id: String,
        connection_id: Option<String>,
        input: providers::elicitation::Input,
    );
    let questions = app.state::<providers::questions::Questions>();
    json(
        questions
            .2
            .manage(&run_id, connection_id.as_deref(), input)
            .await,
    )
}

/// An interface's answer to a workflow tool call of a reply this computer runs.
async fn answer_workflow_call(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        run_id: String,
        connection_id: Option<String>,
        id: String,
        text: String,
        error: bool,
    );
    let questions = app.state::<providers::questions::Questions>();
    json(
        questions
            .4
            .answer(&run_id, connection_id.as_deref(), &id, text, error)
            .await,
    )
}

/// Workflow tool calls still waiting for this computer's window, which a reloaded window takes:
/// none, since the app answers them itself (workflows/calls.rs).
async fn pending_workflow_calls(app: App, _call: Call) -> Result<Answer, String> {
    if app.try_state::<workflows::Workflows>().is_some() {
        return json(Ok(Vec::<providers::workflow_calls::Call>::new()));
    }
    let questions = app.state::<providers::questions::Questions>();
    json(Ok(questions.4.pending()))
}

async fn steer_run(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        run_id: String,
        connection_id: Option<String>,
        input: providers::steering::Message,
    );
    json(requests::steer(&app, &run_id, connection_id.as_deref(), input).await)
}

/// Has a chat's running Claude sub-agent read what its user wrote to it, at its next step.
async fn tell_sub_agent(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, conversation_id: String, agent: String, words: tells::Words);
    json(tells::tell(&app, &conversation_id, &agent, words).await)
}

/// Takes back what a sub-agent has not read.
async fn take_back_told(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, conversation_id: String, run_id: String, agent: String, id: String);
    json(tells::take_back(&app, &conversation_id, &run_id, &agent, &id).await)
}

async fn generate_title(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        conversation_id: String,
        provider: String,
        first_message: String,
        connection_id: Option<String>,
    );
    json(requests::title(app, conversation_id, provider, first_message, connection_id).await)
}

async fn cancel_title(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, conversation_id: String);
    requests::cancel_title(&app, &conversation_id);
    json(Ok(()))
}

async fn generate_folder_icon(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        conversation_id: String,
        provider: String,
        folder: String,
        first_message: String,
        connection_id: Option<String>,
    );
    json(
        requests::folder_icon(
            app,
            conversation_id,
            provider,
            folder,
            first_message,
            connection_id,
        )
        .await,
    )
}
