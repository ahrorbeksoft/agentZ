//! Add Skill's Add from GitHub… (design/skills-sharing topic 8 A): a dialog that lists a
//! repository's skills, checked, on the machine the page shows, and adds the picks, keeping
//! where each came from for updates (topic 9 A). The "Replace or keep?" question an edited
//! skill's Update asks is the second dialog here.

use agentz_protocol::skills::{RepoRequest, RepoSkills, SkillEditChoice};
use agentz_protocol::{Request, Response};
use collections::{BTreeMap, HashSet};
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Task,
    Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::{Checkbox, ToggleState, prelude::*};
use util::ResultExt as _;

use super::super::account_entries::account_tag;
use super::super::sharing::MachineScope;
use super::super::{ACCOUNT_DIALOG_KEY_CONTEXT, SettingsPage, SettingsPageEvent};
use super::render_error;
use crate::controls::{dialog_frame, dialog_title, spinner};
use crate::server_client::ServerClient;
use crate::shared_settings::SharedSection;

/// The dialog's width, as the mock's.
const GITHUB_SKILLS_WIDTH: Pixels = px(560.);
/// Past this the repo's skills scroll.
const REPO_SKILLS_MAX_HEIGHT: Pixels = px(330.);
/// How long typing rests before the repository is listed.
const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(600);

/// The dialog itself: the page opens it over Settings in the shell's overlay layer; its
/// picks become one `RepoRequest::Add` on the client the page shows.
pub struct AddFromGitHubDialog {
    client: Entity<ServerClient>,
    repository: Entity<TextInput>,
    /// The listing, `None` until the repository answers; kept while a reload runs.
    found: Option<RepoSkills>,
    /// The exact repository string that produced `found` — Add must re-resolve the same
    /// way (the typed branch/folder lives here; `found.repo` is only the normalized name).
    listed_from: String,
    /// Stale-response guard: bumped on every input change and every load, so an answer
    /// to a superseded request never lands on screen.
    list_epoch: usize,
    /// What agentZ already has, so a skill of the same name is greyed out.
    have: HashSet<String>,
    /// The checked skills' indices in `found`: every new one, at first.
    checked: HashSet<usize>,
    /// Whether a load or the add runs, which typing or a second click queues behind.
    loading: bool,
    adding: bool,
    error: Option<SharedString>,
    focus_handle: FocusHandle,
    _debounce: Task<()>,
    _load: Task<()>,
    _add: Task<()>,
    _typing: gpui::Subscription,
}

impl EventEmitter<DismissEvent> for AddFromGitHubDialog {}

impl Focusable for AddFromGitHubDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl AddFromGitHubDialog {
    /// Building the dialog takes no focus — `open_github_skills` puts the cursor in the
    /// field once the dialog is actually shown.
    pub fn new(client: Entity<ServerClient>, cx: &mut Context<Self>) -> Self {
        let repository = cx.new(|cx| TextInput::new("anthropics/skills", cx));
        let have = client
            .read(cx)
            .skills()
            .iter()
            .map(|skill| skill.name.clone())
            .collect();
        let typing = cx.subscribe(&repository, |this, _, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Changed) {
                this.repository_changed(cx);
            }
        });
        Self {
            client,
            repository,
            found: None,
            listed_from: String::new(),
            list_epoch: 0,
            have,
            checked: HashSet::default(),
            loading: false,
            adding: false,
            error: None,
            focus_handle: cx.focus_handle(),
            _debounce: Task::ready(()),
            _load: Task::ready(()),
            _add: Task::ready(()),
            _typing: typing,
        }
    }

    /// Typing changed what repository is meant: every choice bound to the previous listing
    /// dies with it — a pending answer is ignored via the epoch — then a fresh debounce.
    fn repository_changed(&mut self, cx: &mut Context<Self>) {
        self.list_epoch += 1;
        self.found = None;
        self.listed_from.clear();
        self.checked.clear();
        self.error = None;
        self.loading = false;
        self.load_debounced(cx);
    }

    /// The repository listed again once typing rests — and at once on Enter.
    fn load_debounced(&mut self, cx: &mut Context<Self>) {
        self._debounce = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| this.load(cx)).ok();
        });
    }

    /// Lists the repository's skills: `RepoRequest::List`, answered with the skills' folders
    /// at the commit they were read at. A newer load may overtake an older one — its
    /// answer is dropped by the epoch, never shown.
    fn load(&mut self, cx: &mut Context<Self>) {
        let repository = self.repository.read(cx).text().trim().to_string();
        if repository.is_empty() {
            return;
        }
        self.list_epoch += 1;
        let epoch = self.list_epoch;
        self.loading = true;
        self.error = None;
        let request = self.client.read(cx).request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::List {
                repository: repository.clone(),
            },
        });
        self._load = cx.spawn(async move |this, cx| {
            let found = request.await;
            this.update(cx, |this, cx| {
                if this.list_epoch != epoch {
                    // Superseded — the input moved on while this was in flight.
                    return;
                }
                this.loading = false;
                match found {
                    Ok(Response::RepoSkills(found)) => {
                        // Two folders can name the same skill — they land on the same
                        // `skills/<name>`, so check only the first (like the import).
                        let mut names = HashSet::default();
                        this.checked = (0..found.skills.len())
                            .filter(|index| {
                                !this.have.contains(&found.skills[*index].name)
                                    && names.insert(found.skills[*index].name.clone())
                            })
                            .collect();
                        this.listed_from = repository;
                        this.found = Some(found);
                    }
                    Ok(response) => {
                        log::error!("unexpected answer to RepoSkills::List: {response:?}");
                        this.error = Some("Couldn't list the repository's skills.".into());
                    }
                    Err(error) => {
                        this.error = Some(format!("{error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        });
        cx.notify();
    }

    /// Checking a skill unchecks others of its name — two folders' copies install to the
    /// same `skills/<name>`, so only one can come in (as the import does).
    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.checked.contains(&index) {
            self.checked.remove(&index);
        } else {
            if let Some(name) = self
                .found
                .as_ref()
                .and_then(|found| found.skills.get(index))
                .map(|skill| skill.name.clone())
                && let Some(found) = &self.found
            {
                self.checked
                    .retain(|checked| found.skills[*checked].name != name);
            }
            self.checked.insert(index);
        }
        cx.notify();
    }

    /// Add N Skills: one `RepoRequest::Add` for the checked folders at the listed commit —
    /// the server validates them against it — and closes. The repository is the string
    /// that *produced this listing* (branch/folder included), not `found.repo`.
    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(found) = &self.found else {
            return;
        };
        if self.adding || self.checked.is_empty() {
            return;
        }
        self.adding = true;
        let paths: Vec<String> = self
            .checked
            .iter()
            .filter_map(|index| found.skills.get(*index))
            .map(|skill| skill.path.clone())
            .collect();
        let request = self.client.read(cx).request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Add {
                repository: self.listed_from.clone(),
                commit: found.commit.clone(),
                paths,
            },
        });
        self._add = cx.spawn(async move |this, cx| match request.await {
            Ok(_) => {
                this.update(cx, |_, cx| cx.emit(DismissEvent)).log_err();
            }
            Err(error) => {
                this.update(cx, |this, cx| {
                    this.adding = false;
                    this.error = Some(format!("Couldn't add the skills: {error:#}").into());
                    cx.notify();
                })
                .log_err();
            }
        });
        cx.notify();
    }

    /// Where a row's skill sits, as the mock groups them: the folder it was found in, or the
    /// repository's root.
    fn group_label(path: &str) -> String {
        std::path::Path::new(path)
            .parent()
            .map(|parent| parent.display().to_string())
            .filter(|parent| !parent.is_empty())
            .unwrap_or_else(|| "the repository's root".into())
    }

    fn groups(skills: &[agentz_protocol::skills::RepoSkill]) -> Vec<Vec<usize>> {
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, skill) in skills.iter().enumerate() {
            groups
                .entry(Self::group_label(&skill.path))
                .or_default()
                .push(index);
        }
        groups.into_values().collect()
    }

    fn render_repo_skill(
        &self,
        index: usize,
        skill: &agentz_protocol::skills::RepoSkill,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_added = self.have.contains(&skill.name);
        let is_checked = self.checked.contains(&index);
        let row_selector = format!("github-skill-{}", skill.name);
        h_flex()
            .debug_selector(move || row_selector)
            .gap_2()
            .py(px(6.))
            .items_center()
            .when(is_added, |row| row.opacity(0.5))
            .child(
                div()
                    .debug_selector(move || format!("github-skill-check-{index}"))
                    .child(
                        Checkbox::new(
                            ("github-skill", index),
                            if is_checked {
                                ToggleState::Selected
                            } else {
                                ToggleState::Unselected
                            },
                        )
                        .disabled(is_added || self.adding)
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle(index, cx))),
                    ),
            )
            .child(Label::new(skill.name.clone()).size(LabelSize::Small))
            .when(is_added, |row| {
                row.child(account_tag("Already in agentZ", Color::Muted, cx))
            })
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(skill.description.clone())
                        .size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .child(
                Label::new(skill.path.clone())
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
            .into_any_element()
    }
}

impl Render for AddFromGitHubDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body: AnyElement = match &self.found {
            Some(found) if found.skills.is_empty() => div()
                .py_4()
                .child(
                    Label::new("No skills in that repository.")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            Some(found) => {
                let mut rows = v_flex()
                    .id("github-skills-list")
                    .debug_selector(|| "github-skills-list".into())
                    .max_h(REPO_SKILLS_MAX_HEIGHT)
                    .overflow_y_scroll();
                for indices in Self::groups(&found.skills) {
                    rows = rows.child(
                        div().pt_2().pb_px().child(
                            Label::new(Self::group_label(&found.skills[indices[0]].path))
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                    );
                    for index in indices {
                        rows = rows.child(self.render_repo_skill(index, &found.skills[index], cx));
                    }
                }
                rows.into_any_element()
            }
            None if self.loading => h_flex()
                .debug_selector(|| "github-skills-loading".into())
                .gap_2()
                .py_4()
                .items_center()
                .child(spinner(Color::Muted))
                .child(
                    Label::new("Reading the repository…")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            None => div().into_any_element(),
        };
        let count = self.checked.len();
        let label = if count == 1 {
            "Add 1 Skill".to_string()
        } else {
            format!("Add {count} Skills")
        };
        let status = self.found.as_ref().map(|found| {
            let skills = found.skills.len();
            format!(
                "{skills} skills in {} at {} · {}",
                found.repo,
                found.ref_name,
                &found.commit[..found.commit.len().min(7)]
            )
        });
        dialog_frame(cx)
            .debug_selector(|| "github-skills-dialog".into())
            .key_context(ACCOUNT_DIALOG_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.load(cx)))
            .w(GITHUB_SKILLS_WIDTH)
            .px_4()
            .pt_4()
            .pb_3p5()
            .child(dialog_title("Add skills from GitHub"))
            .child(
                Label::new("Repository")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .child(
                div()
                    .debug_selector(|| "github-repo-field".into())
                    .child(self.repository.clone()),
            )
            .child(
                Label::new(
                    "owner/repo, a URL, or a folder in it. Skills run with your agents' \
                     permissions: add only from sources you trust.",
                )
                .size(LabelSize::XSmall)
                .color(Color::Muted),
            )
            .children(status.map(|status| {
                Label::new(status)
                    .size(LabelSize::XSmall)
                    .color(Color::Muted)
            }))
            .child(body)
            .when_some(self.error.clone(), |frame, error| {
                frame.child(
                    div()
                        .pt_2()
                        .child(render_error(error, "github-skills-error")),
                )
            })
            .child(
                h_flex()
                    .mt_3()
                    .gap_2()
                    .justify_end()
                    .child(
                        div()
                            .debug_selector(|| "github-skills-cancel".into())
                            .child(
                                Button::new("github-skills-cancel", "Cancel")
                                    .style(ButtonStyle::Subtle)
                                    .label_size(LabelSize::Small)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                            ),
                    )
                    .child(
                        div().debug_selector(|| "github-skills-add".into()).child(
                            Button::new("github-skills-add", label)
                                .style(ButtonStyle::Filled)
                                .label_size(LabelSize::Small)
                                .disabled(count == 0 || self.adding || self.loading)
                                .on_click(cx.listener(|this, _, _, cx| this.add(cx))),
                        ),
                    ),
            )
    }
}

/// The question an edited skill's Update asks (topic 9 A): the skill changed since it was
/// added — Replace it with the source's, Keep My Changes (which stops it following), or do
/// nothing. Both answers send `RepoRequest::Update`, with the edit choice.
pub struct ReplaceEditedSkillDialog {
    client: Entity<ServerClient>,
    name: String,
    commit: String,
    focus_handle: FocusHandle,
}

impl EventEmitter<DismissEvent> for ReplaceEditedSkillDialog {}

impl Focusable for ReplaceEditedSkillDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ReplaceEditedSkillDialog {
    pub fn new(
        client: Entity<ServerClient>,
        name: String,
        commit: String,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            client,
            name,
            commit,
            focus_handle: cx.focus_handle(),
        }
    }

    fn answer(&self, edits: SkillEditChoice, cx: &mut Context<Self>) {
        let request = self.client.read(cx).request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: self.name.clone(),
                commit: self.commit.clone(),
                edits,
            },
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            if let Err(error) = result {
                log::error!("updating the skill: {error:#}");
            }
            this.update(cx, |_, cx| cx.emit(DismissEvent)).log_err();
        })
        .detach();
    }
}

impl Render for ReplaceEditedSkillDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        dialog_frame(cx)
            .debug_selector(|| "replace-skill-dialog".into())
            .key_context(ACCOUNT_DIALOG_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .w(px(480.))
            .px_4()
            .pt_4()
            .pb_3p5()
            .child(dialog_title(format!("Update the skill \"{}\"?", self.name)))
            .child(
                Label::new(
                    "You changed it since it was added. Replacing it loses your changes; \
                     keeping them stops it following the repository.",
                )
                .size(LabelSize::Small)
                .color(Color::Muted),
            )
            .child(
                h_flex()
                    .mt_3()
                    .gap_2()
                    .justify_end()
                    .child(
                        div()
                            .debug_selector(|| "replace-skill-cancel".into())
                            .child(
                                Button::new("replace-skill-cancel", "Cancel")
                                    .style(ButtonStyle::Subtle)
                                    .label_size(LabelSize::Small)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                            ),
                    )
                    .child(
                        div().debug_selector(|| "replace-skill-keep".into()).child(
                            Button::new("replace-skill-keep", "Keep My Changes")
                                .style(ButtonStyle::Subtle)
                                .label_size(LabelSize::Small)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.answer(SkillEditChoice::Keep, cx)
                                })),
                        ),
                    )
                    .child(
                        div()
                            .debug_selector(|| "replace-skill-replace".into())
                            .child(
                                Button::new("replace-skill-replace", "Replace")
                                    .style(ButtonStyle::Filled)
                                    .label_size(LabelSize::Small)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.answer(SkillEditChoice::Replace, cx)
                                    })),
                            ),
                    ),
            )
    }
}

impl SettingsPage {
    /// Add from GitHub… opens the dialog over the page, on the machine the list shows —
    /// cursor straight into the repository field.
    pub(super) fn open_github_skills(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.agents_client(cx);
        let dialog = cx.new(|cx| AddFromGitHubDialog::new(client, cx));
        let input_focus = dialog.read(cx).repository.read(cx).focus_handle(cx);
        window.focus(&input_focus, cx);
        cx.emit(SettingsPageEvent::GitHubDialog(dialog));
        cx.notify();
    }

    /// The edited skill's Update answer asks Replace or Keep My Changes, over the page.
    /// `client` is the one the Update ran on — never re-read, the machine view may have
    /// moved while the server thought.
    fn open_replace_skill(
        &mut self,
        client: Entity<ServerClient>,
        name: String,
        commit: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = cx.new(|cx| ReplaceEditedSkillDialog::new(client, name, commit, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        cx.emit(SettingsPageEvent::ReplaceSkillDialog(dialog));
        cx.notify();
    }

    /// Update: takes the update the row shows. A skill changed since it was added asks
    /// first — the server answers `ConfirmSkillReplace` — then Replace or Keep goes as the
    /// choice it was asked for, on the same client the question ran on.
    pub(super) fn update_repo_skill(
        &mut self,
        name: String,
        commit: String,
        cx: &mut Context<Self>,
    ) {
        let client = self.agents_client(cx);
        let request = client.read(cx).request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: name.clone(),
                commit,
                edits: SkillEditChoice::Ask,
            },
        });
        let page = cx.weak_entity();
        cx.spawn(async move |_, cx| match request.await {
            Ok(Response::ConfirmSkillReplace(commit)) => {
                page.update_in(cx, |page, window, cx| {
                    page.open_replace_skill(client.clone(), name, commit, window, cx)
                })
                .log_err();
            }
            Ok(Response::Ok) => {}
            Ok(response) => {
                log::error!("unexpected answer to RepoSkills::Update: {response:?}");
                page.update(cx, |page, cx| {
                    page.skill_error = Some("Couldn't update the skill: unexpected answer.".into());
                    cx.notify();
                })
                .log_err();
            }
            Err(error) => {
                page.update(cx, |page, cx| {
                    page.skill_error = Some(format!("Couldn't update the skill: {error:#}").into());
                    cx.notify();
                })
                .log_err();
            }
        })
        .detach();
    }

    /// Pin/Unpin the skill on the repository's version, from its ⋯ menu.
    pub(super) fn pin_repo_skill(&mut self, name: String, pinned: bool, cx: &mut Context<Self>) {
        let client = self.agents_client(cx);
        let request = client.read(cx).request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Pin { name, pinned },
        });
        let page = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            if let Err(error) = request.await {
                page.update(cx, |page, cx| {
                    page.skill_error = Some(format!("Couldn't pin the skill: {error:#}").into());
                    cx.notify();
                })
                .log_err();
            }
        })
        .detach();
    }

    /// Checks for updates from the skills' sources when the page opens, the section or the
    /// machine changes — the server's daily `account_sync_tick` does the rest — never on a
    /// render. Machine scope only: Shared's wiring lands with its server side.
    pub(in crate::settings_page) fn check_repo_skills(&self, cx: &App) {
        if self.lists_view(SharedSection::Skills, cx) != MachineScope::Shared {
            self.agents_client(cx).read(cx).send(
                Request::RepoSkills {
                    shared: false,
                    action: RepoRequest::Check,
                },
                cx,
            );
        }
    }
}
