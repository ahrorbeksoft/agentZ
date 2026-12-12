//! The Usage sheet (`design/usage-stats` topics 3 D, 4 A, 15 A, 17 A, 18 B and D, and
//! `design/composer-subthreads` topic 13 C): a strip on top with a tile per agent, what it has
//! left across all its accounts and which account has most; under it a bordered group per
//! agent with a row per account and its limit windows side by side. A login on several
//! machines is one row naming them. Its header's "All machines ⌄" picks the machines, which
//! the app's settings remember, and ↻ reads every account again; a line under it says while
//! reads are partial or a machine can't be reached. The limit timeline follows the groups.
//! The External login, which agentZ never uses, isn't here.
//!
//! `accounts.rs` merges the machines' accounts, `pool.rs` adds an agent's up, `strip.rs`
//! draws the tiles, `rows.rs` the groups and rows, and `hover_card.rs` a row's hover card.

mod accounts;
mod hover_card;
mod pool;
mod rows;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use agentz_protocol::Request;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle,
    Subscription, Task, Window,
};
use serde::{Deserialize, Serialize};
use ui::{WithScrollbar as _, prelude::*};
use util::ResultExt as _;

use crate::agent_icons::agent_logo;
use crate::app_settings::AppSettingsStore;
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::spinner;
use crate::machines::{MachineId, Machines};
use crate::settings_page::{SETTINGS_CORNER_RADIUS, counts_as_installed};
use crate::sheet_header::{
    self, CloseSheet, MachineFilter, Reach, join_names, machine_items, machine_reach,
    machine_state, render_filter_menu, render_refresh_button, render_sheet_header,
    render_usage_stats_tabs,
};
use crate::usage_timeline::{TimelineAccount, TimelineAgent, TimelineZoom, UsageTimeline};
use accounts::{
    AccountCopy, AgentOnMachine, MachineAccounts, UsageAccount, UsageAgent, usage_agents,
};

/// How often the countdowns and hover cards' "read 2m ago" are drawn again.
const TICK: Duration = Duration::from_secs(30);
/// How long ↻ waits for the reads it asked for before it stops spinning: a reader that hangs
/// mustn't keep it spinning.
const REFRESH_TIMEOUT: Duration = Duration::from_secs(60);

/// What the Usage sheet shows, kept in the app's settings (topic 18 D).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageFilters {
    pub(crate) machines: MachineFilter,
}

pub enum UsageViewEvent {
    Close,
    /// Switch to the Activity & Cost tab (`StatsView`) in the same sheet.
    OpenStats,
    /// Ask before using a limit reset, in the shell's modal layer.
    Confirm(ConfirmRequest),
    /// The account's agent's page in Settings, on the machine that names it.
    OpenAccount {
        machine: MachineId,
        agent_id: AgentId,
    },
}

/// One machine's account of an agent.
type CopyKey = (MachineId, AgentId, AccountId);

/// What an account's last read was as ↻ asked for another, to tell when that one is in.
#[derive(PartialEq)]
struct ReadMark {
    read_at: Option<SystemTime>,
    read_error: Option<String>,
}

/// The reads ↻ asked for that haven't come in.
struct Refresh {
    waiting: HashMap<CopyKey, ReadMark>,
    _timeout: Task<()>,
}

pub struct UsageView {
    focus_handle: FocusHandle,
    machines: Entity<Machines>,
    timeline_zoom: TimelineZoom,
    /// The timeline's tracks' width when last drawn.
    timeline_width: Pixels,
    refresh: Option<Refresh>,
    /// Accounts whose Use Reset is on its way.
    using_resets: HashSet<CopyKey>,
    scroll: ScrollHandle,
    /// The agent whose limits the sheet scrolls to as it's next drawn.
    scroll_to_agent: Option<AgentId>,
    _subscriptions: Vec<Subscription>,
    _tick: Task<()>,
}

impl EventEmitter<UsageViewEvent> for UsageView {}

impl Focusable for UsageView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl UsageView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let machines = Machines::global(cx);
        let subscriptions = vec![
            // Every server's accounts and registry, and their connections.
            cx.observe(&machines, |this, _, cx| {
                this.check_refresh(cx);
                cx.notify()
            }),
            cx.observe(&AppSettingsStore::global(cx), |_, _, cx| cx.notify()),
        ];
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            focus_handle: cx.focus_handle(),
            machines,
            timeline_zoom: TimelineZoom::default(),
            timeline_width: px(488.),
            refresh: None,
            using_resets: HashSet::new(),
            scroll: ScrollHandle::new(),
            scroll_to_agent: None,
            _subscriptions: subscriptions,
            _tick: tick,
        }
    }

    /// Scrolls to the agent's limits (`design/usage-panel`, topic 4 A).
    pub fn show_agent(&mut self, agent_id: AgentId, cx: &mut Context<Self>) {
        self.scroll_to_agent = Some(agent_id);
        cx.notify();
    }

    fn filters(cx: &App) -> UsageFilters {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .usage_filters
            .clone()
    }

    fn set_machine_filter(machines: MachineFilter, cx: &mut App) {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.usage_filters.machines = machines, cx)
        });
    }

    /// The machines the menu ticks, in the machines' order.
    fn shown_machines(&self, cx: &App) -> Vec<MachineId> {
        let filter = Self::filters(cx).machines;
        self.machines
            .read(cx)
            .clients()
            .iter()
            .map(|client| client.read(cx).machine())
            .filter(|machine| filter.shows(machine))
            .collect()
    }

    /// The agents and their accounts on the machines shown.
    fn usage_agents(&self, cx: &App) -> Vec<UsageAgent> {
        let shown = self.shown_machines(cx);
        let machines: Vec<MachineAccounts> = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .map(|client| client.read(cx))
            .filter(|client| shown.contains(&client.machine()))
            .map(|client| MachineAccounts {
                machine: client.machine(),
                agents: client
                    .registry()
                    .read(cx)
                    .agents()
                    .iter()
                    .filter(|agent| counts_as_installed(&agent.install_state))
                    .filter_map(|agent| {
                        let support = agent.accounts.as_ref()?;
                        support.reads_usage.then(|| AgentOnMachine {
                            id: agent.id().clone(),
                            name: agent.name().clone(),
                            usage_page: support.usage_page.clone(),
                            accounts: client.accounts(agent.id()),
                        })
                    })
                    .collect(),
            })
            .collect();
        usage_agents(&machines)
    }

    /// ↻ (topic 18 B): every account shown is read again, as Refresh Usage reads one.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let mut waiting = HashMap::new();
        let mut requests = Vec::new();
        for machine in self.shown_machines(cx) {
            let Some(client) = self.machines.read(cx).client(machine, cx) else {
                continue;
            };
            let client = client.read(cx);
            if !client.is_session_loaded() {
                continue;
            }
            for agent in client.registry().read(cx).agents() {
                let reads_usage = agent
                    .accounts
                    .as_ref()
                    .is_some_and(|support| support.reads_usage);
                if !reads_usage || !counts_as_installed(&agent.install_state) {
                    continue;
                }
                let accounts = client.accounts(agent.id());
                for account in accounts
                    .accounts
                    .iter()
                    .filter(|account| account.logged_in == Some(true))
                {
                    waiting.insert(
                        (machine, agent.id().clone(), account.id),
                        ReadMark {
                            read_at: account.status.as_ref().map(|read| read.read_at),
                            read_error: account.read_error.clone(),
                        },
                    );
                    let key = (machine, agent.id().clone(), account.id);
                    let response = client.request(Request::RefreshUsage {
                        agent_id: agent.id().clone(),
                        account: Some(account.id),
                    });
                    requests.push((key, response));
                }
            }
        }
        if waiting.is_empty() {
            return;
        }
        for (key, response) in requests {
            cx.spawn(async move |this, cx| {
                // A read that couldn't start won't come in.
                if response.await.log_err().is_none() {
                    this.update(cx, |this, cx| {
                        if let Some(refresh) = &mut this.refresh {
                            refresh.waiting.remove(&key);
                        }
                        this.check_refresh(cx);
                    })
                    .log_err();
                }
            })
            .detach();
        }
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFRESH_TIMEOUT).await;
            this.update(cx, |this, cx| {
                this.refresh = None;
                cx.notify();
            })
            .log_err();
        });
        self.refresh = Some(Refresh {
            waiting,
            _timeout: timeout,
        });
        cx.notify();
    }

    /// Lets go of the reads that came in (a newer read, or a failure) and those of machines
    /// that went away.
    fn check_refresh(&mut self, cx: &mut Context<Self>) {
        let Some(refresh) = &mut self.refresh else {
            return;
        };
        let machines = self.machines.read(cx);
        refresh
            .waiting
            .retain(|(machine, agent_id, account), mark| {
                let Some(client) = machines
                    .client(*machine, cx)
                    .filter(|client| client.read(cx).is_online())
                else {
                    return false;
                };
                let accounts = client.read(cx).accounts(agent_id);
                let Some(account) = accounts.account(*account) else {
                    return false;
                };
                let now = ReadMark {
                    read_at: account.status.as_ref().map(|read| read.read_at),
                    read_error: account.read_error.clone(),
                };
                let read = now.read_at.is_some_and(|at| Some(at) > mark.read_at);
                let failed = now.read_error.is_some() && now != *mark;
                !read && !failed && account.logged_in != Some(false)
            });
        if refresh.waiting.is_empty() {
            self.refresh = None;
        }
        cx.notify();
    }

    fn is_reading(&self, machine: MachineId) -> bool {
        self.refresh.as_ref().is_some_and(|refresh| {
            refresh
                .waiting
                .keys()
                .any(|(waiting, _, _)| *waiting == machine)
        })
    }

    /// Whether any of the account's machines is reading it again.
    fn is_reading_account(&self, agent_id: &AgentId, account: &UsageAccount) -> bool {
        self.refresh.as_ref().is_some_and(|refresh| {
            account.copies.iter().any(|copy| {
                refresh
                    .waiting
                    .contains_key(&(copy.machine, agent_id.clone(), copy.account))
            })
        })
    }

    /// Whether none of the account's machines can be reached, so its read may be old.
    fn is_unreachable_account(&self, account: &UsageAccount, cx: &App) -> bool {
        account
            .machines()
            .all(|machine| machine_reach(machine, cx) == Reach::Unreachable)
    }

    /// A machine's state in the menu (topic 15 A).
    fn machine_state(&self, machine: MachineId, cx: &App) -> Option<(SharedString, Color)> {
        match machine_reach(machine, cx) {
            Reach::Online if self.is_reading(machine) => Some(("Reading…".into(), Color::Muted)),
            _ => machine_state(machine, cx),
        }
    }

    /// Use Reset in the account's hover card, which asks first: a reset can't be given back. It's
    /// used on the machine whose read has it.
    fn confirm_limit_reset(
        &mut self,
        agent_id: AgentId,
        agent_name: &str,
        account_name: &str,
        copy: AccountCopy,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let request = ConfirmRequest::use_limit_reset(
            account_name,
            agent_name,
            &copy.read.status,
            move |_, cx| {
                view.update(cx, |view, cx| {
                    view.use_limit_reset(copy.machine, agent_id.clone(), copy.account, cx)
                })
                .log_err();
            },
        );
        cx.emit(UsageViewEvent::Confirm(request));
    }

    fn use_limit_reset(
        &mut self,
        machine: MachineId,
        agent_id: AgentId,
        account: AccountId,
        cx: &mut Context<Self>,
    ) {
        let key = (machine, agent_id.clone(), account);
        let Some(client) = self.machines.read(cx).client(machine, cx) else {
            return;
        };
        if !self.using_resets.insert(key.clone()) {
            return;
        }
        let response = client.read(cx).request(Request::UseLimitReset {
            agent_id,
            account: Some(account),
        });
        cx.spawn(async move |this, cx| {
            response.await.log_err();
            this.update(cx, |this, cx| {
                this.using_resets.remove(&key);
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    fn render_header(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let states: HashMap<MachineId, (SharedString, Color)> = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .filter_map(|client| {
                let machine = client.read(cx).machine();
                Some((machine, self.machine_state(machine, cx)?))
            })
            .collect();
        let items = machine_items(cx, move |machine, _| states.get(&machine).cloned());
        let menu = render_filter_menu(
            "usage-machines",
            "All machines",
            "machines",
            items,
            Rc::new(|cx| Self::filters(cx).machines),
            Rc::new(Self::set_machine_filter),
            None,
            window,
            cx,
        );
        let tabs = render_usage_stats_tabs(
            false,
            |_, _, _| {},
            cx.listener(|_, _, _, cx| cx.emit(UsageViewEvent::OpenStats)),
        );
        let refresh = render_refresh_button(
            "usage-refresh",
            "Refresh Usage",
            self.refresh.is_some(),
            cx.listener(|this, _, _, cx| this.refresh(cx)),
        );
        render_sheet_header(
            "Usage",
            vec![menu],
            vec![tabs],
            refresh,
            cx.listener(|_, _, _, cx| cx.emit(UsageViewEvent::Close)),
            cx,
        )
    }

    /// Topic 17 A's line: what's partial while machines connect or read, and which machines
    /// can't be reached.
    fn render_status_line(&self, cx: &App) -> Option<AnyElement> {
        let machines = self.machines.read(cx);
        let mut connecting = Vec::new();
        let mut reading = Vec::new();
        let mut unreachable = Vec::new();
        for machine in self.shown_machines(cx) {
            let name = machines.label(machine, cx);
            match machine_reach(machine, cx) {
                Reach::Connecting => connecting.push(name),
                Reach::Unreachable => unreachable.push(name),
                Reach::Online if self.is_reading(machine) => reading.push(name),
                Reach::Online => {}
            }
        }
        let mut partial = Vec::new();
        if !connecting.is_empty() {
            partial.push(format!(
                "{} {}",
                join_names(&connecting),
                if connecting.len() == 1 {
                    "connects"
                } else {
                    "connect"
                }
            ));
        }
        if !reading.is_empty() {
            partial.push(format!(
                "{} {}",
                join_names(&reading),
                if reading.len() == 1 {
                    "reads its accounts"
                } else {
                    "read their accounts"
                }
            ));
        }
        let partial = (!partial.is_empty())
            .then(|| format!("Usage is partial while {}.", partial.join(" and ")));
        let unreachable = (!unreachable.is_empty()).then(|| {
            format!(
                "{} can't be reached, so {} accounts may be out of date.",
                join_names(&unreachable),
                if unreachable.len() == 1 {
                    "its"
                } else {
                    "their"
                }
            )
        });
        if partial.is_none() && unreachable.is_none() {
            return None;
        }
        let colors = cx.theme().colors();
        Some(
            h_flex()
                .debug_selector(|| "usage-status".into())
                .flex_none()
                .px(px(18.))
                .py_2()
                .gap_2()
                .border_b_1()
                .border_color(colors.border)
                .children(partial.map(|partial| {
                    h_flex().gap_1p5().child(spinner(Color::Muted)).child(
                        Label::new(partial)
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                }))
                .children(unreachable.map(|unreachable| {
                    Label::new(unreachable)
                        .size(LabelSize::XSmall)
                        .color(Color::Warning)
                }))
                .into_any_element(),
        )
    }

    fn render_body(&self, agents: &[UsageAgent], cx: &mut Context<Self>) -> Vec<AnyElement> {
        if agents.is_empty() {
            return vec![
                Label::new("No agent on these machines reports its accounts' limits.")
                    .color(Color::Muted)
                    .into_any_element(),
            ];
        }
        let now = SystemTime::now();
        let mut sections: Vec<AnyElement> = agents
            .iter()
            .map(|agent| self.render_agent(agent, now, cx))
            .collect();
        sections.push(self.render_timeline(agents, now, cx));
        sections
    }

    /// The limit timeline, under the groups as it was under Settings' tables.
    fn render_timeline(
        &self,
        agents: &[UsageAgent],
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let timeline_agents: Vec<TimelineAgent> = agents
            .iter()
            .map(|agent| TimelineAgent {
                name: agent.name.clone(),
                icon: agent_logo(&agent.id, cx),
                accounts: agent
                    .accounts
                    .iter()
                    .map(|account| TimelineAccount {
                        key: account.key.clone(),
                        entry: account.entry.clone(),
                    })
                    .collect(),
            })
            .collect();
        let opens: HashMap<String, (MachineId, AgentId)> = agents
            .iter()
            .flat_map(|agent| {
                agent.accounts.iter().map(|account| {
                    (
                        account.key.clone(),
                        (account.first_copy().machine, agent.id.clone()),
                    )
                })
            })
            .collect();
        let view = cx.weak_entity();
        let on_zoom = Rc::new(move |zoom, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| {
                view.timeline_zoom = zoom;
                cx.notify();
            })
            .log_err();
        });
        let view = cx.weak_entity();
        let on_track_width = Rc::new(move |width, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| {
                view.timeline_width = width;
                cx.notify();
            })
            .log_err();
        });
        let view = cx.weak_entity();
        let on_open = Rc::new(move |key: &str, _: &mut Window, cx: &mut App| {
            if let Some((machine, agent_id)) = opens.get(key).cloned() {
                view.update(cx, |_, cx| {
                    cx.emit(UsageViewEvent::OpenAccount { machine, agent_id })
                })
                .log_err();
            }
        });
        UsageTimeline {
            agents: &timeline_agents,
            zoom: self.timeline_zoom,
            track_width: self.timeline_width,
            now,
            on_zoom,
            on_open,
            on_track_width,
        }
        .render(cx)
    }
}

impl Render for UsageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let agents = self.usage_agents(cx);
        if let Some(agent_id) = self.scroll_to_agent.take()
            && let Some(index) = agents.iter().position(|agent| agent.id == agent_id)
        {
            self.scroll.scroll_to_top_of_item(index);
        }
        let header = self.render_header(window, cx);
        let status = self.render_status_line(cx);
        let body = self.render_body(&agents, cx);
        v_flex()
            .key_context(sheet_header::KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &CloseSheet, _, cx| cx.emit(UsageViewEvent::Close)))
            .size_full()
            .rounded(SETTINGS_CORNER_RADIUS)
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .overflow_hidden()
            .child(header)
            .children(status)
            .child(
                div()
                    .id("usage-body-scroll")
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("usage-body")
                            .size_full()
                            .px(px(26.))
                            .py(px(24.))
                            .gap(px(20.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            // Each its own height, not shrunk to fit the sheet: the body
                            // scrolls. Each a child of the scrolling body, so it can scroll to
                            // an agent's.
                            .children(body.into_iter().map(|section| {
                                v_flex()
                                    .flex_none()
                                    .w_full()
                                    .max_w(px(960.))
                                    .mx_auto()
                                    .child(section)
                            })),
                    )
                    .vertical_scrollbar_for(&self.scroll, window, cx),
            )
    }
}
