//! Local Windows counters. A single background sampler owns the PDH query.
//! No process directory, command lines or window titles are collected.
use super::*;
use std::{collections::BTreeMap, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        Performance::*,
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes},
    },
};

#[derive(Clone, Copy, Default, Debug)]
struct Reading {
    pc: Option<f32>,
    app: Option<f32>,
}
fn percent(n: f32) -> String {
    format!("{:.0}%", n.clamp(0., 100.))
}
fn detail(v: Option<f32>) -> String {
    v.map(|x| format!("{:.1}%", x.clamp(0., 100.)))
        .unwrap_or_else(|| "—".into())
}
#[derive(Default)]
pub(super) struct Resources {
    rows: [Reading; 3],
    memory: u64,
    working: u64,
}
#[derive(Clone, Copy)]
struct Times {
    total: u64,
    idle: u64,
    own: u64,
}
fn ticks(x: FILETIME) -> u64 {
    (u64::from(x.dwHighDateTime) << 32) | u64::from(x.dwLowDateTime)
}
impl Times {
    fn read() -> Option<Self> {
        let mut idle = FILETIME::default();
        let (mut kernel, mut user, mut begin, mut end, mut k, mut u) =
            (idle, idle, idle, idle, idle, idle);
        // SAFETY: all output FILETIME pointers refer to live local storage.
        unsafe {
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0
                || GetProcessTimes(GetCurrentProcess(), &mut begin, &mut end, &mut k, &mut u) == 0
            {
                return None;
            }
        }
        Some(Self {
            total: ticks(kernel) + ticks(user),
            idle: ticks(idle),
            own: ticks(k) + ticks(u),
        })
    }
    fn since(self, prev: Self) -> Reading {
        let dt = self.total.saturating_sub(prev.total);
        if dt == 0 {
            return Reading::default();
        }
        let busy = dt.saturating_sub(self.idle.saturating_sub(prev.idle));
        Reading {
            pc: Some(100. * busy as f32 / dt as f32),
            app: Some(100. * self.own.saturating_sub(prev.own) as f32 / dt as f32),
        }
    }
}

// Windows reports one instance per process per GPU engine. Sum by physical
// engine first, then take the busiest engine instead of adding unrelated loads.
#[derive(Default)]
struct Engines(BTreeMap<String, (f64, f64)>);
impl Engines {
    fn add(&mut self, name: &str, load: f64, pid: u32) {
        if !load.is_finite() || load < 0. {
            return;
        }
        let Some((owner, engine)) = name
            .strip_prefix("pid_")
            .and_then(|s| s.split_once("_luid_"))
        else {
            return;
        };
        let engine = engine.split_once("_engtype_").map_or(engine, |(n, _)| n);
        let rec = self.0.entry(engine.to_string()).or_default();
        rec.0 += load;
        if owner.parse::<u32>() == Ok(pid) {
            rec.1 += load;
        }
    }
    fn reading(self) -> Reading {
        if self.0.is_empty() {
            return Reading::default();
        }
        let (pc, app) = self
            .0
            .values()
            .fold((0f64, 0f64), |(a, b), &(p, o)| (a.max(p), b.max(o)));
        Reading {
            pc: Some(pc.min(100.) as f32),
            app: Some(app.min(100.) as f32),
        }
    }
}
struct Gpu {
    query: usize,
    counter: usize,
    data: Vec<u64>,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: opening transfers this query and all its counters to us.
        unsafe {
            PdhCloseQuery(self.query as _);
        }
    }
}
impl Gpu {
    fn open() -> Option<Self> {
        let mut handle = null_mut();
        let mut counter = null_mut();
        // SAFETY: the query is owned here until it is closed by Drop.
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut handle) != 0 {
                return None;
            }
            let mut g = Self {
                query: handle as usize,
                counter: 0,
                data: vec![],
            };
            if PdhAddEnglishCounterW(
                handle,
                windows_sys::core::w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut counter,
            ) != 0
            {
                return None;
            }
            g.counter = counter as usize;
            Some(g)
        }
    }
    fn sample(&mut self) -> Option<Reading> {
        // SAFETY: PDH writes its array plus name strings to the 8-byte aligned
        // buffer. Keep all references within it and only until the next read.
        unsafe {
            if PdhCollectQueryData(self.query as _) != 0 {
                return None;
            }
            let mut count = 0;
            let mut bytes = u32::try_from(self.data.len() * 8).ok()?;
            let flags = PDH_FMT_DOUBLE | 0x8000; // PDH_FMT_NOCAP100
            loop {
                let buffer = if bytes == 0 {
                    null_mut()
                } else {
                    self.data.as_mut_ptr().cast()
                };
                let code = PdhGetFormattedCounterArrayW(
                    self.counter as _,
                    flags,
                    &mut bytes,
                    &mut count,
                    buffer,
                );
                if code == 0 {
                    break;
                }
                if code != PDH_MORE_DATA || bytes == 0 {
                    return None;
                }
                let next = (bytes as usize).div_ceil(8);
                if next <= self.data.len() {
                    return None;
                }
                self.data.resize(next, 0);
                bytes = (self.data.len() * 8).try_into().ok()?;
            }
            let size = self.data.len() * 8;
            if count == 0 || count as usize > size / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() {
                return None;
            }
            let base = self.data.as_ptr();
            let items = std::slice::from_raw_parts(
                base.cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                count as usize,
            );
            let mut engines = Engines::default();
            for item in items {
                if item.FmtValue.CStatus > 1 {
                    continue;
                }
                let p = item.szName as usize;
                let end = base as usize + size;
                if p < base as usize || p >= end || !p.is_multiple_of(2) {
                    continue;
                }
                let utf16 = std::slice::from_raw_parts(item.szName, (end - p) / 2);
                let Some(len) = utf16.iter().position(|&v| v == 0) else {
                    continue;
                };
                engines.add(
                    &String::from_utf16_lossy(&utf16[..len]),
                    item.FmtValue.Anonymous.doubleValue,
                    std::process::id(),
                );
            }
            Some(engines.reading())
        }
    }
}
fn read_memory(out: &mut Resources) {
    let mut info = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let mut local = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: cb and dwLength are the byte sizes of the two local structs.
    unsafe {
        if GlobalMemoryStatusEx(&mut info) == 0 || info.ullTotalPhys == 0 {
            return;
        }
        out.memory = info.ullTotalPhys;
        out.rows[1].pc =
            Some((info.ullTotalPhys - info.ullAvailPhys) as f32 * 100. / out.memory as f32);
        if GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut local as *mut PROCESS_MEMORY_COUNTERS_EX2).cast(),
            local.cb,
        ) != 0
        {
            out.working = local.WorkingSetSize as u64;
            out.rows[1].app = Some(100. * out.working as f32 / out.memory as f32);
        }
    }
}
const NAMES: [&str; 3] = ["CPU", "RAM", "GPU"];
fn track(total: f32, own: f32, accent: u32, h: f32) -> Div {
    div()
        .w_full()
        .relative()
        .h(px(h))
        .rounded_full()
        .bg(rgb(palette().line))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .w(relative((total / 100.).clamp(0., 1.)))
                .h_full()
                .rounded_full()
                .bg(rgb(palette().dim)),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .w(relative((own / 100.).clamp(0., 1.)))
                .h_full()
                .rounded_full()
                .bg(rgb(accent)),
        )
}
impl Studio {
    pub(super) fn start_meters(w: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(w, async move |weak, app| {
            let mut query = None;
            let mut prev = None;
            loop {
                let Ok(visible) = weak.update_in(app, |s, w, _| {
                    w.is_visible()
                        && ((!s.collapsed
                            && matches!(s.look.meters(), MeterStyle::Bars | MeterStyle::Compact))
                            || s.menu.as_ref().is_some_and(|m| m.which == Popup::Resources))
                }) else {
                    break;
                };
                if visible {
                    let (stats, now, gpu) = app
                        .background_executor()
                        .spawn(async move {
                            let mut r = Resources::default();
                            let mut gpu = query.or_else(Gpu::open);
                            let now = Times::read();
                            if let (Some(t), Some(before)) = (now, prev) {
                                r.rows[0] = t.since(before);
                            }
                            read_memory(&mut r);
                            let values = gpu.as_mut().and_then(Gpu::sample);
                            if prev.is_some() {
                                r.rows[2] = values.unwrap_or_default();
                            }
                            (r, now, gpu)
                        })
                        .await;
                    query = gpu;
                    prev = now;
                    if weak
                        .update(app, |s, cx| {
                            s.resources = stats;
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                } else {
                    prev = None;
                }
                app.background_executor()
                    .timer(Duration::from_secs(2))
                    .await;
            }
        })
        .detach();
    }
    pub(super) fn meters(&self, w: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut bar = self
            .hit("pc-meters", Act::Popup(Popup::Resources), cx)
            .w_full()
            .flex_none()
            .px(zoom_px(7.))
            .py(zoom_px(8.))
            .gap(zoom_px(9.));
        if self.look.meters() == MeterStyle::Button {
            return bar.child(icon("gauge", 15., palette().muted)).child(label(
                "Resources",
                12.,
                palette().sub,
            ));
        }
        for (i, r) in self.resources.rows.iter().enumerate() {
            let mut total = r.pc.unwrap_or_default();
            let mut own = r.app.unwrap_or_default();
            if self.motion {
                let speed = base::Transition::new(Duration::from_millis(280));
                total = base::transition(("pc", NAMES[i]), total, speed, w, cx);
                own = base::transition(
                    ("native", NAMES[i]),
                    own,
                    base::Transition::new(Duration::from_millis(280)),
                    w,
                    cx,
                );
            }
            if self.look.meters() == MeterStyle::Bars {
                if i == 0 {
                    bar = bar.flex_col().items_stretch();
                }
                bar = bar.child(
                    row()
                        .w_full()
                        .gap(zoom_px(8.))
                        .child(label(NAMES[i], 11., palette().muted).w(ui_px(31.)))
                        .child(div().flex_1().child(track(total, own, self.accent, 5.)))
                        .child(
                            title(
                                r.pc.map(percent).unwrap_or_else(|| "—".into()),
                                11.,
                                palette().sub,
                            )
                            .w(ui_px(35.))
                            .text_right(),
                        ),
                );
                continue;
            }
            bar = bar.child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(zoom_px(6.))
                    .child(
                        row()
                            .justify_between()
                            .child(label(NAMES[i], 10.8, palette().muted))
                            .child(title(
                                r.pc.map(percent).unwrap_or_else(|| "—".into()),
                                10.8,
                                palette().sub,
                            )),
                    )
                    .child(track(total, own, self.accent, 4.)),
            );
        }
        bar
    }

    pub(super) fn resource_details(&self) -> Div {
        let mut body = col().pt(zoom_px(12.)).gap(zoom_px(15.));
        for (i, r) in self.resources.rows.iter().enumerate() {
            let total = r.pc.unwrap_or_default();
            let own = r.app.unwrap_or_default();
            let (pc, app) = if i == 1 && r.pc.is_some() {
                (
                    format!(
                        "{:.1} of {:.1} GiB",
                        self.resources.memory as f64 * total as f64 / 100. / 1073741824.,
                        self.resources.memory as f64 / 1073741824.
                    ),
                    if self.resources.working != 0 {
                        engine::bytes(self.resources.working)
                    } else {
                        "—".into()
                    },
                )
            } else {
                (detail(r.pc), detail(r.app))
            };
            body = body.child(
                col()
                    .gap(zoom_px(7.))
                    .child(
                        row()
                            .gap(zoom_px(8.))
                            .child(icon(["cpu", "blocks", "monitor"][i], 16., palette().muted))
                            .child(title(["CPU", "Memory", "GPU"][i], 13., palette().txt))
                            .child(fill_space())
                            .child(title(pc, 12.5, palette().txt)),
                    )
                    .child(track(total, own, self.accent, 6.))
                    .child(
                        row()
                            .gap(zoom_px(7.))
                            .child(div().size(zoom_px(6.)).rounded_full().bg(rgb(self.accent)))
                            .child(label("Preview process", 11.5, palette().muted))
                            .child(fill_space())
                            .child(label(app, 11.5, palette().sub)),
                    ),
            );
        }
        body
    }
}
#[cfg(test)]
mod tests {
    use super::{Engines, Times};
    #[test]
    fn times_exclude_idle() {
        let prev = Times {
            total: 300,
            idle: 40,
            own: 4,
        };
        let r = Times {
            total: 400,
            idle: 65,
            own: 10,
        }
        .since(prev);
        assert_eq!(r.pc, Some(75.));
        assert_eq!(r.app, Some(6.));
        assert!(prev.since(prev).pc.is_none());
    }
    #[test]
    fn busiest_gpu_engine_not_sum_of_engines() {
        let mut e = Engines::default();
        e.add("pid_9_luid_a_phys_0_eng_0_engtype_3D", 15., 9);
        e.add("pid_4_luid_a_phys_0_eng_0_engtype_3D", 50., 9);
        e.add("pid_9_luid_a_phys_0_eng_1_engtype_Copy", 6., 9);
        e.add("pid_5_luid_b_phys_0_eng_0_engtype_3D", 51., 9);
        let r = e.reading();
        assert_eq!(r.pc, Some(65.));
        assert_eq!(r.app, Some(15.));
        assert!(Engines::default().reading().pc.is_none());
    }
}
