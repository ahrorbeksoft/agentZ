//! Starting `agentz-server run` on Windows with only the handles it's given: its log, and
//! `NUL` for its input. Windows hands a child every handle its parent marked inheritable, not
//! only its standard ones, and std's `Command` asks for that, with no stable way to name which.
//! A server `start` started from Git Bash over SSH so held bash's copies of sshd's pipes, which
//! MSYS passes to every native program it runs, and the SSH session stayed open for as long as
//! the server ran. `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` limits what the server inherits.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::os::windows::process::ExitStatusExt as _;
use std::path::Path;
use std::process::ExitStatus;

use anyhow::{Context as _, Result, bail};
use windows_sys::Win32::Foundation::{
    HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

/// A server [`spawn`] started.
pub struct ServerChild {
    process: OwnedHandle,
    pid: u32,
}

impl ServerChild {
    pub fn id(&self) -> u32 {
        self.pid
    }

    /// How it exited, if it has.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.wait_for(0)
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.wait_for(INFINITE)? {
                return Ok(status);
            }
        }
    }

    pub fn kill(&mut self) -> io::Result<()> {
        // SAFETY: the handle is the process's, open while `self` is.
        if unsafe { TerminateProcess(self.process.as_raw_handle(), 1) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        // One that has exited can't be ended, which is what was wanted.
        match self.try_wait()? {
            Some(_) => Ok(()),
            None => Err(error),
        }
    }

    fn wait_for(&self, milliseconds: u32) -> io::Result<Option<ExitStatus>> {
        let process = self.process.as_raw_handle();
        // SAFETY: the handle is the process's, open while `self` is.
        match unsafe { WaitForSingleObject(process, milliseconds) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                // SAFETY: as above, and `code` is writable.
                if unsafe { GetExitCodeProcess(process, &mut code) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(Some(ExitStatus::from_raw(code)))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

/// Starts `executable` with `arguments` (plain words, which need no quoting) in a process group
/// of its own with a console of its own that has no window, so Ctrl+C and closing the console
/// it was started from don't reach it, and the programs it runs share that hidden console
/// rather than each opening a window. Its output goes to `log`; it gets this process's
/// environment with `environment` set over it.
pub fn spawn(
    executable: &Path,
    arguments: &[&str],
    log: &File,
    environment: &[(&str, &OsStr)],
) -> Result<ServerChild> {
    // Inheritable only so the list below can name them: nothing else is passed.
    let input = inheritable(File::open("NUL").context("opening NUL")?)?;
    let output = inheritable(log.try_clone().context("opening the log")?)?;
    let error = inheritable(log.try_clone().context("opening the log")?)?;
    let handles: [HANDLE; 3] = [
        input.as_raw_handle(),
        output.as_raw_handle(),
        error.as_raw_handle(),
    ];
    let attributes = AttributeList::with_handles(&handles)?;

    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = handles[0];
    startup.StartupInfo.hStdOutput = handles[1];
    startup.StartupInfo.hStdError = handles[2];
    startup.lpAttributeList = attributes.pointer();

    let application = wide(executable.as_os_str());
    let mut command_line = OsString::from(format!("\"{}\"", executable.display()));
    for argument in arguments {
        command_line.push(" ");
        command_line.push(argument);
    }
    let mut command_line = wide(&command_line);
    let environment = (!environment.is_empty()).then(|| environment_block(environment));
    let mut information = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is to a value alive for the call: the NUL-terminated strings, the
    // environment block, and the startup information with its attribute list.
    let created = unsafe {
        CreateProcessW(
            application.as_ptr(),
            command_line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_NEW_PROCESS_GROUP
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT,
            environment
                .as_ref()
                .map_or(std::ptr::null(), |block| block.as_ptr().cast()),
            std::ptr::null(),
            &startup.StartupInfo,
            &mut information,
        )
    };
    if created == 0 {
        return Err(io::Error::last_os_error())
            .with_context(|| format!("starting {}", executable.display()));
    }
    // SAFETY: CreateProcessW opened both handles for this process, which owns them now.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(information.hProcess),
            OwnedHandle::from_raw_handle(information.hThread),
        )
    };
    drop(thread);
    Ok(ServerChild {
        process,
        pid: information.dwProcessId,
    })
}

fn inheritable(file: File) -> Result<File> {
    // SAFETY: the handle is the file's, open while it is; only its inherit flag changes.
    if unsafe {
        SetHandleInformation(
            file.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        )
    } == 0
    {
        return Err(io::Error::last_os_error()).context("readying a handle for the server");
    }
    Ok(file)
}

/// A process thread attribute list naming the only handles a child inherits.
struct AttributeList {
    /// Aligned storage for the list, which Windows sizes.
    storage: Vec<u64>,
}

impl AttributeList {
    fn with_handles(handles: &[HANDLE; 3]) -> Result<Self> {
        let mut size = 0;
        // SAFETY: with no list, only reports the size one needs; it fails, as it must.
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
        if size == 0 {
            return Err(io::Error::last_os_error()).context("sizing the attribute list");
        }
        let mut storage = vec![0u64; size.div_ceil(size_of::<u64>())];
        // SAFETY: the storage holds at least `size` bytes.
        if unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 1, 0, &mut size)
        } == 0
        {
            return Err(io::Error::last_os_error()).context("making the attribute list");
        }
        // Moving the vector leaves its buffer, the list, where it is.
        let list = Self { storage };
        // SAFETY: the list is initialized, and `handles` outlives it: the caller keeps both
        // until the process is created.
        let updated = unsafe {
            UpdateProcThreadAttribute(
                list.pointer(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(handles),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if updated == 0 {
            return Err(io::Error::last_os_error()).context("naming the server's handles");
        }
        Ok(list)
    }

    fn pointer(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_ptr().cast_mut().cast()
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: the list was initialized (see `with_handles`).
        unsafe { DeleteProcThreadAttributeList(self.pointer()) };
    }
}

/// This process's environment with `overrides` set, as `CreateProcessW` takes it: sorted by
/// name regardless of case, each `name=value` NUL-terminated, and a NUL after the last.
fn environment_block(overrides: &[(&str, &OsStr)]) -> Vec<u16> {
    let mut variables: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| {
            !overrides
                .iter()
                .any(|(overridden, _)| name.to_string_lossy().eq_ignore_ascii_case(overridden))
        })
        .collect();
    variables.extend(
        overrides
            .iter()
            .map(|(name, value)| (OsString::from(name), value.to_os_string())),
    );
    variables.sort_by_key(|(name, _)| name.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (name, value) in variables {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server gets the log and nothing else of this process's: a handle this process
    /// made inheritable, as bash's copies of sshd's pipes are, stays out of it, so a reader of
    /// that pipe sees its end once this process lets go.
    #[test]
    fn the_child_inherits_only_its_log() {
        let folder = tempfile::tempdir().expect("a folder");
        let log = File::create(folder.path().join("log")).expect("the log");
        let (reader, writer) = std::io::pipe().expect("a pipe");
        let writer = inheritable(File::from(OwnedHandle::from(writer))).expect("inheritable");
        let mut child = spawn(
            Path::new(r"C:\Windows\System32\PING.EXE"),
            &["-n", "4", "127.0.0.1"],
            &log,
            &[("AGENTZ_SPAWN_TEST", OsStr::new("1"))],
        )
        .expect("starts");
        drop(writer);
        // The pipe ends at once, though the child runs for three seconds more.
        let started = std::time::Instant::now();
        let mut reader = reader;
        let mut rest = Vec::new();
        std::io::Read::read_to_end(&mut reader, &mut rest).expect("reads to the end");
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(child.try_wait().expect("asks").is_none());
        assert!(child.wait().expect("waits").success());
        let output = std::fs::read_to_string(folder.path().join("log")).expect("the log");
        assert!(output.contains("127.0.0.1"), "{output}");
    }
}
