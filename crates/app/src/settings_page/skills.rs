//! Settings › Skills: Zed's Skills page for agentZ's own skills on a machine (design/accounts
//! decisions.md §17, §18), which every agent and account loads. Add Skill offers Add from
//! Folder… and Zed's Create a Skill. Shared's skills (design/settings-2, topic 2) are kept in
//! the app's data directory and given to every machine that uses shared settings.

mod changes;
mod form;
mod github;
mod import;

use std::rc::Rc;

use agentz_protocol::accounts::{AccountId, AgentAccounts};
use agentz_protocol::agents::AgentId;
use agentz_protocol::skills::{SKILL_FILE_NAME, Skill};
use gpui::{AnyElement, App, Context, Window};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use super::accounts_menu::{KeptOffItem, account_groups, render_accounts_menu};
use super::header::PageHeader;
use super::rows::render_row_title;
use super::search::wrap_section;
use super::sharing::{MachineScope, count_summary};
use super::{SettingsPage, account_entry, account_tag, on_page, render_section};
use crate::machines::MachineId;
use crate::shared_settings::{self, SharedSection, SharedSkill};

pub(super) use form::SkillForm;
pub(crate) use github::{AddFromGitHubDialog, ReplaceEditedSkillDialog};
pub(crate) use import::ImportSkillsDialog;

/// What Settings › Skills shows.
pub(super) enum SkillsPage {
    List,
    /// Zed's Create a Skill form.
    Create(SkillForm),
}

impl SettingsPage {
    /// The page's crumbs (Create Skill's after Skills, a way back), the machine whose skills
    /// it shows, and Add Skill over the list.
    pub(super) fn skills_header(&self, window: &mut Window, cx: &mut Context<Self>) -> PageHeader {
        let header = PageHeader::new("Skills");
        let header = match &self.skills_page {
            SkillsPage::Create(_) => {
                header.sub_page("Create Skill", "settings-crumb-skills", |this, _, cx| {
                    this.close_skill_form(cx)
                })
            }
            SkillsPage::List => header,
        };
        let machine = match &self.skills_page {
            _ if !self.offers_shared_list(SharedSection::Skills, cx) => None,
            // The form belongs to where it was opened.
            SkillsPage::Create(form) => Some(self.render_scope_label(form.scope, cx)),
            SkillsPage::List => Some(self.render_scope_picker(
                "skills-machine",
                self.lists_view(SharedSection::Skills, cx),
                |this, scope, cx| this.show_lists(scope, cx),
                window,
                cx,
            )),
        };
        let header = header.actions(machine);
        match &self.skills_page {
            SkillsPage::List => header.action(self.render_add_skill_menu(cx)),
            SkillsPage::Create(_) => header,
        }
    }

    pub(super) fn render_skills(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match &self.skills_page {
            SkillsPage::List => self.render_skill_list(window, cx),
            SkillsPage::Create(form) => self.render_skill_form(form, window, cx),
        }
    }

    /// A machine's skills, after "Use shared settings" once Shared is offered.
    fn render_skill_list(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let machine = match self.lists_view(SharedSection::Skills, cx) {
            MachineScope::Shared => return self.render_shared_skill_list(cx),
            MachineScope::Machine(machine) => machine,
        };
        let skills = self.agents_client(cx).read(cx).skills().to_vec();
        let mut rows = Vec::new();
        if self.offers_shared_list(SharedSection::Skills, cx) {
            let count = self.shared_settings(cx).skills.len();
            rows.push(self.render_use_shared_row(
                machine,
                SharedSection::Skills,
                count_summary(count, "shared skill", "shared skills"),
                cx,
            ));
        }
        if skills.is_empty() {
            rows.push(render_no_skills("No global skills installed.", cx));
        } else {
            rows.extend(
                skills
                    .iter()
                    .enumerate()
                    .map(|(index, skill)| self.render_skill_row(index, skill, window, cx)),
            );
        }
        let list = render_section(
            "Every agent and account loads these in agentZ threads.",
            rows,
            cx,
        );
        let error = self
            .skill_error
            .clone()
            .map(|error| render_error(error, "skill-error"));
        std::iter::once(list).chain(error).collect()
    }

    /// Shared's skills, which every machine that uses shared settings is given.
    fn render_shared_skill_list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let skills = self.shared_settings(cx).skills.clone();
        let rows = if skills.is_empty() {
            vec![render_no_skills("No shared skills yet.", cx)]
        } else {
            skills
                .iter()
                .enumerate()
                .map(|(index, skill)| self.render_shared_skill_row(index, skill, cx))
                .collect()
        };
        let section = render_section(
            "Every machine that uses shared settings loads these, for every agent and account.",
            rows,
            cx,
        );
        let list = wrap_section(section, |section| {
            v_flex()
                .gap_2()
                .child(section)
                .children(
                    self.own_note(SharedSection::Skills, cx)
                        .map(|note| Label::new(note).size(LabelSize::Small).color(Color::Muted)),
                )
                .into_any_element()
        });
        let error = self
            .skill_error
            .clone()
            .map(|error| render_error(error, "skill-error"));
        std::iter::once(list).chain(error).collect()
    }

    /// A shared skill's row: its name and description, then delete and Open ↗. Which accounts
    /// load it is each machine's.
    fn render_shared_skill_row(
        &self,
        index: usize,
        skill: &SharedSkill,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let skill_path = shared_settings::skill_folder(
            self.app_settings.read(cx).shared_skills_folder(),
            &skill.name,
        )
        .join(SKILL_FILE_NAME);
        let selector = format!("skill-{}", skill.name);
        h_flex()
            .debug_selector(move || selector)
            .px_4()
            .py_3()
            .gap_4()
            .justify_between()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(render_row_title(skill.name.clone()))
                    .child(
                        Label::new(skill.description.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .line_clamp(5),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .child(
                        div()
                            .debug_selector(move || format!("skill-delete-{index}"))
                            .child(
                                IconButton::new(("skill-delete", index), IconName::Trash)
                                    .icon_size(IconSize::Small)
                                    .tooltip(Tooltip::text("Delete Skill"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.confirm_delete_skill(index, cx)
                                    })),
                            ),
                    )
                    .child(
                        Button::new(("skill-open", index), "Open")
                            .style(ButtonStyle::OutlinedGhost)
                            .size(ButtonSize::Medium)
                            .end_icon(
                                Icon::new(IconName::ArrowUpRight)
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            .on_click(move |_, _, cx| open_shared_skill(&skill_path, cx)),
                    ),
            )
            .into_any_element()
    }

    /// A skill Shared gave the machine while it uses shared settings, which changes there.
    fn is_given_skill(&self, name: &str, cx: &App) -> bool {
        let machine = self.agents_machine;
        let shared = self.shared_settings(cx);
        !shared.sets_own(machine, SharedSection::Skills)
            && shared
                .sharing(machine)
                .is_some_and(|sharing| sharing.skills_given.contains_key(name))
    }

    /// Zed's row: the name, with a warning when an agent skips the skill and why, the
    /// description, then delete and Open ↗. One Shared gave the machine says so, and is
    /// deleted there.
    fn render_skill_row(
        &self,
        index: usize,
        skill: &Skill,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reasons = self.skip_reasons(skill, cx);
        let client = self.agents_client(cx);
        let groups = account_groups(
            self.registry(cx).read(cx).agents(),
            client.read(cx),
            |agent| {
                agent
                    .accounts
                    .as_ref()
                    .is_some_and(|accounts| accounts.loads_skills)
            },
        );
        let page = cx.weak_entity();
        let accounts_menu = render_accounts_menu(
            KeptOffItem::Skill(skill.name.clone()),
            groups,
            client.clone(),
            Rc::new(move |request, cx| {
                page.update(cx, |page, cx| {
                    page.send_skill_request(&client, request, "Couldn't change the skill", cx)
                })
                .log_err();
            }),
            window,
            cx,
        );
        let is_given = self.is_given_skill(&skill.name, cx);
        // A browser shows any machine's SKILL.md; the desktop app opens This Mac's.
        let is_local = cfg!(target_family = "wasm") || self.agents_machine == MachineId::Local;
        let machine_id = self.agents_machine;
        let machine = self.machines.read(cx).label(self.agents_machine, cx);
        let skill_path = skill.path.clone();
        let name = skill.name.clone();
        let selector = format!("skill-{}", skill.name);
        h_flex()
            .debug_selector(move || selector)
            .px_4()
            .py_3()
            .gap_4()
            .justify_between()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_1()
                            .child(render_row_title(skill.name.clone()))
                            .when(is_given, |title| {
                                title.child(account_tag("Shared", Color::Muted, cx))
                            })
                            .when_some(skill.source.clone(), |title, source| {
                                title
                                    .child(
                                        Icon::new(IconName::Github)
                                            .size(IconSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                    .child(account_tag(source.repo, Color::Muted, cx))
                                    .when(source.pinned, |title| {
                                        title.child(account_tag(
                                            format!("Pinned to {}", short_commit(&source.commit)),
                                            Color::Muted,
                                            cx,
                                        ))
                                    })
                            })
                            .when(!reasons.is_empty(), |title| {
                                title.child(
                                    Icon::new(IconName::Warning)
                                        .size(IconSize::XSmall)
                                        .color(Color::Warning),
                                )
                            }),
                    )
                    .child(
                        Label::new(if skill.edited {
                            format!("{} (edited locally)", skill.description)
                        } else {
                            skill.description.clone()
                        })
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .line_clamp(5),
                    )
                    .when_some(skill.update.clone(), |row, update| {
                        // "since" is the *installed* commit, never the update's head.
                        let text = match update.behind {
                            0 => "Update available".to_string(),
                            n => format!(
                                "Update available · {n} commit{} since {}",
                                if n == 1 { "" } else { "s" },
                                skill
                                    .source
                                    .as_ref()
                                    .map(|source| short_commit(&source.commit))
                                    .unwrap_or("?"),
                            ),
                        };
                        row.child(
                            Label::new(text)
                                .size(LabelSize::XSmall)
                                .color(Color::Accent),
                        )
                    })
                    .children(reasons.into_iter().map(|reason| {
                        Label::new(reason)
                            .size(LabelSize::XSmall)
                            .color(Color::Warning)
                    }))
                    .children(
                        self.not_loaded_reasons(skill, cx)
                            .into_iter()
                            .map(|reason| {
                                Label::new(reason)
                                    .size(LabelSize::XSmall)
                                    .color(Color::Warning)
                            }),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .children(accounts_menu)
                    .when_some(
                        skill
                            .update
                            .clone()
                            .filter(|_| !is_given && skill.source.is_some()),
                        |actions, update| {
                            let name = skill.name.clone();
                            let page = cx.weak_entity();
                            actions.child(
                                div()
                                    .debug_selector(move || format!("skill-update-{index}"))
                                    .child(
                                        Button::new(("skill-update", index), "Update")
                                            .style(ButtonStyle::Outlined)
                                            .label_size(LabelSize::Small)
                                            .on_click(move |_, _, cx| {
                                                page.update(cx, |page, cx| {
                                                    page.update_repo_skill(
                                                        name.clone(),
                                                        update.commit.clone(),
                                                        cx,
                                                    )
                                                })
                                                .log_err();
                                            }),
                                    ),
                            )
                        },
                    )
                    .when(!is_given, |actions| {
                        if skill.source.is_some() {
                            actions.child(self.render_skill_menu(skill, index, cx))
                        } else {
                            actions.child(
                                div()
                                    .debug_selector(move || format!("skill-delete-{index}"))
                                    .child(
                                        IconButton::new(("skill-delete", index), IconName::Trash)
                                            .icon_size(IconSize::Small)
                                            .tooltip(Tooltip::text("Delete Skill"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.confirm_delete_skill(index, cx)
                                            })),
                                    ),
                            )
                        }
                    })
                    .child(
                        Button::new(("skill-open", index), "Open")
                            .style(ButtonStyle::OutlinedGhost)
                            .size(ButtonSize::Medium)
                            .end_icon(
                                Icon::new(IconName::ArrowUpRight)
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            // Its SKILL.md is on the server's machine.
                            .disabled(!is_local)
                            .when(!is_local, |button| {
                                button.tooltip(Tooltip::text(format!(
                                    "{name}'s SKILL.md is on {machine}."
                                )))
                            })
                            .on_click(move |_, _, cx| {
                                crate::machine_files::open_and_log(machine_id, &skill_path, cx)
                            }),
                    ),
            )
            .into_any_element()
    }

    /// The ⋯ menu on a skill from a repository: Pin to This Version / Unpin and, over a line,
    /// Delete…. Move to Shared lands here too.
    fn render_skill_menu(&self, skill: &Skill, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.weak_entity();
        let menu_skill = skill.clone();
        PopoverMenu::new(format!("skill-menu-{index}"))
            .menu(move |window, cx| {
                let page = page.clone();
                let skill = menu_skill.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let pinned = skill.source.as_ref().is_some_and(|source| source.pinned);
                    let (label, icon) = if pinned {
                        ("Unpin", IconName::Unpin)
                    } else {
                        ("Pin to This Version", IconName::Pin)
                    };
                    let name = skill.name.clone();
                    menu.item(
                        ContextMenuEntry::new(label)
                            .icon(icon)
                            .icon_color(Color::Muted)
                            .handler(on_page(&page, move |page, _, cx| {
                                page.pin_repo_skill(name.clone(), !pinned, cx)
                            })),
                    )
                    .separator()
                    .item(
                        ContextMenuEntry::new(format!("Delete {}…", skill.name))
                            .icon(IconName::Trash)
                            .icon_color(Color::Muted)
                            .handler(on_page(&page, move |page, _, cx| {
                                page.confirm_delete_skill(index, cx)
                            })),
                    )
                }))
            })
            .trigger_with_tooltip(
                IconButton::new(("skill-menu", index), IconName::Ellipsis)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted),
                Tooltip::text("More"),
            )
            .anchor(gpui::Anchor::TopRight)
            .into_any_element()
    }

    /// Why accounts skip the skill, a line for each agent.
    fn skip_reasons(&self, skill: &Skill, cx: &App) -> Vec<String> {
        let client = self.agents_client(cx);
        let registry = self.registry(cx);
        let mut agents: Vec<&AgentId> = Vec::new();
        for skipped in &skill.skipped {
            if !agents.contains(&&skipped.agent_id) {
                agents.push(&skipped.agent_id);
            }
        }
        agents
            .into_iter()
            .map(|agent_id| {
                let agent_name = registry
                    .read(cx)
                    .agent(agent_id)
                    .map(|agent| agent.name().to_string())
                    .unwrap_or_else(|| agent_id.0.to_string());
                let skipping: Vec<Option<AccountId>> = skill
                    .skipped
                    .iter()
                    .filter(|skipped| skipped.agent_id == *agent_id)
                    .map(|skipped| skipped.account)
                    .collect();
                skip_reason(
                    &agent_name,
                    &skill.name,
                    &client.read(cx).accounts(agent_id),
                    &skipping,
                )
            })
            .collect()
    }

    /// The accounts whose agent didn't list the skill among its session commands, though it's
    /// linked for them (design/skills-sharing topic 13 A): a line each, as the skip reasons.
    fn not_loaded_reasons(&self, skill: &Skill, cx: &App) -> Vec<String> {
        let client = self.agents_client(cx);
        let registry = self.registry(cx);
        skill
            .not_loaded
            .iter()
            .map(|missing| {
                let agent_name = registry
                    .read(cx)
                    .agent(&missing.account.agent_id)
                    .map(|agent| agent.name().to_string())
                    .unwrap_or_else(|| missing.account.agent_id.0.to_string());
                let accounts = client.read(cx).accounts(&missing.account.agent_id);
                let version = missing.version.as_str();
                match missing.account.account {
                    Some(account) => format!(
                        "{agent_name} {version} on {} doesn't load agentZ's skills.",
                        account_entry(&accounts, Some(account)).name
                    ),
                    None => format!("{agent_name} {version} doesn't load agentZ's skills."),
                }
            })
            .collect()
    }

    fn render_add_skill_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.weak_entity();
        // Import adopts on the machine the page shows: on Shared it wouldn't land anywhere.
        let on_shared = self.lists_view(SharedSection::Skills, cx) == MachineScope::Shared;
        div()
            .debug_selector(|| "add-skill".into())
            .child(
                PopoverMenu::new("add-skill-menu")
                    .menu(move |window, cx| {
                        let page = page.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, _| {
                            let menu = menu.item(
                                ContextMenuEntry::new("Add from Folder…")
                                    .icon(IconName::Folder)
                                    .icon_color(Color::Muted)
                                    .handler(on_page(&page, |page, _, cx| {
                                        page.add_skill_from_folder(cx)
                                    })),
                            );
                            let menu = if on_shared {
                                menu
                            } else {
                                menu.item(
                                    ContextMenuEntry::new("Import from Agents…")
                                        .icon(IconName::ArrowDown)
                                        .icon_color(Color::Muted)
                                        .handler(on_page(&page, |page, window, cx| {
                                            page.open_import_skills(window, cx)
                                        })),
                                )
                                .item(
                                    ContextMenuEntry::new("Add from GitHub…")
                                        .icon(IconName::Github)
                                        .icon_color(Color::Muted)
                                        .handler(on_page(&page, |page, window, cx| {
                                            page.open_github_skills(window, cx)
                                        })),
                                )
                            };
                            menu.item(
                                ContextMenuEntry::new("Create a Skill")
                                    .icon(IconName::Plus)
                                    .icon_color(Color::Muted)
                                    .handler(on_page(&page, |page, window, cx| {
                                        page.open_skill_form(window, cx)
                                    })),
                            )
                        }))
                    })
                    .trigger(
                        Button::new("add-skill", "Add Skill")
                            .style(ButtonStyle::Subtle)
                            .label_size(LabelSize::Small)
                            .color(Color::Muted)
                            .start_icon(
                                Icon::new(IconName::Plus)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .end_icon(
                                Icon::new(IconName::ChevronDown)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .disabled(self.adding_skill.is_some()),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .offset(gpui::point(px(0.), px(4.))),
            )
            .into_any_element()
    }
}

/// What a list without skills says, with Create a Skill.
fn render_no_skills(message: &'static str, cx: &mut Context<SettingsPage>) -> AnyElement {
    v_flex()
        .px_4()
        .py_6()
        .items_center()
        .gap_2()
        .child(Label::new(message).color(Color::Muted))
        .child(
            div().debug_selector(|| "skill-create-empty".into()).child(
                Button::new("skill-create-empty", "Create a Skill")
                    .style(ButtonStyle::Outlined)
                    .start_icon(
                        Icon::new(IconName::Plus)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.open_skill_form(window, cx))),
            ),
        )
        .into_any_element()
}

/// "Claude Agent has its own skill named frontend-design, so it keeps that one.", naming the
/// accounts when only some of the agent's do.
fn skip_reason(
    agent_name: &str,
    skill_name: &str,
    accounts: &AgentAccounts,
    skipping: &[Option<AccountId>],
) -> String {
    let listed = accounts.listed();
    let names: Vec<String> = listed
        .iter()
        .filter(|account| skipping.contains(account))
        .map(|account| account_entry(accounts, *account).name.to_string())
        .collect();
    let who = if names.is_empty() || names.len() == listed.len() {
        agent_name.to_string()
    } else {
        format!("{agent_name} on {}", join_with_and(names))
    };
    format!("{who} has its own skill named {skill_name}, so it keeps that one.")
}

pub(super) fn join_with_and(mut names: Vec<String>) -> String {
    match names.pop() {
        None => String::new(),
        Some(last) if names.is_empty() => last,
        Some(last) => format!("{} and {last}", names.join(", ")),
    }
}

/// A commit's first seven characters, as the mock shortens it.
fn short_commit(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

pub(super) fn render_error(error: SharedString, selector: &'static str) -> AnyElement {
    h_flex()
        .debug_selector(move || selector.into())
        .gap_2()
        .items_start()
        .child(
            Icon::new(IconName::XCircle)
                .size(IconSize::Small)
                .color(Color::Error),
        )
        .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
        .into_any_element()
}

#[cfg(test)]
mod tests;

/// Opens one of Shared's skills' `SKILL.md`: the desktop app's own file, or in a browser, the
/// one its first machine keeps, shown in a tab.
fn open_shared_skill(skill_path: &std::path::Path, cx: &mut App) {
    #[cfg(not(target_family = "wasm"))]
    cx.open_with_system(skill_path);
    #[cfg(target_family = "wasm")]
    {
        let Some(name) = skill_path
            .parent()
            .and_then(|folder| folder.file_name())
            .map(|name| name.to_string_lossy().into_owned())
        else {
            return;
        };
        let files = shared_settings::skill_files::read(name, cx);
        cx.spawn(async move |_| {
            let files = files.await?;
            let skill = files
                .iter()
                .find(|file| file.path == SKILL_FILE_NAME)
                .ok_or_else(|| anyhow::anyhow!("the skill has no {SKILL_FILE_NAME}"))?;
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::STANDARD.decode(&skill.data)?;
            crate::browser_files::show(SKILL_FILE_NAME, &bytes)
        })
        .detach_and_log_err(cx);
    }
}
