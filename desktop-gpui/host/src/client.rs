//! GPUI-side interface. Only start and shutdown wait, and both belong on a worker.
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
    path::Path,
    process::{Command, Stdio},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
};

const CLOSED: &str = "The native host stopped. Reopen this profile to continue.";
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
    calls: HashMap<u64, Sender<Reply>>,
    subscribers: Vec<Sender<(String, Value)>>,
}

impl Incoming {
    fn close(&mut self) {
        self.closed = true;
        for (_, caller) in self.calls.drain() {
            let _ = caller.send(Reply::Done(Err(CLOSED.into())));
        }
        self.subscribers.clear();
    }

    fn deliver(&mut self, frame: Frame<Value>) {
        match frame {
            Frame::Event { id, event } => {
                if let Some(target) = self.calls.get(&id) {
                    let _ = target.send(Reply::Event(event));
                }
            }
            Frame::Done { id, result } => {
                if let Some(target) = self.calls.remove(&id) {
                    let _ = target.send(Reply::Done(result));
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

#[derive(Clone)]
pub struct Client(Arc<Connection>);

impl Client {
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
        let mut command = Command::new(env::current_exe().map_err(|_| FAILED)?);
        profile::configure(&mut command, &root, mode, cli)?;
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| FAILED)?;
        let pid = child.id();
        let mut output = BufReader::new(child.stdout.take().ok_or(FAILED)?);
        let mut input = BufWriter::new(child.stdin.take().ok_or(FAILED)?);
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
        let updates = updates::start(&root, mode, &requests, &incoming);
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
        Ok(Client(Arc::new(Connection {
            requests,
            incoming,
            reader: Mutex::new(Some(reader)),
            updates,
            pid,
        })))
    }

    /// One receiver per call. Drop a receiver to detach from a stream. Only an explicit
    /// cancel_run stops that reply, so a reconstructed window can follow it again.
    pub fn request(&self, command: &str, args: Value) -> Receiver<Reply> {
        self.submit(command, Arguments::Value(args))
    }

    /// Submit an already serialized JSON body, for example an incremental workspace
    /// patch assembled from cached message bytes. Validation happens on the writer.
    pub fn request_json(&self, command: &str, json: Vec<u8>) -> Receiver<Reply> {
        self.submit(command, Arguments::Serialized(json))
    }

    fn submit(&self, command: &str, args: Arguments) -> Receiver<Reply> {
        if updates::private(command) {
            let (send, receive) = mpsc::channel();
            let _ = send.send(Reply::Done(Err("Unrecognized native command".into())));
            return receive;
        }
        Self::enqueue(&self.0.requests, &self.0.incoming, command, args)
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
            incoming.calls.insert(id, send);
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
        let (send, receive) = mpsc::channel();
        let mut incoming = self.0.incoming.lock().unwrap();
        if !incoming.closed {
            incoming.subscribers.push(send);
        }
        receive
    }

    pub fn process_id(&self) -> u32 {
        self.0.pid
    }

    pub fn connected(&self) -> bool {
        !self.0.incoming.lock().unwrap().closed
    }

    /// Wait for submitted saves, owned replies, screen jobs, MCP sessions and parked
    /// CLIs to finish their shutdown protocol before reusing the profile.
    pub fn shutdown(&self) {
        self.0.updates.stop();
        self.0.requests.lock().unwrap().take();
        let mut reader = self.0.reader.lock().unwrap();
        if let Some(reader) = reader.take() {
            let _ = reader.join();
        }
    }
}
