//! Where programs are found on a Mac. An app opened from the Dock or the Finder has launchd's PATH,
//! which names macOS's own folders alone. What its user installed, as Homebrew's git or node, is on
//! the PATH that their shell's start files make for a terminal: agents could not run it by its name
//! (found 2026-12-30). So the agents, and whatever else the app runs, get the terminal's.
//!
//! A shell may take its time to say it. So the app goes by what it said last, kept in the app's
//! data, and asks once beside its work, for the next start. Only the very first start waits, and the
//! first one after somebody changed what the shell goes by, as an installer does.
use std::{
    env,
    ffi::{OsStr, OsString},
    io::{BufRead, BufReader},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{mpsc, OnceLock},
    thread,
    time::Duration,
};

/// launchd's own. An app that has any other was started by a terminal, or by who chose it.
const LAUNCHD: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const FILE: &str = "search-path";
/// How long the first start waits for a shell, which took the owner's 0.9 seconds at its slowest, and
/// after how long one that hangs is ended.
const FIRST: Duration = Duration::from_secs(5);
const LATER: Duration = Duration::from_secs(60);

/// What a terminal's PATH is made of: by macOS for every shell, and by the start files of zsh, bash
/// and fish.
const MADE_OF: [&str; 7] = [
    "/etc/paths",
    "/etc/paths.d",
    "/etc/profile",
    "/etc/bashrc",
    "/etc/zshenv",
    "/etc/zprofile",
    "/etc/zshrc",
];
const AND_AT_HOME: [&str; 11] = [
    ".zshenv",
    ".zprofile",
    ".zshrc",
    ".zlogin",
    ".profile",
    ".bash_profile",
    ".bash_login",
    ".bashrc",
    ".config/fish/config.fish",
    ".config/fish/conf.d",
    ".config/fish/fish_variables",
];

/// Where the answer is kept, in an app that has yet to ask for the next one.
static ASKS: OnceLock<PathBuf> = OnceLock::new();

/// Gives this process its user's own PATH, before any thread or program of it starts.
pub fn begin(identifier: &str) {
    if env::var_os("PATH").as_deref() != Some(OsStr::new(LAUNCHD)) {
        return;
    }
    let Some(data) = dirs::data_local_dir() else {
        return;
    };
    let file = data.join(identifier).join(FILE);
    let home = dirs::home_dir().unwrap_or_default();
    let at_home = AND_AT_HOME.iter().map(|name| home.join(name));
    let made_of = MADE_OF.iter().map(PathBuf::from).chain(at_home);
    let before = kept(&file);
    let path = if before.is_some() && !changed_since(&file, made_of) {
        let _ = ASKS.set(file);
        before.unwrap_or_default()
    } else {
        let path = asked(&shell(), FIRST);
        if path.is_none() {
            let _ = ASKS.set(file.clone());
        }
        // Nothing is kept as well: no other start waits for a shell that hangs.
        let path = path.or(before).unwrap_or_default();
        keep(&file, &path);
        path
    };
    if !path.is_empty() {
        // Never later: whoever reads the environment meanwhile would read what is written over.
        env::set_var("PATH", with_launchds(&path));
    }
}

/// Asks the shell for the next start, for what its user installed or changed since the last answer.
pub(crate) fn follow() {
    if let Some(file) = ASKS.get() {
        thread::spawn(|| {
            if let Some(path) = asked(&shell(), LATER) {
                keep(file, &path);
            }
        });
    }
}

/// Whether any of `made_of` was changed after `file` was written.
fn changed_since(file: &Path, made_of: impl IntoIterator<Item = PathBuf>) -> bool {
    let changed = |path: &Path| std::fs::metadata(path).and_then(|found| found.modified());
    let Ok(written) = changed(file) else {
        return true;
    };
    let mut made_of = made_of.into_iter();
    made_of.any(|path| changed(&path).is_ok_and(|changed| changed > written))
}

fn kept(file: &Path) -> Option<OsString> {
    std::fs::read(file).ok().map(OsString::from_vec)
}

/// One that cannot be kept is asked for again at the next start.
fn keep(file: &Path, path: &OsStr) {
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(file, path.as_bytes());
}

/// The folders of `path`, then launchd's that are not among them.
fn with_launchds(path: &OsStr) -> OsString {
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in env::split_paths(path).chain(env::split_paths(LAUNCHD)) {
        // Any other stands for wherever a program happens to run: an empty one, and the
        // `~/.dotnet/tools` that .NET puts into every shell's.
        if folder.is_absolute() && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    env::join_paths(folders).unwrap_or_else(|_| LAUNCHD.into())
}

fn shell() -> PathBuf {
    env::var_os("SHELL")
        .filter(|shell| !shell.is_empty())
        .map_or_else(|| "/bin/zsh".into(), PathBuf::from)
}

/// The PATH a terminal of this shell begins with, if it says so in time.
fn asked(shell: &Path, longest: Duration) -> Option<OsString> {
    // Its start files print what they like before it, on a line they may leave open.
    let mark = uuid::Uuid::new_v4().to_string();
    let mut command = Command::new(shell);
    command
        .args(["-l", "-i", "-c"])
        .arg(format!(
            "/bin/echo; /bin/echo {mark}; /usr/bin/printenv PATH"
        ))
        // From where a terminal begins: with this app's own, a folder its user took out would stay.
        .env("PATH", LAUNCHD)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: both calls may be made between fork and exec.
    unsafe {
        command.pre_exec(|| {
            // An interactive shell takes hold of a terminal it finds. In a session of its own there is
            // none, and it is ended together with what it started.
            libc::setsid();
            // One that hangs, as it starts or as it ends, does not outlast this, nor the app by more.
            libc::alarm(LATER.as_secs() as libc::c_uint);
            Ok(())
        });
    }
    let mut child = command.spawn().ok()?;
    let session = child.id() as libc::pid_t;
    let output = BufReader::new(child.stdout.take()?);
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
        // No further than that line: what the start files left running may hold the output open.
        let mut lines = output.split(b'\n').map_while(Result::ok);
        if lines.any(|line| line == mark.as_bytes()) {
            let _ = tell.send(lines.next());
        }
        let _ = child.wait();
    });
    let path = told.recv_timeout(longest).ok().flatten();
    if path.is_none() {
        // SAFETY: a signal to the session begun above, whose shell has not been waited for or is gone.
        unsafe { libc::killpg(session, libc::SIGKILL) };
    }
    path.filter(|path| path.contains(&b'/'))
        .map(OsString::from_vec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::fs::PermissionsExt, time::Instant};

    /// A shell whose start files are `start`, called as a real one is.
    fn shell_with(folder: &Path, start: &str) -> PathBuf {
        let shell = folder.join("shell");
        let text =
            format!("#!/bin/sh\n[ \"$1 $2 $3\" = '-l -i -c' ] || exit 9\n{start}\neval \"$4\"\n");
        std::fs::write(&shell, text).unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o700)).unwrap();
        shell
    }

    #[test]
    fn a_shell_says_its_path_whatever_its_start_files_print_and_leave_running() {
        let folder = tempfile::tempdir().unwrap();
        // It begins with launchd's folders, whatever this process has by then.
        let start = "printf 'Welcome back'\nsleep 20 &\nexport PATH=\"/opt/homebrew/bin:$PATH\"";
        let shell = shell_with(folder.path(), start);
        let began = Instant::now();
        let path = asked(&shell, Duration::from_secs(15));
        assert_eq!(path, Some(format!("/opt/homebrew/bin:{LAUNCHD}").into()));
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_shell_that_hangs_ends_or_is_none_says_nothing_and_does_not_stay() {
        let folder = tempfile::tempdir().unwrap();
        let began = Instant::now();
        let hangs = shell_with(folder.path(), "sleep 20 &\necho $! > \"$0.started\"\nwait");
        assert_eq!(asked(&hangs, Duration::from_secs(2)), None);
        let started = std::fs::read_to_string(folder.path().join("shell.started")).unwrap();
        let started: libc::pid_t = started.trim().parse().unwrap();
        // SAFETY: signal 0 only asks whether there is such a process.
        let is_there = || unsafe { libc::kill(started, 0) } == 0;
        while is_there() {
            assert!(began.elapsed() < Duration::from_secs(10), "it stayed");
            thread::sleep(Duration::from_millis(20));
        }
        let ends = shell_with(folder.path(), "exit 1");
        assert_eq!(asked(&ends, Duration::from_secs(15)), None);
        let none = Path::new("/no/such/shell");
        assert_eq!(asked(none, Duration::from_secs(15)), None);
        assert!(began.elapsed() < Duration::from_secs(12));
    }

    #[test]
    fn the_users_folders_come_first_and_none_of_macos_is_lost() {
        for (said, comes) in [
            (
                "/opt/homebrew/bin:/usr/bin",
                "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin",
            ),
            (
                ":/a::~/.dotnet/tools:/a:/bin",
                "/a:/bin:/usr/bin:/usr/sbin:/sbin",
            ),
            (LAUNCHD, LAUNCHD),
        ] {
            assert_eq!(with_launchds(OsStr::new(said)), OsStr::new(comes), "{said}");
        }
    }

    #[test]
    fn a_start_file_changed_since_the_shell_was_asked_is_noticed() {
        let folder = tempfile::tempdir().unwrap();
        let [file, start, none] =
            [FILE, ".zprofile", ".zshrc"].map(|name| folder.path().join(name));
        let noticed = || changed_since(&file, [none.clone(), start.clone()]);
        assert!(noticed(), "nothing was kept yet");
        keep(&file, OsStr::new("/opt/homebrew/bin"));
        std::fs::write(&start, "").unwrap();
        let written = std::fs::metadata(&file).unwrap().modified().unwrap();
        for (seconds, later) in [(60, false), (0, false), (60, true)] {
            let by = Duration::from_secs(seconds);
            let at = if later { written + by } else { written - by };
            let start = std::fs::File::options().write(true).open(&start).unwrap();
            start.set_modified(at).unwrap();
            assert_eq!(noticed(), later, "{seconds}");
        }
    }

    #[test]
    fn what_a_shell_said_is_kept_for_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("app").join(FILE);
        assert_eq!(kept(&file), None);
        for said in ["/opt/homebrew/bin:/usr/bin", ""] {
            keep(&file, OsStr::new(said));
            assert_eq!(kept(&file).as_deref(), Some(OsStr::new(said)));
        }
    }
}
