//! Chats that work in one of the app's worktrees and have none of it: their user chose its folder by hand, as it is
//! called or by a link that leads there, or they are forks of the one it was made for. No path tells of a link, while
//! nothing is to be taken or removed in which a chat works (docs/promises/worktrees.md). So whoever does either has all
//! chats looked at first (`finds`; tending.rs), and each reply as it begins. Of a chat whose own file is gone for now only
//! what was noted here tells where it works, and where nothing was, nobody knows.
use super::{asks, chats, making::Makings, names, slots, ways, Place};
use crate::folders::ChatLocation;
use crate::App;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Weak;

/// In app data.
const FILE: &str = "worktree-guests.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Guest {
    pub environment_id: String,
    /// Where it works in worktrees of others, by the names the app has for them.
    pub paths: Vec<String>,
}

/// What was found of chats, by their ids: where one is a guest, or that it is none. Nothing of one nobody looked at.
pub(super) type Guests = BTreeMap<String, Option<Guest>>;

/// What is noted of them. Nothing where that cannot be read.
pub(super) fn read(data: &Path) -> Guests {
    let bytes = std::fs::read(data.join(FILE)).ok();
    let noted = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    noted.unwrap_or_default()
}

/// Notes what was found of these, and forgets those no `is_there` tells of. Answers what is noted now.
pub(super) fn keeps(
    makings: &Makings,
    data: &Path,
    looked: Guests,
    is_there: impl Fn(&String) -> bool,
) -> Guests {
    makings.alone(|| {
        let noted = read(data);
        let mut now = noted.clone();
        now.extend(looked);
        now.retain(|chat, _| is_there(chat));
        if noted != now {
            let _ = slots::write(&data.join(FILE), &now);
        }
        now
    })
}

/// A worktree of an environment by the name the app has for it, and the chat that has it.
struct Root {
    root: String,
    whose: Option<String>,
}

async fn roots(data: &Path, place: &Place, environment_id: &str) -> Option<Vec<Root>> {
    let (data, place, of) = (data.to_owned(), place.clone(), environment_id.to_owned());
    let work = move || {
        let chats = chats::all(&chats::records_in(&data)).into_iter();
        let chats = chats.filter(|(_, own)| own.environment_id == of);
        let chats: Vec<_> = chats
            .filter_map(|(file, own)| Some((file.file_stem()?.to_str()?.to_owned(), own)))
            .collect();
        let whose = |at: &str| {
            let mut has = chats.iter();
            let has =
                has.find(|(_, own)| own.at.as_ref().is_some_and(|own| place.is_same(own, at)));
            has.map(|(id, _)| id.clone())
        };
        let slots = slots::all(&data).into_iter();
        let slots = slots.filter(|(_, own)| own.environment_id == of);
        let slots = slots.map(|(_, own)| Root {
            whose: whose(&own.root),
            root: own.root,
        });
        let mut all: Vec<Root> = slots.collect();
        let folders = chats
            .iter()
            .flat_map(|(id, own)| own.folders().map(move |at| (id, at)));
        all.extend(folders.map(|(id, root)| Root {
            root: root.clone(),
            whose: Some(id.clone()),
        }));
        all
    };
    crate::panics::spawn_blocking_tokio(work).await.ok()
}

/// Where a chat works in a worktree of another's.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Found {
    pub path: String,
    pub root: String,
}

/// Where these chats of an environment work, each by its id with its folder, in worktrees that are not theirs: by the name
/// of that folder, and by each link on the way, which one of these worktrees may have as well. None for a chat of which that
/// cannot be told now, and none at all where it can be told of nobody.
pub(super) async fn finds(
    data: &Path,
    (place, environment_id): (&Place, &str),
    chats: Vec<(String, String)>,
) -> Option<HashMap<String, Option<Vec<Found>>>> {
    let roots = roots(data, place, environment_id).await?;
    if roots.is_empty() {
        return Some(
            chats
                .into_iter()
                .map(|(id, _)| (id, Some(Vec::new())))
                .collect(),
        );
    }
    let whose = |path: &str| {
        let mut roots = roots.iter();
        roots.find(|own| place.inside(path, &own.root))
    };
    // The folders they lie in, which links may lead to, or be themselves.
    let within: BTreeSet<String> = roots
        .iter()
        .filter_map(|own| names::within(&own.root))
        .collect();
    // What is on another computer's disk can take long to answer, and leads to none of them unless one is there itself.
    let is_asked = |path: &&String| *place != Place::Here || !is_far(path);
    let is_any = !within.iter().all(|own| is_asked(&own));
    let paths: BTreeSet<&String> = chats.iter().map(|(_, path)| path).collect();
    let paths = paths
        .into_iter()
        .filter(|path| !path.is_empty() && (is_any || is_asked(path)));
    let asked: Vec<String> = within.iter().chain(paths).cloned().collect();
    let led = led(place, &asked).await?;
    let led: HashMap<&String, Option<Vec<String>>> = asked.iter().zip(led).collect();
    let within: Vec<(&String, String)> = within
        .iter()
        .map(|own| Some((own, led.get(own)?.as_ref()?.last()?.clone())))
        .collect::<Option<_>>()?;
    let mut found = HashMap::new();
    for (chat, path) in &chats {
        let mut own: Vec<Found> = Vec::new();
        let mut adds = |path: String| {
            let Some(root) = whose(&path).filter(|own| own.whose.as_ref() != Some(chat)) else {
                return;
            };
            if own.iter().all(|own| own.root != root.root) {
                let root = root.root.clone();
                own.push(Found { path, root });
            }
        };
        adds(path.clone());
        if let Some(led) = led.get(path) {
            let Some(led) = led else {
                found.insert(chat.clone(), None);
                continue;
            };
            let named = |way: &String| {
                within.iter().find_map(|(named, own)| {
                    let is_in = place.inside(way, own) && !place.inside(own, way);
                    is_in.then(|| format!("{named}{}", &way[own.len()..]))
                })
            };
            led.iter().filter_map(named).for_each(&mut adds);
        }
        found.insert(chat.clone(), Some(own));
    }
    Some(found)
}

/// Where these folders of a place go, by each link on the way and last where they end, also where nothing is there for now.
/// None for one of which that cannot be told, and none at all where it can be told of none.
async fn led(place: &Place, paths: &[String]) -> Option<Vec<Option<Vec<String>>>> {
    let Place::Wsl(distribution) = place else {
        let paths = paths.to_vec();
        let work = move || {
            let mut plain = HashSet::new();
            paths.iter().map(|own| ways(own, &mut plain)).collect()
        };
        return crate::panics::spawn_blocking_tokio(work).await.ok();
    };
    /// Fixed: one after the other, each way after a letter and with a NUL behind it, and then a dot, or an n where it cannot
    /// be told. Only what is not there is told by its names, and not what cannot be read.
    const READS: &str = r#"
export LC_ALL=C
while IFS= read -r -d '' own; do
    there= left=${own#/} links=0 end=.
    while [ -n "$left" ]; do
        part=${left%%/*}
        case $left in */*) left=${left#*/} ;; *) left= ;; esac
        case $part in
            '' | .) continue ;;
            ..) there=${there%/*}; continue ;;
        esac
        if [ ! -L "$there/$part" ]; then there=$there/$part; continue; fi
        links=$((links + 1))
        if [ "$links" -gt 40 ] || ! to=$(readlink -- "$there/$part"); then end=n; break; fi
        printf 'l%s\0' "$there/$part${left:+/$left}"
        case $to in /*) there= ;; esac
        left=${to#/}${left:+/$left}
    done
    if [ "$end" = . ] && [ ! -e "${there:-/}" ]; then
        said=$(readlink -ev -- "$there" 2>&1)
        case $said in *': No such file or directory' | *': Not a directory') ;; *) end=n ;; esac
    fi
    if [ "$end" = . ]; then printf 'l%s\0' "${there:-/}"; fi
    printf '%s\0' "$end"
done"#;
    let said = asks(distribution, READS, &[], paths).await?;
    let mut said = said.split('\0');
    let mut told = Vec::new();
    for _ in paths {
        let mut ways = Vec::new();
        told.push(loop {
            match said.next()? {
                "." => break Some(ways),
                "n" => break None,
                way => ways.push(way.strip_prefix('l')?.to_owned()),
            }
        });
    }
    // Each was answered for, and nothing else was said.
    said.eq([""]).then_some(told)
}

/// Whether a path is on another computer's disk.
fn is_far(path: &str) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
        const REMOTE: u32 = 4;
        let path = crate::memories::files::as_written(path);
        let disk: Vec<u16> = path.encode_utf16().take(2).chain([92, 0]).collect();
        // SAFETY: the name ends in NUL and lives through the call.
        path.starts_with(r"\\") || unsafe { GetDriveTypeW(disk.as_ptr()) } == REMOTE
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// What this app keeps at an environment of this computer.
fn at(app: &App, environment_id: &str) -> Option<(Place, PathBuf)> {
    let place = crate::folders::environment_distribution(app, environment_id).ok()?;
    let data = app.path().app_local_data_dir().ok()?;
    Some((place.map_or(Place::Here, Place::Wsl), data))
}

/// Finds out where the reply that has `hold` works, which begins at `location`, and notes that of its chat.
pub(super) async fn notes(app: App, chat: String, location: ChatLocation, hold: Weak<()>) {
    let environment = &location.environment_id;
    let Some((place, data)) = at(&app, environment) else {
        return;
    };
    let chats = vec![(chat.clone(), location.path.clone())];
    let found = finds(&data, (&place, environment), chats).await;
    // As long as it cannot be told, it may be any.
    let Some(found) = found.and_then(|mut found| found.remove(&chat)?) else {
        return;
    };
    let makings = Makings::of(&app);
    let roots = found.iter().map(|own| own.root.clone()).collect();
    makings.found(&hold, roots);
    if chat.is_empty() || (found.is_empty() && read(&data).is_empty()) {
        // The first look at all of them notes it.
        return;
    }
    let guest = (!found.is_empty()).then(|| Guest {
        environment_id: environment.clone(),
        paths: found.into_iter().map(|own| own.path).collect(),
    });
    keeps(&makings, &data, Guests::from([(chat, guest)]), |_| true);
}
