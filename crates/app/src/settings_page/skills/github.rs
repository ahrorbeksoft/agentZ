//! Add Skill's Add from GitHub… (design/skills-sharing topic 8 A): a dialog that lists a
//! repository's skills, checked, on the machine the page shows, and adds the picks, keeping
//! where each came from for updates (topic 9 A), and the row's Update.

use agentz_protocol::skills::{RepoRequest, RepoSkills};
use agentz_protocol::{Request, Response};
use collections::HashSet;
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Task,
    Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;
use util::ResultExt as _;

use super::super::sharing::MachineScope;
use super::super::{SKILLS_DIALOG_KEY_CONTEXT, SettingsPage, SettingsPageEvent};
use super::checklist::{Checklist, ChecklistItem, button_label, group_by};
use super::{render_error, short_commit};
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_field, dialog_footer, dialog_line, dialog_surface,
    dialog_title, footer_button,
};
use crate::quick_loading::loading_line;
use crate::server_client::ServerClient;
use crate::shared_settings::SharedSection;

/// The dialog's width, as the mock's.
const GITHUB_SKILLS_WIDTH: Pixels = px(560.);
/// How long typing rests before the repository is listed.
const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(600);

/// The dialog itself: the page opens it over Settings in the shell's overlay layer; its
/// picks become one `RepoRequest::Add` on the client the page shows.
pub struct AddFromGitHubDialog {
    client: Entity<ServerClient>,
    repository: Entity<TextInput>,
    /// The listing and its rows, in the same order; `None` until the repository answers.
    found: Option<(RepoSkills, Checklist)>,
    /// The exact repository string that produced `found` — Add must re-resolve the same
    /// way (the typed branch/folder lives here; `found.repo` is only the normalized name).
    listed_from: String,
    /// Stale-response guard: bumped on every input change and every load, so an answer
    /// to a superseded request never lands on screen.
    list_epoch: usize,
    /// What agentZ already has, so a skill of the same name is greyed out.
    have: HashSet<String>,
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

    /// Whether something typed in it would be lost with it.
    pub(crate) fn holds_draft(&self, cx: &App) -> bool {
        !self.repository.read(cx).text().is_empty()
    }

    /// Typing changed what repository is meant: every choice bound to the previous listing
    /// dies with it — a pending answer is ignored via the epoch — then a fresh debounce.
    fn repository_changed(&mut self, cx: &mut Context<Self>) {
        self.list_epoch += 1;
        self.found = None;
        self.listed_from.clear();
        self.error = None;
        self.loading = false;
        self.load_debounced(cx);
    }

    /// The repository listed again once typing rests.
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
                        let list = this.checklist(&found);
                        this.listed_from = repository;
                        this.found = Some((found, list));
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

    /// Enter lists what's typed at once, or adds the checked skills once they're listed. A
    /// listing with none checked stays: listing it again would check them all.
    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let is_typing = self.repository.focus_handle(cx).is_focused(window);
        if !is_typing && !self.focus_handle.is_focused(window) {
            // A button of the dialog has the keys, and Enter presses that one.
            cx.propagate();
        } else if self.found.is_some() {
            self.add(cx);
        } else if !self.loading {
            // Left running, the pause would list the repository a second time.
            self._debounce = Task::ready(());
            self.load(cx);
        }
    }

    fn checklist(&self, found: &RepoSkills) -> Checklist {
        let items = found
            .skills
            .iter()
            .map(|skill| ChecklistItem {
                name: skill.name.clone(),
                description: skill.description.clone(),
                tag: None,
                path: Some(skill.path.clone()),
                already_added: self.have.contains(&skill.name),
            })
            .collect();
        let groups = group_by(&found.skills, |skill| Self::group_label(&skill.path));
        Checklist::new("github", items, groups)
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some((_, list)) = &mut self.found {
            list.toggle(index);
            cx.notify();
        }
    }

    /// Add N Skills: one `RepoRequest::Add` for the checked folders at the listed commit —
    /// the server validates them against it — and closes. The repository is the string
    /// that *produced this listing* (branch/folder included), not `found.repo`.
    fn add(&mut self, cx: &mut Context<Self>) {
        let Some((found, list)) = &self.found else {
            return;
        };
        if self.adding || list.checked_count() == 0 {
            return;
        }
        self.adding = true;
        let paths: Vec<String> = list
            .checked()
            .into_iter()
            .map(|index| found.skills[index].path.clone())
            .collect();
        let request = self.client.read(cx).request(Request::RepoSkills {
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
}

/// "3 skills in anthropics/skills at main · abc1234", over the list.
pub(super) fn listing_status(found: &RepoSkills) -> String {
    let count = found.skills.len();
    format!(
        "{count} skill{} in {} at {} · {}",
        if count == 1 { "" } else { "s" },
        found.repo,
        found.ref_name,
        short_commit(&found.commit),
    )
}

impl Render for AddFromGitHubDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body: Option<AnyElement> = match &self.found {
            Some((found, _)) if found.skills.is_empty() => Some(
                Label::new("No skills in that repository.")
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
            ),
            Some((_, list)) => Some(list.render(self.adding, Self::toggle, window, cx)),
            None if self.loading => Some(
                h_flex()
                    .debug_selector(|| "github-skills-loading".into())
                    .child(loading_line("Reading the repository…"))
                    .into_any_element(),
            ),
            None => None,
        };
        let count = self
            .found
            .as_ref()
            .map_or(0, |(_, list)| list.checked_count());
        let status = self.found.as_ref().map(|(found, _)| listing_status(found));
        dialog_surface(DialogFrame::Card, GITHUB_SKILLS_WIDTH, window, cx)
            .debug_selector(|| "github-skills-dialog".into())
            .key_context(SKILLS_DIALOG_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(Self::confirm))
            .child(
                dialog_body(window)
                    .child(dialog_title("Add skills from GitHub", window, cx))
                    .child(
                        dialog_field(
                            "Repository",
                            Some(
                                "owner/repo, a URL, or a folder in it. Skills run with your \
                                 agents' permissions: add only from sources you trust."
                                    .into(),
                            ),
                            self.repository.clone(),
                            window,
                            cx,
                        )
                        .debug_selector(|| "github-repo-field".into())
                        .children(status.map(dialog_line)),
                    )
                    .children(body)
                    .children(self.error.clone().map(|error| {
                        div()
                            .pt_2()
                            .child(render_error(error, "github-skills-error"))
                    })),
            )
            .child(dialog_footer(
                None,
                vec![
                    footer_button(
                        "github-skills-cancel",
                        "Cancel",
                        FooterRole::Cancel,
                        false,
                        cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                        window,
                    ),
                    footer_button(
                        "github-skills-add",
                        if self.adding {
                            "Adding…".into()
                        } else {
                            button_label("Add", count)
                        },
                        FooterRole::Primary,
                        count == 0 || self.adding || self.loading,
                        cx.listener(|this, _, _, cx| this.add(cx)),
                        window,
                    ),
                ],
                window,
                cx,
            ))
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

    /// Update: replaces the skill with the update the row shows, whose button waits until the
    /// machine has fetched it.
    pub(super) fn update_repo_skill(
        &mut self,
        name: String,
        commit: String,
        cx: &mut Context<Self>,
    ) {
        let client = self.agents_client(cx);
        let updating = (client.read(cx).machine(), name.clone());
        if !self.updating_skills.insert(updating.clone()) {
            return;
        }
        self.send_skill_request(
            &client,
            Request::RepoSkills {
                action: RepoRequest::Update { name, commit },
            },
            "Couldn't update the skill",
            move |this| {
                this.updating_skills.remove(&updating);
            },
            cx,
        );
    }

    /// Checks for updates from the skills' sources when the page opens, the section or the
    /// machine changes — the server's daily `account_sync_tick` does the rest — never on a
    /// render. A machine's skills only: Shared's keep no source.
    pub(in crate::settings_page) fn check_repo_skills(&self, cx: &App) {
        if self.lists_view(SharedSection::Skills, cx) != MachineScope::Shared {
            self.agents_client(cx).read(cx).send(
                Request::RepoSkills {
                    action: RepoRequest::Check,
                },
                cx,
            );
        }
    }
}
