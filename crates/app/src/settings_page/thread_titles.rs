//! Settings › Thread titles: whether and how agentZ names threads, with the CLI, model and
//! effort that write titles, on Shared or one machine.

use std::rc::Rc;

use agentz_protocol::title_generation::{
    TitleGeneration, TitleProvider, TitleProviderInfo, effort_label,
};
use gpui::{AnyElement, App, Context, Window};
use ui::{Switch, prelude::*};

use super::cli_rows::{ChooseCli, CliRows, render_cli_rows};
use super::header::PageHeader;
use super::rows::{render_row_with_note, render_section_with_note};
use super::{SettingsPage, sharing};
use crate::shared_settings::SharedSection;

impl SettingsPage {
    /// The page's header, with the machine whose titles it shows, as on the Agents page.
    pub(super) fn thread_titles_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PageHeader {
        self.behavior_header("Thread titles", "titles-machine", window, cx)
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
        let machine = match self.behavior_view(cx) {
            sharing::MachineScope::Shared => {
                let settings = self
                    .shared_settings(cx)
                    .title_generation
                    .clone()
                    .unwrap_or_default();
                let providers = self.shared_title_providers(cx);
                let choose: ChooseCli = Rc::new(move |settings, cx| {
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
        let has_multiple = self.has_multiple_machines(cx);
        let follows = !self.sets_own(machine, SharedSection::ThreadTitles, cx);
        let mut rows = Vec::new();
        if has_multiple {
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
        if !has_multiple || !follows {
            let state = client.read(cx).title_generation().clone();
            let writes_shared = follows;
            let choose: ChooseCli = Rc::new(move |settings, cx| {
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
            |this, machine, cx| this.show_scope(sharing::MachineScope::Machine(machine), cx),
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
        choose: ChooseCli,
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

        rows.extend(render_cli_rows(
            &settings,
            providers,
            choose,
            CliRows {
                ids: ["title-provider", "title-model", "title-effort"],
                descriptions: [
                    "The CLI that writes the titles.",
                    "The model the CLI writes titles with.",
                    "How much the model thinks before it writes a title.",
                ],
                missing: if on_shared {
                    "any machine, so threads keep their first message as their title"
                } else {
                    "this machine, so threads keep their first message as their title"
                },
                notes: [TitleRow::Provider, TitleRow::Model, TitleRow::Effort]
                    .map(|row| self.titles_set_on(row, &settings, on_shared, cx)),
            },
            window,
            cx,
        ));
        rows
    }
}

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
