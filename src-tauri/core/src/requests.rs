//! What can be asked of this computer about its chats and its accounts, by the interface that shows
//! the app or by another device through the relay (devices/jobs.rs): the models, usage, context,
//! mentions, titles and folder icons of an account, the results a reply kept, steering, file Undo,
//! sign-in and letting a chat's CLI go. Each resolves the account's profile and runs under it.
use crate::{
    context, folder_icons, folders, live_output, live_usage, mentions, models, pool, profiles,
    providers, runner, sends, sign_in, titles, tool_output, undo, usage, worktrees::making, App,
};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};
use tokio_util::sync::CancellationToken;

/// The profile a chat's request runs under, its folder checked.
fn chat_profile(
    app: &App,
    provider: &str,
    connection: Option<&str>,
    location: Option<&folders::ChatLocation>,
) -> Result<profiles::Profile, String> {
    folders::validate_chat(app, location, connection)?;
    let mut profile = profiles::resolve(app, provider, connection)?;
    profile.folder_distribution = location
        .map(|location| folders::environment_distribution(app, &location.environment_id))
        .transpose()?
        .flatten();
    Ok(profile)
}

/// The profile whose CLI does an account's background work: a borrowed Codex login does it on
/// Windows, where that login lives, since a one-shot `codex exec` in WSL could not sign in with it.
fn owning_profile(
    app: &App,
    provider: &str,
    connection: Option<&str>,
) -> Result<profiles::Profile, String> {
    let profile = profiles::resolve(app, provider, connection)?;
    Ok(match profile.lender {
        Some(lender) => *lender,
        None => profile,
    })
}

/// Files and apps a message can mention in a chat.
pub async fn mentions(
    app: App,
    provider: String,
    connection: String,
    location: Option<folders::ChatLocation>,
    conversation: Option<String>,
    kind: String,
    query: String,
) -> Result<mentions::Results, String> {
    let profile = chat_profile(&app, &provider, Some(&connection), location.as_ref())?;
    making::ready_at(&app, location.as_ref()).await;
    profiles::scope(
        profile,
        mentions::read(app, provider, location, conversation, kind, query),
    )
    .await
}

/// What a chat's next message goes out with. `quick` reads its instruction files alone, without
/// starting its CLI.
#[allow(clippy::too_many_arguments)]
pub async fn context(
    app: App,
    provider: String,
    model: String,
    location: Option<folders::ChatLocation>,
    connection: Option<String>,
    conversation: Option<String>,
    forked: bool,
    quick: bool,
) -> Result<context::ContextSnapshot, String> {
    let profile = chat_profile(&app, &provider, connection.as_deref(), location.as_ref())?;
    making::ready_at(&app, location.as_ref()).await;
    profiles::scope(
        profile,
        context::read(app, provider, model, location, conversation, forked, quick),
    )
    .await
}

/// The limits of an account and how much of them is used.
pub async fn usage(
    app: App,
    provider: &str,
    model: &str,
    force: bool,
    connection: Option<&str>,
) -> Result<usage::UsageSnapshot, String> {
    #[cfg(test)]
    if let Some(stage) = app.try_state::<sends::tests::Stage>() {
        return stage.read(&app, connection);
    }
    let state = app.state::<usage::UsageState>();
    let profile = profiles::resolve(&app, provider, connection)?;
    profiles::scope(
        profile,
        usage::read(app.clone(), &state, provider, model, force),
    )
    .await
}

/// A Codex account's workspace notices, or an earned reset credit used.
pub async fn account(
    app: &App,
    connection: &str,
    action: live_usage::Action,
) -> Result<serde_json::Value, String> {
    let profile = profiles::resolve(app, "codex", Some(connection))?;
    profiles::scope(profile, live_usage::manage(app, action)).await
}

/// The models an account's CLI offers.
pub async fn models(
    app: &App,
    provider: &str,
    connection: Option<&str>,
) -> Result<BTreeMap<String, Vec<models::ModelInfo>>, String> {
    #[cfg(test)]
    if app.try_state::<sends::tests::Stage>().is_some() {
        return Err("No CLI answers here: its replies are played.".into());
    }
    let profile = profiles::resolve(app, provider, connection)?;
    // Claude names its aliases from a query in the same neutral folder as usage readings.
    let runtime = app
        .path()
        .app_local_data_dir()
        .ok()
        .map(|root| root.join("usage-runtime"));
    let catalog = profiles::scope(profile, models::catalog(provider, runtime.as_deref())).await;
    // The replies the app sends by itself name their models as the window's do.
    let accounts = &app.state::<sends::Sends>().inner().accounts;
    accounts.listed(provider, connection, &catalog);
    Ok(catalog)
}

/// Names a new chat from its first message.
pub async fn title(
    app: App,
    conversation: String,
    provider: String,
    first_message: String,
    connection: Option<String>,
) -> Result<titles::GeneratedTitle, String> {
    let titles = app.state::<titles::Titles>().inner();
    let profile = owning_profile(&app, &provider, connection.as_deref())?;
    uuid::Uuid::parse_str(&conversation).map_err(|_| "Invalid conversation id")?;
    let cancel = CancellationToken::new();
    {
        let mut active = titles.0.lock().map_err(|_| "Title registry lock failed")?;
        if active.contains_key(&conversation) {
            return Err("Title generation is already busy".into());
        }
        active.insert(conversation.clone(), cancel.clone());
    }
    let result = profiles::scope(
        profile,
        titles::generate(app, &provider, &first_message, cancel),
    )
    .await;
    if let Ok(mut active) = titles.0.lock() {
        active.remove(&conversation);
    }
    result
}

/// Stops naming a chat.
pub fn cancel_title(app: &App, conversation: &str) {
    if let Ok(active) = app.state::<titles::Titles>().0.lock() {
        if let Some(cancel) = active.get(conversation) {
            cancel.cancel();
        }
    }
}

/// Chooses the icon of the folder a new chat started in.
pub async fn folder_icon(
    app: App,
    conversation: String,
    provider: String,
    folder: String,
    first_message: String,
    connection: Option<String>,
) -> Result<folder_icons::ChosenIcon, String> {
    let icons = app.state::<folder_icons::FolderIcons>().inner();
    let profile = owning_profile(&app, &provider, connection.as_deref())?;
    uuid::Uuid::parse_str(&conversation).map_err(|_| "Invalid conversation id")?;
    let cancel = CancellationToken::new();
    {
        let mut active = icons
            .0
            .lock()
            .map_err(|_| "Folder icon registry lock failed")?;
        if active.contains_key(&conversation) {
            return Err("Folder icon choice is already busy".into());
        }
        active.insert(conversation.clone(), cancel.clone());
    }
    let result = profiles::scope(
        profile,
        folder_icons::choose(app, &provider, &folder, &first_message, cancel),
    )
    .await;
    if let Ok(mut active) = icons.0.lock() {
        active.remove(&conversation);
    }
    result
}

/// Where this computer keeps the results of its replies' calls, and those still being written.
fn kept(app: &App) -> Result<(std::path::PathBuf, Arc<tool_output::Pending>), String> {
    let pending = app.state::<Arc<tool_output::Pending>>().inner().clone();
    Ok((tool_output::root(app)?, pending))
}

/// A finished call's result, each stream whole.
pub async fn output(app: &App, run: String, tool: String) -> Result<tool_output::View, String> {
    let (root, pending) = kept(app)?;
    tool_output::read(root, pending, run, tool).await
}

/// What the command of a call prints while it runs, since `after`: see `live_output::Live::read`.
pub async fn live_output(
    app: &App,
    run: String,
    tool: String,
    after: Option<live_output::Place>,
) -> live_output::Part {
    let live = app.state::<Arc<live_output::Live>>().inner().clone();
    live.read(&run, &tool, after).await
}

/// One image of a finished call's result.
pub async fn output_image(
    app: &App,
    run: String,
    tool: String,
    index: usize,
) -> Result<tool_output::ImageData, String> {
    let (root, pending) = kept(app)?;
    tool_output::read_image(root, pending, run, tool, index).await
}

/// One 3D model a finished call kept, whole, as base64 for a viewer on another device.
pub async fn output_model(
    app: &App,
    run: String,
    tool: String,
    index: usize,
) -> Result<tool_output::ModelData, String> {
    let (root, pending) = kept(app)?;
    tool_output::read_model(root, pending, run, tool, index).await
}

/// The views this computer keeps of one of its models for other devices.
pub async fn output_model_views(
    app: &App,
    run: String,
    tool: String,
    index: usize,
) -> Result<tool_output::ModelViews, String> {
    let (root, pending) = kept(app)?;
    tool_output::read_model_views(root, pending, run, tool, index).await
}

/// Which rows of a table a finished call kept: `count` from `start` of sheet `sheet`.
#[derive(Clone, Copy)]
pub struct Rows {
    pub sheet: usize,
    pub start: usize,
    pub count: usize,
}

/// Rows of a table a finished call kept, with every sheet's size.
pub async fn output_table(
    app: &App,
    run: String,
    tool: String,
    index: usize,
    rows: Rows,
) -> Result<tool_output::files::TablePage, String> {
    let (root, pending) = kept(app)?;
    let tables = app.state::<Arc<tool_output::files::Tables>>();
    tool_output::read_table(
        root,
        pending,
        tables.inner().clone(),
        run,
        tool,
        index,
        rows.sheet,
        rows.start,
        rows.count,
    )
    .await
}

/// The text of a document a finished call kept: whole, or its beginning for a card.
pub async fn output_document(
    app: &App,
    run: String,
    tool: String,
    index: usize,
    head: Option<u64>,
) -> Result<tool_output::files::DocumentText, String> {
    let (root, pending) = kept(app)?;
    tool_output::read_document(root, pending, run, tool, index, head).await
}

/// A table, document, video or sound a finished call kept, whole, as base64 for a viewer on another
/// device.
pub async fn output_file(
    app: &App,
    run: String,
    tool: String,
    index: usize,
) -> Result<tool_output::FileData, String> {
    let (root, pending) = kept(app)?;
    tool_output::read_other(root, pending, run, tool, index).await
}

/// Sends a message into a running reply.
pub async fn steer(
    app: &App,
    run: &str,
    connection: Option<&str>,
    message: providers::steering::Message,
) -> Result<(), String> {
    let hub = app.state::<providers::questions::Questions>().1.clone();
    let (input, mut carried) = message.split()?;
    crate::chat_images::fill(app, &mut carried.images).await?;
    hub.deliver(run, connection, input, carried).await
}

/// Stops a reply, which ends once its CLI let go of it.
pub fn cancel_run(app: &App, run: &str) -> Result<(), String> {
    let runs = app.state::<runner::Runs>();
    let active = runs.0.lock().map_err(|_| "Run registry lock failed")?;
    if let Some(run) = active.get(run) {
        run.cancel.cancel();
    }
    Ok(())
}

/// Ends the CLI process kept for a chat between its replies. A chat closed, moved to History or
/// deleted, lets go of what its work held too (`leases`), and of the turns it held or waited for,
/// which its next reply would otherwise have taken on.
pub async fn release(app: &App, conversation: &str, closed: bool) -> Result<(), String> {
    uuid::Uuid::parse_str(conversation).map_err(|_| "Invalid conversation id")?;
    app.state::<pool::Pool>().release(conversation).await;
    if closed {
        if let Ok(data) = app.path().app_local_data_dir() {
            crate::leases::close(&data, conversation);
        }
        if let Some(broker) = app.try_state::<Arc<crate::reservations::Broker>>() {
            broker.chat_closed(conversation);
        }
        // Its worktree is free for another chat once its work is safe.
        crate::worktrees::tending::soon(app);
    }
    Ok(())
}

/// An Undo of a reply's file edits, as a window or another device asks for it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Undo {
    pub conversation_id: String,
    pub run_id: String,
    #[serde(default)]
    pub connection_id: Option<String>,
    /// Without it this tells which files it would take back.
    pub commit: bool,
    /// Those files alone, by the names it told. A look that names none tells of each file whether it can
    /// be undone, rather than fail for one that cannot.
    #[serde(default)]
    pub files: Option<Vec<String>>,
    /// The edits of every reply of the chat, not of this one alone.
    #[serde(default)]
    pub whole: Option<bool>,
    /// The receipt of the Undo that is taken back again.
    #[serde(default)]
    pub back: Option<String>,
}

/// Takes back files a reply edited, brings them back, or tells which it would. `by`: the
/// interface that asked marks its own copy of the chat, and every other interface hears of the
/// chat it changed; one another device asked for, every interface hears of, and a reload of a
/// window refuses it at no time.
pub async fn undo_files(
    app: App,
    asked: Undo,
    by: crate::chats::By,
) -> Result<undo::Preview, String> {
    let conversation = asked.conversation_id.clone();
    let runs = app.state::<runner::Runs>();
    let operation = uuid::Uuid::new_v4().to_string();
    let cancel = CancellationToken::new();
    match by.interface() {
        Some(interface) => {
            runs.begin(interface, &operation, Some(&conversation), cancel, None)
                .await?
        }
        None => {
            runs.begin_unfollowed(&operation, Some(&conversation), cancel, None)
                .await?
        }
    }
    let result = undo(&app, asked, by).await;
    runs.forget(&operation);
    // What its chat waited to send goes now.
    app.state::<sends::Sends>().wake();
    result
}

async fn undo(app: &App, asked: Undo, by: crate::chats::By) -> Result<undo::Preview, String> {
    let (chat, connection) = (&*asked.conversation_id, asked.connection_id.as_deref());
    let commit = asked.commit;
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    let conversation = crate::saved_conversation(app, chat)
        .await
        .ok_or("Conversation is unavailable")?;
    if conversation.settings["connectionId"].as_str() != connection {
        return Err("The selected account changed. Reopen Undo.".into());
    }
    let messages = conversation
        .messages
        .as_ref()
        .ok_or("Invalid conversation")?;
    if messages.iter().any(|m| m.status == "running") {
        return Err("Wait for the response to finish before Undo".into());
    }
    let replies = messages.iter().filter(|m| m.role == "assistant");
    let mut runs: Vec<String> = replies
        .filter_map(|m| m.run_id.as_str().map(str::to_owned))
        .collect();
    if !runs.contains(&asked.run_id) {
        return Err("The response is no longer in this conversation".into());
    }
    // A reply saved before replies had runs edited nothing that was recorded.
    runs.retain(|run| match asked.whole == Some(true) {
        true => uuid::Uuid::parse_str(run).is_ok(),
        false => *run == asked.run_id,
    });
    runs.dedup();
    let provider = conversation.settings["provider"]
        .as_str()
        .ok_or("Invalid provider")?;
    let location: Option<folders::ChatLocation> = if conversation.location["path"]
        .as_str()
        .is_none_or(str::is_empty)
    {
        None
    } else {
        Some(
            serde_json::from_value(conversation.location.clone())
                .map_err(|_| "Invalid conversation folder")?,
        )
    };
    let profile = chat_profile(app, provider, connection, location.as_ref())?;
    uuid::Uuid::parse_str(chat).map_err(|_| "Invalid conversation id")?;
    std::fs::create_dir_all(root.join("native-sessions"))
        .map_err(|_| "Cannot lock the conversation")?;
    let lock = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("native-sessions").join(format!("{chat}.lock")))
        .map_err(|_| "Cannot lock the conversation")?;
    lock.try_lock()
        .map_err(|_| "This conversation is running in another window")?;
    if commit {
        app.state::<pool::Pool>().release(chat).await;
    }
    let scopes = profiles::scope(profile, async {
        let at = location.as_ref();
        let mut scopes = vec![providers::sessions::location_scope(provider, at)?];
        // What it edited before it moved to a worktree is in the folder that was made from.
        let before = at.and_then(|at| crate::worktrees::chats::made_from(&root, at));
        if let Some(before) = before {
            scopes.push(providers::sessions::location_scope(
                provider,
                Some(&before),
            )?);
        }
        Ok::<_, String>(scopes)
    })
    .await?;
    let (data, of, back) = (root.clone(), chat.to_owned(), asked.back.clone());
    let mut preview = crate::panics::spawn_blocking(move || {
        let ask = undo::Ask {
            runs: &runs,
            files: asked.files.as_deref(),
            back: back.as_deref(),
            commit,
        };
        undo::apply(&data, &of, &scopes, &ask)
    })
    .await
    .map_err(|_| "Undo stopped working. Try again.")??;
    // The session goes on, and its next reply is told the files changed under it.
    for went in &preview.went {
        let found = preview.found.iter().find(|found| found.run == went.run);
        let left = found.is_some_and(|found| found.all || !found.files.is_empty());
        let _ = providers::sessions::note_files(&root, chat, &went.run, went.back, left);
    }
    let tells = |found: &undo::Found| found.all || !found.files.is_empty();
    if !preview.went.is_empty() || preview.found.iter().any(tells) {
        // What is undone is saved here even if whoever asked is gone before the answer reaches it.
        // Undoing again changes nothing.
        let found = std::mem::take(&mut preview.found);
        let marks = crate::chats::change_own(app, Some(chat), by, move |text, _| {
            let (text, marks) = crate::relay_sync::undone::mark(text, &found);
            Ok((crate::workspace_file::Edited { text, index: None }, marks))
        })
        .await
        .map_err(|_| "Files were undone, but their status could not be saved. Retry Undo.")?;
        preview.marks = marks.unwrap_or_default();
    }
    Ok(preview)
}

/// Signs in to an account's CLI. Claude Code and Codex sign in without a terminal: their page opens
/// in the browser, and windows follow the sign-in through `sign_in::EVENT` until the CLI reports
/// its end. Antigravity keeps its terminal and returns no sign-in to follow. `remote`: opened from
/// another device, which shows the page itself.
pub async fn sign_in(
    app: App,
    provider: String,
    connection: Option<String>,
    remote: bool,
) -> Result<Option<sign_in::View>, String> {
    // A WSL Codex profile that borrows a Windows login signs in on Windows, where the login lives.
    // Claude profiles sign in inside their own distribution.
    let profile = owning_profile(&app, &provider, connection.as_deref())?;
    let directory = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?
        .join("sign-in");
    if provider == "gemini" {
        if remote {
            return Err("Antigravity signs in through a terminal on its own computer.".into());
        }
        return profiles::scope(profile, providers::terminal_sign_in(&directory))
            .await
            .map(|()| None);
    }
    if !matches!(provider.as_str(), "claude" | "codex") {
        return Err("Unknown provider".into());
    }
    let account = if profile.id.is_empty() {
        provider.clone()
    } else {
        profile.id.clone()
    };
    let sign_ins = app.state::<sign_in::SignIns>().inner().clone();
    let (notify, open) = (sign_in::notifier(&app), sign_in::browser(&app));
    profiles::scope(profile, async move {
        std::fs::create_dir_all(&directory).map_err(|_| "Cannot prepare the sign-in directory")?;
        let exe = providers::resolve(&provider).await?;
        let start = sign_in::Start {
            exe,
            provider,
            connection_id: connection,
            account,
            directory,
            remote,
        };
        sign_ins.start(start, notify, open).await.map(Some)
    })
    .await
}
