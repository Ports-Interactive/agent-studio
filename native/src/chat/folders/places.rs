//! The user's projects over the message box of a new chat: the folders chats worked in last, on every
//! computer, a chat without one, and the way to any other.
use super::{Listing, browse};
use crate::{
    composer,
    kit::{self, Child, Choice, El, Press, el, folder_icon, icon, item, menu, pick},
    model::{HasModel, Location, folder_name, places::known, settings::Fleet},
};
use gpui_kit::{App, Global, SharedString, Task, Window};
use serde_json::json;
use std::collections::HashSet;

/// How many folders have a place of their own: with those of no folder and of any other, two rows. The
/// rest are in the menu of the last.
const MOST: usize = 12;

/// The projects a new chat offers, as they were as it opened: nothing moves as one of them is chosen.
#[derive(Default)]
struct Places {
    /// The new chat they were worked out for.
    scratch: SharedString,
    folders: Vec<Location>,
    /// A folder is looked at on its computer before it is chosen.
    choosing: Option<Task<()>>,
}

impl Global for Places {}

/// The folders chats worked in on any computer, the last chosen first.
fn folders(cx: &App) -> Vec<Location> {
    let workspace = cx.model().workspace.read(cx);
    let index = workspace.settings();
    let views = index.fleet.computer_views();
    let mut all: Vec<Location> = Vec::new();
    for view in &views {
        all.extend(known(
            &index.fleet,
            &index.preferences,
            workspace.rows(),
            &view.id,
        ));
    }
    all.retain(Location::has_folder);
    let mut seen = HashSet::new();
    all.retain(|folder| seen.insert(folder.key()));
    let recent = &index.preferences.recent_locations;
    let recent: Vec<String> = recent.iter().map(Location::key).collect();
    let place = |folder: &Location| {
        let key = folder.key();
        recent
            .iter()
            .position(|known| *known == key)
            .unwrap_or(usize::MAX)
    };
    all.sort_by_key(place);
    all
}

/// Has the projects of the new chat shown worked out, once for each.
fn follow(cx: &mut App) {
    let next = cx.model().next.read(cx);
    let scratch = next
        .scratch()
        .map(|scratch| scratch.id.clone())
        .unwrap_or_default();
    let chosen = next.location(cx).filter(Location::has_folder);
    if !cx.has_global::<Places>() || cx.global::<Places>().scratch != scratch {
        let folders = folders(cx);
        // Those of a workspace that is still read are looked for again.
        let ready = cx.model().workspace.read(cx).is_ready();
        cx.set_global(Places {
            scratch: if ready {
                scratch
            } else {
                SharedString::default()
            },
            folders,
            choosing: None,
        });
    }
    // One that was chosen elsewhere has its place too.
    let places = cx.global_mut::<Places>();
    if let Some(chosen) = chosen {
        let key = chosen.key();
        let at = places.folders.iter().position(|folder| folder.key() == key);
        match at {
            Some(at) if at >= MOST => {
                let folder = places.folders.remove(at);
                places.folders.insert(MOST - 1, folder);
            }
            Some(_) => {}
            None => {
                let at = places.folders.len().min(MOST - 1);
                places.folders.insert(at, chosen);
            }
        }
    }
}

/// What the computer of `folder` is called where that is not this one, and whether it answers.
fn elsewhere(folder: &Location, fleet: &Fleet, cx: &App) -> SharedString {
    let model = cx.model();
    let here = model
        .workspace
        .read(cx)
        .installation()
        .map(|own| own.id.clone());
    let own = fleet.computer_of(folder);
    let views = fleet.computer_views();
    let Some(view) = views.iter().find(|view| view.id == own) else {
        return SharedString::default();
    };
    if view
        .environments
        .iter()
        .any(|place| Some(&place.id) == here.as_ref())
    {
        return SharedString::default();
    }
    let accounts = model.accounts.read(cx);
    let answers = view
        .environments
        .iter()
        .any(|place| accounts.is_online(&place.id, cx));
    match answers {
        true => view.name.clone(),
        false => format!("{}, offline", view.name).into(),
    }
}

fn icon_of(folder: &Location, size: f32, cx: &App) -> El {
    let settings = cx.model().workspace.read(cx).settings();
    let own = settings
        .folder_icons
        .iter()
        .find(|icon| icon.environment_id == folder.environment_id && icon.path == folder.path);
    folder_icon(own.map(|own| &own.icon), size)
}

/// The projects a new chat can work in, one of them chosen.
pub fn places(cx: &mut App) -> El {
    follow(cx);
    let places = cx.global::<Places>();
    let (folders, waits) = (places.folders.clone(), places.choosing.is_some());
    let next = cx.model().next.read(cx);
    let (now, computer) = (next.location(cx), next.computer(cx));
    let fleet = cx.model().workspace.read(cx).settings().fleet.clone();
    let chosen = now.as_ref().map(Location::key);
    let tile = |key: String, mark: El, name: SharedString, note: SharedString| {
        el("button")
            .key(SharedString::from(key))
            .disabled(waits)
            .child(mark)
            .child(el("span").child(name))
            .child(el("small").child(note))
    };
    let mut tiles: Vec<El> = folders
        .iter()
        .take(MOST)
        .map(|folder| {
            let (name, note) = (folder_name(&folder.path), elsewhere(folder, &fleet, cx));
            let title = match note.is_empty() {
                true => folder.path.to_string(),
                false => format!("{}, {note}", folder.path),
            };
            let own = folder.clone();
            let mark = icon_of(folder, 20., cx);
            let name: SharedString = name.to_owned().into();
            tile(format!("place/{}", folder.path), mark, name.clone(), note)
                .role("radio")
                .says(name)
                .title(title)
                .ticked(chosen.as_deref() == Some(folder.key().as_str()))
                .press(move |_, _, cx| choose(own.clone(), cx))
        })
        .collect();
    if fleet
        .computer_views()
        .iter()
        .any(|view| fleet.standalone_at(&view.id).is_some())
    {
        let mark = icon("message-circle", 20.);
        let alone = now.as_ref().is_some_and(|now| !now.has_folder());
        let own = tile(
            "place/none".into(),
            mark,
            "No folder".into(),
            SharedString::default(),
        );
        tiles.push(
            own.role("radio")
                .says("No folder")
                .ticked(alone)
                .press(move |_, _, cx| {
                    choose_standalone(&computer, cx);
                }),
        );
    }
    let rest: Vec<Location> = folders.into_iter().skip(MOST).collect();
    let mark = icon("folder", 20.);
    let any = tile(
        "place/browse".into(),
        mark,
        "Browse".into(),
        SharedString::default(),
    );
    tiles.push(any.press(move |press, window, cx| match rest.is_empty() {
        true => browse(window, cx),
        false => others(&rest, press, window, cx),
    }));
    let across = tiles.len().min(7);
    el("div.places")
        .key("places")
        .role("radiogroup")
        .says("Project")
        .own("--n", across)
        .children(tiles)
}

/// The folders that have no place of their own, and the way to any other.
fn others(rest: &[Location], press: &Press, window: &mut Window, cx: &mut App) {
    let rest = rest.to_vec();
    let holds = move |window: &mut Window, cx: &mut App| {
        let fleet = cx.model().workspace.read(cx).settings().fleet.clone();
        let folders = rest.iter().map(|folder| {
            let own = folder.clone();
            item(folder_name(&folder.path).to_owned())
                .before(icon_of(folder, 16., cx))
                .note(elsewhere(folder, &fleet, cx))
                .title(folder.path.clone())
                .press(move |_, cx| choose(own.clone(), cx))
        });
        let folders: Vec<_> = folders.collect();
        let list = kit::scrolled("places", el("div.menu-list").children(folders), window, cx);
        let any = item("Browse").icon("folder-search").press(browse);
        let all: Vec<Child> = vec![list.into(), el("hr").into(), any.into()];
        all
    };
    menu("places", press)
        .label("Projects")
        .ends()
        .open(holds, window, cx);
}

/// Has the new chat work in `folder`, which is looked for first on the computer that has it: one that
/// is gone, or cannot be read, says so and changes nothing.
fn choose(folder: Location, cx: &mut App) {
    let model = cx.model().clone();
    let next = model.next.clone();
    // Writing goes on where it was.
    composer::focus(cx);
    if next
        .read(cx)
        .location(cx)
        .is_some_and(|now| now.key() == folder.key())
    {
        return;
    }
    let scratch = next.read(cx).scratch().map(|scratch| scratch.id.clone());
    let host = model
        .workspace
        .read(cx)
        .host_of_environment(&folder.environment_id);
    let asked = model.client.at::<Listing>(
        &host,
        "list_folders",
        json!({ "environmentId": folder.environment_id, "path": folder.path }),
    );
    let choosing = cx.spawn(async move |cx| {
        let found = asked.await;
        cx.update(|cx| {
            cx.global_mut::<Places>().choosing = None;
            match found {
                Ok(found) => next.update(cx, |next, cx| {
                    // Another new chat may show by now.
                    if next.scratch().map(|scratch| &scratch.id) == scratch.as_ref() {
                        let path = found.path;
                        next.choose_location(Location { path, ..folder }, cx);
                    }
                    cx.notify();
                }),
                Err(error) => {
                    next.update(cx, |_, cx| cx.notify());
                    kit::tell(error, cx);
                }
            }
        });
    });
    cx.default_global::<Places>().choosing = Some(choosing);
}

/// Has the new chat work in no folder, on the computer `computer`.
pub fn choose_standalone(computer: &str, cx: &mut App) {
    let next = cx.model().next.clone();
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let mut views = fleet.computer_views().into_iter();
    // One that can run none has another do it.
    let own = fleet.standalone_at(computer);
    let location = own.or_else(|| views.find_map(|view| fleet.standalone_at(&view.id)));
    if let Some(location) = location {
        next.update(cx, |next, cx| next.choose_location(location, cx));
    }
    composer::focus(cx);
}

/// Chooses the project at the place `at` of those shown, as Alt with a digit does. Answers whether
/// there is one.
pub fn choose_place(at: usize, cx: &mut App) -> bool {
    follow(cx);
    let places = cx.global::<Places>();
    if places.choosing.is_some() {
        return false;
    }
    let shown = places.folders.len().min(MOST);
    match places.folders.get(at).filter(|_| at < shown).cloned() {
        Some(folder) => choose(folder, cx),
        None if at == shown => {
            let computer = cx.model().next.read(cx).computer(cx);
            choose_standalone(&computer, cx);
        }
        None => return false,
    }
    true
}

/// Which computer a chat without a folder runs on, where there are several.
pub fn computer_choice(cx: &App) -> Option<El> {
    let next = cx.model().next.read(cx);
    if next.location(cx).is_some_and(|now| now.has_folder()) {
        return None;
    }
    let views = cx
        .model()
        .workspace
        .read(cx)
        .settings()
        .fleet
        .computer_views();
    if views.len() < 2 {
        return None;
    }
    let accounts = cx.model().accounts.read(cx);
    let list = views.into_iter().map(|view| {
        let answers = view
            .environments
            .iter()
            .any(|place| accounts.is_online(&place.id, cx));
        let own = Choice::new(view.id, view.name);
        if answers { own } else { own.note("Offline") }
    });
    let chooses = |id: SharedString, _: &mut Window, cx: &mut App| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.choose_computer(&id, cx));
    };
    let own = pick("Computer", next.computer(cx), list.collect(), chooses);
    let own = own.icon("laptop").unknown("Choose a computer").draw();
    Some(own.class("small").key("start/computer"))
}
