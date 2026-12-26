//! What this computer's CPU, memory and GPU are doing, and how much of it is Agent Studio's, for
//! the tracker at the foot of the sidebar (requested 2026-12-16: "add a small CPU, memory and GPU
//! tracker on the side menu, also separate between what comes from Agent Studio (and it's agents,
//! commands, etc) and everything else, by clicking on it you can get full details").
//!
//! A shown desktop window asks every two seconds (`resource_usage`), and an ask reads the computer
//! at most once (`EVERY`): every process in one call (`machine::read_all`), the chats' job objects
//! (`jobs::Members`), the GPU's counters (`gpu`) and, every ten seconds while WSL chats have a CLI
//! running, the processes of their launches inside their distributions (`wsl-usage.sh`). Agent
//! Studio's are the app and its window, the CLIs it runs, and all that each chat's CLI starts, its
//! commands, servers and the programs they leave open included (`machine::Owners`), and the
//! commands of workflows; a chat's CPU is all its job ran, processes that ended between two
//! readings included. Everything else is the rest of the computer: the user's programs, the
//! system, WSL and sessions of Claude Code or Codex outside Agent Studio. Nothing reads the
//! computer while no window asks, and what is read stays in memory: the last ten minutes' totals,
//! for the details' charts.
pub mod gpu;

use crate::reservations::jobs::{Members, WslJob};
use crate::reservations::machine::{self, Owner, Owners, Process, Reading};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A reading at most this often; an ask in between is told the last.
const EVERY: Duration = Duration::from_millis(1_800);
/// A reading this old tells no longer how busy the computer is now: the window was hidden.
const STALE: Duration = Duration::from_secs(10);
/// Between the two readings an ask takes when it has none to measure from.
const FIRST_GAP: Duration = Duration::from_millis(500);
/// The totals the details' charts draw: ten minutes of readings two seconds apart.
const KEPT: usize = 300;
/// How often inside WSL, and for how long such a reading stands.
const WSL_EVERY: Duration = Duration::from_secs(10);
const WSL_FRESH: Duration = Duration::from_secs(30);

/// What a window is told.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    /// When the computer was read, in milliseconds since 1970.
    pub at: u64,
    pub cores: u32,
    /// In percent of the whole computer's CPU.
    pub cpu: Split,
    pub memory: Memory,
    /// In percent of its busiest engine's time, as Task Manager counts a GPU; none where the GPU
    /// cannot be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<Split>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<Point>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Details>,
}

/// All of a resource in use, and Agent Studio's part of it.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub struct Split {
    pub total: f64,
    pub studio: f64,
}

/// Memory, in bytes: all of it, in use, and Agent Studio's.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub struct Memory {
    pub total: u64,
    pub used: u64,
    pub studio: u64,
}

/// A reading's totals for a chart: when, the CPU and Agent Studio's part of it, the memory in use
/// and Agent Studio's, and the GPU and Agent Studio's part of it.
pub type Point = (u64, f64, f64, u64, u64, Option<f64>, Option<f64>);

/// Who uses the computer, and its GPUs.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Details {
    /// Agent Studio itself, each chat and workflow command, the user, the system, WSL and each
    /// session outside Agent Studio, with their programs.
    pub owners: Vec<OwnerUse>,
    pub adapters: Vec<AdapterUse>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OwnerUse {
    /// As reservations write it (`machine::owner_key`): "app", {"chat": id}, "user", "system",
    /// "wsl" or {"session": key}.
    pub owner: Value,
    /// Agent Studio's own.
    pub studio: bool,
    pub processes: usize,
    pub cpu: f64,
    pub memory: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_memory: Option<u64>,
    /// The part of its CPU that processes which ended between the readings used: what its jobs
    /// ran beyond its processes' own.
    pub ended: f64,
    pub programs: Vec<ProgramUse>,
}

/// A program's processes of one owner, together.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProgramUse {
    pub name: String,
    /// The WSL distribution its processes run in; none for this computer's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distribution: Option<String>,
    pub processes: usize,
    pub cpu: f64,
    pub memory: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_memory: Option<u64>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AdapterUse {
    pub name: String,
    /// In percent of its busiest engine's time, and Agent Studio's part of it.
    pub utilization: f64,
    pub studio: f64,
    /// Each kind of engine it has, by its busiest engine of that kind.
    pub engines: Vec<EngineUse>,
    /// Its own memory in use, all of it, and Agent Studio's, in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_used: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_total: Option<u64>,
    pub studio_memory: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct EngineUse {
    pub kind: String,
    pub utilization: f64,
}

/// A reading of the computer.
struct Taken {
    reading: Reading,
    members: Members,
    gpu: Option<gpu::Sample>,
    /// When, in milliseconds since 1970.
    clock: u64,
}

#[derive(Default)]
struct Inner {
    last: Option<Taken>,
    answer: Option<Answer>,
    history: VecDeque<Point>,
    #[cfg(windows)]
    gpu: Option<gpu::Counters>,
    #[cfg(windows)]
    gpu_opened: bool,
    adapters: Vec<gpu::Adapter>,
}

/// What this computer's resources do, read while a window asks.
#[derive(Default)]
pub struct Tracker {
    inner: Mutex<Inner>,
    wsl: Arc<Mutex<Wsl>>,
}

impl Tracker {
    /// What the computer does now, read again once the last reading is `EVERY` old while someone
    /// can see it (`seen`), with the kept totals (`history`) and who uses what (`details`) when
    /// asked; None where it cannot be read. Blocks: call it off the async threads.
    pub fn answer(
        &self,
        members: impl Fn() -> Members,
        seen: bool,
        history: bool,
        details: bool,
    ) -> Option<Answer> {
        let mut guard = self.inner.lock().ok()?;
        let inner = &mut *guard;
        let age = inner.last.as_ref().map(|t| t.reading.at.elapsed());
        if seen && age.is_none_or(|age| age >= EVERY) {
            if age.is_none_or(|age| age >= STALE) {
                // Nothing to measure from: a reading now, and another shortly.
                inner.last = take(inner, &members);
                inner.answer = None;
                std::thread::sleep(FIRST_GAP);
            }
            if let Some(taken) = take(inner, &members) {
                let wsl = self.wsl_uses();
                let found = inner.last.as_ref().and_then(|before| {
                    usage(before, &taken, &wsl, std::process::id(), &inner.adapters)
                });
                if let Some(answer) = found {
                    if inner.history.len() >= KEPT {
                        inner.history.pop_front();
                    }
                    inner.history.push_back(point(&answer));
                    inner.answer = Some(answer);
                }
                inner.last = Some(taken);
            }
        }
        let mut answer = inner.answer.clone()?;
        if history {
            answer.history = Some(inner.history.iter().copied().collect());
        }
        if !details {
            answer.details = None;
        }
        Some(answer)
    }

    /// Reads inside the distributions where `launches` run, at most every `WSL_EVERY` and one
    /// reading at a time in each, in the background: such a reading starts `wsl.exe`.
    pub fn read_wsl(&self, launches: Vec<WslJob>) {
        let Ok(mut wsl) = self.wsl.lock() else {
            return;
        };
        if launches.is_empty() {
            wsl.readings.clear();
            wsl.uses.clear();
            return;
        }
        if wsl.asked.is_some_and(|at| at.elapsed() < WSL_EVERY) {
            return;
        }
        wsl.asked = Some(Instant::now());
        let mut places: HashMap<String, Vec<WslJob>> = HashMap::new();
        for launch in launches {
            places
                .entry(launch.distribution.clone())
                .or_default()
                .push(launch);
        }
        // Distributions with no launch left keep nothing.
        wsl.readings
            .retain(|distribution, _| places.contains_key(distribution));
        for (distribution, launches) in places {
            if !wsl.reading.insert(distribution.clone()) {
                continue;
            }
            let state = self.wsl.clone();
            crate::runtime::spawn(async move {
                let jobs: Vec<String> = launches.iter().map(|l| l.job.clone()).collect();
                let output = crate::reservations::programs::in_wsl(
                    &distribution,
                    include_str!("resources/wsl-usage.sh"),
                    &jobs,
                )
                .await;
                let at = Instant::now();
                let Ok(mut guard) = state.lock() else {
                    return;
                };
                let wsl = &mut *guard;
                wsl.reading.remove(&distribution);
                // A distribution that does not answer is not read: its uses go stale.
                let Some(output) = output else {
                    return;
                };
                let reading = parse_wsl(&output, at);
                let before = wsl.readings.insert(distribution.clone(), reading);
                let reading = &wsl.readings[&distribution];
                let mut found: HashMap<String, WslUse> = HashMap::new();
                for launch in &launches {
                    let one = wsl_use(before.as_ref(), reading, &launch.job, &distribution);
                    let entry =
                        found
                            .entry(launch.conversation.clone())
                            .or_insert_with(|| WslUse {
                                distribution: distribution.clone(),
                                cores: Some(0.0),
                                memory: 0,
                                processes: 0,
                            });
                    entry.cores = entry.cores.zip(one.cores).map(|(a, b)| a + b);
                    entry.memory += one.memory;
                    entry.processes += one.processes;
                }
                for (conversation, found) in found {
                    wsl.uses.insert(conversation, (at, found));
                }
            });
        }
    }

    /// What WSL chats used inside their distributions, from readings that still stand.
    fn wsl_uses(&self) -> HashMap<String, WslUse> {
        let Ok(mut wsl) = self.wsl.lock() else {
            return HashMap::new();
        };
        wsl.uses.retain(|_, (at, _)| at.elapsed() < WSL_FRESH);
        wsl.uses
            .iter()
            .map(|(conversation, (_, found))| (conversation.clone(), found.clone()))
            .collect()
    }
}

/// Reads the computer, its GPU and the chats' jobs.
fn take(inner: &mut Inner, members: &impl Fn() -> Members) -> Option<Taken> {
    // The jobs first, so that what they ran is no later than the processes read after them.
    let members = members();
    let reading = machine::read_all()?;
    let clock = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    #[cfg(windows)]
    let gpu = {
        if !inner.gpu_opened {
            inner.gpu_opened = true;
            inner.gpu = gpu::Counters::open();
        }
        let sample = inner.gpu.as_mut().and_then(gpu::Counters::read);
        if let (Some(counters), Some(sample)) = (inner.gpu.as_mut(), sample.as_ref()) {
            let seen: HashSet<&String> = sample
                .engines
                .iter()
                .map(|(_, engine, _)| &engine.adapter)
                .chain(sample.used.keys())
                .collect();
            inner.adapters = counters.adapters(seen.into_iter()).to_vec();
        }
        sample
    };
    #[cfg(not(windows))]
    let gpu = {
        let _ = &inner;
        None
    };
    Some(Taken {
        reading,
        members,
        gpu,
        clock,
    })
}

fn point(answer: &Answer) -> Point {
    (
        answer.at,
        answer.cpu.total,
        answer.cpu.studio,
        answer.memory.used,
        answer.memory.studio,
        answer.gpu.map(|g| g.total),
        answer.gpu.map(|g| g.studio),
    )
}

fn round(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// Agent Studio's own: the app, and each chat's or workflow command's processes.
fn studio(owner: &Owner) -> bool {
    matches!(owner, Owner::App | Owner::Chat(_))
}

/// What an owner or a program used between two readings.
#[derive(Default)]
struct Used {
    processes: usize,
    /// Of its processes, in percent of the computer.
    cpu: f64,
    /// Of its processes outside the jobs whose times were read.
    outside: f64,
    memory: u64,
    gpu: HashMap<gpu::Engine, f64>,
    gpu_memory: u64,
}

fn busiest(engines: &HashMap<gpu::Engine, f64>) -> Option<f64> {
    engines
        .values()
        .copied()
        .max_by(f64::total_cmp)
        .map(|v| v.min(100.0))
}

/// How the computer was used between two readings, `app` being this app's process. `wsl` is what
/// WSL chats used inside their distributions, which WSL's virtual machine ran for them, and
/// `adapters` the GPUs DXGI names.
fn usage(
    before: &Taken,
    after: &Taken,
    wsl: &HashMap<String, WslUse>,
    app: u32,
    adapters: &[gpu::Adapter],
) -> Option<Answer> {
    let (b, a) = (&before.reading, &after.reading);
    let seconds = a.at.saturating_duration_since(b.at).as_secs_f64();
    let total_ms = a.total_ms.checked_sub(b.total_ms).filter(|t| *t > 0)?;
    if seconds <= 0.0 {
        return None;
    }
    let cores = a.cores.max(1);
    // The CPU time the computer had between them, in milliseconds.
    let capacity = seconds * 1000.0 * f64::from(cores);
    let percent = |ms: f64| ms * 100.0 / capacity;
    let cpu_total = (a.busy_ms.saturating_sub(b.busy_ms).min(total_ms) as f64 * 100.0
        / total_ms as f64)
        .clamp(0.0, 100.0);
    let owners = Owners::new(a, &after.members, app);
    let index: HashMap<u32, &Process> = a.processes.iter().map(|p| (p.pid, p)).collect();
    let earlier: HashMap<u32, &Process> = b.processes.iter().map(|p| (p.pid, p)).collect();

    // A chat's jobs tell all they ran, processes that ended between the readings included, where
    // the same CLI ran in both.
    let mut jobs: HashMap<String, f64> = HashMap::new();
    let mut timed: HashSet<u32> = HashSet::new();
    for (root, job) in &after.members.jobs {
        let (Some(conversation), Some(last)) =
            (after.members.roots.get(root), before.members.jobs.get(root))
        else {
            continue;
        };
        let same = before.members.roots.get(root) == Some(conversation)
            && index
                .get(root)
                .zip(earlier.get(root))
                .is_some_and(|(now, then)| now.began == then.began && now.began != 0);
        if !same {
            continue;
        }
        *jobs.entry(conversation.clone()).or_default() +=
            percent(job.cpu_ms.saturating_sub(last.cpu_ms) as f64);
        timed.extend(job.pids.iter().copied());
    }

    let mut by_owner: HashMap<Owner, Used> = HashMap::new();
    let mut by_program: HashMap<(Owner, String, Option<String>), Used> = HashMap::new();
    for process in &a.processes {
        let used = match earlier.get(&process.pid) {
            Some(then) if then.began == process.began => process.cpu_ms.saturating_sub(then.cpu_ms),
            // It began since the reading before, all its time with it.
            _ if process.began != 0 => process.cpu_ms,
            _ => 0,
        };
        let cpu = percent(used as f64);
        let owner = owners.of(process.pid);
        let outside = !timed.contains(&process.pid);
        for used in [
            by_owner.entry(owner.clone()).or_default(),
            by_program
                .entry((owner.clone(), process.name.clone(), None))
                .or_default(),
        ] {
            used.processes += 1;
            used.cpu += cpu;
            if outside {
                used.outside += cpu;
            }
            used.memory += process.private;
        }
    }

    // What WSL's virtual machine ran for WSL chats is theirs: the readings inside it tell how
    // much, which never takes more than the machine used meanwhile.
    let mut chats: Vec<(&String, &WslUse)> = wsl.iter().collect();
    chats.sort_by(|x, y| x.0.cmp(y.0));
    for (conversation, found) in chats {
        let machine = by_owner.entry(Owner::Wsl).or_default();
        let cpu = found
            .cores
            .map_or(0.0, |cores| cores * 100.0 / f64::from(cores_of(a)))
            .min(machine.cpu)
            .max(0.0);
        let memory = found.memory.min(machine.memory);
        machine.cpu -= cpu;
        machine.outside = (machine.outside - cpu).max(0.0);
        machine.memory -= memory;
        if let Some(program) = by_program
            .iter_mut()
            .filter(|((owner, _, _), _)| *owner == Owner::Wsl)
            .max_by(|x, y| x.1.cpu.total_cmp(&y.1.cpu))
            .map(|(_, used)| used)
        {
            program.cpu = (program.cpu - cpu).max(0.0);
            program.memory = program.memory.saturating_sub(memory);
        }
        let owner = Owner::Chat(conversation.clone());
        for used in [
            by_owner.entry(owner.clone()).or_default(),
            by_program
                .entry((
                    owner,
                    found.distribution.clone(),
                    Some(found.distribution.clone()),
                ))
                .or_default(),
        ] {
            used.processes += found.processes;
            used.cpu += cpu;
            used.outside += cpu;
            used.memory += memory;
        }
    }

    // Each owner's CPU: a chat's is what its jobs ran and its processes outside them did.
    let cpu_of = |owner: &Owner, used: &Used| match owner {
        Owner::Chat(conversation) => jobs
            .get(conversation)
            .map_or(used.cpu, |timed| (timed + used.outside).max(used.cpu)),
        _ => used.cpu,
    };

    // The GPU, by engine: an owner's use of a GPU is that of its busiest engine.
    let mut gpu = None;
    let mut adapter_uses = vec![];
    if let Some(sample) = &after.gpu {
        let mut engines: HashMap<gpu::Engine, f64> = HashMap::new();
        let mut studio_engines: HashMap<gpu::Engine, f64> = HashMap::new();
        for (pid, engine, share) in &sample.engines {
            let owner = owners.of(*pid);
            let name = index.get(pid).map(|p| p.name.clone()).unwrap_or_default();
            *engines.entry(engine.clone()).or_default() += share;
            if studio(&owner) {
                *studio_engines.entry(engine.clone()).or_default() += share;
            }
            for used in [
                by_owner.entry(owner.clone()).or_default(),
                by_program.entry((owner, name, None)).or_default(),
            ] {
                *used.gpu.entry(engine.clone()).or_default() += share;
            }
        }
        let mut studio_memory: HashMap<&String, u64> = HashMap::new();
        for (pid, adapter, bytes) in &sample.memory {
            let owner = owners.of(*pid);
            let name = index.get(pid).map(|p| p.name.clone()).unwrap_or_default();
            if studio(&owner) {
                *studio_memory.entry(adapter).or_default() += bytes;
            }
            for used in [
                by_owner.entry(owner.clone()).or_default(),
                by_program.entry((owner, name, None)).or_default(),
            ] {
                used.gpu_memory += bytes;
            }
        }
        // The GPU's use is its busiest engine's, of which Agent Studio's part is its own share.
        let top = engines.iter().max_by(|x, y| x.1.total_cmp(y.1));
        let total = top.map_or(0.0, |(_, share)| share.min(100.0));
        let ours = top.map_or(0.0, |(engine, _)| {
            studio_engines.get(engine).copied().unwrap_or_default()
        });
        gpu = Some(Split {
            total: round(total),
            studio: round(ours.min(total)),
        });
        // Each GPU DXGI names, and any other the counters saw at work.
        let mut luids: Vec<String> = adapters.iter().map(|a| a.luid.clone()).collect();
        for engine in engines.keys() {
            if !luids.contains(&engine.adapter) {
                luids.push(engine.adapter.clone());
            }
        }
        for luid in luids {
            let named = adapters.iter().find(|a| a.luid == luid);
            let own: Vec<(&gpu::Engine, f64)> = engines
                .iter()
                .filter(|(engine, _)| engine.adapter == luid)
                .map(|(engine, share)| (engine, *share))
                .collect();
            let top = own.iter().max_by(|x, y| x.1.total_cmp(&y.1));
            let utilization = top.map_or(0.0, |(_, share)| share.min(100.0));
            let ours = top.map_or(0.0, |(engine, _)| {
                studio_engines.get(*engine).copied().unwrap_or_default()
            });
            let mut kinds: Vec<EngineUse> = vec![];
            for (engine, share) in &own {
                let share = share.min(100.0);
                match kinds.iter_mut().find(|k| k.kind == engine.kind) {
                    Some(kind) => kind.utilization = kind.utilization.max(share),
                    None => kinds.push(EngineUse {
                        kind: engine.kind.clone(),
                        utilization: share,
                    }),
                }
            }
            for kind in &mut kinds {
                kind.utilization = round(kind.utilization);
            }
            kinds.sort_by(|x, y| y.utilization.total_cmp(&x.utilization));
            let used = sample.used.get(&luid).copied();
            adapter_uses.push(AdapterUse {
                name: named.map_or_else(|| "GPU".to_string(), |a| a.name.clone()),
                utilization: round(utilization),
                studio: round(ours.min(utilization)),
                engines: kinds,
                memory_used: used,
                memory_total: named.map(|a| a.memory).filter(|m| *m > 0),
                studio_memory: studio_memory
                    .get(&luid)
                    .copied()
                    .unwrap_or_default()
                    .min(used.unwrap_or(u64::MAX)),
            });
        }
        // The GPUs with their own memory first, the busiest of them first.
        adapter_uses.sort_by(|x, y| {
            y.memory_total
                .unwrap_or_default()
                .cmp(&x.memory_total.unwrap_or_default())
                .then(y.utilization.total_cmp(&x.utilization))
        });
    }

    let used_memory = a.memory_total.saturating_sub(a.memory_available);
    let mut cpu_studio = 0.0;
    let mut memory_studio = 0;
    for (owner, used) in &by_owner {
        if studio(owner) {
            cpu_studio += cpu_of(owner, used);
            memory_studio += used.memory;
        }
    }
    let with_gpu = after.gpu.is_some();
    let mut programs: HashMap<Owner, Vec<ProgramUse>> = HashMap::new();
    for ((owner, name, distribution), used) in by_program {
        if name.is_empty() && distribution.is_none() && used.processes == 0 {
            continue;
        }
        programs.entry(owner).or_default().push(ProgramUse {
            name,
            distribution,
            processes: used.processes,
            cpu: round(used.cpu),
            memory: used.memory,
            gpu: with_gpu.then(|| round(busiest(&used.gpu).unwrap_or_default())),
            gpu_memory: with_gpu.then_some(used.gpu_memory),
        });
    }
    let mut owner_uses: Vec<OwnerUse> = by_owner
        .iter()
        .filter(|(_, used)| used.processes > 0 || used.cpu > 0.0)
        .map(|(owner, used)| {
            let cpu = cpu_of(owner, used);
            let mut list = programs.remove(owner).unwrap_or_default();
            list.sort_by(|x, y| {
                y.cpu
                    .total_cmp(&x.cpu)
                    .then(y.memory.cmp(&x.memory))
                    .then(x.name.cmp(&y.name))
            });
            OwnerUse {
                owner: machine::owner_key(owner),
                studio: studio(owner),
                processes: used.processes,
                cpu: round(cpu),
                memory: used.memory,
                gpu: with_gpu.then(|| round(busiest(&used.gpu).unwrap_or_default())),
                gpu_memory: with_gpu.then_some(used.gpu_memory),
                ended: round((cpu - used.cpu).max(0.0)),
                programs: list,
            }
        })
        .collect();
    owner_uses.sort_by(|x, y| {
        y.studio
            .cmp(&x.studio)
            .then(y.cpu.total_cmp(&x.cpu))
            .then(y.memory.cmp(&x.memory))
    });
    Some(Answer {
        at: after.clock,
        cores,
        cpu: Split {
            total: round(cpu_total),
            studio: round(cpu_studio.min(cpu_total)),
        },
        memory: Memory {
            total: a.memory_total,
            used: used_memory,
            studio: memory_studio.min(used_memory),
        },
        gpu,
        history: None,
        details: Some(Details {
            owners: owner_uses,
            adapters: adapter_uses,
        }),
    })
}

fn cores_of(reading: &Reading) -> u32 {
    reading.cores.max(1)
}

/// Readings inside WSL distributions, and what WSL chats used there.
#[derive(Default)]
struct Wsl {
    /// The last reading of each distribution.
    readings: HashMap<String, WslReading>,
    /// What each chat used there, from the last two readings, and when the last was taken.
    uses: HashMap<String, (Instant, WslUse)>,
    /// The distributions read now.
    reading: HashSet<String>,
    /// When readings last began.
    asked: Option<Instant>,
}

/// What a chat used inside a WSL distribution.
#[derive(Clone, Debug, PartialEq)]
pub struct WslUse {
    pub distribution: String,
    /// Cores its processes kept busy since the reading before, where both read them.
    pub cores: Option<f64>,
    /// Its processes' private memory, in bytes.
    pub memory: u64,
    pub processes: usize,
}

/// A reading inside a WSL distribution (`wsl-usage.sh`).
#[derive(Clone, Debug)]
struct WslReading {
    at: Instant,
    /// Clock ticks a second, and bytes a page.
    tick: f64,
    page: u64,
    processes: Vec<WslProcess>,
}
#[derive(Clone, Debug, PartialEq)]
struct WslProcess {
    job: String,
    pid: u32,
    parent: u32,
    start: u64,
    /// CPU ticks it used, and those of the children that ended and it waited for.
    ticks: u64,
    children: u64,
    pages: u64,
}

fn parse_wsl(output: &str, at: Instant) -> WslReading {
    let mut reading = WslReading {
        at,
        tick: 100.0,
        page: 4096,
        processes: vec![],
    };
    for line in output.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        match fields.as_slice() {
            ["meta", tick, page] => {
                if let (Ok(tick), Ok(page)) = (tick.parse::<f64>(), page.parse::<u64>()) {
                    reading.tick = tick.max(1.0);
                    reading.page = page.max(1);
                }
            }
            ["p", job, pid, parent, start, ticks, children, pages] => {
                let number = |field: &str| field.parse::<i64>().ok();
                if let (Some(pid), Some(parent), Some(start), Some(ticks), Some(children)) = (
                    number(pid),
                    number(parent),
                    number(start),
                    number(ticks),
                    number(children),
                ) {
                    reading.processes.push(WslProcess {
                        job: job.to_string(),
                        pid: pid.max(0) as u32,
                        parent: parent.max(0) as u32,
                        start: start.max(0) as u64,
                        ticks: ticks.max(0) as u64,
                        children: children.max(0) as u64,
                        pages: number(pages).unwrap_or(0).max(0) as u64,
                    });
                }
            }
            _ => {}
        }
    }
    reading
}

/// What a launch's processes used inside its distribution: their memory now, and the cores they
/// kept busy since the reading before, from the CPU time of its processes and of the children
/// they waited for. A process that ended moved its time to the process that waited for it, which
/// the reading before kept counting where that process still runs, its own or an ancestor's; one
/// whose time went elsewhere leaves its last part uncounted. The first reading of a launch tells
/// no cores.
fn wsl_use(
    before: Option<&WslReading>,
    after: &WslReading,
    job: &str,
    distribution: &str,
) -> WslUse {
    let now: Vec<&WslProcess> = after.processes.iter().filter(|p| p.job == job).collect();
    let memory = now.iter().map(|p| p.pages * after.page).sum();
    let cores = before.and_then(|before| {
        let then: Vec<&WslProcess> = before.processes.iter().filter(|p| p.job == job).collect();
        if then.is_empty() {
            return None;
        }
        let seconds = after.at.saturating_duration_since(before.at).as_secs_f64();
        if seconds <= 0.0 {
            return None;
        }
        let running: HashSet<(u32, u64)> = now.iter().map(|p| (p.pid, p.start)).collect();
        let earlier: HashMap<u32, &WslProcess> = then.iter().map(|p| (p.pid, *p)).collect();
        let kept = |process: &WslProcess| {
            let mut current = process;
            for _ in 0..256 {
                if running.contains(&(current.pid, current.start)) {
                    return true;
                }
                match earlier.get(&current.parent) {
                    Some(parent) if parent.pid != current.pid => current = parent,
                    _ => return false,
                }
            }
            false
        };
        let total = |p: &WslProcess| p.ticks + p.children;
        let ticks_now: u64 = now.iter().map(|p| total(p)).sum();
        let ticks_then: u64 = then.iter().filter(|p| kept(p)).map(|p| total(p)).sum();
        Some(ticks_now.saturating_sub(ticks_then) as f64 / before.tick / seconds)
    });
    WslUse {
        distribution: distribution.to_string(),
        cores,
        memory,
        processes: now.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reservations::jobs::JobTime;

    fn process(pid: u32, parent: u32, name: &str, cpu_ms: u64, private: u64) -> Process {
        Process {
            pid,
            parent,
            name: name.into(),
            cpu_ms,
            memory: private * 2,
            private,
            began: u64::from(pid),
            system: false,
            wants: None,
        }
    }
    fn taken(
        at: Instant,
        busy_ms: u64,
        total_ms: u64,
        processes: Vec<Process>,
        members: Members,
    ) -> Taken {
        Taken {
            reading: Reading {
                at,
                busy_ms,
                total_ms,
                memory_total: 64 << 30,
                memory_available: 40 << 30,
                commit_available: None,
                cores: 4,
                processes,
            },
            members,
            gpu: None,
            clock: 1_000,
        }
    }
    fn owner(answer: &Answer, key: Value) -> &OwnerUse {
        answer
            .details
            .as_ref()
            .unwrap()
            .owners
            .iter()
            .find(|o| o.owner == key)
            .unwrap_or_else(|| panic!("no {key} in {answer:#?}"))
    }

    /// Agent Studio's part is the app, its window and every chat's processes; a chat's CPU is all
    /// its job ran, processes that began and ended between the readings included.
    #[test]
    fn agent_studio_s_part_is_the_app_its_window_and_every_chat_s_work() {
        let start = Instant::now();
        let members = |job_ms: u64| Members {
            chats: HashMap::from([(11, "chat-a".to_string()), (12, "chat-a".to_string())]),
            roots: HashMap::from([(11, "chat-a".to_string())]),
            jobs: HashMap::from([(
                11,
                JobTime {
                    pids: vec![11, 12],
                    cpu_ms: job_ms,
                },
            )]),
            ..Default::default()
        };
        let processes = |app: u64, webview: u64, cli: u64, cargo: u64, chrome: u64| {
            vec![
                process(1, 0, "explorer.exe", 0, 100 << 20),
                process(10, 1, "agent-studio.exe", app, 300 << 20),
                process(14, 10, "msedgewebview2.exe", webview, 200 << 20),
                process(11, 10, "claude.exe", cli, 400 << 20),
                process(12, 11, "cargo.exe", cargo, 1 << 30),
                process(20, 1, "chrome.exe", chrome, 2 << 30),
            ]
        };
        let before = taken(start, 0, 8_000, processes(0, 0, 0, 0, 0), members(0));
        // Two seconds on four cores: 8,000 ms of CPU time, 4,000 of it busy. The chat's job ran
        // 2,400 ms: 200 of its CLI, 1,000 of cargo and 1,200 of compilers that already ended.
        let after = taken(
            start + Duration::from_secs(2),
            4_000,
            16_000,
            processes(400, 200, 200, 1_000, 800),
            members(2_400),
        );
        let answer = usage(&before, &after, &HashMap::new(), 10, &[]).unwrap();
        assert_eq!(answer.cpu.total, 50.0);
        // The app 5%, its window 2.5% and the chat 30% of the computer.
        assert_eq!(answer.cpu.studio, 37.5);
        let chat = owner(&answer, json_chat("chat-a"));
        assert!(chat.studio);
        assert_eq!(chat.cpu, 30.0);
        assert_eq!(chat.ended, 15.0);
        assert_eq!(chat.processes, 2);
        assert_eq!(chat.memory, (400 << 20) + (1 << 30));
        assert_eq!(chat.programs[0].name, "cargo.exe");
        assert_eq!(chat.programs[0].cpu, 12.5);
        let app = owner(&answer, Value::from("app"));
        assert_eq!(app.cpu, 7.5);
        assert_eq!(app.processes, 2);
        let user = owner(&answer, Value::from("user"));
        assert!(!user.studio);
        assert_eq!(user.cpu, 10.0);
        // Memory in use is the computer's; Agent Studio's is its processes' private memory.
        assert_eq!(answer.memory.used, 24 << 30);
        assert_eq!(
            answer.memory.studio,
            (300 << 20) + (200 << 20) + (400 << 20) + (1 << 30)
        );
        // Agent Studio's own first.
        let owners = &answer.details.as_ref().unwrap().owners;
        assert!(owners[0].studio && owners[1].studio && !owners[2].studio);
        assert_eq!(answer.gpu, None);
    }

    fn json_chat(id: &str) -> Value {
        serde_json::json!({ "chat": id })
    }

    /// A process that began between the readings used all its time since; one whose id a later
    /// process took counts from its own start; a chat whose CLI changed is measured by its
    /// processes.
    #[test]
    fn new_processes_count_from_their_start_and_changed_clis_by_their_processes() {
        let start = Instant::now();
        let members = Members {
            chats: HashMap::from([(11, "chat-a".to_string())]),
            roots: HashMap::from([(11, "chat-a".to_string())]),
            jobs: HashMap::from([(
                11,
                JobTime {
                    pids: vec![11],
                    cpu_ms: 4_000,
                },
            )]),
            ..Default::default()
        };
        let mut cli = process(11, 10, "claude.exe", 100, 1 << 20);
        let before = taken(
            start,
            0,
            8_000,
            vec![process(10, 1, "agent-studio.exe", 0, 0), cli.clone()],
            members.clone(),
        );
        // The CLI's id now belongs to a later process.
        cli.began = 99;
        cli.cpu_ms = 400;
        let after = taken(
            start + Duration::from_secs(2),
            2_000,
            16_000,
            vec![
                process(10, 1, "agent-studio.exe", 0, 0),
                cli,
                process(30, 1, "node.exe", 800, 1 << 20),
            ],
            members,
        );
        let answer = usage(&before, &after, &HashMap::new(), 10, &[]).unwrap();
        // 400 ms of the new CLI: its job's time is not compared with another CLI's.
        assert_eq!(owner(&answer, json_chat("chat-a")).cpu, 5.0);
        // 800 ms of a program that began between the readings.
        assert_eq!(owner(&answer, Value::from("user")).cpu, 10.0);
    }

    /// The GPU's use is its busiest engine's, and Agent Studio's part its own share of that
    /// engine; each owner and program shows its own busiest engine, each GPU its engines by kind.
    #[test]
    fn the_gpu_is_its_busiest_engine_and_agent_studio_s_part_its_share_of_it() {
        let start = Instant::now();
        let engine = |index: u32, kind: &str| gpu::Engine {
            adapter: "0x00000000_0x00012923".into(),
            phys: 0,
            index,
            kind: kind.into(),
        };
        let members = Members {
            chats: HashMap::from([(11, "game".to_string())]),
            roots: HashMap::from([(11, "game".to_string())]),
            ..Default::default()
        };
        let processes = vec![
            process(10, 1, "agent-studio.exe", 0, 0),
            process(14, 10, "msedgewebview2.exe", 0, 0),
            process(11, 10, "Game.exe", 0, 0),
            process(20, 1, "chrome.exe", 0, 0),
            process(30, 1, "obs64.exe", 0, 0),
        ];
        let before = taken(start, 0, 8_000, processes.clone(), members.clone());
        let mut after = taken(
            start + Duration::from_secs(2),
            0,
            16_000,
            processes,
            members,
        );
        after.gpu = Some(gpu::Sample {
            engines: vec![
                (11, engine(0, "3D"), 40.0),
                (14, engine(0, "3D"), 5.0),
                (20, engine(0, "3D"), 15.0),
                // Another engine, busier for one program, less busy in all.
                (30, engine(4, "VideoEncode"), 30.0),
                (11, engine(1, "Copy"), 2.0),
            ],
            memory: vec![
                (11, "0x00000000_0x00012923".into(), 6 << 30),
                (20, "0x00000000_0x00012923".into(), 1 << 30),
            ],
            used: HashMap::from([("0x00000000_0x00012923".into(), 9 << 30)]),
        });
        let adapters = [gpu::Adapter {
            luid: "0x00000000_0x00012923".into(),
            name: "NVIDIA GeForce RTX 5080".into(),
            memory: 16 << 30,
        }];
        let answer = usage(&before, &after, &HashMap::new(), 10, &adapters).unwrap();
        assert_eq!(
            answer.gpu,
            Some(Split {
                total: 60.0,
                studio: 45.0
            })
        );
        assert_eq!(owner(&answer, json_chat("game")).gpu, Some(40.0));
        assert_eq!(owner(&answer, json_chat("game")).gpu_memory, Some(6 << 30));
        let user = owner(&answer, Value::from("user"));
        assert_eq!(user.gpu, Some(30.0));
        let obs = user
            .programs
            .iter()
            .find(|p| p.name == "obs64.exe")
            .unwrap();
        assert_eq!(obs.gpu, Some(30.0));
        let card = &answer.details.as_ref().unwrap().adapters[0];
        assert_eq!(card.name, "NVIDIA GeForce RTX 5080");
        assert_eq!(card.utilization, 60.0);
        assert_eq!(card.studio, 45.0);
        assert_eq!(card.memory_used, Some(9 << 30));
        assert_eq!(card.memory_total, Some(16 << 30));
        assert_eq!(card.studio_memory, 6 << 30);
        assert_eq!(
            card.engines,
            [
                EngineUse {
                    kind: "3D".into(),
                    utilization: 60.0
                },
                EngineUse {
                    kind: "VideoEncode".into(),
                    utilization: 30.0
                },
                EngineUse {
                    kind: "Copy".into(),
                    utilization: 2.0
                },
            ]
        );
    }

    /// What WSL's virtual machine ran for WSL chats moves to them, never more than it ran.
    #[test]
    fn wsl_s_machine_gives_wsl_chats_what_it_ran_for_them() {
        let start = Instant::now();
        let mut vm = process(40, 4, "vmmemWSL", 0, 6 << 30);
        vm.system = true;
        let members = Members {
            chats: HashMap::from([(11, "linux".to_string())]),
            roots: HashMap::from([(11, "linux".to_string())]),
            ..Default::default()
        };
        let processes = |vm_ms: u64| {
            let mut machine = vm.clone();
            machine.cpu_ms = vm_ms;
            vec![
                process(10, 1, "agent-studio.exe", 0, 0),
                process(11, 10, "wsl.exe", 0, 1 << 20),
                machine,
            ]
        };
        let before = taken(start, 0, 8_000, processes(0), members.clone());
        // The machine ran 3,200 ms: 40% of four cores over two seconds.
        let after = taken(
            start + Duration::from_secs(2),
            3_200,
            16_000,
            processes(3_200),
            members,
        );
        let wsl = |cores: f64, memory: u64| {
            HashMap::from([(
                "linux".to_string(),
                WslUse {
                    distribution: "Ubuntu".into(),
                    cores: Some(cores),
                    memory,
                    processes: 12,
                },
            )])
        };
        // Its chat kept one core busy: a quarter of the computer.
        let answer = usage(&before, &after, &wsl(1.0, 2 << 30), 10, &[]).unwrap();
        let chat = owner(&answer, json_chat("linux"));
        assert_eq!(chat.cpu, 25.0);
        assert_eq!(chat.memory, (1 << 20) + (2 << 30));
        assert_eq!(chat.processes, 13);
        let inside = chat
            .programs
            .iter()
            .find(|p| p.distribution.is_some())
            .unwrap();
        assert_eq!(inside.name, "Ubuntu");
        assert_eq!(inside.processes, 12);
        let machine = owner(&answer, Value::from("wsl"));
        assert_eq!(machine.cpu, 15.0);
        assert_eq!(machine.memory, 4 << 30);
        assert_eq!(answer.cpu.studio, 25.0);
        // Never more than the machine itself ran.
        let answer = usage(&before, &after, &wsl(3.0, 9 << 30), 10, &[]).unwrap();
        assert_eq!(owner(&answer, json_chat("linux")).cpu, 40.0);
        assert_eq!(owner(&answer, Value::from("wsl")).cpu, 0.0);
        assert_eq!(owner(&answer, Value::from("wsl")).memory, 0);
    }

    #[test]
    fn readings_too_close_or_out_of_order_tell_nothing() {
        let start = Instant::now();
        let one = taken(start, 0, 8_000, vec![], Members::default());
        let same = taken(start, 0, 8_000, vec![], Members::default());
        assert!(usage(&one, &same, &HashMap::new(), 10, &[]).is_none());
        let later = taken(
            start + Duration::from_secs(2),
            0,
            4_000,
            vec![],
            Members::default(),
        );
        assert!(usage(&one, &later, &HashMap::new(), 10, &[]).is_none());
    }

    fn wsl_process(pid: u32, parent: u32, ticks: u64, children: u64) -> String {
        format!("p job-1 {pid} {parent} {pid}0 {ticks} {children} 100")
    }

    /// A launch's processes inside WSL count their own time and that of the children they waited
    /// for, a child that ended between the readings once.
    #[test]
    fn a_wsl_launch_s_cores_count_each_process_once() {
        let start = Instant::now();
        let reading = |at, lines: &[String]| {
            parse_wsl(
                &format!(
                    "meta 100 4096\n{}\np other 9 1 90 5000 0 100\n",
                    lines.join("\n")
                ),
                at,
            )
        };
        // The CLI (2), its shell (3) and a compiler (4) the shell runs.
        let before = reading(
            start,
            &[
                wsl_process(2, 1, 100, 0),
                wsl_process(3, 2, 10, 0),
                wsl_process(4, 3, 300, 0),
            ],
        );
        // Ten seconds later the compiler ended after 900 ticks, which its shell waited for, and
        // another began: 600 ticks.
        let after = reading(
            start + Duration::from_secs(10),
            &[
                wsl_process(2, 1, 150, 0),
                wsl_process(3, 2, 20, 900),
                wsl_process(5, 3, 600, 0),
            ],
        );
        let found = wsl_use(Some(&before), &after, "job-1", "Ubuntu");
        // 50 + 10 + (900 - 300) + 600 = 1,260 ticks over ten seconds at 100 a second.
        assert!((found.cores.unwrap() - 1.26).abs() < 1e-9, "{found:?}");
        assert_eq!(found.processes, 3);
        assert_eq!(found.memory, 3 * 100 * 4096);
        // The first reading of a launch tells no cores, and another launch's processes none.
        assert_eq!(wsl_use(None, &after, "job-1", "Ubuntu").cores, None);
        let other = wsl_use(Some(&before), &after, "job-2", "Ubuntu");
        assert_eq!((other.cores, other.processes), (None, 0));
        // A process that ended with no process of the launch waiting for it leaves its last part
        // uncounted, never negative.
        let orphaned = reading(
            start + Duration::from_secs(10),
            &[wsl_process(2, 1, 100, 0)],
        );
        assert_eq!(
            wsl_use(Some(&before), &orphaned, "job-1", "Ubuntu").cores,
            Some(0.0)
        );
        // Lines it cannot read are skipped.
        let odd = parse_wsl("meta x y\np job-1 7\nnoise\n", start);
        assert!(odd.processes.is_empty());
        assert_eq!((odd.tick, odd.page), (100.0, 4096));
    }

    /// The tracker reads this computer and tells its totals, with this test's own process and
    /// the kept history.
    #[test]
    fn the_tracker_reads_this_computer() {
        if !cfg!(any(windows, target_os = "linux")) {
            return;
        }
        let tracker = Tracker::default();
        let answer = tracker
            .answer(Members::default, true, true, true)
            .expect("an answer");
        assert!(answer.cpu.total >= answer.cpu.studio && answer.cpu.total <= 100.0);
        assert!(answer.memory.used <= answer.memory.total && answer.memory.used > 0);
        assert_eq!(answer.history.as_ref().map(Vec::len), Some(1));
        let details = answer.details.expect("details");
        assert!(details.owners.iter().any(|o| o.processes > 0));
        // An ask soon after is told the same reading, and so is one nobody can see.
        let again = tracker
            .answer(Members::default, true, false, false)
            .unwrap();
        assert_eq!(again.at, answer.at);
        assert!(again.history.is_none() && again.details.is_none());
        std::thread::sleep(EVERY);
        let unseen = tracker
            .answer(Members::default, false, false, false)
            .unwrap();
        assert_eq!(unseen.at, answer.at);
        let seen = tracker.answer(Members::default, true, true, false).unwrap();
        assert!(seen.at > answer.at);
        assert_eq!(seen.history.as_ref().map(Vec::len), Some(2));
    }
}
