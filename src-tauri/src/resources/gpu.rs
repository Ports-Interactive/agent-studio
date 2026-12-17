//! What this computer's GPUs do, read from Windows' performance counters as Task Manager reads
//! them: how much of each engine's time each process used (`GPU Engine`), what each process keeps
//! in each adapter's own memory (`GPU Process Memory`, its local usage: its dedicated usage counts
//! what it shares with others, 14.6 GB for the window manager on a card using 2.6 GB, found
//! 2026-12-16) and each adapter's dedicated memory in use (`GPU Adapter Memory`), with each
//! adapter's name and memory from DXGI. A use of an engine is a share of its time since the reading
//! before, so the first reading tells none. Opening the counters takes about a second, which
//! happens once; a reading takes a few milliseconds.
use std::collections::HashMap;

/// An engine of a GPU, as the counters name it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Engine {
    /// Its adapter, by its LUID as the counters write it (`0x00000000_0x00012923`).
    pub adapter: String,
    /// Which physical GPU of a linked adapter, and which of its engines.
    pub phys: u32,
    pub index: u32,
    /// What it does: 3D, Copy, VideoDecode, VideoEncode, Compute and the like.
    pub kind: String,
}

/// One reading of the counters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sample {
    /// Each process's use of each engine since the reading before, in percent of its time.
    pub engines: Vec<(u32, Engine, f64)>,
    /// What each process keeps in each adapter's own memory, in bytes.
    pub memory: Vec<(u32, String, u64)>,
    /// Each adapter's own memory in use, in bytes.
    pub used: HashMap<String, u64>,
}

/// A GPU as DXGI names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    pub luid: String,
    pub name: String,
    /// Its own memory, in bytes.
    pub memory: u64,
}

/// A LUID as the counters write it.
pub fn luid(high: u32, low: u32) -> String {
    format!("0x{high:08X}_0x{low:08X}")
}

/// The number right after `key` in `name`.
fn number_after(name: &str, key: &str) -> Option<u32> {
    let rest = &name[name.find(key)? + key.len()..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The LUID after `luid_` in `name`: two hexadecimal halves joined by `_`.
fn luid_in(name: &str) -> Option<String> {
    let rest = &name[name.find("luid_")? + "luid_".len()..];
    let mut halves = rest.splitn(3, '_');
    let (high, low) = (halves.next()?, halves.next()?);
    let half = |part: &str| {
        part.strip_prefix("0x")
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
    };
    Some(luid(half(high)?, half(low)?))
}

/// `pid_11396_luid_0x00000000_0x00012923_phys_0_eng_0_engtype_3D`: a process's use of an engine.
pub fn engine_instance(name: &str) -> Option<(u32, Engine)> {
    if !name.starts_with("pid_") {
        return None;
    }
    let kind = &name[name.find("_engtype_")? + "_engtype_".len()..];
    Some((
        number_after(name, "pid_")?,
        Engine {
            adapter: luid_in(name)?,
            phys: number_after(name, "_phys_")?,
            index: number_after(name, "_eng_")?,
            kind: kind.to_string(),
        },
    ))
}

/// `pid_2732_luid_0x00000000_0x00012923_phys_0`: a process's memory on an adapter.
pub fn process_instance(name: &str) -> Option<(u32, String)> {
    if !name.starts_with("pid_") {
        return None;
    }
    Some((number_after(name, "pid_")?, luid_in(name)?))
}

/// `luid_0x00000000_0x00012923_phys_0`: an adapter's memory.
pub fn adapter_instance(name: &str) -> Option<String> {
    if !name.starts_with("luid_") {
        return None;
    }
    luid_in(name)
}

#[cfg(windows)]
pub use platform::Counters;

#[cfg(windows)]
mod platform {
    use super::{Adapter, Sample};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_0,
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY,
        PDH_MORE_DATA,
    };

    /// Percentages above 100, which an engine's processes' shares add up to for a moment.
    const PDH_FMT_NOCAP100: u32 = 0x8000;
    /// How long a set of names stands before an adapter they lack asks DXGI again.
    const NAMED_FOR: Duration = Duration::from_secs(60);

    /// The counters, open while the tracker reads them.
    pub struct Counters {
        query: PDH_HQUERY,
        engine: PDH_HCOUNTER,
        process: Option<PDH_HCOUNTER>,
        adapter: Option<PDH_HCOUNTER>,
        adapters: Vec<Adapter>,
        named: Option<Instant>,
    }
    // A query is used by one thread at a time, under the tracker's lock.
    unsafe impl Send for Counters {}

    impl Drop for Counters {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl Counters {
        /// The counters, or None where Windows has no GPU counters (no WDDM 2 GPU).
        pub fn open() -> Option<Counters> {
            unsafe {
                let mut query = std::ptr::null_mut();
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                    return None;
                }
                let add = |path: &str| {
                    let mut counter = std::ptr::null_mut();
                    (PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut counter) == 0)
                        .then_some(counter)
                };
                let Some(engine) = add(r"\GPU Engine(*)\Utilization Percentage") else {
                    PdhCloseQuery(query);
                    return None;
                };
                let counters = Counters {
                    query,
                    engine,
                    process: add(r"\GPU Process Memory(*)\Local Usage"),
                    adapter: add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                    adapters: vec![],
                    named: None,
                };
                // A first collection, which the next reading's shares are measured from.
                PdhCollectQueryData(query);
                Some(counters)
            }
        }

        /// What the GPUs did since the last reading.
        pub fn read(&mut self) -> Option<Sample> {
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return None;
            }
            let mut sample = Sample::default();
            for (name, value) in items(self.engine, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100) {
                if let Some((pid, engine)) = super::engine_instance(&name) {
                    // SAFETY: the counter was read as a double.
                    let percent = unsafe { value.doubleValue };
                    if percent.is_finite() && percent > 0.0 {
                        sample.engines.push((pid, engine, percent));
                    }
                }
            }
            if let Some(process) = self.process {
                for (name, value) in items(process, PDH_FMT_LARGE) {
                    if let Some((pid, adapter)) = super::process_instance(&name) {
                        // SAFETY: the counter was read as a 64-bit integer.
                        let bytes = u64::try_from(unsafe { value.largeValue }).unwrap_or(0);
                        if bytes > 0 {
                            sample.memory.push((pid, adapter, bytes));
                        }
                    }
                }
            }
            if let Some(adapter) = self.adapter {
                for (name, value) in items(adapter, PDH_FMT_LARGE) {
                    if let Some(adapter) = super::adapter_instance(&name) {
                        // SAFETY: the counter was read as a 64-bit integer.
                        let bytes = u64::try_from(unsafe { value.largeValue }).unwrap_or(0);
                        *sample.used.entry(adapter).or_default() += bytes;
                    }
                }
            }
            Some(sample)
        }

        /// The GPUs DXGI names, asked again when the counters name an adapter it did not, at
        /// most once a minute: a driver that starts again gives its adapter another LUID.
        pub fn adapters<'a>(&mut self, mut seen: impl Iterator<Item = &'a String>) -> &[Adapter] {
            let unknown = seen.any(|luid| !self.adapters.iter().any(|a| &a.luid == luid));
            if self.named.is_none()
                || (unknown && self.named.is_some_and(|at| at.elapsed() >= NAMED_FOR))
            {
                self.adapters = dxgi_adapters();
                self.named = Some(Instant::now());
            }
            &self.adapters
        }
    }

    /// Each instance of a counter with its value; none while it has no value yet.
    fn items(counter: PDH_HCOUNTER, format: u32) -> Vec<(String, PDH_FMT_COUNTERVALUE_0)> {
        let mut found = vec![];
        let mut size = 0u32;
        let mut count = 0u32;
        // Instances begin between two calls: then the second asks for more room.
        for _ in 0..4 {
            // Room for the items and their names, aligned for the items' 64-bit values.
            let mut buffer: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    format,
                    &mut size,
                    &mut count,
                    if buffer.is_empty() {
                        std::ptr::null_mut()
                    } else {
                        buffer.as_mut_ptr().cast()
                    },
                )
            };
            if status == PDH_MORE_DATA {
                continue;
            }
            if status != 0 || buffer.is_empty() {
                break;
            }
            let items = buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            for index in 0..count as usize {
                // SAFETY: Windows wrote `count` items at the start of the buffer and their names
                // after them in the same buffer, each ending with a zero.
                let item = unsafe { &*items.add(index) };
                if item.FmtValue.CStatus != PDH_CSTATUS_VALID_DATA
                    && item.FmtValue.CStatus != PDH_CSTATUS_NEW_DATA
                {
                    continue;
                }
                let name = unsafe {
                    let mut length = 0;
                    while *item.szName.add(length) != 0 {
                        length += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, length))
                };
                found.push((name, item.FmtValue.Anonymous));
            }
            break;
        }
        found
    }

    /// The hardware GPUs, with their names and own memory.
    fn dxgi_adapters() -> Vec<Adapter> {
        use windows::Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
        };
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return vec![];
        };
        let mut adapters = vec![];
        let mut index = 0;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
            index += 1;
            let Ok(description) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let name = &description.Description;
            let length = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            adapters.push(Adapter {
                luid: super::luid(
                    description.AdapterLuid.HighPart as u32,
                    description.AdapterLuid.LowPart,
                ),
                name: String::from_utf16_lossy(&name[..length]).trim().to_string(),
                memory: description.DedicatedVideoMemory as u64,
            });
        }
        adapters
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counter_instances_name_their_process_adapter_and_engine() {
        assert_eq!(
            engine_instance(
                "pid_11396_luid_0x00000000_0x00012923_phys_0_eng_10_engtype_VideoDecode"
            ),
            Some((
                11396,
                Engine {
                    adapter: "0x00000000_0x00012923".into(),
                    phys: 0,
                    index: 10,
                    kind: "VideoDecode".into(),
                }
            ))
        );
        // A LUID's halves in either case read as one.
        assert_eq!(
            engine_instance("pid_4_luid_0x00000001_0x0000d1a5_phys_1_eng_0_engtype_3D")
                .map(|(_, e)| (e.adapter, e.phys)),
            Some(("0x00000001_0x0000D1A5".into(), 1))
        );
        assert_eq!(
            process_instance("pid_2732_luid_0x00000000_0x00012923_phys_0"),
            Some((2732, "0x00000000_0x00012923".into()))
        );
        assert_eq!(
            adapter_instance("luid_0x00000000_0x00015B26_phys_0"),
            Some("0x00000000_0x00015B26".into())
        );
        assert_eq!(luid(0, 0x12923), "0x00000000_0x00012923");
        for odd in [
            "",
            "_Total",
            "pid__luid_0x0_0x1_phys_0_eng_0_engtype_3D",
            "pid_12_luid_zz_0x1_phys_0_eng_0_engtype_3D",
            "pid_12_luid_0x0_0x1_phys_0",
        ] {
            assert_eq!(engine_instance(odd), None, "{odd}");
        }
        assert_eq!(process_instance("luid_0x00000000_0x00012923_phys_0"), None);
        assert_eq!(
            adapter_instance("pid_1_luid_0x00000000_0x00012923_phys_0"),
            None
        );
    }

    /// The counters of this computer's GPUs read as Task Manager's, where it has a GPU with
    /// counters: shares of engines, and memory in use.
    #[cfg(windows)]
    #[test]
    fn this_computer_s_gpu_counters_can_be_read() {
        let Some(mut counters) = Counters::open() else {
            return;
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        let sample = counters.read().expect("a reading");
        assert!(sample
            .engines
            .iter()
            .all(|(_, _, percent)| percent.is_finite() && *percent > 0.0));
        let named: Vec<String> = sample.used.keys().cloned().collect();
        let adapters = counters.adapters(named.iter()).to_vec();
        assert!(adapters
            .iter()
            .all(|a| !a.name.is_empty() && a.luid.starts_with("0x")));
    }
}
