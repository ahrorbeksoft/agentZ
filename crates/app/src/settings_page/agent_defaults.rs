//! An agent's Defaults tab: the model, its options and the mode new threads start with, for
//! Shared or an account, and the switch that has an account use Shared's.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::{
    AccountId, AgentAccounts, SharedAccountSection, SharedAccountSettings,
};
use agentz_protocol::agents::{AgentId, AgentSettings};
use agentz_protocol::thread::ConnectionStatus;
use gpui::{AnyElement, App, Context, Window};
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};
use util::ResultExt as _;

use super::account_entries::account_entry;
use super::agent_panel::{AccountView, offers_shared};
use super::rows::{render_loading_row, render_row, render_section, render_section_with_note};
use super::{SettingsPage, skills};
use crate::server_client::ServerClient;
use crate::settings_page::rows::SettingsSelect as _;

mod fusion;

impl SettingsPage {
    /// Zed's per-agent defaults, here the account's: what a new session starts with. Choosing a
    /// setting in a thread changes these too.
    pub(super) fn render_agent_defaults(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const TITLE: &str = "Defaults for New Threads";
        let Some(panel) = self.agent_panel() else {
            return div().into_any_element();
        };
        let agent_id = panel.agent_id.clone();
        let agent_name = panel.external.connection.read(cx).agent_name().clone();
        let client = panel.client(cx);
        let accounts = client.read(cx).accounts(&agent_id);
        let view = panel.settings_view(&accounts);
        let agent = match view {
            AccountView::Shared => with_offers(
                accounts
                    .shared
                    .as_ref()
                    .map(SharedAccountSettings::to_settings)
                    .unwrap_or_default(),
                client.read(cx),
                &agent_id,
                &accounts,
            ),
            AccountView::Account(account) => client.read(cx).account_settings(&agent_id, account),
        };
        let note = match view {
            AccountView::Shared => {
                let mut note = "Accounts that use shared settings start new threads with these. \
                                Choosing one in a thread on one of them changes it here."
                    .to_string();
                if let Some(own) = accounts_own_note(&accounts, SharedAccountSection::Defaults) {
                    note.push(' ');
                    note.push_str(&own);
                }
                note
            }
            AccountView::Account(account)
                if !accounts.sets_own(account, SharedAccountSection::Defaults) =>
            {
                "Choosing one in a thread on this account changes the shared settings.".into()
            }
            AccountView::Account(_) if accounts.listed().len() > 1 => {
                "Choosing one in a thread on this account also makes it the default.".into()
            }
            AccountView::Account(_) => "Choosing one in a thread also makes it the default.".into(),
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        if let AccountView::Account(account) = view
            && offers_shared(&accounts)
        {
            let summary = defaults_summary(
                &agent_id,
                &with_offers(agent.clone(), client.read(cx), &agent_id, &accounts),
                crate::model_picker::devin::model_grammar(client.read(cx), &agent_id, cx),
            );
            rows.push(self.render_use_shared_account_row(
                &accounts,
                account,
                SharedAccountSection::Defaults,
                summary,
                cx,
            ));
            if !accounts.sets_own(account, SharedAccountSection::Defaults) {
                // Remembered sidekicks are the account's own even while it shares defaults.
                rows.extend(self.remembered_sidekick_rows(view, &agent_id, &agent, &client));
                return render_section_with_note(TITLE, rows, note, cx);
            }
        }
        let rows_before = rows.len();
        let model_option = crate::model_picker::model_and_effort(&agent.known_config_options)
            .0
            .map(|option| option.id.clone());
        let grammar = crate::model_picker::devin::model_grammar(client.read(cx), &agent_id, cx);
        let model_preferences = match view {
            AccountView::Shared => client
                .read(cx)
                .model_preferences()
                .get(&agent_id)
                .cloned()
                .unwrap_or_default(),
            AccountView::Account(account) => {
                crate::model_picker::followed_preferences(client.read(cx), &agent_id, account, cx)
            }
        };
        for option in &agent.known_config_options {
            if crate::model_picker::is_hidden_option(Some(&agent_id), option) {
                continue;
            }
            let Some(mut choices) = option_choices(option) else {
                continue;
            };
            let config_id = option.id.0.to_string();
            let current = agent.default_config_options.get(&config_id).cloned();
            // The Model menu offers the models the pickers show, in the user's order, and a
            // hidden default in its place (`design/model-visibility`, topics 3 and 15 A).
            let mut hidden_current = None;
            if model_option.as_ref() == Some(&option.id) {
                let is_shown = |value: &acp::SessionConfigOptionValue| match value {
                    acp::SessionConfigOptionValue::ValueId { value } => {
                        model_preferences.is_shown(&value.0)
                    }
                    _ => true,
                };
                hidden_current = current.clone().filter(|current| !is_shown(current));
                // Devin's menu is the picker's own fold: effort words stripped, every
                // pairing collapsed to one row per lead on its resolved pair value — a
                // default pairing of "Claude Opus 5.5 + SWE-2 Medium" is its own row, and a
                // hidden default keeps it — never a hundred pair rows.
                if grammar == agentz_protocol::models::ModelGrammar::Devin
                    && let acp::SessionConfigKind::Select(select) = &option.kind
                {
                    choices = crate::model_picker::devin::fold(
                        &select.options,
                        &model_preferences,
                        current.as_ref().and_then(|value| value.as_value_id()),
                        Some(&option.id),
                        Some(&agent),
                    )
                    .models
                    .into_iter()
                    .map(|model| {
                        (
                            model.full_name(),
                            acp::SessionConfigOptionValue::value_id(model.value.0.to_string()),
                        )
                    })
                    .collect();
                } else {
                    choices.retain(|(_, value)| {
                        is_shown(value) || Some(value) == hidden_current.as_ref()
                    });
                    model_preferences.sort(&mut choices, |(_, value)| match value {
                        acp::SessionConfigOptionValue::ValueId { value } => value.0.as_ref(),
                        _ => "",
                    });
                }
            }
            let label = current
                .as_ref()
                .and_then(|current| {
                    choices
                        .iter()
                        .find(|(_, value)| value == current)
                        .map(|(name, _)| name.clone())
                })
                .unwrap_or_else(|| "Last used".into());
            let menu_client = client.clone();
            let menu_agent_id = agent_id.clone();
            let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
                let entries = std::iter::once((SharedString::from("Last used"), None))
                    .chain(choices.into_iter().map(|(name, value)| (name, Some(value))));
                for (name, value) in entries {
                    let is_current = value == current;
                    let client = menu_client.clone();
                    let agent_id = menu_agent_id.clone();
                    let config_id = config_id.clone();
                    let is_hidden = value.is_some() && value == hidden_current;
                    let pick = move |_: &mut Window, cx: &mut App| {
                        let value = value.clone();
                        let config_id = config_id.clone();
                        client.update(cx, |client, cx| {
                            view.update_settings(
                                client,
                                &agent_id,
                                |agent| match value {
                                    Some(value) => {
                                        agent.default_config_options.insert(config_id, value);
                                    }
                                    None => {
                                        agent.default_config_options.remove(&config_id);
                                    }
                                },
                                cx,
                            )
                        });
                    };
                    menu = if is_hidden {
                        menu.custom_entry(
                            move |_, _| {
                                h_flex()
                                    .w_full()
                                    .gap_1p5()
                                    .debug_selector(|| "agent-default-hidden-model".into())
                                    .child(div().opacity(0.5).child(Label::new(name.clone())))
                                    .child(ui::Chip::new("Hidden"))
                                    .child(div().flex_1().min_w(px(16.)))
                                    .child(
                                        Icon::new(IconName::Check)
                                            .size(IconSize::Small)
                                            .color(Color::Accent),
                                    )
                                    .into_any_element()
                            },
                            pick,
                        )
                    } else {
                        menu.toggleable_entry(name, is_current, IconPosition::End, None, pick)
                    };
                }
                menu
            });
            let selector = format!("agent-default-{}", option.id.0);
            rows.push(render_row(
                option.name.clone(),
                option.description.clone().unwrap_or_default(),
                div()
                    .debug_selector({
                        let selector = selector.clone();
                        move || selector
                    })
                    .child(
                        DropdownMenu::new(SharedString::from(selector), label, menu)
                            .settings_select(),
                    )
                    .into_any_element(),
                cx,
            ));
            // The default fusion pairing lives under the model it pairs (3 C).
            if grammar == agentz_protocol::models::ModelGrammar::Devin
                && model_option.as_ref() == Some(&option.id)
                && let Some(row) =
                    self.render_fusion_row(view, &agent_id, &agent, option, &client, window, cx)
            {
                rows.push(row);
            }
        }
        // Agents that predate config options offer modes instead.
        let has_mode_option = agent
            .known_config_options
            .iter()
            .any(|option| option.category == Some(acp::SessionConfigOptionCategory::Mode));
        if let Some(modes) = agent.known_modes.as_ref().filter(|_| !has_mode_option) {
            let current = agent.default_mode.clone();
            let label = current
                .as_ref()
                .and_then(|current| {
                    modes
                        .available_modes
                        .iter()
                        .find(|mode| mode.id == *current)
                        .map(|mode| SharedString::from(mode.name.clone()))
                })
                .unwrap_or_else(|| "Last used".into());
            let modes: Vec<(SharedString, Option<acp::SessionModeId>)> =
                std::iter::once((SharedString::from("Last used"), None))
                    .chain(
                        modes
                            .available_modes
                            .iter()
                            .map(|mode| (mode.name.clone().into(), Some(mode.id.clone()))),
                    )
                    .collect();
            let menu_agent_id = agent_id.clone();
            let menu_client = client.clone();
            let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
                for (name, mode) in modes {
                    let is_current = mode == current;
                    let client = menu_client.clone();
                    let agent_id = menu_agent_id.clone();
                    menu = menu.toggleable_entry(
                        name,
                        is_current,
                        IconPosition::End,
                        None,
                        move |_, cx| {
                            let mode = mode.clone();
                            client.update(cx, |client, cx| {
                                view.update_settings(
                                    client,
                                    &agent_id,
                                    |agent| agent.default_mode = mode,
                                    cx,
                                )
                            });
                        },
                    );
                }
                menu
            });
            rows.push(render_row(
                "Mode",
                "",
                DropdownMenu::new("agent-default-mode", label, menu)
                    .settings_select()
                    .into_any_element(),
                cx,
            ));
        }
        if let AccountView::Account(_) = view {
            rows.extend(self.remembered_sidekick_rows(view, &agent_id, &agent, &client));
        }
        if rows.len() == rows_before {
            let account = match view {
                AccountView::Shared => accounts.new_thread_account(),
                AccountView::Account(account) => account,
            };
            let session = panel.session(account).unwrap_or(&panel.external);
            let connection = session.connection.read(cx);
            let message = |text: String| {
                div()
                    .px_4()
                    .py_3()
                    .child(Label::new(text).color(Color::Muted))
                    .into_any_element()
            };
            rows.push(match (connection.status(), connection.logged_in()) {
                (_, Some(false)) => {
                    message(format!("Log in to {agent_name} to see its settings here."))
                }
                (ConnectionStatus::Connecting, _) => {
                    render_loading_row(format!("Loading {agent_name}'s settings…"))
                }
                _ => message(format!("{agent_name} doesn't offer any settings.")),
            });
            return render_section(TITLE, rows, cx);
        }
        render_section_with_note(TITLE, rows, note, cx)
    }

    /// "Use shared settings", first on an account's Defaults or Environment tab: on, with what
    /// Shared has; off, the account sets its own.
    pub(super) fn render_use_shared_account_row(
        &self,
        accounts: &AgentAccounts,
        account: Option<AccountId>,
        section: SharedAccountSection,
        summary: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(panel) = self.agent_panel() else {
            return div().into_any_element();
        };
        let follows = !accounts.sets_own(account, section);
        let description: SharedString = if follows {
            summary.into()
        } else {
            format!("{} sets its own.", account_entry(accounts, account).name).into()
        };
        let id = match section {
            SharedAccountSection::Defaults => "use-shared-defaults",
            SharedAccountSection::Environment => "use-shared-env",
        };
        let client = panel.client(cx);
        let agent_id = panel.agent_id.clone();
        let page = cx.weak_entity();
        render_row(
            "Use shared settings",
            description,
            div()
                .debug_selector(move || id.to_string())
                .child(
                    Switch::new(id, follows.into()).on_click(move |state, _, cx| {
                        let on = *state == ToggleState::Selected;
                        // Variables just typed are saved where they were typed for.
                        page.update(cx, |page, cx| page.flush_env(cx)).log_err();
                        client
                            .read(cx)
                            .use_shared_account_settings(&agent_id, account, section, on, cx);
                    }),
                )
                .into_any_element(),
            cx,
        )
    }
}

/// "Work sets its own.", for Shared's tab.
pub(super) fn accounts_own_note(
    accounts: &AgentAccounts,
    section: SharedAccountSection,
) -> Option<String> {
    let names: Vec<String> = accounts
        .listed()
        .into_iter()
        .filter(|&account| accounts.sets_own(account, section))
        .map(|account| account_entry(accounts, account).name.to_string())
        .collect();
    match names.len() {
        0 => None,
        1 => Some(format!("{} sets its own.", skills::join_with_and(names))),
        _ => Some(format!("{} set their own.", skills::join_with_and(names))),
    }
}

/// The values a config option's menu offers, `None` for a kind the Defaults tab doesn't show.
fn option_choices(
    option: &acp::SessionConfigOption,
) -> Option<Vec<(SharedString, acp::SessionConfigOptionValue)>> {
    match &option.kind {
        acp::SessionConfigKind::Select(select) => Some(
            select_choices(select)
                .into_iter()
                .map(|(name, value)| (name, acp::SessionConfigOptionValue::value_id(value)))
                .collect(),
        ),
        acp::SessionConfigKind::Boolean(_) => Some(vec![
            ("On".into(), acp::SessionConfigOptionValue::boolean(true)),
            ("Off".into(), acp::SessionConfigOptionValue::boolean(false)),
        ]),
        _ => None,
    }
}

/// `settings` with the options and modes the agent offers, where it knows none of its own:
/// those of the account for new threads, else of any listed account that knows some. Shared
/// has none of its own.
pub(super) fn with_offers(
    mut settings: AgentSettings,
    client: &ServerClient,
    agent_id: &AgentId,
    accounts: &AgentAccounts,
) -> AgentSettings {
    if !settings.known_config_options.is_empty() || settings.known_modes.is_some() {
        return settings;
    }
    let offering = std::iter::once(accounts.new_thread_account())
        .chain(accounts.listed())
        .map(|account| client.account_settings(agent_id, account))
        .find(|own| !own.known_config_options.is_empty() || own.known_modes.is_some());
    if let Some(offering) = offering {
        settings.known_config_options = offering.known_config_options;
        settings.known_modes = offering.known_modes;
    }
    settings
}

/// What the defaults are, as the menus name them: "Opus 5.5 · High · Default". Devin's
/// names strip their effort words, a pairing's naming both, as the menus do.
fn defaults_summary(
    agent_id: &AgentId,
    settings: &AgentSettings,
    grammar: agentz_protocol::models::ModelGrammar,
) -> String {
    let mut names: Vec<String> = settings
        .known_config_options
        .iter()
        .filter(|option| !crate::model_picker::is_hidden_option(Some(agent_id), option))
        .filter_map(|option| {
            let value = settings
                .default_config_options
                .get(&option.id.0.to_string())?;
            option_choices(option)?
                .into_iter()
                .find(|(_, choice)| choice == value)
                .map(|(name, choice)| {
                    let name = name.to_string();
                    match (grammar, choice) {
                        (
                            agentz_protocol::models::ModelGrammar::Devin,
                            acp::SessionConfigOptionValue::ValueId { value },
                        ) if option.category == Some(acp::SessionConfigOptionCategory::Model) => {
                            agentz_protocol::models::devin::pairing_names(&name)
                                .map(|(lead, sidekick)| format!("{lead} + {sidekick}"))
                                .unwrap_or_else(|| {
                                    agentz_protocol::models::devin::display_name(&value.0, &name)
                                })
                        }
                        _ => name,
                    }
                })
        })
        .collect();
    if let Some(mode) = &settings.default_mode
        && let Some(modes) = &settings.known_modes
        && let Some(mode) = modes.available_modes.iter().find(|known| known.id == *mode)
    {
        names.push(mode.name.clone());
    }
    if names.is_empty() {
        "Last used".to_string()
    } else {
        names.join(" · ")
    }
}

/// A select option's choices, flattening groups.
fn select_choices(
    select: &acp::SessionConfigSelect,
) -> Vec<(SharedString, acp::SessionConfigValueId)> {
    match &select.options {
        acp::SessionConfigSelectOptions::Ungrouped(options) => options
            .iter()
            .map(|option| (option.name.clone().into(), option.value.clone()))
            .collect(),
        acp::SessionConfigSelectOptions::Grouped(groups) => groups
            .iter()
            .flat_map(|group| &group.options)
            .map(|option| (option.name.clone().into(), option.value.clone()))
            .collect(),
        _ => Vec::new(),
    }
}
