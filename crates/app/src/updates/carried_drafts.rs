//! What's typed in the composers, carried across a restart into an update. Composers keep
//! their text on the thread's machine (Drafts in `docs/architecture.md`), but only while it's
//! connected: after a server moved to a newer protocol by an update from elsewhere refused
//! this app, what was typed since had nowhere to go. So a restart writes every composer's text
//! to `updates/carried-drafts.json`, and the next launch puts it back in the composers it
//! opens and on each machine once it connects.

use std::path::Path;
#[cfg(not(target_family = "wasm"))]
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use gpui::{App, Entity, Global, Subscription, WeakEntity};
use projects::{ThreadId, UnsentMention};
use serde::{Deserialize, Serialize};
#[cfg(not(target_family = "wasm"))]
use util::ResultExt as _;

use crate::agent_view::AgentView;
use crate::machines::{MachineId, Machines};

const FILE: &str = "carried-drafts.json";

/// A composer's text, by its thread and machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct CarriedDraft {
    /// The machine, as [`MachineId::slug`] names it.
    pub(crate) machine: String,
    pub(crate) thread: u64,
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) mentions: Vec<UnsentMention>,
    /// What the machine had for the thread then: with something else there since, typed or
    /// sent from another device, this isn't put over it.
    #[serde(default)]
    pub(crate) machine_had: Option<String>,
    /// When it was carried, in seconds since the epoch: one its machine hasn't come back for in
    /// a week is let go.
    #[serde(default = "now")]
    pub(crate) carried_at: u64,
}

const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub(crate) fn now() -> u64 {
    crate::clock::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Every composer open in this app, for a restart to carry what each holds.
#[derive(Default)]
struct OpenComposers(Vec<WeakEntity<AgentView>>);

impl Global for OpenComposers {}

/// What the app before carried here, until each machine takes its drafts.
#[derive(Default)]
struct Carried {
    #[cfg(not(target_family = "wasm"))]
    updates_dir: PathBuf,
    drafts: Vec<CarriedDraft>,
    _watches: Vec<Subscription>,
}

impl Global for Carried {}

/// Notes a composer, for [`collect`].
pub(crate) fn register(view: WeakEntity<AgentView>, cx: &mut App) {
    let open = cx.default_global::<OpenComposers>();
    open.0.retain(|view| view.upgrade().is_some());
    open.0.push(view);
}

/// What every open composer holds that its machine doesn't have, and what was carried here
/// for machines that haven't been back.
pub(crate) fn collect(cx: &App) -> Vec<CarriedDraft> {
    let mut drafts: Vec<CarriedDraft> = cx
        .try_global::<OpenComposers>()
        .into_iter()
        .flat_map(|open| &open.0)
        .filter_map(|view| view.upgrade())
        .filter_map(|view| view.read(cx).draft_to_carry(cx))
        .collect();
    drafts.extend(
        waiting(cx)
            .into_iter()
            .filter(|draft| open_composer(&draft.machine, draft.thread, cx).is_none()),
    );
    drafts
}

/// What was carried here for machines that haven't been back.
pub(crate) fn waiting(cx: &App) -> Vec<CarriedDraft> {
    cx.try_global::<Carried>()
        .map(|carried| carried.drafts.clone())
        .unwrap_or_default()
}

/// The composer open for a thread.
fn open_composer(machine: &str, thread: u64, cx: &App) -> Option<Entity<AgentView>> {
    cx.try_global::<OpenComposers>()?
        .0
        .iter()
        .filter_map(|view| view.upgrade())
        .find(|view| view.read(cx).is_composer_of(machine, ThreadId(thread), cx))
}

/// The text carried for `thread` on `machine`, which its composer opens with.
pub(crate) fn carried_for(
    machine: MachineId,
    thread: ThreadId,
    cx: &App,
) -> Option<(String, Vec<UnsentMention>)> {
    let slug = machine.slug();
    cx.try_global::<Carried>()?
        .drafts
        .iter()
        .find(|draft| draft.machine == slug && draft.thread == thread.0)
        .map(|draft| (draft.text.clone(), draft.mentions.clone()))
}

/// Writes the drafts for the next launch; none removes what's there.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn write(updates_dir: &Path, drafts: &[CarriedDraft]) -> anyhow::Result<()> {
    use anyhow::Context as _;

    let path = updates_dir.join(FILE);
    if drafts.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error).with_context(|| format!("removing {}", path.display()))
            }
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(updates_dir)
        .with_context(|| format!("creating {}", updates_dir.display()))?;
    std::fs::write(&path, serde_json::to_vec(drafts)?)
        .with_context(|| format!("writing {}", path.display()))
}

/// The drafts the app before carried. The file stays until their machines have them
/// ([`hand_over`]): one can be away for longer than this app runs.
pub(crate) fn take(updates_dir: &Path) -> Vec<CarriedDraft> {
    let path = updates_dir.join(FILE);
    let Ok(contents) = std::fs::read(&path) else {
        return Vec::new();
    };
    let mut drafts: Vec<CarriedDraft> = serde_json::from_slice(&contents)
        .inspect_err(|error| log::warn!("reading {}: {error}", path.display()))
        .unwrap_or_default();
    let now = now();
    drafts.retain(|draft| now.saturating_sub(draft.carried_at) < KEPT.as_secs());
    drafts
}

/// Puts the carried drafts back: composers opening their threads start with them, and each
/// machine is given its threads' once it says what it has, as typing there would have.
pub(crate) fn restore(
    drafts: Vec<CarriedDraft>,
    #[cfg(not(target_family = "wasm"))] updates_dir: PathBuf,
    cx: &mut App,
) {
    if drafts.is_empty() {
        return;
    }
    let mut watches = Vec::new();
    if let Some(machines) = Machines::try_global(cx) {
        for client in machines.read(cx).clients().to_vec() {
            watches.push(cx.observe(&client, |client, cx| {
                if client.read(cx).is_session_loaded() {
                    hand_over(client.read(cx).machine(), cx);
                }
            }));
            if client.read(cx).is_session_loaded() {
                let machine = client.read(cx).machine();
                cx.defer(move |cx| hand_over(machine, cx));
            }
        }
    }
    cx.set_global(Carried {
        #[cfg(not(target_family = "wasm"))]
        updates_dir,
        drafts,
        _watches: watches,
    });
}

/// Gives `machine` its carried drafts, once.
fn hand_over(machine: MachineId, cx: &mut App) {
    let slug = machine.slug();
    let Some(carried) = cx.try_global::<Carried>() else {
        return;
    };
    if !carried.drafts.iter().any(|draft| draft.machine == slug) {
        return;
    }
    let Some(store) = Machines::global(cx).read(cx).projects(machine, cx) else {
        return;
    };
    let drafts: Vec<CarriedDraft> = {
        let carried = cx.global_mut::<Carried>();
        let (mine, rest) = std::mem::take(&mut carried.drafts)
            .into_iter()
            .partition(|draft| draft.machine == slug);
        carried.drafts = rest;
        mine
    };
    #[cfg(not(target_family = "wasm"))]
    {
        let carried = cx.global::<Carried>();
        write(&carried.updates_dir, &carried.drafts).log_err();
    }
    for draft in drafts {
        // The composer opened with it, and has what was typed since: an edit made while the
        // machine was away reached nobody.
        let draft = match open_composer(&draft.machine, draft.thread, cx) {
            Some(composer) => match composer.read(cx).draft_to_carry(cx) {
                Some(draft) => draft,
                None => continue,
            },
            None => {
                let store = store.read(cx);
                let is_newest = store.thread(ThreadId(draft.thread)).is_some_and(|thread| {
                    let has = thread.unsent_text.as_deref().unwrap_or_default();
                    has == draft.machine_had.as_deref().unwrap_or_default()
                });
                if !is_newest {
                    log::info!("a carried draft went: its thread is gone or has newer text");
                    continue;
                }
                draft
            }
        };
        store.read(cx).set_unsent_text(
            ThreadId(draft.thread),
            Some(draft.text),
            draft.mentions,
            cx,
        );
    }
}

#[cfg(test)]
pub(crate) fn has_carried_for_test(cx: &App) -> usize {
    cx.try_global::<Carried>()
        .map_or(0, |carried| carried.drafts.len())
}
