//! Commands from the GPUI controller and the corresponding workflow service events.
use crate::{
    Mission, OpenDoc, RunAlert, RunDriverChoice, WorkflowChat, WorkflowDefinition, WorkflowIndex,
};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};
use studio_domain::Patch;
use studio_relay::Presence;

#[derive(Clone)]
pub enum WorkflowAction {
    Refresh,
    /// Private request channel, so exporting a chat archive never changes the
    /// current editor, watched documents, driver state or event cursors.
    Export(async_channel::Sender<Result<Option<crate::WorkflowValue>, String>>),
    /// Replace the current set of watched documents. Include open child runs.
    Watch(Vec<String>),
    Save {
        id: String,
        expected: Option<u64>,
        base: Option<Box<WorkflowDefinition>>,
        body: Box<WorkflowDefinition>,
    },
    Remove {
        id: String,
        expected: u64,
    },
    Start {
        id: String,
        definition_id: String,
        inputs: BTreeMap<String, String>,
        driver: RunDriverChoice,
        trigger: Option<String>,
    },
    Dynamic {
        id: String,
        title: String,
        mission: Box<Mission>,
        driver: RunDriverChoice,
    },
    DynamicFromChat {
        id: String,
        title: String,
        mission: Box<Mission>,
        driver: RunDriverChoice,
        chat: WorkflowChat,
    },
    Command {
        id: String,
        kind: String,
        activation_id: Option<String>,
        driver: Option<RunDriverChoice>,
    },
    Answer {
        id: String,
        request_id: String,
        answers: Vec<Value>,
        skipped: bool,
    },
    Note {
        id: String,
        note_id: Option<String>,
        title: String,
        text: String,
        deleted: bool,
    },
    /// The initial full desktop workspace, then subsequent changed records including remote changes.
    Sync(Patch),
    Presence(Vec<Presence>),
    Usage {
        connection_id: String,
        snapshot: Value,
    },
    /// A local login grant changed without replacing the shared connection.
    ForgetUsage(String),
    /// A studio-workflow-call emitted by the native host.
    Tool(Value),
    HostResult {
        id: String,
        result: Result<Value, String>,
    },
    Shutdown,
}

pub enum WorkflowUpdate {
    /// A change of private workspace invalidates all previously opened documents.
    Clear,
    Index(Arc<WorkflowIndex>),
    Opened(Arc<OpenDoc>),
    Alert {
        run_id: String,
        alert: RunAlert,
    },
    Response {
        id: String,
        result: Result<Value, String>,
    },
    /// Perform this operation in the parent controller, then return HostResult.
    Host {
        id: String,
        method: String,
        args: Value,
    },
    Error(String),
}
