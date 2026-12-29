//! Settings › Artifacts: when artifacts open by themselves, and the defaults designs start
//! with, which a project's page can set for its own.

use std::rc::Rc;

use agentz_protocol::artifacts::{DesignDefaults, DesignSizes, VariantsAs};
use gpui::{AnyElement, App, Context, Window};
use ui::{
    ContextMenu, DropdownMenu, IconPosition, Switch, ToggleButtonGroup, ToggleButtonGroupStyle,
    ToggleButtonSimple, prelude::*,
};

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::{
    ResetToDefault, StepperButton, render_row_with_reset, render_section_with_note, render_stepper,
};
use super::sharing::MachineScope;
use crate::app_settings::ArtifactAutoOpen;
use crate::machines::ProjectKey;
use crate::settings_page::rows::SettingsSelect as _;
use crate::shared_settings::SharedSection;

impl SettingsPage {
    /// What a publish opens, and the design defaults given to agents.
    pub(super) fn render_artifacts(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let scope = self.behavior_view(cx);
        let has_multiple = self.has_multiple_machines(cx);
        let mut rows = vec![self.render_artifact_auto_open_row(window, cx)];
        let show_design_rows = match scope {
            MachineScope::Shared => true,
            MachineScope::Machine(machine) => {
                let follows = !self.sets_own(machine, SharedSection::DesignDefaults, cx);
                if has_multiple {
                    let shared = self.shared_settings(cx).design_defaults.unwrap_or_default();
                    rows.push(self.render_use_shared_row(
                        machine,
                        SharedSection::DesignDefaults,
                        shared.summary(),
                        cx,
                    ));
                }
                !has_multiple || !follows
            }
        };
        if show_design_rows {
            rows.extend(self.render_design_default_rows(DesignTarget::Scope(scope), cx));
        }
        let mut note = "Given to agents as defaults for their designs; they may change them for \
                        a project."
            .to_string();
        if scope == MachineScope::Shared
            && let Some(own) = self.own_note(SharedSection::DesignDefaults, cx)
        {
            note.push(' ');
            note.push_str(&own);
        }
        vec![render_section_with_note("Artifacts", rows, note, cx)]
    }

    /// When a publish opens its page by itself (`design/artifacts`, topic 3, with every
    /// choice, as its comment asked).
    fn render_artifact_auto_open_row(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.app_settings.read(cx).settings().artifact_auto_open;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in ArtifactAutoOpen::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.artifact_auto_open = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Open in the browser",
            "When a page an agent publishes opens by itself. Otherwise its card's Open does it.",
            div()
                .debug_selector(|| "artifact-auto-open".to_string())
                .child(
                    DropdownMenu::new("artifact-auto-open", current.label(), menu)
                        .settings_select(),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, artifact_auto_open),
            cx,
        )
    }

    /// The design defaults' rows (`design/artifacts-2`, topic 21): Settings › Artifacts' (Shared
    /// or one machine), or a project's own on its machine.
    pub(super) fn render_design_default_rows(
        &self,
        target: DesignTarget,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let is_project = matches!(target, DesignTarget::Project(_));
        let defaults = match target {
            DesignTarget::Scope(MachineScope::Shared) => {
                self.shared_settings(cx).design_defaults.unwrap_or_default()
            }
            DesignTarget::Scope(MachineScope::Machine(machine)) => self
                .machines
                .read(cx)
                .client(machine, cx)
                .map(|client| client.read(cx).design_settings().general)
                .unwrap_or_default(),
            DesignTarget::Project(key) => self
                .machines
                .read(cx)
                .client(key.machine, cx)
                .map(|client| {
                    client
                        .read(cx)
                        .design_settings()
                        .for_project(Some(key.project))
                })
                .unwrap_or_default(),
        };
        let prefix = if is_project {
            "project-design"
        } else {
            "design"
        };
        let change = |change: Rc<dyn Fn(&mut DesignDefaults)>| -> Rc<dyn Fn(&mut App)> {
            let store = self.app_settings.clone();
            match target {
                DesignTarget::Scope(MachineScope::Shared) => Rc::new(move |cx: &mut App| {
                    let change = change.clone();
                    store.update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                let mut next = settings.shared.design_defaults.unwrap_or_default();
                                change(&mut next);
                                settings.shared.design_defaults = Some(next);
                            },
                            cx,
                        )
                    })
                }),
                DesignTarget::Scope(MachineScope::Machine(machine)) => {
                    let client = self.machines.read(cx).client(machine, cx);
                    let writes_shared = !self.has_multiple_machines(cx)
                        && !self.sets_own(machine, SharedSection::DesignDefaults, cx);
                    Rc::new(move |cx: &mut App| {
                        let Some(client) = &client else {
                            return;
                        };
                        let mut next = client.read(cx).design_settings().general;
                        change(&mut next);
                        client.update(cx, |client, cx| client.choose_design_defaults(next, cx));
                        if writes_shared {
                            store.update(cx, |store, cx| {
                                store.update(
                                    |settings| settings.shared.design_defaults = Some(next),
                                    cx,
                                )
                            });
                        }
                    })
                }
                DesignTarget::Project(key) => {
                    let client = self.machines.read(cx).client(key.machine, cx);
                    Rc::new(move |cx: &mut App| {
                        let Some(client) = &client else {
                            return;
                        };
                        let mut next = client
                            .read(cx)
                            .design_settings()
                            .for_project(Some(key.project));
                        change(&mut next);
                        client.update(cx, |client, cx| {
                            client.choose_project_design_defaults(key.project, Some(next), cx)
                        });
                    })
                }
            }
        };
        let fewer = change(Rc::new(|defaults| {
            defaults.variants = defaults
                .variants
                .saturating_sub(1)
                .max(DesignDefaults::MIN_VARIANTS)
        }));
        let more = change(Rc::new(|defaults| {
            defaults.variants = (defaults.variants + 1).min(DesignDefaults::MAX_VARIANTS)
        }));
        let stepper = render_stepper(
            format!("{prefix}-variants"),
            defaults.variants.to_string(),
            StepperButton::new(
                format!("{prefix}-fewer-variants"),
                defaults.variants <= DesignDefaults::MIN_VARIANTS,
                move |_, _, cx| fewer(cx),
            ),
            StepperButton::new(
                format!("{prefix}-more-variants"),
                defaults.variants >= DesignDefaults::MAX_VARIANTS,
                move |_, _, cx| more(cx),
            ),
            cx,
        );
        let include_today = change(Rc::new(|defaults| {
            defaults.include_today = !defaults.include_today
        }));
        let segments = |id: String,
                        labels: [&'static str; 3],
                        selected: usize,
                        pick: [Rc<dyn Fn(&mut App)>; 3]| {
            let [first, second, third] = pick;
            let selector = id.clone();
            div()
                .debug_selector(move || selector)
                .child(
                    ToggleButtonGroup::single_row(
                        id,
                        [
                            ToggleButtonSimple::new(labels[0], move |_, _, cx| first(cx)),
                            ToggleButtonSimple::new(labels[1], move |_, _, cx| second(cx)),
                            ToggleButtonSimple::new(labels[2], move |_, _, cx| third(cx)),
                        ],
                    )
                    .style(ToggleButtonGroupStyle::Outlined)
                    .label_size(LabelSize::Small)
                    .auto_width()
                    .selected_index(selected),
                )
                .into_any_element()
        };
        // Sizes size the pictures: a live page is one page for every width, which the user
        // resizes, so with live pages alone the row has nothing to say.
        let live_pages_only = defaults.variants_as == VariantsAs::LivePages;
        let sizes = DesignSizes::ALL.map(|sizes| -> Rc<dyn Fn(&mut App)> {
            if live_pages_only {
                return Rc::new(|_| {});
            }
            change(Rc::new(move |defaults| defaults.sizes = sizes))
        });
        let variants_as = VariantsAs::ALL.map(|variants_as| -> Rc<dyn Fn(&mut App)> {
            change(Rc::new(move |defaults| defaults.variants_as = variants_as))
        });
        // A project's own defaults start as Settings › Artifacts', so only those have a default
        // of their own to go back to.
        let initial = DesignDefaults::default();
        let reset = |differs: bool, put_back: fn(&mut DesignDefaults)| {
            (!is_project && differs).then(|| -> ResetToDefault {
                let put_back = change(Rc::new(put_back));
                Box::new(move |_, cx| put_back(cx))
            })
        };
        vec![
            render_row_with_reset(
                "Variants",
                "How many variants a topic has.",
                stepper,
                reset(defaults.variants != initial.variants, |defaults| {
                    defaults.variants = DesignDefaults::default().variants
                }),
                cx,
            ),
            render_row_with_reset(
                "Include today's",
                "Today's version as a variant to keep.",
                Switch::new(
                    SharedString::from(format!("{prefix}-include-today")),
                    defaults.include_today.into(),
                )
                .on_click(move |_, _, cx| include_today(cx))
                .into_any_element(),
                reset(
                    defaults.include_today != initial.include_today,
                    |defaults| defaults.include_today = DesignDefaults::default().include_today,
                ),
                cx,
            ),
            render_row_with_reset(
                "Sizes",
                if live_pages_only {
                    "Pictures only: a live page is one responsive page."
                } else {
                    "The sizes each picture is shown at."
                },
                div()
                    .when(live_pages_only, |control| control.opacity(0.45))
                    .child(segments(
                        format!("{prefix}-sizes"),
                        ["Desktop", "Phone", "Both"],
                        DesignSizes::ALL
                            .iter()
                            .position(|sizes| *sizes == defaults.sizes)
                            .unwrap_or(0),
                        sizes,
                    ))
                    .into_any_element(),
                reset(defaults.sizes != initial.sizes, |defaults| {
                    defaults.sizes = DesignDefaults::default().sizes
                }),
                cx,
            ),
            render_row_with_reset(
                "Variants as",
                "Pictures, live pages, or both.",
                segments(
                    format!("{prefix}-variants-as"),
                    ["Pictures", "Live pages", "Both"],
                    VariantsAs::ALL
                        .iter()
                        .position(|variants_as| *variants_as == defaults.variants_as)
                        .unwrap_or(0),
                    variants_as,
                ),
                reset(defaults.variants_as != initial.variants_as, |defaults| {
                    defaults.variants_as = DesignDefaults::default().variants_as
                }),
                cx,
            ),
        ]
    }
}

/// Which design defaults `render_design_default_rows` reads and writes.
#[derive(Clone, Copy)]
pub(super) enum DesignTarget {
    Scope(MachineScope),
    Project(ProjectKey),
}
