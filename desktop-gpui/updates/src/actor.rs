use crate::{
    Action, BUSY, Channel, INSTALL_FAILED, NOT_READY, Owner, Phase, Reply, STOPPED, Status,
    config::{self, Config},
    install::{Installer, Native},
    release::Package,
    transport::{self, Event, Fetch, Github, ResultState},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{sync::mpsc, time::Instant};

const FIRST: Duration = Duration::from_secs(30);
const INTERVAL: Duration = Duration::from_secs(6 * 3600);
const RETRY: Duration = Duration::from_secs(3600);

struct Answer(Option<Box<dyn FnOnce(Reply) + Send>>);

impl Answer {
    fn send(mut self, result: Reply) {
        if let Some(send) = self.0.take() {
            send(result);
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(send) = self.0.take() {
            send(Err(STOPPED.into()));
        }
    }
}

enum Control {
    Request(Action, Answer),
    Stop,
}

struct Worker {
    commands: mpsc::UnboundedSender<Control>,
    thread: Mutex<Option<thread::JoinHandle<()>>>,
}

/// Only eligible installations own a worker. Snapshot and check requests on a
/// development build need no network connection, timer, thread or file access.
pub struct Updates {
    disabled: Status,
    worker: Option<Worker>,
}

impl Updates {
    pub(super) fn disabled(reason: &'static str) -> Self {
        Self {
            disabled: Status::initial(Channel::Stable, Some(reason)),
            worker: None,
        }
    }

    pub(super) fn enabled(root: &Path, owner: Arc<dyn Owner>, config: Config) -> Self {
        let Ok(fetch) = Github::new() else {
            return Self::disabled(crate::CHECK_FAILED);
        };
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .thread_name("studio-update-verify")
            .build()
        else {
            return Self::disabled(STOPPED);
        };
        let service = Service::new(root, owner, config, fetch, Native);
        let (commands, rx) = mpsc::unbounded_channel();
        let Ok(thread) = thread::Builder::new()
            .name("studio-app-update".into())
            .spawn(move || runtime.block_on(service.run(rx)))
        else {
            return Self::disabled(STOPPED);
        };
        Self {
            disabled: Status::initial(Channel::Stable, Some(STOPPED)),
            worker: Some(Worker {
                commands,
                thread: Mutex::new(Some(thread)),
            }),
        }
    }

    pub fn request(&self, action: Action, reply: impl FnOnce(Reply) + Send + 'static) {
        if let Some(worker) = &self.worker {
            let _ = worker
                .commands
                .send(Control::Request(action, Answer(Some(Box::new(reply)))));
        } else {
            reply(match action {
                Action::Check | Action::Status => Ok(Some(self.disabled.clone())),
                Action::SetChannel(_) => Err(self.disabled.message.unwrap_or(NOT_READY).into()),
                Action::Install { .. } => Err(NOT_READY.into()),
            });
        }
    }

    /// Abort a download and wait for teardown off the window thread. An idle
    /// quit that should apply a ready update requests Install first. A crash or
    /// error path shutting the host down does not count as a request to install.
    pub fn stop(&self) {
        if let Some(worker) = &self.worker {
            let _ = worker.commands.send(Control::Stop);
            if let Ok(mut handle) = worker.thread.lock()
                && let Some(join) = handle.take()
                && join.thread().id() != thread::current().id()
            {
                let _ = join.join();
            }
        }
    }
}

struct Job {
    events: mpsc::UnboundedReceiver<Event>,
    handle: tokio::task::JoinHandle<()>,
    answer: Option<Answer>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

struct Service<F, I> {
    root: PathBuf,
    owner: Arc<dyn Owner>,
    config: Config,
    fetch: F,
    installer: I,
    status: Status,
    package: Option<Package>,
    job: Option<Job>,
    due: Instant,
}

impl<F: Fetch, I: Installer> Service<F, I> {
    fn new(root: &Path, owner: Arc<dyn Owner>, config: Config, fetch: F, installer: I) -> Self {
        Self {
            root: root.to_owned(),
            owner,
            config,
            fetch,
            installer,
            status: Status::initial(config::channel(root), None),
            package: None,
            job: None,
            due: Instant::now() + FIRST,
        }
    }

    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Control>) {
        loop {
            let scheduled = matches!(
                self.status.phase,
                Phase::Idle | Phase::Failed | Phase::Current
            );
            tokio::select! {
                control = commands.recv() => match control {
                    None | Some(Control::Stop) => break,
                    Some(Control::Request(Action::Status, answer)) => {
                        answer.send(self.snapshot());
                    }
                    Some(Control::Request(Action::Check, answer)) => self.begin(Some(answer)),
                    Some(Control::Request(Action::SetChannel(channel), answer)) => {
                        answer.send(self.switch(channel));
                    }
                    Some(Control::Request(Action::Install { relaunch }, answer)) => {
                        answer.send(self.install(relaunch));
                    }
                },
                event = async { self.job.as_mut().unwrap().events.recv().await }, if self.job.is_some() => {
                    self.event(event.unwrap_or(Event::Finished(Err(crate::CHECK_FAILED))));
                }
                _ = tokio::time::sleep_until(self.due), if scheduled => self.begin(None),
            }
        }
    }

    fn snapshot(&mut self) -> Reply {
        self.status.replies_running = self.owner.active().unwrap_or(true);
        Ok(Some(self.status.clone()))
    }

    fn emit(&mut self) {
        self.status.replies_running = self.owner.active().unwrap_or(true);
        self.owner.changed(self.status.clone());
    }

    fn begin(&mut self, answer: Option<Answer>) {
        if self.job.is_some() || matches!(self.status.phase, Phase::Ready | Phase::Installing) {
            if let Some(answer) = answer {
                answer.send(self.snapshot());
            }
            return;
        }
        self.status.phase = Phase::Checking;
        self.status.message = None;
        self.emit();
        let config = self.config.clone();
        let channel = self.status.channel;
        let fetch = self.fetch.clone();
        let (sender, events) = mpsc::unbounded_channel();
        let handle = tokio::spawn(async move {
            let outcome = transport::check(config, channel, fetch, sender.clone()).await;
            let _ = sender.send(Event::Finished(outcome));
        });
        self.job = Some(Job {
            events,
            handle,
            answer,
        });
    }

    fn switch(&mut self, channel: Channel) -> Reply {
        if self.status.channel == channel {
            return self.snapshot();
        }
        if self.status.phase == Phase::Installing {
            return Err("Installing the update…".into());
        }
        config::save(&self.root, channel)?;
        // A dedicated event stream per check prevents stale progress or a late
        // signature result from ever making the previous package installable.
        let previous = self.job.take().and_then(|mut job| job.answer.take());
        self.package = None;
        self.status = Status::initial(channel, None);
        self.emit();
        if let Some(answer) = previous {
            answer.send(self.snapshot());
        }
        self.due = Instant::now();
        self.snapshot()
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Downloading { version, notes } => {
                self.status.phase = Phase::Downloading;
                self.status.version = Some(version);
                self.status.notes = notes;
                self.status.ahead = false;
                self.status.downloaded = Some(0);
                self.status.total = None;
                self.status.checked_at = Some(now());
            }
            Event::Progress { received, total } => {
                self.status.downloaded = Some(received);
                self.status.total = total;
            }
            Event::Finished(result) => {
                let answer = self.job.take().and_then(|mut job| job.answer.take());
                let mut interval = INTERVAL;
                match result {
                    Ok(ResultState::Ready(package)) => {
                        let size = Some(package.bytes().len() as u64);
                        self.status.phase = Phase::Ready;
                        self.status.downloaded = size;
                        self.status.total = size;
                        self.package = Some(package);
                    }
                    Ok(ResultState::Current { ahead }) => {
                        self.status = Status::initial(self.status.channel, None);
                        self.status.phase = Phase::Current;
                        self.status.ahead = ahead;
                        self.status.checked_at = Some(now());
                    }
                    Err(message) => {
                        self.status.phase = Phase::Failed;
                        self.status.message = Some(message);
                        self.status.checked_at = Some(now());
                        self.status.downloaded = None;
                        self.status.total = None;
                        interval = RETRY;
                    }
                }
                self.due = Instant::now() + interval;
                self.emit();
                if let Some(answer) = answer {
                    answer.send(Ok(Some(self.status.clone())));
                }
                return;
            }
        }
        self.emit();
    }

    fn install(&mut self, relaunch: bool) -> Reply {
        if self.status.phase != Phase::Ready {
            return Err(NOT_READY.into());
        }
        if self.owner.active().unwrap_or(true) {
            return Err(BUSY.into());
        }
        let package = self.package.take().ok_or(NOT_READY)?;
        self.status.phase = Phase::Installing;
        self.status.message = None;
        self.emit();
        let result = self.owner.prepare().and_then(|()| {
            if self.owner.active().unwrap_or(true) {
                return Err(BUSY.to_owned());
            }
            self.installer
                .apply(&self.root, &package, relaunch)
                .map_err(|_| INSTALL_FAILED.to_owned())
        });
        if let Err(error) = result {
            self.owner.resume();
            if relaunch {
                self.status.phase = Phase::Ready;
                self.package = Some(package);
            } else {
                self.status.phase = Phase::Failed;
                self.status.downloaded = None;
                self.status.total = None;
                self.due = Instant::now() + RETRY;
            }
            self.status.message = Some(if error == BUSY { BUSY } else { INSTALL_FAILED });
            self.emit();
            return Err(error);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
