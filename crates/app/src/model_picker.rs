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
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;

use crate::app_settings::AppSettingsStore;
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;

#[cfg(test)]
pub(crate) use data::rebuilds_for_test;
pub(crate) use data::{
    FavoriteEntry, ModeChoiceValue, PickerTarget, TargetData, TerminalAccount, TerminalTab,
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
    cx: &App,
) -> ModelPreferences {
    // Borrowed: this runs for every target each time the picker's data is read, and the
    // agent's accounts hold every account's settings.
    let no_accounts = AgentAccounts::default();
    models::followed(
        client.agent_accounts(agent_id).unwrap_or(&no_accounts),
        client.own_model_preferences(agent_id, account),
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .model_preferences
            .get(agent_id),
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
    let mut options = settings.known_config_options.clone();
    let apply_picks = |options: &mut Vec<acp::SessionConfigOption>| {
        for option in options {
            for choices in [
                &settings.last_config_options,
                &settings.default_config_options,
            ] {
                if let Some(value) = choices.get(option.id.0.as_ref()) {
                    set_config_value(option, value);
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

pub(crate) type PickModel = Rc<dyn Fn(PickerTarget, ModelChoices, &mut Window, &mut App) + 'static>;
/// What a terminal pick does: `None` is the plain terminal, `Some` the agent's CLI on the
/// account (design/skills-sharing topic 4 A).
pub(crate) type PickTerminal =
    Rc<dyn Fn(Option<(AgentId, AccountId)>, &mut Window, &mut App) + 'static>;
pub(crate) type ManageModels = Rc<dyn Fn(AgentId, &mut Window, &mut App) + 'static>;

/// What the picker needs from the composer: who can answer, and what picking or managing one
/// does there.
pub(crate) struct ModelPickerInput {
    pub targets: Vec<PickerTarget>,
    /// The terminals the rail offers after the agents, where a draft can become a terminal
    /// thread; empty elsewhere, and then `pick_terminal` is never called.
    pub terminals: Vec<TerminalTab>,
    pub pick_model: PickModel,
    pub pick_terminal: Option<PickTerminal>,
    pub manage_models: ManageModels,
}

/// Which tab in the left rail is active.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PickerTab {
    Favorites,
    Target(usize),
    /// A terminal tab, by index in `terminals`.
    Terminal(usize),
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
    /// The terminal tabs at the rail's foot: the plain terminal and the CLI agents'
    /// accounts.
    pub(super) terminals: Vec<TerminalTab>,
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
    pub(super) selected_index: usize,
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
        search.update(cx, |search, cx| search.set_menu_open(true, cx));
        let subscriptions = vec![
            cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
                this.search_changed(cx);
                if this.clearing_search {
                    return;
                }
                this.open_flyout = None;
                this.selected_index = 0;
                this.models_scroll.scroll_to_item(0);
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
            terminals: input.terminals,
            data: Vec::new(),
            favorites: Vec::new(),
            search_query: String::new(),
            search_matches: Vec::new(),
            thread_revision: 0,
            client_revision: 0,
            pick_model: input.pick_model,
            pick_terminal: input.pick_terminal,
            manage_models: input.manage_models,
            search,
            clearing_search: false,
            active_tab: PickerTab::Favorites,
            selected_index: 0,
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
        // Open directly on the current thread's agent/account tab with search focused, and
        // the list scrolled to the model in use.
        if let Some(target) = this.default_target_index() {
            this.active_tab = PickerTab::Target(target);
            this.selected_index = this.target_data(target).current_model_index.unwrap_or(0);
            this.scroll_selected_into_view(cx);
            this.scroll_tab_into_view();
        }
        window.focus(&this.search.focus_handle(cx), cx);
        this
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
            // A terminal tab has no model settings to show.
            PickerTab::Terminal(_) => None,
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
        self.selected_index = match tab {
            PickerTab::Favorites | PickerTab::Terminal(_) => 0,
            PickerTab::Target(target) => self.target_data(target).current_model_index.unwrap_or(0),
        };
        self.scroll_selected_into_view(cx);
        self.scroll_tab_into_view();
        if let PickerTab::Target(target) = tab {
            self.read_offers(target, cx);
        }
        window.focus(&self.search.focus_handle(cx), cx);
        cx.notify();
        // Opening another agent's tab picks it for the composer, on the model its tab
        // checks, as picking that model would.
        if let PickerTab::Target(target) = tab
            && self
                .targets
                .get(target)
                .is_some_and(|target| !target.is_current)
        {
            let data = self.target_data(target);
            let choices = data
                .model_option
                .as_ref()
                .zip(data.current_model.as_ref())
                .map(|(option, model)| (option.0.to_string(), model.0.to_string()))
                .into_iter()
                .collect();
            self.pick(target, choices, window, cx);
        }
    }

    /// Keeps the open tab's tile in the rail's view: agents first, then a hairline, then
    /// the terminals.
    fn scroll_tab_into_view(&self) {
        match self.active_tab {
            PickerTab::Favorites => {}
            PickerTab::Target(target) => self.rail_scroll.scroll_to_item(target),
            PickerTab::Terminal(terminal) => self
                .rail_scroll
                .scroll_to_item(self.targets.len() + 1 + terminal),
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
            PickerTab::Terminal(index) => self
                .terminals
                .get(index)
                .map(|tab| tab.accounts.len().max(1))
                .unwrap_or(0),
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
            return;
        }
        let current = self.selected_index.min(count - 1);
        self.selected_index = if down {
            (current + 1) % count
        } else {
            current.checked_sub(1).unwrap_or(count - 1)
        };
        self.scroll_selected_into_view(cx);
        cx.notify();
    }

    fn scroll_selected_into_view(&mut self, cx: &mut Context<Self>) {
        if self.search_active(cx) {
            self.models_scroll.scroll_to_item(self.selected_index);
            return;
        }
        match self.active_tab {
            PickerTab::Favorites | PickerTab::Terminal(_) => {
                self.models_scroll.scroll_to_item(self.selected_index)
            }
            PickerTab::Target(target) => {
                let child =
                    data::models_child_index(&self.target_data(target).models, self.selected_index);
                self.models_scroll.scroll_to_item(child);
            }
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let PickerTab::Terminal(tab) = self.active_tab {
            self.choose_terminal(tab, window, cx);
            return;
        }
        let chosen = if self.search_active(cx) {
            self.search_matches
                .get(self.selected_index)
                .map(|entry| (entry.target, entry.model.value.clone()))
        } else {
            match self.active_tab {
                PickerTab::Favorites => self
                    .favorites
                    .get(self.selected_index)
                    .map(|favorite| (favorite.target, favorite.value.clone())),
                PickerTab::Target(target) => self
                    .target_data(target)
                    .models
                    .get(self.selected_index)
                    .map(|model| (target, model.value.clone())),
                // Returned before here: a terminal pick isn't a model.
                PickerTab::Terminal(_) => None,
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
            self.selected_index = match self.active_tab {
                PickerTab::Favorites | PickerTab::Terminal(_) => 0,
                PickerTab::Target(target) => {
                    self.target_data(target).current_model_index.unwrap_or(0)
                }
            };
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
        tabs.extend((0..self.terminals.len()).map(PickerTab::Terminal));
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
        let choices = vec![(model_option.0.to_string(), model.0.to_string())];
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
        let mut choices = vec![(model_option.0.to_string(), model.0.to_string())];
        if let Some(effort) = &self.target_data(target).effort
            && let data::SettingKind::Levels { current, .. } = &effort.kind
        {
            choices.push((effort.id.0.to_string(), current.0.to_string()));
        }
        self.pick(target, choices, window, cx);
    }

    /// A terminal picked in a terminal tab's middle column: the plain terminal, or the
    /// agent's CLI on the account picked.
    pub(super) fn choose_terminal(
        &mut self,
        tab: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(pick), Some(tab)) = (self.pick_terminal.clone(), self.terminals.get(tab)) else {
            return;
        };
        let choice = match (&tab.agent_id, tab.accounts.get(self.selected_index)) {
            (Some(agent_id), Some(account)) => Some((agent_id.clone(), account.account)),
            (None, _) => None,
            _ => return,
        };
        // A terminal replaces the draft: the composer it came from is gone.
        cx.emit(DismissEvent);
        pick(choice, window, cx);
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
        (self.pick_model)(target, choices, window, cx);
    }

    /// Who answers, again: picking another agent or account moves the thread to it, so which
    /// target is current and which has the session change while the picker is open. The rail
    /// keeps its tabs and the open one: while a switch is on its way the thread offers its own
    /// agent alone, and a pick is only a pick, never a different list.
    pub(crate) fn set_targets(&mut self, targets: Vec<PickerTarget>, cx: &mut Context<Self>) {
        let mut changed = false;
        for target in &mut self.targets {
            let Some(new) = targets
                .iter()
                .find(|new| new.agent_id == target.agent_id && new.account == target.account)
            else {
                continue;
            };
            if new != target {
                *target = new.clone();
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

    /// Sets the target's canonical Mode, either via its ACP `mode` config option or its legacy
    /// session modes.
    pub(super) fn set_target_mode(
        &mut self,
        target: usize,
        value: ModeChoiceValue,
        cx: &mut Context<Self>,
    ) {
        match value {
            ModeChoiceValue::ConfigValue { config_id, value } => {
                self.set_target_setting(
                    target,
                    config_id,
                    acp::SessionConfigOptionValue::value_id(value),
                    cx,
                );
            }
            ModeChoiceValue::Legacy(mode_id) => {
                let Some(target) = self.targets.get(target).cloned() else {
                    return;
                };
                if target.has_session {
                    let already_set = self
                        .thread
                        .read(cx)
                        .modes()
                        .is_some_and(|modes| modes.current_mode_id == mode_id);
                    if !already_set {
                        self.thread
                            .update(cx, |thread, cx| thread.set_mode(mode_id, cx));
                    }
                } else {
                    self.client.update(cx, |client, cx| {
                        client.update_account_settings(
                            &target.agent_id,
                            target.account,
                            |settings| {
                                settings.default_mode = Some(mode_id);
                            },
                            cx,
                        )
                    });
                }
                cx.notify();
            }
        }
    }

    /// The current target's setting changes its session. Another target has no session here,
    /// so its account remembers the choice for the session picking one of its models starts.
    pub(super) fn set_target_setting(
        &mut self,
        target: usize,
        id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.targets.get(target).cloned() else {
            return;
        };
        if target.has_session {
            // A click on what's already set would only ask the agent to set it again.
            if !has_value(self.thread.read(cx).config_options(), &id, &value) {
                self.thread
                    .update(cx, |thread, cx| thread.set_config_option(id, value, cx));
            }
        } else {
            self.client.update(cx, |client, cx| {
                client.update_account_settings(
                    &target.agent_id,
                    target.account,
                    |settings| {
                        settings.last_config_options.insert(id.0.to_string(), value);
                    },
                    cx,
                )
            });
        }
        cx.notify();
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
