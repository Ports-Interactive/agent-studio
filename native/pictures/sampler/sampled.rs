//! Samples one thread of another process.
use anyhow::{Context as _, Result, ensure};
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    fmt::Write as _,
    mem::{size_of, zeroed},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE},
    System::{
        Diagnostics::{
            Debug::{
                AddrModeFlat, CONTEXT, CONTEXT_ALL_AMD64, GetThreadContext, ReadProcessMemory,
                STACKFRAME64, SYMBOL_INFOW, SYMOPT_DEFERRED_LOADS, SYMOPT_UNDNAME, StackWalk64,
                SymAddrIncludeInlineTrace, SymFromAddrW, SymFromInlineContextW,
                SymFunctionTableAccess64, SymGetModuleBase64, SymInitializeW, SymQueryInlineTrace,
                SymSetOptions,
            },
            ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
        },
        Memory::{MEMORY_BASIC_INFORMATION, VirtualQueryEx},
        SystemInformation::IMAGE_FILE_MACHINE_AMD64,
        Threading::{
            GetCurrentProcess, GetCurrentThread, GetThreadTimes, HIGH_PRIORITY_CLASS, OpenProcess,
            OpenThread, PROCESS_ALL_ACCESS, QueryFullProcessImageNameW, ResumeThread,
            SetPriorityClass, SetThreadPriority, SuspendThread, THREAD_GET_CONTEXT,
            THREAD_PRIORITY_TIME_CRITICAL, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
        },
    },
};

/// How far apart the samples are.
const EVERY: Duration = Duration::from_micros(1000);
/// How much of a stack is read, from its inner end, and how many calls of it are named.
const DEEPEST: usize = 1 << 20;
const CALLS: usize = 400;
/// How long a name may be.
const NAME: usize = 2000;

#[repr(C, align(16))]
struct Registers(CONTEXT);

thread_local! {
    /// The stack being walked, as it was copied: where it began, and its bytes.
    static STACK: RefCell<(u64, Vec<u8>)> = const { RefCell::new((0, Vec::new())) };
}

/// Reads the stack from its copy, and everything else, which does not change, from the process.
unsafe extern "system" fn read(
    process: HANDLE,
    from: u64,
    into: *mut c_void,
    length: u32,
    done: *mut u32,
) -> i32 {
    let copied = STACK.with_borrow(|(began, bytes)| {
        let at = from.checked_sub(*began)? as usize;
        let part = bytes.get(at..at + length as usize)?;
        // SAFETY: the caller's buffer is as long as it says.
        unsafe { std::ptr::copy_nonoverlapping(part.as_ptr(), into.cast(), part.len()) };
        Some(())
    });
    let (mut count, whole) = (0usize, length as usize);
    // SAFETY: as above.
    unsafe {
        if copied.is_some() {
            count = whole;
        } else {
            ReadProcessMemory(process, from as _, into, whole, &mut count);
        }
        *done = count as u32;
    }
    i32::from(count == whole)
}

fn created(thread: HANDLE) -> u64 {
    // SAFETY: plain structures the call fills.
    unsafe {
        let mut times: [FILETIME; 4] = zeroed();
        let [created, ended, kernel, user] = &mut times;
        GetThreadTimes(thread, created, ended, kernel, user);
        u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime)
    }
}

/// The thread the process began with.
fn first_thread(process: u32) -> Result<HANDLE> {
    // SAFETY: walks a snapshot of the system's threads with a structure of the size it names.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        let mut entry: THREADENTRY32 = zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let access = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
        let mut found: Option<(u64, HANDLE)> = None;
        let mut more = Thread32First(all, &mut entry);
        while more != 0 {
            if entry.th32OwnerProcessID == process {
                let thread = OpenThread(access, 0, entry.th32ThreadID);
                let at = created(thread);
                if !thread.is_null() && found.is_none_or(|(first, _)| at < first) {
                    found = Some((at, thread));
                }
            }
            more = Thread32Next(all, &mut entry);
        }
        CloseHandle(all);
        Ok(found.context("the process has no thread")?.1)
    }
}

/// Copies the thread's registers and stack while it stands still, and says how it stood.
fn copy(process: HANDLE, thread: HANDLE, registers: &mut Registers) -> Option<()> {
    STACK.with_borrow_mut(|(began, bytes)| {
        // SAFETY: the thread stands still only between the two calls, and nothing here waits for it.
        unsafe {
            if SuspendThread(thread) == u32::MAX {
                return None;
            }
            registers.0.ContextFlags = CONTEXT_ALL_AMD64;
            let read = GetThreadContext(thread, &mut registers.0) != 0;
            let from = registers.0.Rsp;
            let mut region: MEMORY_BASIC_INFORMATION = zeroed();
            let size = size_of::<MEMORY_BASIC_INFORMATION>();
            let known = read && VirtualQueryEx(process, from as _, &mut region, size) != 0;
            let mut count = 0;
            if known {
                let end = region.BaseAddress as u64 + region.RegionSize as u64;
                let length = ((end - from) as usize).min(DEEPEST);
                bytes.resize(length, 0);
                let into = bytes.as_mut_ptr().cast();
                ReadProcessMemory(process, from as _, into, length, &mut count);
                *began = from;
            }
            ResumeThread(thread);
            bytes.truncate(count);
            (count > 0).then_some(())
        }
    })
}

/// Where the thread was, from the inside out.
fn walk(process: HANDLE, thread: HANDLE, registers: &mut Registers) -> Vec<u64> {
    let mut calls = Vec::new();
    // SAFETY: the structures are the ones this kind of processor needs, and what the walk reads comes
    // from `read`.
    unsafe {
        let mut frame: STACKFRAME64 = zeroed();
        frame.AddrPC.Offset = registers.0.Rip;
        frame.AddrPC.Mode = AddrModeFlat;
        frame.AddrFrame.Offset = registers.0.Rbp;
        frame.AddrFrame.Mode = AddrModeFlat;
        frame.AddrStack.Offset = registers.0.Rsp;
        frame.AddrStack.Mode = AddrModeFlat;
        while calls.len() < CALLS
            && StackWalk64(
                u32::from(IMAGE_FILE_MACHINE_AMD64),
                process,
                thread,
                &mut frame,
                (&raw mut registers.0).cast(),
                Some(read),
                Some(SymFunctionTableAccess64),
                Some(SymGetModuleBase64),
                None,
            ) != 0
            && frame.AddrPC.Offset != 0
        {
            // What called is found by where it goes on, just behind the call.
            let back = u64::from(!calls.is_empty());
            calls.push(frame.AddrPC.Offset - back);
        }
    }
    calls
}

#[repr(C)]
struct Symbol {
    info: SYMBOL_INFOW,
    more: [u16; NAME],
}

fn named(find: impl FnOnce(*mut SYMBOL_INFOW) -> i32) -> Option<String> {
    // SAFETY: the structure has the room for its name that it says.
    unsafe {
        let mut symbol: Symbol = zeroed();
        symbol.info.SizeOfStruct = size_of::<SYMBOL_INFOW>() as u32;
        symbol.info.MaxNameLen = NAME as u32;
        if find(&raw mut symbol.info) == 0 {
            return None;
        }
        let name = (&raw const symbol.info.Name).cast::<u16>();
        let name = std::slice::from_raw_parts(name, symbol.info.NameLen as usize);
        Some(String::from_utf16_lossy(name).replace([';', '\n'], ":"))
    }
}

/// The names of what stands at an address, from the inside out: what was folded into a function
/// first, and the function last.
fn names(process: HANDLE, at: u64) -> Vec<String> {
    let mut names = Vec::new();
    let mut off = 0;
    // SAFETY: numbers alone go in, and `named` gives the room for what comes.
    unsafe {
        let folded = SymAddrIncludeInlineTrace(process, at);
        let (mut context, mut frame) = (0, 0);
        if folded > 0 && SymQueryInlineTrace(process, at, 0, at, at, &mut context, &mut frame) != 0
        {
            for inner in 0..folded {
                names.extend(named(|symbol| {
                    SymFromInlineContextW(process, at, context + inner, &mut off, symbol)
                }));
            }
        }
        let whole = named(|symbol| SymFromAddrW(process, at, &mut off, symbol));
        names.push(whole.unwrap_or_else(|| format!("{:x}", SymGetModuleBase64(process, at))));
    }
    names
}

/// Lines of calls of `process`, by their places in it from the inside out, by their names from the
/// outside in.
pub fn name(process: u32, places: &str) -> Result<String> {
    let handle = opened(process)?;
    let mut known: HashMap<u64, Vec<String>> = HashMap::new();
    let mut lines = String::new();
    for line in places.lines() {
        let (calls, count) = line.rsplit_once(' ').context("a line has no count")?;
        let calls = calls.split(',').filter(|call| !call.is_empty());
        let calls = calls.map(|call| Ok(u64::from_str_radix(call, 16)? - 1));
        let calls = calls.collect::<Result<Vec<u64>>>()?;
        write_line(handle, &calls, count, &mut known, &mut lines)?;
    }
    Ok(lines)
}

fn write_line(
    process: HANDLE,
    stack: &[u64],
    count: impl std::fmt::Display,
    known: &mut HashMap<u64, Vec<String>>,
    lines: &mut String,
) -> Result<()> {
    for at in stack {
        known.entry(*at).or_insert_with(|| names(process, *at));
    }
    let named = stack.iter().rev().flat_map(|at| known[at].iter().rev());
    let calls: Vec<&str> = named.map(String::as_str).collect();
    writeln!(lines, "{} {count}", calls.join(";"))?;
    Ok(())
}

/// The process with its symbols.
fn opened(process: u32) -> Result<HANDLE> {
    // SAFETY: the process is the caller's own to look into, and its symbols are read for it alone.
    let handle = unsafe { OpenProcess(PROCESS_ALL_ACCESS, 0, process) };
    ensure!(!handle.is_null(), "the process cannot be opened");
    unsafe {
        SymSetOptions(SYMOPT_DEFERRED_LOADS | SYMOPT_UNDNAME);
        // Its .pdb lies beside it.
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut length);
        let folder = path.iter().rposition(|unit| *unit == u16::from(b'\\'));
        path[folder.unwrap_or_default()..].fill(0);
        ensure!(
            SymInitializeW(handle, path.as_ptr(), 1) != 0,
            "its symbols cannot be read"
        );
    }
    Ok(handle)
}

/// Has this program go before what else the computer does: it may be taken off its core while it holds the
/// thread, which would stand still for as long, and a full computer gives it that core back late.
fn goes_first() {
    // SAFETY: tells the system how this program and this thread of it stand among the others.
    unsafe {
        SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
}

/// How often the first thread of `process` was where, over `long`.
pub fn sample(process: u32, long: Duration) -> Result<String> {
    let handle = opened(process)?;
    let thread = first_thread(process)?;
    goes_first();
    // SAFETY: a structure of plain numbers.
    let mut registers = Registers(unsafe { zeroed() });
    let mut stacks: HashMap<Vec<u64>, u32> = HashMap::new();
    let began = Instant::now();
    let mut next = began;
    while began.elapsed() < long {
        while Instant::now() < next {
            std::hint::spin_loop();
        }
        next = Instant::now() + EVERY;
        if copy(handle, thread, &mut registers).is_none() {
            break;
        }
        *stacks
            .entry(walk(handle, thread, &mut registers))
            .or_default() += 1;
    }
    let mut known: HashMap<u64, Vec<String>> = HashMap::new();
    let mut lines = String::new();
    for (stack, count) in stacks {
        write_line(handle, &stack, count, &mut known, &mut lines)?;
    }
    Ok(lines)
}
