//! The app as its core runs it, apart from the interface that shows it (docs/RUST-MIGRATION.md,
//! ticket 1): the work it keeps (`state`), its folders (`path`), its name (`config`), and what it
//! asks of that interface (`Interface`): telling it what changed, opening a page in the browser,
//! and desktop alerts. The desktop window implements the interface with Tauri
//! (src-tauri/src/interface.rs); a server or another window can put its own on the same core.
use serde::Serialize;
use serde_json::value::RawValue;
use std::{
    any::{Any, TypeId},
    collections::HashMap,
    fmt,
    ops::Deref,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
};

/// What the core asks of the interface that shows the app.
pub trait Interface: Send + Sync + 'static {
    /// Tells the interface that `event` happened, with its payload as JSON.
    fn emit(&self, event: &str, payload: &RawValue) -> Result<(), String>;
    /// Opens `url` in the user's browser: false when none opened.
    fn open_url(&self, url: &str) -> bool;
    /// Readies desktop alerts, asking the system's permission where it must, or says why they
    /// cannot show.
    fn prepare_alerts(&self) -> Result<(), String>;
    /// Shows an alert, whose click opens what it names.
    fn alert(&self, alert: &Alert) -> Result<(), String>;
    /// Plays the alerts' chime.
    fn chime(&self) -> Result<(), String>;
}

/// A desktop alert (notifications.rs), its text already cut to fit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub body: String,
    /// What a click opens: a chat's id, or `workflow:<id>`. With none it opens only the window.
    pub target: Option<String>,
    /// The words of the button that opens it, where the system shows one.
    pub action: Option<&'static str>,
}

/// An interface that shows nothing: what the core tells it goes nowhere. For tests, and for a
/// core that runs with no one at its screen.
pub struct Headless;

impl Interface for Headless {
    fn emit(&self, _event: &str, _payload: &RawValue) -> Result<(), String> {
        Ok(())
    }
    fn open_url(&self, _url: &str) -> bool {
        false
    }
    fn prepare_alerts(&self) -> Result<(), String> {
        Err(NO_ALERTS.into())
    }
    fn alert(&self, _alert: &Alert) -> Result<(), String> {
        Err(NO_ALERTS.into())
    }
    fn chime(&self) -> Result<(), String> {
        Ok(())
    }
}

const NO_ALERTS: &str = "This computer shows no desktop notifications.";

/// The app's name, as its interface gives it.
#[derive(Clone, Debug)]
pub struct Config {
    /// What names the app's data folder and its registrations with the system.
    pub identifier: String,
    /// The app's name as the system shows it.
    pub product_name: Option<String>,
}

/// The app's folders.
#[derive(Clone, Debug)]
pub struct Paths {
    data: Option<PathBuf>,
    downloads: Option<PathBuf>,
}

impl Paths {
    /// The folders of the app named `identifier`, located as Tauri locates them: its data in the
    /// user's local data folder under its identifier.
    pub fn of(identifier: &str) -> Self {
        Self {
            data: dirs::data_local_dir().map(|folder| folder.join(identifier)),
            downloads: dirs::download_dir(),
        }
    }

    /// Folders of the core's own choosing, as tests and servers keep them.
    pub fn at(data: impl Into<PathBuf>, downloads: Option<PathBuf>) -> Self {
        Self {
            data: Some(data.into()),
            downloads,
        }
    }

    /// Where the app keeps its data.
    pub fn app_local_data_dir(&self) -> Result<PathBuf, Error> {
        self.data.clone().ok_or(Error::UnknownPath)
    }

    /// The user's Downloads folder.
    pub fn download_dir(&self) -> Result<PathBuf, Error> {
        self.downloads.clone().ok_or(Error::UnknownPath)
    }
}

/// What the app's folders and its interface fail with.
#[derive(Debug)]
pub enum Error {
    /// The system named no such folder.
    UnknownPath,
    /// A payload that cannot be written as JSON.
    Encode(serde_json::Error),
    /// The interface refused what it was told.
    Interface(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPath => formatter.write_str("unknown path"),
            Self::Encode(error) => write!(formatter, "cannot encode the payload: {error}"),
            Self::Interface(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for Error {}

/// The app's core: cloned freely, each clone the same app.
#[derive(Clone)]
pub struct App(Arc<Inner>);

struct Inner {
    config: Config,
    paths: Paths,
    interface: Box<dyn Interface>,
    states: States,
}

impl App {
    /// The app named in `config`, in the folders Tauri gives it, under `interface`.
    pub fn new(config: Config, interface: impl Interface) -> Self {
        let paths = Paths::of(&config.identifier);
        Self::with_paths(config, paths, interface)
    }

    /// The app named in `config`, in `paths`, under `interface`.
    pub fn with_paths(config: Config, paths: Paths, interface: impl Interface) -> Self {
        Self(Arc::new(Inner {
            config,
            paths,
            interface: Box::new(interface),
            states: States::default(),
        }))
    }

    /// An app with no interface keeping its data in `data`, as tests run it.
    pub fn headless(data: &Path) -> Self {
        Self::with_paths(
            Config {
                identifier: "com.agentstudio.headless".into(),
                product_name: None,
            },
            Paths::at(data, None),
            Headless,
        )
    }

    pub fn config(&self) -> &Config {
        &self.0.config
    }

    pub fn path(&self) -> &Paths {
        &self.0.paths
    }

    pub fn interface(&self) -> &dyn Interface {
        self.0.interface.as_ref()
    }

    /// Tells the interface that `event` happened, with `payload`.
    pub fn emit<S: Serialize>(&self, event: &str, payload: S) -> Result<(), Error> {
        let payload = serde_json::value::to_raw_value(&payload).map_err(Error::Encode)?;
        self.interface()
            .emit(event, &payload)
            .map_err(Error::Interface)
    }

    /// Opens `url` in the user's browser: false when none opened.
    pub fn open_url(&self, url: &str) -> bool {
        self.interface().open_url(url)
    }

    /// Keeps `state` for the app's life, found by its type: false, and `state` dropped, when the
    /// app already keeps one of that type.
    pub fn manage<T: Send + Sync + 'static>(&self, state: T) -> bool {
        self.0.states.manage(state)
    }

    /// The state of type `T` the app keeps, for as long as the process lives. Panics when it keeps
    /// none, which is a mistake in the app's start.
    pub fn state<T: Send + Sync + 'static>(&self) -> State<'static, T> {
        self.try_state().unwrap_or_else(|| {
            panic!(
                "the app keeps no state of type {}",
                std::any::type_name::<T>()
            )
        })
    }

    /// The state of type `T` the app keeps, if it keeps one.
    pub fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'static, T>> {
        self.0.states.get::<T>().map(State)
    }
}

/// A state the app keeps (`App::state`).
pub struct State<'r, T: Send + Sync + 'static>(&'r T);

impl<'r, T: Send + Sync + 'static> State<'r, T> {
    pub fn inner(&self) -> &'r T {
        self.0
    }
}

impl<T: Send + Sync + 'static> Deref for State<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0
    }
}

impl<T: Send + Sync + 'static> Clone for State<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Send + Sync + 'static> Copy for State<'_, T> {}

impl<T: Send + Sync + fmt::Debug + 'static> fmt::Debug for State<'_, T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// The states the app keeps, by type. Each lives as long as the process, as Tauri's managed
/// states did: the app ends with the process, which runs no destructors.
#[derive(Default)]
struct States(RwLock<HashMap<TypeId, &'static (dyn Any + Send + Sync)>>);

impl States {
    fn manage<T: Send + Sync + 'static>(&self, state: T) -> bool {
        let mut states = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if states.contains_key(&TypeId::of::<T>()) {
            return false;
        }
        let kept: &'static T = Box::leak(Box::new(state));
        states.insert(TypeId::of::<T>(), kept);
        true
    }

    fn get<T: Send + Sync + 'static>(&self) -> Option<&'static T> {
        let states = self.0.read().unwrap_or_else(PoisonError::into_inner);
        states
            .get(&TypeId::of::<T>())
            .and_then(|state| state.downcast_ref::<T>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Told(Mutex<Vec<(String, String)>>);

    struct Recording(Arc<Told>);

    impl Interface for Recording {
        fn emit(&self, event: &str, payload: &RawValue) -> Result<(), String> {
            let mut told = self.0 .0.lock().unwrap();
            told.push((event.into(), payload.get().into()));
            Ok(())
        }
        fn open_url(&self, url: &str) -> bool {
            url.starts_with("https://")
        }
        fn prepare_alerts(&self) -> Result<(), String> {
            Ok(())
        }
        fn alert(&self, _alert: &Alert) -> Result<(), String> {
            Ok(())
        }
        fn chime(&self) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn keeps_one_state_of_each_type_for_every_clone() {
        let folder = tempfile::tempdir().unwrap();
        let app = App::headless(folder.path());
        assert!(app.try_state::<Mutex<u32>>().is_none());
        assert!(app.manage(Mutex::new(1_u32)));
        // A second one of the same type is refused, and the first stays.
        assert!(!app.manage(Mutex::new(2_u32)));
        let clone = app.clone();
        *clone.state::<Mutex<u32>>().lock().unwrap() += 1;
        assert_eq!(*app.state::<Mutex<u32>>().inner().lock().unwrap(), 2);
        assert!(app.manage(String::from("another type")));
        assert_eq!(app.state::<String>().as_str(), "another type");
        // Another app keeps its own.
        assert!(App::headless(folder.path()).try_state::<String>().is_none());
    }

    #[test]
    #[should_panic(expected = "the app keeps no state of type")]
    fn a_state_the_app_does_not_keep_is_a_mistake() {
        let folder = tempfile::tempdir().unwrap();
        App::headless(folder.path()).state::<Vec<u8>>();
    }

    #[test]
    fn tells_its_interface_what_changed_as_json() {
        let told = Arc::new(Told::default());
        let folder = tempfile::tempdir().unwrap();
        let app = App::with_paths(
            Config {
                identifier: "com.example.test".into(),
                product_name: Some("Example".into()),
            },
            Paths::at(folder.path(), None),
            Recording(told.clone()),
        );
        app.emit("studio-test", serde_json::json!({"count": 2}))
            .unwrap();
        app.emit("studio-other", "text").unwrap();
        assert_eq!(
            *told.0.lock().unwrap(),
            [
                ("studio-test".to_string(), r#"{"count":2}"#.to_string()),
                ("studio-other".to_string(), r#""text""#.to_string()),
            ]
        );
        assert!(app.open_url("https://example.com"));
        assert!(!app.open_url("http://example.com"));
        assert_eq!(app.config().identifier, "com.example.test");
        assert_eq!(app.path().app_local_data_dir().unwrap(), folder.path());
        assert_eq!(
            app.path().download_dir().unwrap_err().to_string(),
            "unknown path"
        );
    }

    #[test]
    fn locates_its_data_as_tauri_does() {
        let paths = Paths::of("com.example.located");
        assert_eq!(
            paths.app_local_data_dir().ok(),
            dirs::data_local_dir().map(|folder| folder.join("com.example.located"))
        );
        assert_eq!(paths.download_dir().ok(), dirs::download_dir());
    }
}
