//! A lifetime shared by all the requests arriving through one desktop's pipes.
use crate::{wire::Frame, *};
use serde::Serialize;
use std::{
    any::{Any, TypeId},
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, OnceLock,
    },
    time::Duration,
};

pub struct State<'a, T> {
    held: &'a T,
}
impl<T> std::ops::Deref for State<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.held
    }
}
impl<'a, T> State<'a, T> {
    pub fn inner(&self) -> &'a T {
        self.held
    }
}

pub struct Config {
    pub identifier: String,
    pub product_name: Option<String>,
}

pub struct Paths {
    root: PathBuf,
    downloads: Option<PathBuf>,
}
impl Paths {
    pub fn app_local_data_dir(&self) -> Result<PathBuf, std::io::Error> {
        Ok(self.root.clone())
    }
    pub fn download_dir(&self) -> Result<PathBuf, std::io::Error> {
        self.export_target(profile::mode(&self.root), || {
            // On Windows the OS resolves the current user's FOLDERID_Downloads,
            // including a redirected Known Folder. Only an explicit download
            // performs the lookup, on the same blocking worker as the write.
            if cfg!(windows) {
                dirs::download_dir()
            } else {
                self.downloads.clone()
            }
        })
    }
    fn export_target(
        &self,
        mode: Option<profile::Mode>,
        resolve: impl FnOnce() -> Option<PathBuf>,
    ) -> std::io::Result<PathBuf> {
        match mode {
            Some(profile::Mode::Private) => resolve()
                .filter(|dir| dir.is_absolute() && dir.parent().is_some())
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound)),
            None | Some(profile::Mode::Installed) => {
                Err(std::io::ErrorKind::PermissionDenied.into())
            }
            Some(profile::Mode::Fixtures) => {
                let path = self.root.join("exports");
                // Recheck each component at download time. A directory replaced
                // by a link after startup must not redirect a QA write.
                profile::create_export(&path)?;
                Ok(path)
            }
        }
    }
}

#[derive(Default)]
struct Registry(HashMap<TypeId, Box<dyn Any + Send + Sync>>);
impl Registry {
    fn add<T: Send + Sync + 'static>(&mut self, value: T) {
        assert!(self.0.insert(TypeId::of::<T>(), Box::new(value)).is_none());
    }
}
struct Services {
    config: Config,
    paths: Paths,
    registry: Registry,
    broker: OnceLock<Arc<reservations::Broker>>,
    sender: mpsc::Sender<Frame>,
    visible: AtomicBool,
}
#[derive(Clone)]
pub struct AppHandle(Arc<Services>);
pub trait Runtime {}
impl Runtime for AppHandle {}

pub trait Manager {
    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T> {
        self.try_state()
            .unwrap_or_else(|| panic!("Missing native service {}", std::any::type_name::<T>()))
    }
    fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'_, T>>;
    fn path(&self) -> &Paths;
    fn get_webview_window(&self, name: &str) -> Option<&AppHandle>;
}

impl Manager for AppHandle {
    fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'_, T>> {
        let id = TypeId::of::<T>();
        let any: &dyn Any = if id == TypeId::of::<Arc<reservations::Broker>>() {
            self.0.broker.get()?
        } else {
            self.0.registry.0.get(&id)?.as_ref()
        };
        any.downcast_ref().map(|held| State { held })
    }
    fn path(&self) -> &Paths {
        &self.0.paths
    }
    fn get_webview_window(&self, name: &str) -> Option<&AppHandle> {
        (name == "main" && !crate::server::active()).then_some(self)
    }
}

/// A notification needs a way to raise the window. No WebView or executable HTML is
/// connected to this interface.
pub trait Emitter {
    fn emit(&self, name: &str, value: impl Serialize) -> Result<(), String>;
}
impl Emitter for AppHandle {
    fn emit(&self, name: &str, value: impl Serialize) -> Result<(), String> {
        let event = Frame::Broadcast {
            name: name.into(),
            value: wire::Payload::Json(ipc::json(value)?),
        };
        self.0
            .sender
            .send(event)
            .map_err(|_| "The window is closed".into())
    }
}

pub trait OpenerExt {
    fn opener(&self) -> &AppHandle;
}
impl OpenerExt for AppHandle {
    fn opener(&self) -> &AppHandle {
        self
    }
}

pub(crate) fn namespace(root: &Path) -> String {
    format!(
        "com.ports-interactive.agent-studio.gpui.{}",
        uuid::Uuid::new_v5(
            &uuid::Uuid::NAMESPACE_URL,
            root.as_os_str().as_encoded_bytes()
        )
        .simple()
    )
}

impl AppHandle {
    pub fn config(&self) -> &Config {
        &self.0.config
    }
    pub(crate) fn output(&self) -> mpsc::Sender<Frame> {
        self.0.sender.clone()
    }

    pub fn open_url(&self, page: &str, _handler: Option<&str>) -> Result<(), String> {
        if crate::server::active() {
            return Err("An unattended computer cannot open a sign-in page.".into());
        }
        let url = url::Url::parse(page).map_err(|_| "Invalid sign-in page")?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("Invalid sign-in page".into());
        }
        if profile::cli_directory().is_some() {
            return Err("Test profiles cannot open sign-in pages".into());
        }
        open::that_detached(url.as_str()).map_err(|_| "Cannot open a sign-in page".into())
    }

    #[cfg(windows)]
    pub fn hwnd(&self) -> Result<windows::Win32::Foundation::HWND, &'static str> {
        // The GPUI window belongs to the caller's process. OS dialogs opened by this
        // child are unowned, exactly as when the desktop window is not available.
        Err("The native host does not own the desktop window")
    }

    pub(crate) fn visible(&self) -> bool {
        self.0.visible.load(Ordering::Acquire)
    }
    pub(crate) fn set_visible(&self, visible: bool) {
        self.0.visible.store(visible, Ordering::Release);
    }

    pub(crate) fn new(
        root: &Path,
        sender: mpsc::Sender<Frame>,
        downloads: Option<PathBuf>,
    ) -> Self {
        if !crate::server::active() {
            app_session_started();
        }
        let mut services = Registry::default();
        services.add(cli_updates::CliUpdates::default());
        services.add(runner::Runs::default());
        services.add(calls::Calls::default());
        services.add(pool::Pool::default());
        services.add(mcp::Management::default());
        services.add(providers::questions::Questions::default());
        services.add(titles::Titles::default());
        services.add(folder_icons::FolderIcons::default());
        services.add(Storage::default());
        services.add(drafts::DraftStorage::default());
        services.add(workflow_files::WorkflowFiles::default());
        services.add(notifications::Notifications::default());
        services.add(relay::Relay::default());
        services.add(usage::UsageState::default());
        services.add(live_usage::LiveUsage::default());
        services.add(background_work::Registry::default());
        services.add(Arc::new(resources::Tracker::default()));
        services.add(Arc::new(tool_output::Pending::default()));
        services.add(Arc::new(tool_output::files::Tables::default()));
        services.add(imports::Catalog::default());
        services.add(Arc::new(screens::Screens::default()));
        services.add(sign_in::SignIns::default());
        services.add(terminal::transfer::Pending::default());
        services.add(shutdown::Shutdown::default());

        let app = Self(Arc::new(Services {
            config: Config {
                identifier: namespace(root),
                product_name: Some("Agent Studio 2.0".to_owned()),
            },
            paths: Paths {
                root: root.to_owned(),
                downloads,
            },
            registry: services,
            broker: OnceLock::new(),
            sender,
            visible: AtomicBool::new(!crate::server::active()),
        }));
        let broker = reservations_broker(&app);
        assert!(app.0.broker.set(broker.clone()).is_ok());
        let _ = app
            .state::<Arc<screens::Screens>>()
            .reservations
            .set(broker.clone());
        #[cfg(windows)]
        reservations::codex_gate::serve(broker);
        app.maintenance();
        app
    }

    fn maintenance(&self) {
        let app = self.clone();
        async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let pending = app.state::<Arc<tool_output::Pending>>().inner().clone();
            if let Ok(root) = tool_output::root(&app) {
                let _ = panics::spawn_blocking(move || tool_output::sweep(&root, &pending)).await;
            }
            prune_chat_images(&app);
            worktrees::chats::finish(app).await;
        });
        let app = self.clone();
        async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                app.state::<pool::Pool>().sweep().await;
                app.state::<mcp::Management>().sweep(&app, false).await;
            }
        });
    }
}

#[cfg(test)]
mod download_tests {
    use super::Paths;
    use crate::profile::Mode;
    use std::path::PathBuf;

    #[test]
    fn only_native_profiles_consult_the_system_target() {
        let profile = tempfile::tempdir().unwrap();
        let destination = profile.path().join("redirected Downloads");
        let paths = Paths {
            root: profile.path().to_owned(),
            downloads: None,
        };
        assert_eq!(
            paths
                .export_target(Some(Mode::Private), || Some(destination.clone()))
                .unwrap(),
            destination
        );
        for invalid in [None, Some(PathBuf::from("Downloads"))] {
            assert!(paths
                .export_target(Some(Mode::Private), || invalid)
                .is_err());
        }
        for rejected in [None, Some(Mode::Installed)] {
            assert!(paths
                .export_target(rejected, || panic!("queried the system"))
                .is_err());
        }
        assert!(!destination.exists());
        assert!(paths.download_dir().is_err());
        let expected = profile.path().join("exports");
        assert_eq!(
            paths
                .export_target(Some(Mode::Fixtures), || panic!("queried the system"))
                .unwrap(),
            expected
        );
        assert!(expected.is_dir());
    }

    #[test]
    fn a_replaced_fixture_export_directory_is_refused() {
        let profile = tempfile::tempdir().unwrap();
        let paths = Paths {
            root: profile.path().to_owned(),
            downloads: None,
        };
        let target = paths.root.join("exports");
        std::fs::write(&target, "synthetic").unwrap();
        assert!(paths.export_target(Some(Mode::Fixtures), || None).is_err());
        assert_eq!(std::fs::read(target).unwrap(), b"synthetic");
    }
}
