use super::*;
use crate::{
    tests::{EXE, Fixture, profile},
    transport::Events,
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use tokio::sync::oneshot;

#[derive(Default)]
struct Host {
    busy: AtomicBool,
    race: AtomicBool,
    preparation: AtomicUsize,
    resumed: AtomicUsize,
    changes: Mutex<Vec<Status>>,
}

impl Owner for Host {
    fn active(&self) -> Result<bool, String> {
        Ok(self.busy.load(SeqCst))
    }
    fn prepare(&self) -> Result<(), String> {
        self.preparation.fetch_add(1, SeqCst);
        self.busy.store(self.race.load(SeqCst), SeqCst);
        Ok(())
    }
    fn resume(&self) {
        self.resumed.fetch_add(1, SeqCst);
    }
    fn changed(&self, status: Status) {
        self.changes.lock().unwrap().push(status);
    }
}

#[derive(Default, Clone)]
struct Apply {
    failures: Arc<AtomicBool>,
    launches: Arc<Mutex<Vec<bool>>>,
}

impl Installer for Apply {
    fn apply(&self, _: &Path, package: &Package, relaunch: bool) -> Result<(), ()> {
        assert_eq!(package.bytes(), EXE);
        self.launches.lock().unwrap().push(relaunch);
        if self.failures.load(SeqCst) {
            Err(())
        } else {
            Ok(())
        }
    }
}

#[derive(Clone)]
struct Files {
    manifest: Vec<u8>,
    fail: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Fetch for Files {
    async fn get(&self, url: &str, progress: Option<&Events>) -> Result<Vec<u8>, ()> {
        self.requests.lock().unwrap().push(url.to_string());
        if self.fail.load(SeqCst) {
            return Err(());
        }
        if let Some(sender) = progress {
            sender
                .send(Event::Progress {
                    received: 4,
                    total: Some(EXE.len() as u64),
                })
                .unwrap();
            if self.pause.load(SeqCst) {
                std::future::pending::<()>().await;
            }
            Ok(EXE.to_vec())
        } else if url.contains("beta-channel") {
            Ok(br#"{"version":"2.0.0"}"#.to_vec())
        } else {
            Ok(self.manifest.clone())
        }
    }
}

struct Session {
    _directory: tempfile::TempDir,
    controller: mpsc::UnboundedSender<Control>,
    host: Arc<Host>,
    install: Apply,
    files: Files,
    task: tokio::task::JoinHandle<()>,
}

impl Session {
    fn start() -> Self {
        let directory = profile();
        let fixture = Fixture::new();
        let files = Files {
            manifest: fixture.bytes(),
            fail: Arc::default(),
            pause: Arc::default(),
            requests: Arc::default(),
        };
        let host = Arc::new(Host::default());
        let install = Apply::default();
        let (controller, commands) = mpsc::unbounded_channel();
        let service = Service::new(
            directory.path(),
            host.clone(),
            fixture.config,
            files.clone(),
            install.clone(),
        );
        let task = tokio::spawn(service.run(commands));
        Self {
            _directory: directory,
            controller,
            host,
            install,
            files,
            task,
        }
    }

    fn send(&self, action: Action) -> oneshot::Receiver<Reply> {
        let (tx, rx) = oneshot::channel();
        self.controller
            .send(Control::Request(
                action,
                Answer(Some(Box::new(move |result| {
                    let _ = tx.send(result);
                }))),
            ))
            .unwrap();
        rx
    }

    async fn request(&self, action: Action) -> Reply {
        self.send(action).await.unwrap()
    }

    async fn status(&self, action: Action) -> Status {
        self.request(action).await.unwrap().unwrap()
    }

    async fn until(&self, phase: Phase) -> Status {
        loop {
            let current = self.status(Action::Status).await;
            if current.phase == phase {
                return current;
            }
            assert_ne!(current.phase, Phase::Failed, "{:?}", current.message);
            tokio::task::yield_now().await;
        }
    }

    async fn stop(self) {
        self.controller.send(Control::Stop).unwrap();
        self.task.await.unwrap();
    }
}

#[tokio::test]
async fn manual_check_joins_in_flight_work_and_readiness_requires_verification() {
    let app = Session::start();
    assert_eq!(app.status(Action::Status).await.phase, Phase::Idle);
    assert_eq!(
        app.request(Action::Install { relaunch: true })
            .await
            .unwrap_err(),
        NOT_READY
    );
    let ready = app.status(Action::Check).await;
    assert_eq!(ready.phase, Phase::Ready);
    assert_eq!(ready.total, Some(EXE.len() as u64));
    assert_eq!(ready.total, ready.downloaded);
    assert!(ready.checked_at.is_some());
    assert_eq!(ready.notes.as_deref(), Some("Hello\nWorld"));
    assert_eq!(app.status(Action::Check).await.phase, Phase::Ready);
    assert_eq!(app.files.requests.lock().unwrap().len(), 2);
    let changes = app.host.changes.lock().unwrap().clone();
    assert_eq!(
        changes.iter().map(|s| s.phase).collect::<Vec<_>>(),
        [
            Phase::Checking,
            Phase::Downloading,
            Phase::Downloading,
            Phase::Ready
        ]
    );
    assert_eq!(changes[2].downloaded, Some(4));
    app.stop().await;
}

#[tokio::test]
async fn channel_changes_abort_download_and_discard_previous_ready_package() {
    let app = Session::start();
    app.files.pause.store(true, SeqCst);
    let previous = app.send(Action::Check);
    app.until(Phase::Downloading).await;
    assert_eq!(app.status(Action::Check).await.phase, Phase::Downloading);
    assert_eq!(app.files.requests.lock().unwrap().len(), 2);
    app.status(Action::SetChannel(Channel::Beta)).await;
    assert_eq!(
        previous.await.unwrap().unwrap().unwrap().channel,
        Channel::Beta
    );
    assert!(app.until(Phase::Current).await.ahead);
    assert_eq!(config::channel(app._directory.path()), Channel::Beta);
    app.files.pause.store(false, SeqCst);
    app.status(Action::SetChannel(Channel::Stable)).await;
    app.until(Phase::Ready).await;
    app.status(Action::SetChannel(Channel::Beta)).await;
    assert!(
        app.request(Action::Install { relaunch: true })
            .await
            .is_err()
    );
    assert!(app.until(Phase::Current).await.ahead);
    assert!(app.install.launches.lock().unwrap().is_empty());
    app.stop().await;
}

#[tokio::test]
async fn closing_mid_download_cancels_and_completes_the_pending_check() {
    let app = Session::start();
    app.files.pause.store(true, SeqCst);
    let pending = app.send(Action::Check);
    app.until(Phase::Downloading).await;
    app.stop().await;
    assert_eq!(pending.await.unwrap().unwrap_err(), STOPPED);
}

#[tokio::test]
async fn restart_denies_active_jobs_rechecks_after_preparation_and_retries_a_failed_install() {
    let app = Session::start();
    app.status(Action::Check).await;
    let install = Action::Install { relaunch: true };
    app.host.busy.store(true, SeqCst);
    assert!(app.status(Action::Status).await.replies_running);
    assert_eq!(app.request(install).await.unwrap_err(), BUSY);
    assert_eq!(app.host.preparation.load(SeqCst), 0);
    app.host.busy.store(false, SeqCst);
    app.host.race.store(true, SeqCst);
    assert_eq!(app.request(install).await.unwrap_err(), BUSY);
    assert_eq!(app.host.resumed.load(SeqCst), 1);
    assert!(app.install.launches.lock().unwrap().is_empty());
    app.host.busy.store(false, SeqCst);
    app.host.race.store(false, SeqCst);
    app.install.failures.store(true, SeqCst);
    assert_eq!(app.request(install).await.unwrap_err(), INSTALL_FAILED);
    assert_eq!(app.host.resumed.load(SeqCst), 2);
    assert_eq!(app.status(Action::Status).await.phase, Phase::Ready);
    app.install.failures.store(false, SeqCst);
    assert!(app.request(install).await.unwrap().is_none());
    assert!(app.request(install).await.is_err());
    assert!(
        app.request(Action::SetChannel(Channel::Beta))
            .await
            .is_err()
    );
    assert_eq!(
        app.install.launches.lock().unwrap().as_slice(),
        [true, true]
    );
    app.stop().await;
}

#[tokio::test]
async fn idle_quit_never_relaunches_and_disposes_a_failed_install() {
    for fails in [true, false] {
        let app = Session::start();
        app.status(Action::Check).await;
        app.install.failures.store(fails, SeqCst);
        assert_eq!(
            app.request(Action::Install { relaunch: false })
                .await
                .is_err(),
            fails
        );
        assert_eq!(app.install.launches.lock().unwrap().as_slice(), [false]);
        assert_eq!(
            app.status(Action::Status).await.phase,
            if fails {
                Phase::Failed
            } else {
                Phase::Installing
            }
        );
        app.stop().await;
    }
}

#[tokio::test(start_paused = true)]
async fn automatic_checks_follow_the_existing_initial_retry_and_six_hour_schedule() {
    let app = Session::start();
    app.files.fail.store(true, SeqCst);
    tokio::time::advance(FIRST - Duration::from_secs(1)).await;
    assert_eq!(app.status(Action::Status).await.phase, Phase::Idle);
    tokio::time::advance(Duration::from_secs(1)).await;
    let failed = app.until(Phase::Failed).await;
    assert_eq!(failed.message, Some(crate::CHECK_FAILED));
    tokio::time::advance(RETRY - Duration::from_secs(1)).await;
    assert_eq!(app.status(Action::Status).await.phase, Phase::Failed);
    assert_eq!(app.files.requests.lock().unwrap().len(), 1);
    tokio::time::advance(Duration::from_secs(1)).await;
    while app.files.requests.lock().unwrap().len() < 2 {
        tokio::task::yield_now().await;
    }
    app.files.fail.store(false, SeqCst);
    app.status(Action::SetChannel(Channel::Beta)).await;
    app.until(Phase::Current).await;
    let before = app.files.requests.lock().unwrap().len();
    tokio::time::advance(INTERVAL - Duration::from_secs(1)).await;
    assert_eq!(app.status(Action::Status).await.phase, Phase::Current);
    assert_eq!(app.files.requests.lock().unwrap().len(), before);
    tokio::time::advance(Duration::from_secs(1)).await;
    while app.files.requests.lock().unwrap().len() == before {
        tokio::task::yield_now().await;
    }
    app.until(Phase::Current).await;
    app.stop().await;
}
