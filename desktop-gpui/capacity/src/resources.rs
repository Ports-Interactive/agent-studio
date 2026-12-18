//! Resource tracker samples are shared between the footer and the details dialog.
//! The host's WSL and graphics samplers remain the source of ownership and history.
use crate::{Job, Names, Owner};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SAMPLE_MS: u64 = 2_000;
pub const SPAN_MS: u64 = 600_000;
const SKIP_GAP_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    #[default]
    Compact,
    Bars,
    Button,
    Off,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Split {
    pub total: f64,
    pub studio: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub total: f64,
    pub used: f64,
    pub studio: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Process {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distribution: Option<String>,
    pub processes: u64,
    pub cpu: f64,
    pub memory: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_memory: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attribution {
    pub owner: Owner,
    pub studio: bool,
    pub processes: u64,
    pub cpu: f64,
    pub memory: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_memory: Option<f64>,
    pub ended: f64,
    pub programs: Vec<Process>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Engine {
    pub kind: String,
    pub utilization: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Adapter {
    pub name: String,
    pub utilization: f64,
    pub studio: f64,
    pub engines: Vec<Engine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_used: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_total: Option<f64>,
    pub studio_memory: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub owners: Vec<Attribution>,
    pub adapters: Vec<Adapter>,
}

pub type Sample = (u64, f64, f64, f64, f64, Option<f64>, Option<f64>);
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub at: u64,
    pub cores: u64,
    pub cpu: Split,
    pub memory: Memory,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<Split>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<Sample>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Details>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Column {
    #[default]
    Cpu,
    Memory,
    Gpu,
    GpuMemory,
}
impl Column {
    pub fn title(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Gpu => "GPU",
            Self::GpuMemory => "GPU memory",
        }
    }
    fn display(self, n: f64) -> String {
        match self {
            Self::Cpu | Self::Gpu => percent(n),
            _ => memory(n),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Meter {
    pub kind: Column,
    pub name: &'static str,
    pub value: String,
    pub total: f64,
    pub studio: f64,
    pub text: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ChartPoint {
    pub x: f64,
    pub total: f64,
    pub studio: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tile {
    pub kind: Column,
    pub total: String,
    pub studio: String,
    pub other: String,
    pub peak: String,
    pub runs: Vec<Vec<ChartPoint>>,
}

fn fraction(n: f64) -> f64 {
    if !n.is_finite() {
        0.
    } else {
        (n.clamp(0., 1.) * 10_000.).round() / 10_000.
    }
}
fn tenth(n: f64) -> String {
    // ECMAScript toFixed(1) rounds exact halfway cases away from zero.
    if n.fract() == 0.25 || n.fract() == 0.75 {
        format!("{:.1}", (n * 10.).round() / 10.)
    } else {
        format!("{n:.1}")
    }
}
pub fn percent(n: f64) -> String {
    if n <= 0. {
        "0%".into()
    } else if n < 0.1 {
        "<0.1%".into()
    } else if n < 10. {
        format!("{}%", tenth(n))
    } else {
        format!("{}%", n.round())
    }
}
pub fn memory(n: f64) -> String {
    let gb = n / 1073741824.;
    if gb >= 100. {
        format!("{} GB", gb.round())
    } else if gb >= 1. {
        format!("{} GB", tenth(gb))
    } else {
        format!("{} MB", (n / 1048576.).round())
    }
}

impl Engine {
    pub fn name(&self) -> String {
        match self.kind.as_str() {
            "VideoDecode" => "Video decode".into(),
            "VideoEncode" => "Video encode".into(),
            "VideoProcessing" => "Video processing".into(),
            "Cuda" => "CUDA".into(),
            other => {
                let mut out = String::new();
                let mut lower = false;
                for ch in other.chars() {
                    if lower && ch.is_ascii_uppercase() {
                        out.push(' ')
                    }
                    out.push(ch);
                    lower = ch.is_ascii_lowercase()
                }
                out
            }
        }
    }
}
impl Owner {
    pub fn id(&self) -> String {
        match self {
            Self::Chat { chat } => format!("chat:{chat}"),
            Self::Session { session } => format!("session:{session}"),
            Self::System(s) => s.clone(),
        }
    }
    pub fn resource_name(&self, names: &Names) -> String {
        match self {
            Self::System(k) if k == "app" => "App".into(),
            Self::System(k) if k == "user" => "Your programs".into(),
            _ => self.title(names),
        }
    }
    pub fn chat(&self) -> Option<&str> {
        match self {
            Self::Chat { chat } if Job::parse(chat).is_none() => Some(chat),
            _ => None,
        }
    }
}

pub trait Use {
    fn value(&self, column: Column) -> f64;
    fn display(&self, column: Column) -> String {
        column.display(self.value(column))
    }
    fn name(&self, names: &Names) -> String;
}
macro_rules! values {
    () => {
        fn value(&self, column: Column) -> f64 {
            match column {
                Column::Cpu => self.cpu,
                Column::Memory => self.memory,
                Column::Gpu => self.gpu.unwrap_or_default(),
                Column::GpuMemory => self.gpu_memory.unwrap_or_default(),
            }
        }
    };
}
impl Use for Process {
    values!();
    fn name(&self, _: &Names) -> String {
        self.name.clone()
    }
}
impl Use for Attribution {
    values!();
    fn name(&self, names: &Names) -> String {
        self.owner.resource_name(names)
    }
}
pub fn sorted<'a, T: Use + 'a>(
    rows: impl Iterator<Item = &'a T>,
    column: Column,
    names: &Names,
) -> Vec<&'a T> {
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by(|a, b| {
        for key in [column, Column::Cpu, Column::Memory] {
            let cmp = b.value(key).total_cmp(&a.value(key));
            if cmp != std::cmp::Ordering::Equal {
                return cmp;
            }
        }
        a.name(names)
            .to_lowercase()
            .cmp(&b.name(names).to_lowercase())
    });
    rows
}
impl Usage {
    pub fn parse(raw: Value) -> Option<Self> {
        let parsed: Self = serde_json::from_value(raw).ok()?;
        if let Some(details) = &parsed.details {
            for row in &details.owners {
                if let Owner::System(k) = &row.owner
                    && !matches!(k.as_str(), "app" | "user" | "system" | "wsl")
                {
                    return None;
                }
            }
        }
        Some(parsed)
    }
    pub fn columns(&self) -> &'static [Column] {
        if self.gpu.is_some() {
            &[Column::Cpu, Column::Memory, Column::Gpu, Column::GpuMemory]
        } else {
            &[Column::Cpu, Column::Memory]
        }
    }
    pub fn point(&self) -> Sample {
        (
            self.at,
            self.cpu.total,
            self.cpu.studio,
            self.memory.used,
            self.memory.studio,
            self.gpu.as_ref().map(|g| g.total),
            self.gpu.as_ref().map(|g| g.studio),
        )
    }
    fn totals(&self) -> impl Iterator<Item = (Column, f64, f64, f64)> {
        [
            (Column::Cpu, self.cpu.total, self.cpu.studio, 100.),
            (
                Column::Memory,
                self.memory.used,
                self.memory.studio,
                self.memory.total.max(1.),
            ),
        ]
        .into_iter()
        .chain(
            self.gpu
                .as_ref()
                .map(|g| (Column::Gpu, g.total, g.studio, 100.)),
        )
    }
    fn label(&self, kind: Column, total: f64) -> String {
        if kind == Column::Memory {
            format!("{} of {}", memory(total), memory(self.memory.total))
        } else {
            percent(total)
        }
    }
    pub fn meters(&self) -> Vec<Meter> {
        self.totals()
            .map(|(kind, total, studio, capacity)| {
                let name = if kind == Column::Memory {
                    "RAM"
                } else {
                    kind.title()
                };
                let value = format!("{}%", (total / capacity * 100.).round());
                let text = format!(
                    "{} {} · Agent Studio {}",
                    kind.title(),
                    self.label(kind, total),
                    kind.display(studio)
                );
                Meter {
                    kind,
                    name,
                    value,
                    total: fraction(total / capacity),
                    studio: fraction(studio.min(total) / capacity),
                    text,
                }
            })
            .collect()
    }
    pub fn tiles(&self, history: &[Sample]) -> Vec<Tile> {
        let now = history.last().map_or(0, |p| p.0);
        self.totals()
            .map(|(kind, total, studio, capacity)| {
                let mut peak: Option<f64> = None;
                let mut runs: Vec<Vec<ChartPoint>> = vec![];
                let mut previous = None;
                for &(at, cpu, cpu_app, ram, ram_app, gpu, gpu_app) in history {
                    if now.saturating_sub(at) > SPAN_MS {
                        continue;
                    }
                    let (whole, app) = match kind {
                        Column::Cpu => (cpu, cpu_app),
                        Column::Memory => (ram, ram_app),
                        _ => {
                            if let Some(g) = gpu {
                                (g, gpu_app.unwrap_or_default())
                            } else {
                                previous = None;
                                continue;
                            }
                        }
                    };
                    peak = Some(peak.map_or(whole, |old| old.max(whole)));
                    if previous.is_none_or(|p| at.saturating_sub(p) > SKIP_GAP_MS) {
                        runs.push(Vec::new())
                    }
                    let x = 1.0 - now.saturating_sub(at) as f64 / SPAN_MS as f64;
                    if let Some(run) = runs.last_mut() {
                        run.push(ChartPoint {
                            x,
                            total: fraction(whole / capacity),
                            studio: fraction(app.min(whole) / capacity),
                        })
                    }
                    previous = Some(at);
                }
                runs.retain(|run| run.len() > 1);
                Tile {
                    kind,
                    total: self.label(kind, total),
                    studio: kind.display(studio),
                    other: kind.display((total - studio).max(0.)),
                    peak: peak.map(|n| kind.display(n)).unwrap_or_default(),
                    runs,
                }
            })
            .collect()
    }
}

pub fn append(history: &mut Vec<Sample>, next: Sample) {
    if history.last().is_some_and(|last| last.0 >= next.0) {
        return;
    }
    let start = next.0.saturating_sub(SPAN_MS);
    let first = history.partition_point(|item| item.0 < start);
    history.drain(..first);
    history.push(next)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Read {
    pub history: bool,
    pub details: bool,
}

/// Single-flight sampler. A hidden or disabled client schedules no polls.
#[derive(Default)]
pub struct Tracker {
    pub current: Option<Usage>,
    pub history: Vec<Sample>,
    pub meters: Vec<Meter>,
    pub tiles: Vec<Tile>,
    enabled: bool,
    shown: bool,
    detailed: bool,
    in_flight: bool,
    again: bool,
    due: Option<u64>,
}

impl Tracker {
    pub fn due(&self) -> Option<u64> {
        self.due
    }
    pub fn observe(&mut self, now: u64, enabled: bool, shown: bool, detailed: bool) {
        let active = enabled && shown;
        if !active {
            self.due = None;
            self.again = false
        } else if !self.enabled || !self.shown || (!self.detailed && detailed) {
            self.due = Some(now)
        }
        if detailed
            && !self.detailed
            && let Some(usage) = &self.current
        {
            self.tiles = usage.tiles(&self.history)
        }
        if !detailed {
            self.tiles.clear()
        }
        self.enabled = enabled;
        self.shown = shown;
        self.detailed = detailed;
    }
    pub fn poll(&mut self, now: u64) -> Option<Read> {
        if self.due.is_none_or(|at| now < at) {
            return None;
        }
        if self.in_flight {
            self.again = true;
            self.due = None;
            return None;
        }
        self.in_flight = true;
        self.due = Some(now.saturating_add(SAMPLE_MS));
        Some(Read {
            history: self.current.is_none(),
            details: self.detailed,
        })
    }
    pub fn receive(&mut self, now: u64, value: Value) -> bool {
        if !std::mem::take(&mut self.in_flight) {
            return false;
        }
        if std::mem::take(&mut self.again) && self.enabled && self.shown {
            self.due = Some(now)
        }
        let Some(mut usage) = Usage::parse(value) else {
            return false;
        };
        if let Some(history) = usage.history.take() {
            self.history = history
        } else {
            append(&mut self.history, usage.point())
        }
        if self.detailed {
            self.tiles = usage.tiles(&self.history)
        }
        self.meters = usage.meters();
        self.current = Some(usage);
        true
    }
}
