//! The headless worker runs in the foreground of a service manager. The
//! desktop executable takes the same path before opening the application.
use async_channel::{Receiver, Sender};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    thread,
    time::{Duration, Instant},
};
use studio_bridge::{Bridge, BridgeEvent, Command, Phase};
use studio_domain::{
    Adoption, Chat, Drafts, Event, Input, LaterWork, Patch, PatchWriter, PeerReply, Properties,
    QueueOwner, Run, RunOptions, Settings, Status, Store, Takeover, TurnSource, UnclaimedReplies,
    decode, millis, new_id,
};
use studio_host::{Client, Reply, Service};
use studio_workflow::{WorkflowAction, WorkflowService, WorkflowUpdate};

mod application;
mod comparisons;
mod conversations;
mod inventory;
mod maintenance;
mod persistence;
mod render;
pub mod storage;
mod workflows;

type Answer = Result<Value, String>;
type ResultOf<T> = Result<T, String>;
const OFFLINE: &str = "A service worker closed.";
const CHECK_ACCOUNTS: Duration = Duration::from_secs(5 * 60);

/// Check the native entry point before a window can start. If requested,
/// run until service termination and report startup/worker failures through
/// the process exit code. Only fixed, non-sensitive summaries reach stderr.
///
/// # Safety
/// Call once, at process startup, before any worker thread or external
/// library can read or modify the environment.
pub unsafe fn run_if_requested() -> bool {
    // The service manager probes a binary before supplying settings. This
    // returns without a profile, a child process or a network request.
    if std::env::args_os()
        .skip(1)
        .any(|arg| arg == studio_host::SERVICE_CHECK)
    {
        println!("{}", studio_host::SERVICE_CHECKED);
        return true;
    }
    // SAFETY: the caller guarantees that no other thread can inspect process settings.
    let service = match unsafe { Service::start_if_requested() } {
        Ok(None) => return false,
        Ok(Some(service)) => service,
        Err(_) => {
            eprintln!(
                "Unable to start the unattended computer. Check the service settings and profile."
            );
            std::process::exit(1)
        }
    };
    let client = service.client.clone();
    let result = application::run(service);
    client.shutdown();
    if result.is_err() {
        eprintln!("The unattended computer stopped. Check the profile and service manager.");
        std::process::exit(1);
    }
    true
}

fn worker(name: &str, action: impl FnOnce() + Send + 'static) -> ResultOf<()> {
    thread::Builder::new()
        .name(format!("studio-service-{name}"))
        .spawn(action)
        .map(|_| ())
        .map_err(|_| "Cannot start a service worker.".to_owned())
}

fn receive<T>(result: Result<T, async_channel::RecvError>) -> ResultOf<T> {
    result.map_err(|_| OFFLINE.into())
}
