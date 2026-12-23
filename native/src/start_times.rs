//! When what the start goes through is there, counted from the process: scripts/native-start.mjs starts
//! a build made with `checks` over a copy of the chats and reads it (docs/PERFORMANCE.md, The native
//! window). Any other build does nothing here.

/// Notes that `what` is there now.
pub fn mark(what: &str) {
    #[cfg(all(windows, feature = "checks"))]
    if let Some(file) = std::env::var_os("NATIVE_START_TIMES") {
        use std::io::Write;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file);
        let _ = file.and_then(|mut file| writeln!(file, "{:.0} {what}", since_the_process()));
    }
    let _ = what;
}

/// How many milliseconds ago this process was made.
#[cfg(all(windows, feature = "checks"))]
fn since_the_process() -> f64 {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            SystemInformation::GetSystemTimePreciseAsFileTime,
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };
    let ticks =
        |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    // SAFETY: plain structures the calls fill.
    unsafe {
        let mut times: [FILETIME; 5] = std::mem::zeroed();
        let [made, a, b, c, now] = &mut times;
        GetProcessTimes(GetCurrentProcess(), made, a, b, c);
        GetSystemTimePreciseAsFileTime(now);
        (ticks(times[4]) - ticks(times[0])) as f64 / 1e4
    }
}
