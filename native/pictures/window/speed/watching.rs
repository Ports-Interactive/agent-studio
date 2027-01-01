//! What was measured of something: how often the window's thread kept the pace of the display, what the
//! frames it drew took and which parts of the window they drew, and what the process used meanwhile.
use crate::{shown::Asks, window::Stage};
use agent_studio_core::resources::gpu::Counters;
use agent_studio_native::{
    display::{Shown, Told},
    ui,
};
use anyhow::Result;
use gpui_kit::{AsyncApp, FrameEvent, FrameTimingCollector, Window};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::HANDLE,
        Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, VREFRESH},
        System::{
            Memory::{GetProcessHeap, HEAP_SUMMARY, HeapSummary},
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::{GetCurrentProcess, GetCurrentThread},
        },
    },
    core::BOOL,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> BOOL;
    fn QueryProcessCycleTime(process: HANDLE, cycles: *mut u64) -> BOOL;
}

thread_local! {
    /// What the graphics cards did since it was last read. Opening it takes a second.
    static GPU: RefCell<Option<Counters>> = RefCell::new(Counters::open());
}

/// What this process used of the busiest engine of a graphics card since this was last asked, in
/// percent, and how many megabytes it keeps there.
pub(super) fn gpu() -> [f64; 2] {
    let sample = GPU.with_borrow_mut(|gpu| gpu.as_mut()?.read());
    let sample = sample.unwrap_or_default();
    let own = std::process::id();
    let engines = sample
        .engines
        .iter()
        .filter(|(process, ..)| *process == own);
    let busiest = engines.map(|(.., share)| *share).fold(0., f64::max);
    let memory = sample.memory.iter().filter(|(process, ..)| *process == own);
    let memory: u64 = memory.map(|(.., bytes)| *bytes).sum();
    [busiest, memory as f64 / 1e6]
}

/// How many megabytes of memory this process holds as its own.
pub(super) fn holds() -> f64 {
    // SAFETY: a plain structure of the size it says, which the call fills.
    unsafe {
        let mut held: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        held.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut held).cast(), held.cb);
        held.PrivateUsage as f64 / 1e6
    }
}

/// How often each part of the window was drawn.
type Parts = BTreeMap<String, usize>;

/// When the window's thread was free to draw a frame, with the cycles it had worked until then and the parts
/// of the window that were drawn since the one before.
struct Tick {
    at: Instant,
    worked: u64,
    drawn: Parts,
    /// How far the display was.
    told: Option<Told>,
}

type Ticks = Vec<Tick>;
/// The frames so far, and whether they go on.
type Ticking = (Rc<RefCell<Ticks>>, Rc<Cell<bool>>);

/// What was measured of something, from its beginning to its end.
pub(super) struct Watching {
    began: Instant,
    /// One for each frame the display showed.
    ticks: Option<Ticking>,
    frames: FrameTimingCollector,
    used: [u64; 3],
}

/// The cycles this thread and the whole process have worked, and those that went by. The times Windows
/// keeps go by whole ticks of 15.6 ms, which tell little of a thread that wakes with each frame.
fn used() -> [u64; 3] {
    let [mut thread, mut process] = [0, 0];
    // SAFETY: numbers the calls fill.
    unsafe {
        QueryThreadCycleTime(GetCurrentThread(), &mut thread);
        QueryProcessCycleTime(GetCurrentProcess(), &mut process);
        [thread, process, std::arch::x86_64::_rdtsc()]
    }
}

/// How many megabytes the heap everything is allocated from holds in use, and has taken in all.
pub(super) fn in_use() -> [f64; 2] {
    // SAFETY: a plain structure of the size it says, which the call fills.
    unsafe {
        let mut summary: HEAP_SUMMARY = std::mem::zeroed();
        summary.cb = size_of::<HEAP_SUMMARY>() as u32;
        HeapSummary(GetProcessHeap(), 0, &mut summary);
        [summary.cbAllocated, summary.cbCommitted].map(|bytes| (bytes as f64 / 1e6).round())
    }
}

pub(super) fn milliseconds(long: Duration) -> f64 {
    long.as_secs_f64() * 1000.
}

/// The middle, the slowest twentieth, the slowest hundredth and the slowest of some times.
pub(super) fn told(mut times: Vec<f64>) -> Value {
    if times.is_empty() {
        return Value::Null;
    }
    times.sort_by(f64::total_cmp);
    let at = |share: f64| {
        let time = times[((times.len() - 1) as f64 * share).round() as usize];
        (time * 100.).round() / 100.
    };
    json!([at(0.5), at(0.95), at(0.99), at(1.)])
}

impl Watching {
    /// `ticks` asks for every frame of the display, which a window at rest would not have.
    pub fn begin(stage: &Stage, ticks: bool, cx: &mut AsyncApp) -> Result<Self> {
        fn next(
            times: Rc<RefCell<Ticks>>,
            on: Rc<Cell<bool>>,
            mut asks: Asks,
            window: &mut Window,
        ) {
            times.borrow_mut().push(Tick {
                at: Instant::now(),
                worked: used()[0],
                drawn: ui::drawn(),
                told: asks.told(window),
            });
            if on.get() {
                window.on_next_frame(move |window, _| next(times, on, asks, window));
            }
        }
        let ticks = ticks.then(|| (Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(true))));
        gpu();
        ui::drawn();
        if let Some((times, on)) = ticks.clone() {
            stage.update(cx, |window, _| next(times, on, Asks::default(), window))?;
        }
        Ok(Self {
            began: Instant::now(),
            ticks,
            frames: FrameTimingCollector::new(),
            used: used(),
        })
    }

    pub fn end(mut self, part: &str) -> Value {
        let long = self.began.elapsed().as_secs_f64();
        let [thread, process, went_by] = {
            let now = used();
            [0, 1, 2].map(|at| (now[at] - self.used[at]) as f64)
        };
        // How many cycles go by in a millisecond.
        let cycles = went_by / (long * 1000.);
        let [thread, process] = [thread / went_by, process / went_by];
        let events = self.frames.collect_unseen();
        let (mut draws, mut phases, mut presents) = (Vec::new(), [0.; 3], Vec::new());
        for event in &events {
            match event {
                FrameEvent::Draw(frame) => {
                    draws.push(milliseconds(frame.draw_duration()));
                    let each = [
                        frame.phases.request_layout,
                        frame.phases.prepaint,
                        frame.phases.paint,
                    ];
                    for (all, each) in phases.iter_mut().zip(each) {
                        *all += milliseconds(each);
                    }
                }
                FrameEvent::Present(shown) => presents.push(milliseconds(shown.present_duration())),
            }
        }
        let [card, card_memory] = gpu().map(|value| (value * 10.).round() / 10.);
        let share = |of: f64| (of * 1000.).round() / 10.;
        let count = draws.len().max(1) as f64;
        let mut parts = ui::drawn();
        let ticks = self.ticks.take().map(|(times, on)| (times.take(), on));
        for tick in ticks.iter().flat_map(|(times, _)| times) {
            for (name, times) in &tick.drawn {
                *parts.entry(name.clone()).or_default() += times;
            }
        }
        let parts = parts.into_iter().map(|(name, times)| {
            let each = (times as f64 / count * 100.).round() / 100.;
            (name, Value::from(each))
        });
        let parts: Value = parts.collect::<serde_json::Map<_, _>>().into();
        let mut told_of = json!({
            "part": part,
            "seconds": (long * 100.).round() / 100.,
            "drawn": draws.len(),
            "presented": presents.len(),
            "draw": told(draws),
            "phases": phases.map(|all| (all / count * 100.).round() / 100.),
            "present": told(presents),
            "thread%": share(thread),
            "process%": share(process),
            "gpu%": card,
            "gpu MB": card_memory.round(),
            "MB": holds().round(),
            "parts a frame": parts,
        });
        if let Some((times, on)) = ticks {
            on.set(false);
            let refresh = refresh();
            let apart: Vec<f64> = times
                .windows(2)
                .map(|pair| milliseconds(pair[1].at - pair[0].at))
                .collect();
            // How long the thread worked for each, wherever its core went meanwhile: what else the computer
            // does makes a frame late, and leaves this as it is.
            let worked: Vec<f64> = times
                .windows(2)
                .map(|pair| (pair[1].worked - pair[0].worked) as f64 / cycles)
                .collect();
            // What those drew that took the most work, with the time they took and that.
            let mut longest: Vec<_> = apart.iter().zip(&worked).zip(&times[1..]).collect();
            longest.sort_by(|((_, a), _), ((_, b), _)| b.total_cmp(a));
            let longest = longest.into_iter().take(12);
            let longest = longest.map(|((took, worked), tick)| {
                let drawn = tick.drawn.iter();
                let drawn = drawn.map(|(name, times)| format!("{name} {times}"));
                let drawn: Vec<String> = drawn.collect();
                format!("{took:.1}, {worked:.1} of work: {}", drawn.join(", "))
            });
            told_of["longest"] = longest.collect::<Vec<_>>().into();
            let over = |most: f64| worked.iter().filter(|worked| **worked > most).count();
            told_of["over 4 and 8 ms of work"] = json!([over(4.), over(8.)]);
            told_of["work"] = told(worked);
            let late = apart.iter().filter(|took| **took > refresh * 1.5).count();
            let late = late as f64 * 1000. / apart.len().max(1) as f64;
            told_of["ticks"] = apart.len().into();
            told_of["late%"] = (late.round() / 10.).into();
            told_of["apart"] = told(apart);
            // Nothing where the system did not tell of it, or nothing moved.
            let told: Vec<_> = times.iter().map(|tick| tick.told).collect();
            told_of["display"] = Shown::of(&told).map_or(Value::Null, |shown| {
                let [still, late, unseen] =
                    [shown.stood_still(), shown.was_late(), shown.went_unseen()]
                        .map(|share| (share * 10.).round() / 10.);
                json!({
                    "frames": shown.of,
                    "nothing new%": still,
                    "of that the compositor late%": late,
                    "never seen%": unseen,
                })
            });
        }
        told_of
    }
}

/// How long the display shows each frame, in milliseconds.
fn refresh() -> f64 {
    // SAFETY: reads a number of the display's, by a handle let go of here.
    let hertz = unsafe {
        let display = GetDC(std::ptr::null_mut());
        let hertz = GetDeviceCaps(display, VREFRESH as i32);
        ReleaseDC(std::ptr::null_mut(), display);
        hertz
    };
    1000. / f64::from(hertz.max(1))
}
