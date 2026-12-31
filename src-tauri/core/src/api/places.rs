//! Where chats work: folders, worktrees and the repositories behind them, a console in a chat's
//! folder, the screens, and what deleted chats held there.
use super::{arguments, entries, json, Answer, Call, Entry};
use crate::{console, context_files, folders, leases, memories, profiles, screens, worktrees, App};

pub(super) const CALLS: &[Entry] = entries![
    Reads list_folders,
    Reads worktree_folder,
    Reads set_worktree_folder,
    Acts create_comparison_worktrees,
    Acts comparison_changes,
    Acts remove_comparison_worktrees,
    Acts manage_repository,
    Reads manage_worktrees,
    Acts manage_pulls,
    Reads read_project,
    Acts manage_memories,
    Reads manage_context_files,
    Acts run_in_console,
    Reads manage_screen,
    Reads prune_leases,
    Acts prune_worktrees,
];

async fn list_folders(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, environment_id: String, path: String);
    json(folders::list(app, environment_id, path).await)
}

/// Where this computer keeps new worktrees (Settings → Worktrees, worktrees.rs).
async fn worktree_folder(app: App, _call: Call) -> Result<Answer, String> {
    json(worktrees::folder(&app).await)
}

async fn set_worktree_folder(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, folder: Option<String>);
    json(worktrees::set_folder(app, folder).await)
}

/// The git worktrees that keep a comparison's runs apart (worktrees.rs).
async fn create_comparison_worktrees(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        environment_id: String,
        path: String,
        comparison_id: String,
        count: u32,
    );
    json(worktrees::create(app, environment_id, path, comparison_id, count).await)
}

async fn comparison_changes(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, comparison_id: String, run: u32, apply: bool);
    json(worktrees::changes(app, comparison_id, run as usize, apply).await)
}

async fn remove_comparison_worktrees(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, comparison_id: String);
    json(worktrees::remove(app, comparison_id).await)
}

/// The branches of a folder's repository, and the worktree a chat starts in (worktrees/chats.rs).
async fn manage_repository(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, environment_id: String, request: worktrees::chats::Request);
    json(worktrees::chats::manage(app, environment_id, request).await)
}

/// The worktrees of this computer's chats: which there are, whether chats have them by turns, and what
/// becomes of those of finished ones (worktrees/tending.rs).
async fn manage_worktrees(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, request: worktrees::tending::Request);
    if request.acts() {
        let work = async { json(worktrees::tending::manage(app.clone(), request).await) };
        return call.once(&app, work).await;
    }
    json(worktrees::tending::manage(app, request).await)
}

/// The pull requests of a chat on GitHub (worktrees/pulls.rs).
async fn manage_pulls(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, environment_id: String, request: worktrees::pulls::Request);
    json(worktrees::pulls::manage(app, environment_id, request).await)
}

/// The files of a chat's project, or the text of one (worktrees/files.rs).
async fn read_project(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, environment_id: String, request: worktrees::files::Request);
    json(worktrees::files::manage(app, environment_id, request).await)
}

/// What memories, instructions and skills say, and a memory's new text or its end (memories/files.rs).
async fn manage_memories(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, environment_id: String, request: memories::files::Request);
    json(memories::files::manage(app, environment_id, request).await)
}

/// Everything an environment tells its agents, each file with its uses, and its changes
/// (context_files.rs).
async fn manage_context_files(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, environment_id: String, request: context_files::Request);
    // A look is asked for over and over, and a change is made once, however many copies of its call
    // the interface sends (once.rs).
    if request.acts() {
        let work =
            async { json(context_files::manage(app.clone(), environment_id, request).await) };
        return call.once(&app, work).await;
    }
    json(context_files::manage(app, environment_id, request).await)
}

/// Opens a console window on this computer, in a chat's working folder, and runs the code of one
/// block of a reply there. The chat's own connection names the computer, as for a reply.
async fn run_in_console(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        provider: String,
        connection_id: Option<String>,
        location: Option<folders::ChatLocation>,
        conversation_id: String,
        shell: console::Shell,
        code: String,
    );
    folders::validate_chat(&app, location.as_ref(), connection_id.as_deref())?;
    let mut profile = profiles::resolve(&app, &provider, connection_id.as_deref())?;
    profile.folder_distribution = location
        .as_ref()
        .map(|l| folders::environment_distribution(&app, &l.environment_id))
        .transpose()?
        .flatten();
    json(
        profiles::scope(
            profile,
            console::open(app, provider, location, conversation_id, shell, code),
        )
        .await,
    )
}

/// An interface or another device reads this computer's screens, runs their actions and commands
/// or calls MCP tools for them. `environmentId` only routes the request here.
async fn manage_screen(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, request: screens::Request);
    // What runs a command, calls a tool or asks a model runs once, however many copies of its call
    // the interface sends (once.rs).
    if screens::acts(&request) {
        let work = async { json(screens::manage_screen(app.clone(), request).await) };
        return call.once(&app, work).await;
    }
    json(screens::manage_screen(app, request).await)
}

/// Lets go of what chats no longer open held on this computer, as a window starts (`leases`).
async fn prune_leases(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, open: Vec<String>);
    let data = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Cannot locate app data: {e}"))?;
    json(Ok(leases::prune(&data, &open.into_iter().collect())))
}

/// Removes the worktrees no chat works in any more, as a window starts (`worktrees::chats`): `open`
/// holds the folders of the chats there are.
async fn prune_worktrees(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, open: Vec<folders::ChatLocation>);
    worktrees::chats::prune(app, open).await;
    json(Ok(()))
}
