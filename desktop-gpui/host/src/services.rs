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

pub struct Paths(PathBuf);
impl Paths {
    pub fn app_local_data_dir(&self) -> Result<PathBuf, std::io::Error> {
        Ok(self.0.clone())
    }
    pub fn download_dir(&self) -> Result<PathBuf, std::io::Error> {
        Ok(self.0.join("exports"))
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
        (name == "main").then_some(self)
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

impl AppHandle {
    pub fn config(&self) -> &Config {
        &self.0.config
    }
    pub(crate) fn output(&self) -> mpsc::Sender<Frame> {
        self.0.sender.clone()
    }

    pub fn open_url(&self, page: &str, _handler: Option<&str>) -> Result<(), String> {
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

    pub(crate) fn new(root: &Path, sender: mpsc::Sender<Frame>) -> Self {
        app_session_started();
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
        services.add(shutdown::Shutdown::default());

        let app = Self(Arc::new(Services {
            config: Config {
                identifier: format!(
                    "com.ports-interactive.agent-studio.gpui.{}",
                    uuid::Uuid::new_v5(
                        &uuid::Uuid::NAMESPACE_URL,
                        root.as_os_str().as_encoded_bytes()
                    )
                    .simple()
                ),
                product_name: Some("Agent Studio 2.0".to_owned()),
            },
            paths: Paths(root.to_owned()),
            registry: services,
            broker: OnceLock::new(),
            sender,
            visible: AtomicBool::new(true),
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
