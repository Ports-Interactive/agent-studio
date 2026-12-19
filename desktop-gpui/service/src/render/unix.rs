use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::{self, PipeReader, PipeWriter},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub(super) struct Process(Child);

fn above_stdio(pipe: &impl AsRawFd) -> io::Result<OwnedFd> {
    // Reserve 3 and 4 for Chromium, even when all standard streams are closed.
    // SAFETY: the source endpoint is live. fcntl creates an independent
    // descriptor with close-on-exec. Only this OwnedFd owns the duplicate.
    let fd = unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 5) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

impl Process {
    pub(super) fn start(
        exe: &Path,
        home: &Path,
        args: Vec<OsString>,
        env: BTreeMap<&str, OsString>,
        read: PipeReader,
        write: PipeWriter,
    ) -> io::Result<Self> {
        let input = above_stdio(&read)?;
        let output = above_stdio(&write)?;
        let mut child = Command::new(exe);
        child
            .args(args)
            .current_dir(home)
            .env_clear()
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: both descriptor copies remain live until spawn. Only
        // async-signal-safe dup2 runs between fork and exec. No shell.
        unsafe {
            child.pre_exec(move || {
                if libc::dup2(input.as_raw_fd(), 3) < 0 || libc::dup2(output.as_raw_fd(), 4) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        child.spawn().map(Self)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // The data pipes are already closed. This wait guards only process
        // teardown, never the duration of loading or rendering a model.
        let end = Instant::now() + Duration::from_secs(5);
        while self.0.try_wait().is_ok_and(|status| status.is_none()) {
            if Instant::now() >= end {
                let _ = self.0.kill();
                let _ = self.0.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
