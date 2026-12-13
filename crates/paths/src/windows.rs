//! Windows' user identity, which names the server's named pipe.

use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// The pipe is machine-wide, so a hash of the user's SID keeps other users' servers apart
/// without naming the account in the pipe's path; and of the data directory, which has a
/// server of its own as `server.sock` gives it on Unix (a scratch `AGENTZ_DATA_DIR`'s, a
/// test's), so one never reaches the user's own; lowercased first, as Windows' paths ignore case.
pub fn server_pipe(data_dir: &Path) -> PathBuf {
    let user = user_sid().unwrap_or_else(|error| {
        let domain = std::env::var("USERDOMAIN").unwrap_or_default();
        let name = std::env::var("USERNAME").unwrap_or_default();
        log_fallback(&error);
        format!("{domain}\\{name}")
    });
    let folder = data_dir.to_string_lossy().to_lowercase();
    let identity = format!("{user}\n{folder}");
    PathBuf::from(format!(r"\\.\pipe\agentz-{:016x}", stable_hash(&identity)))
}

fn log_fallback(error: &io::Error) {
    // `paths` has no logger of its own; the pipe still needs a stable owner-specific name if
    // the token can't be read, and the domain and user are the closest one Windows always gives.
    eprintln!("failed to read the user SID for agentZ's pipe name: {error}");
}

/// The current user's SID as text, for the pipe's name and security descriptor.
pub fn user_sid() -> io::Result<String> {
    let mut token = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcessToken returned a handle we now own.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };

    let mut needed = 0;
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut needed) };
    if needed == 0 {
        return Err(io::Error::last_os_error());
    }
    // usize storage keeps TOKEN_USER aligned and its trailing SID alive.
    let mut buffer = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetTokenInformation initialized the aligned TOKEN_USER and the SID it points to.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut sid = null_mut();
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: ConvertSidToStringSidW returned a null-terminated UTF-16 string owned by us.
    let text = unsafe { wide_string(sid) };
    unsafe { LocalFree(sid.cast()) };
    Ok(text)
}

/// # Safety
///
/// `pointer` must be a valid null-terminated UTF-16 string that outlives this call.
unsafe fn wide_string(pointer: *const u16) -> String {
    let mut length = 0;
    // SAFETY: the pointer is null-terminated, so the walk ends inside it.
    while unsafe { *pointer.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: `length` is the string's length without its terminator.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(pointer, length) })
}

/// A stable, non-cryptographic hash: the SID itself stays out of the pipe name, and the hash
/// only has to keep different users' pipes apart on this machine.
fn stable_hash(text: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_users_sid() {
        assert!(user_sid().expect("the user SID").starts_with("S-"));
    }

    #[test]
    fn pipe_name_is_local_and_hashed() {
        let path = server_pipe(Path::new(r"C:\Users\dana\.agentz"));
        let text = path.to_string_lossy();
        assert!(text.starts_with(r"\\.\pipe\agentz-"));
        assert!(!text.contains("S-1-"));
        assert!(!text.contains("dana"));
    }

    #[test]
    fn each_data_directory_has_its_own_pipe() {
        let home = server_pipe(Path::new(r"C:\Users\dana\.agentz"));
        assert_eq!(home, server_pipe(Path::new(r"C:\USERS\Dana\.agentz")));
        assert_ne!(home, server_pipe(Path::new(r"C:\Temp\az\data")));
    }
}
