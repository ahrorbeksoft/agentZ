//! Shared's question when a machine that uses shared settings has a skill of its own named as
//! one of Shared's (design/skills-sharing topic 12 B): asked once, on Shared's row, "Devbox 1
//! has its own review." with Keep Devbox 1's (it stays the machine's own, and Shared's isn't
//! given there) and Use Shared's (Shared's replaces it).

use gpui::{AnyElement, App, Context};
use ui::prelude::*;

use super::super::SettingsPage;
use crate::machines::MachineId;
use crate::shared_settings::{self, SkillConflictChoice};

impl SettingsPage {
    /// The machines with their lists loaded that have a skill of their own named `name`, not
    /// answered yet, with their labels.
    fn skill_conflict_machines(&self, name: &str, cx: &App) -> Vec<(MachineId, SharedString)> {
        let shared = self.shared_settings(cx);
        self.machines
            .read(cx)
            .clients()
            .iter()
            .map(|client| client.read(cx))
            .filter(|client| client.is_session_loaded())
            .filter(|client| {
                shared_settings::skill_conflicts(shared, client.machine(), client.skills())
                    .iter()
                    .any(|conflict| conflict == name)
            })
            .map(|client| (client.machine(), client.label().clone()))
            .collect()
    }

    /// The question's line for each machine with its own `name`, under Shared's row.
    pub(super) fn render_skill_conflicts(
        &self,
        index: usize,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.skill_conflict_machines(name, cx)
            .into_iter()
            .enumerate()
            .map(|(position, (machine, label))| {
                let id = format!("{index}-{position}");
                let keep_name = name.to_string();
                let use_name = name.to_string();
                h_flex()
                    .debug_selector({
                        let id = id.clone();
                        move || format!("skill-conflict-{id}")
                    })
                    .gap_2()
                    .child(
                        Label::new(format!("{label} has its own {name}."))
                            .size(LabelSize::XSmall)
                            .color(Color::Warning),
                    )
                    .child(
                        div()
                            .debug_selector({
                                let id = id.clone();
                                move || format!("skill-conflict-keep-{id}")
                            })
                            .child(
                                Button::new(
                                    SharedString::from(format!("skill-conflict-keep-{id}")),
                                    format!("Keep {label}'s"),
                                )
                                .style(ButtonStyle::Subtle)
                                .label_size(LabelSize::XSmall)
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.answer_skill_conflict(
                                            machine,
                                            keep_name.clone(),
                                            SkillConflictChoice::KeepOwn,
                                            cx,
                                        )
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector({
                                let id = id.clone();
                                move || format!("skill-conflict-use-{id}")
                            })
                            .child(
                                Button::new(
                                    SharedString::from(format!("skill-conflict-use-{id}")),
                                    "Use Shared's",
                                )
                                .style(ButtonStyle::Subtle)
                                .label_size(LabelSize::XSmall)
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.answer_skill_conflict(
                                            machine,
                                            use_name.clone(),
                                            SkillConflictChoice::UseShared,
                                            cx,
                                        )
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// Notes the answer, which the machines' sync then follows: Use Shared's has Shared's
    /// replace the machine's, Keep leaves it be.
    fn answer_skill_conflict(
        &mut self,
        machine: MachineId,
        name: String,
        choice: SkillConflictChoice,
        cx: &mut Context<Self>,
    ) {
        self.update_shared(
            |shared| {
                shared
                    .sharing_mut(machine)
                    .skill_conflicts
                    .insert(name, choice);
            },
            cx,
        );
        cx.notify();
    }
}
