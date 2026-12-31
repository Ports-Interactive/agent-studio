//! Which chat a process belongs to. On Windows each chat's CLI runs in a job object of its own,
//! which every process it starts joins, an editor it leaves open included, so a reservation can
//! tell a chat's processes from the user's and from Windows' own however they were started. Jobs
//! never end their processes, and go once none of their processes runs. All they limit is the
//! priority: what chats run gives way to the user's own programs (requested 2026-12-30, after a day on
//! which 20 chats' builds and tests had left those no processor time), but for the chat that measures
//! (`Jobs::measures`) and the program whose window the user works with (`Jobs::in_front`).
//!
//! A job that lets its processes leave loses what Git Bash runs: its programs start theirs outside
//! the job by themselves whenever the job lets them (found 2026-12-16, when a chat's browser suite
//! read as the user's own programs and the command that ran it as idle). One that does not refuses
//! a program that insists on leaving, which then starts nothing. So the chat's job holds another
//! that lets processes leave, with the CLI in both (`windows::Nest`): what leaves the inner one
//! is still in the chat's, and goes back in the inner one as it begins, so that what it starts may
//! leave in turn. A program that leaves on purpose, as Unreal's trace server does, which every
//! editor of the user's shares, is the chat's no more (`lineage`), as if no job held it.
//!
//! Elsewhere, and for a program that left, a chat's processes are those its CLI started
//! (`machine::Owners`).
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The chats' processes, by process id.
#[derive(Clone, Debug, Default)]
pub struct Members {
    /// Processes in a chat's job.
    pub chats: HashMap<u32, String>,
    /// Each chat CLI's own process, whose descendants belong to its chat.
    pub roots: HashMap<u32, String>,
    /// What each chat's job ran, by its CLI's process (Windows).
    pub jobs: HashMap<u32, JobTime>,
    /// The roots that are themselves work (`Jobs::adopt_command`): a workflow's command, whose
    /// shell runs what it does, where a chat's CLI only waits for its commands.
    pub commands: HashSet<u32>,
    /// What is above each process of a chat's, nearest first, up to the chat's CLI, those that
    /// ended included (Windows).
    pub above: HashMap<u32, Vec<Ancestor>>,
}

/// A process above one of a chat's, which may have ended: what started it, or what started that,
/// as its job told of them (`lineage`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ancestor {
    pub pid: u32,
    pub began: u64,
    /// It runs on the runtime of Git Bash's programs (`lineage`).
    pub msys: bool,
}

impl Ancestor {
    /// Those of `above` that run, as `runs` finds them, nearest first, as far as one that let go of
    /// what it started: a process that ended did, but for a copy of a shell of Git Bash's, which
    /// ended as it became the program below it, while the shell that made it still runs.
    pub fn standing<T>(above: &[Ancestor], runs: impl Fn(&Ancestor) -> Option<T>) -> Vec<T> {
        let mut standing = vec![];
        let mut became = false;
        for one in above {
            match runs(one) {
                Some(_) if became && !one.msys => break,
                Some(found) => {
                    standing.push(found);
                    became = false;
                }
                None if one.msys => became = true,
                None => break,
            }
        }
        standing
    }
}

/// A process that began in a chat's job (`Jobs::watch`).
#[derive(Clone, Debug)]
pub struct Birth {
    pub conversation: String,
    pub pid: u32,
    pub began: u64,
    /// The program file it runs.
    pub name: String,
    /// Whether it is part of what its chat's CLI runs now, rather than something a command left
    /// running started it.
    pub in_progress: bool,
    /// When the process the CLI started on the way to it began, itself when the CLI started it.
    /// None once the CLI ended.
    pub since: Option<u64>,
    /// What started it, nearest first, up to its chat's CLI: each by its process id and when it began.
    pub above: Vec<(u32, u64)>,
    /// The shell of the command it is part of (`lineage::Lineage::command`); None for a helper that the CLI
    /// started for itself, such as the server of its tools.
    pub shell: Option<(u32, u64)>,
    /// The command line it was given, where its name says that it may be heavy work
    /// (`ceiling::names::may_weigh`), and there also that of its shell, which tells what command that runs.
    pub command: Option<String>,
    pub shell_line: Option<String>,
}

/// What a chat's job tells of its processes (`Jobs::watch`).
pub enum News {
    Began(Birth),
    /// The process of this id ended.
    Ended(u32),
}

/// What a chat's job ran: its processes now, and the CPU time of every process it ever held,
/// those that already ended included, so that a command's short processes, which begin and end
/// between two readings of the computer, still count (`machine::work`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JobTime {
    pub pids: Vec<u32>,
    /// In milliseconds, since the job began.
    pub cpu_ms: u64,
}

/// How much a chat's CLI and all it starts give way where no job does it, as `nice` counts.
#[cfg(unix)]
const NICE: i32 = 5;

#[derive(Default)]
pub struct Jobs {
    jobs: Arc<Mutex<Vec<Arc<Job>>>>,
    /// Tells of each process that begins and ends in a chat's job (`watch`).
    #[cfg(windows)]
    port: std::sync::OnceLock<windows::Port>,
    keys: AtomicUsize,
    /// What of the chats' runs beside the user's own programs, where all else runs below them.
    beside: Mutex<Beside>,
}

#[derive(Default)]
struct Beside {
    /// The chat whose measurement has the computer: what it times is to run as it does for the user.
    measures: Option<String>,
    /// The program whose window is in front, by its chat and its process, with all it started.
    front: Option<(String, u32, Vec<u32>)>,
}

/// A chat CLI launched inside a WSL distribution this computer manages, by the `wsl.exe` in the
/// chat's job: its processes there carry its launch's job in their environment
/// (`AGENT_STUDIO_JOB`, wsl-launch.sh), and end with the launch.
#[derive(Clone, Debug, PartialEq)]
pub struct WslJob {
    pub conversation: String,
    pub distribution: String,
    pub namespace: String,
    pub job: String,
    /// A workflow's command (`Jobs::adopt_command`), whose shell's own work counts.
    pub command: bool,
}
struct Job {
    /// Names the job in what its port tells.
    key: usize,
    conversation: String,
    pid: u32,
    #[cfg(windows)]
    nest: windows::Nest,
    /// The launch inside WSL this job's `wsl.exe` runs.
    wsl: Option<WslJob>,
    /// Its root process is itself the work (`adopt_command`).
    command: bool,
}
#[cfg(windows)]
impl Job {
    /// Has what it runs stand to the user's own programs as `beside` says.
    fn stand(&self, beside: &Beside) {
        let own = |chat: &String| *chat == self.conversation;
        let front = beside.front.as_ref().filter(|(chat, pid, _)| {
            let runs = |pids: Vec<u32>| pids.contains(pid);
            own(chat) && self.nest.pids().is_some_and(runs)
        });
        self.nest.stand(match front {
            _ if beside.measures.as_ref().is_some_and(own) => windows::Stands::Beside,
            Some((_, _, raised)) => windows::Stands::BelowBut(raised),
            None => windows::Stands::Below,
        });
    }
}

impl Jobs {
    /// Follows what starts what in the jobs adopted from now on, and tells `news` of each process that
    /// begins in one (`hold`, `ceiling`), but for what left its chat on purpose, and of each that ends.
    /// Windows only.
    pub fn watch(&self, news: impl Fn(News) + Send + 'static) {
        #[cfg(windows)]
        {
            let jobs = self.jobs.clone();
            // The jobs told of before, so that nothing that reads them keeps a process waiting.
            let mut known: HashMap<usize, std::sync::Weak<Job>> = HashMap::new();
            let mut runtimes = windows::Runtimes::default();
            let port = windows::Port::new(move |told| {
                let (key, pid, began) = match told {
                    windows::Told::Began(key, pid) => (key, pid, true),
                    windows::Told::Ended(key, pid) => (key, pid, false),
                };
                let job = known.get(&key).and_then(|job| job.upgrade()).or_else(|| {
                    let jobs = jobs.lock().ok()?;
                    let job = jobs.iter().find(|job| job.key == key)?.clone();
                    known.retain(|_, job| job.strong_count() > 0);
                    known.insert(key, Arc::downgrade(&job));
                    Some(job)
                });
                let Some(job) = job else { return };
                if !began {
                    job.nest.ended(pid);
                    news(News::Ended(pid));
                } else if let Some(birth) = job.nest.began(&job.conversation, pid, &mut runtimes) {
                    news(News::Began(birth));
                }
            });
            if let Some(port) = port {
                let _ = self.port.set(port);
            }
        }
        #[cfg(not(windows))]
        let _ = news;
    }

    /// Has the programs of `chat`, whose measurement has the computer, run beside the user's own, and those
    /// of the chat that measured before below them again. On Windows only: elsewhere a program once lowered
    /// cannot be raised, so there each chat's stay a little below (`join`).
    pub fn measures(&self, chat: Option<&str>) {
        self.stand(|beside| {
            let changed = beside.measures.as_deref() != chat;
            beside.measures = chat.map(String::from);
            changed
        });
    }

    /// Whose programs run beside the user's own for its measurement.
    #[cfg(test)]
    pub fn measured(&self) -> Option<String> {
        let beside = self.beside.lock().unwrap_or_else(|e| e.into_inner());
        beside.measures.clone()
    }

    /// Has the program `pid` of `chat`, whose window is in front, run beside the user's own with all it
    /// started, as `members` tells, and starts from now on; the rest of its chat stays below them. None once
    /// no window of a chat's is in front, or nobody looks any more. Told with every look at the computer:
    /// a job sets one priority for all in it or none, so what raised itself meanwhile is lowered by hand.
    pub fn in_front(&self, front: Option<(&str, u32)>, members: &Members) {
        self.stand(|beside| {
            let none = front.is_none() && beside.front.is_none();
            beside.front = front.map(|(chat, pid)| {
                let of_it = |above: &Vec<Ancestor>| above.iter().any(|one| one.pid == pid);
                let started = members.above.iter().filter(|(_, above)| of_it(above));
                let tree = std::iter::once(pid).chain(started.map(|(pid, _)| *pid));
                (chat.into(), pid, tree.collect())
            });
            !none
        });
    }

    /// Changes what runs beside the user's own programs, where `change` says that it did.
    fn stand(&self, change: impl FnOnce(&mut Beside) -> bool) {
        let mut beside = self.beside.lock().unwrap_or_else(|e| e.into_inner());
        if !change(&mut beside) {
            return;
        }
        #[cfg(windows)]
        if let Ok(jobs) = self.jobs.lock() {
            for job in jobs.iter() {
                job.stand(&beside);
            }
        }
    }

    /// A chat's CLI started: what it runs belongs to the chat, inside WSL too when `wsl` names
    /// the launch the CLI's `wsl.exe` runs there.
    pub fn adopt(
        &self,
        conversation: &str,
        child: &tokio::process::Child,
        wsl: Option<&crate::wsl::Launch>,
    ) {
        self.join(conversation, child, wsl, false);
    }

    /// A command Agent Studio runs for a workflow started (`reservations::WORKFLOW`): what it
    /// runs belongs to it, and its shell's own work counts as its work, as a chat CLI's does not.
    pub fn adopt_command(
        &self,
        id: &str,
        child: &tokio::process::Child,
        wsl: Option<&crate::wsl::Launch>,
    ) {
        self.join(id, child, wsl, true);
    }

    fn join(
        &self,
        conversation: &str,
        child: &tokio::process::Child,
        wsl: Option<&crate::wsl::Launch>,
        command: bool,
    ) {
        let Some(pid) = child.id() else { return };
        // Below the user's own programs, as Windows' job does it, with all it starts from now on.
        #[cfg(unix)]
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS as _, pid, NICE);
        }
        let key = self.keys.fetch_add(1, Ordering::Relaxed) + 1;
        #[cfg(windows)]
        let beside = self.beside.lock().unwrap_or_else(|e| e.into_inner());
        // Held until the job is among them, so that what its port tells finds it.
        let Ok(mut jobs) = self.jobs.lock() else {
            return;
        };
        // Without a job, Windows reuses a process id soon enough to mistake another program's
        // processes for the chat's: a CLI whose job could not be made is left unfollowed.
        #[cfg(windows)]
        let Some(nest) = child
            .raw_handle()
            .and_then(|process| windows::Nest::of(process, pid, self.port.get(), key))
        else {
            return;
        };
        let job = Job {
            key,
            conversation: conversation.into(),
            pid,
            #[cfg(windows)]
            nest,
            wsl: wsl.map(|launch| WslJob {
                conversation: conversation.into(),
                distribution: launch.distribution.clone(),
                namespace: launch.namespace.clone(),
                job: launch.job.clone(),
                command,
            }),
            command,
        };
        #[cfg(windows)]
        job.stand(&beside);
        jobs.push(Arc::new(job));
    }

    /// The chats' processes now. A chat whose CLI ended and left nothing running goes.
    pub fn members(&self) -> Members {
        let mut members = Members::default();
        self.live(|job, pids| {
            #[cfg(windows)]
            let lineage = job.nest.lineage();
            for pid in pids {
                #[cfg(windows)]
                {
                    if lineage.left(*pid) {
                        continue;
                    }
                    if let Some(above) = lineage.above(*pid) {
                        members.above.insert(*pid, above);
                    }
                }
                members.chats.insert(*pid, job.conversation.clone());
            }
            members.roots.insert(job.pid, job.conversation.clone());
            if job.command {
                members.commands.insert(job.pid);
            }
            #[cfg(windows)]
            if let Some(cpu_ms) = job.nest.cpu_ms() {
                members.jobs.insert(
                    job.pid,
                    JobTime {
                        pids: pids.to_vec(),
                        cpu_ms,
                    },
                );
            }
        });
        members
    }

    /// What runs below the process `of` of `chat`, by its id and when it began, which may have ended.
    pub fn below(&self, chat: &str, of: (u32, u64)) -> Vec<(u32, u64)> {
        #[cfg(windows)]
        if let Ok(jobs) = self.jobs.lock() {
            let own = jobs.iter().filter(|job| job.conversation == chat);
            return own.flat_map(|job| job.nest.lineage().below(of)).collect();
        }
        let _ = (chat, of);
        vec![]
    }

    /// The chats' launches inside WSL distributions whose `wsl.exe` still runs.
    pub fn wsl(&self) -> Vec<WslJob> {
        let mut launches = vec![];
        self.live(|job, _| launches.extend(job.wsl.clone()));
        launches
    }

    /// Calls `each` with every job that still holds a process and the processes it holds, and
    /// forgets the others.
    fn live(&self, mut each: impl FnMut(&Job, &[u32])) {
        let Ok(jobs) = self.jobs.lock().map(|jobs| jobs.clone()) else {
            return;
        };
        let mut gone = vec![];
        for job in jobs {
            #[cfg(windows)]
            let Some(pids) = job.nest.pids().filter(|pids| !pids.is_empty()) else {
                gone.push(job.key);
                continue;
            };
            #[cfg(not(windows))]
            let pids: Vec<u32> = vec![];
            #[cfg(unix)]
            if !std::path::Path::new(&format!("/proc/{}", job.pid)).exists() {
                gone.push(job.key);
                continue;
            }
            each(&job, &pids);
        }
        if !gone.is_empty() {
            if let Ok(mut jobs) = self.jobs.lock() {
                jobs.retain(|job| !gone.contains(&job.key));
            }
        }
    }
}

/// Has this thread go ahead of the compilers it tells of: what it does for a process is worth doing as that
/// begins, and little.
pub fn goes_ahead() {
    #[cfg(windows)]
    windows::goes_ahead();
}

/// The process whose window is in front. None where this computer does not tell.
pub fn in_front() -> Option<u32> {
    #[cfg(windows)]
    return windows::in_front();
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
mod windows {
    use super::super::light;
    use super::super::lineage::{Born, Lineage};
    use super::Birth;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::os::windows::io::RawHandle;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard};
    use windows_sys::Win32::Foundation::{
        CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
        JobObjectAssociateCompletionPortInformation, JobObjectBasicAccountingInformation,
        JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        SetInformationJobObject, JOBOBJECT_ASSOCIATE_COMPLETION_PORT,
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_PRIORITY_CLASS,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetExitCodeProcess, GetPriorityClass, GetProcessTimes, OpenProcess,
        QueryFullProcessImageNameW, SetPriorityClass, SetThreadPriority,
        BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
        PROCESS_TERMINATE, THREAD_PRIORITY_HIGHEST,
    };
    use windows_sys::Win32::System::IO::{
        CreateIoCompletionPort, GetQueuedCompletionStatus, PostQueuedCompletionStatus,
    };

    /// JOB_OBJECT_MSG_NEW_PROCESS: a process began in the job; the message carries its id.
    const NEW_PROCESS: u32 = 6;
    /// JOB_OBJECT_MSG_EXIT_PROCESS and JOB_OBJECT_MSG_ABNORMAL_EXIT_PROCESS: one ended.
    const EXIT_PROCESS: u32 = 7;
    const ABNORMAL_EXIT_PROCESS: u32 = 8;
    /// What `Port` posts when it is dropped, under key 0, which no job has.
    const QUIT: u32 = u32::MAX;
    /// How soon after a process began it may still go in the inner job, in units of 100
    /// nanoseconds: later it may have made jobs of its own, whose processes could then no longer
    /// join them.
    const YOUNG: u64 = 30 * 10_000;

    /// What a job tells its port: a process of the job with this key began, or ended.
    pub enum Told {
        Began(usize, u32),
        Ended(usize, u32),
    }

    /// A completion port the chats' jobs tell of their processes, read by a thread of its own,
    /// which closes it once this is dropped.
    pub struct Port(Arc<Raw>);
    struct Raw(HANDLE);
    // A kernel handle is valid from any thread.
    unsafe impl Send for Raw {}
    unsafe impl Sync for Raw {}
    impl Drop for Raw {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    impl Drop for Port {
        fn drop(&mut self) {
            unsafe {
                PostQueuedCompletionStatus(self.0 .0, QUIT, 0, std::ptr::null());
            }
        }
    }

    impl Port {
        pub fn new(mut on: impl FnMut(Told) + Send + 'static) -> Option<Port> {
            let port =
                unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, std::ptr::null_mut(), 0, 1) };
            if port.is_null() {
                return None;
            }
            let raw = Arc::new(Raw(port));
            let reader = raw.clone();
            std::thread::Builder::new()
                .name("chat-job-births".into())
                .spawn(move || {
                    goes_ahead();
                    loop {
                        let (mut message, mut key, mut overlapped) =
                            (0u32, 0usize, std::ptr::null_mut());
                        let read = unsafe {
                            GetQueuedCompletionStatus(
                                reader.0,
                                &mut message,
                                &mut key,
                                &mut overlapped,
                                u32::MAX,
                            )
                        };
                        if read == 0 || (key == 0 && message == QUIT) {
                            break;
                        }
                        let pid = overlapped as usize as u32;
                        match message {
                            NEW_PROCESS => on(Told::Began(key, pid)),
                            EXIT_PROCESS | ABNORMAL_EXIT_PROCESS => on(Told::Ended(key, pid)),
                            _ => {}
                        }
                    }
                })
                .ok()?;
            Some(Port(raw))
        }
    }

    /// A kernel object this app holds open: a job while any of its processes runs, or a process
    /// while it is read.
    struct Handle(HANDLE);
    // A kernel handle is valid from any thread.
    unsafe impl Send for Handle {}
    unsafe impl Sync for Handle {}
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    impl Handle {
        fn new_job() -> Option<Handle> {
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            (!job.is_null()).then_some(Handle(job))
        }

        /// Whether this job's processes may start theirs outside it when they ask to, and the priority
        /// class all of them run in where the job sets it.
        fn limit(&self, leave: bool, class: Option<u32>) -> bool {
            unsafe {
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                let basic = &mut limits.BasicLimitInformation;
                if leave {
                    basic.LimitFlags |= JOB_OBJECT_LIMIT_BREAKAWAY_OK;
                }
                if let Some(class) = class {
                    basic.LimitFlags |= JOB_OBJECT_LIMIT_PRIORITY_CLASS;
                    basic.PriorityClass = class;
                }
                SetInformationJobObject(
                    self.0,
                    JobObjectExtendedLimitInformation,
                    &limits as *const _ as *const c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) != 0
            }
        }

        /// Puts a process in this job.
        fn take(&self, process: HANDLE) -> bool {
            unsafe { AssignProcessToJobObject(self.0, process) != 0 }
        }

        /// Whether a process is in this job, or in one inside it.
        fn holds(&self, process: HANDLE) -> bool {
            let mut held = 0;
            unsafe { IsProcessInJob(process, self.0, &mut held) != 0 && held != 0 }
        }
    }

    /// A chat's jobs, one inside the other, and who started whom in them.
    pub struct Nest {
        /// The chat's, which all its processes stay in.
        job: Handle,
        /// The one inside it, which lets them leave.
        inner: Option<Handle>,
        /// The CLI, by its process id and when it began.
        cli: (u32, u64),
        lineage: Mutex<Lineage>,
    }

    impl Nest {
        /// Jobs for the CLI `process`, which tell `port` of the processes that begin and end in
        /// them under `key`.
        pub fn of(process: RawHandle, pid: u32, port: Option<&Port>, key: usize) -> Option<Nest> {
            let process = process as HANDLE;
            let began = began(process)?;
            let own = path(process);
            let (msys, shell) = (Runtimes::default().msys(&own), shell(&file_name(&own)));
            let job = Handle::new_job()?;
            // Before the CLI joins, so that its first processes are told of too. A job that
            // tells nothing still says whose its processes are.
            if let Some(port) = port {
                let associate = JOBOBJECT_ASSOCIATE_COMPLETION_PORT {
                    CompletionKey: key as *mut c_void,
                    CompletionPort: port.0 .0,
                };
                unsafe {
                    SetInformationJobObject(
                        job.0,
                        JobObjectAssociateCompletionPortInformation,
                        &associate as *const _ as *const c_void,
                        std::mem::size_of::<JOBOBJECT_ASSOCIATE_COMPLETION_PORT>() as u32,
                    );
                }
            }
            if !job.take(process) {
                return None;
            }
            let inner =
                Handle::new_job().filter(|inner| inner.limit(true, None) && inner.take(process));
            if inner.is_none() {
                // Then the chat's own lets them, so that no program is refused.
                job.limit(true, None);
            }
            Some(Nest {
                job,
                inner,
                cli: (pid, began),
                lineage: Mutex::new(Lineage::new(pid, began, msys, shell)),
            })
        }

        /// Has all the chat runs give way to the user's own programs, or run beside them. The job sets it
        /// for every process in it, so none raises itself above them, as the graphics process of a test's
        /// browser does. It cannot set it for some alone: beside a program that is raised, the others keep
        /// what they were set to and hand it on to what they start, until one asks for more.
        pub fn stand(&self, stands: Stands) {
            let limit = |class: Option<u32>| self.job.limit(self.inner.is_none(), class);
            let raised = match stands {
                Stands::Beside => {
                    limit(Some(NORMAL_PRIORITY_CLASS));
                    return;
                }
                Stands::Below => {
                    limit(Some(BELOW_NORMAL_PRIORITY_CLASS));
                    return;
                }
                Stands::BelowBut(raised) => raised,
            };
            limit(None);
            for pid in pids(&self.job).unwrap_or_default() {
                sets(
                    pid,
                    match raised.contains(&pid) {
                        true => NORMAL_PRIORITY_CLASS,
                        false => BELOW_NORMAL_PRIORITY_CLASS,
                    },
                );
            }
        }

        pub fn lineage(&self) -> MutexGuard<'_, Lineage> {
            self.lineage.lock().unwrap_or_else(|e| e.into_inner())
        }

        /// Takes in the process `pid`, which began in the chat's job: remembers what started it,
        /// and puts it in the inner job when it began outside that one, so that what it starts may
        /// leave too. None for the CLI itself, a process that already ended, and one that left its
        /// chat on purpose.
        pub fn began(
            &self,
            conversation: &str,
            pid: u32,
            runtimes: &mut Runtimes,
        ) -> Option<Birth> {
            let process = open(pid)?;
            let began = began(process.0)?;
            if (pid, began) == self.cli {
                return None;
            }
            // Before anything that may wait: it may ask to let one of its own leave any moment.
            let outside = self.inner.as_ref().filter(|inner| !inner.holds(process.0));
            let free = match outside {
                None => Some(0),
                Some(inner) => {
                    let now = now();
                    (now.saturating_sub(began) < YOUNG && inner.take(process.0)).then_some(now)
                }
            };
            let path = path(process.0);
            let name = file_name(&path);
            let born = Born {
                pid,
                began,
                parent: parent(process.0),
                msys: runtimes.msys(&path),
                outside: outside.is_some(),
                free,
                shell: shell(&name),
            };
            let mut lineage = self.lineage();
            lineage.began(born);
            if lineage.left(pid) {
                return None;
            }
            let above = lineage.above(pid).unwrap_or_default();
            let above: Vec<(u32, u64)> = above.iter().map(|one| (one.pid, one.began)).collect();
            let shell = lineage.command(pid);
            let weighs = super::super::ceiling::may_weigh(&name);
            let line_of = |(pid, began): (u32, u64)| {
                let shell = open(pid).filter(|shell| self::began(shell.0) == Some(began))?;
                command_line(shell.0)
            };
            Some(Birth {
                conversation: conversation.into(),
                pid,
                began,
                in_progress: lineage.in_progress(pid),
                since: lineage.since(pid),
                above,
                shell,
                command: weighs.then(|| command_line(process.0)).flatten(),
                shell_line: shell.filter(|_| weighs).and_then(line_of),
                name,
            })
        }

        pub fn ended(&self, pid: u32) {
            self.lineage().ended(pid);
        }

        /// The processes in the chat's job now, or None when it cannot be read.
        pub fn pids(&self) -> Option<Vec<u32>> {
            // Nothing is remembered meanwhile, so what is not among them ended.
            let mut lineage = self.lineage();
            let mut pids = pids(&self.job)?;
            lineage.only(&pids.iter().copied().collect());
            // Windows lists a process for a moment after it told that it ended.
            pids.retain(|pid| lineage.runs(*pid) || runs(*pid));
            Some(pids)
        }

        /// The CPU time every process the chat's job held used since it began, those that ended
        /// included, in milliseconds; None when it cannot be read.
        pub fn cpu_ms(&self) -> Option<u64> {
            cpu_ms(&self.job)
        }
    }

    /// How what a chat runs stands to the user's own programs.
    pub enum Stands<'a> {
        Below,
        Beside,
        /// Below them, but for these processes.
        BelowBut(&'a [u32]),
    }

    /// Has the process `pid` run in the priority `class`, where it does not.
    fn sets(pid: u32, class: u32) {
        let access = PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
        let process = unsafe { OpenProcess(access, 0, pid) };
        if !process.is_null() {
            let process = Handle(process);
            unsafe {
                if GetPriorityClass(process.0) != class {
                    SetPriorityClass(process.0, class);
                }
            }
        }
    }

    fn file_name(path: &Path) -> String {
        let name = path.file_name();
        name.map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Whether the program `name` is a shell that CLIs run their commands with. Not cmd.exe, by which they
    /// start what comes as a script of its own, such as npx, for themselves as well.
    fn shell(name: &str) -> bool {
        const SHELLS: &[&str] = &["bash", "dash", "fish", "powershell", "pwsh", "sh", "zsh"];
        SHELLS.contains(&light::program_name(name).as_str())
    }

    /// Which folders hold programs of Git Bash's runtime (MSYS) or of Cygwin's, beside which they
    /// find it.
    #[derive(Default)]
    pub struct Runtimes(HashMap<PathBuf, bool>);
    impl Runtimes {
        fn msys(&mut self, program: &Path) -> bool {
            let Some(folder) = program.parent() else {
                return false;
            };
            if let Some(known) = self.0.get(folder) {
                return *known;
            }
            let msys = ["msys-2.0.dll", "cygwin1.dll"]
                .iter()
                .any(|runtime| folder.join(runtime).is_file());
            self.0.insert(folder.into(), msys);
            msys
        }
    }

    /// Opens a process to read it and put it in a job, or only to read it when it is not this
    /// user's to change, as one that runs elevated is.
    fn open(pid: u32) -> Option<Handle> {
        [PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0]
            .into_iter()
            .map(|access| unsafe {
                OpenProcess(access | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)
            })
            .find(|handle| !handle.is_null())
            .map(Handle)
    }

    /// Whether a process runs still.
    fn runs(pid: u32) -> bool {
        let mut code = 0;
        open(pid).is_some_and(|process| unsafe {
            GetExitCodeProcess(process.0, &mut code) != 0 && code == STILL_ACTIVE as u32
        })
    }

    fn time(value: &FILETIME) -> u64 {
        (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
    }

    fn now() -> u64 {
        let mut now = FILETIME::default();
        unsafe { GetSystemTimePreciseAsFileTime(&mut now) };
        time(&now)
    }

    /// When a process began, as `machine::read` reads it.
    fn began(process: HANDLE) -> Option<u64> {
        let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        let read =
            unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
        (read != 0).then(|| time(&created))
    }

    /// The program file a process runs.
    fn path(process: HANDLE) -> PathBuf {
        let mut buffer = vec![0u16; 32 * 1024];
        let mut length = buffer.len() as u32;
        let read = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                buffer.as_mut_ptr(),
                &mut length,
            )
        };
        if read == 0 {
            return PathBuf::new();
        }
        String::from_utf16_lossy(&buffer[..length as usize]).into()
    }

    #[link(name = "ntdll", kind = "raw-dylib")]
    extern "system" {
        fn NtQueryInformationProcess(
            process: HANDLE,
            class: u32,
            information: *mut c_void,
            length: u32,
            returned: *mut u32,
        ) -> i32;
    }

    /// ntdll's `UNICODE_STRING`: how many bytes its letters take, and where they stand.
    #[repr(C)]
    #[allow(dead_code)]
    struct Text {
        length: u16,
        most: u16,
        letters: *const u16,
    }
    /// `ProcessCommandLineInformation`: a `Text` with its letters after it.
    const COMMAND_LINE: u32 = 60;

    /// The command line a process was started with.
    fn command_line(process: HANDLE) -> Option<String> {
        // Whole words of 8 bytes, as the text's own address needs.
        let mut buffer = vec![0u64; 512];
        loop {
            let size = std::mem::size_of_val(buffer.as_slice()) as u32;
            let mut needed = 0;
            let status = unsafe {
                NtQueryInformationProcess(
                    process,
                    COMMAND_LINE,
                    buffer.as_mut_ptr().cast(),
                    size,
                    &mut needed,
                )
            };
            if status >= 0 {
                break;
            }
            // A command line has 32,767 letters at most.
            if needed <= size || needed > 1 << 17 {
                return None;
            }
            buffer = vec![0; needed as usize / 8 + 1];
        }
        let text = unsafe { &*buffer.as_ptr().cast::<Text>() };
        if text.letters.is_null() {
            return None;
        }
        let letters =
            unsafe { std::slice::from_raw_parts(text.letters, usize::from(text.length) / 2) };
        Some(String::from_utf16_lossy(letters))
    }

    pub fn goes_ahead() {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    }

    /// The process whose window is in front, which the user works with.
    pub fn in_front() -> Option<u32> {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
        (pid != 0).then_some(pid)
    }

    /// winternl.h's `PROCESS_BASIC_INFORMATION`, whose `Reserved3` holds the parent's id.
    #[repr(C)]
    #[allow(dead_code)]
    struct Basic {
        exit_status: i32,
        peb: *mut c_void,
        affinity: usize,
        priority: i32,
        pid: usize,
        parent: usize,
    }

    /// The id of what started a process, which may have ended since; zero when it cannot be read.
    fn parent(process: HANDLE) -> u32 {
        const PROCESS_BASIC_INFORMATION: u32 = 0;
        let mut basic: Basic = unsafe { std::mem::zeroed() };
        let status = unsafe {
            NtQueryInformationProcess(
                process,
                PROCESS_BASIC_INFORMATION,
                (&mut basic as *mut Basic).cast(),
                std::mem::size_of::<Basic>() as u32,
                std::ptr::null_mut(),
            )
        };
        if status < 0 {
            0
        } else {
            basic.parent as u32
        }
    }

    /// The CPU time every process the job held used since it began, those that ended included,
    /// in milliseconds; None when it cannot be read.
    fn cpu_ms(job: &Handle) -> Option<u64> {
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let read = unsafe {
            QueryInformationJobObject(
                job.0,
                JobObjectBasicAccountingInformation,
                &mut info as *mut _ as *mut c_void,
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        // In units of 100 nanoseconds.
        (read != 0)
            .then(|| (info.TotalUserTime.max(0) + info.TotalKernelTime.max(0)) as u64 / 10_000)
    }

    /// The processes in a job now, or None when it cannot be read.
    fn pids(job: &Handle) -> Option<Vec<u32>> {
        // JOBOBJECT_BASIC_PROCESS_ID_LIST: two 32-bit counts, then one id per pointer-sized slot.
        let mut slots = 64usize;
        loop {
            let mut list = vec![0usize; 1 + slots];
            let read = unsafe {
                QueryInformationJobObject(
                    job.0,
                    JobObjectBasicProcessIdList,
                    list.as_mut_ptr() as *mut c_void,
                    (list.len() * std::mem::size_of::<usize>()) as u32,
                    std::ptr::null_mut(),
                )
            };
            let header = list[0] as u64;
            let (assigned, listed) = (header as u32 as usize, (header >> 32) as u32 as usize);
            if read != 0 && listed >= assigned {
                return Some(
                    list[1..1 + listed.min(slots)]
                        .iter()
                        .map(|id| *id as u32)
                        .collect(),
                );
            }
            if assigned <= slots && read == 0 {
                return None;
            }
            slots = assigned.max(slots * 2);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::machine::{self, Owner, Owners};
    use super::super::programs;
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// A chat's CLI, which runs `command` as Claude Code runs its commands in Git Bash, then
    /// waits: its jobs, and itself. None where Git for Windows is not installed.
    fn cli_in_git_bash(folder: &Path, command: &str) -> Option<(Jobs, tokio::process::Child)> {
        use std::os::windows::process::CommandExt;
        let Some(bash) = crate::console::installed_git_bash() else {
            eprintln!("Git for Windows is not installed: nothing to check");
            return None;
        };
        let script = folder.join("command.sh");
        std::fs::write(&script, command).unwrap();
        let mut cli = std::process::Command::new("cmd.exe");
        cli.raw_arg(format!(
            "/S /C \"\"{}\" \"{}\" & ping -n 60 127.0.0.1 >NUL\"",
            bash.display(),
            script.display()
        ))
        .current_dir(folder)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x08000000);
        let cli = tokio::process::Command::from(cli)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let jobs = Jobs::default();
        jobs.watch(|_| {});
        jobs.adopt("chat-a", &cli, None);
        Some((jobs, cli))
    }

    /// Waits until `found` tells something of a reading of the computer, of which a full one takes long to
    /// start a program.
    async fn eventually<T>(
        jobs: &Jobs,
        mut found: impl FnMut(&machine::Reading, &Members) -> Option<T>,
    ) -> T {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let (reading, members) = (machine::read().unwrap(), jobs.members());
            if let Some(found) = found(&reading, &members) {
                return found;
            }
            assert!(Instant::now() < until, "{members:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// The process whose program is `name`, among those of a reading that `of` takes.
    fn named(reading: &machine::Reading, name: &str, of: impl Fn(u32) -> bool) -> Option<u32> {
        reading
            .processes
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name) && of(p.pid))
            .map(|p| p.pid)
    }

    /// Ends what a test left running.
    async fn end(jobs: &Jobs, cli: &mut tokio::process::Child, more: &[u32]) {
        let left = programs::now(jobs.members()).await;
        programs::stop(left.into_values().flatten().collect()).await;
        crate::runner::kill_tree(cli).await;
        for pid in jobs.members().chats.keys().chain(more) {
            let _ = std::process::Command::new("taskkill.exe")
                .args(["/F", "/PID", &pid.to_string()])
                .output();
        }
    }

    /// Git Bash starts its programs outside their job whenever it lets them, through copies of
    /// itself that end as they begin: what a script there runs, as `npx playwright test` runs
    /// node, is the chat's work nonetheless, and what a command leaves running is its program.
    #[tokio::test]
    async fn what_git_bash_runs_is_its_chat_s() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(
            folder.path().join("script.sh"),
            // Ends by itself when a failure leaves it running.
            "#!/usr/bin/env bash\npowershell.exe -NoProfile -NonInteractive -Command '$end = (Get-Date).AddSeconds(120); while ((Get-Date) -lt $end -and -not (Test-Path done)) { }'\ntrue\n",
        )
        .unwrap();
        let Some((jobs, mut cli)) = cli_in_git_bash(
            folder.path(),
            "./script.sh | cat\nrm done\n./script.sh > /dev/null 2>&1 &\n",
        ) else {
            return;
        };
        let ours = |members: &Members, pid: u32| {
            members.chats.get(&pid).map(String::as_str) == Some("chat-a")
        };
        let busy = eventually(&jobs, |reading, members| {
            named(reading, "powershell.exe", |pid| ours(members, pid))
        })
        .await;
        let cpu_ms = |reading: &machine::Reading| {
            let process = reading.processes.iter().find(|p| p.pid == busy).unwrap();
            process.cpu_ms as f64
        };
        let first = (machine::read().unwrap(), jobs.members());
        // Until it was given some of a core, of which a full computer had none for two seconds.
        let mut second = (machine::read().unwrap(), jobs.members());
        for _ in 0..30 {
            tokio::time::sleep(Duration::from_secs(2)).await;
            second = (machine::read().unwrap(), jobs.members());
            if cpu_ms(&second.0) > cpu_ms(&first.0) {
                break;
            }
        }
        let owners = Owners::new(&second.0, &second.1, std::process::id());
        assert_eq!(owners.of(busy), Owner::Chat("chat-a".into()));
        // What its loop used is the chat's work, however much of a core the computer gave it, and
        // nothing was left running. The two are read one after the other.
        let seconds = (second.0.at - first.0.at).as_secs_f64();
        let used = (cpu_ms(&second.0) - cpu_ms(&first.0)) / 1000.0 / seconds;
        let work = machine::work((&first.0, &first.1), (&second.0, &second.1));
        assert!(
            used > 0.0 && work["chat-a"] >= used / 2.0,
            "{used} {work:?}"
        );
        let none = std::collections::HashSet::new();
        let left = programs::left_running(&second.0, &second.1, None, &none);
        assert!(left.is_empty(), "{left:?}");

        // The command ends, with the script it started last still running.
        std::fs::write(folder.path().join("done"), "").unwrap();
        let program = eventually(&jobs, |reading, members| {
            let left = programs::left_running(reading, members, None, &none).remove("chat-a")?;
            left.into_iter().find(|program| {
                named(reading, "powershell.exe", |pid| {
                    pid != busy && program.processes.iter().any(|(p, _)| *p == pid)
                })
                .is_some()
            })
        })
        .await;
        assert_eq!(program.name.to_ascii_lowercase(), "bash.exe");
        end(&jobs, &mut cli, &[]).await;
    }

    /// Run by the test below as a program of its own, which insists on starting a process outside
    /// its job and writes what Windows answered.
    #[test]
    #[ignore = "started by a_program_may_still_leave_its_job_on_purpose"]
    fn leaves_its_job() {
        use std::os::windows::process::CommandExt;
        let Some(answer) = std::env::var_os("AGENT_STUDIO_TEST_LEAVES").map(PathBuf::from) else {
            return;
        };
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let started = std::process::Command::new("ping.exe")
            .args(["-n", "60", "127.0.0.2"])
            .stdout(std::process::Stdio::null())
            .creation_flags(CREATE_BREAKAWAY_FROM_JOB | 0x08000000)
            .spawn();
        let text = match started {
            Ok(child) => child.id().to_string(),
            Err(error) => error.to_string(),
        };
        std::fs::write(answer.with_extension("partial"), text).unwrap();
        std::fs::rename(answer.with_extension("partial"), answer).unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }

    /// A program that insists on leaving its job may, as Unreal's trace server does, also from
    /// Git Bash, whose programs leave without meaning it; what left on purpose is not its chat's.
    #[tokio::test]
    async fn a_program_may_still_leave_its_job_on_purpose() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(
            folder.path().join("script.sh"),
            "#!/usr/bin/env bash\nAGENT_STUDIO_TEST_LEAVES=left.txt \"$1\" --exact reservations::jobs::tests::leaves_its_job --ignored\ntrue\n",
        )
        .unwrap();
        let program = std::env::current_exe().unwrap();
        let Some((jobs, mut cli)) = cli_in_git_bash(
            folder.path(),
            &format!("./script.sh '{}' | cat\n", program.display()),
        ) else {
            return;
        };
        let answer = folder.path().join("left.txt");
        let answer = eventually(&jobs, |_, _| std::fs::read_to_string(&answer).ok()).await;
        let left: u32 = answer.parse().expect(&answer);
        let (reading, members) = (machine::read().unwrap(), jobs.members());
        let name = program.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            named(&reading, &name, |pid| members.chats.contains_key(&pid)).is_some(),
            "{members:?}"
        );
        assert!(reading.processes.iter().any(|p| p.pid == left));
        assert!(!members.chats.contains_key(&left), "{members:?}");
        let none = std::collections::HashSet::new();
        let running = programs::left_running(&reading, &members, None, &none);
        assert!(running.is_empty(), "{running:?}");
        end(&jobs, &mut cli, &[left]).await;
    }

    #[tokio::test]
    async fn a_chats_cli_and_what_it_starts_belong_to_its_chat() {
        let mut child = tokio::process::Command::new("cmd.exe")
            .args(["/C", "ping -n 30 127.0.0.1 >NUL"])
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let jobs = Jobs::default();
        jobs.adopt("chat-a", &child, None);
        // The ping cmd.exe started joins the job too, on a full computer after more than five seconds.
        let mut members = jobs.members();
        for _ in 0..600 {
            if members.chats.len() >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            members = jobs.members();
        }
        let pid = child.id().unwrap();
        assert_eq!(members.chats.get(&pid).map(String::as_str), Some("chat-a"));
        assert_eq!(members.roots.get(&pid).map(String::as_str), Some("chat-a"));
        assert!(members.chats.len() >= 2, "{members:?}");
        crate::runner::kill_tree(&mut child).await;
        // Once nothing of the chat runs, it is no longer followed.
        for _ in 0..600 {
            if jobs.members().roots.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(jobs.members().roots.is_empty());
    }
}
