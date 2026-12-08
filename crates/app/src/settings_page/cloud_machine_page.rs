//! A cloud machine's page in Settings › Machines (design/cloud topic 7 A), opened from its row
//! as an agent's page is: back to Machines, its mark, name and state, its main change and a
//! menu, then a tab for each of its provider's extras. Proton's are Overview and SSH Keys.
//! What it shows is read from the provider as it opens and after each listing; what it does
//! goes through the provider's CLI on this Mac's server.

mod view;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::cloud::{MachineAction, MachineDetails, Provider};
use agentz_protocol::{Request, Response};
use gpui::{Context, PathPromptOptions, SharedString, Task};
use ui::prelude::*;
use util::ResultExt as _;

use super::{SettingsPage, SettingsPageEvent};
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::Machines;

/// The machine whose page is open, and what its provider said of it.
pub(super) struct MachinePage {
    provider: Provider,
    machine: String,
    tab: MachineTab,
    /// Once read; why it couldn't be read otherwise.
    details: Option<Result<MachineDetails, SharedString>>,
    /// The provider's listing the details were read after: a newer one reads them again.
    listed_at: Option<SystemTime>,
    /// Why the last thing done to it failed.
    error: Option<SharedString>,
    _reading: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MachineTab {
    Overview,
    SshKeys,
}

impl MachineTab {
    /// Overview, then a tab for each extra the provider has.
    fn of(provider: Provider) -> Vec<MachineTab> {
        let capabilities = &provider.description().capabilities;
        [
            (true, MachineTab::Overview),
            (capabilities.ssh_keys, MachineTab::SshKeys),
        ]
        .into_iter()
        .filter_map(|(has, tab)| has.then_some(tab))
        .collect()
    }

    fn label(self) -> &'static str {
        match self {
            MachineTab::Overview => "Overview",
            MachineTab::SshKeys => "SSH Keys",
        }
    }
}

type MachineActionKey = (Provider, String, MachineAction);

impl SettingsPage {
    pub(super) fn open_machine_page(
        &mut self,
        provider: Provider,
        machine: String,
        tab: MachineTab,
        cx: &mut Context<Self>,
    ) {
        let listed_at = Machines::local(cx)
            .read(cx)
            .cloud()
            .provider(provider)
            .and_then(|state| state.listed_at);
        self.machine_page = Some(MachinePage {
            provider,
            machine,
            tab,
            details: None,
            listed_at,
            error: None,
            _reading: None,
        });
        self.read_machine_details(cx);
        self.scroll_content_to_top();
        cx.notify();
    }

    fn close_machine_page(&mut self, cx: &mut Context<Self>) {
        self.machine_page = None;
        self.scroll_content_to_top();
        cx.notify();
    }

    fn select_machine_tab(&mut self, tab: MachineTab, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.machine_page {
            page.tab = tab;
        }
        self.scroll_content_to_top();
        cx.notify();
    }

    /// Reads the open page's machine from its provider. What was read before stays shown
    /// until the new read is in.
    fn read_machine_details(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.machine_page else {
            return;
        };
        let (provider, machine) = (page.provider, page.machine.clone());
        let request = Machines::local(cx)
            .read(cx)
            .request(Request::CloudMachineDetails {
                provider,
                machine: machine.clone(),
            });
        let reading = cx.spawn(async move |this, cx| {
            let details = match request.await {
                Ok(Response::CloudMachineDetails(details)) => Ok(details),
                Ok(_) => Err(SharedString::from("its server answered something else")),
                Err(error) => Err(format!("{error:#}").into()),
            };
            this.update(cx, |this, cx| {
                let Some(page) = this.machine_page_for(provider, &machine) else {
                    return;
                };
                match (details, &page.details) {
                    // A machine read once keeps what it showed, with why it's out of date.
                    (Err(error), Some(Ok(_))) => {
                        page.error = Some(format!("Couldn't read it again: {error}").into())
                    }
                    (details, _) => page.details = Some(details),
                }
                cx.notify();
            })
            .ok();
        });
        if let Some(page) = &mut self.machine_page {
            page._reading = Some(reading);
        }
    }

    /// Follows the provider's listings: each new one reads the page's machine again, and a
    /// machine the provider doesn't list anymore closes its page.
    pub(super) fn sync_machine_page(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.machine_page else {
            return;
        };
        let (listed_at, is_gone) = {
            let local = Machines::local(cx);
            let cloud = local.read(cx).cloud();
            let state = cloud.provider(page.provider);
            let listed_at = state.and_then(|state| state.listed_at);
            let is_gone = state.is_some_and(|state| {
                state.listed_at.is_some()
                    && state.error.is_none()
                    && !state
                        .machines
                        .iter()
                        .any(|machine| machine.id == page.machine)
            });
            (listed_at, is_gone)
        };
        if is_gone {
            self.close_machine_page(cx);
        } else if listed_at != page.listed_at {
            if let Some(page) = &mut self.machine_page {
                page.listed_at = listed_at;
            }
            self.read_machine_details(cx);
        }
    }

    fn machine_page_for(&mut self, provider: Provider, machine: &str) -> Option<&mut MachinePage> {
        self.machine_page
            .as_mut()
            .filter(|page| page.provider == provider && page.machine == machine)
    }

    /// Does `action` to the machine through its provider, once at a time.
    pub(super) fn send_machine_action(
        &mut self,
        provider: Provider,
        machine: String,
        action: MachineAction,
        cx: &mut Context<Self>,
    ) {
        let key: MachineActionKey = (provider, machine.clone(), action.clone());
        if self.cloud_actions.contains(&key) {
            return;
        }
        self.cloud_actions.push(key.clone());
        self.cloud_errors.remove(&provider);
        if let Some(page) = self.machine_page_for(provider, &machine) {
            page.error = None;
        }
        let request = Machines::local(cx)
            .read(cx)
            .request(Request::CloudMachineAction {
                provider,
                machine,
                action,
            });
        cx.spawn(async move |this, cx| {
            let response = request.await;
            this.update(cx, |this, cx| this.finish_machine_action(key, response, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// What fails shows on the page; anything else changed the machine, so it's read again.
    fn finish_machine_action(
        &mut self,
        key: MachineActionKey,
        response: anyhow::Result<Response>,
        cx: &mut Context<Self>,
    ) {
        self.cloud_actions.retain(|doing| *doing != key);
        let (provider, machine, action) = &key;
        match (response, action) {
            (Err(error), _) => {
                let failure = action_failure(action);
                self.set_machine_error(*provider, machine, format!("{failure}: {error:#}"), cx);
                return;
            }
            // This Mac's server keeps it, and sends it with the listing.
            (Ok(_), MachineAction::StopWhenIdle(_)) => {}
            (Ok(_), MachineAction::ReplaceSshKeys(_)) => {
                if self.machine_page_for(*provider, machine).is_some() {
                    self.read_machine_details(cx);
                }
            }
        }
        cx.notify();
    }

    /// On the machine's page when it's open, otherwise over its provider's group.
    fn set_machine_error(
        &mut self,
        provider: Provider,
        machine: &str,
        error: String,
        cx: &mut Context<Self>,
    ) {
        let label = self.machine_label(provider, machine, cx);
        match self.machine_page_for(provider, machine) {
            Some(page) => page.error = Some(error.into()),
            None => {
                self.cloud_errors
                    .insert(provider, format!("{label}: {error}").into());
            }
        }
        cx.notify();
    }

    fn is_doing(
        &self,
        provider: Provider,
        machine: &str,
        matches: impl Fn(&MachineAction) -> bool,
    ) -> bool {
        self.cloud_actions
            .iter()
            .any(|(doing, on, action)| *doing == provider && on == machine && matches(action))
    }

    /// What agentZ calls the machine: its saved name, or its provider's.
    fn machine_label(&self, provider: Provider, machine: &str, cx: &App) -> SharedString {
        self.app_settings
            .read(cx)
            .settings()
            .cloud_machine(provider, machine)
            .map(|profile| profile.display_label())
            .filter(|label| !label.is_empty())
            .or_else(|| {
                Machines::local(cx)
                    .read(cx)
                    .cloud()
                    .machine(provider, machine)
                    .map(|listed| listed.name.clone())
            })
            .unwrap_or_else(|| machine.to_string())
            .into()
    }

    /// Replace Keys…: the public keys to let in, picked on this Mac.
    fn pick_ssh_keys(&mut self, provider: Provider, machine: String, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Use Keys".into()),
        });
        cx.spawn(async move |this, cx| {
            let keys = match paths.await {
                Ok(Ok(Some(keys))) => keys,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    log::error!("failed to pick SSH keys: {error:#}");
                    return;
                }
            };
            this.update(cx, |this, cx| {
                this.confirm_replace_ssh_keys(provider, machine, keys, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Asks before replacing the machine's keys. This Mac's server keeps agentZ's own key among
    /// them, which agentZ reaches the machine with.
    fn confirm_replace_ssh_keys(
        &mut self,
        provider: Provider,
        machine: String,
        keys: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if keys.is_empty() {
            return;
        }
        if let Some(key) = keys
            .iter()
            .find(|key| key.extension().is_none_or(|extension| extension != "pub"))
        {
            let error = format!(
                "{} isn't a public key. Pick the files that end in .pub.",
                key.display()
            );
            self.set_machine_error(provider, &machine, error, cx);
            return;
        }
        let label = self.machine_label(provider, &machine, cx);
        let names = keys
            .iter()
            .filter_map(|key| key.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(", ");
        let message = format!("From now on, only these keys and agentZ's own reach it: {names}.");
        let page = cx.weak_entity();
        cx.emit(SettingsPageEvent::Confirm(ConfirmRequest {
            icon: IconName::Lock,
            title: format!("Replace the SSH keys of {label}?").into(),
            message: message.into(),
            confirm_label: "Replace Keys".into(),
            on_confirm: Rc::new(move |_, cx| {
                page.update(cx, |page, cx| {
                    page.send_machine_action(
                        provider,
                        machine.clone(),
                        MachineAction::ReplaceSshKeys(keys.clone()),
                        cx,
                    )
                })
                .log_err();
            }),
            checkbox: None,
            is_charge: false,
        }));
    }
}

/// What a failed action couldn't do, before why.
fn action_failure(action: &MachineAction) -> String {
    match action {
        MachineAction::ReplaceSshKeys(_) => "Couldn't replace its SSH keys".into(),
        MachineAction::StopWhenIdle(_) => "Couldn't change when it stops".into(),
    }
}

#[cfg(test)]
mod tests;
