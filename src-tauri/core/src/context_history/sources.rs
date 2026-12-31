//! The records of a chat's sessions: which they are, how far each of them is read, and what was read of
//! those of the chats asked about last, to be gone on with.
use super::{
    answer, claude, codex,
    held::{Name, Told},
    History, Question,
};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    collections::HashSet,
    fs::File,
    hash::{Hash as _, Hasher as _},
    io::{BufRead, BufReader, Read as _, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

/// How many chats what was read of them is kept for, to be gone on with.
const KEPT: usize = 6;
/// How much later than a line those before it in a record may say they are.
const APART: i64 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Provider {
    Claude,
    Codex,
}

impl Provider {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }
}

enum Pass {
    Claude(claude::Session),
    Codex(codex::Thread),
}

impl Pass {
    fn new(provider: Provider) -> Self {
        match provider {
            Provider::Codex => Self::Codex(codex::Thread::default()),
            Provider::Claude => Self::Claude(claude::Session::default()),
        }
    }

    fn line(&mut self, line: &[u8], told: &mut Told) {
        match self {
            Self::Claude(own) => own.line(line, told),
            Self::Codex(own) => own.line(line, told),
        }
    }
}

/// A record, and how many bytes of it are of the chat where the next goes on from there.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub file: PathBuf,
    pub until: Option<u64>,
}

fn lines(file: &Path) -> std::io::Result<BufReader<File>> {
    Ok(BufReader::with_capacity(1 << 20, File::open(file)?))
}

// ── Which they are ──────────────────────────────────────────────────────

/// The record of a session of Claude Code: its folder is named after the one it ran in, which may have
/// moved since. A link to one elsewhere is none, nor is one that is of another session.
fn of_claude(config: &Path, id: &str) -> Option<PathBuf> {
    let root = config.join("projects").canonicalize().ok()?;
    let name = format!("{id}.jsonl");
    let folders = std::fs::read_dir(&root).ok()?.flatten();
    let folders = folders.filter(|own| own.file_type().is_ok_and(|kind| kind.is_dir()));
    let files = folders.map(|own| own.path().join(&name));
    let files = files.filter(|file| file.symlink_metadata().is_ok_and(|own| own.is_file()));
    // Of two the one that is written to.
    let newest = files.max_by_key(|file| file.metadata().and_then(|own| own.modified()).ok());
    newest.filter(|file| is_of(file, id).unwrap_or(false))
}

/// Whether the first line that names its session names this one. A record that says nothing yet may be.
fn is_of(file: &Path, id: &str) -> std::io::Result<bool> {
    #[derive(Deserialize)]
    struct Named<'a> {
        #[serde(rename = "sessionId", borrow, default)]
        session: Option<std::borrow::Cow<'a, str>>,
    }
    let mut lines = lines(file)?;
    let mut line = Vec::new();
    while lines.read_until(b'\n', &mut line)? > 0 {
        let own = serde_json::from_slice::<Named>(&line).ok();
        if let Some(session) = own.and_then(|own| own.session) {
            return Ok(session == id);
        }
        line.clear();
    }
    Ok(true)
}

/// Whether the record is of the thread `id`, by what it says of itself, and where that begins, if that is in the one of
/// another thread.
fn base_of(file: &Path, id: &str) -> (bool, Option<(String, u64)>) {
    #[derive(Deserialize)]
    struct Line<'a> {
        #[serde(rename = "type", default)]
        kind: String,
        #[serde(borrow, default)]
        payload: Option<&'a RawValue>,
    }
    #[derive(Deserialize)]
    struct Meta {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        forked_from_id: Option<String>,
        history_base: Option<Base>,
    }
    #[derive(Deserialize)]
    struct Base {
        thread_id: String,
        end_byte_offset: u64,
    }
    let mut first = Vec::new();
    let read = lines(file).and_then(|mut lines| lines.read_until(b'\n', &mut first));
    let line = read
        .ok()
        .and_then(|_| serde_json::from_slice::<Line>(&first).ok());
    let meta = line.and_then(|line| line.payload.filter(|_| line.kind == "session_meta"));
    let meta = meta.and_then(|own| serde_json::from_str::<Meta>(own.get()).ok());
    let Some(meta) = meta else {
        return (true, None);
    };
    // One that says it came from another than it begins in says nothing of either.
    let from = meta.forked_from_id;
    let is_from = |base: &Base| from.is_none_or(|from| from.eq_ignore_ascii_case(&base.thread_id));
    let base = meta.history_base.filter(is_from);
    let base = base.map(|base| (base.thread_id, base.end_byte_offset));
    (meta.id.is_none_or(|own| own.eq_ignore_ascii_case(id)), base)
}

/// The records of the chat's `sessions` under `config`, the oldest first: it goes on in the first of these.
pub fn records(config: &Path, provider: Provider, sessions: &[String]) -> Vec<Source> {
    let mut sessions = sessions
        .iter()
        .filter(|id| uuid::Uuid::parse_str(id).is_ok());
    let mut all: Vec<Source> = Vec::new();
    if provider == Provider::Claude {
        let files = sessions.filter_map(|id| of_claude(config, id));
        all.extend(files.map(|file| Source { file, until: None }));
        all.reverse();
        return all;
    }
    // A thread has all of the one it came from, or says how much of that one's record is its own.
    let find = |id: &str| crate::native_instructions::find_record(config, "codex", id);
    let mut next = sessions.next().map(|id| (id.clone(), None));
    let mut seen: HashSet<String> = HashSet::new();
    while let Some((id, until)) = next.take() {
        let known = !seen.insert(id.clone());
        let Some(file) = find(&id).ok().flatten().filter(|_| !known) else {
            break;
        };
        let (is_own, base) = base_of(&file, &id);
        if !is_own {
            break;
        }
        next = base.map(|(id, until)| (id, Some(until)));
        all.push(Source { file, until });
    }
    all.reverse();
    all
}

// ── What they say ───────────────────────────────────────────────────────

/// What was read of a chat's records, to go on from.
struct Read {
    sources: Vec<Source>,
    /// Which line each of them begins with, none of one that has yet to say something.
    begins: Vec<Option<(Name, i64)>>,
    /// How far into the last of them, and the last line up to there, by its length and a number of it: a record that has
    /// another there is another.
    far: u64,
    line: (u64, u64),
    pass: Pass,
    told: Told,
    /// What they call the chat's folder (`Question::names`).
    names: Names,
}

type Names = Option<Arc<crate::worktrees::names::Worked>>;

/// A line of a record as the chat calls its folder.
fn said<'a>(names: &Names, line: &'a [u8]) -> std::borrow::Cow<'a, [u8]> {
    match names {
        Some(names) => names.said(line),
        None => line.into(),
    }
}

/// What a record of Claude Code begins with. The CLI may note something for itself before that.
fn begins(file: &Path) -> Option<(Name, i64)> {
    let mut lines = lines(file).ok()?;
    let mut line = Vec::new();
    while lines.read_until(b'\n', &mut line).ok()? > 0 {
        if let Some(own) = claude::begins(&line) {
            return Some(own);
        }
        line.clear();
    }
    None
}

fn number(line: &[u8]) -> u64 {
    let mut hash = std::hash::DefaultHasher::new();
    line.hash(&mut hash);
    hash.finish()
}

impl Read {
    fn new(sources: Vec<Source>, provider: Provider, names: &Names) -> std::io::Result<Self> {
        let mut told = Told::default();
        let begins: Vec<_> = match provider {
            Provider::Claude => sources.iter().map(|own| begins(&own.file)).collect(),
            Provider::Codex => vec![None; sources.len()],
        };
        let before = sources.len().saturating_sub(1);
        // What one of them says goes on from what the one before did: messages a compaction kept, the prompt, the count.
        let mut pass = Pass::new(provider);
        for (at, source) in sources.iter().enumerate().take(before) {
            // Those after it have all from where they begin, each of which may be before the last of them does.
            let next: Vec<(Name, i64)> = begins[at + 1..].iter().flatten().copied().collect();
            let mut lines = lines(&source.file)?.take(source.until.unwrap_or(u64::MAX));
            let mut line = Vec::new();
            while lines.read_until(b'\n', &mut line)? > 0 {
                let own = (!next.is_empty()).then(|| claude::begins(&line)).flatten();
                let over = own.is_some_and(|(id, time)| {
                    let mut next = next.iter();
                    next.any(|(other, from)| id == *other || time > from + APART)
                });
                if over {
                    break;
                }
                pass.line(&said(names, &line), &mut told);
                line.clear();
            }
        }
        Ok(Self {
            sources,
            begins,
            far: 0,
            line: (0, number(&[])),
            pass,
            told,
            names: names.clone(),
        })
    }

    /// Whether what was read of `sources` is what they still say, but for what came since.
    fn is_of(&self, sources: &[Source]) -> std::io::Result<bool> {
        let Some(last) = sources.last().filter(|_| self.sources == sources) else {
            return Ok(false);
        };
        // Where one had nothing to say yet, nobody knew where it goes on from the one before.
        if sources.len() > 1 && matches!(self.pass, Pass::Claude(_)) && self.begins.contains(&None)
        {
            return Ok(false);
        }
        let mut file = File::open(&last.file)?;
        if file.metadata()?.len() < self.far {
            return Ok(false);
        }
        let (long, told) = self.line;
        file.seek(SeekFrom::Start(self.far - long))?;
        let mut line = Vec::new();
        file.take(long).read_to_end(&mut line)?;
        Ok(number(&line) == told)
    }

    /// Whether the chat's own session has yet to say something: until then nobody knows where it goes on from the one it
    /// came from, which has gone on by itself since.
    fn is_behind(&self) -> bool {
        let is_claude = matches!(self.pass, Pass::Claude(_));
        is_claude && self.begins.last().is_some_and(Option::is_none)
    }

    /// Reads on to the last whole line there is.
    fn goes_on(&mut self) -> std::io::Result<()> {
        let Some(last) = self.sources.last() else {
            return Ok(());
        };
        let mut lines = lines(&last.file)?;
        lines.seek(SeekFrom::Start(self.far))?;
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = lines.read_until(b'\n', &mut line)?;
            // Its CLI may be writing the last.
            if read == 0 || line.last() != Some(&b'\n') {
                return Ok(());
            }
            self.far += read as u64;
            self.line = (read as u64, number(&line));
            self.pass.line(&said(&self.names, &line), &mut self.told);
        }
    }
}

type Kept = Arc<Mutex<Option<Read>>>;

/// What was read lately, by the last of its records.
static READ: LazyLock<Mutex<Vec<(PathBuf, Kept)>>> = LazyLock::new(Mutex::default);

/// What the records of the chat's `sessions` under `config` tell of what is `asked`, with all they say by now.
pub fn tell(
    config: &Path,
    provider: Provider,
    sessions: &[String],
    asked: &Question,
) -> std::io::Result<Option<History>> {
    let sources = records(config, provider, sessions);
    // One whose record is not there yet, or not any more, has no more than what it came from had by then.
    let own = sessions.first().filter(|_| provider == Provider::Claude);
    let is_own = |own: &String| {
        let last = sources.last().and_then(|own| own.file.file_stem());
        last.is_some_and(|last| last.eq_ignore_ascii_case(own.as_str()))
    };
    let mut asked = asked.clone();
    asked.is_over |= own.is_some_and(|own| !is_own(own));
    tells(sources, provider, &asked)
}

pub fn tells(
    sources: Vec<Source>,
    provider: Provider,
    asked: &Question,
) -> std::io::Result<Option<History>> {
    let Some(last) = sources.last().map(|own| own.file.clone()) else {
        return Ok(None);
    };
    let kept = {
        let mut all = READ.lock().unwrap_or_else(PoisonError::into_inner);
        let known = all.iter().position(|(file, _)| *file == last);
        let own = match known {
            Some(at) => all.remove(at),
            None => (last.clone(), Kept::default()),
        };
        all.push(own.clone());
        let old = all.len().saturating_sub(KEPT);
        all.drain(..old);
        own.1
    };
    // Whoever asks for the same meanwhile waits for this.
    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
    let read = match kept.take() {
        Some(own) if own.is_of(&sources)? => own,
        _ => Read::new(sources, provider, &asked.names)?,
    };
    let read = kept.insert(read);
    // It may work in another worktree since.
    read.names.clone_from(&asked.names);
    read.goes_on()?;
    let mut asked = asked.clone();
    asked.is_over |= read.sources.len() > 1 && read.is_behind();
    Ok(answer(&read.told, &asked))
}
