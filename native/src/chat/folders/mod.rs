//! Choose a folder (FolderBrowser.svelte): the folders of a computer, from the computer that has
//! them, by its name, its path or the places one goes to most.
mod dialog;
mod paths;

use crate::{
    history,
    model::{HasModel, Location, folder_name, settings::Environment},
};
use dialog::FolderDialog;
use gpui_kit::{App, AppContext as _, SharedString, Task, Window};
use serde::Deserialize;
use std::rc::Rc;

/// The dialog's name among what lies over the window.
const NAME: &str = "folders";
/// How many of the folders chosen before it lists.
const RECENT: usize = 8;

/// What a computer lists of one of its folders (the core's folders.rs).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Listing {
    pub path: SharedString,
    #[serde(default)]
    pub parent: Option<SharedString>,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub truncated: bool,
    /// Where one goes to most there. Hosts of an earlier release name none.
    #[serde(default)]
    pub places: Vec<Place>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Entry {
    pub name: SharedString,
    pub path: SharedString,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub repository: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Place {
    /// `home`, `root`, `drive`, `mount` or `folder`.
    pub kind: SharedString,
    pub name: SharedString,
    pub path: SharedString,
}

type TakeFolder = Rc<dyn Fn(Location, &mut App) -> Task<Result<(), String>>>;

/// A folder asked for, as Settings asks where to keep worktrees.
#[derive(Clone)]
pub struct FolderAsk {
    /// What the computer is called.
    pub computer: SharedString,
    /// The systems on it a folder may be of.
    pub environments: Vec<Environment>,
    /// The folder it opens on, or none for where each system begins.
    pub from: Option<Location>,
    /// Takes the folder chosen. The dialog closes once it did, and says why when it could not.
    pub choose: TakeFolder,
}

/// Opens Choose a folder.
pub fn ask_for_folder(ask: FolderAsk, window: &mut Window, cx: &mut App) {
    open(ask, None, Vec::new(), window, cx);
}

/// `runs` is the environment that is to run the CLIs of what is chosen, and `recent` the folders
/// chosen before, the last first.
fn open(
    ask: FolderAsk,
    runs: Option<SharedString>,
    recent: Vec<Location>,
    window: &mut Window,
    cx: &mut App,
) {
    let dialog = cx.new(|cx| {
        // The folder is for what the window shows now.
        history::close_elsewhere(NAME, cx);
        FolderDialog::new(ask, runs, recent, window, cx)
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, dialog, cx));
}

/// The environments of the computer `view`, as the pickers name one, whose folders a chat may work
/// in: its own, and on Windows, which runs the CLIs of its distributions, theirs
/// (`computerFolderEnvironments`).
fn environments(cx: &App, view: &str) -> Vec<Environment> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let views = fleet.computer_views();
    let own = views.iter().find(|computer| computer.id == view);
    let own = own.map_or(&[][..], |computer| &computer.environments);
    let offered = |place: &&Environment| {
        own.iter().any(|own| {
            own.id == place.id
                || (own.platform == "windows"
                    && place.platform == "wsl"
                    && place.discovered_on.as_ref() == Some(&own.id)
                    && place.computer_id == own.computer_id)
        })
    };
    let places = fleet.environments.iter();
    places.filter(offered).cloned().collect()
}

/// Opens the dialog for the new chat the window shows, on its computer.
pub fn browse(window: &mut Window, cx: &mut App) {
    let model = cx.model().clone();
    let next = model.next.read(cx);
    let (computer, location) = (next.computer(cx), next.location(cx));
    let settings = next.settings(cx);
    let workspace = model.workspace.read(cx);
    let index = workspace.settings();
    let views = index.fleet.computer_views();
    let Some(view) = views.into_iter().find(|view| view.id == computer) else {
        return;
    };
    let account = settings.connection_id.as_ref();
    let account = account.and_then(|id| index.fleet.connection(id));
    // The computer's own CLIs run what is chosen, wherever on it that is.
    let runs = match (&location, account) {
        (Some(location), _) => Some(location.execution().clone()),
        (None, account) => account.map(|account| account.environment_id.clone()),
    };
    let mut own = view.environments.iter();
    let runs = own
        .clone()
        .find(|place| Some(&place.id) == runs.as_ref())
        .or_else(|| own.next())
        .map(|place| place.id.clone());
    let from = location.or_else(|| {
        Some(Location {
            computer_id: view.computer_id.clone(),
            environment_id: account?.environment_id.clone(),
            ..Location::default()
        })
    });
    let recent = crate::model::places::known(
        &index.fleet,
        &index.preferences,
        workspace.rows(),
        &computer,
    );
    let ask = FolderAsk {
        computer: view.name.clone(),
        environments: environments(cx, &computer),
        from,
        choose: Rc::new(|location, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| next.choose_location(location, cx));
            Task::ready(Ok(()))
        }),
    };
    open(ask, runs, recent, window, cx);
}

/// Those of `recent` that are folders of `environment`, each once, by its name and its path.
fn recent_in(recent: &[Location], environment: &Environment) -> Vec<(SharedString, SharedString)> {
    let mut paths: Vec<SharedString> = Vec::new();
    for location in recent {
        let here = location.computer_id == environment.computer_id
            && location.environment_id == environment.id;
        if here && location.has_folder() && !paths.contains(&location.path) {
            paths.push(location.path.clone());
        }
    }
    paths.truncate(RECENT);
    let named = |path: SharedString| (folder_name(&path).to_owned().into(), path);
    paths.into_iter().map(named).collect()
}
