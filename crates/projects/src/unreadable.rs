//! State files that can't be read. What can be is used: a value that doesn't fit, as one an
//! older or a newer agentZ wrote, falls back alone instead of taking the whole file with it.
//! Before anything is written over the file, it's kept beside itself as `<name>.unreadable`
//! (the newest one), and the user is told once.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context as _, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_path_to_error::Segment;
use util::ResultExt as _;

/// How long after a failed read the file is read once more: out of file descriptors, a
/// moment may be all it takes.
const READ_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// A state file that couldn't be read whole, for the user to be told of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadableFile {
    pub file: PathBuf,
    /// Where it's kept as it was. `None` when it couldn't be kept.
    pub kept_as: Option<PathBuf>,
    pub what: Unreadable,
}

/// What of a state file couldn't be read. Never the values themselves, which may be keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unreadable {
    /// All of it, for this reason.
    Whole(String),
    /// These values, by their paths in the JSON (`machines[2].routes`). The rest was read.
    Parts(Vec<String>),
}

/// A state as [`load_state`] could read it.
#[derive(Debug, Default, PartialEq)]
pub struct LoadedState<T> {
    pub state: T,
    /// Nothing was left out: the file was read whole, or there's none yet.
    pub is_whole: bool,
}

/// What [`parse_state`] made of a file's bytes.
#[derive(Debug, PartialEq)]
pub struct ParsedState<T> {
    pub state: T,
    pub unreadable: Option<Unreadable>,
}

/// Files kept aside since they were last taken ([`take_unreadable`]). They're read all over
/// the start, before there's a window or a client to tell.
static TO_TELL: Mutex<Vec<UnreadableFile>> = Mutex::new(Vec::new());

/// Reads the state file at `path`, or what of it can be read, keeping one that can't be read
/// whole as [`unreadable_path`] before the caller writes over it. The default when there's
/// none yet, or nothing in it can be read.
pub fn load_state<T: DeserializeOwned + Default>(path: &Path) -> LoadedState<T> {
    try_load_state(path).unwrap_or_else(|error| {
        tell_unreadable(UnreadableFile {
            file: path.to_path_buf(),
            kept_as: set_aside(path).log_err(),
            what: Unreadable::Whole(error.to_string()),
        });
        LoadedState {
            state: T::default(),
            is_whole: false,
        }
    })
}

/// Reads a file of one JSON value a line as [`load_state`] does a state: a line that can't be
/// read is left out by itself.
pub fn load_state_lines<T: DeserializeOwned>(path: &Path) -> Vec<T> {
    let bytes = match read_file(path) {
        Ok(bytes) => bytes.unwrap_or_default(),
        Err(error) => {
            tell_unreadable(UnreadableFile {
                file: path.to_path_buf(),
                kept_as: set_aside(path).log_err(),
                what: Unreadable::Whole(error.to_string()),
            });
            return Vec::new();
        }
    };
    let mut left_out = Vec::new();
    let values = bytes
        .split(|byte| *byte == b'\n')
        .enumerate()
        .filter(|(_, line)| !line.is_empty())
        .filter_map(|(index, line)| match serde_json::from_slice(line) {
            Ok(value) => Some(value),
            Err(_) => {
                left_out.push(format!("line {}", index + 1));
                None
            }
        })
        .collect();
    if !left_out.is_empty() {
        keep_copy(path, &bytes, Unreadable::Parts(left_out));
    }
    values
}

/// Reads the state file as [`load_state`] does, but one that's there and can't be opened is an
/// error, and stays where it is: for a file that's read again at each use, which may do better
/// the next time.
pub fn try_load_state<T: DeserializeOwned + Default>(
    path: &Path,
) -> std::io::Result<LoadedState<T>> {
    let Some(bytes) = read_file(path)? else {
        return Ok(LoadedState {
            state: T::default(),
            is_whole: true,
        });
    };
    let ParsedState { state, unreadable } = parse_state(&bytes);
    let is_whole = unreadable.is_none();
    if let Some(unreadable) = unreadable {
        keep_copy(path, &bytes, unreadable);
    }
    Ok(LoadedState { state, is_whole })
}

/// The file's bytes, `None` when there's none, reading once more after a failure.
pub fn read_file(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let read = || match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    };
    read().or_else(|error| {
        log::warn!("reading {} again: {error}", path.display());
        // A browser has no files, and its thread can't sleep.
        if !cfg!(target_family = "wasm") {
            std::thread::sleep(READ_AGAIN_AFTER);
        }
        read()
    })
}

/// Copies the file to [`unreadable_path`]: a copy, so one edited by hand is still found under
/// its name, to correct a comma in.
fn keep_copy(path: &Path, bytes: &[u8], what: Unreadable) {
    let kept_as = unreadable_path(path);
    // Kept, and told of, at an earlier start: nothing has been written over it since.
    if std::fs::read(&kept_as).is_ok_and(|kept| kept == bytes) {
        log::warn!("{} still can't be read: {what}", path.display());
        return;
    }
    let mut temporary = kept_as.clone().into_os_string();
    temporary.push(".tmp");
    let copied = crate::write_durably(&kept_as, Path::new(&temporary), |file| {
        std::io::Write::write_all(file, bytes)
    });
    let kept_as = match copied {
        Ok(()) => Some(kept_as),
        // No room for a copy, say: a rename needs none.
        Err(error) => {
            log::error!("copying a file that can't be read: {error:#}");
            set_aside(path).log_err()
        }
    };
    tell_unreadable(UnreadableFile {
        file: path.to_path_buf(),
        kept_as,
        what,
    });
}

/// Renames the file to [`unreadable_path`], for one that's written over soon or can't even be
/// copied.
pub fn set_aside(path: &Path) -> Result<PathBuf> {
    let kept_as = unreadable_path(path);
    std::fs::rename(path, &kept_as)
        .with_context(|| format!("keeping {} as {}", path.display(), kept_as.display()))?;
    Ok(kept_as)
}

/// Where a file that can't be read is kept: beside it, as `settings.json.unreadable`.
pub fn unreadable_path(path: &Path) -> PathBuf {
    let mut kept_as = path.as_os_str().to_os_string();
    kept_as.push(".unreadable");
    PathBuf::from(kept_as)
}

/// Has the user told of `file` by whoever takes it ([`take_unreadable`]).
pub fn tell_unreadable(file: UnreadableFile) {
    log::error!("{} can't be read: {}", file.file.display(), file.what);
    TO_TELL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(file);
}

/// The files in `folder` the user hasn't been told of, once: whoever takes them tells.
pub fn take_unreadable(folder: &Path) -> Vec<UnreadableFile> {
    let mut to_tell = TO_TELL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    to_tell
        .extract_if(.., |file| file.file.starts_with(folder))
        .collect()
}

/// Reads a state from JSON, or what of it can be read ([`salvage`]).
pub fn parse_state<T: DeserializeOwned + Default>(bytes: &[u8]) -> ParsedState<T> {
    let error = match serde_json::from_slice(bytes) {
        Ok(state) => {
            return ParsedState {
                state,
                unreadable: None,
            };
        }
        Err(error) => error,
    };
    let salvaged = match serde_json::from_slice::<Value>(bytes) {
        Ok(json) => salvage(json).ok_or_else(|| "it isn't in the expected shape".to_string()),
        // What's wrong with the JSON and where, without what it says.
        Err(error) => Err(error.to_string()),
    };
    match salvaged {
        Ok((state, mut left_out)) => {
            if left_out.is_empty() {
                // A key written twice, which reading it as a value settled.
                left_out.push(format!("line {}", error.line()));
            }
            ParsedState {
                state,
                unreadable: Some(Unreadable::Parts(left_out)),
            }
        }
        Err(reason) => ParsedState {
            state: T::default(),
            unreadable: Some(Unreadable::Whole(reason)),
        },
    }
}

/// Reads what can be read of `json`, and names what was left out: a value that doesn't fit
/// falls back to its default, or goes with the item of the list or map it belongs to when that
/// can't do without it. `None` when nothing is left.
pub fn salvage<T: DeserializeOwned>(mut json: Value) -> Option<(T, Vec<String>)> {
    let mut left_out: Vec<String> = Vec::new();
    loop {
        let misfit = match read::<T>(&json) {
            Ok(value) => return Some((value, left_out)),
            Err(misfit) => misfit,
        };
        let mut path = misfit.path.clone();
        path.extend(misfit_field::<T>(&json, &misfit).map(Step::Key));
        if !remove(&mut json, &path) {
            return None;
        }
        let removed = name(&path);
        // The item goes with the value it can't do without: it's named instead.
        while left_out
            .last()
            .is_some_and(|last| is_within(last, &removed))
        {
            left_out.pop();
        }
        left_out.push(removed);
    }
}

/// A step from a value to one in it.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Index(usize),
    Key(String),
}

/// The value reading a state stopped at, and why.
struct Misfit {
    path: Vec<Step>,
    reason: String,
}

fn read<T: DeserializeOwned>(json: &Value) -> Result<T, Misfit> {
    serde_path_to_error::deserialize(json).map_err(|error| {
        let mut path = Vec::new();
        let mut value = Some(json);
        for segment in error.path() {
            let step = match segment {
                Segment::Seq { index } => Step::Index(*index),
                Segment::Map { key } | Segment::Enum { variant: key } => Step::Key(key.clone()),
                Segment::Unknown => break,
            };
            value = value.and_then(|value| match &step {
                Step::Index(index) => value.get(index),
                Step::Key(key) => value.get(key),
            });
            // Missing, or a plain enum variant's name: it's the value holding it.
            if value.is_none() {
                break;
            }
            path.push(step);
        }
        Misfit {
            path,
            reason: error.inner().to_string(),
        }
    })
}

/// The field to blame in an object that can't be read, where serde doesn't say which: it reads
/// a flattened struct's fields, and a tagged enum's, without their paths. It's the one without
/// which the object can be read, or gets as far as the next such field.
fn misfit_field<T: DeserializeOwned>(json: &Value, misfit: &Misfit) -> Option<String> {
    let object = misfit.path.iter().try_fold(json, |value, step| match step {
        Step::Index(index) => value.get(index),
        Step::Key(key) => value.get(key),
    });
    let mut gets_further = None;
    for key in object?.as_object()?.keys() {
        let mut path = misfit.path.clone();
        path.push(Step::Key(key.clone()));
        let mut without = json.clone();
        remove(&mut without, &path);
        match read::<T>(&without) {
            Err(next) if next.path.starts_with(&misfit.path) => {
                if next.reason != misfit.reason && !next.reason.starts_with("missing field") {
                    gets_further.get_or_insert_with(|| key.clone());
                }
            }
            _ => return Some(key.clone()),
        }
    }
    gets_further
}

/// Takes the value at `path` out of `json`: false when that's all of it.
fn remove(json: &mut Value, path: &[Step]) -> bool {
    let Some((last, holder)) = path.split_last() else {
        return false;
    };
    let holder = holder.iter().try_fold(json, |value, step| match step {
        Step::Index(index) => value.get_mut(index),
        Step::Key(key) => value.get_mut(key),
    });
    match (holder, last) {
        (Some(Value::Array(items)), Step::Index(index)) if *index < items.len() => {
            items.remove(*index);
            true
        }
        (Some(Value::Object(fields)), Step::Key(key)) => fields.remove(key).is_some(),
        _ => false,
    }
}

/// The path as it's told: `machines[2].routes`.
fn name(path: &[Step]) -> String {
    let mut name = String::new();
    for step in path {
        match step {
            Step::Index(index) => name.push_str(&format!("[{index}]")),
            Step::Key(key) if name.is_empty() => name.push_str(key),
            Step::Key(key) => name.push_str(&format!(".{key}")),
        }
    }
    name
}

/// Whether the value named `inner` is part of the one named `outer`.
fn is_within(inner: &str, outer: &str) -> bool {
    inner
        .strip_prefix(outer)
        .is_some_and(|rest| rest.starts_with(['.', '[']))
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Whole(reason) => f.write_str(reason),
            Self::Parts(parts) => f.write_str(&parts.join(", ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Mode {
        #[default]
        Dark,
        Light,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Transport {
        Local { command: String },
        Remote { url: String },
    }

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Look {
        color: Option<String>,
        size: u32,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Machine {
        id: u64,
        #[serde(default)]
        mode: Mode,
        #[serde(flatten)]
        look: Look,
        #[serde(default)]
        transport: Option<Transport>,
    }

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Settings {
        mode: Mode,
        machines: Vec<Machine>,
        env: BTreeMap<String, String>,
        by_id: BTreeMap<u64, Mode>,
    }

    fn parse(json: &str) -> ParsedState<Settings> {
        parse_state(json.as_bytes())
    }

    /// Each value that can't be read falls back alone, and an item only when it can't do
    /// without it.
    #[test]
    fn one_bad_value_falls_back_alone() {
        let ParsedState { state, unreadable } = parse(
            r#"{
                "mode": "sepia",
                "machines": [
                    {"id": 1, "mode": "sepia", "size": 2, "transport": {"Local": {"command": "a"}}},
                    {"id": "two"},
                    {"id": 3, "transport": {"Pigeon": {}}},
                    {"id": 4, "transport": {"Remote": {"url": 5}}, "size": "big", "color": 7}
                ],
                "env": {"KEY": "x", "a/b~c": 7},
                "by_id": {"1": "light", "one": "light"}
            }"#,
        );
        assert_eq!(state.mode, Mode::Dark);
        assert_eq!(
            state.machines,
            [
                Machine {
                    id: 1,
                    mode: Mode::Dark,
                    look: Look {
                        color: None,
                        size: 2,
                    },
                    transport: Some(Transport::Local {
                        command: "a".into()
                    }),
                },
                Machine {
                    id: 3,
                    mode: Mode::Dark,
                    look: Look::default(),
                    transport: None,
                },
                Machine {
                    id: 4,
                    mode: Mode::Dark,
                    look: Look::default(),
                    transport: None,
                },
            ]
        );
        assert_eq!(state.env, BTreeMap::from([("KEY".into(), "x".into())]));
        assert_eq!(state.by_id, BTreeMap::from([(1, Mode::Light)]));
        let Some(Unreadable::Parts(mut parts)) = unreadable else {
            panic!("{unreadable:?}");
        };
        parts.sort();
        assert_eq!(
            parts,
            [
                "by_id.one",
                "env.a/b~c",
                "machines[0].mode",
                "machines[1]",
                "machines[1].transport",
                "machines[2].color",
                "machines[2].size",
                "machines[2].transport",
                "mode",
            ]
        );
    }

    /// What can't be read may be a key or a token: it's named, never quoted.
    #[test]
    fn a_value_is_never_told() {
        for json in [
            r#"{"machines": "sk-secret"}"#,
            r#"["sk-secret"]"#,
            r#"{"env": {"KEY": "sk-secret" "#,
        ] {
            let unreadable = parse(json).unreadable.expect("can't be read");
            assert!(!format!("{unreadable:?}").contains("sk-"), "{unreadable:?}");
        }
        assert_eq!(
            parse(r#"{"mode": "light"}"#).unreadable,
            None,
            "one that can be read has nothing to tell"
        );
    }

    /// The file as it was is there before anything is written over it, the newest one, and
    /// the user is told once however often it's read.
    #[test]
    fn an_unreadable_file_is_kept_and_told_of_once() {
        let folder = tempfile::tempdir().expect("temp dir");
        let path = folder.path().join("settings.json");
        let kept_as = folder.path().join("settings.json.unreadable");
        let load = || load_state::<Settings>(&path);

        assert!(load().is_whole, "none yet");
        assert!(take_unreadable(folder.path()).is_empty());

        let first = br#"{"mode": "sepia", "env": {"KEY": "x"}}"#;
        std::fs::write(&path, first).expect("writes");
        let loaded = load();
        assert!(!loaded.is_whole);
        assert_eq!(loaded.state.env.len(), 1);
        assert_eq!(std::fs::read(&kept_as).expect("kept"), first);
        assert_eq!(std::fs::read(&path).expect("still there"), first);
        assert_eq!(
            take_unreadable(folder.path()),
            [UnreadableFile {
                file: path.clone(),
                kept_as: Some(kept_as.clone()),
                what: Unreadable::Parts(vec!["mode".into()]),
            }]
        );
        load();
        assert!(take_unreadable(folder.path()).is_empty(), "told already");

        // Broken again later, by hand: that one is kept now.
        let second = br#"{"mode": "light" "env": {}}"#;
        std::fs::write(&path, second).expect("writes");
        assert_eq!(load().state, Settings::default());
        assert_eq!(std::fs::read(&kept_as).expect("kept"), second);
        let told = take_unreadable(folder.path());
        assert!(
            matches!(
                &told[..],
                [UnreadableFile {
                    what: Unreadable::Whole(_),
                    ..
                }]
            ),
            "{told:?}"
        );
    }

    /// One that can't even be read as bytes is moved aside, not written over, or for a caller
    /// that reads it again at each use, left as it is.
    #[test]
    fn a_file_that_fails_to_read_is_moved_aside() {
        let folder = tempfile::tempdir().expect("temp dir");
        // Reading a folder fails whoever runs the test, as a file without permission doesn't
        // for root.
        let path = folder.path().join("settings.json");
        std::fs::create_dir(&path).expect("creates");
        assert!(try_load_state::<Settings>(&path).is_err());
        assert!(path.is_dir());
        assert_eq!(
            load_state::<Settings>(&path),
            LoadedState {
                state: Settings::default(),
                is_whole: false,
            }
        );
        assert!(!path.exists());
        assert!(folder.path().join("settings.json.unreadable").is_dir());
        assert_eq!(take_unreadable(folder.path()).len(), 1);
    }
}
