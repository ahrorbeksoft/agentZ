//! Settings › Dictation › Clean-up (`design/dictation-2`, topics 9 A, 10 A and 11 E): a switch,
//! off by default; the Provider, Model and Effort rows of Thread titles, kept in the app's
//! settings and run by this machine's server (in the web app, by the machine picked, else the
//! thread's); the instructions, Built-in or Custom; and Try It, which cleans up Ovoz's test
//! sentence and shows what came back and how long it took, or why it failed.

use agentz_protocol::title_generation::{
    TitleGeneration, TitleProvider, TitleProviderInfo, effort_label,
};
use gpui::{AnyElement, Context, Focusable as _, Task, Window, px};
use ui::{ContextMenu, ContextMenuEntry, DropdownMenu, IconPosition, Switch, prelude::*};

use super::super::SettingsPage;
use super::super::rows::{SettingsSelect as _, render_row, render_section_with_note};
use crate::app_settings::{CleanupInstructions, DictationCleanup, DictationSettings};
use crate::controls::field_frame;
use crate::dictation::cleanup;
use crate::dictation::vocabulary::Vocabulary;
use crate::machines::{MachineId, Machines};

/// Try It's last run.
#[derive(Default)]
pub(in crate::settings_page) enum CleanupTry {
    #[default]
    Idle,
    Trying(#[allow(dead_code)] Task<()>),
    Done {
        text: SharedString,
        took_ms: u128,
    },
    Failed(SharedString),
}

impl SettingsPage {
    /// The machine whose CLIs the rows offer and Try It runs: this one, or in the web app the
    /// one picked, else the first.
    fn cleanup_machine(&self, cleanup: &DictationCleanup, cx: &Context<Self>) -> MachineId {
        let first = Machines::local(cx).read(cx).machine();
        cleanup::machine(cleanup, Some(first))
    }

    fn update_cleanup(&self, cx: &mut gpui::App, change: impl FnOnce(&mut DictationCleanup)) {
        self.app_settings.update(cx, |store, cx| {
            store.update(|settings| change(&mut settings.dictation.cleanup), cx)
        });
    }

    /// Keeps the editor's text as the custom instructions.
    pub(in crate::settings_page) fn cleanup_instructions_changed(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let text = self.cleanup_instructions_input.read(cx).text().to_string();
        let current = &self.app_settings.read(cx).settings().dictation.cleanup;
        if current.custom_instructions != text {
            self.update_cleanup(cx, |cleanup| cleanup.custom_instructions = text);
        }
    }

    pub(super) fn render_dictation_cleanup(
        &self,
        settings: &DictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cleanup = settings.cleanup.clone();
        let page = cx.entity().downgrade();
        let mut rows = vec![render_row(
            "Clean up dictations",
            "When you finish a dictation of three words or more, a coding agent's CLI drops filler \
             words and fixes grammar, punctuation and misheard words. Only the text is sent.",
            div()
                .debug_selector(|| "dictation-cleanup".into())
                .child(
                    Switch::new("dictation-cleanup", cleanup.enabled.into()).on_click(
                        move |state, _, cx| {
                            let on = *state == ToggleState::Selected;
                            page.update(cx, |page, cx| {
                                page.update_cleanup(cx, |cleanup| cleanup.enabled = on)
                            })
                            .ok();
                        },
                    ),
                )
                .into_any_element(),
            cx,
        )];
        if cleanup.enabled {
            if cfg!(target_family = "wasm") {
                rows.push(self.render_cleanup_machine_row(&cleanup, window, cx));
            }
            let machine = self.cleanup_machine(&cleanup, cx);
            let providers = Machines::global(cx)
                .read(cx)
                .client(machine, cx)
                .map(|client| client.read(cx).title_generation().providers.clone())
                .unwrap_or_default();
            rows.extend(self.render_cleanup_cli_rows(&cleanup, &providers, window, cx));
            rows.push(self.render_instructions_row(&cleanup, window, cx));
            if cleanup.instructions == CleanupInstructions::Custom {
                rows.push(self.render_cleanup_editor(window, cx));
            }
            rows.push(self.render_try_it_row(&cleanup, cx));
        }
        render_section_with_note(
            "Clean-up",
            rows,
            "Shorter dictations go in as heard. While it works the words stay dimmed; Skip or \
             Escape keeps them as heard, and Undo after it brings them back.",
            cx,
        )
    }

    fn render_cleanup_machine_row(
        &self,
        cleanup: &DictationCleanup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machines: Vec<(MachineId, SharedString)> = Machines::global(cx)
            .read(cx)
            .clients()
            .iter()
            .map(|client| {
                let client = client.read(cx);
                (client.machine(), client.label().clone())
            })
            .collect();
        let current = cleanup.machine;
        let label: SharedString = current
            .and_then(|current| {
                machines
                    .iter()
                    .find(|(machine, _)| *machine == current)
                    .map(|(_, name)| name.clone())
            })
            .unwrap_or_else(|| "The thread's machine".into());
        let page = cx.entity().downgrade();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            let thread_page = page.clone();
            menu = menu.toggleable_entry(
                "The thread's machine",
                current.is_none(),
                IconPosition::End,
                None,
                move |_, cx| {
                    thread_page
                        .update(cx, |page, cx| {
                            page.update_cleanup(cx, |cleanup| cleanup.machine = None)
                        })
                        .ok();
                },
            );
            menu = menu.separator();
            for (machine, name) in &machines {
                let machine = *machine;
                let page = page.clone();
                menu = menu.toggleable_entry(
                    name.clone(),
                    current == Some(machine),
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        page.update(cx, |page, cx| {
                            page.update_cleanup(cx, |cleanup| cleanup.machine = Some(machine))
                        })
                        .ok();
                    },
                );
            }
            menu
        });
        render_row(
            "Machine",
            "Whose CLI cleans up: a browser runs none of its own.",
            div()
                .debug_selector(|| "dictation-cleanup-machine".into())
                .child(
                    DropdownMenu::new("dictation-cleanup-machine", label, menu).settings_select(),
                )
                .into_any_element(),
            cx,
        )
    }

    /// Thread titles' Provider, Model and Effort rows, for clean-up's own choice.
    fn render_cleanup_cli_rows(
        &self,
        cleanup: &DictationCleanup,
        providers: &[TitleProviderInfo],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let generation = TitleGeneration {
            enabled: true,
            provider: cleanup.provider.clone(),
            model: cleanup.model.clone(),
            effort: cleanup.effort.clone(),
        };
        let page = cx.entity().downgrade();
        let choose = move |chosen: TitleGeneration, cx: &mut gpui::App| {
            page.update(cx, |page, cx| {
                page.update_cleanup(cx, |cleanup| {
                    cleanup.provider = chosen.provider;
                    cleanup.model = chosen.model;
                    cleanup.effort = chosen.effort;
                })
            })
            .ok();
        };
        let mut rows = Vec::new();
        let info = providers
            .iter()
            .find(|info| info.provider == generation.provider);
        let description: SharedString = match info {
            None if providers.is_empty() => "Looking for the CLIs installed…".into(),
            Some(info) if !info.installed => format!(
                "{} isn't installed on this machine, so dictations go in as heard.",
                generation.provider.program().unwrap_or("Its CLI"),
            )
            .into(),
            _ => "The CLI that cleans up.".into(),
        };
        let menu = ContextMenu::build(window, cx, {
            let generation = generation.clone();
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
                            .toggleable(IconPosition::End, generation.provider == provider)
                            .handler(move |_, cx| choose(chosen.clone(), cx)),
                    );
                }
                menu
            }
        });
        rows.push(render_row(
            "Provider",
            description,
            div()
                .debug_selector(|| "dictation-cleanup-provider".into())
                .child(
                    DropdownMenu::new(
                        "dictation-cleanup-provider",
                        generation.provider.label(),
                        menu,
                    )
                    .settings_select(),
                )
                .into_any_element(),
            cx,
        ));

        let models = info.map(|info| info.models.clone()).unwrap_or_default();
        let model = models.iter().find(|model| model.id == generation.model());
        let model_label: SharedString = model
            .map(|model| model.name.clone())
            .unwrap_or_else(|| generation.model().to_string())
            .into();
        let menu = ContextMenu::build(window, cx, {
            let generation = generation.clone();
            let models = models.clone();
            let choose = choose.clone();
            move |mut menu, _, _| {
                for model in &models {
                    let effort = generation
                        .effort()
                        .filter(|effort| model.efforts.iter().any(|offered| offered == effort))
                        .filter(|effort| Some(*effort) != generation.provider.default_effort())
                        .map(str::to_string);
                    let chosen = TitleGeneration {
                        model: (model.id != generation.provider.default_model())
                            .then(|| model.id.clone()),
                        effort,
                        ..generation.clone()
                    };
                    let choose = choose.clone();
                    menu = menu.toggleable_entry(
                        model.name.clone(),
                        model.id == generation.model(),
                        IconPosition::End,
                        None,
                        move |_, cx| choose(chosen.clone(), cx),
                    );
                }
                menu
            }
        });
        rows.push(render_row(
            "Model",
            "The model the CLI cleans up with.",
            div()
                .debug_selector(|| "dictation-cleanup-model".into())
                .child(
                    DropdownMenu::new("dictation-cleanup-model", model_label, menu)
                        .settings_select()
                        .disabled(models.is_empty()),
                )
                .into_any_element(),
            cx,
        ));

        let efforts = model.map(|model| model.efforts.clone()).unwrap_or_default();
        if !efforts.is_empty() {
            let current = generation
                .effort()
                .filter(|effort| efforts.iter().any(|offered| offered == effort))
                .unwrap_or(&efforts[0])
                .to_string();
            let menu = ContextMenu::build(window, cx, {
                let generation = generation.clone();
                let current = current.clone();
                move |mut menu, _, _| {
                    for effort in &efforts {
                        let chosen = TitleGeneration {
                            effort: (Some(effort.as_str()) != generation.provider.default_effort())
                                .then(|| effort.clone()),
                            ..generation.clone()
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
            rows.push(render_row(
                "Reasoning effort",
                "How much the model thinks before it answers.",
                div()
                    .debug_selector(|| "dictation-cleanup-effort".into())
                    .child(
                        DropdownMenu::new("dictation-cleanup-effort", effort_label(&current), menu)
                            .settings_select(),
                    )
                    .into_any_element(),
                cx,
            ));
        }
        rows
    }

    fn render_instructions_row(
        &self,
        cleanup: &DictationCleanup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = cleanup.instructions;
        let page = cx.entity().downgrade();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for (value, label) in [
                (CleanupInstructions::BuiltIn, "Built-in"),
                (CleanupInstructions::Custom, "Custom"),
            ] {
                let page = page.clone();
                menu = menu.toggleable_entry(
                    label,
                    current == value,
                    IconPosition::End,
                    None,
                    move |window, cx| {
                        page.update(cx, |page, cx| {
                            if value == CleanupInstructions::Custom {
                                page.start_custom_instructions(window, cx);
                            }
                            page.update_cleanup(cx, |cleanup| cleanup.instructions = value)
                        })
                        .ok();
                    },
                );
            }
            menu
        });
        let label = match current {
            CleanupInstructions::BuiltIn => "Built-in",
            CleanupInstructions::Custom => "Custom",
        };
        render_row(
            "Instructions",
            "What the CLI is told to do with the words: Built-in fixes punctuation, filler words \
             and spoken corrections.",
            div()
                .debug_selector(|| "dictation-cleanup-instructions".into())
                .child(
                    DropdownMenu::new("dictation-cleanup-instructions", label, menu)
                        .settings_select(),
                )
                .into_any_element(),
            cx,
        )
    }

    /// Custom starts as the built-in instructions, to edit.
    fn start_custom_instructions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let custom = self
            .app_settings
            .read(cx)
            .settings()
            .dictation
            .cleanup
            .custom_instructions
            .clone();
        let text = if custom.trim().is_empty() {
            cleanup::BUILT_IN.to_string()
        } else {
            custom
        };
        self.cleanup_instructions_input
            .update(cx, |input, cx| input.set_text(text, cx));
        window.focus(&self.cleanup_instructions_input.focus_handle(cx), cx);
    }

    fn render_cleanup_editor(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let input = self.cleanup_instructions_input.clone();
        let is_focused = input.read(cx).focus_handle(cx).is_focused(window);
        div()
            .debug_selector(|| "dictation-cleanup-editor".into())
            .p_3()
            .child(
                field_frame(is_focused, false, cx)
                    .id("dictation-cleanup-editor")
                    .h_auto()
                    .min_h(px(120.))
                    .py_1p5()
                    .items_start()
                    .cursor_text()
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.cleanup_instructions_input.focus_handle(cx), cx);
                    }))
                    .child(div().flex_1().min_w_0().child(input)),
            )
            .into_any_element()
    }

    /// Try It: Ovoz's test sentence, cleaned up with these settings.
    fn render_try_it_row(&self, cleanup: &DictationCleanup, cx: &mut Context<Self>) -> AnyElement {
        let trying = matches!(self.cleanup_try, CleanupTry::Trying(_));
        let (description, color): (SharedString, Color) = match &self.cleanup_try {
            CleanupTry::Idle => (format!("Sends “{}”.", cleanup::TRY_IT).into(), Color::Muted),
            CleanupTry::Trying(_) => (
                format!("Sending “{}”…", cleanup::TRY_IT).into(),
                Color::Muted,
            ),
            CleanupTry::Done { text, took_ms } => (
                format!("“{text}” · {:.1} s", *took_ms as f64 / 1000.).into(),
                Color::Default,
            ),
            CleanupTry::Failed(message) => (message.clone(), Color::Error),
        };
        let cleanup = cleanup.clone();
        let button = Button::new(
            "dictation-cleanup-try",
            if trying { "Trying…" } else { "Try It" },
        )
        .style(ButtonStyle::Outlined)
        .label_size(LabelSize::Small)
        .disabled(trying)
        .on_click(cx.listener(move |this, _, _, cx| this.try_cleanup(cleanup.clone(), cx)));
        div()
            .debug_selector(|| "dictation-cleanup-try".into())
            .child(render_row(
                "Try it",
                "",
                div()
                    .debug_selector(|| "dictation-cleanup-try-button".into())
                    .child(button)
                    .into_any_element(),
                cx,
            ))
            .child(
                div()
                    .px_3()
                    .pb_3()
                    .debug_selector(|| "dictation-cleanup-try-result".into())
                    .child(Label::new(description).size(LabelSize::Small).color(color)),
            )
            .into_any_element()
    }

    fn try_cleanup(&mut self, settings: DictationCleanup, cx: &mut Context<Self>) {
        let machine = self.cleanup_machine(&settings, cx);
        // With the vocabulary's words, as a dictation is cleaned up.
        let glossary =
            Vocabulary::new(&self.app_settings.read(cx).settings().dictation.vocabulary).hints;
        let request = cleanup::clean(
            cleanup::TRY_IT.to_string(),
            &settings,
            glossary,
            machine,
            cx,
        );
        self.cleanup_try = CleanupTry::Trying(cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.cleanup_try = match result {
                    Ok(cleaned) => CleanupTry::Done {
                        text: cleaned.text.into(),
                        took_ms: cleaned.took.as_millis(),
                    },
                    Err(error) => CleanupTry::Failed(format!("{error:#}").into()),
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}
