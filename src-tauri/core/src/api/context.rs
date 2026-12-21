//! What a chat's agent works with: its context and instruction files, what a message can mention,
//! the MCP servers, plugins and native instructions of its account, and the chats of other CLIs it
//! can be imported from.
use super::{arguments, entries, json, Answer, Call, Entry};
use crate::{folders, imports, mcp, native_instructions, plugins, requests, App};

pub(super) const CALLS: &[Entry] = entries![
    Reads read_context,
    Reads read_instruction_files,
    Reads search_mentions,
    Acts manage_mcp,
    Acts manage_plugins,
    Reads read_native_instructions,
    Reads list_import_sources,
    Reads list_importable_chats,
    Reads import_chat,
];

/// What a chat's next message goes out with (Model context).
async fn read_context(app: App, call: Call) -> Result<Answer, String> {
    context(app, call, false).await
}

/// The instruction files of a chat on this computer and their sizes, read without starting its
/// CLI, for the warning badge on Model context (src/lib/instruction-size.ts).
async fn read_instruction_files(app: App, call: Call) -> Result<Answer, String> {
    context(app, call, true).await
}

async fn context(app: App, call: Call, quick: bool) -> Result<Answer, String> {
    arguments!(
        call,
        provider: String,
        model: String,
        location: Option<folders::ChatLocation>,
        connection_id: Option<String>,
        conversation_id: Option<String>,
        forked: Option<bool>,
    );
    json(
        requests::context(
            app,
            provider,
            model,
            location,
            connection_id,
            conversation_id,
            forked.unwrap_or(false),
            quick,
        )
        .await,
    )
}

async fn search_mentions(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        provider: String,
        connection_id: String,
        location: Option<folders::ChatLocation>,
        conversation_id: Option<String>,
        kind: String,
        query: String,
    );
    json(
        requests::mentions(
            app,
            provider,
            connection_id,
            location,
            conversation_id,
            kind,
            query,
        )
        .await,
    )
}

async fn manage_mcp(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        provider: String,
        connection_id: String,
        conversation_id: Option<String>,
        location: Option<folders::ChatLocation>,
        action: mcp::Action,
    );
    json(
        mcp::manage(
            app,
            provider,
            connection_id,
            conversation_id,
            location,
            action,
        )
        .await,
    )
}

async fn manage_plugins(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        provider: String,
        connection_id: String,
        conversation_id: Option<String>,
        location: Option<folders::ChatLocation>,
        action: plugins::Action,
    );
    json(
        plugins::manage(
            app,
            provider,
            connection_id,
            conversation_id,
            location,
            action,
        )
        .await,
    )
}

async fn read_native_instructions(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        conversation_id: String,
        provider: String,
        connection_id: Option<String>,
    );
    json(native_instructions::read(app, conversation_id, provider, connection_id).await)
}

/// The CLI session stores of this computer and its WSL distributions: each separate account
/// profile and each environment's default CLI directory, for importing their chats.
async fn list_import_sources(app: App, _call: Call) -> Result<Answer, String> {
    json(imports::sources(&app).await)
}

/// One source's chats, newest first, each with an opaque key to import it by.
async fn list_importable_chats(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, source: String);
    let catalog = app.state::<imports::Catalog>();
    json(imports::chats(&app, &catalog, &source).await)
}

/// Reads one listed chat whole into a new conversation's messages; its first reply forks the chat's
/// own session.
async fn import_chat(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        key: String,
        conversation_id: String,
        connection_id: Option<String>,
    );
    let catalog = app.state::<imports::Catalog>();
    json(imports::import(&app, &catalog, &key, &conversation_id, connection_id).await)
}
