//! Every agent's models in one cascading picker (`design/model-picker`, `design/model-picker-2`):
//! the who-answers chip opens a short first menu with the global favorites and each agent (each
//! account of one with several, named by account only). The current agent's models menu opens
//! beside it right away with a pinned search bar, independently scrolling models list, and a
//! pinned bottom section holding Effort, Fast mode, other model settings, and Manage Models….
//!
//! `data` resolves targets, favorites, filtering and settings; `render` draws the menus.

mod data;
mod render;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::AccountId;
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

pub(crate) use data::{FavoriteEntry, PickerTarget, resolve_favorite_entries};

const KEY_CONTEXT: &str = "ModelPicker";

pub fn init(cx: &mut App) {
    // `menu` is the context a TextInput gives its owner's menu keys at the input's own depth.
    // Without it the input's ←/→ would outrank the cascade's, however the picker's context is
    // arranged around it.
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
/// categories.
pub(crate) fn is_model_setting(option: &acp::SessionConfigOption) -> bool {
    matches!(
        option.category,
        Some(
            acp::SessionConfigOptionCategory::ModelConfig | acp::SessionConfigOptionCategory::Speed
        )
    ) && matches!(
        option.kind,
        acp::SessionConfigKind::Select(_) | acp::SessionConfigKind::Boolean(_)
    )
}

/// Whether a setting is Fast mode, which Claude Agent and Codex name so, and which the model's
/// chip and menu mark with a bolt.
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
    match options {
        acp::SessionConfigSelectOptions::Ungrouped(options) => options
            .iter()
            .map(|choice| (None, choice.value.clone(), choice.name.clone().into()))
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
        select_choices(&select.options)
            .into_iter()
            .find(|(_, value, _)| *value == select.current_value)
            .map_or_else(
                || select.current_value.0.to_string().into(),
                |(_, _, name)| name,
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
    let own = client.account_settings(agent_id, account).models;
    models::followed(
        &client.accounts(agent_id),
        own.as_ref(),
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .model_preferences
            .get(agent_id),
    )
    .cloned()
    .unwrap_or_default()
}

/// A model the picker lists.
#[derive(Clone)]
pub(crate) struct PickerModel {
    /// The agent's group for it, if it groups its models.
    pub group: Option<SharedString>,
    pub value: acp::SessionConfigValueId,
    pub name: SharedString,
    /// Hidden from the pickers, and listed only because it's the one in use.
    pub is_hidden: bool,
}

/// The models a target's menu lists, in the user's order inside the agent's groups. Hidden
/// models are left out except `keep` (the one in use), as `design/model-visibility` decided;
/// favorites are no longer repeated at the top here because the first menu lists them across
/// agents (`design/model-picker`, topic 6 A).
pub(crate) fn picker_models(
    options: &acp::SessionConfigSelectOptions,
    preferences: &ModelPreferences,
    keep: Option<&acp::SessionConfigValueId>,
) -> Vec<PickerModel> {
    let mut group_ranks: HashMap<Option<SharedString>, usize> = HashMap::new();
    let mut models: Vec<PickerModel> = select_choices(options)
        .into_iter()
        .filter_map(|(group, value, name)| {
            let ranks = group_ranks.len();
            group_ranks.entry(group.clone()).or_insert(ranks);
            let is_hidden = !preferences.is_shown(&value.0);
            (!is_hidden || keep == Some(&value)).then(|| PickerModel {
                group,
                value,
                name,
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
/// them. `last_config_options` alone isn't enough: the menu would otherwise keep showing the
/// older value the agent reported.
pub(crate) fn session_start_options(settings: &AgentSettings) -> Vec<acp::SessionConfigOption> {
    let mut options = settings.known_config_options.clone();
    for option in &mut options {
        for choices in [
            &settings.last_config_options,
            &settings.default_config_options,
        ] {
            if let Some(value) = choices.get(option.id.0.as_ref()) {
                set_config_value(option, value);
            }
        }
    }
    options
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

/// What picking a model carries to the thread's next session: the model first, then its
/// effort when one was picked. They are strings because they travel in the projects' state
/// and in requests to the server.
pub(crate) type ModelChoices = projects::ConfigValueChoices;

pub(crate) type PickModel = Rc<dyn Fn(PickerTarget, ModelChoices, &mut Window, &mut App) + 'static>;
pub(crate) type ManageModels = Rc<dyn Fn(AgentId, &mut Window, &mut App) + 'static>;

/// What the picker needs from the composer: who can answer, and what picking or managing one
/// does there. The composer owns drafts and sent-thread switches; the picker owns the menus.
pub(crate) struct ModelPickerInput {
    pub targets: Vec<PickerTarget>,
    pub pick_model: PickModel,
    pub manage_models: ManageModels,
}

/// A row the keys move through in the first menu: a favorite, or an agent or account.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PickerRow {
    Favorite(usize),
    Target(usize),
}

/// The agent or account whose models are open beside the first menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct OpenModels {
    pub target: usize,
    /// The row the keys are on once → or typing entered the models menu; hovering or initial
    /// preview opens it without one so ↑/↓ still move in the first menu.
    pub selected: Option<usize>,
}

/// A row of an agent's models menu the keys can be on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ModelsMenuRow {
    Model(usize),
    Setting(usize),
    Manage,
}

/// A row whose painted bounds can anchor the next cascade menu.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum RowKey {
    Target(usize),
    Setting(usize),
}

/// A select setting's choices open beside an agent's menu (Effort, or another select setting).
#[derive(Clone, PartialEq, Debug)]
pub(super) struct OpenSetting {
    pub target: usize,
    pub id: acp::SessionConfigId,
    pub selected: Option<usize>,
}

pub struct ModelPicker {
    pub(super) thread: Entity<AgentThread>,
    pub(super) client: Entity<ServerClient>,
    pub(super) targets: Vec<PickerTarget>,
    pick_model: PickModel,
    manage_models: ManageModels,
    pub(super) focus_handle: FocusHandle,
    pub(super) search: Entity<TextInput>,
    clearing_search: bool,
    pub(super) selected_index: usize,
    pub(super) models: Option<OpenModels>,
    pub(super) setting: Option<OpenSetting>,
    /// Where the menus beside the first were drawn, so a click on them doesn't close them.
    pub(super) submenu_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// Rows' painted window bounds from the last frame, so a submenu can attach to the row
    /// after its parent menu itself snapped into the window.
    pub(super) row_bounds: Rc<RefCell<HashMap<RowKey, Bounds<Pixels>>>>,
    pub(super) first_scroll: ScrollHandle,
    pub(super) models_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for ModelPicker {}

impl Focusable for ModelPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.models.is_some() {
            self.search.focus_handle(cx)
        } else {
            self.focus_handle.clone()
        }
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
        let focus_handle = cx.focus_handle();
        let search = cx.new(|cx| TextInput::new("Search models…", cx));
        search.update(cx, |search, cx| search.set_menu_open(true, cx));
        let subscriptions = vec![
            cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
                if this.clearing_search {
                    return;
                }
                this.setting = None;
                let target = this
                    .models
                    .map(|open| open.target)
                    .or_else(|| this.default_target_index());
                if let Some(target) = target {
                    let selected = if this.search_active(cx) {
                        (!this.filtered_models_for_target(target, cx).is_empty()).then_some(0)
                    } else {
                        None
                    };
                    this.models = Some(OpenModels { target, selected });
                }
                cx.notify();
            }),
            cx.observe(&thread, |_, _, cx| cx.notify()),
            cx.observe(&client, |_, _, cx| cx.notify()),
            cx.observe(&AppSettingsStore::global(cx), |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            thread,
            client,
            targets: input.targets,
            pick_model: input.pick_model,
            manage_models: input.manage_models,
            focus_handle,
            search,
            clearing_search: false,
            selected_index: 0,
            models: None,
            setting: None,
            submenu_bounds: Rc::default(),
            row_bounds: Rc::default(),
            first_scroll: ScrollHandle::new(),
            models_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        let rows = this.rows(cx);
        this.selected_index = rows
            .iter()
            .position(|row| matches!(row, PickerRow::Target(index) if this.targets.get(*index).is_some_and(|target| target.is_current)))
            .unwrap_or(0);
        // Open the current agent's models menu right away with search focused
        // (`design/model-picker-2`, topic 2 A).
        if let Some(target) = this.default_target_index()
            && !this.models_for_target(target, cx).is_empty()
        {
            this.models = Some(OpenModels {
                target,
                selected: None,
            });
            window.focus(&this.search.focus_handle(cx), cx);
        } else {
            window.focus(&this.focus_handle, cx);
        }
        this
    }

    fn default_target_index(&self) -> Option<usize> {
        self.targets
            .iter()
            .position(|target| target.is_current)
            .or_else(|| (!self.targets.is_empty()).then_some(0))
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        if self.search.read(cx).text().is_empty() {
            return;
        }
        self.clearing_search = true;
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.clearing_search = false;
    }

    fn select_next(&mut self, _: &menu::SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(true, window, cx);
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_selection(false, window, cx);
    }

    fn move_selection(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(count) = self.open_choice_count(cx) {
            if let Some(selected) = self.open_choice_selected_mut() {
                *selected = if down {
                    (*selected + 1) % count
                } else {
                    selected.checked_sub(1).unwrap_or(count - 1)
                };
            }
            cx.notify();
            return;
        }
        if let Some(OpenModels {
            selected: Some(selected),
            target,
        }) = self.models
        {
            let count = self.models_menu_row_count(target, cx);
            if count > 0 {
                let selected = if down {
                    (selected + 1) % count
                } else {
                    selected.checked_sub(1).unwrap_or(count - 1)
                };
                if let Some(open) = &mut self.models {
                    open.selected = Some(selected);
                }
                self.scroll_selected_row_into_view(cx);
                cx.notify();
            }
            return;
        }
        let rows = self.rows(cx);
        let count = rows.len();
        if count == 0 {
            return;
        }
        self.selected_index = if down {
            (self.selected_index + 1) % count
        } else {
            self.selected_index.checked_sub(1).unwrap_or(count - 1)
        };
        match rows.get(self.selected_index).copied() {
            Some(PickerRow::Target(target)) => {
                self.preview_target_models(target, window, cx);
            }
            Some(PickerRow::Favorite(_)) => {
                self.close_models_for_favorite(window, cx);
            }
            None => {}
        }
        self.scroll_selected_row_into_view(cx);
        cx.notify();
    }

    fn preview_target_models(
        &mut self,
        target: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.models.map(|open| open.target) != Some(target) {
            self.clear_search(cx);
            self.setting = None;
            if self.models_for_target(target, cx).is_empty() {
                self.models = None;
                window.focus(&self.focus_handle, cx);
            } else {
                self.models = Some(OpenModels {
                    target,
                    selected: None,
                });
                window.focus(&self.search.focus_handle(cx), cx);
            }
        }
    }

    pub(super) fn close_models_for_favorite(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_search(cx);
        self.models = None;
        self.setting = None;
        window.focus(&self.focus_handle, cx);
    }

    /// The open setting submenu's choices count once → selected one.
    fn open_choice_count(&self, cx: &App) -> Option<usize> {
        if self
            .setting
            .as_ref()
            .is_some_and(|setting| setting.selected.is_some())
        {
            return self
                .open_setting_choices(cx)
                .map(|choices| choices.len())
                .filter(|count| *count > 0);
        }
        None
    }

    fn open_choice_selected_mut(&mut self) -> Option<&mut usize> {
        if let Some(OpenSetting {
            selected: Some(selected),
            ..
        }) = &mut self.setting
        {
            return Some(selected);
        }
        None
    }

    /// How many rows of the models menu the keys move through: matching models only while
    /// searching, otherwise models, pinned settings (Effort, Fast mode, …) and Manage Models….
    fn models_menu_row_count(&self, target: usize, cx: &App) -> usize {
        let models = self.filtered_models_for_target(target, cx).len();
        if self.search_active(cx) {
            models
        } else {
            models + self.target_settings(target, cx).len() + 1
        }
    }

    /// Keeps the row the keys are on in view. Only model rows sit inside `models_scroll`;
    /// settings and Manage Models… are pinned in the footer.
    fn scroll_selected_row_into_view(&mut self, cx: &mut Context<Self>) {
        if let Some(OpenModels {
            target,
            selected: Some(row),
        }) = self.models
        {
            if let Some(ModelsMenuRow::Model(index)) = self.models_menu_row(target, row, cx) {
                let models = self.filtered_models_for_target(target, cx);
                let child = data::models_child_index(&models, index);
                self.models_scroll.scroll_to_item(child);
            }
            return;
        }
        let rows = self.rows(cx);
        let Some(row) = rows.get(self.selected_index).copied() else {
            return;
        };
        let favorites = self.favorite_entries(cx).len();
        let child = match row {
            PickerRow::Favorite(index) => index + 1,
            PickerRow::Target(index) => {
                if favorites == 0 {
                    index
                } else {
                    // Favorites' heading and divider are scrollable children too.
                    index + favorites + 2
                }
            }
        };
        self.first_scroll.scroll_to_item(child);
    }

    /// Which part of the models menu a keys row is.
    fn models_menu_row(&self, target: usize, row: usize, cx: &App) -> Option<ModelsMenuRow> {
        let models = self.filtered_models_for_target(target, cx).len();
        if row < models {
            return Some(ModelsMenuRow::Model(row));
        }
        if self.search_active(cx) {
            return None;
        }
        let settings = self.target_settings(target, cx).len();
        if row < models + settings {
            Some(ModelsMenuRow::Setting(row - models))
        } else if row == models + settings {
            Some(ModelsMenuRow::Manage)
        } else {
            None
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_open_choice(cx) {
            return;
        }
        if let Some(OpenModels {
            target,
            selected: Some(selected),
        }) = self.models
        {
            match self.models_menu_row(target, selected, cx) {
                Some(ModelsMenuRow::Model(index)) => {
                    if let Some(entry) = self
                        .filtered_models_for_target(target, cx)
                        .get(index)
                        .cloned()
                    {
                        self.choose_model(target, entry.model.value, window, cx);
                    }
                }
                Some(ModelsMenuRow::Setting(index)) => {
                    if let Some(setting) = self.target_settings(target, cx).get(index).cloned() {
                        match setting.kind {
                            data::SettingKind::Switch { is_on } => self.set_target_setting(
                                target,
                                setting.id,
                                acp::SessionConfigOptionValue::boolean(!is_on),
                                cx,
                            ),
                            data::SettingKind::Levels { .. } => {
                                self.open_setting_for_keys(target, setting.id, cx)
                            }
                        }
                    }
                }
                Some(ModelsMenuRow::Manage) => self.manage_models(target, window, cx),
                None => {}
            }
            return;
        }
        let rows = self.rows(cx);
        match rows.get(self.selected_index).copied() {
            Some(PickerRow::Favorite(index)) => {
                if let Some(favorite) = self.favorite_entries(cx).get(index).cloned() {
                    self.choose_model(favorite.target, favorite.value, window, cx);
                }
            }
            Some(PickerRow::Target(target)) => self.open_models_for_keys(target, window, cx),
            None => {}
        }
    }

    /// Enter in the open setting submenu. Whether one was there.
    fn confirm_open_choice(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(OpenSetting {
            target,
            id,
            selected: Some(selected),
        }) = self.setting.clone()
        {
            if let Some(choices) = self.open_setting_choices(cx)
                && let Some(choice) = choices.get(selected).cloned()
            {
                self.choose_setting_choice(target, id, choice.value, cx);
            }
            return true;
        }
        false
    }

    pub(super) fn choose_setting_choice(
        &mut self,
        target: usize,
        id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
        cx: &mut Context<Self>,
    ) {
        self.set_target_setting(target, id, value, cx);
        if self.targets.get(target).is_some_and(|t| t.has_session) {
            cx.emit(DismissEvent);
        } else {
            // Another target's Effort/setting was changed before picking its model; close the
            // submenu and keep the models menu open so the user can pick a model next.
            self.setting = None;
            cx.notify();
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.setting.take().is_some() {
            cx.notify();
            return;
        }
        if self.search_active(cx) {
            self.clear_search(cx);
            if let Some(models) = &mut self.models {
                models.selected = None;
            }
            cx.notify();
            return;
        }
        cx.emit(DismissEvent);
    }

    /// → enters the models menu (selecting the current model), or opens the highlighted
    /// select setting's submenu (Effort, …).
    fn select_child(&mut self, _: &menu::SelectChild, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self
            .setting
            .clone()
            .filter(|setting| setting.selected.is_none())
        {
            self.open_setting_for_keys(open.target, open.id, cx);
            return;
        }
        if let Some(models) = self.models {
            if models.selected.is_none() {
                let selected = self.current_model_index(models.target, cx).unwrap_or(0);
                if let Some(models) = &mut self.models {
                    models.selected = Some(selected);
                }
            } else if let Some(ModelsMenuRow::Setting(index)) =
                self.models_menu_row(models.target, models.selected.unwrap_or_default(), cx)
                && let Some(setting) = self.target_settings(models.target, cx).get(index).cloned()
                && matches!(setting.kind, data::SettingKind::Levels { .. })
            {
                self.open_setting_for_keys(models.target, setting.id, cx);
            }
            cx.notify();
            return;
        }
        let rows = self.rows(cx);
        if let Some(PickerRow::Target(target)) = rows.get(self.selected_index).copied() {
            self.open_models_for_keys(target, window, cx);
        }
    }

    /// ← steps back one menu level: setting submenu → models menu → first menu.
    fn select_parent(
        &mut self,
        _: &menu::SelectParent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.setting.take().is_some() {
            cx.notify();
            return;
        }
        if let Some(models) = &mut self.models {
            if models.selected.take().is_some() {
                cx.notify();
                return;
            }
            self.clear_search(cx);
            self.models = None;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn open_models_for_keys(&mut self, target: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.models.map(|open| open.target) != Some(target) {
            self.clear_search(cx);
        }
        let selected = Some(self.current_model_index(target, cx).unwrap_or(0));
        self.models = Some(OpenModels { target, selected });
        self.setting = None;
        window.focus(&self.search.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn open_models_on_hover(
        &mut self,
        target: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.models.as_ref().map(|open| open.target) != Some(target) {
            self.clear_search(cx);
            self.models = (!self.models_for_target(target, cx).is_empty()).then_some(OpenModels {
                target,
                selected: None,
            });
            if self.models.is_some() {
                window.focus(&self.search.focus_handle(cx), cx);
            } else {
                window.focus(&self.focus_handle, cx);
            }
        }
        self.setting = None;
        if let Some(row) = self
            .rows(cx)
            .iter()
            .position(|row| *row == PickerRow::Target(target))
        {
            self.selected_index = row;
        }
        cx.notify();
    }

    pub(super) fn hover_favorite(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_models_for_favorite(window, cx);
        if let Some(row) = self
            .rows(cx)
            .iter()
            .position(|row| *row == PickerRow::Favorite(index))
        {
            self.selected_index = row;
        }
        cx.notify();
    }

    /// A setting's submenu from the keys, on its current choice.
    fn open_setting_for_keys(
        &mut self,
        target: usize,
        id: acp::SessionConfigId,
        cx: &mut Context<Self>,
    ) {
        let selected = self
            .target_settings(target, cx)
            .into_iter()
            .find(|setting| setting.id == id)
            .map(|setting| match &setting.kind {
                data::SettingKind::Levels { levels, current } => levels
                    .iter()
                    .position(|(value, _)| value == current)
                    .unwrap_or(0),
                data::SettingKind::Switch { .. } => 0,
            })
            .unwrap_or(0);
        self.setting = Some(OpenSetting {
            target,
            id,
            selected: Some(selected),
        });
        cx.notify();
    }

    pub(super) fn open_setting_on_hover(
        &mut self,
        target: usize,
        id: acp::SessionConfigId,
        cx: &mut Context<Self>,
    ) {
        let open = OpenSetting {
            target,
            id,
            selected: None,
        };
        if self.setting.as_ref() != Some(&open) {
            self.setting = Some(open);
            cx.notify();
        }
    }

    /// Hovering a plain row of an agent's menu closes what was open beside it, as a menu's
    /// submenu closes. The menu the row is in stays open, of course.
    pub(super) fn close_submenus_on_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if hovered && self.setting.take().is_some() {
            cx.notify();
        }
    }

    /// A model alone: its current effort stays.
    pub(super) fn choose_model(
        &mut self,
        target: usize,
        model: acp::SessionConfigValueId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((model_option, _)) = self.model_and_effort_for(target, cx) else {
            return;
        };
        let choices = vec![(model_option.id.0.to_string(), model.0.to_string())];
        self.pick(target, choices, window, cx);
    }

    /// Closes the menu, then picks: what's picked may replace the view the menu came from.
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
        cx.emit(DismissEvent);
        (self.pick_model)(target, choices, window, cx);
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
            self.thread
                .update(cx, |thread, cx| thread.set_config_option(id, value, cx));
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
    }

    fn dismiss_on_mouse_down_out(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_submenu = self
            .submenu_bounds
            .borrow()
            .iter()
            .any(|bounds| bounds.contains(&event.position));
        if !in_submenu {
            cx.emit(DismissEvent);
        }
    }
}
