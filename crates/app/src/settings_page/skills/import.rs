//! Add Skill's Import from Agents… (design/skills-sharing topic 1 C): one dialog listing the
//! skills and commands found in the agents' own folders on the machine the page shows, grouped
//! by folder, which copies the checked ones into agentZ's. The agents' own copies stay as they
//! are, and nothing is shown afterwards: run it again for new ones.

use std::path::PathBuf;

use agentz_protocol::agents::AgentId;
use agentz_protocol::skills::{FoundKind, FoundSkill};
use agentz_protocol::{Request, Response};
use collections::{BTreeMap, HashSet};
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Task,
    Window,
};
use ui::{Checkbox, ToggleState, prelude::*};
use util::ResultExt as _;

use super::super::{SettingsPage, SettingsPageEvent, account_entry, account_tag};
use super::render_error;
use crate::controls::{ActionButton, ActionSize, ActionStyle};
use crate::controls::{dialog_title, spinner};
use crate::dialog_layout::{DialogFrame, dialog_surface, in_sheet};
use crate::project_switcher::compact_path;
use crate::server_client::ServerClient;

/// The dialog's width, narrower than the account card's since its rows are lines.
const IMPORT_SKILLS_WIDTH: Pixels = px(520.);
/// Past this the found skills scroll, as the session notices do.
const FOUND_SKILLS_MAX_HEIGHT: Pixels = px(330.);

/// The dialog itself: the page opens it over Settings in the shell's modal layer and the
/// server answers its scan; its picks become an `AdoptSkill` each on that client.
pub struct ImportSkillsDialog {
    client: Entity<ServerClient>,
    /// The scan's answer, `None` while it runs.
    found: Option<Vec<FoundSkill>>,
    /// The checked skills' indices in `found`: every one agentZ doesn't have yet, at first.
    checked: HashSet<usize>,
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
        let request = client.read(cx).request(Request::FindSkills);
        let scan = cx.spawn(async move |this, cx| {
            let found = request.await;
            this.update(cx, |this, cx| {
                match found {
                    Ok(Response::FoundSkills(found)) => {
                        // A name found in two folders imports to the same `skills/<name>`:
                        // check only the first, as `toggle` keeps later picks alone.
                        let mut names = HashSet::default();
                        this.checked = (0..found.len())
                            .filter(|index| {
                                !found[*index].already_added
                                    && names.insert(found[*index].name.clone())
                            })
                            .collect();
                        this.found = Some(found);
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
        Self {
            client,
            found: None,
            checked: HashSet::default(),
            error: None,
            importing: None,
            focus_handle: cx.focus_handle(),
            _scan: scan,
        }
    }

    /// Checking a skill unchecks others of its name: two folders' copies import to the same
    /// `skills/<name>`, so only one can come in.
    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.checked.contains(&index) {
            self.checked.remove(&index);
        } else {
            if let Some(skill) = self.found.as_ref().and_then(|found| found.get(index)) {
                let name = skill.name.clone();
                if let Some(found) = &self.found {
                    self.checked.retain(|checked| found[*checked].name != name);
                }
            }
            self.checked.insert(index);
        }
        cx.notify();
    }

    /// Import N Skills: adopts each checked skill on this client, one after another, and
    /// closes. A failure shows why and leaves the rest to a second click.
    fn import(&mut self, cx: &mut Context<Self>) {
        if self.importing.is_some() {
            return;
        }
        let Some(found) = &self.found else {
            return;
        };
        let mut paths: Vec<PathBuf> = self
            .checked
            .iter()
            .filter_map(|index| found.get(*index))
            .map(|skill| skill.path.clone())
            .collect();
        if paths.is_empty() {
            return;
        }
        paths.sort();
        self.error = None;
        let client = self.client.clone();
        self.importing = Some(cx.spawn(async move |this, cx| {
            for path in paths {
                let result = client.read_with(cx, |client, _| {
                    client.request(Request::AdoptSkill { path: path.clone() })
                });
                match result.await {
                    Ok(_) => {
                        // Adopted: every same-named entry is agentZ's now, and none of them
                        // goes again on a retry after a later failure.
                        this.update(cx, |this, cx| {
                            if let Some(found) = &mut this.found {
                                let name = found
                                    .iter()
                                    .find(|skill| skill.path == path)
                                    .map(|skill| skill.name.clone());
                                if let Some(name) = name {
                                    for skill in found.iter_mut() {
                                        if skill.name == name {
                                            skill.already_added = true;
                                        }
                                    }
                                    this.checked.retain(|index| {
                                        found.get(*index).is_some_and(|skill| skill.name != name)
                                    });
                                }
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
    /// Work · its own folder" for a skill an account holds.
    fn group_label(&self, group: &[usize], cx: &App) -> String {
        let Some(found) = &self.found else {
            return String::new();
        };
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
                match account_name {
                    Some(name) => format!("{who} on {name} · its own folder"),
                    None => format!("{who} · its own folder"),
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

    /// The found skills grouped by the folder they sit in and whether an account owns them.
    fn groups(found: &[FoundSkill]) -> Vec<Vec<usize>> {
        let mut groups: BTreeMap<(bool, PathBuf), Vec<usize>> = BTreeMap::new();
        for (index, skill) in found.iter().enumerate() {
            let folder = skill.path.parent().unwrap_or(&skill.path).to_path_buf();
            groups
                .entry((skill.account.is_some(), folder))
                .or_default()
                .push(index);
        }
        groups.into_values().collect()
    }

    fn render_found_skill(
        &self,
        index: usize,
        skill: &FoundSkill,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_added = skill.already_added;
        let is_checked = self.checked.contains(&index);
        let is_command = skill.kind == FoundKind::Command;
        let is_importing = self.importing.is_some();
        let row_selector = format!("import-skill-{}", skill.name);
        h_flex()
            .debug_selector(move || row_selector)
            .gap_2()
            .py(px(6.))
            .items_center()
            .when(is_added, |row| row.opacity(0.5))
            .child(
                div()
                    .debug_selector(move || format!("import-skill-check-{index}"))
                    .child(
                        Checkbox::new(
                            ("import-skill", index),
                            if is_checked {
                                ToggleState::Selected
                            } else {
                                ToggleState::Unselected
                            },
                        )
                        .disabled(is_added || is_importing)
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle(index, cx))),
                    ),
            )
            .child(Label::new(skill.name.clone()).size(LabelSize::Small))
            .when(is_command, |row| {
                row.child(account_tag("Command", Color::Muted, cx))
            })
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(skill.description.clone())
                        .size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .when(is_added, |row| {
                row.child(account_tag("Already in agentZ", Color::Muted, cx))
            })
            .into_any_element()
    }
}

impl Render for ImportSkillsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let found = self.found.clone();
        let body: AnyElement = match &found {
            None => h_flex()
                .debug_selector(|| "import-skills-scanning".into())
                .gap_2()
                .py_4()
                .items_center()
                .child(spinner(Color::Muted))
                .child(
                    Label::new("Looking for skills in your agents…")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            Some(found) if found.is_empty() => div()
                .py_4()
                .child(
                    Label::new("No skills in your agents' own folders.")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            Some(found) => {
                let mut rows = v_flex()
                    .id("import-skills-list")
                    .debug_selector(|| "import-skills-list".into())
                    .max_h(FOUND_SKILLS_MAX_HEIGHT)
                    .overflow_y_scroll();
                for indices in Self::groups(found) {
                    let label = self.group_label(&indices, cx);
                    rows = rows.child(
                        div().pt_2().pb_px().child(
                            Label::new(label)
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                    );
                    for index in indices {
                        rows = rows.child(self.render_found_skill(index, &found[index], cx));
                    }
                }
                rows.into_any_element()
            }
        };
        let count = self.checked.len();
        let label = if count == 1 {
            "Import 1 Skill".to_string()
        } else {
            format!("Import {count} Skills")
        };
        let ready = found.is_some();
        let sheet = in_sheet(_window);
        dialog_surface(DialogFrame::Card, IMPORT_SKILLS_WIDTH, _window, cx)
            .debug_selector(|| "import-skills-dialog".into())
            .key_context(super::super::ACCOUNT_DIALOG_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .px_4()
            .pt_4()
            .pb_3p5()
            .child(dialog_title("Import skills from your agents"))
            .child(
                Label::new(
                    "Copies the checked skills into agentZ's, for every agent and account. \
                     Your agents keep theirs.",
                )
                .size(LabelSize::Small)
                .color(Color::Muted),
            )
            .child(body)
            .when_some(self.error.clone(), |frame, error| {
                frame.child(
                    div()
                        .pt_2()
                        .child(render_error(error, "import-skills-error")),
                )
            })
            .map(|frame| {
                let disabled = !ready || count == 0 || self.importing.is_some();
                if sheet {
                    frame.child(
                        h_flex()
                            .mt_3()
                            .gap_2()
                            .child(
                                div()
                                    .debug_selector(|| "import-skills-cancel".into())
                                    .flex_1()
                                    .child(
                                        ActionButton::new("import-skills-cancel", "Cancel")
                                            .style(ActionStyle::Outline)
                                            .size(ActionSize::Sheet)
                                            .on_click(
                                                cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| "import-skills-import".into())
                                    .flex_1()
                                    .child(
                                        ActionButton::new("import-skills-import", label)
                                            .style(ActionStyle::Primary)
                                            .size(ActionSize::Sheet)
                                            .disabled(disabled)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.import(cx)),
                                            ),
                                    ),
                            ),
                    )
                } else {
                    frame.child(
                        h_flex()
                            .mt_3()
                            .gap_2()
                            .justify_end()
                            .child(
                                div()
                                    .debug_selector(|| "import-skills-cancel".into())
                                    .child(
                                        Button::new("import-skills-cancel", "Cancel")
                                            .style(ButtonStyle::Subtle)
                                            .label_size(LabelSize::Small)
                                            .on_click(
                                                cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| "import-skills-import".into())
                                    .child(
                                        Button::new("import-skills-import", label)
                                            .style(ButtonStyle::Filled)
                                            .label_size(LabelSize::Small)
                                            .disabled(disabled)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.import(cx)),
                                            ),
                                    ),
                            ),
                    )
                }
            })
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
