//! Changes of the files that tell agents something, each of which can be taken back.
//!
//! An agent may be writing any of them, so each goes over the version its reader saw and over no other,
//! as a memory's does (`memories::files`, whose steps these are). How a step is taken back is written
//! down before it is made, in this app's data and for a month: an app that ends meanwhile, or a disk
//! that is full, loses nothing. What belongs together is made whole or not at all, and is taken back
//! so, unless somebody changed it since.
use super::{
    found,
    ground::Ground,
    kinds::{kind_of, Agent, Kind},
    look::Files,
    overview::dead,
    switches::{self, Off},
    told::Told,
};
use crate::memories::files::{self as texts, Listed};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const FOLDER: &str = "context-undo";
/// What a change is called, and the steps it made, each on a line of its own.
const HEAD: &str = "change.json";
const STEPS: &str = "steps.jsonl";
const VERSION: u32 = 2;
/// How long what was there before a change is kept, in seconds.
const KEPT: i64 = 30 * 24 * 60 * 60;

const UNKNOWN: &str = "This file is not there any more.";
const NOT_YOURS: &str = "This file is kept by its agent.";
const CHANGED: &str = "Changed meanwhile.";
const THERE: &str = "There is one of this name.";
const SETTINGS: &str = "The settings of the agent could not be read.";
const LINK: &str = "It is a link to a file elsewhere.";
const NO_CHANGE: &str = "This change is not known.";
const UNREAD: &str = "It could not be read.";
const LOST: &str = "What was there is not to be found.";
const IN_THE_WAY: &str = "There is a file by now where its folder was.";
const MOVED: &str = "The settings of the agent are another file by now.";
const OTHERS: &str = "Another project has a file of this name there by now.";
const CALLED: &str = "Another skill is called so by now.";
const ELSEWHERE: &str = "Its folder leads elsewhere by now.";
/// What a change is called until it ends, if it ever does.
pub const CUT_SHORT: &str = "A change that was cut short";

/// A file at the version its reader saw.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct At {
    pub path: String,
    pub was: String,
    /// What told all its folder held from anything else, for a skill, which goes with all of that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
}

impl At {
    pub fn new(path: &str, was: String) -> Self {
        Self {
            path: path.to_owned(),
            was,
            holds: None,
        }
    }
}

/// An entry of the settings: none where there is none.
type Entry = (String, Option<Value>);
/// The settings as a change makes them, with the step that tells it. None where nothing is to change.
type Resettled = Option<(String, Step)>;

/// What a change did, for it to be taken back. Each says enough to tell whether it was made at all, and where what it
/// changed really lay (`lies`): a link that stands on the way to it since leads to somebody else's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "did", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Step {
    /// A file says the version `now`. It said `was`, or was not there.
    Wrote {
        path: String,
        lies: String,
        was: Option<String>,
        now: String,
    },
    /// A file is gone that said this.
    Deleted {
        path: String,
        lies: String,
        text: String,
    },
    /// The lines of a list that named the memory `name`, as they were. All of it said `was`, and it says the version
    /// `now`.
    Unlisted {
        path: String,
        lies: String,
        name: String,
        lines: Vec<Listed>,
        was: String,
        now: String,
    },
    /// A list has these lines more. All of it said `was`, or it was made for them, and it says the version `now`.
    Listed {
        path: String,
        lies: String,
        lines: Vec<String>,
        was: Option<String>,
        now: String,
    },
    /// A folder is gone, which is kept as `at` beside this record. On its way to another disk it is called
    /// `aside`, where it was: that is all of it until `at` is there.
    Took {
        path: String,
        lies: String,
        at: String,
        aside: String,
    },
    /// These entries of the skills in the settings at `path` are others. Those really lie at `lies`, where a
    /// link stands for them, as whoever keeps their settings in a repository has it. `of` are the skills of the
    /// `account` that these entries were for.
    Skills {
        path: String,
        lies: String,
        account: Option<String>,
        of: Vec<String>,
        was: Vec<Entry>,
        now: Vec<Entry>,
    },
    /// Patterns that leave the file `of` out, put into the settings at `path` and taken out of them. It is called
    /// `within` in each checkout of its project, where it is of one.
    Excludes {
        path: String,
        lies: String,
        of: String,
        project: Option<String>,
        within: String,
        added: Vec<String>,
        gone: Vec<String>,
    },
    /// A skill of Codex was on, or off.
    Codex { path: String, on: bool },
}

impl Step {
    /// The file it is taken back in, and what that is. None for the settings of an agent, which may lie
    /// anywhere, and for what Codex does itself.
    fn goes_to(&self) -> Option<(String, Kind)> {
        Some(match self {
            Self::Wrote { path, .. } | Self::Deleted { path, .. } => (path.clone(), kind_of(path)?),
            Self::Unlisted { path, .. } | Self::Listed { path, .. } => (path.clone(), Kind::List),
            Self::Took { path, .. } => {
                // A skill may be called as the folder of memories is.
                let list = format!("{path}/MEMORY.md");
                match crate::memories::folder_of(&list) == Some(path) {
                    true => (list, Kind::List),
                    false => (format!("{path}/SKILL.md"), Kind::Skill),
                }
            }
            Self::Skills { .. } | Self::Excludes { .. } | Self::Codex { .. } => return None,
        })
    }

    /// What a list that says `text` by now, none where it is gone, is to say again as this is taken back: to the
    /// letter what it said, or where somebody wrote it since, that without what this did.
    fn unlisted(&self, text: Option<String>) -> Option<String> {
        match self {
            Self::Unlisted {
                name,
                lines,
                was,
                now,
                ..
            } => {
                let text = text.unwrap_or_default();
                Some(match texts::version(&text) == *now {
                    true => was.clone(),
                    false => texts::listed_again(&text, name, lines, was).unwrap_or(text),
                })
            }
            Self::Listed {
                lines, was, now, ..
            } => {
                let text = text?;
                if texts::version(&text) == *now {
                    return was.clone();
                }
                let own = without_lines(&text, lines);
                (was.is_some() || !own.trim().is_empty()).then_some(own)
            }
            _ => text,
        }
    }

    /// Where what it changes really lies.
    fn lies(&mut self) -> Option<&mut String> {
        match self {
            Self::Wrote { lies, .. }
            | Self::Deleted { lies, .. }
            | Self::Unlisted { lies, .. }
            | Self::Listed { lies, .. }
            | Self::Took { lies, .. }
            | Self::Skills { lies, .. }
            | Self::Excludes { lies, .. } => Some(lies),
            Self::Codex { .. } => None,
        }
    }
}

/// A change that can be taken back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Head {
    version: u32,
    environment: String,
    at: i64,
    /// Which of those of one second came first.
    moment: u64,
    says: String,
}

/// The same as a window lists it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Undoable {
    pub id: String,
    pub at: i64,
    pub says: String,
}

/// What came of a change.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Done {
    /// How many files, skills or folders it reached.
    pub done: usize,
    /// By which it is taken back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<String>,
    /// The version of the one file that was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Those it left as they are, and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<Left>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Left {
    pub path: String,
    pub why: String,
}

/// A change under way.
pub struct Changing<'a> {
    files: &'a Files,
    environment: &'a str,
    /// Where what this change can be taken back by is kept.
    folder: PathBuf,
    id: String,
    moment: u64,
    /// Its steps, each with the number of what it belongs to.
    steps: Vec<(u32, Step)>,
    journal: Option<File>,
    /// Some step it wrote down was not made, or was taken back.
    is_other: bool,
    unit: u32,
    /// All of it belongs together.
    together: bool,
    taken: usize,
    pub done: usize,
    pub left: Vec<Left>,
}

/// Where the file lies that `place` is, if that is a link: what is written goes there, and the link stays. One that is
/// not there yet lies where its folder does, by the same name as once it is.
fn real(place: &Path) -> PathBuf {
    let mut above = place.ancestors();
    let found = above.find_map(|own| Some((own, std::fs::canonicalize(own).ok()?)));
    let rest = |own: &Path| place.strip_prefix(own).map(Path::to_owned).ok();
    match found.and_then(|(own, real)| Some((real, rest(own)?))) {
        Some((real, rest)) if rest.as_os_str().is_empty() => real,
        Some((real, rest)) => real.join(rest),
        None => place.to_owned(),
    }
}

/// Whether anything is at `place`, a link that leads nowhere too.
fn is_there(place: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(place) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Takes the folder `from` to `to`, where nothing is. On another disk it goes out of its place first, to
/// `aside` beside it, so that nobody writes in what is on its way out.
fn takes(from: &Path, to: &Path, aside: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {}
        came => return came,
    }
    std::fs::rename(from, aside)?;
    if let Err(error) = copied(aside, to) {
        std::fs::rename(aside, from)?;
        return Err(error);
    }
    // All of it is there by now, whether or not this goes at once.
    let _ = std::fs::remove_dir_all(aside);
    Ok(())
}

/// The same back to where it was: what is kept goes once all of it is there again.
fn brings(kept: &Path, place: &Path) -> std::io::Result<()> {
    if let Some(up) = place.parent() {
        std::fs::create_dir_all(up)?;
    }
    match std::fs::rename(kept, place) {
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {}
        came => return came,
    }
    copied(kept, place)?;
    // By another name first: a part of it would pass for all of it.
    let done = named_beside(kept);
    if std::fs::rename(kept, &done).is_ok() {
        let _ = std::fs::remove_dir_all(done);
    }
    Ok(())
}

/// A name nobody has beside `path`.
fn named_beside(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}-{}", uuid::Uuid::new_v4().simple()))
}

/// Whether a folder is called as one is on its way to another disk or back (`named_beside`): what is in it is
/// at its own place too, or will be.
pub fn is_aside(name: &str) -> bool {
    let id = name.strip_prefix('.').and_then(|own| own.rsplit_once('-'));
    id.is_some_and(|(_, id)| id.len() == 32 && uuid::Uuid::parse_str(id).is_ok())
}

/// Whether all that the folder `own` holds is in `other` as well, and says the same there. A link to it is not it.
fn is_part_of(own: &Path, other: &Path) -> std::io::Result<bool> {
    for entry in std::fs::read_dir(own)? {
        let entry = entry?;
        let (here, there, kind) = (
            entry.path(),
            other.join(entry.file_name()),
            entry.file_type()?,
        );
        if !is_there(&there)? {
            return Ok(false);
        }
        let other = std::fs::symlink_metadata(&there)?.file_type();
        let same = if kind.is_symlink() {
            other.is_symlink() && std::fs::read_link(&here)? == std::fs::read_link(&there)?
        } else if kind.is_dir() {
            other.is_dir() && is_part_of(&here, &there)?
        } else {
            other.is_file() && std::fs::read(&here)? == std::fs::read(&there)?
        };
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Copies the folder `from` to `to`, where nothing is: all of it is there at once, or nothing.
fn copied(from: &Path, to: &Path) -> std::io::Result<()> {
    // One of its own, which nobody else writes in: what stood where it goes is never touched.
    let part = named_beside(to);
    let came = copies(from, &part).and_then(|()| match is_there(to)? {
        true => Err(ErrorKind::AlreadyExists.into()),
        false => std::fs::rename(&part, to),
    });
    if came.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    came
}

fn copies(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (own, kind) = (to.join(entry.file_name()), entry.file_type()?);
        // Two that differ by the case of a letter alone are one on some disks: there is no room for both.
        if is_there(&own)? {
            return Err(ErrorKind::AlreadyExists.into());
        }
        if kind.is_symlink() {
            // One that cannot be made again keeps the folder where it is.
            let leads = std::fs::read_link(entry.path())?;
            crate::linking::make_link(&leads, &own, entry.path().is_dir())?;
        } else if kind.is_dir() {
            copies(&entry.path(), &own)?;
        } else {
            std::fs::copy(entry.path(), own)?;
        }
    }
    Ok(())
}

/// Puts `text` where `place` is, whole or not at all.
fn puts(place: &Path, text: &[u8]) -> std::io::Result<()> {
    let folder = place.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(text)?;
    file.persist(place).map_err(|error| error.error)?;
    Ok(())
}

fn unkept(error: std::io::Error) -> String {
    format!("What was there could not be kept: {error}")
}

fn as_lines(steps: &[(u32, Step)]) -> std::io::Result<Vec<u8>> {
    let mut all = Vec::new();
    for step in steps {
        serde_json::to_writer(&mut all, step)?;
        all.push(b'\n');
    }
    Ok(all)
}

impl<'a> Changing<'a> {
    pub fn new(files: &'a Files, environment: &'a str, data: &Path) -> Self {
        let id = uuid::Uuid::new_v4().to_string();
        Self {
            files,
            environment,
            folder: data.join(FOLDER).join(&id),
            id,
            moment: moment(),
            steps: vec![],
            journal: None,
            is_other: false,
            unit: 0,
            together: false,
            taken: 0,
            done: 0,
            left: vec![],
        }
    }

    fn ground(&self) -> &'a Ground {
        &self.files.ground
    }

    fn here(&self, path: &str) -> Result<PathBuf, String> {
        self.ground().here(path).ok_or_else(|| UNKNOWN.into())
    }

    // ── The way back ────────────────────────────────────────────────────

    /// Writes down how the next step is taken back. Without that it is not made.
    fn begins(&mut self, mut step: Step) -> Result<(), String> {
        if let Some((path, _)) = step.goes_to() {
            let way = self.way(&path)?;
            step.lies()
                .into_iter()
                .for_each(|lies| lies.clone_from(&way));
        }
        let own = (self.unit, step);
        let line = as_lines(std::slice::from_ref(&own)).map_err(unkept)?;
        if self.journal.is_none() {
            std::fs::create_dir_all(&self.folder).map_err(unkept)?;
            self.names(CUT_SHORT).map_err(unkept)?;
            let journal = File::options()
                .append(true)
                .create(true)
                .open(self.folder.join(STEPS));
            self.journal = Some(journal.map_err(unkept)?);
        }
        let journal = self.journal.as_mut().expect("it was opened");
        journal.write_all(&line).map_err(unkept)?;
        self.steps.push(own);
        Ok(())
    }

    fn names(&self, says: &str) -> std::io::Result<()> {
        let head = Head {
            version: VERSION,
            environment: self.environment.to_owned(),
            at: super::look::now(),
            moment: self.moment,
            says: says.to_owned(),
        };
        puts(&self.folder.join(HEAD), &serde_json::to_vec(&head)?)
    }

    /// Makes a step, whose way back is written down before.
    fn step<T>(
        &mut self,
        step: Step,
        make: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        self.begins(step)?;
        let came = make();
        if came.is_err() {
            self.misses();
        }
        came
    }

    /// The step that was begun last was not made.
    fn misses(&mut self) {
        self.steps.pop();
        self.is_other = true;
    }

    /// Takes back the steps made since there were `count`. One that cannot be is kept, and told of.
    fn goes_back_to(&mut self, count: usize) {
        let mut kept = Vec::new();
        let folder = self.folder.clone();
        for (unit, step) in self.steps.split_off(count).into_iter().rev() {
            if let Err(left) = self.goes_back(&step, &folder) {
                self.left.push(left);
                kept.push((unit, step));
            }
        }
        kept.reverse();
        self.steps.extend(kept);
        self.is_other = true;
    }

    /// Makes what `work` does of the file at `path`, or nothing of it.
    fn each(&mut self, path: &str, work: impl FnOnce(&mut Self) -> Result<(), String>) {
        let steps = self.steps.len();
        if !self.together {
            self.unit += 1;
        }
        match work(self) {
            Ok(()) => self.done += 1,
            Err(why) => {
                self.goes_back_to(steps);
                self.left.push(Left {
                    path: path.to_owned(),
                    why,
                });
            }
        }
    }

    /// Makes all that `work` does, up to the first of it that fails: then nothing of it.
    pub fn whole(&mut self, work: impl FnOnce(&mut Self)) -> bool {
        let (steps, done, left) = (self.steps.len(), self.done, self.left.len());
        self.unit += 1;
        self.together = true;
        work(self);
        self.together = false;
        let came = self.left.len() == left;
        if !came {
            self.goes_back_to(steps);
            self.done = done;
        }
        came
    }

    /// Whether anything was left as it is by now.
    pub fn has_left(&self) -> bool {
        !self.left.is_empty()
    }

    /// Ends it: what was done is kept to be taken back, by what `says` tells of it.
    pub fn ends(mut self, says: impl FnOnce(usize) -> String) -> Done {
        self.journal = None;
        let mut done = Done {
            done: self.done,
            undo: None,
            version: None,
            left: std::mem::take(&mut self.left),
        };
        if self.steps.is_empty() {
            let _ = std::fs::remove_dir_all(&self.folder);
            return done;
        }
        // What was not made says so by itself as it is taken back, should this fail.
        if self.is_other {
            let lines = as_lines(&self.steps);
            let _ = lines.and_then(|lines| puts(&self.folder.join(STEPS), &lines));
        }
        let _ = self.names(&says(self.done));
        done.undo = Some(self.id);
        done
    }

    // ── Which files may change ──────────────────────────────────────────

    /// The file at `path` as the last look found it, where it is its user's to change.
    fn known(&self, path: &str) -> Result<&'a found::File, String> {
        let own = self.files.found.files.iter().find(|file| file.path == path);
        let own = own.ok_or(UNKNOWN)?;
        match own.of == found::Of::Yours {
            true => Ok(own),
            false => Err(NOT_YOURS.into()),
        }
    }

    /// What a file of the user's holds, one that says nothing yet too. None for one the look did not find.
    fn kind(&self, path: &str) -> Result<Option<Kind>, String> {
        let found = &self.files.found;
        let mut all = found.files.iter().chain(&found.empty);
        match all.find(|file| file.path == path) {
            Some(own) if own.of != found::Of::Yours => Err(NOT_YOURS.into()),
            own => Ok(own.map(|own| own.kind)),
        }
    }

    /// Where this computer writes the file at `path`, which holds what an agent is told as `kind`. A link
    /// may stand for the folder all of these lie in, and for a file beside them: one that leads anywhere
    /// else is of somebody else, who is not asked here.
    fn lies(&self, path: &str, kind: Kind) -> Result<PathBuf, String> {
        let place = self.here(path)?;
        let up = |path: &'_ str| path.rsplit_once('/').map(|(up, _)| up.len());
        let projects = self.files.found.projects.iter();
        let projects = projects.map(|own| own.path.as_str());
        let roots = self.files.roots.iter().map(|own| own.path.as_str());
        // The project it lies in, or the folder of its agent.
        let around = projects.chain(roots);
        let mut folders: Vec<&str> = around
            .filter(|own| super::uses::within(path, own).is_some())
            .collect();
        folders.extend(match kind {
            Kind::Memory | Kind::List => Some(crate::memories::folder_of(path).ok_or(UNKNOWN)?),
            Kind::Rule => {
                let at = path.rfind("/rules/").ok_or(UNKNOWN)?;
                Some(&path[..at + "/rules".len()])
            }
            Kind::Skill => {
                let own = &path[..up(path).ok_or(UNKNOWN)?];
                Some(&own[..up(own).ok_or(UNKNOWN)?])
            }
            // Those of a folder further down in a project are the project's, and only while that folder is.
            Kind::Instructions => {
                let own = &path[..up(path).ok_or(UNKNOWN)?];
                (folders.is_empty() || own.ends_with("/.claude")).then_some(own)
            }
        });
        // What stands below one of these is called otherwise where it lies, and may have come there since.
        folders.retain(|folder| !self.has_link_below(folder, path));
        let mut real = folders
            .iter()
            .filter_map(|folder| texts::real(&self.ground().here(folder)?));
        match real.any(|folder| texts::stays(&place, &folder)) {
            true => Ok(place),
            false => Err(LINK.into()),
        }
    }

    /// Whether a folder on the way from `folder` down to the file at `path` is a link.
    fn has_link_below(&self, folder: &str, path: &str) -> bool {
        let mut own = path;
        while let Some((up, _)) = own.rsplit_once('/') {
            if up.len() <= folder.len() {
                return false;
            }
            if self.ground().is_link(up) {
                return true;
            }
            own = up;
        }
        false
    }

    /// Where the file at `path` really lies, by the links on the way to it.
    fn way(&self, path: &str) -> Result<String, String> {
        let mut own = real(&self.here(path)?).to_string_lossy().into_owned();
        // Those of a distribution are followed by nobody here.
        let mut up = path;
        while let Some((above, _)) = up.rsplit_once('/').filter(|(own, _)| own.contains('/')) {
            if self.ground().is_link(above) {
                own.push('|');
                own.push_str(above);
            }
            up = above;
        }
        // Windows has one folder by whichever letters, which may be others where it is there again.
        Ok(
            match cfg!(windows) && !own.to_lowercase().contains("\\wsl") {
                true => own.to_lowercase(),
                false => own,
            },
        )
    }

    /// Fails for a file or a folder that is itself a link: what is written would go to another file than its
    /// reader sees named, with it only the link would go, and what comes back would be none.
    fn is_itself(&self, path: &str) -> Result<(), String> {
        match self.ground().is_link(path) {
            true => Err(LINK.into()),
            false => Ok(()),
        }
    }

    /// Whether a folder can hold what is to come back to `path`: another file may lie by now where one of those
    /// on the way was.
    fn has_room(&self, path: &str) -> Result<(), String> {
        let place = self.here(path)?;
        let mut above = place.ancestors().skip(1);
        match above.find(|up| up.exists()).is_none_or(Path::is_dir) {
            true => Ok(()),
            false => Err(IN_THE_WAY.into()),
        }
    }

    /// What a file says now, none where there is none. One that is there and cannot be read is an error:
    /// it would pass for one that is gone.
    pub fn text(&self, path: &str) -> Result<Option<String>, String> {
        let place = self.here(path)?;
        match std::fs::read(&place) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| UNREAD.into()),
            Err(error) => match error.kind() {
                ErrorKind::NotFound | ErrorKind::NotADirectory => Ok(None),
                _ => Err(UNREAD.into()),
            },
        }
    }

    // ── Steps ───────────────────────────────────────────────────────────

    /// Has a file that is there say `text`.
    fn writes(&mut self, path: &str, place: &Path, was: &str, text: &str) -> Result<(), String> {
        let place = real(place);
        let step = Step::Wrote {
            path: path.to_owned(),
            lies: String::new(),
            was: Some(texts::unchanged(&place, was)?),
            now: texts::version(text),
        };
        self.step(step, || texts::write(&place, text, was))
    }

    /// Makes a file that is not there yet, with the folders it lies in.
    fn makes(&mut self, path: &str, kind: Kind, text: &str) -> Result<(), String> {
        let place = self.lies(path, kind)?;
        if place.exists() {
            return Err(THERE.into());
        }
        let step = Step::Wrote {
            path: path.to_owned(),
            lies: String::new(),
            was: None,
            now: texts::version(text),
        };
        self.step(step, || made(&place, text))
    }

    /// Deletes a file.
    fn erases(&mut self, path: &str, place: &Path, was: &str) -> Result<String, String> {
        let text = texts::unchanged(place, was)?;
        let step = Step::Deleted {
            path: path.to_owned(),
            lies: String::new(),
            text,
        };
        self.step(step, || texts::delete(place, was))
    }

    /// Takes a memory off the list beside it, and answers the lines that named it.
    fn unlists(&mut self, path: &str) -> Result<Vec<Listed>, String> {
        let Some((list, name)) = listed(path) else {
            return Ok(vec![]);
        };
        self.is_itself(&list)?;
        let place = self.lies(&list, Kind::List)?;
        // Whoever writes the list in that moment is waited for, and what it says then is written down anew:
        // the steps before that were not made, and take back nothing.
        texts::take_off_with(&place, &name, &mut |own| {
            self.begins(Step::Unlisted {
                path: list.clone(),
                lies: String::new(),
                name: name.clone(),
                lines: own.lines.to_vec(),
                was: own.was.to_owned(),
                now: texts::version(own.now),
            })
        })
    }

    /// Names the memory `name` with `line` at the end of a list, which is made where there is none. Answers
    /// whether it did: a list that names it by now stays as it is.
    fn lists(&mut self, list: &str, name: &str, line: &str) -> Result<bool, String> {
        self.is_itself(list)?;
        let place = self.lies(list, Kind::List)?;
        let lines = [line.to_owned()];
        // Whoever else writes it is written after.
        for _ in 0..8 {
            let known = self.text(list)?;
            let text = known.as_deref().unwrap_or_default();
            if texts::names(text, name) {
                return Ok(false);
            }
            let new = with_line(text, line);
            let step = Step::Listed {
                path: list.to_owned(),
                lies: String::new(),
                lines: lines.to_vec(),
                was: known.clone(),
                now: texts::version(&new),
            };
            let came = self.step(step, || match &known {
                Some(text) => texts::write(&place, &new, &texts::version(text)),
                None => made(&place, &new),
            });
            match came {
                Err(error) if error == texts::CHANGED || error == THERE => {}
                came => return came.map(|()| true),
            }
        }
        Err(CHANGED.into())
    }

    /// Takes a folder out of its place, to where this change keeps it.
    fn takes(&mut self, folder: &str) -> Result<(), String> {
        self.is_itself(folder)?;
        let here = self.here(folder)?;
        let at = self.taken.to_string();
        self.taken += 1;
        let (kept, aside) = (self.folder.join(&at), named_beside(&here));
        let named = aside.file_name().unwrap_or_default();
        let step = Step::Took {
            path: folder.to_owned(),
            lies: String::new(),
            at,
            aside: named.to_string_lossy().into_owned(),
        };
        self.begins(step)?;
        let came = takes(&here, &kept, &aside);
        // One that could not come back still stands aside, and is brought back as what was made is.
        if came.is_err() && matches!(is_there(&aside), Ok(false)) {
            self.misses();
        }
        came.map_err(|error| format!("It could not be deleted: {error}"))
    }

    /// Changes the settings at `path` by what `change` makes of their text, with the step that tells it:
    /// none where nothing is to change.
    fn sets(
        &mut self,
        path: &str,
        change: &dyn Fn(&str) -> Result<Resettled, String>,
    ) -> Result<(), String> {
        let place = real(&self.here(path)?);
        for _ in 0..8 {
            let text = match std::fs::read(&place) {
                Ok(bytes) => Some(String::from_utf8(bytes).map_err(|_| SETTINGS)?),
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Err(_) => return Err(SETTINGS.into()),
            };
            let own = text.as_deref().unwrap_or_default();
            let Some((new, mut step)) = change(own)? else {
                return Ok(());
            };
            let lies = place.to_string_lossy().into_owned();
            step.lies()
                .into_iter()
                .for_each(|own| own.clone_from(&lies));
            let came = self.step(step, || match &text {
                Some(text) => texts::write(&place, &new, &texts::version(text)),
                None => made(&place, &new),
            });
            match came {
                Err(error) if error == texts::CHANGED || error == THERE => {}
                came => return came,
            }
        }
        Err(CHANGED.into())
    }

    // ── What a window or an agent asks for ──────────────────────────────

    /// Has a file say `text`.
    pub fn write(&mut self, at: &At, text: &str) {
        self.each(&at.path, |own| {
            let kind = own.kind(&at.path)?.ok_or(UNKNOWN)?;
            own.is_itself(&at.path)?;
            let place = own.lies(&at.path, kind)?;
            own.writes(&at.path, &place, &at.was, text)
        });
    }

    /// Has a file say what a proposal has it say: `was` is what it said then, none for a new one.
    pub fn takes_on(&mut self, path: &str, was: Option<&str>, text: &str) {
        self.each(path, |own| {
            // One that came with a change right before this one is found by no look yet.
            let kind = own.kind(path)?.or_else(|| kind_of(path));
            let kind = kind.ok_or("Its place says nothing to an agent.")?;
            let Some(was) = was else {
                return own.makes(path, kind, text);
            };
            own.is_itself(path)?;
            let place = own.lies(path, kind)?;
            own.writes(path, &place, &texts::version(was), text)
        });
    }

    /// Gives a new memory that says `text` a line in its folder's list, unless that names it by now.
    pub fn is_new(&mut self, path: &str, text: &str) {
        self.each(path, |own| {
            let Some((list, name)) = listed(path) else {
                return Ok(());
            };
            let told = Told::of(text, Kind::Memory, Agent::Claude);
            let line = line_for(&name, Some(&told));
            own.lists(&list, &name, &line).map(drop)
        });
    }

    fn deletes(&mut self, at: &At) -> Result<(), String> {
        let own = self.known(&at.path)?;
        // The list itself says where the others are.
        if own.kind == Kind::List {
            return Err(NOT_YOURS.into());
        }
        self.is_itself(&at.path)?;
        let place = self.lies(&at.path, own.kind)?;
        if own.kind == Kind::Skill {
            let folder = at.path.rsplit_once('/').map_or("", |(folder, _)| folder);
            texts::unchanged(&place, &at.was)?;
            // Its reader said yes to all it held as they were asked, and to no more.
            let holds = self.ground().afresh().holds(folder);
            let (_, holds) = holds.ok_or(UNREAD)?;
            if at.holds.as_ref() != Some(&holds) {
                return Err(CHANGED.into());
            }
            return self.takes(folder);
        }
        self.erases(&at.path, &place, &at.was)?;
        if own.kind == Kind::Memory {
            self.unlists(&at.path)?;
        }
        Ok(())
    }

    pub fn delete(&mut self, files: &[At]) {
        for at in files {
            self.each(&at.path, |own| own.deletes(at));
        }
    }

    /// Lets go of the memories of projects that are gone, those the last look found so and that still are,
    /// as their reader saw them: what lay on a disk that was away is back with it.
    pub fn drop_left(&mut self, folders: &[At]) {
        let ground = self.ground().afresh();
        for at in folders {
            self.each(&at.path, |own| {
                let left = &own.files.found.left;
                let left = left.iter().find(|left| left.path == at.path);
                let left = left.ok_or(UNKNOWN)?;
                // What the folder above it leads to elsewhere is another project's.
                own.is_itself(at.path.rsplit_once('/').map_or("", |(up, _)| up))?;
                let (_, holds) = ground.holds(&at.path).ok_or(UNREAD)?;
                let same = holds == at.was;
                match same && found::is_left(&ground, left) {
                    true => own.takes(&at.path),
                    false => Err(CHANGED.into()),
                }
            });
        }
    }

    fn moves(&mut self, at: &At, project: &str) -> Result<(), String> {
        let own = self.known(&at.path)?;
        if own.kind != Kind::Memory || own.agent != Agent::Claude || own.project.is_none() {
            return Err("Only memories have a project to move to.".into());
        }
        let folder = self.files.memory_folder(project, own.account.as_ref());
        let folder = folder.ok_or(UNKNOWN)?;
        let (_, name) = listed(&at.path).ok_or(UNKNOWN)?;
        self.is_itself(&at.path)?;
        let place = self.lies(&at.path, own.kind)?;
        let text = texts::unchanged(&place, &at.was)?;
        // It is there before it is gone here, and all of it goes back where any of it fails.
        self.makes(&format!("{folder}/{name}"), Kind::Memory, &text)?;
        self.erases(&at.path, &place, &at.was)?;
        let lines = self.unlists(&at.path)?;
        // What said it in one list says it in the other.
        let line = lines.iter().find(|own| own.now.is_none());
        let line = line.map(|own| own.was.trim_end().to_owned());
        let told = self.files.told.get(&at.path);
        let line = line.unwrap_or_else(|| line_for(&name, told));
        self.lists(&format!("{folder}/MEMORY.md"), &name, &line)
            .map(drop)
    }

    pub fn move_to(&mut self, files: &[At], project: &str) -> Result<(), String> {
        let mut projects = self.files.found.projects.iter();
        if !projects.any(|own| own.path == project && own.there) {
            return Err(UNKNOWN.into());
        }
        for at in files {
            self.each(&at.path, |own| own.moves(at, project));
        }
        Ok(())
    }

    /// Names memories in the list of their folder, which leads to them by no way.
    pub fn list(&mut self, files: &[At]) {
        for at in files {
            self.each(&at.path, |own| {
                let file = own.known(&at.path)?;
                if (file.kind, file.agent) != (Kind::Memory, Agent::Claude) {
                    return Err("Its agent keeps the list of these.".into());
                }
                let (list, name) = listed(&at.path).ok_or(UNKNOWN)?;
                let text = texts::unchanged(&own.lies(&at.path, file.kind)?, &at.was)?;
                let told = Told::of(&text, file.kind, file.agent);
                match own.lists(&list, &name, &line_for(&name, Some(&told)))? {
                    true => Ok(()),
                    false => Err("It is in the list by now.".into()),
                }
            });
        }
    }

    /// Takes the links to nothing out of memories, whose words stay.
    pub fn mend(&mut self, files: &[At]) {
        for at in files {
            self.each(&at.path, |own| {
                let file = own.known(&at.path)?;
                let told = own.files.told.get(&at.path).ok_or(UNKNOWN)?;
                let ways = own.files.ways(&at.path).ok_or(UNKNOWN)?;
                let dead: Vec<String> = dead(told, &at.path, &ways).into_iter().cloned().collect();
                own.is_itself(&at.path)?;
                let place = own.lies(&at.path, file.kind)?;
                let text = texts::unchanged(&place, &at.was)?;
                let mended = without(&text, &dead, file.kind == Kind::List);
                match mended == text {
                    true => Ok(()),
                    false => own.writes(&at.path, &place, &at.was, &mended),
                }
            });
        }
    }

    /// The settings of Claude Code that the files of an account go by.
    fn settings(&self, account: Option<&String>) -> Result<String, String> {
        let mut roots = self.files.roots.iter();
        let own =
            roots.find(|root| root.agent == Agent::Claude && root.account.as_ref() == account);
        Ok(format!("{}/settings.json", own.ok_or(SETTINGS)?.path))
    }

    /// The skills of an account by their files, with what each calls itself and what its folder is called, which some
    /// have it by in the settings.
    fn skills_of<'s>(
        &'s self,
        account: Option<&'s String>,
    ) -> impl Iterator<Item = (&'s String, String, String)> + 's {
        let files = self.files.found.files.iter().filter(move |file| {
            let own = (file.kind, file.agent) == (Kind::Skill, Agent::Claude);
            own && file.account.as_ref() == account
        });
        files.filter_map(|file| {
            let key = |name: &str| super::keys::skill(&switches::Skill::named(&file.of, name));
            let told = self.files.told.get(&file.path)?;
            let folder = file.path.rsplit('/').nth(1)?;
            let name = super::overview::name(file, told);
            Some((&file.path, key(&name), key(folder)))
        })
    }

    /// The skills of an account that one of `names` means in its settings: those that call themselves so, or whose folder
    /// is called so where none does.
    fn called<'n>(
        &self,
        names: impl Iterator<Item = &'n String>,
        account: Option<&String>,
    ) -> Vec<String> {
        let all: Vec<(&String, String, String)> = self.skills_of(account).collect();
        let meant = names.flat_map(|name| {
            let key = super::keys::skill(name);
            let is_one = all.iter().any(|(_, own, _)| *own == key);
            let own = all.iter().filter(move |(_, name, folder)| match is_one {
                true => *name == key,
                false => *folder == key,
            });
            own.map(|(path, _, _)| (*path).clone())
        });
        meant.collect()
    }

    /// Whether a skill that is called `name` and lies in `folder` would come switched, as another so called was: by its
    /// folder where no other calls itself that.
    pub fn is_switched(&self, name: &str, folder: &str) -> Result<bool, String> {
        let text = self.text(&self.settings(None)?)?.unwrap_or_default();
        let own = switches::entries(&text).ok_or(SETTINGS)?;
        let own = own.iter().filter(|(_, state)| *state != "on");
        let own: Vec<String> = own.map(|(own, _)| super::keys::skill(own)).collect();
        let (name, folder) = (super::keys::skill(name), super::keys::skill(folder));
        let is_other = || self.skills_of(None).any(|(_, own, _)| own == folder);
        Ok(own.contains(&name) || own.contains(&folder) && !is_other())
    }

    /// Has agents begin without these skills, with their names alone, or with all of them again.
    pub fn skills(&mut self, skills: &[switches::Skill], to: Option<Off>) {
        for skill in skills {
            self.each(&skill.name, |own| {
                let path = own.settings(skill.account.as_ref())?;
                // All that are called what the settings have it called, or will: those are switched with it.
                let known = switches::entries(&own.text(&path)?.unwrap_or_default());
                let known = known.into_iter().flatten().map(|(name, _)| name);
                let known = known.filter(|name| skill.is_called(name));
                let names: Vec<String> = known.chain([skill.name.clone()]).collect();
                let mut of = own.called(names.iter(), skill.account.as_ref());
                of.push(skill.path.clone());
                own.sets(&path, &|text| {
                    let known = switches::entries(text).ok_or(SETTINGS)?;
                    let was = known.iter().filter(|(name, _)| skill.is_called(name));
                    let was: Vec<Entry> = was
                        .map(|(name, value)| (name.clone(), Some(value.clone())))
                        .collect();
                    let mut now: Vec<Entry> =
                        was.iter().map(|(name, _)| (name.clone(), None)).collect();
                    let mut before = was.clone();
                    if let Some(to) = to {
                        let state = Some(Value::from(to.word()));
                        match now.iter_mut().find(|(name, _)| *name == skill.name) {
                            Some((_, value)) => *value = state,
                            None => {
                                before.push((skill.name.clone(), None));
                                now.push((skill.name.clone(), state));
                            }
                        }
                    }
                    if before == now {
                        return Ok(None);
                    }
                    let text = switches::with_entries(text, &now).ok_or(SETTINGS)?;
                    let step = Step::Skills {
                        path: path.clone(),
                        lies: String::new(),
                        account: skill.account.clone(),
                        of: of.clone(),
                        was: before,
                        now,
                    };
                    Ok(Some((text, step)))
                })
            });
        }
    }

    /// Has Claude Code leave these rules and instructions out, or take them again.
    pub fn leave_out(&mut self, paths: &[String], out: bool) {
        for path in paths {
            self.each(path, |own| {
                let found = &own.files.found;
                let file = found.files.iter().find(|file| file.path == *path);
                let file = file.ok_or(UNKNOWN)?;
                let settings = own.settings(file.account.as_ref())?;
                let names = own.files.names(file);
                let files = own.files;
                own.sets(&settings, &|text| {
                    let known = switches::patterns_of(text).ok_or(SETTINGS)?;
                    let (mut added, mut gone) = (Vec::new(), Vec::new());
                    // Each place it is loaded from.
                    let places = names.folders.iter();
                    let places = places.map(|folder| format!("{folder}/{}", names.within));
                    let places: Vec<String> = places.chain([path.clone()]).collect();
                    if out {
                        let all = switches::patterns(path, &names).into_iter();
                        added.extend(all.filter(|own| !known.contains(own)));
                        // A name with the signs of a pattern may mean the file of another project as well.
                        let signs = added.iter().filter(|own| switches::has_signs(own));
                        let signs: Vec<String> = signs.cloned().collect();
                        if let Some(other) = files.takes_along(path, &signs) {
                            return Err(format!("{other} would be left out with it."));
                        }
                    } else {
                        let own = known
                            .iter()
                            .filter(|own| switches::is_of(own, path, &names));
                        gone.extend(own.cloned());
                        let rest: Vec<String> = known
                            .iter()
                            .filter(|own| !gone.contains(own))
                            .cloned()
                            .collect();
                        // One its user wrote for more than this file is theirs to change.
                        let mut others = places.iter();
                        if let Some(other) = others.find_map(|own| switches::leaves_out(&rest, own))
                        {
                            return Err(format!(
                                "Left out by \u{201c}{other}\u{201d} in the settings."
                            ));
                        }
                    }
                    if added.is_empty() && gone.is_empty() {
                        return Ok(None);
                    }
                    let now = known.iter().filter(|own| !gone.contains(own)).chain(&added);
                    let now: Vec<String> = now.cloned().collect();
                    let text = switches::with_patterns(text, &now).ok_or(SETTINGS)?;
                    let step = Step::Excludes {
                        path: settings.clone(),
                        lies: String::new(),
                        of: path.clone(),
                        project: file.project.map(|at| found.projects[at].path.clone()),
                        within: names.within.clone(),
                        added,
                        gone,
                    };
                    Ok(Some((text, step)))
                })
            });
        }
    }

    /// Writes down how a skill was that Codex is to switch by itself.
    pub fn codex(&mut self, path: &str, to: bool) {
        self.each(path, |own| {
            let account = own.account_of(path)?;
            let on = own
                .files
                .has_codex(path, account.as_ref())
                .ok_or(SETTINGS)?;
            // One that is so already is nothing it does.
            if on == to {
                return Ok(());
            }
            own.begins(Step::Codex {
                path: path.to_owned(),
                on,
            })
        });
    }

    fn account_of(&self, path: &str) -> Result<Option<String>, String> {
        let mut files = self.files.found.files.iter();
        let own = files.find(|file| file.path == path).ok_or(UNKNOWN)?;
        Ok(own.account.clone())
    }

    /// Leaves what was written down to be gone on with (`goes_on`) once what comes between was done: by its id,
    /// the skills Codex is to switch, and those it is not to and why.
    pub fn pauses(self) -> Paused {
        let codex = self.steps.iter().filter_map(|(_, step)| match step {
            Step::Codex { path, on } => Some((path.clone(), !on)),
            _ => None,
        });
        Paused {
            codex: codex.collect(),
            id: (!self.steps.is_empty()).then_some(self.id),
            steps: self.steps,
            left: self.left,
        }
    }

    /// Goes on with a change that paused, of whose skills Codex switched `made`.
    pub fn goes_on(
        files: &'a Files,
        environment: &'a str,
        data: &Path,
        paused: Paused,
        made: &[String],
    ) -> Self {
        let mut own = Self::new(files, environment, data);
        own.left = paused.left;
        let Some(id) = paused.id else {
            return own;
        };
        own.folder = data.join(FOLDER).join(&id);
        own.id = id;
        let is_made = |step: &Step| matches!(step, Step::Codex { path, .. } if made.contains(path));
        own.steps = paused.steps;
        own.steps.retain(|(_, step)| is_made(step));
        own.unit = own.steps.iter().map(|(unit, _)| *unit).max().unwrap_or(0);
        let journal = File::options().append(true).open(own.folder.join(STEPS));
        (own.journal, own.is_other) = (journal.ok(), true);
        own
    }
}

/// A change that waits for what Codex does itself.
#[derive(Debug, Default)]
pub struct Paused {
    id: Option<String>,
    steps: Vec<(u32, Step)>,
    /// The skills it is to switch, each to what.
    pub codex: Vec<(String, bool)>,
    left: Vec<Left>,
}

impl Paused {
    /// Those it is not to switch, and why.
    pub fn left(&self) -> &[Left] {
        &self.left
    }
}

/// Lets go of a change that paused, of which nothing was made.
pub fn forgets(data: &Path, paused: &Paused) {
    if let Some(id) = &paused.id {
        let _ = std::fs::remove_dir_all(data.join(FOLDER).join(id));
    }
}

/// Puts a new file at `place`, where none is.
fn made(place: &Path, text: &str) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("It could not be made: {error}");
    if let Some(folder) = place.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    let made = texts::beside(place, text)?.persist_noclobber(place);
    made.map(drop).map_err(|error| match error.error.kind() {
        ErrorKind::AlreadyExists => THERE.to_owned(),
        _ => failed(error.error),
    })
}

/// The list of the memories beside the one at `path`, and what that calls it.
pub fn listed(path: &str) -> Option<(String, String)> {
    let folder = super::overview::list_folder(path)?;
    let name = path[folder.len() + 1..].to_owned();
    Some((format!("{folder}/MEMORY.md"), name))
}

/// `text` with one line more at its end.
pub fn with_line(text: &str, line: &str) -> String {
    let ends = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // The last line may have no end.
    let is_whole = text.is_empty() || text.ends_with('\n');
    let gap = if is_whole { "" } else { ends };
    format!("{text}{gap}{line}{ends}")
}

/// What becomes of a list as the memories `gone` leave it and `new` come, each by its name: that is done with
/// them by itself.
pub fn relisted(text: &str, gone: &[&str], new: &[(&str, &Told)]) -> String {
    let mut own = text.to_owned();
    for name in gone {
        own = texts::taken_off(&own, name).unwrap_or(own);
    }
    for (name, told) in new {
        if !texts::names(&own, name) {
            own = with_line(&own, &line_for(name, Some(told)));
        }
    }
    own
}

/// The line of a list that leads to a memory: its name, and what it is about in a few words.
fn line_for(name: &str, told: Option<&Told>) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let about = told
        .and_then(|told| told.about.as_deref())
        .unwrap_or_default();
    // Up to where its first thought ends: each line is read at every start.
    let end = about
        .find([';', ':'])
        .or(about.find(". "))
        .unwrap_or(about.len());
    let about = about[..end].trim();
    match about {
        "" => format!("- [{stem}]({name})"),
        about => format!("- [{stem}]({name}) \u{2014} {about}"),
    }
}

/// `text` without its links to what `dead` names. In a list a line that leads nowhere goes whole.
fn without(text: &str, dead: &[String], list: bool) -> String {
    let mut own = text.to_owned();
    for link in dead {
        if list {
            let kept = own.split_inclusive('\n');
            let kept = kept.filter(|line| !texts::leads_alone(line, link));
            own = kept.collect();
        }
        let named = regex::escape(link);
        // `[[name]]` and `[[name|words]]` say their words, and so does `[words](name.md)`.
        let whole = regex::Regex::new(&format!(
            r"\[\[{named}(?:#[^\[\]|\n]*)?(?:\|([^\[\]\n]*))?\]\]"
        ));
        if let Ok(whole) = whole {
            let words = |found: &regex::Captures| {
                found
                    .get(1)
                    .map_or(link.clone(), |words| words.as_str().to_owned())
            };
            own = whole.replace_all(&own, words).into_owned();
        }
        let marked = regex::Regex::new(&format!(r"\[([^\[\]\n]*)\]\(<?{named}(?:#[^()\s]*)?>?\)"));
        if let Ok(marked) = marked {
            own = marked.replace_all(&own, "$1").into_owned();
        }
    }
    own
}

// ── Taking a change back ────────────────────────────────────────────────

/// The changes of an environment that can be taken back, the last first.
pub fn undoable(data: &Path, environment: &str) -> Vec<Undoable> {
    let entries = std::fs::read_dir(data.join(FOLDER));
    let entries = entries.into_iter().flatten().flatten();
    let now = super::look::now();
    let own = entries.filter_map(|entry| {
        let id = entry.file_name().into_string().ok()?;
        let head = head_of(&entry.path())?;
        let is = head.environment == environment && now - head.at <= KEPT;
        let own = Undoable {
            id,
            at: head.at,
            says: head.says,
        };
        is.then_some((head.moment, own))
    });
    let mut own: Vec<(u64, Undoable)> = own.collect();
    own.sort_by_key(|(moment, _)| std::cmp::Reverse(*moment));
    own.into_iter().map(|(_, own)| own).collect()
}

/// When a change begins, in microseconds, and after every other one of this app.
fn moment() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = since.map_or(0, |since| since.as_micros() as u64);
    LAST.fetch_max(now, Ordering::Relaxed);
    LAST.fetch_add(1, Ordering::Relaxed)
}

fn head_of(folder: &Path) -> Option<Head> {
    let text = std::fs::read(folder.join(HEAD)).ok()?;
    let head: Head = serde_json::from_slice(&text).ok()?;
    (head.version == VERSION).then_some(head)
}

/// The steps of a change, but for the last one where the app ended in the middle of writing it down.
fn steps_of(folder: &Path) -> std::io::Result<Vec<(u32, Step)>> {
    let text = std::fs::read(folder.join(STEPS))?;
    let mut lines = text.split(|byte| *byte == b'\n').peekable();
    let mut steps = Vec::new();
    while let Some(line) = lines.next() {
        match serde_json::from_slice(line) {
            Ok(step) => steps.push(step),
            // Each ends its line, so that one without an end is no step yet.
            Err(_) if lines.peek().is_none() => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(steps)
}

/// Lets go of what was kept for changes of more than a month ago in an app's data.
pub fn forget_old(data: &Path) {
    let entries = std::fs::read_dir(data.join(FOLDER));
    for entry in entries.into_iter().flatten().flatten() {
        let is_change = |name: &str| uuid::Uuid::parse_str(name).is_ok();
        let named = entry.file_name().to_str().is_some_and(is_change);
        let head = head_of(&entry.path()).filter(|_| named);
        if head.is_some_and(|head| super::look::now() - head.at > KEPT) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Where a change of this environment is kept, by its id.
fn change_of(data: &Path, environment: &str, id: &str) -> Result<PathBuf, String> {
    let id = uuid::Uuid::parse_str(id).map_err(|_| NO_CHANGE)?;
    let folder = data.join(FOLDER).join(id.to_string());
    let head = head_of(&folder).filter(|head| head.environment == environment);
    head.map(|_| folder).ok_or(NO_CHANGE.into())
}

/// The skills of Codex a change switched, each with whether it was on before.
pub fn codex_of(data: &Path, environment: &str, id: &str) -> Result<Vec<(String, bool)>, String> {
    let steps = steps_of(&change_of(data, environment, id)?).map_err(|_| NO_CHANGE)?;
    let own = steps.into_iter().filter_map(|(_, step)| match step {
        Step::Codex { path, on } => Some((path, on)),
        _ => None,
    });
    Ok(own.collect())
}

/// Takes a change back from its last step, what belongs together whole or not at all: what somebody changed
/// since stays as it is, and so does the rest of that. `codex` are the skills Codex would not switch.
pub fn undo(
    files: &Files,
    environment: &str,
    data: &Path,
    id: &str,
    codex: &[Left],
) -> Result<Done, String> {
    let folder = change_of(data, environment, id)?;
    let mut steps = steps_of(&folder).map_err(|_| NO_CHANGE)?;
    let mut changing = Changing::new(files, environment, data);
    let mut kept: Vec<(u32, Step)> = Vec::new();
    while let Some(&(unit, _)) = steps.last() {
        let from = steps.iter().rposition(|(own, _)| *own != unit);
        let mut own = steps.split_off(from.map_or(0, |at| at + 1));
        // What is gone comes back before anything else does: a list that named it again would lead nowhere where it
        // cannot.
        own.sort_by_key(|(_, step)| matches!(step, Step::Deleted { .. } | Step::Took { .. }));
        if let Err(left) = changing.stands(&own, &folder, codex) {
            changing.left.push(left);
            kept.splice(0..0, own);
            continue;
        }
        changing.done += 1;
        while let Some((_, step)) = own.last() {
            if let Err(left) = changing.goes_back(step, &folder) {
                // Somebody was quicker: it and what was done before it stay to be asked for again.
                changing.left.push(left);
                changing.done -= 1;
                break;
            }
            own.pop();
        }
        kept.splice(0..0, own);
    }
    match kept.is_empty() {
        true => drop(std::fs::remove_dir_all(&folder)),
        false => {
            // As it was, where this fails: what is taken back already is so once more.
            let _ = as_lines(&kept).and_then(|lines| puts(&folder.join(STEPS), &lines));
        }
    }
    Ok(Done {
        done: changing.done,
        left: changing.left,
        ..Done::default()
    })
}

impl Changing<'_> {
    /// Whether these steps can all be taken back, by what is there now and would be after each.
    fn stands(&self, steps: &[(u32, Step)], folder: &Path, codex: &[Left]) -> Result<(), Left> {
        // What a file would say by then, none for one that would not be there.
        let mut then: HashMap<String, Option<String>> = HashMap::new();
        let fails = |path: &str, why: &str| Left {
            path: path.to_owned(),
            why: why.to_owned(),
        };
        for (_, step) in steps.iter().rev() {
            let text = |path: &String, then: &HashMap<String, Option<String>>| match then.get(path)
            {
                Some(text) => Ok(text.clone()),
                None => self.text(path).map_err(|why| fails(path, &why)),
            };
            // Where it goes back to may be a link to another's by now, or nowhere.
            if let Some((path, kind)) = step.goes_to() {
                let own = self.is_itself(&path).and_then(|()| self.lies(&path, kind));
                let own = own.and_then(|_| self.has_room(&path));
                let way = own.and_then(|()| self.way(&path));
                let way = way.map_err(|why| fails(&path, &why))?;
                if step.clone().lies().is_some_and(|lies| *lies != way) {
                    return Err(fails(&path, ELSEWHERE));
                }
            }
            match step {
                Step::Unlisted { path, .. } | Step::Listed { path, .. } => {
                    let own = step.unlisted(text(path, &then)?);
                    then.insert(path.clone(), own);
                }
                Step::Wrote { path, was, now, .. } => {
                    let text = text(path, &then)?;
                    let is_now = text.as_deref().map(texts::version).as_ref() == Some(now);
                    if !is_now && text != *was {
                        return Err(fails(path, CHANGED));
                    }
                    then.insert(path.clone(), was.clone());
                }
                Step::Deleted {
                    path, text: was, ..
                } => {
                    if text(path, &then)?.is_some_and(|text| text != *was) {
                        return Err(fails(path, THERE));
                    }
                    then.insert(path.clone(), Some(was.clone()));
                }
                Step::Took {
                    path, at, aside, ..
                } => {
                    let memories = matches!(step.goes_to(), Some((_, Kind::List)));
                    if let Some((up, _)) = path.rsplit_once('/').filter(|_| memories) {
                        // What the folder around them leads to by now is another project's.
                        self.is_itself(up).map_err(|why| fails(path, &why))?;
                    }
                    let own = self.taken_to(path, at, aside, folder);
                    own.map_err(|why| fails(path, &why))?;
                }
                Step::Skills {
                    path,
                    lies,
                    account,
                    of,
                    was,
                    now,
                } => {
                    self.set_at(path, lies).map_err(|why| fails(path, &why))?;
                    let own = self.text(path).map_err(|why| fails(path, &why))?;
                    let own = switches::entries(&own.unwrap_or_default());
                    let own = own.ok_or_else(|| fails(path, SETTINGS))?;
                    let stands = was.iter().zip(now).all(|((name, was), (_, now))| {
                        let own = own.get(name);
                        own == now.as_ref() || own == was.as_ref()
                    });
                    if !stands {
                        let name = was.first().map_or("", |own| own.0.as_str());
                        return Err(fails(name, CHANGED));
                    }
                    // What a skill was called by may be what another is called since, which it would switch then.
                    let back = was.iter();
                    let back = back.filter(|(name, was)| own.get(name) != was.as_ref());
                    for (name, _) in back {
                        let called = self.called(std::iter::once(name), account.as_ref());
                        if called.iter().any(|path| !of.contains(path)) {
                            return Err(fails(name, CALLED));
                        }
                    }
                }
                Step::Excludes {
                    path,
                    lies,
                    of,
                    project,
                    within,
                    gone,
                    ..
                } => {
                    let own = self.set_at(path, lies);
                    let of = (of.as_str(), project.as_ref(), within.as_str());
                    let own = own.and_then(|_| self.is_alone(of, gone));
                    own.map_err(|why| fails(path, &why))?;
                }
                Step::Codex { path, .. } => {
                    if let Some(left) = codex.iter().find(|left| left.path == *path) {
                        return Err(left.clone());
                    }
                }
            }
        }
        Ok(())
    }

    /// Takes one step back. One that was not made, or is taken back already, stays as it is.
    fn goes_back(&mut self, step: &Step, folder: &Path) -> Result<(), Left> {
        let (path, came) = match step {
            Step::Unlisted { path, .. } | Step::Listed { path, .. } => {
                (path, self.unlist(path, step))
            }
            Step::Wrote { path, was, now, .. } => (path, self.unwrites(path, was.as_deref(), now)),
            Step::Deleted { path, text, .. } => {
                let came = self.text(path).and_then(|own| match own {
                    Some(own) if own == *text => Ok(()),
                    _ => made(&self.here(path)?, text),
                });
                (path, came)
            }
            Step::Took {
                path, at, aside, ..
            } => {
                let own = self.taken_to(path, at, aside, folder);
                let came = own.and_then(|own| match own {
                    Some((from, place)) => {
                        brings(&from, &place).map_err(|error| error.to_string())?;
                        // What would not go of it as it was taken to another disk. What somebody made of that
                        // since is theirs.
                        let aside = place.with_file_name(aside);
                        if matches!(is_part_of(&aside, &place), Ok(true)) {
                            let _ = std::fs::remove_dir_all(aside);
                        }
                        Ok(())
                    }
                    None => Ok(()),
                });
                (path, came)
            }
            Step::Skills {
                path,
                lies,
                was,
                now,
                ..
            } => (
                path,
                self.resets(path, lies, |text| {
                    let own = switches::entries(text).ok_or(SETTINGS)?;
                    let mut back = Vec::new();
                    for ((name, was), (_, now)) in was.iter().zip(now) {
                        match own.get(name) {
                            own if own == was.as_ref() => {}
                            own if own == now.as_ref() => back.push((name.clone(), was.clone())),
                            _ => return Err(CHANGED.into()),
                        }
                    }
                    match back.is_empty() {
                        true => Ok(text.to_owned()),
                        false => switches::with_entries(text, &back).ok_or(SETTINGS.into()),
                    }
                }),
            ),
            Step::Excludes {
                path,
                lies,
                added,
                gone,
                ..
            } => (
                path,
                self.resets(path, lies, |text| {
                    // What others put there since stays.
                    let own = switches::patterns_of(text).ok_or(SETTINGS)?;
                    let mut own: Vec<String> =
                        own.into_iter().filter(|own| !added.contains(own)).collect();
                    let back = gone.iter().filter(|back| !own.contains(back)).cloned();
                    let back: Vec<String> = back.collect();
                    own.extend(back);
                    switches::with_patterns(text, &own).ok_or(SETTINGS.into())
                }),
            ),
            // Codex does that itself, before.
            Step::Codex { path, .. } => (path, Ok(())),
        };
        came.map_err(|why| Left {
            path: path.clone(),
            why,
        })
    }

    /// Where a folder that was taken is now, and where it goes back to. None for one that is there, as it was
    /// never taken or is back already.
    fn taken_to(
        &self,
        path: &str,
        at: &str,
        aside: &str,
        folder: &Path,
    ) -> Result<Option<(PathBuf, PathBuf)>, String> {
        let place = self.here(path)?;
        let (kept, aside) = (folder.join(at), place.with_file_name(aside));
        let there = |place: &Path| is_there(place).map_err(|_| UNREAD.to_owned());
        // What is kept is all of it. Until that is there, all of it stands aside.
        let from = match (there(&kept)?, there(&aside)?) {
            (true, _) => kept,
            (false, true) => aside,
            (false, false) if there(&place)? => return Ok(None),
            (false, false) => return Err(LOST.into()),
        };
        match there(&place)? {
            false => Ok(Some((from, place))),
            // It came back whole once, and what it came from had yet to go.
            true if matches!(is_part_of(&from, &place), Ok(true)) => Ok(None),
            true => Err(THERE.into()),
        }
    }

    /// Where the settings at `path` really lie, which is where they lay as they were changed: `lies`.
    fn set_at(&self, path: &str, lies: &str) -> Result<PathBuf, String> {
        let place = real(&self.here(path)?);
        match place.to_string_lossy() == lies {
            true => Ok(place),
            false => Err(MOVED.into()),
        }
    }

    /// Fails where one of `patterns`, each of which was for the file `of` alone, would leave out another's by now:
    /// also where that file itself is there no more.
    fn is_alone(
        &self,
        (of, project, within): (&str, Option<&String>, &str),
        patterns: &[String],
    ) -> Result<(), String> {
        if let Some(other) = self.files.takes_along(of, patterns) {
            return Err(format!("{other} would be left out with it."));
        }
        let Some(project) = project.filter(|_| !within.is_empty()) else {
            return Ok(());
        };
        // Its user may have written it as Windows does.
        let around = |own: &'_ String| {
            let own = own.replace('\\', "/");
            own.strip_suffix(&format!("/*/{within}")).map(str::to_owned)
        };
        let mut around = patterns.iter().filter_map(around);
        match around.all(|up| self.files.is_alone(&up, within, project)) {
            true => Ok(()),
            false => Err(OTHERS.into()),
        }
    }

    fn unwrites(&self, path: &str, was: Option<&str>, now: &str) -> Result<(), String> {
        let text = self.text(path)?;
        if text.as_deref() == was {
            return Ok(());
        }
        let place = self.here(path)?;
        match was {
            Some(was) => texts::write(&real(&place), was, now),
            None => texts::delete(&place, now).map(drop),
        }
    }

    /// Has a list say again what it said before `step`, whoever writes it meanwhile.
    fn unlist(&self, list: &str, step: &Step) -> Result<(), String> {
        let place = self.lies(list, Kind::List)?;
        for _ in 0..8 {
            let text = self.text(list)?;
            let was = texts::version(text.as_deref().unwrap_or_default());
            let came = match (&text, step.unlisted(text.clone())) {
                (text, new) if *text == new => Ok(()),
                (Some(_), Some(new)) => texts::write(&place, &new, &was),
                (Some(_), None) => texts::delete(&place, &was).map(drop),
                (None, new) => made(&place, &new.unwrap_or_default()),
            };
            match came {
                Err(error) if error == texts::CHANGED || error == THERE => {}
                came => return came,
            }
        }
        Err(CHANGED.into())
    }

    /// Changes the settings at `path` back by what `change` makes of their text.
    fn resets(
        &self,
        path: &str,
        lies: &str,
        change: impl Fn(&str) -> Result<String, String>,
    ) -> Result<(), String> {
        let place = self.set_at(path, lies)?;
        for _ in 0..8 {
            let text = texts::text_of(&place).map_err(|_| SETTINGS)?;
            let own = change(&text)?;
            if own == text {
                return Ok(());
            }
            match texts::write(&place, &own, &texts::version(&text)) {
                Err(error) if error == texts::CHANGED => {}
                came => return came,
            }
        }
        Err(CHANGED.into())
    }
}

/// `text` without one of each of `lines`.
fn without_lines(text: &str, lines: &[String]) -> String {
    let mut gone: Vec<&str> = lines.iter().map(String::as_str).collect();
    let own = text.split_inclusive('\n').filter(|line| {
        let line = line.trim_end_matches(['\r', '\n']);
        let known = gone.iter().position(|own| *own == line);
        known.map(|at| gone.remove(at)).is_none()
    });
    own.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a file in one of its own, and a link to a folder elsewhere.
    fn folder(at: &Path) -> PathBuf {
        let own = at.join("skill");
        std::fs::create_dir_all(own.join("more")).unwrap();
        std::fs::create_dir_all(at.join("elsewhere")).unwrap();
        std::fs::write(own.join("SKILL.md"), "Draw.").unwrap();
        std::fs::write(own.join("more").join("pens.md"), "Pens.").unwrap();
        std::fs::write(at.join("elsewhere").join("theirs.md"), "Theirs.").unwrap();
        crate::linking::make_link(&at.join("elsewhere"), &own.join("link"), true).unwrap();
        own
    }

    fn is_whole(folder: &Path) {
        let text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(
            (text("SKILL.md"), text("more/pens.md")),
            ("Draw.".into(), "Pens.".into())
        );
        assert_eq!(text("link/theirs.md"), "Theirs.");
        let link = std::fs::symlink_metadata(folder.join("link")).unwrap();
        assert!(link.file_type().is_symlink());
    }

    fn count(folder: &Path) -> usize {
        std::fs::read_dir(folder).unwrap().count()
    }

    #[test]
    fn a_folder_on_its_way_is_told_by_its_name() {
        let own = named_beside(Path::new("skills/draw"));
        let own = own.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(is_aside(&own), "{own}");
        for name in [
            ".system",
            "draw",
            ".draw-1",
            "draw-0123456789abcdef0123456789abcdef",
        ] {
            assert!(!is_aside(name), "{name}");
        }
    }

    #[test]
    fn a_list_names_a_memory_however_it_is_written() {
        for text in [
            "- [Build](build.md) how",
            "- [Build](./build.md)",
            "- [Build](<build.md>)",
            "- [Build](build.md#traps)",
            "- [[build]]",
            "- [[build|How]]",
        ] {
            assert!(texts::names(text, "build.md"), "{text}");
            // What it is named by goes with it.
            assert_eq!(relisted(text, &["build.md"], &[]), "", "{text}");
        }
        let other = "- [Builds](builds.md) and rebuild.md";
        assert!(!texts::names(other, "build.md"));
        // What comes and goes by itself.
        let told = Told::of(
            "---\ndescription: How to test\n---\n",
            Kind::Memory,
            Agent::Claude,
        );
        let text = "# Memories\n- [Build](build.md) how\n- [Test](test.md)";
        assert_eq!(
            relisted(
                text,
                &["build.md"],
                &[("test.md", &told), ("new.md", &told)]
            ),
            "# Memories\n- [Test](test.md)\n- [new](new.md) \u{2014} How to test\n"
        );
    }

    #[test]
    fn a_copy_is_there_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let own = folder(dir.path());
        let to = dir.path().join("to");
        std::fs::create_dir(&to).unwrap();
        copied(&own, &to.join("skill")).unwrap();
        is_whole(&to.join("skill"));
        // What somebody put there meanwhile stays, and nothing of the copy beside it.
        std::fs::write(to.join("skill").join("theirs.md"), "Theirs.").unwrap();
        let error = copied(&own, &to.join("skill")).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert!(to.join("skill").join("theirs.md").exists());
        assert_eq!(count(&to), 1);
        is_whole(&own);
    }

    /// `OTHER_DISK` names a folder on another disk than the one of temporary files.
    #[test]
    #[ignore = "needs a folder on another disk"]
    fn a_folder_goes_to_another_disk_and_back() {
        let other = std::env::var_os("OTHER_DISK").expect("OTHER_DISK");
        let (here, there) = (
            tempfile::tempdir().unwrap(),
            tempfile::tempdir_in(other).unwrap(),
        );
        let own = folder(here.path());
        let (kept, aside) = (there.path().join("0"), here.path().join(".skill-aside"));
        let moved = std::fs::rename(&own, &kept).unwrap_err();
        assert_eq!(moved.kind(), ErrorKind::CrossesDevices);
        takes(&own, &kept, &aside).unwrap();
        assert!(!own.exists() && !aside.exists());
        is_whole(&kept);
        brings(&kept, &own).unwrap();
        is_whole(&own);
        assert_eq!(count(there.path()), 0);
        // Where something stands in its way all of it stays where it was.
        std::fs::create_dir(&kept).unwrap();
        assert!(takes(&own, &kept, &aside).is_err());
        is_whole(&own);
        assert!(!aside.exists() && count(&kept) == 0);
        assert!(brings(&kept, &own).is_err());
        is_whole(&own);
    }
}
