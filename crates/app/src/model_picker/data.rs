//! The model picker's data: who can answer, which of their models the global favorites
//! resolve to, cross-agent fuzzy search matches, and the effort / footer settings.

use std::time::SystemTime;

use agentz_protocol::accounts::LimitWindow;
use agentz_protocol::models::FavoriteModel;

use agentz_protocol::accounts::AccountStatus;
use search_folding::fuzzy_match;

use crate::usage_limits::model_limits::{
    ModelRef, limits_model, pool_index, pools, tightest_for_model, window_model,
};

use super::*;

/// An agent, or one account of an agent with several, as a tab in the left rail.
#[derive(Clone, Debug)]
pub(crate) struct PickerTarget {
    pub agent_id: AgentId,
    pub account: Option<AccountId>,
    pub agent_name: SharedString,
    /// The account's name when the agent has several and the tab is its own.
    pub account_name: Option<SharedString>,
    /// The account's color, for the white-logo square a multi-account tab shows.
    pub color: Option<String>,
    /// How many threads this agent (or this account of one with several) is working in.
    pub working: usize,
    /// The target answering now, or next.
    pub is_current: bool,
    /// Whether it's the session this composer's thread runs now, whose options are live.
    pub has_session: bool,
    /// Whether it's one of several accounts shown separately.
    pub multi_account: bool,
    /// Whether a favorite saved without an account resolves here (the account new threads use).
    pub is_new_thread_account: bool,
}

impl PickerTarget {
    /// Full name for tooltips: the agent, or the agent and account.
    pub(crate) fn label(&self) -> SharedString {
        match &self.account_name {
            Some(account) => format!("{} · {}", self.agent_name, account).into(),
            None => self.agent_name.clone(),
        }
    }

    /// Short label when an agent has several accounts (only the account name, since the
    /// colored badge carries the logo).
    pub(crate) fn row_label(&self) -> SharedString {
        self.account_name
            .clone()
            .unwrap_or_else(|| self.agent_name.clone())
    }
}

/// A global favorite resolved to a target and one of the models it offers.
#[derive(Clone)]
pub(crate) struct FavoriteEntry {
    pub favorite: FavoriteModel,
    pub target: usize,
    pub value: acp::SessionConfigValueId,
    pub name: SharedString,
}

/// A cross-agent search result: which target owns it, the model, and matched character
/// positions inside `model.name`.
#[derive(Clone)]
pub(super) struct SearchMatch {
    pub target: usize,
    pub model: PickerModel,
    pub positions: Vec<usize>,
}

/// A setting in a target's Effort bar or bottom toolbar.
#[derive(Clone)]
pub(crate) struct Setting {
    pub id: acp::SessionConfigId,
    pub name: SharedString,
    pub description: Option<SharedString>,
    pub is_fast: bool,
    pub kind: SettingKind,
}

#[derive(Clone)]
pub(crate) enum SettingKind {
    /// Its choices, and the current one.
    Levels {
        levels: Vec<(acp::SessionConfigValueId, SharedString)>,
        current: acp::SessionConfigValueId,
    },
    /// On or off (Fast mode renders as `[Standard | Fast]`, others as toggle pills).
    Switch { is_on: bool },
}

impl Setting {
    fn new(option: &acp::SessionConfigOption) -> Option<Self> {
        let is_fast = is_fast_mode(option);
        let (name, kind) = match &option.kind {
            acp::SessionConfigKind::Select(select) => (
                option.name.clone().into(),
                SettingKind::Levels {
                    levels: select_choices(&select.options)
                        .into_iter()
                        .map(|(_, value, name)| (value, name))
                        .collect(),
                    current: select.current_value.clone(),
                },
            ),
            acp::SessionConfigKind::Boolean(boolean) => (
                if is_fast {
                    "Fast mode".into()
                } else {
                    option.name.clone().into()
                },
                SettingKind::Switch {
                    is_on: boolean.current_value,
                },
            ),
            _ => return None,
        };
        Some(Self {
            id: option.id.clone(),
            name,
            description: option.description.clone().map(SharedString::from),
            is_fast,
            kind,
        })
    }
}

/// Resolves the global favorites to the targets that offer them. `models` lists a target's
/// models, or `None` when they weren't read (no favorite can be on it).
pub(crate) fn resolve_favorite_entries<'a>(
    targets: &[PickerTarget],
    favorites: &[FavoriteModel],
    models: impl Fn(usize) -> Option<&'a [PickerModel]>,
) -> Vec<FavoriteEntry> {
    let mut entries = Vec::new();
    for favorite in favorites {
        let target = targets
            .iter()
            .enumerate()
            .filter(|(_, target)| target.agent_id == favorite.agent_id)
            .find(|(_, target)| {
                favorite
                    .account
                    .is_some_and(|account| Some(account) == target.account)
            })
            .or_else(|| {
                if favorite.account.is_some() {
                    None
                } else {
                    targets
                        .iter()
                        .enumerate()
                        .filter(|(_, target)| target.agent_id == favorite.agent_id)
                        .find(|(_, target)| !target.multi_account || target.is_new_thread_account)
                }
            })
            .map(|(index, _)| index);
        let Some(target) = target else {
            continue;
        };
        let Some(model) = models(target)
            .unwrap_or_default()
            .iter()
            .find(|model| model.value.0.as_ref() == favorite.model)
        else {
            continue;
        };
        entries.push(FavoriteEntry {
            favorite: favorite.clone(),
            target,
            value: model.value.clone(),
            name: model.name.clone(),
        });
    }
    entries
}

/// A pool's heading in a models list (`design/usage-panel`, topic 6 A): its name and its
/// windows' %.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PoolHeading {
    pub label: SharedString,
    pub windows: Vec<LimitWindow>,
}

/// Everything the picker shows for one target, read once from its options and the model
/// preferences it follows, so drawing the picker and moving its selection read nothing again.
#[derive(Default)]
pub(crate) struct TargetData {
    /// The id of the agent's model setting, which a picked model is sent as.
    pub model_option: Option<acp::SessionConfigId>,
    pub current_model: Option<acp::SessionConfigValueId>,
    pub current_model_name: Option<SharedString>,
    /// The models its tab lists, in the user's order.
    pub models: Vec<PickerModel>,
    /// The current model's row in `models`.
    pub current_model_index: Option<usize>,
    /// The Effort bar's setting, when the agent has a model setting and an effort.
    pub effort: Option<Setting>,
    /// The bottom toolbar's settings, Fast mode first.
    pub footer_settings: Vec<Setting>,
    /// The rail tab's %: the tightest window of the pool its current model spends
    /// (`design/usage-panel`, topic 7 A). `None` without a read, or logged out.
    pub usage: Option<LimitWindow>,
    /// With several pools, each one's heading; the models' groups are then their pools.
    pub pool_headings: Vec<PoolHeading>,
}

impl TargetData {
    /// Reads the target's session options: live for the thread's target, the account's last
    /// known ones otherwise, so an agent needn't start only to list its models.
    pub(crate) fn read(
        target: &PickerTarget,
        thread: &Entity<AgentThread>,
        client: &Entity<ServerClient>,
        cx: &App,
    ) -> Self {
        let start_options;
        let options: &[acp::SessionConfigOption] = if target.has_session {
            thread.read(cx).config_options()
        } else {
            start_options = session_start_options(
                &client
                    .read(cx)
                    .account_settings(&target.agent_id, target.account),
            );
            &start_options
        };
        let (model, effort) = model_and_effort(options);
        let select = model.and_then(|model| match &model.kind {
            acp::SessionConfigKind::Select(select) => Some(select),
            _ => None,
        });
        let mut models = select
            .map(|select| {
                picker_models(
                    &select.options,
                    &followed_preferences(client.read(cx), &target.agent_id, target.account, cx),
                    Some(&select.current_value),
                )
            })
            .unwrap_or_default();
        let current_model = select.map(|select| select.current_value.clone());
        let current_model_name = model.and_then(current_choice_name);
        let client_state = client.read(cx);
        let status = client_state
            .agent_accounts(&target.agent_id)
            .filter(|accounts| accounts.logged_in(target.account) != Some(false))
            .and_then(|accounts| accounts.status(target.account))
            .map(|read| &read.status);
        let now = SystemTime::now();
        let usage = status.and_then(|status| {
            let current = current_model.as_ref().map(|id| ModelRef {
                id: id.0.as_ref(),
                name: current_model_name.as_deref().unwrap_or_default(),
            });
            tightest_for_model(status, current, now)
        });
        let pool_headings = status
            .map(|status| sort_into_pools(&mut models, status))
            .unwrap_or_default();
        let current_model_index = current_model
            .as_ref()
            .and_then(|current| models.iter().position(|model| model.value == *current));
        let effort = model.and(effort).and_then(Setting::new).map(|mut setting| {
            setting.name = "Effort".into();
            setting
        });
        let mut footer_settings: Vec<Setting> = options
            .iter()
            .filter(|option| is_model_setting(option))
            .filter(|option| !is_hidden_option(Some(&target.agent_id), option))
            .filter_map(Setting::new)
            .collect();
        // Fast mode pill pair leads the toolbar.
        footer_settings.sort_by_key(|setting| !setting.is_fast);
        Self {
            model_option: model.map(|model| model.id.clone()),
            current_model_name,
            current_model,
            models,
            current_model_index,
            effort,
            footer_settings,
            usage,
            pool_headings,
        }
    }
}

/// Gives each model the window named for it (Fable's "Weekly · Fable"), and with several
/// pools groups the models under their pools, in the account's order, keeping the user's
/// order inside each. Returns the pools' headings.
fn sort_into_pools(models: &mut [PickerModel], status: &AccountStatus) -> Vec<PoolHeading> {
    let pools = pools(status);
    for model in models.iter_mut() {
        let model_ref = ModelRef {
            id: model.value.0.as_ref(),
            name: &model.name,
        };
        model.own_window = pools
            .iter()
            .flat_map(|pool| pool.windows)
            .find(|window| window_model(window).is_some() && limits_model(window, Some(model_ref)))
            .cloned();
    }
    if pools.len() < 2 {
        return Vec::new();
    }
    let headings: Vec<PoolHeading> = pools
        .iter()
        .map(|pool| PoolHeading {
            label: pool.label.unwrap_or_default().to_string().into(),
            windows: pool.windows.to_vec(),
        })
        .collect();
    let mut ranks = Vec::with_capacity(models.len());
    for model in models.iter_mut() {
        let index = pool_index(
            &pools,
            Some(ModelRef {
                id: model.value.0.as_ref(),
                name: &model.name,
            }),
        );
        model.group = headings.get(index).map(|heading| heading.label.clone());
        ranks.push(index);
    }
    let mut ranked: Vec<(usize, PickerModel)> =
        ranks.into_iter().zip(models.iter().cloned()).collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    for (slot, (_, model)) in models.iter_mut().zip(ranked) {
        *slot = model;
    }
    headings
}

/// How many direct rows a models list has before `index`'s model row, counting group headings.
pub(super) fn models_child_index(models: &[PickerModel], index: usize) -> usize {
    let mut child = 0;
    let mut heading: Option<Option<SharedString>> = None;
    for (model_index, model) in models.iter().enumerate() {
        let group = &model.group;
        if group.is_some() && heading.as_ref() != Some(group) {
            heading = Some(group.clone());
            child += 1;
        }
        if model_index == index {
            return child;
        }
        child += 1;
    }
    child
}

#[cfg(test)]
thread_local! {
    static REBUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times pickers on this test's thread read their data.
#[cfg(test)]
pub(crate) fn rebuilds_for_test() -> usize {
    REBUILDS.with(std::cell::Cell::get)
}

impl ModelPicker {
    /// Reads every target's data and resolves the favorites and search against it. Called
    /// when the picker opens and when what it's read from changes, never while drawing.
    pub(super) fn rebuild(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        REBUILDS.with(|rebuilds| rebuilds.set(rebuilds.get() + 1));
        self.thread_revision = self.thread.read(cx).config_revision();
        self.client_revision = self.client.read(cx).settings_revision();
        self.data = self
            .targets
            .iter()
            .map(|target| TargetData::read(target, &self.thread, &self.client, cx))
            .collect();
        let favorites = &AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .favorite_models;
        let data = &self.data;
        self.favorites = resolve_favorite_entries(&self.targets, favorites, |target| {
            data.get(target).map(|data| data.models.as_slice())
        });
        self.search_matches = self.search_all_models();
        cx.notify();
    }

    /// The target's data, or none for a target the picker doesn't have.
    pub(super) fn target_data(&self, target: usize) -> &TargetData {
        static NONE: std::sync::LazyLock<TargetData> =
            std::sync::LazyLock::new(TargetData::default);
        self.data.get(target).unwrap_or(&NONE)
    }

    /// The favorite exactly as it is saved for this target and model.
    pub(super) fn favorite_for(
        &self,
        target: usize,
        model: &acp::SessionConfigValueId,
    ) -> Option<&FavoriteModel> {
        self.favorites
            .iter()
            .find(|entry| entry.target == target && entry.value == *model)
            .map(|entry| &entry.favorite)
    }

    /// Stars or unstars a model in the global list, on the exact account of its target.
    pub(super) fn toggle_favorite(
        &mut self,
        target: usize,
        model: acp::SessionConfigValueId,
        cx: &mut Context<Self>,
    ) {
        let target_index = target;
        let Some(target) = self.targets.get(target_index).cloned() else {
            return;
        };
        let existing = self.favorite_for(target_index, &model).cloned();
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    if let Some(existing) = existing {
                        settings.set_favorite_model(
                            existing.agent_id,
                            existing.account,
                            existing.model,
                            false,
                        );
                    } else {
                        let account = target.multi_account.then_some(target.account).flatten();
                        settings.set_favorite_model(
                            target.agent_id,
                            account,
                            model.0.to_string(),
                            true,
                        );
                    }
                },
                cx,
            )
        });
    }

    pub(super) fn search_active(&self, cx: &App) -> bool {
        !self.search.read(cx).text().trim().is_empty()
    }

    /// The search's text changed: its matches are found again only when the query did.
    pub(super) fn search_changed(&mut self, cx: &App) {
        let query = search_folding::fold_search_text(self.search.read(cx).text().trim());
        if query != self.search_query {
            self.search_query = query;
            self.search_matches = self.search_all_models();
        }
    }

    /// Searches across every agent and account (`design/model-picker-3`, topic 5 A): fuzzy,
    /// accent-insensitive match against model name (or target name when model name alone
    /// doesn't match, so typing an agent or account name surfaces its models too).
    fn search_all_models(&self) -> Vec<SearchMatch> {
        let query = &self.search_query;
        if query.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        for (target_index, target) in self.targets.iter().enumerate() {
            let target_label = target.label();
            let target_matches = fuzzy_match(query, &target_label).is_some();
            for model in &self.target_data(target_index).models {
                if let Some(positions) = fuzzy_match(query, &model.name) {
                    results.push(SearchMatch {
                        target: target_index,
                        model: model.clone(),
                        positions,
                    });
                } else if target_matches
                    || fuzzy_match(query, &format!("{target_label} {}", model.name)).is_some()
                {
                    results.push(SearchMatch {
                        target: target_index,
                        model: model.clone(),
                        positions: Vec::new(),
                    });
                }
            }
        }
        results
    }
}
