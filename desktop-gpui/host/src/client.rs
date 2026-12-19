//! GPUI-side interface. Startup, reconnect and shutdown belong on a worker.
//! Sending moves the arguments into a channel. Separate threads encode requests and
//! decode responses so a long tool output never blocks the window or another run.
pub(crate) mod updates;
use crate::{
    profile,
    wire::{self, Frame, Request},
};
use serde_json::{value::RawValue, Value};
use std::{
    collections::HashMap,
    env,
    io::{BufReader, BufWriter},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex, RwLock,
    },
    thread,
    time::{Duration, Instant},
};

const CLOSED: &str = "The native host stopped. Reconnect to continue.";
const FAILED: &str = "Could not start the native host.";

#[derive(Debug)]
pub enum Reply {
    /// A 1.x RunEvent, serialized with the same discriminator and payload.
    Event(Value),
    /// The command resolved. No further events are delivered on this channel.
    Done(Result<Value, String>),
}

#[derive(Default)]
struct Incoming {
    closed: bool,
    next: u64,
    calls: HashMap<u64, Outstanding>,
    subscribers: Vec<Sender<(String, Value)>>,
    desktop: Option<Sender<(String, Value)>>,
}

struct Outstanding {
    reply: Sender<Reply>,
    command: String,
    started: Instant,
}

impl Incoming {
    fn close(&mut self) {
        self.closed = true;
        for (_, caller) in self.calls.drain() {
            let _ = caller.reply.send(Reply::Done(Err(CLOSED.into())));
        }
        self.subscribers.clear();
        self.desktop = None;
    }

    fn deliver(&mut self, frame: Frame<Value>) {
        match frame {
            Frame::Event { id, event } => {
                if let Some(target) = self.calls.get(&id) {
                    let _ = target.reply.send(Reply::Event(event));
                }
            }
            Frame::Done { id, result } => {
                if let Some(target) = self.calls.remove(&id) {
                    let _ = target.reply.send(Reply::Done(result));
                }
            }
            Frame::Broadcast { name, value } if name == crate::TRANSFER_EVENT => {
                if let Some(window) = &self.desktop {
                    let _ = window.send((name, value));
                }
            }
            Frame::Broadcast { name, value } => {
                if let [target] = self.subscribers.as_slice() {
                    if target.send((name, value)).is_err() {
                        self.subscribers.clear();
                    }
                } else {
                    self.subscribers
                        .retain(|target| target.send((name.clone(), value.clone())).is_ok());
                }
            }
            Frame::Closed | Frame::Started(_) => self.close(),
        }
    }
}

type Shared = Arc<Mutex<Incoming>>;

enum Arguments {
    Value(Value),
    Serialized(Vec<u8>),
}

struct Connection {
    requests: Outgoing,
    incoming: Shared,
    reader: Mutex<Option<thread::JoinHandle<()>>>,
    updates: Arc<studio_updates::Updates>,
    pid: u32,
}

type Outgoing = Arc<Mutex<Option<Sender<Request<Arguments>>>>>;

struct Session {
    active: RwLock<Arc<Connection>>,
    root: PathBuf,
    mode: profile::Mode,
    cli: Option<PathBuf>,
    // Serialized on a worker. Never lock this for a normal request.
    lease: Mutex<Option<std::fs::File>>,
}

#[derive(Clone)]
pub struct Client(Arc<Session>);

/// A task preparing a request off-thread can bind it to the current helper.
/// If the helper dies, this port stays closed even after a manual reconnect.
#[derive(Clone)]
pub struct Port(Arc<Connection>);

/// A local-only import dialog. Its unguessable listing keys and approved
/// roots never enter the relay or an agent command. Use on a worker thread.
pub struct DeviceHistory {
    port: Port,
    id: String,
}

impl DeviceHistory {
    fn enqueue(&self, method: &str, args: Value) -> Receiver<Reply> {
        Client::enqueue(
            &self.port.0.requests,
            &self.port.0.incoming,
            crate::history::COMMAND,
            Arguments::Value(serde_json::json!({"dialog":self.id,"method":method,"args":args})),
        )
    }

    fn call(&self, method: &str, args: Value) -> Result<Value, String> {
        match self.enqueue(method, args).recv() {
            Ok(Reply::Done(result)) => result,
            _ => Err(CLOSED.into()),
        }
    }

    /// Read the listing for one provider on this computer.
    pub fn list(&self, source: &str) -> Result<Value, String> {
        self.call("list", serde_json::json!({"source":source}))
    }

    /// Import the selected record. File paths are deliberately not arguments.
    pub fn import(&self, job: Value) -> Result<Value, String> {
        self.call("import", job)
    }
}

impl Drop for DeviceHistory {
    fn drop(&mut self) {
        // The outgoing channel is unbounded. Dropping a dialog never waits
        // for filesystem or provider work on the GPUI thread.
        drop(self.enqueue("close", Value::Null));
    }
}

impl Client {
    /// The service and installed-provider verification mode cannot grant
    /// access to a terminal. Fixture approvals can only target a test home.
    pub fn terminal_login_supported(&self) -> bool {
        self.0.mode != profile::Mode::Installed && !crate::server::active()
    }

    /// Call only for the window that owns this computer. The normal
    /// subscriptions and Port never receive transcript approval tickets.
    pub fn desktop_events(&self) -> Result<Receiver<(String, Value)>, String> {
        let events = self.port().subscribe(true);
        if self.terminal_login_supported() {
            self.terminal_request(crate::terminal::Action::Listen)?;
        }
        Ok(events)
    }

    /// Respond on a worker. The token expires with its specific reply and
    /// original connection grants, even after an identical reapproval.
    pub fn decide_transfer(
        &self,
        ticket: String,
        choice: crate::TransferDecision,
    ) -> Result<(), String> {
        self.terminal_request(crate::terminal::Action::Transfer { ticket, choice })
            .map(drop)
    }

    /// Look up the approval for a selected account on a worker thread.
    pub fn terminal_permissions(
        &self,
        connection: &str,
    ) -> Result<Option<crate::TerminalPermissions>, String> {
        let value = self.terminal_request(crate::terminal::Action::Get {
            connection: connection.into(),
        })?;
        serde_json::from_value(value).map_err(|_| "Could not read terminal permissions.".into())
    }

    /// Change local permissions only after an explicit Connections action.
    /// The connection must already be saved on this computer. None revokes.
    pub fn set_terminal_permissions(
        &self,
        connection: &str,
        account: &str,
        provider: &str,
        permissions: Option<crate::TerminalPermissions>,
    ) -> Result<(), String> {
        self.terminal_request(crate::terminal::Action::Set {
            connection: connection.into(),
            account: account.into(),
            provider: provider.into(),
            distribution: None,
            permissions,
        })
        .map(|_| ())
    }

    /// A grant for a locally managed distribution must name both the stable
    /// environment ID and the distribution displayed to the user.
    pub fn set_distribution_permissions(
        &self,
        connection: &str,
        account: &str,
        provider: &str,
        distribution: (String, String),
        permissions: Option<crate::TerminalPermissions>,
    ) -> Result<(), String> {
        self.terminal_request(crate::terminal::Action::Set {
            connection: connection.into(),
            account: account.into(),
            provider: provider.into(),
            distribution: Some(distribution),
            permissions,
        })
        .map(|_| ())
    }

    fn terminal_request(&self, action: crate::terminal::Action) -> Result<Value, String> {
        if !self.terminal_login_supported() {
            return Err("Terminal login is unavailable here.".into());
        }
        Self::terminal_action(&self.port(), action)
    }
    fn terminal_action(port: &Port, action: crate::terminal::Action) -> Result<Value, String> {
        let value =
            serde_json::to_value(action).map_err(|_| "Invalid terminal permission change.")?;
        match Self::enqueue(
            &port.0.requests,
            &port.0.incoming,
            crate::terminal::COMMAND,
            Arguments::Value(value),
        )
        .recv()
        {
            Ok(Reply::Done(result)) => result,
            _ => Err(CLOSED.into()),
        }
    }

    /// Only a user on the owning desktop can authorize Windows file links.
    /// The service never prompts and the synthetic fixture only runs a dry check.
    #[cfg(windows)]
    pub fn allow_shared_files(
        &self,
        connection: &str,
        account: &str,
        provider: &str,
    ) -> Result<(), String> {
        if self.0.mode == profile::Mode::Installed || crate::server::active() {
            return Err("Sharing is unavailable here.".into());
        }
        let port = self.port();
        let value =
            serde_json::json!({"connection":connection,"account":account,"provider":provider});
        match Self::enqueue(
            &port.0.requests,
            &port.0.incoming,
            crate::sharing::COMMAND,
            Arguments::Value(value),
        )
        .recv()
        {
            Ok(Reply::Done(result)) => result.map(|_| ()),
            _ => Err(CLOSED.into()),
        }
    }

    pub fn device_history_available(&self) -> bool {
        self.0.mode != profile::Mode::Installed && !crate::server::active()
    }

    /// Resolve the desktop user's history roots only after an explicit
    /// Import chats action. A QA host always uses its synthetic tree.
    pub fn device_history(&self) -> Result<(DeviceHistory, Value), String> {
        if !self.device_history_available() {
            return Err("Device history is unavailable here.".into());
        }
        let scope = DeviceHistory {
            port: self.port(),
            id: uuid::Uuid::new_v4().to_string(),
        };
        let roots = crate::history::roots(self.0.mode, &self.0.root)?;
        let sources = scope.call("open", roots)?;
        Ok((scope, sources))
    }

    /// Open a dedicated profile. An eligible installed desktop also starts the
    /// ordinary update schedule. Verification builds never check providers here.
    pub fn start(root: &Path) -> Result<Self, String> {
        Self::spawn(root, profile::Mode::Private, None)
    }

    /// An explicit, separate workspace for verifying terminal accounts with the installed
    /// providers. Only the CLI processes get the terminal's default home. Never call this
    /// as a fallback for a failed private profile or QA fixture.
    pub fn start_with_installed_clis(root: &Path) -> Result<Self, String> {
        Self::spawn(root, profile::Mode::Installed, None)
    }

    /// Open an isolated QA profile. All provider lookups use this one directory of
    /// trusted test executables. Omitted CLIs are reported as unavailable.
    pub fn start_with_cli_dir(root: &Path, directory: &Path) -> Result<Self, String> {
        Self::spawn(root, profile::Mode::Fixtures, Some(directory))
    }

    fn spawn(root: &Path, mode: profile::Mode, cli: Option<&Path>) -> Result<Self, String> {
        let root = profile::prepare(root)?;
        let lease = profile::window_lease(&root)?;
        let cli = cli
            .map(|dir| {
                if dir.as_os_str().is_empty() {
                    return Err("No CLI fixture directory");
                }
                std::path::absolute(dir).map_err(|_| "Cannot locate the CLI fixtures")
            })
            .transpose()?;
        let active = RwLock::new(Self::connect(&root, mode, cli.as_deref())?);
        Ok(Self(Arc::new(Session {
            active,
            root,
            mode,
            cli,
            lease: Mutex::new(Some(lease)),
        })))
    }

    fn connect(
        root: &Path,
        mode: profile::Mode,
        cli: Option<&Path>,
    ) -> Result<Arc<Connection>, String> {
        let mut command = Command::new(env::current_exe().map_err(|_| FAILED)?);
        profile::configure(&mut command, root, mode, cli)?;
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| FAILED)?;
        let pid = child.id();
        let mut output = BufReader::new(child.stdout.take().ok_or(FAILED)?);
        let mut input = BufWriter::new(child.stdin.take().ok_or(FAILED)?);
        if crate::server::send(&mut input).is_err() {
            drop(input);
            let _ = child.wait();
            return Err(FAILED.into());
        }
        let start = match wire::response(&mut output) {
            Ok(Some(Frame::Started(result))) => result,
            _ => Err(FAILED.to_owned()),
        };
        if let Err(error) = start {
            drop(input);
            let _ = child.wait();
            return Err(error);
        }
        let incoming = Shared::default();
        let (tx, rx) = mpsc::channel::<Request<Arguments>>();
        let requests = Arc::new(Mutex::new(Some(tx)));
        let updates = updates::start(root, mode, &requests, &incoming);
        let updater = updates.clone();
        let writer_state = incoming.clone();
        thread::Builder::new()
            .name("studio-host-input".into())
            .spawn(move || {
                for Request { id, command, args } in rx {
                    if updates::handles(&command) {
                        updates::request(&updater, &writer_state, id, &command, args);
                        continue;
                    }
                    let sent = match args {
                        Arguments::Value(args) => {
                            wire::write(&mut input, &Request { id, command, args })
                        }
                        Arguments::Serialized(bytes) => {
                            let Ok(args) = serde_json::from_slice::<&RawValue>(&bytes) else {
                                writer_state.lock().unwrap().deliver(Frame::Done {
                                    id,
                                    result: Err("Invalid native arguments".into()),
                                });
                                continue;
                            };
                            wire::write(&mut input, &Request { id, command, args })
                        }
                    };
                    if sent.is_err() {
                        writer_state.lock().unwrap().close();
                        break;
                    }
                }
                // Closing the last sender closes the pipe and requests graceful cleanup.
            })
            .map_err(|_| FAILED)?;
        let reader_state = incoming.clone();
        // The reader can close the input after a bad frame without itself keeping
        // the host alive when the last window drops its client.
        let input_end = Arc::downgrade(&requests);
        let reader = thread::Builder::new()
            .name("studio-host-output".into())
            .spawn(move || {
                while let Ok(Some(frame)) = wire::response(&mut output) {
                    let done = matches!(frame, Frame::Closed);
                    reader_state.lock().unwrap().deliver(frame);
                    if done {
                        break;
                    }
                }
                reader_state.lock().unwrap().close();
                if let Some(requests) = input_end.upgrade() {
                    requests.lock().unwrap().take();
                }
                drop(output);
                let _ = child.wait();
            })
            .map_err(|_| FAILED)?;
        Ok(Arc::new(Connection {
            requests,
            incoming,
            reader: Mutex::new(Some(reader)),
            updates,
            pid,
        }))
    }

    pub fn port(&self) -> Port {
        Port(self.0.active.read().unwrap().clone())
    }

    /// Startup worker only. Never serialize a large list for a profile with
    /// no claims. Verification with an installed login has no such authority.
    pub fn reconcile_chats(&self, open: &[String], folders: impl Iterator<Item = Value>) {
        if self.0.mode == profile::Mode::Installed {
            return;
        }
        let claims = |directory: &str| {
            let path = self.0.root.join(directory);
            profile::plain(&path, true)
                && std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_some())
        };
        if claims("leases") {
            // Finish the local scan before the first new turn can create its
            // lease. A failed cleanup is retried at the next start.
            let _ = self
                .request("prune_leases", serde_json::json!({"open":open}))
                .recv();
        }
        if claims("chat-worktrees") {
            // Git and WSL can take time. The host's own age, ownership and
            // clean-tree checks protect new work. No window waits on Git.
            let open = Value::Array(folders.collect());
            drop(self.request(
                "prune_worktrees",
                Value::Object([("open".into(), open)].into_iter().collect()),
            ));
        }
    }

    /// One receiver per call. Drop a receiver to detach from a stream. Only an explicit
    /// cancel_run stops that reply, so a reconstructed window can follow it again.
    pub fn request(&self, command: &str, args: Value) -> Receiver<Reply> {
        self.port().request(command, args)
    }

    /// Submit an already serialized JSON body, for example an incremental workspace
    /// patch assembled from cached message bytes. Validation happens on the writer.
    pub fn request_json(&self, command: &str, json: Vec<u8>) -> Receiver<Reply> {
        self.port().submit(command, Arguments::Serialized(json))
    }

    fn enqueue(
        requests: &Outgoing,
        incoming: &Shared,
        command: &str,
        args: Arguments,
    ) -> Receiver<Reply> {
        let (send, receive) = mpsc::channel();
        let requests = requests.lock().unwrap();
        let mut incoming = incoming.lock().unwrap();
        if let Some(outbound) = requests.as_ref().filter(|_| !incoming.closed) {
            incoming.next += 1;
            let id = incoming.next;
            incoming.calls.insert(
                id,
                Outstanding {
                    reply: send,
                    command: command.to_owned(),
                    started: Instant::now(),
                },
            );
            if outbound
                .send(Request {
                    id,
                    command: command.to_owned(),
                    args,
                })
                .is_err()
            {
                incoming.close();
            }
        } else {
            let _ = send.send(Reply::Done(Err(CLOSED.into())));
        }
        receive
    }

    /// An independent subscription to app-level events, including sign-ins, background
    /// work, peer replies, reservations, workflow calls and notification clicks.
    pub fn events(&self) -> Receiver<(String, Value)> {
        self.port().events()
    }

    /// Install the local, payload-free GPUI panic report once, on a worker
    /// after the host has accepted this desktop's profile.
    pub fn monitor_window(&self) {
        crate::diagnostics::install(&self.0.root);
    }

    /// Called on the status worker. Collect Windows allocator waits since
    /// the last check. The ordinary no-wait path never opens any file.
    pub fn report_memory(&self, visible: bool) {
        crate::diagnostics::window_memory(&self.0.root, visible);
    }

    pub fn process_id(&self) -> u32 {
        self.port().0.pid
    }

    pub fn connected(&self) -> bool {
        !self.port().0.incoming.lock().unwrap().closed
    }

    /// Worker-side snapshot for a single diagnostic incident. Never include
    /// call ids, arguments, results, profile paths or raw CLI output.
    pub fn pending_calls(&self) -> Vec<(String, Duration)> {
        let port = self.port();
        let incoming = port.0.incoming.lock().unwrap();
        incoming
            .calls
            .values()
            .map(|wait| (wait.command.clone(), wait.started.elapsed()))
            .collect()
    }

    /// Replace a failed transport only by explicit request. The original
    /// session owns the profile lease throughout. All old receivers have
    /// already failed, and no turn, tool, invocation or save is replayed.
    /// Subscribers must consume the returned fresh event stream.
    pub fn reconnect(
        &self,
        expected_installation: &str,
    ) -> Result<Receiver<(String, Value)>, String> {
        self.reopen(expected_installation, false)
    }

    /// Reattach the trusted desktop event subscriber after a worker exit.
    pub fn reconnect_desktop(&self, expected: &str) -> Result<Receiver<(String, Value)>, String> {
        self.reopen(expected, true)
    }

    fn reopen(
        &self,
        expected_installation: &str,
        desktop: bool,
    ) -> Result<Receiver<(String, Value)>, String> {
        let lease = self.0.lease.lock().unwrap();
        if lease.is_none() {
            return Err(CLOSED.into());
        }
        if self.connected() {
            return Err("The native host is still connected.".into());
        }
        self.port().stop();
        profile::reopen(&self.0.root, self.0.mode)?;
        let next = Port(Self::connect(
            &self.0.root,
            self.0.mode,
            self.0.cli.as_deref(),
        )?);
        let events = next.subscribe(desktop);
        if let Err(error) = next.restore(expected_installation) {
            next.stop();
            return Err(error);
        }
        if desktop && self.terminal_login_supported() {
            if let Err(error) = Self::terminal_action(&next, crate::terminal::Action::Listen) {
                next.stop();
                return Err(error);
            }
        }
        *self.0.active.write().unwrap() = next.0;
        Ok(events)
    }

    /// Wait for submitted saves, owned replies, screen jobs, MCP sessions and parked
    /// CLIs to finish their shutdown protocol before reusing the profile.
    pub fn shutdown(&self) {
        let mut lease = self.0.lease.lock().unwrap();
        if lease.is_some() {
            self.port().stop();
            lease.take();
        }
    }
}

impl Port {
    pub fn request(&self, command: &str, args: Value) -> Receiver<Reply> {
        self.submit(command, Arguments::Value(args))
    }

    fn submit(&self, command: &str, args: Arguments) -> Receiver<Reply> {
        if updates::private(command)
            || matches!(
                command,
                crate::history::COMMAND | crate::terminal::COMMAND | "native_allow_context_links"
            )
        {
            let (send, receive) = mpsc::channel();
            let _ = send.send(Reply::Done(Err("Unrecognized native command".into())));
            return receive;
        }
        Client::enqueue(&self.0.requests, &self.0.incoming, command, args)
    }

    /// Subscribe to broadcasts from this specific generation of the host.
    pub fn events(&self) -> Receiver<(String, Value)> {
        self.subscribe(false)
    }

    fn subscribe(&self, desktop: bool) -> Receiver<(String, Value)> {
        let (send, receive) = mpsc::channel();
        let mut incoming = self.0.incoming.lock().unwrap();
        if !incoming.closed {
            if desktop {
                incoming.desktop = Some(send.clone());
            }
            incoming.subscribers.push(send);
        }
        receive
    }

    fn restore(&self, expected: &str) -> Result<(), String> {
        let call = |command, args| match self.request(command, args).recv() {
            Ok(Reply::Done(result)) => result,
            _ => Err(CLOSED.into()),
        };
        let record = call("get_installation", serde_json::json!({}))?;
        if expected.is_empty() || record["id"].as_str() != Some(expected) {
            return Err("This profile belongs to another installation.".into());
        }
        // Rebuild the host's saved fleet and file index. Do not replace the
        // editor's current copy or import a checkpoint over unsaved changes.
        call("open_workspace", serde_json::json!({}))?;
        call("native_reload", serde_json::json!({"preserveFeeds":true}))?;
        Ok(())
    }

    fn stop(&self) {
        self.0.updates.stop();
        self.0.requests.lock().unwrap().take();
        let mut reader = self.0.reader.lock().unwrap();
        if let Some(reader) = reader.take() {
            let _ = reader.join();
        }
    }
}
