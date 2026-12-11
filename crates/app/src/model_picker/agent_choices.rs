//! Who can answer, at the top of the who-answers menu (`design/composer-subthreads`, topic
//! 1 A): the agents and their accounts the composer's agent picker listed, so it could go.
//! The composer draws and picks each row; this is only the menu's part of it, kept apart so
//! the model picker round (`design/model-picker/`) can replace it whole.

use std::rc::Rc;

use gpui::{AnyElement, App, Context, DismissEvent, Window, canvas};
use ui::{ListItem, ListItemSpacing, prelude::*};

use super::{ModelPicker, Row};

/// A row of the menu, drawn and picked by its owner.
pub(crate) struct ChoiceItem {
    pub(crate) selector: SharedString,
    pub(crate) render: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>,
    pub(crate) pick: Rc<dyn Fn(&mut Window, &mut App)>,
}

/// An agent that can answer.
pub(crate) struct AgentChoice {
    pub(crate) row: ChoiceItem,
    /// The one answering now, or next.
    pub(crate) is_current: bool,
    /// With two or more accounts: each, then Manage Accounts…, beside its row on hover.
    pub(crate) accounts: Vec<ChoiceItem>,
}

pub(crate) struct AgentChoices {
    pub(crate) agents: Vec<AgentChoice>,
    /// Under the agents: Terminal on the new thread screen, and Manage Agents….
    pub(crate) items: Vec<ChoiceItem>,
}

/// An agent's accounts beside its row.
pub(super) struct OpenAccounts {
    pub(super) agent: usize,
    /// The account the keys are on, once → opened them; hovering opens them without.
    pub(super) selected: Option<usize>,
}

impl ModelPicker {
    /// The agent answering now, or next.
    pub(super) fn current_agent_index(&self) -> Option<usize> {
        self.agents
            .as_ref()?
            .agents
            .iter()
            .position(|agent| agent.is_current)
    }

    pub(super) fn has_accounts(&self, index: usize) -> bool {
        self.agents
            .as_ref()
            .and_then(|agents| agents.agents.get(index))
            .is_some_and(|agent| !agent.accounts.is_empty())
    }

    fn open_accounts_count(&self) -> Option<usize> {
        let open = self.accounts.as_ref()?;
        let agents = self.agents.as_ref()?;
        Some(agents.agents.get(open.agent)?.accounts.len())
    }

    /// ↑ and ↓ in an agent's accounts, once → opened them. Whether they were there.
    pub(super) fn move_in_accounts(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(count) = self.open_accounts_count().filter(|count| *count > 0) else {
            return false;
        };
        let Some(OpenAccounts {
            selected: Some(selected),
            ..
        }) = &mut self.accounts
        else {
            return false;
        };
        *selected = if down {
            (*selected + 1) % count
        } else {
            selected.checked_sub(1).unwrap_or(count - 1)
        };
        cx.notify();
        true
    }

    /// Enter in an agent's accounts picks the one the keys are on. Whether they were there.
    pub(super) fn confirm_in_accounts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(OpenAccounts {
            agent,
            selected: Some(selected),
        }) = self.accounts
        else {
            return false;
        };
        let pick = self
            .agents
            .as_ref()
            .and_then(|agents| agents.agents.get(agent))
            .and_then(|agent| agent.accounts.get(selected))
            .map(|account| account.pick.clone());
        if let Some(pick) = pick {
            self.pick(pick, window, cx);
        }
        true
    }

    pub(super) fn open_accounts_for_keys(&mut self, agent: usize, cx: &mut Context<Self>) {
        if self.has_accounts(agent) {
            self.levels = None;
            self.accounts = Some(OpenAccounts {
                agent,
                selected: Some(0),
            });
            cx.notify();
        }
    }

    fn open_accounts_on_hover(&mut self, agent: usize, cx: &mut Context<Self>) {
        if self.accounts.as_ref().map(|open| open.agent) != Some(agent) {
            self.levels = None;
            self.accounts = Some(OpenAccounts {
                agent,
                selected: None,
            });
            cx.notify();
        }
    }

    pub(super) fn pick_agent(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let pick = self
            .agents
            .as_ref()
            .and_then(|agents| agents.agents.get(index))
            .map(|agent| agent.row.pick.clone());
        if let Some(pick) = pick {
            self.pick(pick, window, cx);
        }
    }

    pub(super) fn pick_agent_item(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pick = self
            .agents
            .as_ref()
            .and_then(|agents| agents.items.get(index))
            .map(|item| item.pick.clone());
        if let Some(pick) = pick {
            self.pick(pick, window, cx);
        }
    }

    /// Closes the menu, then picks: what's picked may replace the view the menu came from.
    fn pick(
        &mut self,
        pick: Rc<dyn Fn(&mut Window, &mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.emit(DismissEvent);
        pick(window, cx);
    }

    /// The agents, each with a chevron when its accounts open beside it, then the items under
    /// them.
    pub(super) fn render_agent_choices(
        &self,
        selected_row: Option<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let choices = self.agents.as_ref()?;
        let has_submenus = choices
            .agents
            .iter()
            .any(|agent| !agent.accounts.is_empty());
        let open_agent = self.accounts.as_ref().map(|open| open.agent);
        let agents = choices.agents.iter().enumerate().map(|(index, agent)| {
            let has_accounts = !agent.accounts.is_empty();
            let selector = agent.row.selector.clone();
            let item = ListItem::new(("model-picker-agent", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(selected_row == Some(Row::Agent(index)) || open_agent == Some(index))
                .child((agent.row.render)(window, cx))
                .when(has_submenus, |item| {
                    item.end_slot(div().w(IconSize::Small.rems()).when(has_accounts, |slot| {
                        slot.child(
                            Icon::new(IconName::ChevronRight)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                    }))
                })
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if !*hovered {
                        return;
                    }
                    if has_accounts {
                        this.open_accounts_on_hover(index, cx);
                    } else {
                        this.close_levels_on_hover(true, cx);
                    }
                }))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.pick_agent(index, window, cx)),
                );
            div()
                .debug_selector(move || selector.to_string())
                .child(item)
        });
        let agents: Vec<_> = agents.collect();
        let items = choices.items.iter().enumerate().map(|(index, choice)| {
            let selector = choice.selector.clone();
            let item = ListItem::new(("model-picker-agent-item", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(selected_row == Some(Row::AgentItem(index)))
                .child((choice.render)(window, cx))
                .on_hover(
                    cx.listener(|this, hovered, _, cx| this.close_levels_on_hover(*hovered, cx)),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.pick_agent_item(index, window, cx)),
                );
            div()
                .debug_selector(move || selector.to_string())
                .child(item)
        });
        let items: Vec<_> = items.collect();
        Some(
            v_flex()
                .debug_selector(|| "model-picker-agents".into())
                .p_1()
                .children(agents)
                .when(!choices.items.is_empty(), |list| {
                    list.child(div().my_1().h_px().bg(cx.theme().colors().border))
                        .children(items)
                })
                .into_any_element(),
        )
    }

    /// The open agent's accounts beside the menu, as its submenu was.
    pub(super) fn render_accounts(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.accounts.as_ref()?;
        let agent = self.agents.as_ref()?.agents.get(open.agent)?;
        let bounds = self.levels_bounds.clone();
        let accounts = agent.accounts.iter().enumerate().map(|(index, account)| {
            let selector = account.selector.clone();
            let pick = account.pick.clone();
            let item = ListItem::new(("model-picker-account", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(open.selected == Some(index))
                .child((account.render)(window, cx))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.pick(pick.clone(), window, cx)),
                );
            div()
                .debug_selector(move || selector.to_string())
                .child(item)
        });
        let accounts: Vec<_> = accounts.collect();
        Some(
            v_flex()
                .debug_selector(|| "model-picker-accounts".into())
                .relative()
                .min_w(rems(16.))
                .p_1()
                .elevation_3(cx)
                .children(accounts)
                .child(
                    canvas(move |area, _, _| bounds.set(Some(area)), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .into_any_element(),
        )
    }
}
