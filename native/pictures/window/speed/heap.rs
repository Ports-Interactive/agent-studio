//! Who holds the memory of the heap: about one of every 128 KB taken is remembered with the calls
//! that asked for it, for as long as it is held (scripts/native-speed.mjs --heap). Off, it costs one
//! look at a number.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    collections::HashMap,
    fmt::Write as _,
    path::Path,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;

const EVERY: usize = 128 << 10;
const CALLS: usize = 62;

pub struct Sampled;

static ON: AtomicBool = AtomicBool::new(false);
type Held = HashMap<usize, (usize, Vec<usize>)>;
static HELD: Mutex<Option<Held>> = Mutex::new(None);

thread_local! {
    /// How much this thread took since the last one remembered, and that it remembers one now.
    static TAKEN: Cell<usize> = const { Cell::new(0) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Remembers from now on.
pub fn begin() {
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = Some(HashMap::new());
    ON.store(true, Ordering::Relaxed);
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Does `what` unless this thread is at it already, whose own memory is not remembered.
fn alone(what: impl FnOnce()) {
    let _ = BUSY.try_with(|busy| {
        if !busy.replace(true) {
            what();
            busy.set(false);
        }
    });
}

fn took(at: *mut u8, size: usize) {
    let taken = TAKEN.try_with(|taken| taken.replace(taken.get() + size) + size);
    let Ok(taken) = taken.map_err(drop) else {
        return;
    };
    if taken < EVERY || at.is_null() {
        return;
    }
    TAKEN.with(|left| left.set(taken % EVERY));
    alone(|| {
        let mut calls = [std::ptr::null_mut(); CALLS];
        // SAFETY: it has the room it says.
        let count = unsafe {
            RtlCaptureStackBackTrace(3, CALLS as u32, calls.as_mut_ptr(), std::ptr::null_mut())
        };
        let calls = calls[..usize::from(count)]
            .iter()
            .map(|call| *call as usize);
        let entry = (taken - taken % EVERY, calls.collect());
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        held.as_mut().map(|held| held.insert(at as usize, entry));
    });
}

fn left(at: *mut u8) {
    alone(|| {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        held.as_mut().map(|held| held.remove(&(at as usize)));
    });
}

// SAFETY: the system's own allocator does the work.
unsafe impl GlobalAlloc for Sampled {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let at = unsafe { System.alloc(layout) };
        if is_on() {
            took(at, layout.size());
        }
        at
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        if is_on() {
            left(at);
        }
        unsafe { System.dealloc(at, layout) };
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if is_on() {
            left(at);
        }
        let new = unsafe { System.realloc(at, layout, size) };
        if is_on() {
            took(new, size);
        }
        new
    }
}

/// Writes what is held now, a line for each place that asked: the calls from the inside out, and the
/// kilobytes.
pub fn write(file: &Path) -> std::io::Result<()> {
    let mut lines = String::new();
    alone(|| {
        let held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let mut places: HashMap<&[usize], usize> = HashMap::new();
        for (size, calls) in held.iter().flat_map(|held| held.values()) {
            *places.entry(calls).or_default() += size;
        }
        for (calls, size) in places {
            for call in calls {
                let _ = write!(lines, "{call:x},");
            }
            let _ = writeln!(lines, " {}", size >> 10);
        }
    });
    std::fs::write(file, lines)
}
