//! Clone a repository as a project: its link, or the command a Git host gives to copy
//! ([`link`]), the machine when there are several, and the folder, which is beside the machine's
//! newest project until the user writes another. The machine's server clones it and adds it
//! (`Request::CloneProject`), so it goes on with the dialog closed.

mod link;

use std::path::PathBuf;

use agentz_protocol::{Request, Response};
use anyhow::bail;
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Pixels,
    SharedString, Subscription, Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::{ContextMenu, DropdownMenu, DropdownStyle, prelude::*};

use crate::controls::field_label;
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_error, dialog_field, dialog_footer,
    dialog_heading, dialog_surface, footer_button, footer_note,
};
use crate::machines::move_places::clone_folder;
use crate::machines::{MachineId, Machines, ProjectKey};
pub(crate) use link::CloneLink;

const KEY_CONTEXT: &str = "CloneProjectDialog";
const DIALOG_WIDTH: Pixels = px(460.);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

/// The repository is cloned and its project added.
pub(crate) struct ProjectCloned(pub ProjectKey);

pub(crate) struct CloneProjectDialog {
    machines: Entity<Machines>,
    machine: MachineId,
    repository: Entity<TextInput>,
    folder: Entity<TextInput>,
    /// The folder last filled in from the link: one the user wrote is theirs to keep.
    filled_folder: String,
    cloning: bool,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ProjectCloned> for CloneProjectDialog {}
impl EventEmitter<DismissEvent> for CloneProjectDialog {}

impl Focusable for CloneProjectDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.repository.focus_handle(cx)
    }
}

impl CloneProjectDialog {
    /// With no `machine`, the first that's online; `typed` is what was pasted already.
    pub(crate) fn new(
        machine: Option<MachineId>,
        typed: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let machines = Machines::global(cx);
        let machine = machine.unwrap_or_else(|| {
            let found = machines.read(cx);
            let mut ids = found
                .clients()
                .iter()
                .map(|client| client.read(cx).machine());
            let online = ids.find(|machine| found.is_online(*machine, cx));
            online.unwrap_or(MachineId::Local)
        });
        let repository =
            cx.new(|cx| TextInput::new("Link, owner/repository or git clone …", cx).tab_stop());
        let folder = cx.new(|cx| TextInput::new("~/projects/…", cx).tab_stop());
        let subscriptions = vec![
            cx.subscribe(&repository, |this, _, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    this.error = None;
                    this.fill_folder(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&folder, |this, _, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    this.error = None;
                    cx.notify();
                }
            }),
            cx.observe(&machines, |_, _, cx| cx.notify()),
        ];
        if let Some(typed) = typed {
            // Heard as a change of the field, which fills in the folder.
            repository.update(cx, |input, cx| input.set_text(typed, cx));
        }
        Self {
            machines,
            machine,
            repository,
            folder,
            filled_folder: String::new(),
            cloning: false,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    /// Whether something typed in it would be lost with it.
    pub(crate) fn holds_draft(&self, cx: &App) -> bool {
        !self.cloning && !self.repository.read(cx).text().trim().is_empty()
    }

    fn link(&self, cx: &App) -> Option<CloneLink> {
        CloneLink::asked_for(self.repository.read(cx).text())
    }

    /// The folder for the link typed: the one a pasted command names, or one named after the
    /// repository, beside the machine's newest project.
    fn fill_folder(&mut self, cx: &mut Context<Self>) {
        if self.folder.read(cx).text().as_ref() != self.filled_folder {
            return;
        }
        let folder = self.link(cx).map(|link| {
            let named = link
                .folder
                .as_deref()
                .map(|folder| folder.trim_end_matches('/'));
            match named {
                Some(folder) if is_whole_path(folder) => folder.to_string(),
                // From wherever the command would have been run.
                named => {
                    let name = named
                        .and_then(|folder| folder.rsplit(['/', '\\']).next())
                        .filter(|name| !["", ".", ".."].contains(name))
                        .unwrap_or(&link.name);
                    let client = self.machines.read(cx).client(self.machine, cx);
                    let store = client.map(|client| client.read(cx).projects().clone());
                    let projects = store.as_ref().map(|store| store.read(cx).projects());
                    clone_folder(projects.unwrap_or_default(), name)
                }
            }
        });
        let folder = folder.unwrap_or_default();
        if folder != self.filled_folder {
            self.filled_folder = folder.clone();
            self.folder
                .update(cx, |input, cx| input.set_text(folder, cx));
        }
    }

    fn pick_machine(&mut self, machine: MachineId, cx: &mut Context<Self>) {
        self.machine = machine;
        self.error = None;
        self.fill_folder(cx);
        cx.notify();
    }

    fn can_clone(&self, cx: &App) -> bool {
        !self.cloning
            && self.link(cx).is_some()
            && !self.folder.read(cx).text().trim().is_empty()
            && self.machines.read(cx).is_online(self.machine, cx)
    }

    fn clone_repository(&mut self, cx: &mut Context<Self>) {
        if !self.can_clone(cx) {
            return;
        }
        let machine = self.machine;
        let (Some(link), Some(client)) =
            (self.link(cx), self.machines.read(cx).client(machine, cx))
        else {
            return;
        };
        let request = client.read(cx).request(Request::CloneProject {
            url: link.url,
            path: PathBuf::from(self.folder.read(cx).text().trim()),
        });
        self.cloning = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let cloned = async {
                match request.await? {
                    Response::ProjectAdded(project) => Ok(project),
                    answer => bail!("unexpected answer: {answer:?}"),
                }
            }
            .await;
            if let Err(error) = &cloned {
                log::warn!("couldn't clone a repository: {error:#}");
            }
            // Closed meanwhile, the project shows once it's cloned all the same.
            this.update(cx, |this, cx| {
                this.cloning = false;
                match cloned {
                    Ok(project) => cx.emit(ProjectCloned(ProjectKey { machine, project })),
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The machine it's cloned on, whose click lists the others.
    fn render_machine(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let machines = self.machines.read(cx);
        if machines.clients().len() < 2 {
            return None;
        }
        let choices: Vec<(MachineId, SharedString, bool)> = machines
            .clients()
            .iter()
            .map(|client| {
                let client = client.read(cx);
                (client.machine(), client.label().clone(), client.is_online())
            })
            .collect();
        let label = machines.label(self.machine, cx);
        let current = self.machine;
        let dialog = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for (machine, label, is_online) in choices {
                let dialog = dialog.clone();
                let label = if is_online {
                    label
                } else {
                    format!("{label} (offline)").into()
                };
                menu = menu.toggleable_entry(
                    label,
                    machine == current,
                    ui::IconPosition::End,
                    None,
                    move |_, cx| {
                        dialog
                            .update(cx, |dialog, cx| dialog.pick_machine(machine, cx))
                            .ok();
                    },
                );
            }
            menu
        });
        Some(
            v_flex()
                .debug_selector(|| "clone-machine".into())
                .gap_1()
                .child(field_label("Machine"))
                // As wide as its name, not the dialog.
                .child(
                    h_flex().child(
                        DropdownMenu::new("clone-machine", label, menu)
                            .style(DropdownStyle::Bordered)
                            .trigger_size(ButtonSize::Medium)
                            .trigger_icon(IconName::ChevronDown)
                            .disabled(self.cloning),
                    ),
                )
                .into_any_element(),
        )
    }
}

/// Whether the machine finds the folder by its path alone.
fn is_whole_path(path: &str) -> bool {
    let mut characters = path.chars();
    path.starts_with(['/', '~', '\\'])
        || characters
            .next()
            .is_some_and(|letter| letter.is_ascii_alphabetic())
            && characters.next() == Some(':')
}

impl Render for CloneProjectDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let typed = !self.repository.read(cx).text().trim().is_empty();
        let is_online = self.machines.read(cx).is_online(self.machine, cx);
        let note = if self.cloning {
            Some("It goes on if you close this.".to_string())
        } else if !is_online {
            let label = self.machines.read(cx).label(self.machine, cx);
            Some(format!("{label} is offline."))
        } else if typed && self.link(cx).is_none() {
            Some("That isn’t a repository’s link.".to_string())
        } else {
            None
        };
        let machine = self.render_machine(window, cx);
        dialog_surface(DialogFrame::Card, DIALOG_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "clone-project-dialog".into())
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.clone_repository(cx)))
            .text_ui(cx)
            .child(
                dialog_body(window)
                    .child(dialog_heading(
                        "Clone a repository",
                        "It’s added as a project once it’s cloned.",
                        window,
                        cx,
                    ))
                    .child(dialog_field(
                        "Repository",
                        None,
                        self.repository.clone(),
                        window,
                        cx,
                    ))
                    .children(machine)
                    .child(dialog_field(
                        "Folder",
                        None,
                        self.folder.clone(),
                        window,
                        cx,
                    )),
            )
            .children(self.error.clone().map(|error| dialog_error(error, window)))
            .child(dialog_footer(
                note.map(footer_note),
                vec![
                    footer_button(
                        "clone-cancel",
                        if self.cloning { "Close" } else { "Cancel" },
                        FooterRole::Cancel,
                        false,
                        cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                        window,
                    ),
                    footer_button(
                        "clone-confirm",
                        if self.cloning { "Cloning…" } else { "Clone" },
                        FooterRole::Primary,
                        !self.can_clone(cx),
                        cx.listener(|this, _, _, cx| this.clone_repository(cx)),
                        window,
                    ),
                ],
                window,
                cx,
            ))
    }
}

#[cfg(test)]
mod tests;
