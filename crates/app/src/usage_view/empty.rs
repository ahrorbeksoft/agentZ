//! The Limits page with no limits to show (`design/december-29`, topic 7b): why there are
//! none, and the button that gets to some.

use std::collections::BTreeSet;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, Window};
use ui::prelude::*;

use super::{UsageView, UsageViewEvent};
use crate::controls::{EmptyPageButton, empty_page, focus_next_button};
use crate::machines::{MachineId, Machines};
use crate::settings_page::counts_as_installed;
use crate::sheet_header::{Reach, machine_reach};

#[derive(Debug, PartialEq)]
pub(super) enum NoLimits {
    /// The machines shown are still connecting or reading, or none can be reached: the line
    /// under the header says so, and there may be limits yet.
    NotKnown,
    /// No agent is installed on the machines shown, `machine` being the first of them.
    NoAgents { machine: MachineId },
    /// None of the agents' accounts has limits. `agent` is the one that can report them when
    /// it's the only one, on `machine`; else that's the first machine shown.
    NoneReported {
        machine: MachineId,
        agent: Option<AgentId>,
    },
    /// The machines menu leaves out the machines with limits.
    LeftOut,
}

impl UsageView {
    /// Why there are no limits to show, once no agent has any.
    pub(super) fn no_limits(&self, cx: &App) -> NoLimits {
        let shown = self.shown_machines(cx);
        let is_partial = shown.iter().any(|machine| {
            machine_reach(*machine, cx) == Reach::Connecting || self.is_reading(*machine)
        });
        if is_partial {
            return NoLimits::NotKnown;
        }
        let left_out: Vec<MachineId> = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .map(|client| client.read(cx).machine())
            .filter(|machine| !shown.contains(machine))
            .collect();
        if shown.is_empty() || !self.usage_agents_on(&left_out, cx).is_empty() {
            return NoLimits::LeftOut;
        }
        let online: Vec<MachineId> = shown
            .into_iter()
            .filter(|machine| machine_reach(*machine, cx) == Reach::Online)
            .collect();
        let Some(&first) = online.first() else {
            return NoLimits::NotKnown;
        };
        let mut has_agents = false;
        let mut reporting: Vec<(MachineId, AgentId)> = Vec::new();
        for machine in online {
            let Some(client) = Machines::global(cx).read(cx).client(machine, cx) else {
                continue;
            };
            for agent in client.read(cx).registry().read(cx).agents() {
                if !counts_as_installed(&agent.install_state) {
                    continue;
                }
                has_agents = true;
                if agent
                    .accounts
                    .as_ref()
                    .is_some_and(|support| support.reads_usage)
                {
                    reporting.push((machine, agent.id().clone()));
                }
            }
        }
        if !has_agents {
            return NoLimits::NoAgents { machine: first };
        }
        let distinct: BTreeSet<&AgentId> = reporting.iter().map(|(_, agent)| agent).collect();
        match reporting.first() {
            Some((machine, agent)) if distinct.len() == 1 => NoLimits::NoneReported {
                machine: *machine,
                agent: Some(agent.clone()),
            },
            _ => NoLimits::NoneReported {
                machine: first,
                agent: None,
            },
        }
    }

    /// The message in the page's place, or nothing while what's there isn't known.
    pub(super) fn render_no_limits(
        &self,
        why: NoLimits,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, words, button) = match why {
            NoLimits::NotKnown => return None,
            NoLimits::NoAgents { machine } => (
                "No agents yet",
                "Install an agent and its limits show here.",
                Some(EmptyPageButton::new(
                    "usage-install-agent",
                    "Install an Agent…",
                    &self.button_focus,
                    cx.listener(move |_, _, _, cx| {
                        cx.emit(UsageViewEvent::InstallAgent { machine })
                    }),
                )),
            ),
            NoLimits::NoneReported { machine, agent } => (
                "No limits to show yet",
                "Add an account for an agent that has limits, such as Claude Agent or Codex.",
                Some(EmptyPageButton::new(
                    "usage-add-account",
                    "Add Account…",
                    &self.button_focus,
                    cx.listener(move |_, _, _, cx| {
                        cx.emit(UsageViewEvent::AddAccount {
                            machine,
                            agent_id: agent.clone(),
                        })
                    }),
                )),
            ),
            NoLimits::LeftOut => (
                "No limits to show yet",
                "The machines you picked have none.",
                None,
            ),
        };
        Some(empty_page(
            IconName::Gauge,
            title,
            words,
            button.into_iter().collect(),
            cx,
        ))
    }

    /// Whether the message shows with a button.
    pub(super) fn has_empty_button(&self, cx: &App) -> bool {
        self.usage_agents(cx).is_empty()
            && matches!(
                self.no_limits(cx),
                NoLimits::NoAgents { .. } | NoLimits::NoneReported { .. }
            )
    }

    /// Tab, to the message's button while it has one.
    pub(super) fn focus_button(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_empty_button(cx) {
            focus_next_button(
                std::slice::from_ref(&self.button_focus),
                forward,
                window,
                cx,
            );
        } else {
            cx.propagate();
        }
    }
}
