//! The model picker's data: who can answer, which of their models the global favorites
//! resolve to, cross-agent fuzzy search matches, and the effort / footer settings.

use agentz_protocol::accounts::LimitWindow;
use agentz_protocol::models::FavoriteModel;

use search_folding::fuzzy_match;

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
    /// The window the usage setting picks for the tab's account.
    pub usage: Option<LimitWindow>,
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
pub(super) struct Setting {
    pub id: acp::SessionConfigId,
    pub name: SharedString,
    pub description: Option<SharedString>,
    pub is_fast: bool,
    pub kind: SettingKind,
}

#[derive(Clone)]
pub(super) enum SettingKind {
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

/// Resolves the global favorites to the targets that offer them.
pub(crate) fn resolve_favorite_entries(
    targets: &[PickerTarget],
    favorites: Vec<FavoriteModel>,
    mut models_for_target: impl FnMut(usize) -> Vec<PickerModel>,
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
        let Some(model) = models_for_target(target)
            .into_iter()
            .find(|model| model.value.0.as_ref() == favorite.model)
        else {
            continue;
        };
        entries.push(FavoriteEntry {
            favorite,
            target,
            value: model.value,
            name: model.name,
        });
    }
    entries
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

impl ModelPicker {
    /// The target's session options: live for the thread's target, the account's last known
    /// ones otherwise, so an agent needn't start only to list its models.
    pub(super) fn target_options(&self, target: usize, cx: &App) -> Vec<acp::SessionConfigOption> {
        let Some(target) = self.targets.get(target) else {
            return Vec::new();
        };
        if target.has_session {
            return self.thread.read(cx).config_options().to_vec();
        }
        session_start_options(
            &self
                .client
                .read(cx)
                .account_settings(&target.agent_id, target.account),
        )
    }

    pub(super) fn target_preferences(&self, target: usize, cx: &App) -> ModelPreferences {
        let Some(target) = self.targets.get(target) else {
            return ModelPreferences::default();
        };
        followed_preferences(self.client.read(cx), &target.agent_id, target.account, cx)
    }

    /// The model and effort settings, cloned so the menu can keep them while it reads others.
    pub(super) fn model_and_effort_for(
        &self,
        target: usize,
        cx: &App,
    ) -> Option<(acp::SessionConfigOption, Option<acp::SessionConfigOption>)> {
        let options = self.target_options(target, cx);
        let (model, effort) = model_and_effort(&options);
        model.map(|model| (model.clone(), effort.cloned()))
    }

    pub(super) fn models_for_target(&self, target: usize, cx: &App) -> Vec<PickerModel> {
        let Some((model, _)) = self.model_and_effort_for(target, cx) else {
            return Vec::new();
        };
        let acp::SessionConfigKind::Select(select) = &model.kind else {
            return Vec::new();
        };
        picker_models(
            &select.options,
            &self.target_preferences(target, cx),
            Some(&select.current_value),
        )
    }

    /// The current model's row in a target's tab.
    pub(super) fn current_model_index(&self, target: usize, cx: &App) -> Option<usize> {
        let (model, _) = self.model_and_effort_for(target, cx)?;
        let acp::SessionConfigKind::Select(select) = &model.kind else {
            return None;
        };
        self.models_for_target(target, cx)
            .iter()
            .position(|model| model.value == select.current_value)
    }

    /// The current model's display name for a target (shown in the Effort header).
    pub(super) fn current_model_name(&self, target: usize, cx: &App) -> Option<SharedString> {
        let (model, _) = self.model_and_effort_for(target, cx)?;
        current_choice_name(&model)
    }

    /// The global favorites that still resolve to a target offering their model, in order.
    pub(super) fn favorite_entries(&self, cx: &App) -> Vec<FavoriteEntry> {
        let favorites = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .favorite_models
            .clone();
        resolve_favorite_entries(&self.targets, favorites, |target| {
            self.models_for_target(target, cx)
        })
    }

    /// The favorite exactly as it is saved for this target and model.
    pub(super) fn favorite_for(
        &self,
        target: usize,
        model: &acp::SessionConfigValueId,
        cx: &App,
    ) -> Option<FavoriteModel> {
        self.favorite_entries(cx)
            .into_iter()
            .find(|entry| entry.target == target && entry.value == *model)
            .map(|entry| entry.favorite)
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
        let existing = self.favorite_for(target_index, &model, cx);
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

    /// Searches across every agent and account (`design/model-picker-3`, topic 5 A): fuzzy,
    /// accent-insensitive match against model name (or target name when model name alone
    /// doesn't match, so typing an agent or account name surfaces its models too).
    pub(super) fn search_all_models(&self, cx: &App) -> Vec<SearchMatch> {
        let query = search_folding::fold_search_text(self.search.read(cx).text().trim());
        if query.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        for (target_index, target) in self.targets.iter().enumerate() {
            let target_label = target.label();
            let target_matches = fuzzy_match(&query, &target_label).is_some();
            for model in self.models_for_target(target_index, cx) {
                if let Some(positions) = fuzzy_match(&query, &model.name) {
                    results.push(SearchMatch {
                        target: target_index,
                        model,
                        positions,
                    });
                } else if target_matches
                    || fuzzy_match(&query, &format!("{target_label} {}", model.name)).is_some()
                {
                    results.push(SearchMatch {
                        target: target_index,
                        model,
                        positions: Vec::new(),
                    });
                }
            }
        }
        results
    }

    /// The target's Effort setting, for the segmented pill bar (`design/model-picker-3`,
    /// topic 3 A).
    pub(super) fn effort_for(&self, target: usize, cx: &App) -> Option<Setting> {
        let (_, effort) = self.model_and_effort_for(target, cx)?;
        let mut setting = effort.and_then(|effort| Setting::new(&effort))?;
        setting.name = "Effort".into();
        Some(setting)
    }

    /// Non-effort model settings pinned in the bottom toolbar (`Standard | Fast`, `Ultracode`,
    /// …), Fast mode first when present (`design/model-picker-3`, topic 4 B).
    pub(super) fn footer_settings(&self, target: usize, cx: &App) -> Vec<Setting> {
        let agent_id = self
            .targets
            .get(target)
            .map(|target| target.agent_id.clone());
        let mut settings: Vec<Setting> = self
            .target_options(target, cx)
            .iter()
            .filter(|option| is_model_setting(option))
            .filter(|option| !is_hidden_option(agent_id.as_ref(), option))
            .filter_map(Setting::new)
            .collect();
        // Fast mode pill pair leads the toolbar.
        settings.sort_by_key(|setting| !setting.is_fast);
        settings
    }
}
