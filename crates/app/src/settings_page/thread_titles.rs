//! Settings › Thread titles: whether and how agentZ names threads, with the CLI, model and
//! effort that write titles, on Shared or one machine.

use std::rc::Rc;

use agentz_protocol::title_generation::{
    TitleGeneration, TitleProvider, TitleProviderInfo, effort_label,
};
use gpui::{AnyElement, App, Context, Window};
use ui::{ContextMenu, ContextMenuEntry, DropdownMenu, IconPosition, Switch, prelude::*};

use super::header::PageHeader;
use super::rows::{render_row_with_note, render_section_with_note};
use super::{SettingsPage, sharing};
use crate::settings_page::rows::SettingsSelect as _;
use crate::shared_settings::SharedSection;

impl SettingsPage {
    /// The page's header, with the machine whose titles it shows, as on the Agents page.
    pub(super) fn thread_titles_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PageHeader {
        PageHeader::new("Thread titles").actions(self.machines.read(cx).has_remotes().then(|| {
            self.render_scope_picker(
                "titles-machine",
                self.titles_view(cx),
                |this, scope, cx| {
                    this.titles_scope = scope;
                    cx.notify();
                },
                window,
                cx,
            )
        }))
    }

    /// Shared's way of titling threads, or a machine's: on one machine, with "Use shared
    /// settings" first, and its rows once it sets its own. With only this Mac there's no
    /// switch, and its rows change Shared too while it follows it.
    pub(super) fn render_thread_titles(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let store = self.app_settings.clone();
        let machine = match self.titles_view(cx) {
            sharing::MachineScope::Shared => {
                let settings = self
                    .shared_settings(cx)
                    .title_generation
                    .clone()
                    .unwrap_or_default();
                let providers = self.shared_title_providers(cx);
                let choose: ChooseTitles = Rc::new(move |settings, cx| {
                    store.update(cx, |store, cx| {
                        store.update(|app| app.shared.title_generation = Some(settings), cx)
                    })
                });
                let rows = self
                    .render_title_generation_rows(&settings, &providers, choose, true, window, cx);
                let mut note = "Machines that use shared settings title their threads this way, \
                                with the CLIs installed on each."
                    .to_string();
                if let Some(own) = self.own_note(SharedSection::ThreadTitles, cx) {
                    note.push(' ');
                    note.push_str(&own);
                }
                return vec![render_section_with_note("Thread titles", rows, note, cx)];
            }
            sharing::MachineScope::Machine(machine) => machine,
        };
        let Some(client) = self.machines.read(cx).client(machine, cx) else {
            return Vec::new();
        };
        let has_remotes = self.machines.read(cx).has_remotes();
        let follows = !self.sets_own(machine, SharedSection::ThreadTitles, cx);
        let mut rows = Vec::new();
        if has_remotes {
            let shared = self
                .shared_settings(cx)
                .title_generation
                .clone()
                .unwrap_or_default();
            let summary = titles_summary(&shared, &self.shared_title_providers(cx));
            rows.push(self.render_use_shared_row(
                machine,
                SharedSection::ThreadTitles,
                summary,
                cx,
            ));
        }
        if !has_remotes || !follows {
            let state = client.read(cx).title_generation().clone();
            let writes_shared = follows;
            let choose: ChooseTitles = Rc::new(move |settings, cx| {
                client.update(cx, |client, cx| {
                    client.choose_title_generation(settings.clone(), cx)
                });
                if writes_shared {
                    store.update(cx, |store, cx| {
                        store.update(|app| app.shared.title_generation = Some(settings), cx)
                    });
                }
            });
            rows.extend(self.render_title_generation_rows(
                &state.settings,
                &state.providers,
                choose,
                false,
                window,
                cx,
            ));
        }
        vec![render_section_with_note(
            "Thread titles",
            rows,
            "Each machine titles its own threads, with the CLIs installed on it.",
            cx,
        )]
    }

    /// The providers Shared's rows offer: each as the first machine that has its CLI has it.
    fn shared_title_providers(&self, cx: &App) -> Vec<TitleProviderInfo> {
        let clients = self.machines.read(cx).clients();
        TitleProvider::ALL
            .into_iter()
            .filter_map(|provider| {
                let infos: Vec<&TitleProviderInfo> = clients
                    .iter()
                    .filter_map(|client| {
                        client
                            .read(cx)
                            .title_generation()
                            .providers
                            .iter()
                            .find(|info| info.provider == provider)
                    })
                    .collect();
                infos
                    .iter()
                    .find(|info| info.installed)
                    .or(infos.first())
                    .map(|info| (*info).clone())
            })
            .collect()
    }

    /// "Set on Devbox 1" after a row's title on Shared.
    fn titles_set_on(
        &self,
        row: TitleRow,
        shared: &TitleGeneration,
        on_shared: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !on_shared {
            return None;
        }
        let (key, _) = title_value(row, shared, &[]);
        let entries = self.set_on_entries(
            SharedSection::ThreadTitles,
            |client| {
                let state = client.title_generation();
                // Its other rows don't apply while it titles nothing.
                if !state.settings.enabled && row != TitleRow::Generate {
                    return Some((key.clone(), "Off".into()));
                }
                Some(title_value(row, &state.settings, &state.providers))
            },
            &key,
            cx,
        );
        self.render_set_on(
            row.id(),
            entries,
            |this, machine, cx| {
                this.titles_scope = sharing::MachineScope::Machine(machine);
                cx.notify();
            },
            cx,
        )
    }

    /// t3code's text generation model, for thread titles: whether the machine titles threads
    /// whose agent doesn't, and with which CLI, model and reasoning effort. Each machine keeps
    /// its own, since the CLIs are installed on it.
    fn render_title_generation_rows(
        &self,
        settings: &TitleGeneration,
        providers: &[TitleProviderInfo],
        choose: ChooseTitles,
        on_shared: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let settings = settings.clone();
        rows.push(render_row_with_note(
            "Generate thread titles",
            self.titles_set_on(TitleRow::Generate, &settings, on_shared, cx),
            "Titles a thread from its first message when its agent doesn't name it, with a \
             coding agent's CLI installed on the machine.",
            div()
                .debug_selector(|| "generate-titles".into())
                .child(
                    Switch::new("generate-titles", settings.enabled.into()).on_click({
                        let settings = settings.clone();
                        let choose = choose.clone();
                        move |state, _, cx| {
                            choose(
                                TitleGeneration {
                                    enabled: *state == ToggleState::Selected,
                                    ..settings.clone()
                                },
                                cx,
                            )
                        }
                    }),
                )
                .into_any_element(),
            cx,
        ));
        if !settings.enabled {
            return rows;
        }

        let info = providers
            .iter()
            .find(|info| info.provider == settings.provider);
        let provider_description: SharedString = match info {
            None if providers.is_empty() => "Looking for the CLIs installed…".into(),
            Some(info) if !info.installed => format!(
                "{} isn't installed on {}, so threads keep their first message as their title.",
                settings.provider.program().unwrap_or("Its CLI"),
                if on_shared {
                    "any machine"
                } else {
                    "this machine"
                }
            )
            .into(),
            _ => "The CLI that writes the titles.".into(),
        };
        let menu = ContextMenu::build(window, cx, {
            let settings = settings.clone();
            let providers = providers.to_vec();
            let choose = choose.clone();
            move |mut menu, _, _| {
                for provider in TitleProvider::ALL {
                    let installed = providers
                        .iter()
                        .any(|info| info.provider == provider && info.installed);
                    let label = if installed || providers.is_empty() {
                        provider.label().to_string()
                    } else {
                        format!("{} (not installed)", provider.label())
                    };
                    let chosen = TitleGeneration {
                        enabled: true,
                        provider: provider.clone(),
                        model: None,
                        effort: None,
                    };
                    let choose = choose.clone();
                    menu = menu.item(
                        ContextMenuEntry::new(label)
                            .toggleable(IconPosition::End, settings.provider == provider)
                            .handler(move |_, cx| choose(chosen.clone(), cx)),
                    );
                }
                menu
            }
        });
        rows.push(render_row_with_note(
            "Provider",
            self.titles_set_on(TitleRow::Provider, &settings, on_shared, cx),
            provider_description,
            div()
                .debug_selector(|| "title-provider".into())
                .child(
                    DropdownMenu::new("title-provider", settings.provider.label(), menu)
                        .settings_select(),
                )
                .into_any_element(),
            cx,
        ));

        let models = info.map(|info| info.models.clone()).unwrap_or_default();
        let model = models.iter().find(|model| model.id == settings.model());
        let model_label: SharedString = model
            .map(|model| model.name.clone())
            .unwrap_or_else(|| settings.model().to_string())
            .into();
        let menu = ContextMenu::build(window, cx, {
            let settings = settings.clone();
            let models = models.clone();
            let choose = choose.clone();
            move |mut menu, _, _| {
                for model in &models {
                    let effort = settings
                        .effort()
                        .filter(|effort| model.efforts.iter().any(|offered| offered == effort))
                        .filter(|effort| Some(*effort) != settings.provider.default_effort())
                        .map(str::to_string);
                    let chosen = TitleGeneration {
                        model: (model.id != settings.provider.default_model())
                            .then(|| model.id.clone()),
                        effort,
                        ..settings.clone()
                    };
                    let choose = choose.clone();
                    menu = menu.toggleable_entry(
                        model.name.clone(),
                        model.id == settings.model(),
                        IconPosition::End,
                        None,
                        move |_, cx| choose(chosen.clone(), cx),
                    );
                }
                menu
            }
        });
        rows.push(render_row_with_note(
            "Model",
            self.titles_set_on(TitleRow::Model, &settings, on_shared, cx),
            "The model the CLI writes titles with.",
            div()
                .debug_selector(|| "title-model".into())
                .child(
                    DropdownMenu::new("title-model", model_label, menu)
                        .settings_select()
                        .disabled(models.is_empty()),
                )
                .into_any_element(),
            cx,
        ));

        let efforts = model.map(|model| model.efforts.clone()).unwrap_or_default();
        if !efforts.is_empty() {
            let current = settings
                .effort()
                .filter(|effort| efforts.iter().any(|offered| offered == effort))
                .unwrap_or(&efforts[0])
                .to_string();
            let menu = ContextMenu::build(window, cx, {
                let settings = settings.clone();
                let current = current.clone();
                move |mut menu, _, _| {
                    for effort in &efforts {
                        let chosen = TitleGeneration {
                            effort: (Some(effort.as_str()) != settings.provider.default_effort())
                                .then(|| effort.clone()),
                            ..settings.clone()
                        };
                        let choose = choose.clone();
                        menu = menu.toggleable_entry(
                            effort_label(effort),
                            *effort == current,
                            IconPosition::End,
                            None,
                            move |_, cx| choose(chosen.clone(), cx),
                        );
                    }
                    menu
                }
            });
            rows.push(render_row_with_note(
                "Reasoning effort",
                self.titles_set_on(TitleRow::Effort, &settings, on_shared, cx),
                "How much the model thinks before it writes a title.",
                div()
                    .debug_selector(|| "title-effort".into())
                    .child(
                        DropdownMenu::new("title-effort", effort_label(&current), menu)
                            .settings_select(),
                    )
                    .into_any_element(),
                cx,
            ));
        }
        rows
    }
}

/// What a thread titles row changes.
type ChooseTitles = Rc<dyn Fn(TitleGeneration, &mut App)>;

/// A Thread titles row, for its "Set on" note.
#[derive(Clone, Copy, PartialEq)]
enum TitleRow {
    Generate,
    Provider,
    Model,
    Effort,
}

impl TitleRow {
    fn id(self) -> &'static str {
        match self {
            TitleRow::Generate => "generate-titles",
            TitleRow::Provider => "title-provider",
            TitleRow::Model => "title-model",
            TitleRow::Effort => "title-effort",
        }
    }
}

/// A row's value, to compare and to show: the model's name from what `providers` offer.
fn title_value(
    row: TitleRow,
    settings: &TitleGeneration,
    providers: &[TitleProviderInfo],
) -> (String, SharedString) {
    match row {
        TitleRow::Generate => (
            settings.enabled.to_string(),
            if settings.enabled { "On" } else { "Off" }.into(),
        ),
        TitleRow::Provider => (
            settings.provider.label().to_string(),
            settings.provider.label().into(),
        ),
        TitleRow::Model => {
            let name = providers
                .iter()
                .filter(|info| info.provider == settings.provider)
                .flat_map(|info| &info.models)
                .find(|model| model.id == settings.model())
                .map_or_else(|| settings.model().to_string(), |model| model.name.clone());
            (settings.model().to_string(), name.into())
        }
        TitleRow::Effort => (
            settings.effort().unwrap_or_default().to_string(),
            settings
                .effort()
                .map_or_else(|| "Default".to_string(), effort_label)
                .into(),
        ),
    }
}

/// What "Use shared settings" means for thread titles: "On · Claude · Claude Haiku 5.5 · Low".
fn titles_summary(settings: &TitleGeneration, providers: &[TitleProviderInfo]) -> String {
    if !settings.enabled {
        return "Off".to_string();
    }
    let mut parts = vec![
        "On".to_string(),
        settings.provider.label().to_string(),
        title_value(TitleRow::Model, settings, providers)
            .1
            .to_string(),
    ];
    // As its row, which a model that takes no effort hasn't.
    let takes_effort = providers
        .iter()
        .filter(|info| info.provider == settings.provider)
        .flat_map(|info| &info.models)
        .find(|model| model.id == settings.model())
        .is_none_or(|model| !model.efforts.is_empty());
    parts.extend(settings.effort().filter(|_| takes_effort).map(effort_label));
    parts.join(" · ")
}
