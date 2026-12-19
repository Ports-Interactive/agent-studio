//! The parent is a native Windows program without a C runtime descriptor
//! table to inherit. Tell Chromium the two custom handles explicitly, and
//! restrict inheritance to those handles in the process attribute list.
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    io::{self, PipeReader, PipeWriter},
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_TIMEOUT},
    System::Threading::{
        CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
        DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
        InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
        STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    },
};

pub(super) struct Process(OwnedHandle);

fn wide(value: &OsStr) -> io::Result<Vec<u16>> {
    let mut chars: Vec<_> = value.encode_wide().collect();
    if chars.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    chars.push(0);
    Ok(chars)
}

fn command_line(executable: &Path, args: Vec<OsString>) -> io::Result<Vec<u16>> {
    let mut line = OsString::new();
    for value in std::iter::once(executable.as_os_str().to_owned()).chain(args) {
        // All arguments are fixed flags, integers or absolute paths ending
        // in file names. There is no command interpreter and no user text.
        if value.encode_wide().any(|c| c == 34) || value.encode_wide().last() == Some(92) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if !line.is_empty() {
            line.push(" ");
        }
        line.push("\"");
        line.push(value);
        line.push("\"");
    }
    wide(&line)
}

impl Process {
    pub(super) fn start(
        exe: &Path,
        home: &Path,
        mut args: Vec<OsString>,
        env: BTreeMap<&str, OsString>,
        read: PipeReader,
        write: PipeWriter,
    ) -> io::Result<Self> {
        let handles = [read.as_raw_handle(), write.as_raw_handle()];
        args.push(
            format!(
                "--remote-debugging-io-pipes={},{}",
                handles[0] as usize, handles[1] as usize
            )
            .into(),
        );
        let mut line = command_line(exe, args)?;
        let program = wide(exe.as_os_str())?;
        let cwd = wide(home.as_os_str())?;
        let mut block = Vec::new();
        for (name, value) in env
            .into_iter()
            .map(|(k, v)| (k.to_ascii_uppercase(), v))
            .collect::<BTreeMap<_, _>>()
        {
            let mut pair = OsString::from(name);
            pair.push("=");
            pair.push(value);
            block.extend(wide(&pair)?);
        }
        block.push(0);

        // SAFETY: both pipe endpoints belong solely to this launch. The
        // aligned list, handle array and all nul-terminated argument and
        // environment storage stay in scope through CreateProcessW. We
        // delete the initialized list on both success and failure.
        unsafe {
            for handle in handles {
                if SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) == 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            let mut size = 0;
            InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut size);
            if size == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list = storage.as_mut_ptr().cast();
            if InitializeProcThreadAttributeList(list, 1, 0, &mut size) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut startup = STARTUPINFOEXW::default();
            startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            startup.lpAttributeList = list;
            let mut info = PROCESS_INFORMATION::default();
            let failed = UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(&handles),
                ptr::null_mut(),
                ptr::null_mut(),
            ) == 0
                || CreateProcessW(
                    program.as_ptr(),
                    line.as_mut_ptr(),
                    ptr::null(),
                    ptr::null(),
                    1,
                    CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
                    block.as_ptr().cast(),
                    cwd.as_ptr(),
                    &startup.StartupInfo,
                    &mut info,
                ) == 0;
            let error = failed.then(io::Error::last_os_error);
            DeleteProcThreadAttributeList(list);
            if let Some(error) = error {
                return Err(error);
            }
            CloseHandle(info.hThread);
            Ok(Self(OwnedHandle::from_raw_handle(info.hProcess)))
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: only the exact browser created here is addressed. Its
        // pipes have closed. Never time out work in progress.
        unsafe {
            let child = self.0.as_raw_handle();
            if WaitForSingleObject(child, 5000) == WAIT_TIMEOUT {
                TerminateProcess(child, 1);
                WaitForSingleObject(child, 5000);
            }
        }
    }
}
