//! Add Skill's Import from Agents… (design/skills-sharing topic 1 C): one dialog listing the
//! skills and commands found in the agents' own folders on the machine the page shows, grouped
//! by folder, which copies the checked ones into agentZ's. The agents' own copies stay as they
//! are, and nothing is shown afterwards: run it again for new ones.

use std::path::PathBuf;

use agentz_protocol::agents::AgentId;
use agentz_protocol::skills::{FoundKind, FoundSkill};
use agentz_protocol::{Request, Response};
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Task,
    Window,
};
use ui::prelude::*;
use util::ResultExt as _;

use super::super::{SKILLS_DIALOG_KEY_CONTEXT, SettingsPage, SettingsPageEvent, account_entry};
use super::checklist::{Checklist, ChecklistItem, button_label, group_by};
use super::render_error;
use crate::controls::ActionButton;
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_heading, dialog_surface,
    footer_button,
};
use crate::project_switcher::compact_path;
use crate::quick_loading::loading_line;
use crate::server_client::ServerClient;

/// The dialog's width, narrower than the account card's since its rows are lines.
const IMPORT_SKILLS_WIDTH: Pixels = px(520.);

/// The dialog itself: the page opens it over Settings in the shell's modal layer and the
/// server answers its scan; its picks become an `AdoptSkill` each on that client.
pub struct ImportSkillsDialog {
    client: Entity<ServerClient>,
    /// The scan's answer and its rows, in the same order; `None` while it runs or once it
    /// failed.
    found: Option<(Vec<FoundSkill>, Checklist)>,
    /// Why the scan or an import failed: it stays up for another try.
    error: Option<SharedString>,
    /// The checked skills' adoptions running, which a second click doesn't restart.
    importing: Option<Task<()>>,
    focus_handle: FocusHandle,
    _scan: Task<()>,
}

impl EventEmitter<DismissEvent> for ImportSkillsDialog {}

impl Focusable for ImportSkillsDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ImportSkillsDialog {
    pub fn new(client: Entity<ServerClient>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            client,
            found: None,
            error: None,
            importing: None,
            focus_handle: cx.focus_handle(),
            _scan: Task::ready(()),
        };
        this.scan(cx);
        this
    }

    /// Looks for the agents' skills, as the dialog opens and on Retry.
    fn scan(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        let request = self.client.read(cx).request(Request::FindSkills);
        self._scan = cx.spawn(async move |this, cx| {
            let found = request.await;
            this.update(cx, |this, cx| {
                match found {
                    Ok(Response::FoundSkills(found)) => {
                        let list = this.checklist(&found, cx);
                        this.found = Some((found, list));
                    }
                    Ok(response) => {
                        log::error!("unexpected answer to FindSkills: {response:?}");
                        this.error = Some("Couldn't look for your agents' skills.".into());
                    }
                    Err(error) => {
                        this.error = Some(
                            format!("Couldn't look for your agents' skills: {error:#}").into(),
                        );
                    }
                }
                cx.notify();
            })
            .log_err();
        });
        cx.notify();
    }

    /// The found skills, grouped by the folder they sit in and whether an account owns them.
    fn checklist(&self, found: &[FoundSkill], cx: &App) -> Checklist {
        let items = found
            .iter()
            .map(|skill| ChecklistItem {
                name: skill.name.clone(),
                description: skill.description.clone(),
                tag: (skill.kind == FoundKind::Command).then_some("Command"),
                path: None,
                already_added: skill.already_added,
            })
            .collect();
        let groups = group_by(found, |skill| {
            let folder = skill.path.parent().unwrap_or(&skill.path).to_path_buf();
            (skill.account.is_some(), folder)
        })
        .into_iter()
        .map(|(_, indices)| (self.group_label(found, &indices, cx), indices))
        .collect();
        Checklist::new("import", items, groups)
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some((_, list)) = &mut self.found {
            list.toggle(index);
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_handle.is_focused(window) {
            self.import(cx);
        } else {
            // A button of the dialog has the keys, and Enter presses that one.
            cx.propagate();
        }
    }

    /// Import N Skills: adopts each checked skill on this client, one after another, and
    /// closes. A failure shows why and leaves the rest to a second click.
    fn import(&mut self, cx: &mut Context<Self>) {
        if self.importing.is_some() {
            return;
        }
        let Some((found, list)) = &self.found else {
            return;
        };
        let mut picks: Vec<(PathBuf, String)> = list
            .checked()
            .into_iter()
            .map(|index| (found[index].path.clone(), found[index].name.clone()))
            .collect();
        if picks.is_empty() {
            return;
        }
        picks.sort();
        self.error = None;
        let client = self.client.clone();
        self.importing = Some(cx.spawn(async move |this, cx| {
            for (path, name) in picks {
                let result =
                    client.read_with(cx, |client, _| client.request(Request::AdoptSkill { path }));
                match result.await {
                    Ok(_) => {
                        this.update(cx, |this, cx| {
                            if let Some((_, list)) = &mut this.found {
                                list.mark_added(&name);
                            }
                            cx.notify();
                        })
                        .log_err();
                    }
                    Err(error) => {
                        this.update(cx, |this, cx| {
                            this.importing = None;
                            this.error =
                                Some(format!("Couldn't import the skill: {error:#}").into());
                            cx.notify();
                        })
                        .log_err();
                        return;
                    }
                }
            }
            this.update(cx, |_, cx| cx.emit(DismissEvent)).log_err();
        }));
        cx.notify();
    }

    /// A group's label, as the mock's: "Claude Agent · ~/.claude/skills", or "Claude Agent on
    /// Work · its own folder" for a skill an account holds ("its own commands" for a command,
    /// as an account can have both).
    fn group_label(&self, found: &[FoundSkill], group: &[usize], cx: &App) -> String {
        let Some(first) = group.first().map(|index| &found[*index]) else {
            return String::new();
        };
        let mut names: Vec<String> = Vec::new();
        for index in group {
            for agent_id in &found[*index].agents {
                let name = self.agent_name(agent_id, cx);
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        let who = names.join(", ");
        match first.account {
            Some(account) => {
                let account_name = first
                    .agents
                    .first()
                    .map(|agent_id| self.client.read(cx).accounts(agent_id))
                    .map(|accounts| account_entry(&accounts, Some(account)).name.to_string());
                let place = match first.kind {
                    FoundKind::Skill => "its own folder",
                    FoundKind::Command => "its own commands",
                };
                match account_name {
                    Some(name) => format!("{who} on {name} · {place}"),
                    None => format!("{who} · {place}"),
                }
            }
            None => {
                let folder = first.path.parent().unwrap_or(&first.path);
                format!("{who} · {}", compact_path(folder))
            }
        }
    }

    fn agent_name(&self, agent_id: &AgentId, cx: &App) -> String {
        self.client
            .read(cx)
            .registry()
            .read(cx)
            .agent(agent_id)
            .map(|agent| agent.name().to_string())
            .unwrap_or_else(|| agent_id.0.to_string())
    }
}

impl Render for ImportSkillsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body: AnyElement = match &self.found {
            // The error says why there's nothing to list.
            None if self.error.is_some() => div().into_any_element(),
            None => h_flex()
                .debug_selector(|| "import-skills-scanning".into())
                .pt_3()
                .child(loading_line("Looking for skills in your agents…"))
                .into_any_element(),
            Some((found, _)) if found.is_empty() => div()
                .pt_3()
                .child(
                    Label::new("No skills in your agents' own folders.")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            Some((_, list)) => list.render(self.importing.is_some(), Self::toggle, window, cx),
        };
        let count = self
            .found
            .as_ref()
            .map_or(0, |(_, list)| list.checked_count());
        // A failed import is tried again with the Import button.
        let scan_failed = self.found.is_none();
        dialog_surface(DialogFrame::Card, IMPORT_SKILLS_WIDTH, window, cx)
            .debug_selector(|| "import-skills-dialog".into())
            .key_context(SKILLS_DIALOG_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(Self::confirm))
            .child(
                dialog_body(window)
                    .gap_1()
                    .child(dialog_heading(
                        "Import skills from your agents",
                        "Copies the checked skills into agentZ's, for every agent and account. \
                         Your agents keep theirs.",
                        window,
                        cx,
                    ))
                    .child(body)
                    .children(self.error.clone().map(|error| {
                        h_flex()
                            .pt_2()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(render_error(error, "import-skills-error")),
                            )
                            .when(scan_failed, |row| {
                                row.child(
                                    div()
                                        .debug_selector(|| "import-skills-retry".into())
                                        .flex_none()
                                        .child(
                                            ActionButton::new("import-skills-retry", "Retry")
                                                .on_click(
                                                    cx.listener(|this, _, _, cx| this.scan(cx)),
                                                ),
                                        ),
                                )
                            })
                    })),
            )
            .child(dialog_footer(
                None,
                vec![
                    footer_button(
                        "import-skills-cancel",
                        "Cancel",
                        FooterRole::Cancel,
                        false,
                        cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                        window,
                    ),
                    footer_button(
                        "import-skills-import",
                        button_label("Import", count),
                        FooterRole::Primary,
                        count == 0 || self.importing.is_some(),
                        cx.listener(|this, _, _, cx| this.import(cx)),
                        window,
                    ),
                ],
                window,
                cx,
            ))
    }
}

impl SettingsPage {
    /// Import from Agents… opens the dialog over the page, on the machine the list shows.
    pub(super) fn open_import_skills(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.agents_client(cx);
        let dialog = cx.new(|cx| ImportSkillsDialog::new(client, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        cx.emit(SettingsPageEvent::ImportDialog(dialog));
        cx.notify();
    }
}
