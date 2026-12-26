//! What replies kept and showed: the results of their tool calls, kept on this computer by the run
//! that made them (tool_output.rs), with their images, tables, documents, videos and 3D models, and
//! what a command prints while it runs (live_output.rs); the artifacts saved to Downloads; and the
//! icons of the sites they link to.
use super::{arguments, bytes, entries, json, Answer, Call, Entry};
use crate::{artifacts, live_output, requests, site_icons, tool_output, App};
use std::sync::Arc;

pub(super) const CALLS: &[Entry] = entries![
    Reads read_tool_output,
    Reads read_live_output,
    Reads read_tool_output_image,
    Reads read_tool_output_model,
    Reads read_tool_output_model_file,
    Reads read_tool_output_model_views,
    Reads store_tool_output_model_views,
    Reads read_tool_output_table,
    Reads read_tool_output_document,
    Reads read_tool_output_file,
    Acts save_artifact,
    Reads site_icon,
];

/// A finished tool call's result, with each stream whole. `full`, which windows of earlier
/// releases send, changes nothing.
async fn read_tool_output(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, tool_id: String, full: Option<bool>);
    let _ = full;
    json(requests::output(&app, run_id, tool_id).await)
}

/// What the command of a call that runs printed since `after`, the place the answer before told. With
/// one it waits until there is more, the command ended or some time went by; without, it answers at
/// once.
async fn read_live_output(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, tool_id: String, after: Option<live_output::Place>);
    json(Ok::<_, String>(
        requests::live_output(&app, run_id, tool_id, after).await,
    ))
}

/// One image of a finished tool call's result.
async fn read_tool_output_image(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, tool_id: String, index: usize);
    json(requests::output_image(&app, run_id, tool_id, index).await)
}

/// One 3D model a finished tool call kept, whole and however large, for a viewer on another device:
/// as base64.
async fn read_tool_output_model(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, tool_id: String, index: usize);
    json(requests::output_model(&app, run_id, tool_id, index).await)
}

/// One 3D model a finished tool call kept, whole and however large, as raw bytes for this
/// computer's interface.
async fn read_tool_output_model_file(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, tool_id: String, index: usize);
    let pending = app.state::<Arc<tool_output::Pending>>();
    let root = tool_output::root(&app)?;
    bytes(tool_output::read_model_file(root, pending.inner().clone(), run_id, tool_id, index).await)
}

/// The views this computer keeps of one of its models for other devices, with the model's format
/// and size for rendering them when none are kept.
async fn read_tool_output_model_views(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, tool_id: String, index: usize);
    json(requests::output_model_views(&app, run_id, tool_id, index).await)
}

/// Keeps the views this computer's window rendered of one of its models.
async fn store_tool_output_model_views(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        run_id: String,
        tool_id: String,
        index: usize,
        renderer: u32,
        views: Vec<String>,
    );
    let pending = app.state::<Arc<tool_output::Pending>>();
    let root = tool_output::root(&app)?;
    json(
        tool_output::store_model_views(
            root,
            pending.inner().clone(),
            run_id,
            tool_id,
            index,
            renderer,
            views,
        )
        .await,
    )
}

/// Rows of a table a finished tool call kept, a page at a time, with every sheet's size.
async fn read_tool_output_table(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        run_id: String,
        tool_id: String,
        index: usize,
        sheet: usize,
        start: usize,
        count: usize,
    );
    let rows = requests::Rows {
        sheet,
        start,
        count,
    };
    json(requests::output_table(&app, run_id, tool_id, index, rows).await)
}

/// The text of a document a finished tool call kept: whole, or its beginning for a card.
async fn read_tool_output_document(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        run_id: String,
        tool_id: String,
        index: usize,
        head: Option<u64>,
    );
    json(requests::output_document(&app, run_id, tool_id, index, head).await)
}

/// A table, document or video a finished tool call kept, whole and however large, as base64 for a
/// viewer on another device.
async fn read_tool_output_file(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, run_id: String, tool_id: String, index: usize);
    json(requests::output_file(&app, run_id, tool_id, index).await)
}

async fn save_artifact(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, source: String, filename: String, language: String);
    json(artifacts::save_artifact(app, source, filename, language).await)
}

/// The icon `origin` serves for itself as a data URL, or `None` when it serves none.
async fn site_icon(_app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, origin: String);
    json(site_icons::site_icon(origin).await)
}
