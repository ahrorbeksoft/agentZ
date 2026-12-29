//! Settings › Agents › an agent: its heading, its tabs and the account picker over them, and
//! opening, reopening, logging out of and uninstalling the agent. Each tab's content is in its own
//! module.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use agentz_protocol::accounts::{AccountChoice, AccountId};
use agentz_protocol::agents::{AgentId, AgentListing, AgentSessions};
use agentz_protocol::thread::ConnectionStatus;
use gpui::{AnyElement, App, Context, Entity, Focusable, Window};
use text_input::{TextInput, TextInputEvent};
use ui::{ContextMenu, DropdownMenu, PopoverMenu, ScrollableHandle as _, Tooltip, prelude::*};
use util::ResultExt as _;

use super::account_card::TEXT_INDENT;
use super::account_dialog::DialogContent;
use super::account_entries::{
    account_entries, account_selector, render_account_entry, render_entry_avatar,
};
use super::agent_panel::{
    AccountSession, AccountState, AccountView, AgentPanel, AgentTab, SessionList, env_follows,
    offers_shared,
};
use super::agents_list::{installed_version, render_agent_text_links};
use super::rows::{ContentRow, on_page};
use super::{
    AgentsPage, MENU_AVATAR_SIZE, SESSIONS_INITIAL_COUNT, SettingsPage, SettingsPageEvent,
    agent_models,
};
use crate::agent_icons::agent_logo_or;
use crate::agent_login::{AgentLogin, LoginLayout};
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::{ActionButton, ActionStyle, failed_badge, icon_tile, status_badge};
use crate::elicitation_card::sync_elicitation_cards;
use crate::server_client::ServerClient;
use crate::settings_page::rows::SettingsSelect as _;
use crate::thread_entity::AgentThread;

impl SettingsPage {
    /// One agent's page: what it is and whether it's logged in, over tabs for its account, the
    /// defaults new threads start with, and its environment.
    pub(super) fn render_agent_page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<ContentRow> {
        let Some(panel) = self.agent_panel() else {
            return Vec::new();
        };
        let listing = self.registry(cx).read(cx).agent(&panel.agent_id).cloned();
        let support = listing
            .as_ref()
            .and_then(|listing| listing.accounts.clone());
        let heading = ContentRow::section(
            v_flex()
                .gap(px(22.))
                .child(self.render_agent_heading(listing.as_ref(), cx))
                .child(self.render_agent_tabs(panel.tab, window, cx))
                .into_any_element(),
        );
        let content = match panel.tab {
            AgentTab::Account => match &support {
                Some(support) => {
                    return std::iter::once(heading)
                        .chain(self.render_accounts_tab(support, window, cx))
                        .collect();
                }
                None => self.render_account_tab(cx),
            },
            // Its rows are the page's own, so a long list lays out only what's in view.
            AgentTab::Models => {
                let picker = self.render_account_picker(window, cx);
                return std::iter::once(heading)
                    .chain(picker.map(ContentRow::section))
                    .chain(self.render_agent_models(cx))
                    .collect();
            }
            AgentTab::Defaults => self.render_agent_defaults(window, cx),
            AgentTab::Environment => self.render_agent_env(window, cx),
            AgentTab::Threads => self.render_agent_threads(window, cx),
        };
        let picker = match panel.tab {
            AgentTab::Account => None,
            _ => self.render_account_picker(window, cx),
        };
        let content = match picker {
            Some(picker) => v_flex()
                .gap(px(18.))
                .child(picker)
                .child(content)
                .into_any_element(),
            None => content,
        };
        vec![heading, ContentRow::section(content)]
    }

    /// The agent's icon, its name beside whether it's logged in, its version, description and
    /// links, Update when there's a newer version, and a menu with Uninstall.
    fn render_agent_heading(
        &self,
        listing: Option<&AgentListing>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(panel) = self.agent_panel() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors().clone();
        let status_colors = cx.theme().status().clone();
        let connection = panel.external.connection.read(cx);
        let id = panel.agent_id.clone();
        let name = listing
            .map(|agent| agent.name().clone())
            .unwrap_or_else(|| connection.agent_name().clone());
        let has_accounts = listing.is_some_and(|listing| listing.accounts.is_some());
        let badge = match panel.agent_state(has_accounts, cx) {
            AccountState::Connecting => status_badge("Starting…", colors.text_muted),
            AccountState::Failed => failed_badge("Couldn't start", cx),
            AccountState::LoggingIn => status_badge("Logging in…", colors.text_accent),
            AccountState::LoggedIn => status_badge("Logged in", status_colors.success),
            AccountState::LoggedOut => status_badge("Not logged in", status_colors.warning),
        };
        let (version, update_available) = listing
            .and_then(installed_version)
            .map_or((None, false), |(version, update_available)| {
                (Some(version), update_available)
            });
        let description = listing
            .map(|agent| agent.description().clone())
            .filter(|description| !description.trim().is_empty());
        let links = listing
            .map(|agent| render_agent_text_links(agent, cx))
            .unwrap_or_default();

        let mut details: Vec<AnyElement> = Vec::new();
        details.extend(version.map(|version| {
            div()
                .flex_none()
                .whitespace_nowrap()
                .child(version)
                .into_any_element()
        }));
        details.extend(description.map(|description| {
            div()
                .id("agent-description")
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(description.clone())
                .tooltip(Tooltip::text(description))
                .into_any_element()
        }));
        details.extend(links);
        let detail_count = details.len();
        let details = details.into_iter().enumerate().flat_map(|(index, detail)| {
            let separator =
                (index + 1 < detail_count).then(|| div().flex_none().child("·").into_any_element());
            std::iter::once(detail).chain(separator)
        });

        let icon = agent_logo_or(&id, IconName::Sparkle, Color::Default, cx);
        let menu_name = name.clone();
        let menu_id = id.clone();
        let is_custom = listing.is_some_and(AgentListing::is_custom);
        let page = cx.weak_entity();
        let menu = PopoverMenu::new("agent-menu")
            .menu(move |window, cx| {
                let page = page.clone();
                let id = menu_id.clone();
                let name = menu_name.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let menu = if is_custom {
                        let page = page.clone();
                        let id = id.clone();
                        menu.entry("Configure…", None, move |window, cx| {
                            page.update(cx, |page, cx| {
                                let listing = page.registry(cx).read(cx).agent(&id).cloned();
                                page.open_custom_agent_form(listing.as_ref(), window, cx)
                            })
                            .log_err();
                        })
                    } else {
                        menu
                    };
                    let verb = if is_custom { "Remove" } else { "Uninstall" };
                    menu.entry(format!("{verb} {name}…"), None, move |_, cx| {
                        page.update(cx, |page, cx| page.confirm_uninstall(&id, &name, cx))
                            .log_err();
                    })
                }))
            })
            .trigger_with_tooltip(
                IconButton::new("agent-menu-trigger", IconName::Ellipsis)
                    .style(ButtonStyle::Outlined)
                    .size(ButtonSize::Medium)
                    .icon_size(IconSize::Small),
                Tooltip::text("More"),
            )
            .anchor(gpui::Anchor::TopRight)
            .offset(gpui::point(px(0.), px(4.)));

        h_flex()
            .gap_4()
            .child(icon_tile(icon, px(52.), cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(rems_from_px(18_f32))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .child(badge),
                    )
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_1()
                            .text_size(rems_from_px(12_f32))
                            .text_color(colors.text_muted)
                            .children(details),
                    ),
            )
            .when(update_available, |row| {
                row.child(
                    ActionButton::new("agent-update", "Update")
                        .style(ActionStyle::Primary)
                        .on_click(self.install_listener(&id, cx)),
                )
            })
            .child(menu)
            .into_any_element()
    }

    /// Account, Defaults, Models, Environment and Threads, underlined when chosen.
    fn render_agent_tabs(
        &self,
        current: AgentTab,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        h_flex()
            // The five words fit the narrowest window so.
            .map(|tabs| {
                if crate::responsive::is_phone(window) {
                    tabs.gap_2()
                } else {
                    tabs.gap_5()
                }
            })
            .border_b_1()
            .border_color(colors.border)
            .children(
                [
                    (AgentTab::Account, "Account"),
                    (AgentTab::Defaults, "Defaults"),
                    (AgentTab::Models, "Models"),
                    (AgentTab::Environment, "Environment"),
                    (AgentTab::Threads, "Threads"),
                ]
                .into_iter()
                .map(|(tab, label)| {
                    let is_current = tab == current;
                    let selector = format!("agent-tab-{}", label.to_lowercase());
                    div()
                        .id(SharedString::from(selector.clone()))
                        .debug_selector(move || selector)
                        .pb(px(10.))
                        // Over the strip's border, so the underline replaces it.
                        .mb(px(-1.))
                        .border_b_2()
                        .border_color(if is_current {
                            colors.text_accent
                        } else {
                            gpui::transparent_black()
                        })
                        .text_size(rems_from_px(13_f32))
                        .text_color(if is_current {
                            colors.text
                        } else {
                            colors.text_muted
                        })
                        // On the open tab too, whose words have that color already: taken away
                        // with the click, the one left kept looking pointed at.
                        .hover(|style| style.text_color(colors.text))
                        .when(!is_current, |this| {
                            this.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.select_agent_tab(tab, cx);
                                    this.scroll_content_to_top();
                                }))
                        })
                        .child(label)
                }),
            )
            .into_any_element()
    }

    /// "Account" and a menu of the accounts over the Defaults, Environment and Threads tabs,
    /// which picks whose settings or sessions they show. An agent with one account has none.
    fn render_account_picker(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let panel = self.agent_panel()?;
        let accounts = panel.client(cx).read(cx).accounts(&panel.agent_id);
        let entries = account_entries(&accounts);
        if entries.len() < 2 {
            return None;
        }
        let with_shared = match panel.tab {
            // The Threads tab lists one account's sessions, so it has no Shared.
            AgentTab::Threads => false,
            // Shared's models are the app's, there whether or not the accounts share settings.
            AgentTab::Models => true,
            _ => offers_shared(&accounts),
        };
        let current = if panel.tab == AgentTab::Models {
            panel.models_view(&accounts)
        } else if with_shared {
            panel.settings_view(&accounts)
        } else {
            AccountView::Account(panel.settings_account(&accounts))
        };
        let note = (panel.tab == AgentTab::Models && current == AccountView::Shared)
            .then(|| {
                agent_models::models_own_note(panel.client(cx).read(cx), &panel.agent_id, &accounts)
            })
            .flatten();
        let label = match current {
            AccountView::Shared => h_flex()
                .gap_1p5()
                .child(render_shared_icon())
                .child(Label::new("Shared").size(LabelSize::Small)),
            AccountView::Account(account) => {
                let shown = entries.iter().find(|entry| entry.account == account)?;
                h_flex()
                    .gap_1p5()
                    .child(render_entry_avatar(shown, MENU_AVATAR_SIZE, cx))
                    .child(Label::new(shown.name.clone()).size(LabelSize::Small))
            }
        }
        .into_any_element();
        let page = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            if with_shared {
                menu = menu
                    .custom_entry(
                        move |_, _| {
                            h_flex()
                                .w_full()
                                .gap_1p5()
                                .debug_selector(|| "account-picker-shared".into())
                                .child(render_shared_icon())
                                .child(Label::new("Shared"))
                                .child(div().flex_1().min_w(px(16.)))
                                .when(current == AccountView::Shared, |row| {
                                    row.child(
                                        Icon::new(IconName::Check)
                                            .size(IconSize::Small)
                                            .color(Color::Accent),
                                    )
                                })
                                .into_any_element()
                        },
                        on_page(&page, |page, _, cx| page.pick_shared(cx)),
                    )
                    .separator();
            }
            for entry in entries {
                let account = entry.account;
                let selector = account_selector(account);
                let is_current = current == AccountView::Account(account);
                menu = menu.custom_entry(
                    move |_, cx| {
                        let selector = selector.clone();
                        div()
                            .w_full()
                            .debug_selector(move || format!("account-picker-{selector}"))
                            .child(render_account_entry(&entry, is_current, cx))
                            .into_any_element()
                    },
                    on_page(&page, move |page, _, cx| page.pick_account(account, cx)),
                );
            }
            menu
        });
        Some(
            h_flex()
                .gap_2()
                .child(
                    Label::new("Account")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    div().debug_selector(|| "account-picker".into()).child(
                        DropdownMenu::new_with_element("account-picker", label, menu)
                            .settings_select()
                            .trigger_size(ButtonSize::Compact),
                    ),
                )
                .children(note.map(|note| {
                    div()
                        .debug_selector(|| "account-picker-note".into())
                        .child(Label::new(note).size(LabelSize::Small).color(Color::Muted))
                }))
                .into_any_element(),
        )
    }

    /// The agent whose page is open.
    pub(super) fn agent_panel(&self) -> Option<&AgentPanel> {
        match &self.agents_page {
            AgentsPage::Agent(panel) => Some(panel),
            _ => None,
        }
    }

    pub(super) fn agent_panel_mut(&mut self) -> Option<&mut AgentPanel> {
        match &mut self.agents_page {
            AgentsPage::Agent(panel) => Some(panel),
            _ => None,
        }
    }

    pub(super) fn show_agents_page(
        &mut self,
        page: AgentsPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agents_page = page;
        if let AgentsPage::Registry = self.agents_page {
            self.agent_search
                .update(cx, |search, cx| search.set_text(String::new(), cx));
            // Typing on the registry page searches it.
            window.focus(&self.agent_search.focus_handle(cx), cx);
            self.registry(cx)
                .update(cx, |registry, cx| registry.refresh_if_stale(cx));
        } else {
            // The last page's inputs are gone, and actions need focus under the shell.
            window.focus(&self.focus_handle, cx);
        }
        self.scroll_content_to_top();
        self.registry_scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    /// Opens the agent's page, starting the agent to talk to it. Leaving the page stops it.
    pub(super) fn open_agent(
        &mut self,
        id: &AgentId,
        name: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let client = self.agents_client(cx);
        // The tabs open on the account for new threads.
        let accounts = client.read(cx).accounts(id);
        let account = accounts.new_thread_account();
        let env_rows = self.view_env_rows(&client, id, AccountView::Account(account), cx);
        let external = self.open_account_session(&client, id, None, name, cx);
        // Accounts added or removed, here or in another window.
        let accounts_changed = cx.observe(&client, |this, _, cx| {
            this.sync_account_sessions(cx);
            this.sync_settings_account(cx);
        });
        let models_filter = cx.new(|cx| TextInput::new("Filter models", cx));
        let models_filtered =
            cx.subscribe(&models_filter, |_, _, _: &TextInputEvent, cx| cx.notify());
        let panel = AgentPanel {
            agent_id: id.clone(),
            tab: AgentTab::Account,
            external,
            accounts: BTreeMap::new(),
            renaming: None,
            adding_account: None,
            account_error: None,
            picked_account: AccountChoice::Default,
            picked_shared: false,
            models_filter,
            env_view: AccountView::Account(account),
            env_follows: env_follows(&accounts, AccountView::Account(account)),
            env_rows,
            sessions_account: account,
            sessions: None,
            sessions_project: None,
            sessions_shown: SESSIONS_INITIAL_COUNT,
            importing: HashSet::new(),
            import_error: None,
            limit_tabs: HashMap::new(),
            using_limit_reset: HashSet::new(),
            dialog: None,
            _subscriptions: vec![accounts_changed, models_filtered],
        };
        self.show_agents_page(AgentsPage::Agent(panel), window, cx);
        self.sync_account_sessions(cx);
    }

    /// Starts the agent in the account's home (`None` being its own, which the server refuses),
    /// to show whether it's logged in and to log it in or out.
    fn open_account_session(
        &self,
        client: &Entity<ServerClient>,
        agent_id: &AgentId,
        account: Option<AccountId>,
        agent_name: &SharedString,
        cx: &mut Context<Self>,
    ) -> AccountSession {
        let connection = cx.new(|cx| {
            AgentThread::open_login_session(
                client.clone(),
                agent_id.clone(),
                account,
                agent_name.clone(),
                cx,
            )
        });
        let login = cx.new(|cx| {
            AgentLogin::new(
                connection.clone(),
                LoginLayout::Rows,
                Some(agent_id.clone()),
                cx,
            )
            .text_indent(TEXT_INDENT)
        });
        // The server remembers the options and modes the agent offers, and logins made in
        // the panel.
        let subscription = cx.observe(&connection, move |this, connection, cx| {
            if let Some(session) = this
                .agent_panel_mut()
                .and_then(|panel| panel.session_mut(account))
            {
                sync_elicitation_cards(&mut session.elicitation_cards, &connection, None, cx);
                let thread = connection.read(cx);
                let was_authenticating =
                    std::mem::replace(&mut session.was_authenticating, thread.is_authenticating());
                // A finished login settles the account change.
                if was_authenticating
                    && !thread.is_authenticating()
                    && thread.auth_error().is_none()
                {
                    session.changing_account = false;
                }
                this.note_adding_login(account, was_authenticating, &connection, cx);
            }
            cx.notify()
        });
        AccountSession {
            connection_number: client.read(cx).connection_number(),
            connection,
            login,
            elicitation_cards: Vec::new(),
            changing_account: false,
            was_authenticating: false,
            _subscription: subscription,
        }
    }

    /// Whether Add Account's login went through: a session is no word of it, as it ends with
    /// the machine's connection, and an agent whose login a command checks says nothing until
    /// that has run.
    fn note_adding_login(
        &mut self,
        account: Option<AccountId>,
        was_authenticating: bool,
        connection: &Entity<AgentThread>,
        cx: &App,
    ) {
        let Some(adding) = self
            .agent_panel_mut()
            .and_then(|panel| panel.adding_mut())
            .filter(|adding| account.is_some() && adding.account == account)
        else {
            return;
        };
        let connection = connection.read(cx);
        // Back forgets the method, where a login that went through keeps it.
        let has_method = adding
            .login
            .as_ref()
            .is_some_and(|login| login.read(cx).chosen_method().is_some());
        if was_authenticating
            && !connection.is_authenticating()
            && connection.auth_error().is_none()
            && has_method
        {
            adding.has_logged_in = true;
        } else if connection.logged_in() == Some(false)
            && connection.status() != &ConnectionStatus::Connecting
        {
            adding.has_logged_in = false;
        }
    }

    /// Gives each of the agent's agentZ accounts a login session, and stops those of the
    /// accounts that are gone. A session ends with the machine's connection, so after a
    /// reconnect each opens again.
    pub(super) fn sync_account_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let agent_id = panel.agent_id.clone();
        let connection = panel.external.connection.read(cx);
        let client = connection.client().clone();
        let agent_name = connection.agent_name().clone();
        let listed: Vec<AccountId> = client
            .read(cx)
            .accounts(&agent_id)
            .accounts
            .iter()
            .map(|account| account.id)
            .collect();
        let connection_number = client.read(cx).connection_number();
        let is_online = client.read(cx).is_online();
        // Not every one that failed: an agent that can't start would start again and again.
        let has_ended =
            |session: &AccountSession| is_online && session.connection_number != connection_number;
        let missing: Vec<AccountId> = listed
            .iter()
            .copied()
            .filter(|id| panel.accounts.get(id).is_none_or(&has_ended))
            .collect();
        let external_ended = has_ended(&panel.external);
        let is_unchanged =
            missing.is_empty() && !external_ended && panel.accounts.len() == listed.len();
        // With one account left, the page shows its card, and its dialog closes.
        let shows_card = client.read(cx).accounts(&agent_id).listed().len() <= 1;
        let has_account_dialog = panel
            .dialog
            .as_ref()
            .is_some_and(|dialog| matches!(dialog.content, DialogContent::Account(_)));
        if shows_card && has_account_dialog {
            self.close_account_dialog(cx);
        }
        if is_unchanged {
            return;
        }
        let opened: Vec<(AccountId, AccountSession)> = missing
            .into_iter()
            .map(|id| {
                let session =
                    self.open_account_session(&client, &agent_id, Some(id), &agent_name, cx);
                (id, session)
            })
            .collect();
        let external = external_ended
            .then(|| self.open_account_session(&client, &agent_id, None, &agent_name, cx));
        if let Some(panel) = self.agent_panel_mut() {
            if let Some(external) = external {
                panel.external = external;
            }
            // Add Account's dialog follows the new session.
            if let Some(adding) = panel.adding_mut()
                && opened.iter().any(|(id, _)| adding.account == Some(*id))
            {
                adding.login = None;
            }
            panel.accounts.retain(|id, _| listed.contains(id));
            panel.accounts.extend(opened);
            if panel
                .renaming
                .as_ref()
                .and_then(|rename| rename.account)
                .is_some_and(|id| !listed.contains(&id))
            {
                panel.renaming = None;
            }
        }
        // A removed account's dialog closes with it.
        let is_removed = self
            .agent_panel()
            .and_then(|panel| panel.dialog.as_ref())
            .is_some_and(|dialog| {
                matches!(dialog.content, DialogContent::Account(Some(id)) if !listed.contains(&id))
            });
        if is_removed {
            self.close_account_dialog(cx);
        }
        self.sync_adding_login(cx);
        cx.notify();
    }

    /// Follows the account the tabs show when it changes: picked, made the default, or gone;
    /// and its variables once it stops using Shared's.
    fn sync_settings_account(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let accounts = panel.client(cx).read(cx).accounts(&panel.agent_id);
        let account = panel.settings_account(&accounts);
        let view = panel.settings_view(&accounts);
        if panel.env_view != view || panel.env_follows != env_follows(&accounts, view) {
            self.show_env(view, cx);
        }
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        if panel.sessions_account != account && panel.sessions.is_some() {
            panel.sessions = None;
            panel.importing.clear();
            panel.import_error = None;
            if panel.tab == AgentTab::Threads {
                self.list_agent_sessions(cx);
            }
            cx.notify();
        }
    }

    fn pick_account(&mut self, account: Option<AccountId>, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        panel.picked_account = AccountChoice::of(account);
        panel.picked_shared = false;
        self.sync_settings_account(cx);
        cx.notify();
    }

    fn pick_shared(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        panel.picked_shared = true;
        self.sync_settings_account(cx);
        cx.notify();
    }

    /// Starts the agent again for its page, on the tab that was open.
    pub(super) fn reopen_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.agent_panel() else {
            return;
        };
        let id = account.agent_id.clone();
        let tab = account.tab;
        let name = account.external.connection.read(cx).agent_name().clone();
        self.open_agent(&id, &name, window, cx);
        self.select_agent_tab(tab, cx);
    }

    /// Shows one of the agent page's tabs. Threads lists the account's sessions the first time,
    /// and again after the agent couldn't list them. Environment reads the account's variables
    /// again, which Copy settings from may have changed.
    pub(super) fn select_agent_tab(&mut self, tab: AgentTab, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        panel.tab = tab;
        let needs_listing = match &panel.sessions {
            None | Some(SessionList::Failed(_)) => true,
            Some(SessionList::Listed(sessions)) => !matches!(sessions, AgentSessions::Listed(_)),
            Some(SessionList::Listing { .. }) => false,
        };
        let env_view = panel.env_view;
        if tab == AgentTab::Threads && needs_listing {
            self.list_agent_sessions(cx);
        }
        if tab == AgentTab::Environment {
            self.show_env(env_view, cx);
        }
        self.sync_settings_account(cx);
        cx.notify();
    }

    /// Asks first, as t3code does: logging out affects every thread on the account. An agent
    /// that can have more than one names the account (`account_name`).
    pub(super) fn confirm_logout(
        &mut self,
        account: Option<AccountId>,
        account_name: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let agent_name = panel.external.connection.read(cx).agent_name().clone();
        let page = cx.weak_entity();
        let log_out = move |_: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| {
                if let Some(session) = page
                    .agent_panel_mut()
                    .and_then(|panel| panel.session_mut(account))
                {
                    session.changing_account = false;
                    session
                        .connection
                        .update(cx, |connection, cx| connection.logout(cx));
                }
            })
            .log_err();
        };
        let request = match account_name {
            Some(name) => {
                ConfirmRequest::account_logout(&name, &agent_name, account.is_none(), log_out)
            }
            None => ConfirmRequest::logout(&agent_name, log_out),
        };
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    pub(super) fn confirm_uninstall(
        &mut self,
        id: &AgentId,
        name: &SharedString,
        cx: &mut Context<Self>,
    ) {
        let registry = self.registry(cx);
        let is_custom = registry
            .read(cx)
            .agent(id)
            .is_some_and(AgentListing::is_custom);
        let (verb, again) = if is_custom {
            ("Remove", "added")
        } else {
            ("Uninstall", "installed")
        };
        let id = id.clone();
        let page = cx.weak_entity();
        cx.emit(SettingsPageEvent::Confirm(ConfirmRequest {
            icon: IconName::Trash,
            title: format!("{verb} {name}?").into(),
            message: format!("Threads that use it can't continue until it's {again} again.").into(),
            detail: None,
            confirm_label: verb.into(),
            check: None,
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(move |window, cx| {
                registry.update(cx, |registry, cx| {
                    if is_custom {
                        registry.remove_custom_agent(&id, cx)
                    } else {
                        registry.uninstall(&id, cx)
                    }
                });
                page.update(cx, |page, cx| {
                    if page.agent_panel().is_some_and(|panel| panel.agent_id == id) {
                        page.show_agents_page(AgentsPage::Installed, window, cx);
                    }
                })
                .log_err();
            }),
        }));
    }
}

/// Shared's icon in the Account menu, the size of an account's avatar there.
fn render_shared_icon() -> AnyElement {
    div()
        .size(MENU_AVATAR_SIZE)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(
            Icon::new(IconName::Layers)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .into_any_element()
}
