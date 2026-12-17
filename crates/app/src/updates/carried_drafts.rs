//! What's typed in the composers, carried across a restart into an update. Composers keep
//! their text on the thread's machine (Drafts in `docs/architecture.md`), but only while it's
//! connected: after a server moved to a newer protocol by an update from elsewhere refused
//! this app, what was typed since had nowhere to go. So a restart writes every composer's text
//! to `updates/carried-drafts.json`, and the next launch puts it back in the composers it
//! opens and on each machine once it connects.

use std::path::Path;

use gpui::{App, Global, Subscription, WeakEntity};
use projects::{ThreadId, UnsentMention};
use serde::{Deserialize, Serialize};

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
}

/// Every composer open in this app, for a restart to carry what each holds.
#[derive(Default)]
struct OpenComposers(Vec<WeakEntity<AgentView>>);

impl Global for OpenComposers {}

/// What the app before carried here, until each machine takes its drafts.
#[derive(Default)]
struct Carried {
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

/// What every open composer holds.
pub(crate) fn collect(cx: &App) -> Vec<CarriedDraft> {
    let Some(open) = cx.try_global::<OpenComposers>() else {
        return Vec::new();
    };
    open.0
        .iter()
        .filter_map(|view| view.upgrade())
        .filter_map(|view| view.read(cx).draft_to_carry(cx))
        .collect()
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

/// The drafts the app before carried, read once: the file is removed.
pub(crate) fn take(updates_dir: &Path) -> Vec<CarriedDraft> {
    let path = updates_dir.join(FILE);
    let Ok(contents) = std::fs::read(&path) else {
        return Vec::new();
    };
    if let Err(error) = std::fs::remove_file(&path) {
        log::warn!("removing {}: {error}", path.display());
    }
    serde_json::from_slice(&contents)
        .inspect_err(|error| log::warn!("reading {}: {error}", path.display()))
        .unwrap_or_default()
}

/// Puts the carried drafts back: composers opening their threads start with them, and each
/// machine is given its threads' once it's connected, as typing there would have.
pub(crate) fn restore(drafts: Vec<CarriedDraft>, cx: &mut App) {
    if drafts.is_empty() {
        return;
    }
    let mut watches = Vec::new();
    if let Some(machines) = Machines::try_global(cx) {
        for client in machines.read(cx).clients().to_vec() {
            watches.push(cx.observe(&client, |client, cx| {
                if client.read(cx).is_online() {
                    hand_over(client.read(cx).machine(), cx);
                }
            }));
            if client.read(cx).is_online() {
                let machine = client.read(cx).machine();
                cx.defer(move |cx| hand_over(machine, cx));
            }
        }
    }
    cx.set_global(Carried {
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
    for draft in drafts {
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
