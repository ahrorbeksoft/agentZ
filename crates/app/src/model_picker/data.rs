//! The model picker's data: who can answer, which of their models the global favorites
//! resolve to, cross-agent fuzzy search matches, and the right column's effort, single
//! canonical Mode, Speed and model settings. Zero usage data lives in the picker.

use agentz_protocol::models::{FavoriteModel, ModelGrammar};
use search_folding::{SearchText as _, fuzzy_match};

use super::devin;
use super::*;

/// An agent, or one account of an agent with several, as a tab in the left rail.
#[derive(Clone, Debug, PartialEq)]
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
    /// Choices just picked for this target while its session starts or waits on a turn.
    pub pending_choices: ModelChoices,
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
    /// The model's `supportsImages` flag, for the row's no-images mark.
    pub takes_images: Option<bool>,
}

/// A cross-agent search result: which target owns it, the model, and matched character
/// positions inside `model.name`.
#[derive(Clone)]
pub(super) struct SearchMatch {
    pub target: usize,
    pub model: PickerModel,
    pub positions: Vec<usize>,
}

/// One choice in the picker's single canonical Mode flyout.
#[derive(Clone)]
pub(crate) struct ModeChoice {
    pub value: ModeChoiceValue,
    pub name: SharedString,
    pub description: Option<SharedString>,
}

/// Whether a Mode choice is sent as an ACP `mode` config option or a legacy `SessionModeId`.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum ModeChoiceValue {
    ConfigValue {
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigValueId,
    },
    Legacy(acp::SessionModeId),
}

/// The target's single canonical Mode setting (`design/model-picker-5`, topic 2 A).
#[derive(Clone)]
pub(crate) struct ModeSetting {
    pub current_name: SharedString,
    pub current: ModeChoiceValue,
    pub choices: Vec<ModeChoice>,
}

/// A setting in the right column (Effort, Speed, Ultracode, or another model setting).
#[derive(Clone)]
pub(crate) struct Setting {
    pub id: acp::SessionConfigId,
    pub name: SharedString,
    pub description: Option<SharedString>,
    pub is_fast: bool,
    pub kind: SettingKind,
}

/// A setting's choice: its value, its name and what the agent says of it.
pub(crate) type SettingLevel = (
    acp::SessionConfigValueId,
    SharedString,
    Option<SharedString>,
);

/// A select setting's choices, in the agent's order.
pub(crate) fn setting_levels(options: &acp::SessionConfigSelectOptions) -> Vec<SettingLevel> {
    choices(options)
        .map(|(_, choice)| {
            (
                choice.value.clone(),
                choice.name.clone().into(),
                choice.description.clone().map(SharedString::from),
            )
        })
        .collect()
}

#[derive(Clone)]
pub(crate) enum SettingKind {
    /// Its choices and the current one.
    Levels {
        levels: Vec<SettingLevel>,
        current: acp::SessionConfigValueId,
    },
    /// On or off (Fast mode renders as a `Speed / Standard ›` flyout row; others as inline
    /// switch rows).
    Switch { is_on: bool },
}

impl Setting {
    fn new(option: &acp::SessionConfigOption) -> Option<Self> {
        let is_fast = is_fast_mode(option);
        let (name, kind) = match &option.kind {
            acp::SessionConfigKind::Select(select) => (
                option.name.clone().into(),
                SettingKind::Levels {
                    levels: setting_levels(&select.options),
                    current: select.current_value.clone(),
                },
            ),
            acp::SessionConfigKind::Boolean(boolean) => (
                if is_fast {
                    "Speed".into()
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

/// Resolves the global favorites to the targets that offer them. `data` gives a target's
/// read, or `None` when it wasn't read (no favorite can be on it). A Devin target's
/// `favorite_models` — its original pair values — resolve before its folded `models`.
pub(crate) fn resolve_favorite_entries<'a>(
    targets: &[PickerTarget],
    favorites: &[FavoriteModel],
    data: impl Fn(usize) -> Option<&'a TargetData>,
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
        let Some(model) = data(target).and_then(|data| {
            data.favorite_models
                .iter()
                .chain(data.models.iter())
                .find(|model| model.value.0.as_ref() == favorite.model)
        }) else {
            continue;
        };
        entries.push(FavoriteEntry {
            favorite: favorite.clone(),
            target,
            value: model.value.clone(),
            name: model.name.clone(),
            takes_images: model.takes_images,
        });
    }
    entries
}

/// Everything the picker shows for one target, read once from its options, modes and model
/// preferences, so drawing the picker and moving its selection read nothing again.
#[derive(Default)]
pub(crate) struct TargetData {
    /// The id of the agent's model setting, which a picked model is sent as.
    pub model_option: Option<acp::SessionConfigId>,
    pub current_model: Option<acp::SessionConfigValueId>,
    pub current_model_name: Option<SharedString>,
    /// The models its tab lists, in the user's order.
    pub models: Vec<PickerModel>,
    /// A Devin target's original pair values for favorites ("Lead + Sidekick" display).
    pub favorite_models: Vec<PickerModel>,
    /// The current pairing's sidekick flyout, when the current model is a fusion pair.
    pub sidekick: Option<devin::SidekickSetting>,
    /// The current model's row in `models`.
    pub current_model_index: Option<usize>,
    /// The right column's Thinking/Effort radio setting, when the model offers effort levels.
    pub effort: Option<Setting>,
    /// The single canonical Mode setting (modern `mode` config option, or legacy `modes`).
    pub mode: Option<ModeSetting>,
    /// Right-column settings under Mode (Speed first, then Ultracode and other model settings).
    pub extra_settings: Vec<Setting>,
}

impl TargetData {
    /// Reads the target's session options and modes: live for the thread's target, the
    /// account's last known ones otherwise, so an agent needn't start only to list its models.
    pub(crate) fn read(
        target: &PickerTarget,
        thread: &Entity<AgentThread>,
        client: &Entity<ServerClient>,
        cx: &App,
    ) -> Self {
        // While the session starts, its options aren't in yet: the account's, from its last
        // session, show until they are, with nothing shown loading. A live Devin session
        // still reads the account's settings — its remembered sidekicks and pairing default
        // fold the picker — while its modes stay live.
        let live = target.has_session && !thread.read(cx).config_options().is_empty();
        // A session still being set to the thread's choices has the agent's own meanwhile.
        let opening = thread
            .read(cx)
            .opening_choices()
            .filter(|_| target.has_session);
        let grammar = devin::model_grammar(client.read(cx), &target.agent_id, cx);
        let start_options;
        let account_settings =
            (!live || opening.is_some() || grammar == ModelGrammar::Devin).then(|| {
                client
                    .read(cx)
                    .account_settings(&target.agent_id, target.account)
            });
        let options: &[acp::SessionConfigOption] =
            if live && let Some((choices, settings)) = opening.zip(account_settings.as_ref()) {
                start_options =
                    opening_options(thread.read(cx).config_options().to_vec(), choices, settings);
                &start_options
            } else if live {
                thread.read(cx).config_options()
            } else {
                start_options = account_settings
                    .as_ref()
                    .map(|settings| {
                        session_start_options_with_overrides(settings, &target.pending_choices)
                    })
                    .unwrap_or_default();
                &start_options
            };
        let (model, effort) = model_and_effort(options);
        let select = model.and_then(|model| match &model.kind {
            acp::SessionConfigKind::Select(select) => Some(select),
            _ => None,
        });
        let preferences = followed_preferences(client.read(cx), &target.agent_id, target.account);
        let mut favorite_models = Vec::new();
        let mut sidekick = None;
        let mut devin_name = None;
        let mut models = select
            .map(|select| {
                if grammar == ModelGrammar::Devin {
                    let folded = devin::fold(
                        &select.options,
                        &preferences,
                        Some(&select.current_value),
                        model.map(|option| &option.id),
                        account_settings.as_ref(),
                    );
                    favorite_models = folded.favorite_models;
                    sidekick = folded.sidekick;
                    devin_name = folded.current_model_name;
                    folded.models
                } else {
                    picker_models(
                        &select.options,
                        &preferences,
                        target.is_current.then_some(&select.current_value),
                    )
                }
            })
            .unwrap_or_default();
        // Hidden models stay listed only while they are the composer's active model, never on
        // another agent's tab where they aren't in use.
        if !target.is_current {
            models.retain(|model| !model.is_hidden);
        }
        let current_model = select.map(|select| select.current_value.clone());
        let current_model_name = devin_name.or_else(|| model.and_then(current_choice_name));
        let current_model_index = current_model
            .as_ref()
            .and_then(|current| models.iter().position(|model| model.value == *current));
        let effort = model.and(effort).and_then(Setting::new);
        let mode = read_mode_setting(
            options,
            if live {
                thread.read(cx).modes()
            } else {
                account_settings
                    .as_ref()
                    .and_then(|settings| settings.known_modes.as_ref())
            },
            account_settings.as_ref(),
            target
                .pending_choices
                .iter()
                .find_map(|(_, value)| match value {
                    projects::ConfigValue::SessionMode { mode } if !live => {
                        Some(acp::SessionModeId::new(mode.clone()))
                    }
                    _ => None,
                }),
        );
        let mut extra_settings: Vec<Setting> = options
            .iter()
            .filter(|option| is_model_setting(option))
            .filter(|option| !is_hidden_option(Some(&target.agent_id), option))
            .filter_map(Setting::new)
            .collect();
        // Speed row leads the extra settings right below Mode.
        extra_settings.sort_by_key(|setting| !setting.is_fast);
        Self {
            model_option: model.map(|model| model.id.clone()),
            current_model_name,
            current_model,
            models,
            favorite_models,
            sidekick,
            current_model_index,
            effort,
            mode,
            extra_settings,
        }
    }
}

/// Resolves the target's single canonical Mode setting: modern ACP `mode` config option first,
/// else legacy `SessionModeState` when it offers more than one mode.
fn read_mode_setting(
    options: &[acp::SessionConfigOption],
    legacy_modes: Option<&acp::SessionModeState>,
    account_settings: Option<&AgentSettings>,
    picked: Option<acp::SessionModeId>,
) -> Option<ModeSetting> {
    if let Some(option) = options.iter().find(|option| {
        option.category == Some(acp::SessionConfigOptionCategory::Mode)
            && matches!(option.kind, acp::SessionConfigKind::Select(_))
    }) && let acp::SessionConfigKind::Select(select) = &option.kind
    {
        let choices: Vec<ModeChoice> = setting_levels(&select.options)
            .into_iter()
            .map(|(value, name, description)| ModeChoice {
                value: ModeChoiceValue::ConfigValue {
                    config_id: option.id.clone(),
                    value,
                },
                name,
                description,
            })
            .collect();
        if !choices.is_empty() {
            let current = ModeChoiceValue::ConfigValue {
                config_id: option.id.clone(),
                value: select.current_value.clone(),
            };
            let current_name = choices
                .iter()
                .find(|choice| choice.value == current)
                .map(|choice| choice.name.clone())
                .unwrap_or_else(|| select.current_value.0.to_string().into());
            return Some(ModeSetting {
                current_name,
                current,
                choices,
            });
        }
    }

    let modes = legacy_modes.filter(|modes| modes.available_modes.len() > 1)?;
    let preferred = picked
        .as_ref()
        .or_else(|| {
            let settings = account_settings?;
            settings
                .default_mode
                .as_ref()
                .or(settings.last_mode.as_ref())
        })
        .filter(|mode| {
            modes
                .available_modes
                .iter()
                .any(|available| available.id == **mode)
        });
    let current_id = preferred.unwrap_or(&modes.current_mode_id).clone();
    let choices: Vec<ModeChoice> = modes
        .available_modes
        .iter()
        .map(|mode| ModeChoice {
            value: ModeChoiceValue::Legacy(mode.id.clone()),
            name: mode.name.clone().into(),
            description: mode.description.clone().map(SharedString::from),
        })
        .collect();
    let current = ModeChoiceValue::Legacy(current_id.clone());
    let current_name = choices
        .iter()
        .find(|choice| choice.value == current)
        .map(|choice| choice.name.clone())
        .unwrap_or_else(|| current_id.0.to_string().into());
    Some(ModeSetting {
        current_name,
        current,
        choices,
    })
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
        // Only the composer's own agent's tab has a model in use to follow.
        let open_target = match self.active_tab {
            PickerTab::Target(target) => Some(target),
            PickerTab::Favorites => None,
        }
        .filter(|target| {
            self.targets
                .get(*target)
                .is_some_and(|target| target.is_current)
        });
        let current_before =
            open_target.and_then(|target| self.target_data(target).current_model.clone());
        self.data = self
            .targets
            .iter()
            .map(|target| {
                let target = self.picks.over(target);
                TargetData::read(&target, &self.thread, &self.client, cx)
            })
            .collect();
        // The open tab's model changed (a pick landed): the highlight moves to it with the ✓,
        // unless search is active (whose `selected_index` indexes `search_matches`).
        if !self.search_active(cx)
            && let Some(target) = open_target
            && self.target_data(target).current_model != current_before
        {
            self.selected_index = self.target_data(target).current_model_index;
        }
        let favorites = &AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .favorite_models;
        let data = &self.data;
        self.favorites =
            resolve_favorite_entries(&self.targets, favorites, |target| data.get(target));
        self.search_matches = self.search_all_models();
        let count = self.list_len(cx);
        self.selected_index = self
            .selected_index
            .filter(|_| count > 0)
            .map(|index| index.min(count - 1));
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
    pub(super) fn search_changed(&mut self, cx: &App) -> bool {
        let query = search_folding::fold_search_text(self.search.read(cx).text().trim());
        if query != self.search_query {
            self.search_query = query;
            self.search_matches = self.search_all_models();
            true
        } else {
            false
        }
    }

    /// Searches across every agent and account: fuzzy, accent-insensitive matches of model
    /// names first, then models found only through their agent, account, group or sidekick
    /// suffix. Agent and group words are prefixes of whole words, so "son" doesn't match
    /// "Fusion", while "fusion swe" still finds a lead's row.
    fn search_all_models(&self) -> Vec<SearchMatch> {
        let query = &self.search_query;
        if query.is_empty() {
            return Vec::new();
        }
        let mut name_results = Vec::new();
        let mut other_results = Vec::new();
        for (target_index, target) in self.targets.iter().enumerate() {
            let target_label = target.label();
            for model in &self.target_data(target_index).models {
                let full_name = model.full_name();
                match model_match(
                    query,
                    &target_label,
                    model.group.as_deref(),
                    &model.name,
                    &full_name,
                ) {
                    Some(ModelMatch::Name(positions)) => name_results.push(SearchMatch {
                        target: target_index,
                        model: model.clone(),
                        positions,
                    }),
                    Some(ModelMatch::Other) => other_results.push(SearchMatch {
                        target: target_index,
                        model: model.clone(),
                        positions: Vec::new(),
                    }),
                    None => {}
                }
            }
        }
        name_results.extend(other_results);
        name_results
    }
}

/// How a model matches the search: by its own name (with the matched positions), or only
/// through its agent, group or sidekick suffix.
#[derive(Debug, PartialEq)]
enum ModelMatch {
    Name(Vec<usize>),
    Other,
}

/// Whether a model matches the folded query. The first words of the query can name its agent
/// or group only as prefixes of whole words there; the rest must fuzzy-match the model's full
/// name, suffix included. This keeps agent names from fuzzy-matching letters inside them.
fn model_match(
    query: &str,
    target_label: &str,
    group: Option<&str>,
    name: &str,
    full_name: &str,
) -> Option<ModelMatch> {
    if let Some(positions) = fuzzy_match(query, name) {
        return Some(ModelMatch::Name(positions));
    }
    let words: Vec<&str> = query.split_whitespace().collect();
    let label_words: Vec<&str> = target_label
        .split_whitespace()
        .chain(group.into_iter().flat_map(str::split_whitespace))
        .collect();
    for prefix_count in 0..=words.len() {
        let (agent_words, model_words) = words.split_at(prefix_count);
        if !agent_words.iter().all(|query_word| {
            label_words
                .iter()
                .any(|label_word| label_word.search_starts_with(query_word))
        }) {
            continue;
        }
        let model_query = model_words.join(" ");
        if fuzzy_match(&model_query, full_name).is_some() {
            return Some(ModelMatch::Other);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_and_group_words_are_prefixes_not_fuzzy_letters() {
        let full_name = "Claude Opus 5.5 + SWE-2 Medium";
        assert_eq!(
            model_match(
                "son",
                "Fusion Mock",
                Some("Fusion"),
                "Claude Opus 5.5",
                full_name,
            ),
            None
        );
        assert!(matches!(
            model_match(
                "son",
                "Fusion Mock",
                Some("Fusion"),
                "Claude Sonnet 5.5",
                "Claude Sonnet 5.5 + SWE-2 Medium",
            ),
            Some(ModelMatch::Name(_))
        ));
        assert_eq!(
            model_match(
                "usion",
                "Fusion Mock",
                Some("Fusion"),
                "Claude Opus 5.5",
                full_name,
            ),
            None
        );
    }

    #[test]
    fn agent_and_group_prefixes_find_their_models() {
        let full_name = "Claude Opus 5.5 + SWE-2 Medium";
        for query in ["fus", "fusion swe", "mock opus"] {
            assert_eq!(
                model_match(
                    query,
                    "Fusion Mock",
                    Some("Fusion"),
                    "Claude Opus 5.5",
                    full_name,
                ),
                Some(ModelMatch::Other),
                "{query}"
            );
        }
        assert_eq!(
            model_match(
                "older",
                "Fusion Mock",
                Some("Older"),
                "Claude Opus 4.6",
                "Claude Opus 4.6",
            ),
            Some(ModelMatch::Other)
        );
    }
}
