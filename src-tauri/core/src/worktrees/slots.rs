//! Worktrees that chats have by turns (docs/decisions/worktrees-by-turns.md), in the projects whose user wants
//! that: a chat takes one that is free, where what was built before is there already, or a new one where none is,
//! and gives it back once it is closed and its work is safe (tending.rs).
//!
//! Such a worktree keeps its folder, `<repository>/<number>`, for as long as it is there, since builds hold the
//! names of the folders they were made in. A chat keeps the one it was given as it began,
//! `<repository>/<words>-<six>`, and that leads to the worktree while the chat has one (names.rs). So nothing
//! that is saved of a chat ever names a folder that is another chat's tomorrow. Once it gave its worktree back,
//! its folder holds what git ignores and is the chat's own (own_files.rs), or is gone.
//!
//! Which chat has which is said by the chats' records alone (`Record::at`), and before git touches anything:
//! whatever ends the app meanwhile, the chat's next reply, or the next look at them all, goes on from there.
use super::{
    aside_by, branches,
    chats::{self, Aside, Record, Removal, Stands},
    clears_asides, comes_back, contents, exists, forget_missing, forget_worktree, git, index,
    is_file, is_in_use, is_left, is_that,
    making::Makings,
    marks,
    names::{self, Names},
    own_files, remove_empty, rename, room,
    seen::{all_of, commit, mark, Seen, LOOKING},
    steps_aside, submodules, text, Place,
};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const VERSION: u32 = 1;
const FOLDER: &str = "worktree-slots";
/// What the user chose about them, in app data.
const SETTING: &str = "worktree-reuse.json";
const UNSAVED: &str = "Cannot save the worktrees' settings.";

/// What the user chose about the worktrees of this computer's chats (Settings → This computer).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Choice {
    /// The projects whose chats have worktrees by turns.
    pub projects: Vec<Project>,
    /// Free ones go, the one unused longest first, while the disk they are on has less free than this many GB.
    pub keep_free: u64,
    /// They go once nobody used them for so many days.
    pub days: u64,
    /// The user looked at what a first clean-up takes, and agreed: from then on finished chats' worktrees go
    /// by themselves.
    pub agreed: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            projects: Vec::new(),
            keep_free: 50,
            days: 3,
            agreed: false,
        }
    }
}

/// A repository in one of this computer's environments, by its own git folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Project {
    pub environment_id: String,
    pub repository: String,
}

impl Choice {
    /// Of the app data folder `data`. One that cannot be read reuses and removes nothing.
    pub fn read(data: &Path) -> Self {
        let bytes = std::fs::read(data.join(SETTING)).ok();
        bytes
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data: &Path) -> Result<(), String> {
        write(&data.join(SETTING), self).map_err(|_| UNSAVED.into())
    }

    /// Whether the chats of `record`'s project have worktrees by turns.
    pub fn reuses(&self, environment_id: &str, place: &Place, repository: &str) -> bool {
        self.projects.iter().any(|own| {
            own.environment_id == environment_id && place.is_same(&own.repository, repository)
        })
    }

    /// Whether a free one goes by itself as its time comes: its user said so as they turned that on for its project,
    /// or as they agreed to a first clean-up. One they mean to keep or to begin a chat in does not.
    pub fn lets_go(&self, slot: &Slot) -> bool {
        let place = slot.place();
        let is_reused = self.reuses(&slot.environment_id, &place, &slot.repository);
        !slot.is_meant() && (self.agreed || is_reused)
    }
}

/// Writes `what` whole or not at all.
pub(super) fn write(file: &Path, what: &impl Serialize) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
    std::io::Write::write_all(&mut temporary, &serde_json::to_vec_pretty(what)?)?;
    temporary.as_file().sync_all()?;
    temporary.persist(file)?;
    Ok(())
}

/// A worktree chats have by turns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Slot {
    version: u32,
    pub environment_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    distribution: Option<String>,
    /// The repository's own git folder.
    pub repository: String,
    pub root: String,
    /// Its mark, which tells it from any other somebody puts there (marks.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<String>,
    /// It is being made or removed, or was as the app ended: what stands there is nobody's work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unfinished: bool,
    /// Its user keeps it as it is, though no chat works in it: none gets it but the one they begin there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// When a chat left it last, in milliseconds since 1970, and the worktree id of that chat.
    #[serde(default)]
    pub since: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// The commit it was at then, which was safe elsewhere: whoever deletes a branch later takes nothing from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tip: Option<String>,
    /// The chat its user begins in it, which has yet to send its first message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

impl Slot {
    pub fn place(&self) -> Place {
        self.distribution.clone().map_or(Place::Here, Place::Wsl)
    }

    /// Whether its user means something with it, though no chat has it: to keep it, or to begin one in it.
    pub fn is_meant(&self) -> bool {
        self.kept || self.next.is_some()
    }

    /// Whether what its user means with it has it stay though it is `asked` to go: a chat they begin in it always does,
    /// and to keep it unless they mean just this one.
    fn stays(&self, asked: Asked<'_>) -> bool {
        self.next.is_some() || asked == Asked::No && self.kept
    }

    /// What it is called: the number that ends its folder.
    pub fn number(&self) -> Option<u32> {
        self.root.rsplit(['/', '\\']).next()?.parse().ok()
    }

    fn is_at(&self, environment_id: &str, place: &Place, root: &str) -> bool {
        self.environment_id == environment_id && place.is_same(&self.root, root)
    }
}

pub(super) fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as u64)
}

/// The worktrees of the app data folder `data`, with the files that record them.
pub(super) fn all(data: &Path) -> Vec<(PathBuf, Slot)> {
    let Ok(entries) = std::fs::read_dir(data.join(FOLDER)) else {
        return Vec::new();
    };
    let files = entries.flatten().map(|entry| entry.path());
    files
        .filter(|file| file.extension().is_some_and(|end| end == "json"))
        .filter_map(|file| told(&file).map(|slot| (file, slot)))
        .collect()
}

/// The one `file` records.
fn told(file: &Path) -> Option<Slot> {
    let slot: Slot = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    (slot.version == VERSION).then_some(slot)
}

/// The one `id` names, with its file.
pub(super) fn read(data: &Path, id: &str) -> Result<(PathBuf, Slot), String> {
    let id = uuid::Uuid::parse_str(id).map_err(|_| "Invalid worktree id")?;
    let file = data.join(FOLDER).join(format!("{id}.json"));
    let mut all = all(data).into_iter();
    // One that is on its way out is as good as gone.
    all.find(|(own, slot)| *own == file && !slot.unfinished)
        .ok_or("This worktree is not there any more.".into())
}

/// Changes what is recorded of the one `id` names.
pub(super) fn change(
    makings: &Makings,
    data: &Path,
    id: &str,
    change: impl FnOnce(&mut Slot),
) -> Result<(), String> {
    makings.alone(|| {
        let (file, mut slot) = read(data, id)?;
        change(&mut slot);
        write(&file, &slot).map_err(|_| UNSAVED.into())
    })
}

/// Why no chat is begun in one that another is to begin in.
const MEANT: &str = "Another new chat begins in it.";

/// Has the chat `chat` begin in the one `id` names, and in no other.
pub(super) fn begins_in(
    makings: &Makings,
    data: &Path,
    id: &str,
    chat: String,
) -> Result<(), String> {
    makings.alone(|| {
        let (file, slot) = read(data, id)?;
        if slot.next.is_some_and(|own| own != chat) {
            return Err(MEANT.into());
        }
        for (own, mut slot) in all(data) {
            let (was, is_it) = (slot.next.as_ref() == Some(&chat), own == file);
            if was != is_it {
                slot.next = is_it.then(|| chat.clone());
                write(&own, &slot).map_err(|_| UNSAVED)?;
            }
        }
        Ok(())
    })
}

/// The chat whose worktree `file` records has one: whichever that is, none waits for it any more.
pub(super) fn waits_no_more(makings: &Makings, file: &Path) {
    let data = file.parent().and_then(Path::parent).unwrap_or(file);
    let waits = |own: &Slot| is_next(own, file);
    if !all(data).iter().any(|(_, own)| waits(own)) {
        return;
    }
    makings.alone(|| {
        for (own, slot) in all(data).into_iter().filter(|(_, slot)| waits(slot)) {
            let _ = write(&own, &Slot { next: None, ..slot });
        }
    });
}

/// Has none wait for a chat that is being written.
pub(super) fn nobody_begins(makings: &Makings, data: &Path) {
    makings.alone(|| {
        for (file, slot) in all(data).into_iter().filter(|(_, own)| own.next.is_some()) {
            let _ = write(&file, &Slot { next: None, ..slot });
        }
    });
}

/// The record of the chat that has the worktree `slot`, among `records`.
pub(super) fn holder<'a>(
    records: &'a [(PathBuf, Record)],
    slot: &Slot,
) -> Option<&'a (PathBuf, Record)> {
    let place = slot.place();
    records.iter().find(|(_, own)| {
        let at = own.at.as_ref();
        at.is_some_and(|at| slot.is_at(&own.environment_id, &place, at))
    })
}

/// Where an open chat works: its folder, and where links lead from there, by the names the app has for its worktrees.
#[derive(Clone, Debug)]
pub(super) struct Works {
    pub folder: String,
    pub lies: Vec<String>,
    /// The worktree it was given, which its forks and the chats its agent started have as well.
    pub worktree: Option<String>,
}

impl Works {
    fn is_in(&self, place: &Place, root: &str) -> bool {
        let mut folders = self.lies.iter().chain([&self.folder]);
        folders.any(|path| place.inside(path, root))
    }
}

/// Where the open chats of an environment work (`tending::open`).
#[derive(Clone, Debug, Default)]
pub(super) struct Open {
    /// As far as that is known.
    pub works: Vec<Works>,
    /// It is known of each.
    pub is_whole: bool,
}

impl Open {
    fn is_any_in(&self, place: &Place, roots: &[&str], but: impl Fn(&Works) -> bool) -> bool {
        let mut others = self.works.iter().filter(|own| !but(own));
        others.any(|own| roots.iter().any(|root| own.is_in(place, root)))
    }
}

/// Tells that as it is at the moment.
pub(super) type Asks = Arc<dyn Fn() -> BoxFuture<'static, Open> + Send + Sync>;

/// Where the worktrees of a place are kept, and what goes on with them.
#[derive(Clone, Copy)]
pub(super) struct Pool<'a> {
    pub makings: &'a Makings,
    /// The folder of the chats' records, in app data.
    pub records: &'a Path,
    pub place: &'a Place,
    /// What keeps the app's worktrees at the place.
    pub base: &'a str,
    /// Where chats work. Where that is not known none is taken, and none goes.
    pub open: &'a Asks,
}

/// What a worktree that is to be taken or removed is found as.
#[derive(Debug, PartialEq)]
enum Found {
    Ready,
    /// Somebody deleted its folder.
    Gone,
    /// Something works in it just now.
    Busy,
    /// It holds something.
    Used,
}

/// For how long a chat looks again, once, where something is at each of the free ones: what looks at a folder for a moment,
/// as a virus scanner does with what was just written, is gone by then, and a new one has nothing built.
pub(super) const MOMENT: Duration = Duration::from_secs(1);

/// Who has a free worktree removed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Asked<'a> {
    /// Its time has come, or its user cleans up: only one that holds nothing goes, and none they keep.
    No,
    /// Its user means this one, and was told what goes with it, if anything (`Held::mark`).
    This(Option<&'a str>),
}

/// What became of that.
#[derive(Debug, PartialEq)]
pub(super) enum Went {
    Yes,
    /// Somebody has it, or its user keeps it.
    Used,
    /// It holds this, of which nobody was told.
    Holds(Held),
}

/// What a free worktree holds that somebody put there since the last chat left it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Held {
    pub files: usize,
    pub commits: u64,
    /// Something is begun there that these do not tell of (`Work::is_begun`), or a chat's folder leads there.
    pub begun: bool,
    /// A submodule was brought there.
    pub submodules: bool,
    /// Git cannot tell.
    pub broken: bool,
    /// What tells it from anything else that lies there later.
    pub mark: String,
}

impl Held {
    /// Of one of which git cannot tell.
    fn unreadable() -> Self {
        Self {
            broken: true,
            ..Self::default()
        }
    }
}

impl Pool<'_> {
    pub fn data(&self) -> &Path {
        self.records.parent().unwrap_or(self.records)
    }

    /// Whether the chat of `record` is to have one of them: as all of its project do, or as its user began it in one of
    /// that project's.
    pub fn is_for(&self, file: &Path, record: &Record) -> bool {
        let choice = Choice::read(self.data());
        choice.reuses(&record.environment_id, self.place, &record.repository) || {
            let slots = all(self.data());
            let mut slots = slots.iter().map(|(_, slot)| slot);
            slots.any(|slot| is_next(slot, file) && self.is_of(slot, record))
        }
    }

    /// Whether it gets one, as it does but where its own folder cannot lead there.
    pub async fn gives(&self, file: &Path, record: &Record) -> bool {
        let within = names::within(&record.root).filter(|_| self.is_for(file, record));
        match within {
            Some(within) => can_lead(self.place, &within).await,
            None => false,
        }
    }

    /// Whether `slot` is one of the project of `record`'s chat.
    fn is_of(&self, slot: &Slot, record: &Record) -> bool {
        slot.environment_id == record.environment_id
            && self.place.is_same(&slot.repository, &record.repository)
    }

    /// Whether an open chat works in one of these worktrees by a folder its user chose by hand, or may.
    fn is_chosen(&self, open: &Open, roots: &[&str]) -> bool {
        !open.is_whole || open.is_any_in(self.place, roots, |_| false)
    }

    /// Where open chats of an environment work just now. Of a reply that began a moment ago it is not known yet, and it takes
    /// no longer to be: but for that of the chat whose own folder is `mine`, which waits for this.
    async fn is_open(&self, environment_id: &str, mine: Option<&str>) -> Open {
        self.makings.knows(environment_id, mine, MOMENT).await;
        (self.open)().await
    }

    /// Has `work` done in a moment in which nobody works in these worktrees, by what is known of all chats just then, nor
    /// comes to one. None where somebody does, or may.
    async fn settles<T>(
        &self,
        environment_id: &str,
        (roots, mine): (&[&str], Option<&str>),
        work: impl FnOnce() -> T,
    ) -> Option<T> {
        let open = self.is_open(environment_id, mine).await;
        match self.is_chosen(&open, roots) {
            true => None,
            false => {
                let whose = (roots, mine);
                self.makings.settles(environment_id, whose, work)
            }
        }
    }

    /// Refuses to have the worktree `file` records go, or the folders of its chat, while a reply works there, or another
    /// chat that is open: any where it goes `by_itself`. Whoever asks for that knows of those that were given that worktree,
    /// but of none whose user chose one of these folders by hand.
    pub async fn is_left_alone(
        &self,
        file: &Path,
        record: &Record,
        by_itself: bool,
    ) -> Result<(), String> {
        let of = &*record.environment_id;
        let roots: Vec<&str> = record
            .folders()
            .map(|own| &**own)
            .chain([record.at()])
            .collect();
        let id = file.file_stem().and_then(|id| id.to_str());
        let open = self.is_open(of, None).await;
        let is_used = match by_itself {
            true => self.is_chosen(&open, &roots),
            // One nobody can place keeps nothing its user means to remove.
            false => {
                let has_it = |other: &Works| id.is_some() && other.worktree.as_deref() == id;
                open.is_any_in(self.place, &roots, has_it)
            }
        };
        if is_used {
            return Err("Another chat works in it.".into());
        }
        let is_free = self.makings.settles(of, (&roots, None), || ());
        is_free.ok_or(chats::REPLIES.into())
    }

    /// The worktrees here that nobody has, for whoever takes or removes one: neither a chat by its record, nor one by
    /// hand, as those that are `open` tell. None are where it is not known of all chats what they have.
    fn nobodys(&self, open: &Open) -> Vec<(PathBuf, Slot)> {
        let Some(records) = chats::whole(self.records) else {
            return Vec::new();
        };
        let mut slots = all(self.data());
        slots.retain(|(_, slot)| {
            slot.place() == *self.place
                && holder(&records, slot).is_none()
                && !self.is_chosen(open, &[&slot.root])
        });
        slots
    }

    /// Whether nobody has the one `slot_file` records, nor takes or removes it now.
    pub async fn is_free(&self, slot_file: &Path) -> bool {
        let Some(slot) = told(slot_file) else {
            return false;
        };
        let open = self.is_open(&slot.environment_id, None).await;
        let claimed = self.makings.claims(|is_claimed| {
            let mut slots = self.nobodys(&open).into_iter();
            let (_, slot) = slots.find(|(file, own)| file == slot_file && !own.unfinished)?;
            let whose = (slot.environment_id, slot.root);
            (!is_claimed(&whose.0, &whose.1)).then_some((whose, ()))
        });
        claimed.is_some()
    }

    /// Those of them the chat of `record` may take, the one that is to be taken first at the front: the one its user
    /// began it in, for a chat that comes back its own from before, then the one unused longest.
    fn free(
        &self,
        file: &Path,
        record: &Record,
        (open, passed): (&Open, &HashSet<PathBuf>),
    ) -> Vec<(PathBuf, Slot)> {
        let mut slots = self.nobodys(open);
        slots.retain(|(of, slot)| {
            self.is_of(slot, record)
                && !slot.unfinished
                && !passed.contains(of)
                && (!slot.is_meant() || is_next(slot, file))
                && names::are_beside(self.place, &slot.root, &record.root)
        });
        let before = |slot: &Slot| {
            let mut before = record.before.iter().rev();
            let before = before.position(|was| self.place.is_same(was, &slot.root));
            before.unwrap_or(usize::MAX)
        };
        slots.sort_by_key(|(_, slot)| {
            (
                !is_next(slot, file),
                before(slot),
                slot.since,
                slot.number(),
            )
        });
        slots
    }

    /// Whether the chat of `record` has one to take, as far as their records tell.
    pub async fn has_free(&self, file: &Path, record: &Record) -> bool {
        let open = (self.open)().await;
        let all = self.free(file, record, (&open, &HashSet::new()));
        !all.is_empty()
    }

    /// Has the chat of `record`, for which nothing is there yet, work in one of them: in one that is free, or
    /// in a new one. In the turn of what `file` records.
    pub async fn take(&self, file: &Path, record: &mut Record) -> Result<(), String> {
        // Those that are none for it, those something is at just now, and those whose disk has no room for what the chat's
        // commit has more than theirs.
        let (mut passed, mut busy, mut tight) = (HashSet::new(), Vec::new(), HashSet::new());
        let (mut has_waited, mut makes_room) = (false, false);
        let mine = record.root.clone();
        let mine = Some(&*mine);
        let open = self.is_open(&record.environment_id, mine).await;
        loop {
            let next = self.makings.claims_for(mine, |is_claimed| {
                let free = self.free(file, record, (&open, &passed)).into_iter();
                let is_busy = |own: &PathBuf| busy.iter().any(|(busy, _)| busy == own);
                let is_left = |own: &PathBuf| !is_busy(own) && !tight.contains(own);
                let mut free = free.filter(|(own, _)| is_left(own));
                let next = free.find(|(_, slot)| !is_claimed(&slot.environment_id, &slot.root))?;
                let whose = (next.1.environment_id.clone(), next.1.root.clone());
                Some((whose, next))
            });
            let Some((_claim, (slot_file, slot))) = next else {
                // Others make room only where none has it as it is: one of these may.
                if !tight.is_empty() {
                    (makes_room, tight) = (true, HashSet::new());
                    continue;
                }
                let has_come = !has_waited && self.lets_go(&mut busy, mine).await;
                has_waited = true;
                match has_come {
                    true => continue,
                    false => break,
                }
            };
            match self.finds(&slot).await {
                Found::Ready if self.has_room(&slot, record, makes_room).await => {}
                Found::Ready if !makes_room => {
                    tight.insert(slot_file);
                    continue;
                }
                Found::Gone => {
                    self.forgets(&slot_file, &slot, false).await;
                    continue;
                }
                Found::Busy => {
                    busy.push((slot_file, (slot.environment_id, slot.root)));
                    continue;
                }
                Found::Ready | Found::Used => {
                    passed.insert(slot_file);
                    continue;
                }
            }
            let was_kept = record.kept;
            let takes = || self.is_theirs(&slot_file, file, record);
            let taken = self
                .settles(&slot.environment_id, (&[&slot.root], mine), takes)
                .await;
            if !taken.transpose()?.unwrap_or(false) {
                passed.insert(slot_file);
                continue;
            }
            // What it ignores there was built.
            if self.switches(record, true).await.is_ok() {
                self.is_taken(&slot_file, file, record)?;
                // From here on it holds what is the chat's: whatever fails, the next reply goes on with it.
                self.settles_in(record).await?;
                return chats::made(self, file, record).await;
            }
            // Whatever is wrong with this one, there is another, which says why where it is wrong there too. It stays as
            // git left it: as it was, or with something in it, of which its user is told.
            (record.at, record.mark, record.kept) = (None, None, was_kept);
            chats::save(file, record)?;
            passed.insert(slot_file);
        }
        self.adds(file, record).await
    }

    /// Whether one of these is let go of within a moment, the first of them that is, which is none of them then.
    async fn lets_go(
        &self,
        busy: &mut Vec<(PathBuf, (String, String))>,
        mine: Option<&str>,
    ) -> bool {
        let begun = Instant::now();
        while !busy.is_empty() {
            // It looks once more after that, however long a full computer took for the ones before.
            let is_over = begun.elapsed() > MOMENT;
            for (at, (_, whose)) in busy.iter().enumerate() {
                // Whoever takes or removes it meanwhile is not to find it aside for a moment.
                let claimed = self.makings.claims_for(mine, |is_claimed| {
                    (!is_claimed(&whose.0, &whose.1)).then(|| (whose.clone(), ()))
                });
                if claimed.is_some() && is_let_go(self.place, &whose.1, &[0]).await {
                    busy.remove(at);
                    return true;
                }
            }
            if is_over {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    /// Has the free worktree `slot_file` records be that of the chat `file` records from here on, whatever ends the app, or
    /// tells that its user means something else with it by now.
    fn is_theirs(
        &self,
        slot_file: &Path,
        file: &Path,
        record: &mut Record,
    ) -> Result<bool, String> {
        let now = told(slot_file).filter(|own| !own.unfinished);
        let Some(slot) = now.filter(|own| !own.is_meant() || is_next(own, file)) else {
            return Ok(false);
        };
        (record.at, record.mark) = (Some(slot.root), slot.mark);
        (record.removed, record.making) = (true, true);
        // What its user keeps stays theirs with the chat they began in it.
        record.kept |= slot.kept;
        chats::save(file, record).map(|()| true)
    }

    /// What its user means with the worktree `slot_file` records, also what they said just now, is told by the record of
    /// the chat that has it, which `file` is.
    fn is_taken(&self, slot_file: &Path, file: &Path, record: &mut Record) -> Result<(), String> {
        self.makings.alone(|| {
            let Some(slot) = told(slot_file).filter(Slot::is_meant) else {
                return Ok(());
            };
            record.kept |= slot.kept;
            chats::save(file, record)?;
            let taken = Slot {
                next: None,
                kept: false,
                ..slot
            };
            write(slot_file, &taken).map_err(|_| UNSAVED.into())
        })
    }

    /// Makes a new one for the chat of `record`, with the first number that is free.
    async fn adds(&self, file: &Path, record: &mut Record) -> Result<(), String> {
        let within = names::within(&record.root).ok_or("This chat's folder has no name.")?;
        let mut taken: HashSet<u32> = HashSet::new();
        // Git still knows one that somebody took away by its place, until it lets go of that itself.
        let asked = ["worktree", "list", "--porcelain"];
        let known = text(self.place, &record.repository, &asked, &[]).await;
        let known = known.unwrap_or_default();
        let is_known = async |root: &str| {
            for own in known
                .lines()
                .filter_map(|own| own.strip_prefix("worktree "))
            {
                if is_that(self.place, own, root).await {
                    return true;
                }
            }
            false
        };
        let (slot_file, slot) = loop {
            let number = self.number(&within, &taken);
            let root = self.place.join(&within, &number.to_string());
            if is_known(&root).await
                || exists(self.place, &root).await
                || is_link(self.place, &root).await
            {
                taken.insert(number);
                continue;
            }
            let slot = Slot {
                version: VERSION,
                environment_id: record.environment_id.clone(),
                distribution: record.distribution.clone(),
                repository: record.repository.clone(),
                root,
                mark: None,
                unfinished: true,
                kept: false,
                since: now(),
                after: None,
                tip: None,
                next: None,
            };
            let slot_file = self
                .data()
                .join(FOLDER)
                .join(format!("{}.json", uuid::Uuid::new_v4()));
            let saved = self.makings.alone(|| -> Result<bool, String> {
                if self.number(&within, &taken) != number {
                    return Ok(false);
                }
                write(&slot_file, &slot).map_err(|_| "Cannot save this worktree's record.")?;
                (record.at, record.mark) = (Some(slot.root.clone()), None);
                (record.removed, record.making) = (true, true);
                chats::save(file, record)?;
                Ok(true)
            })?;
            if saved {
                break (slot_file, slot);
            }
        };
        let start = match chats::branch_to_add(self.place, record).await {
            Some(branch) => format!("refs/heads/{branch}"),
            None => chats::begins(self.place, record).await,
        };
        let made = match chats::fits(self, record, &start).await {
            Ok(()) => chats::add(self.place, self.base, record).await,
            Err(refused) => Err(refused.into()),
        };
        if let Err(not) = made {
            record.at = None;
            chats::save(file, record)?;
            // Something of it is left only where git could not let go of it, and goes with the next look (`removes`).
            // Anything else that stands there is somebody's.
            if !not.is_left {
                let _ = std::fs::remove_file(&slot_file);
            }
            return Err(not.why);
        }
        let whole = Slot {
            unfinished: false,
            mark: marks::write(self.place, &slot.root).await,
            ..slot
        };
        record.mark = whole.mark.clone();
        write(&slot_file, &whole).map_err(|_| "Cannot save this worktree's record.")?;
        self.settles_in(record).await?;
        chats::made(self, file, record).await
    }

    /// The first number no worktree in the folder `within` has, nor is among those `taken` by anything else.
    fn number(&self, within: &str, taken: &HashSet<u32>) -> u32 {
        let slots = all(self.data());
        let here = slots.iter().filter(|(_, slot)| {
            let own = names::within(&slot.root);
            slot.place() == *self.place && own.is_some_and(|own| self.place.is_same(&own, within))
        });
        let known: HashSet<u32> = here.filter_map(|(_, slot)| slot.number()).collect();
        let mut numbers = 1..;
        let free = numbers.find(|number| !known.contains(number) && !taken.contains(number));
        free.unwrap_or(u32::MAX)
    }

    /// Goes on with the worktree the chat of `record` has: it was on its way into it, or out of it, as the app
    /// ended, or its folder does not lead there any more. False where it has none by now, as its folder was
    /// deleted by hand, or somebody has another checkout there.
    pub async fn goes_on(&self, file: &Path, record: &mut Record) -> Result<bool, String> {
        let Some(at) = record.at.clone() else {
            return Ok(false);
        };
        let (is_making, is_leaving) = (record.making, record.leaving);
        let slots = all(self.data());
        let own = slots
            .into_iter()
            .find(|(_, slot)| slot.is_at(&record.environment_id, self.place, &at));
        // The app may have ended before it wrote down the mark of a new one here as well.
        if record.mark.is_none() {
            record.mark = own.as_ref().and_then(|(_, slot)| slot.mark.clone());
        }
        let whose = (&*record.repository, &record.mark);
        let is_there = match is_left(self.place, &at, record.mark.as_deref()).await {
            true => match chats::is_its(self.place, &at, whose).await {
                // Nobody goes on in what may be another's.
                None if record.mark.is_some() => return Err(chats::untold(&at)),
                is_its => is_its != Some(false),
            },
            false => {
                chats::is_deleted(self.place, &at).await?;
                false
            }
        };
        let has_it = match is_there {
            true if is_making => self.resumes(record, own.as_ref()).await?,
            is_there => is_there,
        };
        if !has_it {
            // It is gone, or was a new one of which nothing was made. One git was putting on the chat's branch stays as it
            // is: what it holds since is git's or somebody's, of which its user is told.
            let stays = |slot: &Slot| is_there && !slot.unfinished;
            if let Some((slot_file, slot)) = own.filter(|(_, slot)| !stays(slot)) {
                self.forgets(&slot_file, &slot, false).await;
            }
            // Its folder led there, and leads nowhere now.
            if is_link(self.place, &record.root).await {
                unlink(self.place, &record.root).await;
            }
            self.had(record, at);
            (record.at, record.mark) = (None, None);
            (record.removed, record.making, record.leaving) = (true, false, false);
            chats::save(file, record)?;
            return Ok(false);
        }
        if let Some((slot_file, _)) = own.filter(|_| is_making) {
            self.is_taken(&slot_file, file, record)?;
        }
        if is_leaving {
            self.returns(record).await?;
        }
        if is_making || is_leaving || !leads(self.place, &record.root, &at).await {
            self.settles_in(record).await?;
            chats::made(self, file, record).await?;
        }
        Ok(true)
    }

    /// Goes on where the app ended as the chat of `record` got the worktree it names, and tells whether it has it. Whatever
    /// is there by now may be somebody's, who came to it since, so nothing of it is given up.
    async fn resumes(
        &self,
        record: &mut Record,
        own: Option<&(PathBuf, Slot)>,
    ) -> Result<bool, String> {
        let (place, at) = (self.place, record.at().to_owned());
        // Git may be at it still.
        if !is_let_go(place, &at, &chats::WAITS).await {
            return Err(chats::still_used(&at));
        }
        if let Some((slot_file, slot)) = own.filter(|(_, slot)| slot.unfinished) {
            return match chats::begun(place, record, &at).await {
                // Git was through with a new one.
                Stands::Whole => {
                    record.mark = marks::write(place, &at).await;
                    let whole = Slot {
                        unfinished: false,
                        mark: record.mark.clone(),
                        ..slot.clone()
                    };
                    write(slot_file, &whole).map_err(|_| UNSAVED)?;
                    Ok(true)
                }
                // It says itself that it had yet to check it out.
                Stands::Half => match chats::takes_half(place, self.base, &at).await? {
                    true => Ok(false),
                    false => Err(chats::still_used(&at)),
                },
                // An empty folder is in nobody's way.
                _ => {
                    remove_empty(place, &at).await;
                    Ok(false)
                }
            };
        }
        let on = branches::on(place, &at).await;
        let is_on = on.is_some_and(|on| record.branches().any(|own| *own == on));
        if is_on {
            return Ok(true);
        }
        // Git leaves its lock where it was ended itself.
        unlock(place, &at).await;
        Ok(self.switches(record, false).await.is_ok())
    }

    /// Has the worktree of `record` be on the branch it was on, which it may have left by then as it was given back.
    async fn returns(&self, record: &Record) -> Result<(), String> {
        let (place, at) = (self.place, record.at());
        let Some(branch) = record.on.as_ref() else {
            return Ok(());
        };
        if branches::on(place, at).await.is_some() {
            return Ok(());
        }
        // It left it where that is, so nothing else changes, whatever is begun there.
        let branch = format!("refs/heads/{branch}");
        let tip = ["rev-parse", "--verify", "--quiet", &branch];
        let (own, tip) = tokio::join!(commit(place, at, &[]), text(place, at, &tip, &[]));
        if own.is_some() && own == tip.ok() {
            let asked = ["symbolic-ref", "HEAD", &branch];
            return git(place, at, &asked, &[], None).await.map(|_| ());
        }
        self.switches(record, false).await
    }

    /// Notes that the chat of `record` had the worktree at `at`, which can be another's from now on.
    fn had(&self, record: &mut Record, at: String) {
        record.before.retain(|was| !self.place.is_same(was, &at));
        record.before.push(at);
    }

    /// Puts the worktree `record` names on the branch of its chat. `by_force`: a file git ignores may go where the branch has
    /// one of that name.
    async fn switches(&self, record: &Record, by_force: bool) -> Result<(), String> {
        let at = record.at();
        let existing = chats::branch_to_add(self.place, record).await;
        let branch = existing.unwrap_or(&record.branch);
        let start = chats::begins(self.place, record).await;
        let mut args = vec!["switch", "--quiet"];
        if !by_force {
            args.push("--no-overwrite-ignore");
        }
        match existing {
            Some(branch) => args.extend(["--no-guess", branch]),
            None => args.extend(["--no-track", "--create", branch, &start]),
        }
        if let Err(error) = git(self.place, at, &args, &[], None).await {
            // A hook that fails after the switch changes nothing about it.
            if branches::on(self.place, at).await.as_ref() != Some(branch) {
                return Err(error);
            }
        }
        if existing.is_none() {
            chats::follow(self.place, record).await;
        }
        Ok(())
    }

    /// Brings the chat's own files into the worktree it has, with those `.worktreeinclude` names, and has the
    /// chat's folder lead there.
    async fn settles_in(&self, record: &mut Record) -> Result<(), String> {
        let (own, at) = (record.root.clone(), record.at().to_owned());
        if !is_link(self.place, &own).await {
            chats::brings_own(self.place, record, &own, &at).await?;
        }
        chats::bring_included(self.place, record).await?;
        lead(self.place, &own, &at).await
    }

    /// Whether the disk of `slot` has room for what the commit the chat of `record` begins at has more than the one it
    /// is at. `makes`: once other free ones made what room they can.
    async fn has_room(&self, slot: &Slot, record: &Record, makes: bool) -> bool {
        let to = match chats::branch_to_add(self.place, record).await {
            Some(branch) => format!("refs/heads/{branch}"),
            None => chats::begins(self.place, record).await,
        };
        let more = room::more(self.place, &slot.root, &to).await;
        more == 0 || {
            let free = room::free(self.place, &slot.root).await;
            free.is_none_or(|free| free >= more) || makes && self.makes_room(more, &slot.root).await
        }
    }

    /// How the free worktree `slot` is found, by its folder, what works in it, and git, which is asked last: what worked
    /// there until then may have written something.
    async fn finds(&self, slot: &Slot) -> Found {
        let (place, root) = (self.place, &slot.root);
        if !is_left(place, root, slot.mark.as_deref()).await {
            return Found::Gone;
        }
        // Also one of which nobody can tell now whose it is.
        let is_its = chats::is_its(place, root, (&slot.repository, &slot.mark)).await;
        if is_its != Some(true) || is_led_to(place, root).await {
            return Found::Used;
        }
        if !is_let_go(place, root, &[0]).await {
            return Found::Busy;
        }
        let (held, is_as_new) = tokio::join!(
            held(place, slot),
            is_set_as_new(place, &slot.repository, root)
        );
        match held {
            None if is_as_new => Found::Ready,
            _ => Found::Used,
        }
    }

    /// Lets go of the record of a worktree whose folder is gone, and of git's: of that only as far as nothing is in it where
    /// the app did not remove the folder itself (`is_ours`).
    async fn forgets(&self, slot_file: &Path, slot: &Slot, is_ours: bool) {
        match is_ours {
            true => forget_worktree(self.place, &slot.repository, &slot.root).await,
            false => forget_missing(self.place, &slot.repository, &slot.root).await,
        }
        let _ = std::fs::remove_file(slot_file);
    }

    /// Takes the worktree of `record` back from its chat, whose own files are in its folder then. One that holds work that is
    /// not committed only as its user agreed to lose that. Refused, it stays the chat's as it was. In the turn of what `file`
    /// records.
    pub async fn takes_back(
        &self,
        file: &Path,
        record: &mut Record,
        asked: Removal,
    ) -> Result<(), String> {
        if !self.goes_on(file, record).await? {
            return self.has_left(file, record);
        }
        let at = record.at().to_owned();
        if !is_let_go(self.place, &at, asked.waits()).await {
            return Err(chats::still_used(&at));
        }
        // Whatever ends the app from here on, the chat's next reply finds the branch it was on.
        chats::remember(self.place, record, &at).await;
        record.leaving = true;
        chats::save(file, record)?;
        if let Err(error) = self.empties(file, record, asked).await {
            // It is the chat's again, wherever this got to.
            self.goes_on(file, record).await?;
            return Err(error);
        }
        chats::drop_branch(self.place, record).await;
        let tip = commit(self.place, &at, &[]).await;
        self.is_free_now(file, record, tip)
    }

    /// Notes that the chat of `record` left its worktree, which is at the commit `tip`.
    fn is_free_now(
        &self,
        file: &Path,
        record: &mut Record,
        tip: Option<String>,
    ) -> Result<(), String> {
        // Whoever looks for a free one finds it once the chat's record lets go of it.
        let at = record.at().to_owned();
        let mut slots = all(self.data()).into_iter();
        let own = slots.find(|(_, slot)| slot.is_at(&record.environment_id, self.place, &at));
        if let Some((slot_file, slot)) = own {
            let id = file.file_stem().and_then(|id| id.to_str());
            let free = Slot {
                since: now(),
                after: id.map(String::from),
                tip,
                ..slot
            };
            let _ = write(&slot_file, &free);
        }
        self.had(record, at);
        self.has_left(file, record)
    }

    /// The chat of `record` has no worktree any more.
    fn has_left(&self, file: &Path, record: &mut Record) -> Result<(), String> {
        (record.at, record.mark) = (None, None);
        (record.removed, record.making, record.leaving) = (true, false, false);
        chats::save(file, record)
    }

    /// Has a worktree hold nothing of its chat any more but what was built there, while it lies aside.
    async fn empties(
        &self,
        file: &Path,
        record: &mut Record,
        asked: Removal,
    ) -> Result<(), String> {
        let at = record.at().to_owned();
        let Some(aside) = chats::steps_out(self, (file, record), asked).await? else {
            return Err(chats::still_used(&at));
        };
        let emptied = self.gives_up(file, record, (&aside, asked)).await;
        match comes_back(self.place, &aside.at, &at).await {
            true => emptied,
            false => Err(chats::still_used(&at)),
        }
    }

    /// Takes all that is its chat's out of a worktree that lies `aside`, and gives up what its user agreed to lose. The steps
    /// git may refuse come first, while all of it is there still or can be put back.
    async fn gives_up(
        &self,
        file: &Path,
        record: &mut Record,
        (aside, asked): (&Aside, Removal),
    ) -> Result<(), String> {
        let (place, at) = (self.place, &*aside.at);
        let kept = aside.kept.as_ref().map_err(Clone::clone)?;
        let env = aside_by(kept, at);
        let mut own = chats::own_by(place, record, at, &env).await?;
        if !detach(place, at, &env).await {
            return Err("Git could not leave its branch.".into());
        }
        if is_link(place, &record.root).await && !unlink(place, &record.root).await {
            return Err(chats::still_used(&record.root));
        }
        // A chat that stays keeps its own.
        if !asked.forget {
            let files = std::mem::take(&mut own.files);
            record.left = !files.is_empty();
            if record.left {
                let aside = chats::aside_of(place, record).await;
                let went = own_files::out(place, (at, &record.root, &aside), files).await;
                chats::notes_aside(place, record, aside).await;
                went?;
            }
            chats::save(file, record)?;
        }
        // Nothing is left begun there for the next chat, whether or not a file tells of it.
        let begun = chats::BEGUN.map(String::from);
        if asked.discard || !submodules::filled(place, kept, &begun).await?.is_empty() {
            chats::abandon(place, at, &env).await?;
            // It ignores others by now, where its rules were among what went, and has some again that it ignored.
            own = chats::own_by(place, record, at, &env).await?;
        }
        // Whatever of it is there still is not to be the next chat's.
        let gone = [own.files, own.copies].concat();
        own_files::drop(place, at, gone).await?;
        // Nor is that to be led by a link to where this one worked, or to have git pass over a file.
        own_files::keeps_within(place, (at, record.at()), own.built).await?;
        let index = index::of(place, at, &env).await?;
        index::looks_again(place, at, &env, &index.passed).await?;
        submodules::let_go(place, (kept, at), &index.submodules).await
    }

    /// Removes a free worktree whole, with what was built in it, and with what else it holds only where its user was
    /// told of that.
    pub async fn removes(&self, slot_file: &Path, asked: Asked<'_>) -> Result<Went, String> {
        let Some(slot) = told(slot_file) else {
            return Ok(Went::Used);
        };
        let open = self.is_open(&slot.environment_id, None).await;
        let found = self.makings.claims(|is_claimed| {
            let mut slots = self.nobodys(&open).into_iter();
            let (_, slot) = slots.find(|(file, _)| file == slot_file)?;
            let is_free = !is_claimed(&slot.environment_id, &slot.root) && !slot.stays(asked);
            is_free.then(|| ((slot.environment_id.clone(), slot.root.clone()), slot))
        });
        let Some((_claim, mut slot)) = found else {
            return Ok(Went::Used);
        };
        if slot.unfinished {
            match self.clears(slot_file, slot).await? {
                Some(whole) => slot = whole,
                None => return Ok(Went::Yes),
            }
        }
        let (place, root) = (self.place, &slot.root);
        if !is_left(place, root, slot.mark.as_deref()).await {
            chats::is_deleted(place, root).await?;
            self.forgets(slot_file, &slot, false).await;
            return Ok(Went::Yes);
        }
        // A chat's folder leads there, whatever became of its record.
        if is_led_to(place, root).await {
            return Ok(Went::Used);
        }
        match chats::is_its(place, root, (&slot.repository, &slot.mark)).await {
            Some(true) => {}
            // Somebody put another checkout there since.
            Some(false) => {
                let _ = std::fs::remove_file(slot_file);
                return match asked {
                    Asked::No => Ok(Went::Yes),
                    Asked::This(_) => Err(chats::holds_else(root)),
                };
            }
            None => return Err(chats::untold(root)),
        }
        let kept = chats::git_folder(place, root).await;
        let seen = match &kept {
            Ok(kept) => Seen::of(place, (kept, root), &LOOKING, true).await,
            Err(error) => Err(error.clone()),
        };
        let mut holds = held_with(place, &slot, &seen).await;
        // Where git cannot tell what of it is somebody's, all of it may be.
        let all = match holds.as_ref().is_some_and(|held| held.broken) {
            true => Some(all_of(place, root).await?),
            false => None,
        };
        if let Some(held) = &mut holds {
            held.mark = mark(&(&held.mark, &all));
        }
        let agreed = match asked {
            Asked::No => None,
            Asked::This(told) => told,
        };
        if let Some(held) = holds.filter(|held| agreed != Some(&held.mark)) {
            return Ok(Went::Holds(held));
        }
        if !is_let_go(place, root, &[0, 0, 1]).await {
            return Err(chats::still_used(root));
        }
        let Some(aside) = steps_aside(place, root).await else {
            return Err(chats::still_used(root));
        };
        // What worked there until then may have written something last, which is found where nobody comes to it any more.
        let is_the_same = match (&kept, &all) {
            (Ok(kept), None) => {
                let env = aside_by(kept, &aside);
                let now = Seen::of(place, (kept, &aside), &env, true).await;
                now.is_ok() && now == seen
            }
            _ => all.is_some() && all_of(place, &aside).await.ok() == all,
        };
        let removing = Slot {
            unfinished: true,
            kept: false,
            ..slot.clone()
        };
        // Whoever came to it meanwhile is found in the moment in which that is settled: a reply that works there, and what
        // its user said of it since. Whatever ends the app from then on, what is left of it is nobody's.
        let mut now = slot.clone();
        let settles = || {
            now = told(slot_file).unwrap_or_else(|| now.clone());
            !now.stays(asked) && write(slot_file, &removing).is_ok()
        };
        let of = &slot.environment_id;
        let goes = is_the_same && self.settles(of, (&[root], None), settles).await == Some(true);
        if super::ends(place, self.base, (&aside, root), goes).await {
            self.forgets(slot_file, &slot, true).await;
            return Ok(Went::Yes);
        }
        // It goes whole or not at all. One of which something is left goes with the next look.
        if goes {
            if exists(place, root).await {
                let _ = write(slot_file, &now);
            }
            return Err(chats::still_used(root));
        }
        Ok(match held(place, &slot).await {
            Some(held) => Went::Holds(held),
            None => Went::Used,
        })
    }

    /// Clears what is left of a worktree that was being made or removed as the app ended, or that git could not let go
    /// of. What stands there and is none of it is somebody's. One that is whole is answered: somebody may have come to it
    /// since, so it goes as any other.
    async fn clears(&self, slot_file: &Path, slot: Slot) -> Result<Option<Slot>, String> {
        let (place, root) = (self.place, &slot.root);
        let is_left = is_left(place, root, slot.mark.as_deref()).await;
        if !is_left {
            chats::is_deleted(place, root).await?;
        }
        if is_left && !remove_empty(place, root).await {
            let is_git = is_file(place, &place.join(root, ".git")).await;
            let whose = (&*slot.repository, &slot.mark);
            if !is_git || chats::is_another(place, root, whose).await {
                let _ = std::fs::remove_file(slot_file);
                return Ok(None);
            }
            if !chats::is_half(place, root).await {
                let whole = Slot {
                    unfinished: false,
                    ..slot
                };
                write(slot_file, &whole).map_err(|_| UNSAVED)?;
                return Ok(Some(whole));
            }
            match chats::takes_half(place, self.base, root).await {
                Ok(true) => {}
                Ok(false) => return Err(chats::still_used(root)),
                // Somebody put something there since.
                Err(_) => {
                    let _ = std::fs::remove_file(slot_file);
                    return Ok(None);
                }
            }
        }
        if !clears_asides(place, self.base, root).await {
            return Err(chats::still_used(root));
        }
        self.forgets(slot_file, &slot, true).await;
        Ok(None)
    }

    /// Has free worktrees go, the one unused longest first, until the ones that are left have `needed` bytes
    /// more on the disk of `folder`, and tells whether that is so.
    pub async fn makes_room(&self, needed: u64, folder: &str) -> bool {
        loop {
            let free = room::free(self.place, folder).await;
            if free.is_none_or(|free| free >= needed) {
                return true;
            }
            let choice = Choice::read(self.data());
            let mut slots = self.nobodys(&(self.open)().await);
            slots.retain(|(_, slot)| choice.lets_go(slot));
            slots.sort_by_key(|(_, slot)| slot.since);
            let mut went = false;
            for (file, slot) in &slots {
                if room::is_one_disk(self.place, &slot.root, folder).await
                    && self.removes(file, Asked::No).await == Ok(Went::Yes)
                {
                    went = true;
                    break;
                }
            }
            if !went {
                return false;
            }
        }
    }
}

/// Whether its user begins the chat whose worktree `file` records in `slot`.
fn is_next(slot: &Slot, file: &Path) -> bool {
    let id = file.file_stem().and_then(|id| id.to_str());
    slot.next.is_some() && slot.next.as_deref() == id
}

/// Whether a folder beside the worktree at `root` leads there, as that of a chat does for as long as it has it, whatever
/// became of the chat's record.
async fn is_led_to(place: &Place, root: &str) -> bool {
    let Some(within) = names::within(root) else {
        return false;
    };
    match place {
        Place::Here => {
            let mut beside = std::fs::read_dir(within).into_iter().flatten().flatten();
            beside.any(|own| {
                own.file_type().is_ok_and(|own| own.is_symlink())
                    && crate::linking::points_to(&own.path(), root.as_ref())
            })
        }
        Place::Wsl(distribution) => {
            const LOOKS: &str = r#"for own in "$1"/*; do if [ -L "$own" ] && [ "$(readlink -- "$own")" = "$2" ]; then exit 0; fi; done; exit 1"#;
            super::wsl_run(distribution, "sh", &["-c", LOOKS, "sh", &within, root]).await
        }
    }
}

/// Whether git has the settings for the worktree at `root` alone that a new one would get, which are those of the checkout its
/// `repository` is in, with which folders of the project that has. A chat may have changed them for its own work.
async fn is_set_as_new(place: &Place, repository: &str, root: &str) -> bool {
    let Ok(kept) = chats::git_folder(place, root).await else {
        return false;
    };
    let says = async |of: &str, file: &str| {
        let said = contents(place, &place.join(of, file)).await;
        let said = said.unwrap_or_default();
        let lines = said.lines().map(|line| line.trim().to_owned());
        lines.filter(|line| !line.is_empty()).collect::<Vec<_>>()
    };
    let (settings, folders) = ("config.worktree", "info/sparse-checkout");
    let (mut own, mut new, its, all) = tokio::join!(
        says(&kept, settings),
        says(repository, settings),
        says(&kept, folders),
        says(repository, folders)
    );
    // Git leaves out what is of the repository's own checkout alone.
    for said in [&mut own, &mut new] {
        let others = ["[", "bare =", "worktree ="];
        said.retain(|line| !others.iter().any(|own| line.starts_with(own)));
    }
    own == new && its == all
}

/// What the free worktree `slot` holds that somebody put there since the last chat left it, which took all of its own
/// along.
pub(super) async fn held(place: &Place, slot: &Slot) -> Option<Held> {
    let kept = chats::git_folder(place, &slot.root).await;
    let seen = match &kept {
        Ok(kept) => Seen::of(place, (kept, &slot.root), &LOOKING, true).await,
        Err(error) => Err(error.clone()),
    };
    held_with(place, slot, &seen).await
}

/// The same where it was `seen` what is in it.
async fn held_with(place: &Place, slot: &Slot, seen: &Result<Seen, String>) -> Option<Held> {
    let (work, is_led) = tokio::join!(
        chats::beside_files(place, &slot.root, None),
        is_led_to(place, &slot.root)
    );
    let (Ok(seen), Ok(work)) = (seen, work) else {
        return Some(Held::unreadable());
    };
    let (mut commits, begun) = (work.commits, work.is_begun || is_led);
    let head = match commits {
        0 => None,
        _ => commit(place, &slot.root, &[]).await,
    };
    // It was safe elsewhere as the chat left it there.
    if head.is_some() && head == slot.tip {
        commits = 0;
    }
    let submodules = work.has_submodules;
    if seen.changed.is_empty() && seen.own.is_empty() && commits == 0 && !begun && !submodules {
        return None;
    }
    let mut full = Vec::new();
    if submodules {
        let Ok(kept) = chats::git_folder(place, &slot.root).await else {
            return Some(Held::unreadable());
        };
        let own = seen.submodules.full(place, (&kept, &slot.root)).await;
        let Ok(own) = own else {
            return Some(Held::unreadable());
        };
        full = own;
    }
    let mark = mark(&(seen, commits, &head, begun));
    Some(Held {
        files: seen.count(&full),
        commits,
        begun,
        submodules,
        broken: false,
        mark,
    })
}

/// Has a worktree be on no branch, where it is, whatever is begun there. Nothing else of it changes.
async fn detach(place: &Place, at: &str, env: &[(&str, &str)]) -> bool {
    let asked = ["update-ref", "--no-deref", "HEAD", "HEAD^{commit}"];
    git(place, at, &asked, env, None).await.is_ok()
}

/// Removes the lock git left on the files it knows of a worktree, as it was ended itself.
async fn unlock(place: &Place, at: &str) {
    let asked = [
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "index.lock",
    ];
    if let Ok(lock) = text(place, at, &asked, &[]).await {
        super::remove_file(place, &lock).await;
    }
}

/// Whether nothing works in the folder `path`, or nothing does any more after one of these waits. Windows moves no
/// folder a program works in, which tells: it goes aside and comes back.
async fn is_let_go(place: &Place, path: &str, waits: &[u64]) -> bool {
    for wait in waits {
        tokio::time::sleep(Duration::from_secs(*wait)).await;
        if is_in_use(place, path).await {
            continue;
        }
        if !(cfg!(windows) && *place == Place::Here) {
            return true;
        }
        let looking = super::looking(path);
        if !rename(place, path, &looking).await {
            continue;
        }
        return comes_back(place, &looking, path).await;
    }
    false
}

/// Whether a link stands at `path`, wherever that leads.
pub(super) async fn is_link(place: &Place, path: &str) -> bool {
    match place {
        Place::Here => {
            std::fs::symlink_metadata(path).is_ok_and(|own| own.file_type().is_symlink())
        }
        Place::Wsl(distribution) => super::wsl_run(distribution, "test", &["-L", path]).await,
    }
}

/// Whether the folder `own` leads to `at`.
pub(super) async fn leads(place: &Place, own: &str, at: &str) -> bool {
    match place {
        Place::Here => crate::linking::points_to(own.as_ref(), at.as_ref()),
        Place::Wsl(distribution) => {
            const LOOKS: &str = r#"[ -L "$1" ] && [ "$(readlink -- "$1")" = "$2" ]"#;
            super::wsl_run(distribution, "sh", &["-c", LOOKS, "sh", own, at]).await
        }
    }
}

/// Removes the link at `path`, and nothing of where it leads.
pub(super) async fn unlink(place: &Place, path: &str) -> bool {
    match place {
        Place::Here => crate::linking::remove_link(path.as_ref()).is_ok(),
        Place::Wsl(distribution) => super::wsl_run(distribution, "rm", &["--", path]).await,
    }
}

/// Whether a folder in `within` can lead to another: some disks have no links, and Windows has none to another computer.
pub(super) async fn can_lead(place: &Place, within: &str) -> bool {
    let own = format!("agent-studio-{}", uuid::Uuid::new_v4().simple());
    let own = place.join(within, &own);
    match place {
        Place::Here => {
            let is_made = std::fs::create_dir_all(within).is_ok()
                && crate::linking::make_link(within.as_ref(), own.as_ref(), true).is_ok();
            is_made && unlink(place, &own).await
        }
        Place::Wsl(distribution) => {
            const TRIES: &str = r#"mkdir -p -- "$1" && ln -s -- "$1" "$2" && rm -- "$2""#;
            super::wsl_run(distribution, "sh", &["-c", TRIES, "sh", within, &own]).await
        }
    }
}

/// Has the folder `own` lead to `at`, where nothing but a link or an empty folder stands there.
async fn lead(place: &Place, own: &str, at: &str) -> Result<(), String> {
    if leads(place, own, at).await {
        return Ok(());
    }
    let is_clear = match is_link(place, own).await {
        true => unlink(place, own).await,
        false => !exists(place, own).await || remove_empty(place, own).await,
    };
    if !is_clear {
        return Err(chats::holds_else(own));
    }
    let is_linked = match place {
        Place::Here => crate::linking::make_link(at.as_ref(), own.as_ref(), true).is_ok(),
        Place::Wsl(distribution) => {
            super::wsl_run(distribution, "ln", &["-s", "--", at, own]).await
        }
    };
    match is_linked {
        true => Ok(()),
        false => Err(format!("Cannot have {own} lead to {at}.")),
    }
}

/// The names of the folder the chat of `record` works in, where it has a worktree by turns, or had one before: those
/// can be other chats' now, whichever kind it has since.
pub(super) fn named(place: &Place, record: &Record) -> Option<Names> {
    let is_told = record.at.is_some() || !record.before.is_empty();
    let names = is_told.then(|| Names::new(place, &record.root, record.at(), &record.before));
    names.flatten()
}

#[cfg(test)]
#[path = "slots/tests.rs"]
pub(super) mod tests;
