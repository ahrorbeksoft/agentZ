//! Every agent's models in one fixed-size 3-column popover (`design/model-picker-5`), 496 × 316
//! at the default text size and in rems, so it scales with the text (`design/model-picker-6`):
//! - Left 40 px icon rail: Favorites star + every agent/account with colored square tiles for
//!   multi-account agents, right-edge accent active bar, and quiet ⚙ Manage Models at bottom.
//! - Middle column: cross-agent search over a hairline and scrollable models (zero usage).
//! - Right 176 px docked column: Thinking/Effort vertical radio levels (or quiet "No effort
//!   levels"), hairline, single canonical Mode row opening a side flyout, Speed row, and inline
//!   switches (such as Ultracode), all on one 28 px line each.
//!
//! `data` resolves targets, favorites, cross-agent search, effort, mode and settings once, into
//! a cache rebuilt only when the thread's options/modes, accounts or app settings change;
//! `render` draws the 3-column card and side flyout from it.

mod data;
pub(crate) mod devin;
mod reads;
mod render;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::{AccountId, AgentAccounts};
use agentz_protocol::agents::{AgentId, AgentSettings, select_offers};
use agentz_protocol::models::{self, FavoriteModel, ModelPreferences};
use gpui::{
    App, Bounds, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    KeyContext, MouseDownEvent, Pixels, ScrollHandle, Subscription, Window,
};
use projects::ConfigValue;
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;

use crate::app_settings::AppSettingsStore;
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;

#[cfg(test)]
pub(crate) use data::rebuilds_for_test;
pub(crate) use data::{
    FavoriteEntry, ModeChoiceValue, ModeSetting, PickerTarget, Setting, SettingKind, TargetData,
    resolve_favorite_entries,
};
#[cfg(test)]
pub(crate) use render::renders_for_test;

const KEY_CONTEXT: &str = "ModelPicker";

pub fn init(cx: &mut App) {
    // `menu` is the context a TextInput gives its owner's menu keys at the input's own depth.
    // Without it the input's ←/→ would outrank tab stepping when search is empty.
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(text_input::MENU_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(text_input::MENU_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("right", menu::SelectChild, Some(text_input::MENU_CONTEXT)),
        KeyBinding::new("left", menu::SelectParent, Some(text_input::MENU_CONTEXT)),
    ]);
}

/// The agent's model and effort settings, when it has them as choices.
pub(crate) fn model_and_effort(
    options: &[acp::SessionConfigOption],
) -> (
    Option<&acp::SessionConfigOption>,
    Option<&acp::SessionConfigOption>,
) {
    let select = |category: acp::SessionConfigOptionCategory| {
        options.iter().find(|option| {
            option.category.as_ref() == Some(&category)
                && matches!(option.kind, acp::SessionConfigKind::Select(_))
        })
    };
    (
        select(acp::SessionConfigOptionCategory::Model),
        select(acp::SessionConfigOptionCategory::ThoughtLevel),
    )
}

/// Whether a setting goes with the model, in its menu: ACP's `model_config` and `speed`
/// categories, and every switch, whatever its category (`design/model-picker-5`, 2 A: Speed
/// and switches such as Ultracode are in the picker's right column, never beside it).
pub(crate) fn is_model_setting(option: &acp::SessionConfigOption) -> bool {
    match option.kind {
        acp::SessionConfigKind::Boolean(_) => true,
        acp::SessionConfigKind::Select(_) => matches!(
            option.category,
            Some(
                acp::SessionConfigOptionCategory::ModelConfig
                    | acp::SessionConfigOptionCategory::Speed
            )
        ),
        _ => false,
    }
}

/// Whether a setting is Fast mode, which Claude Agent and Codex name so.
pub(crate) fn is_fast_mode(option: &acp::SessionConfigOption) -> bool {
    if !matches!(option.kind, acp::SessionConfigKind::Boolean(_)) {
        return false;
    }
    match option.category {
        Some(acp::SessionConfigOptionCategory::Speed) => true,
        Some(acp::SessionConfigOptionCategory::ModelConfig) => {
            option.name.to_lowercase().starts_with("fast")
        }
        _ => false,
    }
}

/// Whether an agent's setting is left out of the composer and its defaults. Claude Agent's
/// Agent setting picks a persona for the main thread, and its adapter offers Claude Code's
/// own `web-fetch` agent there, which Claude Code then refuses; the user asked for it hidden.
pub(crate) fn is_hidden_option(
    agent_id: Option<&AgentId>,
    option: &acp::SessionConfigOption,
) -> bool {
    agent_id.is_some_and(|agent_id| agent_id.0 == "claude-acp") && &*option.id.0 == "agent"
}

/// A select setting's choices, each with the group it's in, if any.
pub(crate) fn select_choices(
    options: &acp::SessionConfigSelectOptions,
) -> Vec<(
    Option<SharedString>,
    acp::SessionConfigValueId,
    SharedString,
)> {
    select_choices_with_descriptions(options)
        .into_iter()
        .map(|(group, value, name, _)| (group, value, name))
        .collect()
}

/// A select setting's choices with their optional descriptions.
pub(crate) fn select_choices_with_descriptions(
    options: &acp::SessionConfigSelectOptions,
) -> Vec<(
    Option<SharedString>,
    acp::SessionConfigValueId,
    SharedString,
    Option<SharedString>,
)> {
    match options {
        acp::SessionConfigSelectOptions::Ungrouped(options) => options
            .iter()
            .map(|choice| {
                (
                    None,
                    choice.value.clone(),
                    choice.name.clone().into(),
                    choice.description.clone().map(SharedString::from),
                )
            })
            .collect(),
        acp::SessionConfigSelectOptions::Grouped(groups) => groups
            .iter()
            .flat_map(|group| {
                let group_name: SharedString = group.name.clone().into();
                group.options.iter().map(move |choice| {
                    (
                        Some(group_name.clone()),
                        choice.value.clone(),
                        choice.name.clone().into(),
                        choice.description.clone().map(SharedString::from),
                    )
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// A select setting's choices borrowed, each with its `_meta`, for folds that read more
/// than the name (Devin's image flag).
pub(crate) fn raw_choices(
    options: &acp::SessionConfigSelectOptions,
) -> Vec<(
    Option<SharedString>,
    &acp::SessionConfigValueId,
    &str,
    Option<&acp::Meta>,
)> {
    match options {
        acp::SessionConfigSelectOptions::Ungrouped(options) => options
            .iter()
            .map(|choice| {
                (
                    None,
                    &choice.value,
                    choice.name.as_str(),
                    choice.meta.as_ref(),
                )
            })
            .collect(),
        acp::SessionConfigSelectOptions::Grouped(groups) => groups
            .iter()
            .flat_map(|group| {
                let group_name: SharedString = group.name.clone().into();
                group.options.iter().map(move |choice| {
                    (
                        Some(group_name.clone()),
                        &choice.value,
                        choice.name.as_str(),
                        choice.meta.as_ref(),
                    )
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The name of a select setting's current choice.
pub(crate) fn current_choice_name(option: &acp::SessionConfigOption) -> Option<SharedString> {
    let acp::SessionConfigKind::Select(select) = &option.kind else {
        return None;
    };
    Some(
        raw_choices(&select.options)
            .into_iter()
            .find(|(_, value, _, _)| **value == select.current_value)
            .map_or_else(
                || select.current_value.0.to_string().into(),
                |(_, _, name, _)| name.into(),
            ),
    )
}

/// The model preferences the account's pickers follow: its own while it keeps them, else
/// Shared's.
pub(crate) fn followed_preferences(
    client: &ServerClient,
    agent_id: &AgentId,
    account: Option<AccountId>,
    _cx: &App,
) -> ModelPreferences {
    // Borrowed: this runs for every target each time the picker's data is read, and the
    // agent's accounts hold every account's settings.
    let no_accounts = AgentAccounts::default();
    models::followed(
        client.agent_accounts(agent_id).unwrap_or(&no_accounts),
        client.own_model_preferences(agent_id, account),
        client.model_preferences().get(agent_id),
    )
    .cloned()
    .unwrap_or_default()
}

/// Whether the session's setting `id` is `value` already.
pub(crate) fn has_value(
    options: &[acp::SessionConfigOption],
    id: &acp::SessionConfigId,
    value: &acp::SessionConfigOptionValue,
) -> bool {
    options
        .iter()
        .find(|option| option.id == *id)
        .is_some_and(|option| match (&option.kind, value) {
            (
                acp::SessionConfigKind::Select(select),
                acp::SessionConfigOptionValue::ValueId { value },
            ) => select.current_value == *value,
            (
                acp::SessionConfigKind::Boolean(boolean),
                acp::SessionConfigOptionValue::Boolean { value },
            ) => boolean.current_value == *value,
            _ => false,
        })
}

/// A model the picker lists.
#[derive(Clone)]
pub(crate) struct PickerModel {
    /// The agent's group for it, if it groups its models.
    pub group: Option<SharedString>,
    pub value: acp::SessionConfigValueId,
    pub name: SharedString,
    /// A muted suffix after the name: a fusion lead's chosen sidekick ("+ SWE-2 High").
    pub suffix: Option<SharedString>,
    /// Whether the model takes images (`_meta`'s flag); `None` when the agent says nothing.
    pub takes_images: Option<bool>,
    /// Hidden from the pickers, and listed only because it's the one in use.
    pub is_hidden: bool,
}

impl PickerModel {
    /// The row's name with its suffix: "Claude Opus 5.5 + SWE-2 Medium", or the name alone.
    pub(crate) fn full_name(&self) -> SharedString {
        match &self.suffix {
            Some(suffix) => format!("{} {suffix}", self.name).into(),
            None => self.name.clone(),
        }
    }
}

/// The models a target's tab lists, in the user's order inside the agent's groups. Hidden
/// models are left out except `keep` (the one in use).
pub(crate) fn picker_models(
    options: &acp::SessionConfigSelectOptions,
    preferences: &ModelPreferences,
    keep: Option<&acp::SessionConfigValueId>,
) -> Vec<PickerModel> {
    let mut group_ranks: HashMap<Option<SharedString>, usize> = HashMap::new();
    let mut models: Vec<PickerModel> = raw_choices(options)
        .into_iter()
        .filter_map(|(group, value, name, meta)| {
            let ranks = group_ranks.len();
            group_ranks.entry(group.clone()).or_insert(ranks);
            let is_hidden = !preferences.is_shown(&value.0);
            (!is_hidden || keep == Some(value)).then(|| PickerModel {
                group,
                value: value.clone(),
                name: name.into(),
                suffix: None,
                takes_images: devin::takes_images(meta),
                is_hidden,
            })
        })
        .collect();
    preferences.sort(&mut models, |model| model.value.0.as_ref());
    models.sort_by_key(|model| group_ranks.get(&model.group).copied().unwrap_or_default());
    models
}

/// The options an account's next session starts from, shown for a target whose session
/// doesn't exist yet: what it last offered, with its last picks and Settings' defaults over
/// them.
pub(crate) fn session_start_options(settings: &AgentSettings) -> Vec<acp::SessionConfigOption> {
    session_start_options_with_overrides(settings, &[])
}

/// [`session_start_options`], with explicit pending picks (e.g. a model just chosen for a
/// draft, agent switch, or mid-turn `next_agent`) layered on top before per-model efforts
/// resolve, so the chip and picker reflect the picked model immediately while the session
/// starts.
pub(crate) fn session_start_options_with_overrides(
    settings: &AgentSettings,
    overrides: &[(String, ConfigValue)],
) -> Vec<acp::SessionConfigOption> {
    let mut options = settings.known_config_options.clone();
    let apply_picks = |options: &mut [acp::SessionConfigOption]| {
        for option in options {
            for choices in [
                &settings.last_config_options,
                &settings.default_config_options,
            ] {
                if let Some(value) = choices.get(option.id.0.as_ref()) {
                    set_config_value(option, value);
                }
            }
            for (config_id, value) in overrides {
                if option.id.0.as_ref() == config_id
                    && let Some(value) = config_option_value(value)
                {
                    set_config_value(option, &value);
                }
            }
        }
    };
    apply_picks(&mut options);
    // The efforts were the ones the last session's model offered: the model it starts on
    // may offer others (Devin's SWE-2 takes Medium to Max, its Gemini leads Low to XHigh),
    // so they're that model's own once a session has shown them, and the picks again.
    if offer_model_efforts(&mut options, settings) {
        apply_picks(&mut options);
    }
    options
}

/// What a session is being set to as it opens (`choices`) over `options`: the agent's own
/// from that session, or what its account last offered while there are none yet. The model's
/// own efforts come with it, as the ones a session opens with are its default model's.
pub(crate) fn opening_options(
    mut options: Vec<acp::SessionConfigOption>,
    choices: &agentz_protocol::thread::SessionDefaults,
    settings: &AgentSettings,
) -> Vec<acp::SessionConfigOption> {
    let set = |options: &mut [acp::SessionConfigOption]| {
        for (config_id, value) in &choices.config_options {
            if let Some(option) = options.iter_mut().find(|option| option.id == *config_id) {
                set_config_value(option, value);
            }
        }
    };
    set(&mut options);
    if offer_model_efforts(&mut options, settings) {
        set(&mut options);
    }
    options
}

/// Puts the efforts the current model was seen offering (`AgentSettings::model_efforts`)
/// in the effort setting, its current effort kept when offered, else the one the model's
/// value starts on, else the first. False when they aren't known or already there.
fn offer_model_efforts(options: &mut [acp::SessionConfigOption], settings: &AgentSettings) -> bool {
    let (model, effort) = model_and_effort(options);
    let (Some(model), Some(effort)) = (model, effort) else {
        return false;
    };
    let acp::SessionConfigKind::Select(model_select) = &model.kind else {
        return false;
    };
    let model_value = model_select.current_value.0.to_string();
    let effort_id = effort.id.clone();
    let Some(efforts) = settings.model_efforts.get(&model_value) else {
        return false;
    };
    let Some(acp::SessionConfigKind::Select(select)) = options
        .iter_mut()
        .find(|option| option.id == effort_id)
        .map(|option| &mut option.kind)
    else {
        return false;
    };
    let offered: Vec<_> = select_choices(&select.options)
        .into_iter()
        .map(|(_, value, name)| (value.0.to_string(), name.to_string()))
        .collect();
    if offered == *efforts || efforts.is_empty() {
        return false;
    }
    select.options = acp::SessionConfigSelectOptions::Ungrouped(
        efforts
            .iter()
            .map(|(value, name)| acp::SessionConfigSelectOption::new(value.clone(), name.clone()))
            .collect(),
    );
    if !select_offers(select, &select.current_value) {
        let starts_at = efforts
            .iter()
            .find(|(value, _)| model_value.ends_with(&format!("-{value}")));
        if let Some((value, _)) = starts_at.or(efforts.first()) {
            select.current_value = acp::SessionConfigValueId::new(value.clone());
        }
    }
    true
}

fn set_config_value(option: &mut acp::SessionConfigOption, value: &acp::SessionConfigOptionValue) {
    match (&mut option.kind, value) {
        (
            acp::SessionConfigKind::Select(select),
            acp::SessionConfigOptionValue::ValueId { value },
        ) if select_offers(select, value) => select.current_value = value.clone(),
        (
            acp::SessionConfigKind::Boolean(boolean),
            acp::SessionConfigOptionValue::Boolean { value },
        ) => boolean.current_value = *value,
        _ => {}
    }
}

/// What picking a model carries to the thread's next session.
pub(crate) type ModelChoices = projects::ConfigValueChoices;

/// A pick as ACP's value for its setting; `None` for a session mode, which is no setting.
pub(crate) fn config_option_value(value: &ConfigValue) -> Option<acp::SessionConfigOptionValue> {
    match value {
        ConfigValue::Switch(is_on) => Some(acp::SessionConfigOptionValue::boolean(*is_on)),
        ConfigValue::Value(value) => Some(acp::SessionConfigOptionValue::value_id(value.clone())),
        ConfigValue::SessionMode { .. } => None,
    }
}

/// An ACP value as what a pick carries; `None` for a kind of value agentZ doesn't know.
fn picked_value(value: &acp::SessionConfigOptionValue) -> Option<ConfigValue> {
    match value {
        acp::SessionConfigOptionValue::ValueId { value } => {
            Some(ConfigValue::Value(value.0.to_string()))
        }
        acp::SessionConfigOptionValue::Boolean { value } => Some(ConfigValue::Switch(*value)),
        _ => None,
    }
}

/// Settings picked on the tabs of agents and accounts without a session here, by which: they
/// go with the model picked there, over Settings' defaults, as an explicit pick for the thread
/// being started.
#[derive(Clone, Debug, Default)]
pub(crate) struct TabPicks(HashMap<(AgentId, Option<AccountId>), ModelChoices>);

impl TabPicks {
    fn of(&self, target: &PickerTarget) -> &[(String, ConfigValue)] {
        self.0
            .get(&(target.agent_id.clone(), target.account))
            .map_or(&[], Vec::as_slice)
    }

    fn set(&mut self, target: &PickerTarget, id: String, value: ConfigValue) {
        let picks = self
            .0
            .entry((target.agent_id.clone(), target.account))
            .or_default();
        set_choice(picks, id, value);
    }

    fn forget(&mut self, target: &PickerTarget) -> ModelChoices {
        self.0
            .remove(&(target.agent_id.clone(), target.account))
            .unwrap_or_default()
    }

    /// The target as its tab shows it: with what was picked there.
    pub(crate) fn over(&self, target: &PickerTarget) -> PickerTarget {
        let mut target = target.clone();
        if !target.has_session {
            for (id, value) in self.of(&target).to_vec() {
                set_choice(&mut target.pending_choices, id, value);
            }
        }
        target
    }

    /// `choices` with what was picked on the target's tab, which goes with them now. An effort
    /// the picked model doesn't offer stays behind.
    pub(crate) fn go_with(
        &mut self,
        target: &PickerTarget,
        mut choices: ModelChoices,
        client: &Entity<ServerClient>,
        cx: &App,
    ) -> ModelChoices {
        let picks = self.forget(target);
        if target.has_session {
            return choices;
        }
        let settings = client
            .read(cx)
            .account_settings(&target.agent_id, target.account);
        for (id, value) in picks {
            if choices.iter().any(|(chosen, _)| *chosen == id) {
                continue;
            }
            choices.push((id.clone(), value.clone()));
            let is_taken = config_option_value(&value).is_none_or(|value| {
                let options = session_start_options_with_overrides(&settings, &choices);
                has_value(&options, &acp::SessionConfigId::new(id), &value)
            });
            if !is_taken {
                choices.pop();
            }
        }
        choices
    }
}

fn set_choice(choices: &mut ModelChoices, id: String, value: ConfigValue) {
    choices.retain(|(chosen, _)| *chosen != id);
    choices.push((id, value));
}

pub(crate) type PickModel = Rc<dyn Fn(PickerTarget, ModelChoices, &mut Window, &mut App) + 'static>;
/// What the rail's Terminal tile does: replaces the draft with a terminal thread.
pub(crate) type PickTerminal = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
pub(crate) type ManageModels = Rc<dyn Fn(AgentId, &mut Window, &mut App) + 'static>;

/// Which tab was open before a draft replacement rebuilt the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RestoredTab {
    Favorites,
    Target(AgentId, Option<AccountId>),
}

/// The picker's view state carried across a draft replacement, so picking a model while
/// searching or on Favorites keeps the filter, tab, highlight and scroll intact.
#[derive(Clone, Debug)]
pub(crate) struct PickerSnapshot {
    pub search: String,
    pub picks: TabPicks,
    pub tab: RestoredTab,
    pub selected_index: Option<usize>,
    pub models_scroll: gpui::Point<Pixels>,
}

/// What the picker needs from the composer: who can answer, and what picking or managing one
/// does there.
pub(crate) struct ModelPickerInput {
    pub targets: Vec<PickerTarget>,
    pub pick_model: PickModel,
    /// The rail's Terminal tile, where a draft can become a terminal thread; `None`
    /// elsewhere, and then no tile shows.
    pub pick_terminal: Option<PickTerminal>,
    pub manage_models: ManageModels,
    /// Restored view state when the picker reopens across a draft replacement.
    pub restore: Option<PickerSnapshot>,
}

/// Which tab in the left rail is active.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PickerTab {
    Favorites,
    Target(usize),
}

/// Which right-column option row's side flyout is currently open.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum FlyoutKey {
    Sidekick(usize),
    Mode(usize),
    Setting(usize, acp::SessionConfigId),
}

pub struct ModelPicker {
    pub(super) thread: Entity<AgentThread>,
    pub(super) client: Entity<ServerClient>,
    pub(super) targets: Vec<PickerTarget>,
    /// What was picked on the tabs without a session, until a model there takes it along.
    picks: TabPicks,
    /// Each target's models, effort, mode and settings, by index in `targets`.
    data: Vec<data::TargetData>,
    /// The global favorites resolved against `data`.
    favorites: Vec<FavoriteEntry>,
    /// The folded search query `search_matches` were found for.
    search_query: String,
    search_matches: Vec<data::SearchMatch>,
    /// The thread's and the client's revisions `data` was read at.
    thread_revision: u64,
    client_revision: u64,
    pick_model: PickModel,
    pick_terminal: Option<PickTerminal>,
    manage_models: ManageModels,
    pub(super) search: Entity<TextInput>,
    clearing_search: bool,
    pub(super) active_tab: PickerTab,
    pub(super) selected_index: Option<usize>,
    pub(super) open_flyout: Option<FlyoutKey>,
    /// Painted bounds of the open side flyout, so clicks inside it don't dismiss the picker.
    pub(super) flyout_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// Painted bounds of right-column option rows, so the flyout attaches beside the clicked row.
    pub(super) row_bounds: Rc<RefCell<HashMap<FlyoutKey, Bounds<Pixels>>>>,
    pub(super) rail_scroll: ScrollHandle,
    pub(super) models_scroll: ScrollHandle,
    pub(super) options_scroll: ScrollHandle,
    /// The tabs whose agent was started to read what it offers now: running, or done.
    offer_reads: HashMap<usize, Option<reads::OfferRead>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for ModelPicker {}

impl Focusable for ModelPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl ModelPicker {
    pub fn new(
        thread: Entity<AgentThread>,
        client: Entity<ServerClient>,
        input: ModelPickerInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextInput::new("Search models…", cx));
        search.update(cx, |search, cx| {
            search.set_menu_open(true, cx);
            if let Some(restore) = &input.restore
                && !restore.search.is_empty()
            {
                search.set_text(restore.search.clone(), cx);
            }
        });
        let initial_query = search_folding::fold_search_text(search.read(cx).text().trim());
        let subscriptions = vec![
            cx.subscribe(&search, |this, _, event: &TextInputEvent, cx| {
                if !matches!(event, TextInputEvent::Changed) {
                    return;
                }
                if !this.search_changed(cx) || this.clearing_search {
                    return;
                }
                this.open_flyout = None;
                if this.search_active(cx) {
                    this.selected_index = (!this.search_matches.is_empty()).then_some(0);
                    this.models_scroll.scroll_to_item(0);
                } else {
                    this.selected_index = this.first_highlight_for_tab();
                    this.scroll_selected_into_view(cx);
                }
                cx.notify();
            }),
            // The thread notifies for every streamed chunk and the client for every change on
            // its machine: the picker reads them again only when its options, modes or accounts
            // changed.
            cx.observe(&thread, |this, thread, cx| {
                if thread.read(cx).config_revision() != this.thread_revision {
                    this.rebuild(cx);
                }
            }),
            cx.observe(&client, |this, client, cx| {
                if client.read(cx).settings_revision() != this.client_revision {
                    this.rebuild(cx);
                }
            }),
            // Favorites and model preferences.
            cx.observe(&AppSettingsStore::global(cx), |this, _, cx| {
                this.rebuild(cx)
            }),
        ];
        let mut this = Self {
            thread,
            client,
            targets: input.targets,
            picks: input
                .restore
                .as_ref()
                .map(|restore| restore.picks.clone())
                .unwrap_or_default(),
            data: Vec::new(),
            favorites: Vec::new(),
            search_query: initial_query,
            search_matches: Vec::new(),
            thread_revision: 0,
            client_revision: 0,
            pick_model: input.pick_model,
            pick_terminal: input.pick_terminal,
            manage_models: input.manage_models,
            search,
            clearing_search: false,
            active_tab: PickerTab::Favorites,
            selected_index: None,
            open_flyout: None,
            flyout_bounds: Rc::default(),
            row_bounds: Rc::default(),
            rail_scroll: ScrollHandle::new(),
            models_scroll: ScrollHandle::new(),
            options_scroll: ScrollHandle::new(),
            offer_reads: HashMap::new(),
            _subscriptions: subscriptions,
        };
        this.rebuild(cx);
        if let Some(restore) = input.restore {
            this.active_tab = match restore.tab {
                RestoredTab::Favorites => PickerTab::Favorites,
                RestoredTab::Target(agent_id, account) => this
                    .targets
                    .iter()
                    .position(|target| target.agent_id == agent_id && target.account == account)
                    .or_else(|| this.default_target_index())
                    .map_or(PickerTab::Favorites, PickerTab::Target),
            };
            let count = this.list_len(cx);
            this.selected_index = if this.search_active(cx) {
                restore
                    .selected_index
                    .filter(|_| count > 0)
                    .map(|index| index.min(count - 1))
                    .or_else(|| (count > 0).then_some(0))
            } else {
                this.first_highlight_for_tab()
            };
            this.models_scroll.set_offset(restore.models_scroll);
            this.scroll_tab_into_view();
        } else if let Some(target) = this.default_target_index() {
            // Open directly on the current thread's agent/account tab with search focused, and
            // the list scrolled to the model in use.
            this.active_tab = PickerTab::Target(target);
            this.selected_index = this.first_highlight_for_tab();
            this.scroll_selected_into_view(cx);
            this.scroll_tab_into_view();
        }
        window.focus(&this.search.focus_handle(cx), cx);
        this
    }

    /// Captures the picker's search, tab, highlight and scroll so a draft replacement
    /// reopens in the exact same state.
    pub(crate) fn snapshot(&self, cx: &App) -> PickerSnapshot {
        let tab = match self.active_tab {
            PickerTab::Favorites => RestoredTab::Favorites,
            PickerTab::Target(index) => self
                .targets
                .get(index)
                .map(|target| RestoredTab::Target(target.agent_id.clone(), target.account))
                .unwrap_or(RestoredTab::Favorites),
        };
        PickerSnapshot {
            search: self.search.read(cx).text().to_string(),
            picks: self.picks.clone(),
            tab,
            selected_index: self.selected_index,
            models_scroll: self.models_scroll.offset(),
        }
    }

    pub(super) fn default_target_index(&self) -> Option<usize> {
        self.targets
            .iter()
            .position(|target| target.is_current)
            .or_else(|| (!self.targets.is_empty()).then_some(0))
    }

    /// Which target the right column displays (`design/model-picker-5`, topic 3 A): the open
    /// agent/account tab, or on Favorites and Search the currently active thread's target.
    pub(super) fn options_target(&self, cx: &App) -> Option<usize> {
        if self.search_active(cx) {
            return self.default_target_index();
        }
        match self.active_tab {
            PickerTab::Target(target) => Some(target),
            PickerTab::Favorites => self.default_target_index(),
        }
    }

    pub(super) fn clear_search(&mut self, cx: &mut Context<Self>) {
        if self.search.read(cx).text().is_empty() {
            return;
        }
        self.clearing_search = true;
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.clearing_search = false;
        self.search_changed(cx);
    }

    pub(super) fn select_tab(
        &mut self,
        tab: PickerTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_flyout = None;
        self.clear_search(cx);
        self.active_tab = tab;
        self.selected_index = self.first_highlight_for_tab();
        self.scroll_selected_into_view(cx);
        self.options_scroll.scroll_to_item(0);
        self.scroll_tab_into_view();
        if let PickerTab::Target(target) = tab {
            self.read_offers(target, cx);
        }
        window.focus(&self.search.focus_handle(cx), cx);
        cx.notify();
    }

    /// The row the open tab highlights on its own: the composer's active model when it is in
    /// the list, and `None` on another agent's tab or when Favorites doesn't contain it.
    pub(super) fn first_highlight_for_tab(&self) -> Option<usize> {
        match self.active_tab {
            PickerTab::Target(target) => self.first_highlight(target),
            PickerTab::Favorites => self.favorites.iter().position(|favorite| {
                self.targets
                    .get(favorite.target)
                    .is_some_and(|target| target.is_current)
                    && self.target_data(favorite.target).current_model.as_ref()
                        == Some(&favorite.value)
            }),
        }
    }

    /// The row an agent tab highlights as it opens: the composer's model on its own agent's
    /// tab, and `None` on another's, whose default model isn't selected.
    pub(super) fn first_highlight(&self, target: usize) -> Option<usize> {
        if self
            .targets
            .get(target)
            .is_some_and(|target| target.is_current)
        {
            self.target_data(target).current_model_index
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(crate) fn highlighted_row(&self) -> Option<usize> {
        self.selected_index
    }

    /// Keeps the open agent tab's tile in the rail's view.
    fn scroll_tab_into_view(&self) {
        if let PickerTab::Target(target) = self.active_tab {
            self.rail_scroll.scroll_to_item(target);
        }
    }

    pub(super) fn toggle_flyout(&mut self, key: FlyoutKey, cx: &mut Context<Self>) {
        if self.open_flyout.as_ref() == Some(&key) {
            self.open_flyout = None;
        } else {
            self.open_flyout = Some(key);
        }
        cx.notify();
    }

    fn list_len(&self, cx: &App) -> usize {
        if self.search_active(cx) {
            return self.search_matches.len();
        }
        match self.active_tab {
            PickerTab::Favorites => self.favorites.len(),
            PickerTab::Target(target) => self.target_data(target).models.len(),
        }
    }

    fn select_next(&mut self, _: &menu::SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.open_flyout = None;
        self.move_selection(true, cx);
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_flyout = None;
        self.move_selection(false, cx);
    }

    fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.list_len(cx);
        if count == 0 {
            self.selected_index = None;
            return;
        }
        self.selected_index = Some(match self.selected_index {
            Some(current) => {
                let current = current.min(count - 1);
                if down {
                    (current + 1) % count
                } else {
                    current.checked_sub(1).unwrap_or(count - 1)
                }
            }
            None => {
                if down {
                    0
                } else {
                    count - 1
                }
            }
        });
        self.scroll_selected_into_view(cx);
        cx.notify();
    }

    pub(super) fn scroll_selected_into_view(&mut self, cx: &mut Context<Self>) {
        let Some(selected) = self.selected_index else {
            self.models_scroll.scroll_to_item(0);
            return;
        };
        if self.search_active(cx) {
            self.models_scroll.scroll_to_item(selected);
            return;
        }
        match self.active_tab {
            PickerTab::Favorites => self.models_scroll.scroll_to_item(selected),
            PickerTab::Target(target) => {
                let child = data::models_child_index(&self.target_data(target).models, selected);
                self.models_scroll.scroll_to_item(child);
            }
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search_active(cx)
            && let PickerTab::Target(target) = self.active_tab
            && self.offers_agent(target)
        {
            self.choose_agent(target, window, cx);
            return;
        }
        let Some(selected) = self.selected_index else {
            return;
        };
        let chosen = if self.search_active(cx) {
            self.search_matches
                .get(selected)
                .map(|entry| (entry.target, entry.model.value.clone()))
        } else {
            match self.active_tab {
                PickerTab::Favorites => self
                    .favorites
                    .get(selected)
                    .map(|favorite| (favorite.target, favorite.value.clone())),
                PickerTab::Target(target) => self
                    .target_data(target)
                    .models
                    .get(selected)
                    .map(|model| (target, model.value.clone())),
            }
        };
        if let Some((target, model)) = chosen {
            self.choose_model(target, model, window, cx);
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.open_flyout.is_some() {
            self.open_flyout = None;
            cx.notify();
            return;
        }
        if self.search_active(cx) {
            self.clear_search(cx);
            self.selected_index = self.first_highlight_for_tab();
            self.scroll_selected_into_view(cx);
            cx.notify();
            return;
        }
        cx.emit(DismissEvent);
    }

    /// → steps to the next tab in the left rail when search is empty; while typing, let the
    /// search input move its cursor.
    fn select_child(&mut self, _: &menu::SelectChild, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_active(cx) {
            cx.propagate();
            return;
        }
        self.step_tab(true, window, cx);
    }

    /// ← steps to the previous tab in the left rail when search is empty.
    fn select_parent(
        &mut self,
        _: &menu::SelectParent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search_active(cx) {
            cx.propagate();
            return;
        }
        self.step_tab(false, window, cx);
    }

    fn step_tab(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut tabs = vec![PickerTab::Favorites];
        tabs.extend((0..self.targets.len()).map(PickerTab::Target));
        let Some(pos) = tabs.iter().position(|tab| *tab == self.active_tab) else {
            return;
        };
        let target_pos = if next {
            (pos + 1) % tabs.len()
        } else {
            pos.checked_sub(1).unwrap_or(tabs.len() - 1)
        };
        self.select_tab(tabs[target_pos], window, cx);
    }

    /// A model alone: its current effort stays.
    pub(super) fn choose_model(
        &mut self,
        target: usize,
        model: acp::SessionConfigValueId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model_option) = &self.target_data(target).model_option else {
            return;
        };
        let choices = vec![(model_option.0.to_string(), ConfigValue::from(&*model.0))];
        self.pick(target, choices, window, cx);
    }

    /// A sidekick: a model pick to another pairing, which carries the current effort into a
    /// non-session choice — a live session's effort isn't sent (it hasn't changed) and the
    /// server replays it after the model answers.
    pub(super) fn choose_sidekick(
        &mut self,
        target: usize,
        model: acp::SessionConfigValueId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_flyout = None;
        cx.notify();
        let Some(model_option) = &self.target_data(target).model_option else {
            return;
        };
        let mut choices = vec![(model_option.0.to_string(), ConfigValue::from(&*model.0))];
        if let Some(effort) = &self.target_data(target).effort
            && let data::SettingKind::Levels { current, .. } = &effort.kind
        {
            choices.push((effort.id.0.to_string(), ConfigValue::from(&*current.0)));
        }
        self.pick(target, choices, window, cx);
    }

    /// The rail's Terminal tile: the user's shell in the project's folder.
    pub(super) fn start_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = self.pick_terminal.clone() else {
            return;
        };
        // A terminal replaces the draft: the composer it came from is gone.
        cx.emit(DismissEvent);
        pick(window, cx);
    }

    /// Picks, and stays open as t3code's picker does: only a click outside or Escape closes
    /// it. A pick that makes a draft again replaces the view the menu came from, which opens
    /// it again on the new draft.
    fn pick(
        &mut self,
        target: usize,
        choices: ModelChoices,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.targets.get(target).cloned() else {
            return;
        };
        let choices = self.picks.go_with(&target, choices, &self.client, cx);
        (self.pick_model)(target, choices, window, cx);
    }

    /// Who answers, again: picking another agent or account moves the thread to it, so which
    /// target is current and which has the session change while the picker is open. The rail
    /// keeps its tabs and the open one: while a switch is on its way the thread offers its own
    /// agent alone, and a pick is only a pick, never a different list.
    pub(crate) fn set_targets(&mut self, targets: Vec<PickerTarget>, cx: &mut Context<Self>) {
        let mut changed = false;
        let has_incoming = !targets.is_empty();
        for target in &mut self.targets {
            if let Some(new) = targets
                .iter()
                .find(|new| new.agent_id == target.agent_id && new.account == target.account)
            {
                if new != target {
                    *target = new.clone();
                    changed = true;
                }
            } else if has_incoming
                && (target.is_current || target.has_session || !target.pending_choices.is_empty())
            {
                // Mid-switch, `targets` holds only the new agent; clear the previous agent's
                // session flags so it never reads the new agent's live options.
                target.is_current = false;
                target.has_session = false;
                target.pending_choices.clear();
                changed = true;
            }
        }
        if changed {
            self.rebuild(cx);
        }
    }

    pub(super) fn manage_models(
        &mut self,
        target: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.targets.get(target) else {
            return;
        };
        let agent_id = target.agent_id.clone();
        cx.emit(DismissEvent);
        (self.manage_models)(agent_id, window, cx);
    }

    /// The row of a tab that lists no models: moves the draft or the thread to that agent and
    /// account, where its login shows, or it starts and lists them.
    pub(super) fn choose_agent(
        &mut self,
        target: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // What shows next is in the thread, under the picker.
        cx.emit(DismissEvent);
        self.pick(target, Vec::new(), window, cx);
    }

    /// Whether a tab that lists no models offers its agent itself: not the one the composer
    /// is on already, nor one being read.
    pub(super) fn offers_agent(&self, target: usize) -> bool {
        self.target_data(target).models.is_empty()
            && !self.is_reading_offers(target)
            && self
                .targets
                .get(target)
                .is_some_and(|target| !target.is_current)
    }

    /// Sets the target's canonical Mode, either via its ACP `mode` config option or its legacy
    /// session modes.
    pub(super) fn set_target_mode(
        &mut self,
        target: usize,
        value: ModeChoiceValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self.targets.get(target).cloned() else {
            return;
        };
        set_target_mode(
            &self.thread,
            &self.client,
            &info,
            &mut self.picks,
            value,
            cx,
        );
        self.settle_pick(target, window, cx);
    }

    /// Shows what was picked on a tab without a session. The composer's own agent takes it
    /// along at once: no model is picked there again before its session opens.
    fn settle_pick(&mut self, target: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = self.targets.get(target) else {
            return;
        };
        if info.is_current && !info.has_session {
            let info = self.picks.over(info);
            self.picks.forget(&info);
            (self.pick_model)(info.clone(), info.pending_choices, window, cx);
        }
        self.rebuild(cx);
    }

    /// The current target's setting changes its session. Another target has no session here,
    /// so its account remembers the choice for the session picking one of its models starts.
    pub(super) fn set_target_setting(
        &mut self,
        target: usize,
        id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self.targets.get(target).cloned() else {
            return;
        };
        set_target_setting(
            &self.thread,
            &self.client,
            &info,
            &mut self.picks,
            id,
            value,
            cx,
        );
        self.settle_pick(target, window, cx);
    }

    /// Picks a setting on a tab, as its row does.
    #[cfg(test)]
    pub(crate) fn pick_setting_for_test(
        &mut self,
        target: usize,
        id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_target_setting(target, id, value, window, cx);
    }

    /// The effort a tab shows checked.
    #[cfg(test)]
    pub(crate) fn effort_for_test(&self, target: usize) -> Option<String> {
        match &self.target_data(target).effort.as_ref()?.kind {
            SettingKind::Levels { current, .. } => Some(current.0.to_string()),
            SettingKind::Switch { .. } => None,
        }
    }

    fn dismiss_on_mouse_down_out(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_flyout = self
            .flyout_bounds
            .borrow()
            .is_some_and(|bounds| bounds.contains(&event.position));
        if !in_flyout {
            cx.emit(DismissEvent);
        }
    }
}

/// [`ModelPicker::set_target_setting`], shared with the phone's thread settings sheet, which
/// has no picker of its own: the current target's setting changes its session; another
/// target's goes with the model picked there (`picks`), and its account remembers it as the
/// last pick, unless Settings has a default for it, which comes before those.
pub(crate) fn set_target_setting(
    thread: &Entity<AgentThread>,
    client: &Entity<ServerClient>,
    target: &PickerTarget,
    picks: &mut TabPicks,
    id: acp::SessionConfigId,
    value: acp::SessionConfigOptionValue,
    cx: &mut App,
) {
    if target.has_session {
        // A click on what's already set would only ask the agent to set it again.
        if !has_value(thread.read(cx).config_options(), &id, &value) {
            thread.update(cx, |thread, cx| thread.set_config_option(id, value, cx));
        }
    } else {
        if let Some(value) = picked_value(&value) {
            picks.set(target, id.0.to_string(), value);
        }
        client.update(cx, |client, cx| {
            client.update_account_settings(
                &target.agent_id,
                target.account,
                |settings| {
                    if !settings.default_config_options.contains_key(id.0.as_ref()) {
                        settings.last_config_options.insert(id.0.to_string(), value);
                    }
                },
                cx,
            )
        });
    }
}

/// [`ModelPicker::set_target_mode`], shared with the phone's sheet: the target's canonical
/// Mode, either via its ACP `mode` config option or its legacy session modes.
pub(crate) fn set_target_mode(
    thread: &Entity<AgentThread>,
    client: &Entity<ServerClient>,
    target: &PickerTarget,
    picks: &mut TabPicks,
    value: ModeChoiceValue,
    cx: &mut App,
) {
    match value {
        ModeChoiceValue::ConfigValue { config_id, value } => {
            set_target_setting(
                thread,
                client,
                target,
                picks,
                config_id,
                acp::SessionConfigOptionValue::value_id(value),
                cx,
            );
        }
        ModeChoiceValue::Legacy(mode_id) => {
            if target.has_session {
                let already_set = thread
                    .read(cx)
                    .modes()
                    .is_some_and(|modes| modes.current_mode_id == mode_id);
                if !already_set {
                    thread.update(cx, |thread, cx| thread.set_mode(mode_id, cx));
                }
            } else {
                picks.set(
                    target,
                    projects::SESSION_MODE.to_string(),
                    ConfigValue::SessionMode {
                        mode: mode_id.0.to_string(),
                    },
                );
                // The last pick, as in a session: the default is Settings' to change, for
                // every thread and task on the account.
                client.update(cx, |client, cx| {
                    client.update_account_settings(
                        &target.agent_id,
                        target.account,
                        |settings| {
                            if settings.default_mode.is_none() {
                                settings.last_mode = Some(mode_id);
                            }
                        },
                        cx,
                    )
                });
            }
        }
    }
}
