//! The model picker's data: who can answer, which of their models the global favorites
//! resolve to, what a search matches, and the settings an agent's menu ends with.

use agentz_protocol::accounts::LimitWindow;
use agentz_protocol::models::FavoriteModel;

use crate::search_text::fuzzy_match;

use super::*;

/// An agent, or one account of an agent with several, as a row of the first menu.
#[derive(Clone, Debug)]
pub(crate) struct PickerTarget {
    pub agent_id: AgentId,
    pub account: Option<AccountId>,
    pub agent_name: SharedString,
    /// The account's name when the agent has several and the row is its own.
    pub account_name: Option<SharedString>,
    /// The account's color, for the white-logo square a multi-account row shows.
    pub color: Option<String>,
    /// The window the usage setting picks for the row's account.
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
    /// Who a search result is on: the agent, or the agent and account.
    pub(crate) fn label(&self) -> SharedString {
        match &self.account_name {
            Some(account) => format!("{} · {}", self.agent_name, account).into(),
            None => self.agent_name.clone(),
        }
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

/// One model of any target matching the search.
#[derive(Clone)]
pub(super) struct SearchEntry {
    pub target: usize,
    pub model: PickerModel,
    pub positions: Vec<usize>,
}

/// A setting under an agent's models: its other model settings, then Manage Models….
#[derive(Clone)]
pub(super) struct Setting {
    pub id: acp::SessionConfigId,
    pub name: SharedString,
    pub description: Option<SharedString>,
    pub kind: SettingKind,
}

#[derive(Clone)]
pub(super) enum SettingKind {
    /// Its choices, and the current one.
    Levels {
        levels: Vec<(acp::SessionConfigValueId, SharedString)>,
        current: acp::SessionConfigValueId,
    },
    /// On or off, with a switch in the models menu.
    Switch { is_on: bool },
    /// Fast mode as the spec's Speed submenu: Standard, or ⚡ Fast.
    Speed { is_on: bool },
}

impl Setting {
    fn new(option: &acp::SessionConfigOption) -> Option<Self> {
        let kind = match &option.kind {
            acp::SessionConfigKind::Select(select) => SettingKind::Levels {
                levels: select_choices(&select.options)
                    .into_iter()
                    .map(|(_, value, name)| (value, name))
                    .collect(),
                current: select.current_value.clone(),
            },
            acp::SessionConfigKind::Boolean(boolean) if is_fast_mode(option) => {
                SettingKind::Speed {
                    is_on: boolean.current_value,
                }
            }
            acp::SessionConfigKind::Boolean(boolean) => SettingKind::Switch {
                is_on: boolean.current_value,
            },
            _ => return None,
        };
        Some(Self {
            id: option.id.clone(),
            name: option.name.clone().into(),
            description: option.description.clone().map(SharedString::from),
            kind,
        })
    }
}

/// One row of a setting's submenu.
#[derive(Clone)]
pub(super) struct SettingChoice {
    pub value: acp::SessionConfigOptionValue,
    pub name: SharedString,
    pub is_current: bool,
    pub is_fast: bool,
}

/// Resolves the global favorites to the targets that offer them. One saved without an account
/// (including one carried from before favorites were global) resolves to the account new
/// threads use.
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

/// How many direct rows a models menu has before `index`'s model row, counting its group
/// headings. Keyboard scrolling uses the scrollable element's child indexes, not model indexes.
pub(super) fn models_child_index(models: &[PickerModel], index: usize) -> usize {
    let mut child = 0;
    let mut heading: Option<Option<SharedString>> = None;
    for (model_index, model) in models.iter().enumerate() {
        if model.group.is_some() && heading.as_ref() != Some(&model.group) {
            heading = Some(model.group.clone());
            child += 1;
        }
        if model_index == index {
            return child;
        }
        child += 1;
    }
    child
}

/// How many direct rows the models and their headings take in a models menu.
pub(super) fn models_child_count(models: &[PickerModel]) -> usize {
    models_child_index(models, models.len().saturating_sub(1)) + usize::from(!models.is_empty())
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

    /// The current model's row in a target's menu.
    pub(super) fn current_model_index(&self, target: usize, cx: &App) -> Option<usize> {
        let (model, _) = self.model_and_effort_for(target, cx)?;
        let acp::SessionConfigKind::Select(select) = &model.kind else {
            return None;
        };
        self.models_for_target(target, cx)
            .iter()
            .position(|model| model.value == select.current_value)
    }

    /// The global favorites that still resolve to a target offering their model, in their
    /// order.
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

    /// The favorite exactly as it is saved for this target and model, so unstarring one that
    /// resolved through the default account removes the right row.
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
                        // An account belongs in a favorite only when the agent has several;
                        // another agent's one account may be replaced without losing the star.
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

    /// Every target's models matching the search, in the targets' order. The list is flat, as
    /// topic 4 A picked; each row carries its target's mark and name.
    pub(super) fn search_entries(&self, cx: &App) -> Vec<SearchEntry> {
        let query = crate::search_text::fold_search_text(self.search.read(cx).text().trim());
        if query.is_empty() {
            return Vec::new();
        }
        let mut entries = Vec::new();
        for target in 0..self.targets.len() {
            for model in self.models_for_target(target, cx) {
                if let Some(positions) = fuzzy_match(&query, &model.name) {
                    entries.push(SearchEntry {
                        target,
                        model,
                        positions,
                    });
                }
            }
        }
        entries
    }

    pub(super) fn search_active(&self, cx: &App) -> bool {
        !self.search.read(cx).text().trim().is_empty()
    }

    /// The rows ↑ and ↓ move through in the first menu.
    pub(super) fn rows(&self, cx: &App) -> Vec<PickerRow> {
        if self.search_active(cx) {
            return (0..self.search_entries(cx).len())
                .map(PickerRow::SearchResult)
                .collect();
        }
        (0..self.favorite_entries(cx).len())
            .map(PickerRow::Favorite)
            .chain((0..self.targets.len()).map(PickerRow::Target))
            .collect()
    }

    /// The effort setting as a submenu setting, when the target has one. ACP exposes one set
    /// of levels at a time; for a model not in use they are the target's current levels.
    pub(super) fn effort_for(&self, target: usize, cx: &App) -> Option<Setting> {
        let (_, effort) = self.model_and_effort_for(target, cx)?;
        effort.and_then(|effort| Setting::new(&effort))
    }

    /// The effort's levels and the current one's place among them.
    pub(super) fn open_levels(
        &self,
        cx: &App,
    ) -> Option<(Setting, Vec<acp::SessionConfigValueId>, usize)> {
        let open = self.levels.as_ref()?;
        let effort = self.effort_for(open.target, cx)?;
        let SettingKind::Levels { levels, current } = &effort.kind else {
            return None;
        };
        let values: Vec<_> = levels.iter().map(|(value, _)| value.clone()).collect();
        let current = values
            .iter()
            .position(|value| value == current)
            .unwrap_or_default();
        Some((effort, values, current))
    }

    pub(super) fn current_level_index(&self, target: usize, cx: &App) -> Option<usize> {
        let effort = self.effort_for(target, cx)?;
        let SettingKind::Levels { levels, current } = &effort.kind else {
            return None;
        };
        levels.iter().position(|(value, _)| value == current)
    }

    /// The other model settings of an agent's menu, in the agent's order.
    pub(super) fn target_settings(&self, target: usize, cx: &App) -> Vec<Setting> {
        let agent_id = self
            .targets
            .get(target)
            .map(|target| target.agent_id.clone());
        self.target_options(target, cx)
            .iter()
            .filter(|option| is_model_setting(option))
            .filter(|option| !is_hidden_option(agent_id.as_ref(), option))
            .filter_map(Setting::new)
            .collect()
    }

    pub(super) fn open_setting(&self, cx: &App) -> Option<Setting> {
        let open = self.setting.as_ref()?;
        self.target_settings(open.target, cx)
            .into_iter()
            .find(|setting| setting.id == open.id)
    }

    /// A setting submenu's rows. Speed is the spec's pair even though agents expose Fast mode
    /// as a switch.
    pub(super) fn open_setting_choices(&self, cx: &App) -> Option<Vec<SettingChoice>> {
        let setting = self.open_setting(cx)?;
        match &setting.kind {
            SettingKind::Levels { levels, current } => Some(
                levels
                    .iter()
                    .map(|(value, name)| SettingChoice {
                        value: acp::SessionConfigOptionValue::value_id(value.clone()),
                        name: name.clone(),
                        is_current: value == current,
                        is_fast: false,
                    })
                    .collect(),
            ),
            SettingKind::Speed { is_on } => Some(vec![
                SettingChoice {
                    value: acp::SessionConfigOptionValue::boolean(false),
                    name: "Standard".into(),
                    is_current: !is_on,
                    is_fast: false,
                },
                SettingChoice {
                    value: acp::SessionConfigOptionValue::boolean(true),
                    name: "Fast".into(),
                    is_current: *is_on,
                    is_fast: true,
                },
            ]),
            SettingKind::Switch { .. } => None,
        }
    }
}
