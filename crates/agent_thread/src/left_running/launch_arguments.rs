//! What macOS tells of how a process was launched (`KERN_PROCARGS2`), as t3code reads it
//! (`macProcessEnvironment.ts`). Apart so it's tested on every system.

use super::Launch;

/// The executable a process was launched as, and the mark in its environment `variable` holds.
///
/// The buffer has the number of arguments, the executable's path padded with NULs, the
/// arguments, then the environment, each ended by a NUL. The number tells the arguments from
/// the environment, so one spelled like the variable isn't taken for it.
pub(super) fn parse(buffer: &[u8], variable: &str) -> Option<(String, Launch)> {
    let count = i32::from_ne_bytes(buffer.get(..4)?.try_into().ok()?);
    let count = usize::try_from(count).ok()?;
    let mut fields = buffer.get(4..)?.split(|byte| *byte == 0);
    let executable = String::from_utf8_lossy(fields.next()?).into_owned();
    let environment = fields
        .skip_while(|field| field.is_empty())
        .skip(count)
        .take_while(|field| !field.is_empty());
    let mut launch = Launch::Hidden;
    for entry in environment {
        let value = entry
            .strip_prefix(variable.as_bytes())
            .and_then(|rest| rest.strip_prefix(b"="));
        if let Some(value) = value {
            launch = Launch::Marked(String::from_utf8_lossy(value).into_owned());
            break;
        }
        launch = Launch::Unmarked;
    }
    Some((executable, launch))
}

/// Whether an executable is an app the user sees, as opposed to a job. A runtime in a
/// framework's helper bundle is a job (`Python3.framework/…/Python.app/Contents/MacOS/Python`,
/// also under `Xcode.app`), and so is agentZ's server, which runs commands for agents from a
/// bundle of its own.
pub(super) fn is_app(executable: &str) -> bool {
    let path = executable.to_lowercase();
    let Some((folder, name)) = path.rsplit_once('/') else {
        return false;
    };
    folder.ends_with(".app/contents/macos")
        && !name.is_empty()
        && name != "agentz-server"
        && !path.contains(".framework/")
}
