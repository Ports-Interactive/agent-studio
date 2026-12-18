//! GPUI-side interface. Only start and shutdown wait, and both belong on a worker.
//! Sending moves the arguments into a channel. Separate threads encode requests and
//! decode responses so a long tool output never blocks the window or another run.
use crate::{
    profile,
    wire::{self, Frame, Request},
};
use serde_json::Value;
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

    fn deliver(&mut self, frame: Frame) {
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

struct Connection {
    requests: Arc<Mutex<Option<Sender<Request>>>>,
    incoming: Shared,
    reader: Mutex<Option<thread::JoinHandle<()>>>,
    pid: u32,
}

#[derive(Clone)]
pub struct Client(Arc<Connection>);

impl Client {
    /// Open a dedicated profile. This does not detect, update or launch any provider.
    pub fn start(root: &Path) -> Result<Self, String> {
        Self::spawn(root, None)
    }

    /// Open an isolated QA profile. All provider lookups use this one directory of
    /// trusted test executables. Omitted CLIs are reported as unavailable.
    pub fn start_with_cli_dir(root: &Path, directory: &Path) -> Result<Self, String> {
        Self::spawn(root, Some(directory))
    }

    fn spawn(root: &Path, cli: Option<&Path>) -> Result<Self, String> {
        let root = profile::prepare(root)?;
        let mut command = Command::new(env::current_exe().map_err(|_| FAILED)?);
        profile::configure(&mut command, &root, cli)?;
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| FAILED)?;
        let pid = child.id();
        let mut output = BufReader::new(child.stdout.take().ok_or(FAILED)?);
        let mut input = BufWriter::new(child.stdin.take().ok_or(FAILED)?);
        let start = match wire::read(&mut output) {
            Ok(Some(Frame::Started(result))) => result,
            _ => Err(FAILED.to_owned()),
        };
        if let Err(error) = start {
            drop(input);
            let _ = child.wait();
            return Err(error);
        }
        let incoming = Shared::default();
        let (tx, rx) = mpsc::channel::<Request>();
        let requests = Arc::new(Mutex::new(Some(tx)));
        let writer_state = incoming.clone();
        thread::Builder::new()
            .name("studio-host-input".into())
            .spawn(move || {
                for request in rx {
                    if wire::write(&mut input, &request).is_err() {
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
                while let Ok(Some(frame)) = wire::read(&mut output) {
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
            pid,
        })))
    }

    /// One receiver per call. Drop a receiver to detach from a stream. Only an explicit
    /// cancel_run stops that reply, so a reconstructed window can follow it again.
    pub fn request(&self, command: &str, args: Value) -> Receiver<Reply> {
        let (send, receive) = mpsc::channel();
        let requests = self.0.requests.lock().unwrap();
        let mut incoming = self.0.incoming.lock().unwrap();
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
        self.0.requests.lock().unwrap().take();
        let mut reader = self.0.reader.lock().unwrap();
        if let Some(reader) = reader.take() {
            let _ = reader.join();
        }
    }
}
