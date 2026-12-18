use crate::types::{INVALID, valid_id};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Running,
    Done,
    Stopped,
    Interrupted,
    Failed,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub action: Option<String>,
    pub label: String,
    #[serde(default)]
    pub params: Map<String, Value>,
    #[serde(rename = "where")]
    pub place: Option<String>,
    pub keep: bool,
    pub state: JobState,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub timed_out: bool,
    pub duration_ms: Option<u64>,
    pub error: Option<String>,
    #[serde(default)]
    pub bytes: u64,
    pub waiting: Option<String>,
}

impl Job {
    pub fn running(&self) -> bool {
        self.state == JobState::Running
    }
    pub fn failed(&self) -> bool {
        self.state == JobState::Failed
            || (self.state == JobState::Done && (self.timed_out || self.exit_code != Some(0)))
    }
    pub fn outcome(&self) -> String {
        match self.state {
            JobState::Running => "Running",
            JobState::Done if self.timed_out => "Timed out",
            JobState::Done if self.exit_code == Some(0) => "Done",
            JobState::Done => {
                return format!(
                    "Exit {}",
                    self.exit_code
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "?".into())
                );
            }
            JobState::Failed => "Failed",
            JobState::Stopped => "Stopped",
            JobState::Interrupted => "Interrupted",
        }
        .to_owned()
    }
    pub fn duration(&self, now_ms: u64) -> String {
        let ms = self
            .duration_ms
            .filter(|_| !self.running())
            .unwrap_or_else(|| {
                chrono::DateTime::parse_from_rfc3339(&self.started_at)
                    .ok()
                    .map(|time| now_ms.saturating_sub(time.timestamp_millis().max(0) as u64))
                    .unwrap_or_default()
            });
        let seconds = ms / 1000;
        let minutes = seconds / 60;
        if seconds < 60 {
            format!("{seconds}s")
        } else if minutes < 60 {
            format!("{minutes}m {}s", seconds % 60)
        } else {
            format!("{}h {}m", minutes / 60, minutes % 60)
        }
    }
    pub fn arguments(&self) -> String {
        self.params
            .iter()
            .map(|(k, v)| match v {
                Value::String(text) => format!("{k}={text}"),
                _ => format!("{k}={v}"),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Chunk {
    pub stream: Stream,
    pub text: String,
}

#[derive(Debug, Clone)]
struct Part {
    start: usize,
    chunk: Chunk,
}

/// Replace the visible text after this UTF-8 offset with the given suffix.
/// Progress redraws can reach back past interleaved output from another stream.
/// The offset is in displayed text, independent of the host's byte cursor.
pub struct LogUpdate<'a> {
    pub after: usize,
    parts: &'a [Part],
    offset: usize,
}

impl LogUpdate<'_> {
    pub fn chunks(&self) -> impl Iterator<Item = (Stream, &str)> {
        self.parts.iter().enumerate().filter_map(|(i, p)| {
            let offset = if i == 0 { self.offset } else { 0 };
            let text = &p.chunk.text[offset..];
            (!text.is_empty()).then_some((p.chunk.stream, text))
        })
    }
}

#[derive(Debug, Clone, Default)]
struct Buffer {
    parts: Vec<Part>,
    changed: Option<(usize, usize)>,
}

impl Buffer {
    fn mark(&mut self, index: usize, offset: usize) {
        let cursor = (index, offset);
        if self.changed.is_none_or(|old| cursor < old) {
            self.changed = Some(cursor);
        }
    }

    fn append(&mut self, stream: Stream, text: &str) -> usize {
        if self
            .parts
            .last()
            .is_none_or(|last| last.chunk.stream != stream)
        {
            self.parts.push(Part {
                start: self
                    .parts
                    .last()
                    .map_or(0, |last| last.start + last.chunk.text.len()),
                chunk: Chunk {
                    stream,
                    text: String::new(),
                },
            });
        }
        let i = self.parts.len() - 1;
        self.mark(i, self.parts[i].chunk.text.len());
        self.parts[i].chunk.text.push_str(text);
        i
    }

    fn erase(&mut self, line: &mut Vec<usize>) {
        let Some(&first) = line.first() else { return };
        for index in line.drain(..) {
            let text = &mut self.parts[index].chunk.text;
            text.truncate(text.rfind('\n').map_or(0, |at| at + 1));
        }
        self.mark(first, self.parts[first].chunk.text.len());
        let mut start = self.parts[first].start;
        for part in &mut self.parts[first..] {
            part.start = start;
            start += part.chunk.text.len();
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
enum Escape {
    #[default]
    Text,
    Start,
    Csi,
    Osc,
    OscEnd,
}

#[derive(Debug, Clone, Default)]
struct Parser {
    escape: Escape,
    carriage: bool,
    /// Chunks on the current line in this stream. An interleaved stderr line
    /// must survive the next stdout progress redraw, and vice versa.
    line: Vec<usize>,
}

impl Parser {
    fn flush(&mut self, chunks: &mut Buffer, stream: Stream, text: &mut String) {
        if text.is_empty() {
            return;
        }
        let i = chunks.append(stream, text);
        if text.contains('\n') {
            self.line.clear();
        }
        if !text.ends_with('\n') && self.line.last() != Some(&i) {
            self.line.push(i);
        }
        text.clear();
    }

    fn feed(&mut self, chunks: &mut Buffer, chunk: Chunk) {
        let stream = chunk.stream;
        let mut plain = String::new();
        for ch in chunk.text.chars() {
            self.escape = match (self.escape, ch) {
                (Escape::Osc, '\x07') | (Escape::OscEnd, '\\' | '\x07') => Escape::Text,
                (Escape::Osc | Escape::OscEnd, '\x1b') => Escape::OscEnd,
                (Escape::Osc | Escape::OscEnd, _) => Escape::Osc,
                (_, '\x1b') => Escape::Start,
                (Escape::Start, '[') => Escape::Csi,
                (Escape::Start, ']' | 'P' | '^' | '_') => Escape::Osc,
                (Escape::Start, _) => Escape::Text,
                (Escape::Csi, '@'..='~') => Escape::Text,
                (Escape::Csi, _) => Escape::Csi,
                (Escape::Text, _) => {
                    if self.carriage && ch != '\n' {
                        self.flush(chunks, stream, &mut plain);
                        chunks.erase(&mut self.line);
                    }
                    self.carriage = ch == '\r';
                    if !ch.is_control() || matches!(ch, '\t' | '\n') {
                        plain.push(ch);
                    }
                    Escape::Text
                }
            };
        }
        self.flush(chunks, stream, &mut plain);
    }
}

/// Append output incrementally, retaining split escape state for each stream.
/// A log is the window's plain text view. Script output is never interpreted.
#[derive(Debug, Clone, Default)]
pub struct Log {
    chunks: Buffer,
    stdout: Parser,
    stderr: Parser,
}

impl Log {
    pub fn push(&mut self, chunk: Chunk) {
        match chunk.stream {
            Stream::Stdout => self.stdout.feed(&mut self.chunks, chunk),
            Stream::Stderr => self.stderr.feed(&mut self.chunks, chunk),
        }
    }

    pub fn chunks(&self) -> impl Iterator<Item = &Chunk> {
        self.chunks
            .parts
            .iter()
            .map(|p| &p.chunk)
            .filter(|chunk| !chunk.text.is_empty())
    }

    /// Acknowledge the latest display changes, retaining all output for copy.
    pub fn take_update(&mut self) -> Option<LogUpdate<'_>> {
        let (index, offset) = self.chunks.changed.take()?;
        let parts = &self.chunks.parts[index..];
        Some(LogUpdate {
            after: parts[0].start + offset,
            parts,
            offset,
        })
    }

    pub fn text(&self) -> String {
        self.chunks().map(|chunk| chunk.text.as_str()).collect()
    }
}

#[derive(Deserialize)]
pub(crate) struct Output {
    pub chunks: Vec<Chunk>,
    pub next: u64,
    pub job: Job,
}

#[derive(Deserialize)]
pub(crate) struct Listing {
    pub jobs: Vec<Job>,
}

#[derive(Debug)]
pub struct Jobs {
    pub computer: String,
    pub environment: String,
    pub screen: String,
    pub jobs: Vec<Job>,
    pub listed: bool,
    pub list_error: Option<String>,
    pub output_error: Option<String>,
    pub selected: Option<String>,
    pub output: Log,
    pub output_revision: u64,
    pub busy: bool,
    pub online: bool,
    pub(crate) next: u64,
    pub(crate) list_due: Option<u64>,
    pub(crate) read_due: Option<u64>,
    pub(crate) output_done: bool,
    follow: bool,
}

impl Jobs {
    pub(crate) fn new(computer: String, environment: String, screen: String) -> Self {
        Self {
            computer,
            environment,
            screen,
            jobs: vec![],
            listed: false,
            list_error: None,
            output_error: None,
            selected: None,
            output: Log::default(),
            output_revision: 0,
            busy: false,
            online: true,
            next: 0,
            list_due: None,
            read_due: None,
            output_done: false,
            follow: true,
        }
    }
    pub fn shown(&self) -> Option<&Job> {
        let id = self.selected.as_ref()?;
        self.jobs.iter().find(|j| &j.id == id)
    }
    pub fn running(&self) -> u64 {
        self.jobs.iter().filter(|j| j.running()).count() as u64
    }
    pub fn follows_end(&self) -> bool {
        self.follow
    }
    pub fn distance_from_end(&mut self, pixels: f32) {
        self.follow = pixels < 24.;
    }
    pub fn cursor(&self) -> u64 {
        self.next
    }

    pub(crate) fn select(&mut self, id: Option<String>) {
        self.selected = id;
        self.output = Log::default();
        self.next = 0;
        self.output_error = None;
        self.read_due = None;
        self.output_done = false;
        self.output_revision = self.output_revision.wrapping_add(1);
        self.follow = true;
    }

    pub(crate) fn replace(&mut self, listing: Listing) -> Result<bool, String> {
        let mut ids = HashSet::new();
        if listing
            .jobs
            .iter()
            .any(|j| !valid_id(&j.id) || !ids.insert(&j.id))
        {
            return Err(INVALID.into());
        }
        let select = self.selected.as_ref().is_none_or(|id| !ids.contains(id));
        self.jobs = listing.jobs;
        self.listed = true;
        self.list_error = None;
        if select {
            self.select(self.jobs.first().map(|job| job.id.clone()));
        }
        Ok(select)
    }

    pub(crate) fn update(&mut self, job: Job) {
        if let Some(known) = self.jobs.iter_mut().find(|j| j.id == job.id) {
            // A long-poll snapshot can be older than the Stop response.
            if known.running() || !job.running() {
                *known = job;
            }
        }
    }

    pub(crate) fn append(&mut self, id: &str, after: u64, output: Output) -> Result<bool, String> {
        if output.job.id != id
            || output.next < after
            || (output.next == after && !output.chunks.is_empty())
        {
            return Err(INVALID.into());
        }
        for chunk in output.chunks {
            self.output.push(chunk);
        }
        let advanced = output.next > after;
        self.next = output.next;
        self.output_done = !output.job.running() && self.next >= output.job.bytes;
        self.output_error = None;
        if advanced {
            self.output_revision = self.output_revision.wrapping_add(1);
        }
        self.update(output.job);
        Ok(advanced)
    }
}
