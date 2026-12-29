//! A project page's Skills section (design/skills-sharing topics 3 B and 13 B): the skills
//! the project keeps in its own checkout, linked for every agent while the section's switch
//! is on, and agentZ's skills each kept on or off in the project's threads.

use agentz_protocol::skills::ProjectSkill;
use gpui::{AnyElement, App, Context};
use projects::Project;
use ui::{Switch, ToggleState, prelude::*};
use util::ResultExt as _;

use super::rows::{
    render_loading_row, render_row, render_row_description, render_row_with_details,
    render_section_with_actions,
};
use super::search::wrap_section;
use super::skills::render_error;
use super::{Section, SettingsPage};
use crate::agent_icons::agent_logo_or;
use crate::machines::ProjectKey;

/// Why a project's skills couldn't be read.
pub(super) struct SkillsError {
    message: SharedString,
    /// Its machine wasn't connected, so they're read once it is.
    asks_again: bool,
}

impl SettingsPage {
    /// Asks the copy's machine for the project's skills afresh — a checkout's folders change
    /// with its work — for the Skills section to list.
    pub(super) fn load_project_skills(&mut self, key: ProjectKey, cx: &mut Context<Self>) {
        self.project_skills = Default::default();
        self.project_skills_for = None;
        self.project_skills_error = None;
        let Some(store) = self.machines.read(cx).projects(key.machine, cx) else {
            return;
        };
        let task = store.update(cx, |store, cx| store.project_skills(key.project, cx));
        self._project_skills_load = Some(cx.spawn(async move |this, cx| {
            let skills = task.await;
            this.update(cx, |this, cx| {
                match skills {
                    Ok(skills) => this.project_skills = skills,
                    Err(error) => {
                        log::error!("reading a project's skills failed: {error:#}");
                        let is_connected = this
                            .machines
                            .read(cx)
                            .client(key.machine, cx)
                            .is_some_and(|client| client.read(cx).is_session_loaded());
                        this.project_skills_error = Some(SkillsError {
                            message: format!("Couldn't read the project's skills: {error:#}")
                                .into(),
                            asks_again: !is_connected,
                        });
                    }
                }
                this.project_skills_for = Some(key);
                cx.notify();
            })
            .log_err();
        }));
    }

    /// Reads them again once the machine that wasn't connected is.
    pub(super) fn retry_project_skills(&mut self, cx: &mut Context<Self>) {
        let Section::Project(key) = self.section else {
            return;
        };
        let is_connected = self
            .machines
            .read(cx)
            .client(key.machine, cx)
            .is_some_and(|client| client.read(cx).is_session_loaded());
        if is_connected
            && self
                .project_skills_error
                .as_ref()
                .is_some_and(|error| error.asks_again)
        {
            self.load_project_skills(key, cx);
        }
    }

    /// The section after Repository: the skills the checkout keeps, the "Give every agent"
    /// switch that links them for the agents that read another folder, and a switch per
    /// agentZ skill.
    pub(super) fn render_project_skills(
        &self,
        key: ProjectKey,
        project: &Project,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let store = self.machines.read(cx).projects(key.machine, cx);
        let share = project.share_project_skills;
        let share_switch = store.map(|store| {
            Switch::new("share-project-skills", share.into()).on_click(cx.listener(
                move |this, state, _, cx| {
                    store.update(cx, |store, cx| {
                        store.set_project_skills(key.project, *state == ToggleState::Selected, cx)
                    });
                    // The linked readers the list names change with the switch.
                    this.load_project_skills(key, cx);
                },
            ))
        });
        let section = render_section_with_actions(
            "Skills",
            self.project_skill_rows(key, project, cx),
            share_switch
                .map(|switch| {
                    div()
                        .debug_selector(|| "share-project-skills".into())
                        .child(switch)
                        .into_any_element()
                })
                .unwrap_or_else(|| gpui::Empty.into_any_element()),
            cx,
        );
        // Why the switch's links aren't there, or are still: it says nothing of that itself.
        let error = self
            .project_skills
            .error
            .as_ref()
            .filter(|_| self.project_skills_for == Some(key))
            .map(|error| {
                let failed = if share {
                    "Couldn't link this project's skills"
                } else {
                    "Couldn't remove the links to this project's skills"
                };
                render_error(format!("{failed}: {error}").into(), "project-skills-error")
            });
        wrap_section(section, |section| {
            v_flex()
                .gap_2()
                .child(section)
                .child(render_row_description(
                    "Give every agent this project's skills: agentZ links them into the \
                     folders other agents read, in this checkout and its worktrees and \
                     pastures, hidden from git.",
                ))
                .children(error)
                .into_any_element()
        })
    }

    /// The section's rows: the project's own skills by folder with the agents that load them,
    /// then a switch per skill of agentZ's.
    fn project_skill_rows(
        &self,
        key: ProjectKey,
        project: &Project,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let loaded = self.project_skills_for == Some(key);
        let client = self.machines.read(cx).client(key.machine, cx);
        let installed: Vec<_> = client
            .as_ref()
            .map(|client| {
                client
                    .read(cx)
                    .registry()
                    .read(cx)
                    .agents()
                    .iter()
                    .filter(|agent| {
                        agent.supports_current_platform()
                            && client.read(cx).is_installed(agent.id(), cx)
                    })
                    .map(|agent| agent.id().clone())
                    .collect()
            })
            .unwrap_or_default();
        let agentz_skills = client
            .map(|client| client.read(cx).skills().to_vec())
            .unwrap_or_default();
        let mut rows = Vec::new();
        if !loaded {
            rows.push(crate::quick_loading::shown_once_slow(
                "project-skills-loading",
                "project-skills-loading",
                render_loading_row("Looking for skills…"),
            ));
        } else if let Some(error) = &self.project_skills_error {
            rows.push(
                div()
                    .px_4()
                    .py_3()
                    .child(render_error(error.message.clone(), "project-skills-unread"))
                    .into_any_element(),
            );
        } else if self.project_skills.skills.is_empty() && agentz_skills.is_empty() {
            rows.push(muted_row(
                "No skills yet — the project's skills folders are empty, and agentZ has none.",
            ));
        } else {
            for skill in &self.project_skills.skills {
                rows.push(render_project_skill_row(skill, &installed, cx));
            }
        }
        if !agentz_skills.is_empty() {
            rows.push(
                div()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .child(
                        Label::new("agentZ's skills")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            );
            let kept_off = project.kept_off_skills.clone();
            let store = store_for_rows(self, key, cx);
            for skill in agentz_skills {
                let name = skill.name.clone();
                let off = kept_off.contains(&name);
                let store = store.clone();
                rows.push(render_row(
                    name.clone(),
                    skill.description,
                    div()
                        .debug_selector({
                            let name = name.clone();
                            move || format!("project-skill-switch-{name}")
                        })
                        .child(
                            Switch::new(
                                SharedString::from(format!("project-skill-{name}")),
                                (!off).into(),
                            )
                            .on_click(move |state, _, cx| {
                                let Some(store) = &store else {
                                    return;
                                };
                                store.update(cx, |store, cx| {
                                    store.set_project_skill_kept_off(
                                        key.project,
                                        name.clone(),
                                        *state != ToggleState::Selected,
                                        cx,
                                    )
                                });
                            }),
                        )
                        .into_any_element(),
                    cx,
                ));
            }
        }
        rows
    }
}

/// The store the shown copy's switches send to.
fn store_for_rows(
    page: &SettingsPage,
    key: ProjectKey,
    cx: &App,
) -> Option<gpui::Entity<crate::project_store::ProjectStore>> {
    page.machines.read(cx).projects(key.machine, cx)
}

/// A muted one-line row.
fn muted_row(text: &'static str) -> AnyElement {
    div()
        .px_4()
        .py_3()
        .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        .into_any_element()
}

/// A project skill's row: its name and description, then its folder, the agents that load it
/// there, and the agents it doesn't reach — which the switch's links cover.
fn render_project_skill_row(
    skill: &ProjectSkill,
    installed: &[agentz_protocol::agents::AgentId],
    cx: &App,
) -> AnyElement {
    let missing: Vec<_> = installed
        .iter()
        .filter(|agent| !skill.agents.contains(agent))
        .cloned()
        .collect();
    let mut reach = h_flex().gap_1p5().items_center().child(
        Label::new(skill.folder.display().to_string())
            .size(LabelSize::Small)
            .color(Color::Muted),
    );
    for agent in &skill.agents {
        reach = reach.child(
            agent_logo_or(agent, IconName::Sparkle, Color::Muted, cx).size(IconSize::XSmall),
        );
    }
    if !missing.is_empty() {
        reach = reach.child(
            Label::new("not")
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        );
        for agent in &missing {
            reach = reach.child(div().opacity(0.5).child(
                agent_logo_or(agent, IconName::Sparkle, Color::Muted, cx).size(IconSize::XSmall),
            ));
        }
    }
    render_row_with_details(
        skill.name.clone(),
        skill.description.clone(),
        Some(reach.into_any_element()),
        gpui::Empty.into_any_element(),
        cx,
    )
}
