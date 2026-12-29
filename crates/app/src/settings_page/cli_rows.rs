//! The Provider, Model and Reasoning effort rows of what an installed CLI writes: thread titles
//! and dictation's clean-up.

use std::rc::Rc;

use agentz_protocol::title_generation::{
    TitleGeneration, TitleProvider, TitleProviderInfo, effort_label,
};
use gpui::{AnyElement, App, Window};
use ui::{ContextMenu, ContextMenuEntry, DropdownMenu, IconPosition, prelude::*};

use super::rows::{SettingsSelect as _, render_row_with_note};

/// Keeps what a row's menu picked.
pub(super) type ChooseCli = Rc<dyn Fn(TitleGeneration, &mut App)>;

/// What differs between the pages, the provider's first, then the model's and the effort's.
pub(super) struct CliRows {
    pub(super) ids: [&'static str; 3],
    pub(super) descriptions: [&'static str; 3],
    /// After "codex isn't installed on": where, and what happens then.
    pub(super) missing: &'static str,
    /// After each title.
    pub(super) notes: [Option<AnyElement>; 3],
}

pub(super) fn render_cli_rows(
    settings: &TitleGeneration,
    providers: &[TitleProviderInfo],
    choose: ChooseCli,
    CliRows {
        ids: [provider_id, model_id, effort_id],
        descriptions,
        missing,
        notes: [provider_note, model_note, effort_note],
    }: CliRows,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    let info = providers
        .iter()
        .find(|info| info.provider == settings.provider);
    let provider_description: SharedString = match info {
        None if providers.is_empty() => "Looking for the CLIs installed…".into(),
        Some(info) if !info.installed => format!(
            "{} isn't installed on {missing}.",
            settings.provider.program().unwrap_or("Its CLI"),
        )
        .into(),
        _ => descriptions[0].into(),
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
        provider_note,
        provider_description,
        div()
            .debug_selector(move || provider_id.into())
            .child(
                DropdownMenu::new(provider_id, settings.provider.label(), menu).settings_select(),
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
        model_note,
        descriptions[1],
        div()
            .debug_selector(move || model_id.into())
            .child(
                DropdownMenu::new(model_id, model_label, menu)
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
            effort_note,
            descriptions[2],
            div()
                .debug_selector(move || effort_id.into())
                .child(DropdownMenu::new(effort_id, effort_label(&current), menu).settings_select())
                .into_any_element(),
            cx,
        ));
    }
    rows
}
