//! The app as its core runs it, apart from the interfaces that show it (docs/decisions/one-core.md,
//! tickets 1 and 11): the work it keeps (`state`), its folders (`path`), its name (`config`), what
//! it asks of the interface it runs in (`Interface`): opening a page in the browser, desktop alerts
//! and whether anyone sees it, and the interfaces listening to what changed (`listen`), however
//! many. The desktop window implements the interface with Tauri (src-tauri/src/interface.rs) and
//! listens through the app's API (api.rs); a server runs with none, and another window can put its
//! own on the same core.
use serde::Serialize;
use serde_json::value::RawValue;
use std::{
    any::{Any, TypeId},
    collections::HashMap,
    fmt,
    ops::Deref,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, PoisonError, RwLock,
    },
};

/// What the core asks of the interface it runs in: the desktop window, or none on a server.
pub trait Interface: Send + Sync + 'static {
    /// Opens `url` in the user's browser: false when none opened.
    fn open_url(&self, url: &str) -> bool;
    /// Readies desktop alerts, asking the system's permission where it must, or says why they
    /// cannot show.
    fn prepare_alerts(&self) -> Result<(), String>;
    /// Shows an alert, whose click opens what it names.
    fn alert(&self, alert: &Alert) -> Result<(), String>;
    /// Plays the alerts' chime.
    fn chime(&self) -> Result<(), String>;
    /// Whether anyone can see the interface now: what the app measures for it is read only then.
    fn shown(&self) -> bool {
        false
    }
    /// The native handle of the window the system's dialogs belong to, where there is one.
    fn window_handle(&self) -> Option<isize> {
        None
    }
}

/// How what changed reaches an interface that listens (`App::listen`): each event with its payload
/// as JSON. An interface that no longer takes events answers an error, which changes nothing.
pub type Listener = Arc<dyn Fn(&str, &RawValue) -> Result<(), String> + Send + Sync>;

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

/// An interface that shows nothing. For tests, and for a core that runs with no one at its screen.
pub struct Headless;

impl Interface for Headless {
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

/// What the app its users have is called: a build that is tried out beside it has a name of its own.
pub const RELEASED: &str = "com.vinicius.agentstudio";

/// The app's name, as its interface gives it.
#[derive(Clone, Debug)]
pub struct Config {
    /// What names the app's data folder and its registrations with the system.
    pub identifier: String,
    /// The app's name as the system shows it.
    pub product_name: Option<String>,
}

impl Config {
    /// Whether this is the app its users have, and no build that is tried out.
    pub fn is_released(&self) -> bool {
        self.identifier == RELEASED
    }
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

/// What the app's folders and what it tells fail with.
#[derive(Debug)]
pub enum Error {
    /// The system named no such folder.
    UnknownPath,
    /// A payload that cannot be written as JSON.
    Encode(serde_json::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPath => formatter.write_str("unknown path"),
            Self::Encode(error) => write!(formatter, "cannot encode the payload: {error}"),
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
    listeners: Listeners,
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
            listeners: Listeners::default(),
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

    /// Tells every interface that listens that `event` happened, with `payload`.
    pub fn emit<S: Serialize>(&self, event: &str, payload: S) -> Result<(), Error> {
        self.tell(None, event, payload)
    }

    /// Tells every interface that listens but the one that listens as `except`: one whose own
    /// change it is, which holds it already.
    pub fn emit_except<S: Serialize>(
        &self,
        except: u64,
        event: &str,
        payload: S,
    ) -> Result<(), Error> {
        self.tell(Some(except), event, payload)
    }

    /// Tells the interface that listens as `id` alone: what concerns the change it asked for.
    pub fn emit_to<S: Serialize>(&self, id: u64, event: &str, payload: S) -> Result<(), Error> {
        let Some(listener) = self.0.listeners.one(id) else {
            return Ok(());
        };
        let payload = serde_json::value::to_raw_value(&payload).map_err(Error::Encode)?;
        let _ = listener(event, &payload);
        Ok(())
    }

    fn tell<S: Serialize>(
        &self,
        except: Option<u64>,
        event: &str,
        payload: S,
    ) -> Result<(), Error> {
        // Every event the app tells is one the API lists for its interfaces (api.rs).
        #[cfg(test)]
        assert!(
            crate::api::EVENTS.contains(&event) || event.starts_with("test-"),
            "the API lists no event {event}"
        );
        let listening = self.0.listeners.all(except);
        if listening.is_empty() {
            return Ok(());
        }
        let payload = serde_json::value::to_raw_value(&payload).map_err(Error::Encode)?;
        for listener in listening {
            // One that no longer listens costs the others nothing.
            let _ = listener(event, &payload);
        }
        Ok(())
    }

    /// Has `listener` hear what the app tells from now on, until the answer goes: an interface
    /// that connects, as many as there are. Each listens under an id of its own.
    pub fn listen(&self, listener: Listener) -> Listening {
        let id = self.0.listeners.add(listener);
        Listening {
            app: self.clone(),
            id,
        }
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

/// An interface listening to what the app tells (`App::listen`), until this goes.
pub struct Listening {
    app: App,
    id: u64,
}

impl Listening {
    /// The id it listens under, which no other listener of this app had or will have.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The app it listens to.
    pub fn app(&self) -> &App {
        &self.app
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.app.0.listeners.remove(self.id);
    }
}

/// The interfaces that listen, by id.
#[derive(Default)]
struct Listeners {
    next: AtomicU64,
    by: RwLock<Vec<(u64, Listener)>>,
}

impl Listeners {
    fn add(&self, listener: Listener) -> u64 {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let mut by = self.by.write().unwrap_or_else(PoisonError::into_inner);
        by.push((id, listener));
        id
    }

    fn remove(&self, id: u64) {
        let mut by = self.by.write().unwrap_or_else(PoisonError::into_inner);
        by.retain(|(listening, _)| *listening != id);
    }

    fn one(&self, id: u64) -> Option<Listener> {
        let by = self.by.read().unwrap_or_else(PoisonError::into_inner);
        by.iter()
            .find(|(listening, _)| *listening == id)
            .map(|(_, listener)| listener.clone())
    }

    /// Those that listen, but `except`, taken out of the lock so a listener may listen or stop.
    fn all(&self, except: Option<u64>) -> Vec<Listener> {
        let by = self.by.read().unwrap_or_else(PoisonError::into_inner);
        by.iter()
            .filter(|(id, _)| Some(*id) != except)
            .map(|(_, listener)| listener.clone())
            .collect()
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

    /// What an interface heard: each event with its payload's JSON.
    type Told = Arc<Mutex<Vec<(String, String)>>>;

    fn recording() -> (Listener, Told) {
        let told = Told::default();
        let into = told.clone();
        let listener: Listener = Arc::new(move |event, payload| {
            into.lock()
                .unwrap()
                .push((event.into(), payload.get().into()));
            Ok(())
        });
        (listener, told)
    }

    struct Opening;

    impl Interface for Opening {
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
    fn tells_each_listening_interface_what_changed_as_json() {
        let folder = tempfile::tempdir().unwrap();
        let app = App::with_paths(
            Config {
                identifier: "com.example.test".into(),
                product_name: Some("Example".into()),
            },
            Paths::at(folder.path(), None),
            Opening,
        );
        // Nothing listens yet: what it tells goes nowhere.
        app.emit("test-early", 1).unwrap();
        let (window, heard_by_window) = recording();
        let (other, heard_by_other) = recording();
        let listening = app.listen(window);
        let second = app.listen(other);
        assert_ne!(listening.id(), second.id());
        app.emit("test-changed", serde_json::json!({"count": 2}))
            .unwrap();
        // Each but the one whose change it is.
        app.emit_except(second.id(), "test-other", "text").unwrap();
        // And the one whose change it is alone.
        app.emit_to(second.id(), "test-own", 3).unwrap();
        assert_eq!(
            *heard_by_window.lock().unwrap(),
            [
                ("test-changed".to_string(), r#"{"count":2}"#.to_string()),
                ("test-other".to_string(), r#""text""#.to_string()),
            ]
        );
        assert_eq!(
            *heard_by_other.lock().unwrap(),
            [
                ("test-changed".to_string(), r#"{"count":2}"#.to_string()),
                ("test-own".to_string(), "3".to_string()),
            ]
        );
        // One that stopped listening hears no more, and one that fails keeps no other from hearing.
        drop(listening);
        let failing = app.listen(Arc::new(|_, _| Err("gone".into())));
        app.emit("test-last", true).unwrap();
        assert_eq!(heard_by_window.lock().unwrap().len(), 2);
        assert_eq!(heard_by_other.lock().unwrap().len(), 3);
        drop(failing);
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
    fn the_app_its_users_have_is_what_the_installers_name() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let named = |identifier: &str| Config {
            identifier: identifier.into(),
            product_name: None,
        };
        assert!(named(config["identifier"].as_str().unwrap()).is_released());
        assert!(!named("com.vinicius.agentstudio.native-qa").is_released());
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
