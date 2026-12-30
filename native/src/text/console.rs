//! Running a block of code in a console of this computer, in the folder of the chat the window shows
//! (`consoleShells` in code-blocks.ts, `runInConsole` in transport.ts).
use super::code::Console;
use crate::model::{HasModel, Model, Row};
use gpui_kit::{App, AppContext as _, SharedString, Task};
use serde::Deserialize;
use serde_json::json;

/// The chat the window shows, if it shows one.
fn chat(cx: &App) -> Option<&Row> {
    if !cx.has_global::<Model>() {
        return None;
    }
    let model = cx.model();
    let id = model.nav.read(cx).of_chat()?;
    model.workspace.read(cx).row(id)
}

/// The shells a console on this computer runs for that chat: every one on Windows, where Git Bash or
/// PowerShell run a POSIX block, and POSIX shells in a WSL distribution and on other systems. None for
/// a chat another computer runs, since a console opens only where it is seen.
pub fn shells(cx: &App) -> &'static [Console] {
    const EVERY: &[Console] = &[Console::Posix, Console::PowerShell, Console::Cmd];
    let Some(chat) = chat(cx) else {
        return &[];
    };
    let workspace = cx.model().workspace.read(cx);
    let Some(installation) = workspace.installation() else {
        return &[];
    };
    let fleet = &workspace.settings().fleet;
    let environment = match &chat.settings.connection_id {
        Some(connection) => fleet.connection(connection).map(|own| &own.environment_id),
        // A chat saved without a connection runs this computer's own CLI login, in no project
        // folder.
        None if chat.location.is_some() => None,
        None => Some(&installation.id),
    };
    let environment = environment.and_then(|id| fleet.environment(id));
    match environment {
        Some(own) if fleet.execution_host(&own.id) != &*installation.id => &[],
        Some(own) if own.platform == "windows" => EVERY,
        Some(own) if own.platform != "preview" => &EVERY[..1],
        _ => &[],
    }
}

#[derive(Deserialize)]
struct Opened {
    #[serde(default)]
    shell: SharedString,
}

/// Opens a console for `code`, and answers with the name of the shell that opened.
pub fn run(
    shell: Console,
    code: &SharedString,
    cx: &App,
) -> Task<Result<SharedString, SharedString>> {
    let Some(chat) = chat(cx) else {
        let told = "Open the chat this code belongs to, then run it again.";
        return Task::ready(Err(told.into()));
    };
    if !cx
        .model()
        .workspace
        .read(cx)
        .runs_here(chat.settings.connection_id.as_deref())
    {
        let told = "A console opens on the computer that runs this chat. Open Agent Studio there \
                    to run this code.";
        return Task::ready(Err(told.into()));
    }
    let asked = json!({
        "provider": chat.settings.provider,
        "connectionId": chat.settings.connection_id,
        "conversationId": chat.id,
        "location": chat.location,
        "shell": shell.id(),
        "code": code,
    });
    let opened = cx
        .model()
        .client
        .call::<Option<Opened>>("run_in_console", asked);
    cx.background_spawn(async move {
        let opened = opened.await.map_err(SharedString::from)?;
        let name = opened.map(|opened| opened.shell).unwrap_or_default();
        Ok(if name.is_empty() {
            "a console".into()
        } else {
            name
        })
    })
}
