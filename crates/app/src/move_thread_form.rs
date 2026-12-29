//! What the user picks and is told before a thread moves to another machine
//! (`design/december-29`, topic 14): the machines, the folder to clone into where its project
//! isn't there yet, what stays and what stops. The dialog (`move_thread_dialog.rs`) has it, and
//! the card an agent asks with.

use std::path::PathBuf;

use agentz_protocol::Request;
use agentz_protocol::Response;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread_move::{MoveCheck, MoveRequest, MoveResponse, MovedMachine};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, Focusable, Pixels, SharedString,
    Subscription, Task, Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::{ContextMenu, PopoverMenu, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::controls::CONTROL_TEXT_SIZE;
use crate::dialog_layout::{dialog_input, in_sheet};
use crate::machines::move_places::{MovePlace, ProjectThere};
use crate::machines::thread_moves::{Destination, NewMove};
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::project_switcher::compact_path;
use crate::quick_loading::{loading_line, shown_once_slow};
use crate::times::format_moment;

const ROW_HEIGHT: Pixels = px(32.);
const TOUCH_ROW_HEIGHT: Pixels = px(44.);

/// Which machine is picked as the form shows.
pub(crate) enum Picks {
    /// The first that has the project.
    First,
    Machine(MachineId),
    /// An agent's card: the machine it named, or the first that has the project, and what it
    /// goes on with there.
    Card {
        machine: Option<MovedMachine>,
        prompt: Option<String>,
    },
}

pub(crate) struct MoveThreadForm {
    key: ThreadKey,
    machines: Entity<Machines>,
    places: Vec<MovePlace>,
    picked: Option<MachineId>,
    /// Which of the project's folders on the picked machine, when it has several there.
    folder_index: usize,
    /// Where it's cloned to, for a machine that doesn't have the project.
    folder_input: Entity<TextInput>,
    /// The user wrote a folder of their own, which another machine keeps.
    is_folder_typed: bool,
    /// What the thread's machine says of it; `None` while it's asked.
    check: Option<Result<MoveCheck, SharedString>>,
    /// The form is in an agent's card, which may be answered while the agent works.
    is_card: bool,
    /// The machine the agent named, until the user picks: found by its id, as this app may call
    /// it something else, or not have it.
    named: Option<MovedMachine>,
    /// What the agent goes on with there.
    prompt: Option<SharedString>,
    /// What the check was of, to ask again once that changed.
    checked: Option<(bool, Option<ThreadStatus>)>,
    machines_focus: FocusHandle,
    _check: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for MoveThreadForm {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.machines_focus.clone()
    }
}

impl MoveThreadForm {
    pub(crate) fn new(key: ThreadKey, picks: Picks, cx: &mut Context<Self>) -> Self {
        let machines = Machines::global(cx);
        let is_card = matches!(picks, Picks::Card { .. });
        let (picked, named, prompt) = match picks {
            Picks::First => (None, None, None),
            Picks::Machine(machine) => (Some(machine), None, None),
            Picks::Card { machine, prompt } => (None, machine, prompt),
        };
        // A move an agent asked for failed: Try Again takes what it goes on with along.
        let prompt = prompt.or_else(|| {
            let thread = machines.read(cx).thread(key, cx)?;
            let asked = thread.moving_to.as_ref()?.asked.as_ref()?;
            asked.prompt.clone().filter(|_| thread.could_not_move())
        });
        let folder_input = cx.new(|cx| TextInput::new("Folder", cx).tab_stop());
        let subscriptions = vec![
            cx.observe(&machines, |this, _, cx| this.sync(cx)),
            cx.subscribe(&folder_input, |this, input, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    let default = this.clone_folder().unwrap_or_default();
                    this.is_folder_typed = input.read(cx).text().as_ref() != default;
                    cx.notify();
                }
            }),
        ];
        let mut this = Self {
            key,
            machines,
            places: Vec::new(),
            picked,
            folder_index: 0,
            folder_input,
            is_folder_typed: false,
            check: None,
            is_card,
            named,
            prompt: prompt.map(SharedString::from),
            checked: None,
            machines_focus: cx.focus_handle().tab_stop(true),
            _check: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.sync(cx);
        if this.picked.is_none() && this.named.is_none() {
            let usable = |place: &&MovePlace| place.unusable.is_none();
            let first = this
                .places
                .iter()
                .filter(usable)
                .find(|place| !matches!(place.project, ProjectThere::ToClone(_)))
                .or_else(|| this.places.iter().find(usable))
                .map(|place| place.machine);
            if let Some(first) = first {
                this.pick(first, cx);
            }
        } else {
            this.fill_folder(cx);
        }
        this
    }

    /// Whether there's a machine to pick at all.
    pub(crate) fn has_machines(&self) -> bool {
        !self.places.is_empty()
    }

    pub(crate) fn is_chat(&self, cx: &App) -> bool {
        self.machines
            .read(cx)
            .thread(self.key, cx)
            .is_some_and(|thread| thread.is_chat())
    }

    /// The machines changed: their rows, and what the thread's own says, when it's news.
    fn sync(&mut self, cx: &mut Context<Self>) {
        if let Some(named) = &self.named {
            let found = self
                .machines
                .read(cx)
                .with_machine_id(&named.id, cx)
                .map(|client| client.read(cx).machine())
                .filter(|machine| *machine != self.key.machine);
            if found != self.picked {
                self.picked = found;
                self.folder_index = 0;
                cx.notify();
            }
        }
        let places = self.machines.read(cx).move_places(self.key, cx);
        if places != self.places {
            self.places = places;
            self.fill_folder(cx);
            cx.notify();
        }
        let now = {
            let machines = self.machines.read(cx);
            machines
                .client(self.key.machine, cx)
                .map(|client| {
                    let client = client.read(cx);
                    (
                        client.is_online(),
                        client.projects().read(cx).thread_status(self.key.thread),
                    )
                })
                .unwrap_or_default()
        };
        if self.checked != Some(now) {
            self.checked = Some(now);
            self.run_check(cx);
        }
    }

    /// Asks the thread's machine whether it can go. What it said before shows meanwhile.
    fn run_check(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.machines.read(cx).client(self.key.machine, cx) else {
            return;
        };
        let request = Request::MoveThread(MoveRequest::Check {
            thread_id: self.key.thread,
        });
        let answer = client.read(cx).request(request);
        self._check = cx.spawn(async move |this, cx| {
            let check = match answer.await {
                Ok(Response::MoveThread(MoveResponse::Check(check))) => Ok(check),
                Ok(answer) => Err(format!("unexpected answer: {answer:?}").into()),
                Err(error) => Err(format!("{error:#}").into()),
            };
            this.update(cx, |this, cx| {
                this.check = Some(check);
                cx.notify();
            })
            .ok();
        });
    }

    /// Tab and Shift-Tab in a card, between the machines and the folder it's cloned to. A
    /// dialog's go round by themselves.
    pub(crate) fn focus_other_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.folder_input.focus_handle(cx);
        if self.picks_clone() && !folder.is_focused(window) {
            window.focus(&folder, cx);
        } else {
            window.focus(&self.machines_focus, cx);
        }
        cx.notify();
    }

    fn place(&self) -> Option<&MovePlace> {
        let picked = self.picked?;
        self.places.iter().find(|place| place.machine == picked)
    }

    fn clone_folder(&self) -> Option<String> {
        match &self.place()?.project {
            ProjectThere::ToClone(clone) => Some(clone.folder.clone()),
            _ => None,
        }
    }

    pub(crate) fn pick(&mut self, machine: MachineId, cx: &mut Context<Self>) {
        self.named = None;
        self.picked = Some(machine);
        self.folder_index = 0;
        self.fill_folder(cx);
        cx.notify();
    }

    fn fill_folder(&mut self, cx: &mut Context<Self>) {
        if self.is_folder_typed {
            return;
        }
        if let Some(folder) = self.clone_folder()
            && self.folder_input.read(cx).text().as_ref() != folder
        {
            self.folder_input
                .update(cx, |input, cx| input.set_text(folder, cx));
        }
    }

    pub(crate) fn picks_clone(&self) -> bool {
        self.clone_folder().is_some()
    }

    /// The button's words.
    pub(crate) fn confirm_label(&self, cx: &App) -> SharedString {
        match self.picked {
            _ if self.picks_clone() => "Clone and Move".into(),
            Some(machine) => {
                format!("Move to {}", self.machines.read(cx).label(machine, cx)).into()
            }
            None => "Move".into(),
        }
    }

    /// Why it can't go now, in words for the user; nothing while that's being asked.
    pub(crate) fn reason(&self, cx: &App) -> Option<SharedString> {
        let machines = self.machines.read(cx);
        if self.places.is_empty() {
            return Some("There's no other machine to move it to.".into());
        }
        if let Some(named) = self.named.as_ref().filter(|_| self.picked.is_none()) {
            return Some(
                format!(
                    "{} isn't in this app. Pick another, or answer in one that has it.",
                    named.host
                )
                .into(),
            );
        }
        if let Some(picked) = self.picked {
            let label = machines.label(picked, cx);
            match self.place() {
                None => return Some(format!("{label} isn't in this app any more.").into()),
                Some(place) => {
                    match &place.unusable {
                        Some(why) if why.as_ref() == "Offline" => {
                            return Some(
                                format!("{label} is offline. Wait for it, or pick another.").into(),
                            );
                        }
                        Some(why) if why.as_ref() == "Needs an update" => {
                            return Some(
                            format!("{label}'s server needs an update first, in Settings › Machines.")
                                .into(),
                        );
                        }
                        Some(_) => {
                            return Some(format!("No agent is installed on {label}.").into());
                        }
                        None => {}
                    }
                }
            }
        }
        if self
            .place()
            .is_some_and(|place| place.project == ProjectThere::NoRemote)
        {
            return Some(
                "This project has no remote, so other machines can't tell their copy of it.".into(),
            );
        }
        match &self.check {
            // A card's yes waits for the agent.
            Some(Ok(check)) => check
                .refusal
                .clone()
                .or_else(|| check.working.clone().filter(|_| !self.is_card))
                .map(Into::into),
            Some(Err(error)) => Some(error.clone()),
            None => None,
        }
    }

    pub(crate) fn can_move(&self, cx: &App) -> bool {
        self.new_move(cx).is_some()
    }

    /// The move as it's picked, once it can be made.
    pub(crate) fn new_move(&self, cx: &App) -> Option<NewMove> {
        let machines = self.machines.read(cx);
        if self.reason(cx).is_some()
            || !matches!(self.check, Some(Ok(_)))
            || !machines.is_online(self.key.machine, cx)
        {
            return None;
        }
        let place = self.place()?;
        let destination = match &place.project {
            ProjectThere::NotNeeded => Destination::Chat,
            ProjectThere::Folders(folders) => folders.get(self.folder_index)?.0.clone(),
            ProjectThere::ToClone(clone) => {
                let folder = self.folder_input.read(cx).text().trim().to_string();
                if folder.is_empty() {
                    return None;
                }
                Destination::Clone {
                    url: clone.url.clone(),
                    name: clone.name.clone(),
                    path: PathBuf::from(folder),
                }
            }
            ProjectThere::NoRemote => return None,
        };
        let agent_id = match &place.uses_agent {
            Some((agent_id, _)) => agent_id.clone(),
            None => AgentId::new(machines.thread(self.key, cx)?.agent_id.clone()?),
        };
        let (account, same_login) = machines.account_there(self.key, place.machine, &agent_id, cx);
        Some(NewMove {
            key: self.key,
            to: place.machine,
            destination,
            agent_id,
            account,
            same_login,
            card: None,
        })
    }

    fn select(&mut self, step: isize, cx: &mut Context<Self>) {
        let usable: Vec<MachineId> = self
            .places
            .iter()
            .filter(|place| place.unusable.is_none())
            .map(|place| place.machine)
            .collect();
        if usable.is_empty() {
            return;
        }
        let now = usable
            .iter()
            .position(|machine| Some(*machine) == self.picked);
        let next = match (now, step) {
            (Some(now), step) => (now as isize + step).rem_euclid(usable.len() as isize) as usize,
            (None, 1..) => 0,
            (None, _) => usable.len() - 1,
        };
        self.pick(usable[next], cx);
    }

    pub(crate) fn select_next(&mut self, cx: &mut Context<Self>) {
        self.select(1, cx);
    }

    pub(crate) fn select_previous(&mut self, cx: &mut Context<Self>) {
        self.select(-1, cx);
    }

    /// A folder as the app writes one of that machine's.
    fn folder_text(machine: MachineId, folder: &std::path::Path) -> String {
        match machine {
            MachineId::Local => compact_path(folder),
            MachineId::Remote(_) => folder.display().to_string(),
        }
    }

    fn render_row(
        &self,
        index: usize,
        place: &MovePlace,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machines = self.machines.read(cx);
        let machine = place.machine;
        let is_picked = self.picked == Some(machine);
        let is_disabled = place.unusable.is_some();
        let label = machines.label(machine, cx);
        let icon = machines.machine_icon(machine, cx);
        let colors = cx.theme().colors();
        let (picked_background, hover) = (colors.element_selected, colors.ghost_element_hover);
        let folder = match &place.project {
            ProjectThere::Folders(folders) => {
                let shown = if is_picked { self.folder_index } else { 0 };
                folders.get(shown).map(|(_, folder)| {
                    let text = Self::folder_text(machine, folder);
                    let label = Label::new(text)
                        .size(LabelSize::Small)
                        .color(if is_disabled {
                            Color::Disabled
                        } else {
                            Color::Muted
                        })
                        .truncate();
                    if folders.len() < 2 || is_disabled {
                        return div().min_w_0().child(label).into_any_element();
                    }
                    self.render_folders(machine, folders, label, cx)
                })
            }
            _ => None,
        };
        let detail = match (&place.unusable, &place.uses_agent, &place.project) {
            (Some(why), ..) => Some((None, why.clone())),
            (None, None, ProjectThere::ToClone(_)) => Some((None, "Not there yet".into())),
            (None, Some((agent_id, name)), ProjectThere::ToClone(_)) => Some((
                Some(agent_id.clone()),
                format!("Uses {name} · Not there yet").into(),
            )),
            (None, Some((agent_id, name)), _) => {
                Some((Some(agent_id.clone()), format!("Uses {name}").into()))
            }
            _ => None,
        };
        let name_color = if is_disabled {
            Color::Disabled
        } else {
            Color::Default
        };
        // As the card's other words.
        let name_size = if self.is_card {
            LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE))
        } else {
            LabelSize::Default
        };
        h_flex()
            .id(("move-machine", index))
            // The list is one stop, whose arrows pick.
            .skip_tab_scope()
            .debug_selector({
                let label = label.clone();
                move || format!("move-machine-{label}")
            })
            .h(if in_sheet(window) || crate::responsive::is_phone(window) {
                TOUCH_ROW_HEIGHT
            } else {
                ROW_HEIGHT
            })
            .w_full()
            .px_2()
            .gap_2()
            .rounded(px(5.))
            .when(is_picked, |row| row.bg(picked_background))
            .when(!is_picked && !is_disabled, |row| {
                row.hover(move |style| style.bg(hover))
            })
            .child(Icon::new(icon).size(IconSize::Small).color(if is_disabled {
                Color::Disabled
            } else {
                Color::Muted
            }))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .max_w_full()
                            .child(Label::new(label).size(name_size).color(name_color)),
                    )
                    .children(folder),
            )
            .children(
                detail.map(|(agent, words): (Option<AgentId>, SharedString)| {
                    h_flex()
                        .flex_none()
                        .gap_1()
                        .children(agent.map(|agent| {
                            agent_logo_or(&agent, IconName::Sparkle, Color::Muted, cx)
                                .size(IconSize::Small)
                        }))
                        .child(
                            Label::new(words)
                                .size(LabelSize::Small)
                                .color(if is_disabled {
                                    Color::Disabled
                                } else {
                                    Color::Muted
                                }),
                        )
                }),
            )
            // The check's room stays, so the words before it stand in one line.
            .child(div().size(px(14.)).flex_none().when(is_picked, |room| {
                room.debug_selector(|| "move-machine-picked".into()).child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Accent),
                )
            }))
            .when(!is_disabled, |row| {
                row.cursor_pointer().on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(machine, cx)),
                )
            })
            .into_any_element()
    }

    /// The project's folder there, whose click lists the others.
    fn render_folders(
        &self,
        machine: MachineId,
        folders: &[(Destination, PathBuf)],
        label: Label,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts: Vec<String> = folders
            .iter()
            .map(|(_, folder)| Self::folder_text(machine, folder))
            .collect();
        let form = cx.weak_entity();
        PopoverMenu::new("move-folders")
            .trigger(
                ui::ButtonLike::new("move-folder")
                    .child(
                        h_flex().min_w_0().gap_1().child(label).child(
                            Icon::new(IconName::ChevronDown)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        ),
                    )
                    .style(ui::ButtonStyle::Transparent),
            )
            .menu(move |window, cx| {
                let (form, texts) = (form.clone(), texts.clone());
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for (index, text) in texts.into_iter().enumerate() {
                        let form = form.clone();
                        menu = menu.entry(text, None, move |_, cx| {
                            form.update(cx, |form, cx| {
                                form.pick(machine, cx);
                                form.folder_index = index;
                                cx.notify();
                            })
                            .ok();
                        });
                    }
                    menu
                }))
            })
            .into_any_element()
    }

    /// What stays, and what ends, as `check` says.
    fn check_lines(&self, check: &MoveCheck, cx: &App) -> Vec<AnyElement> {
        let machines = self.machines.read(cx);
        let mut stays = vec!["files git ignores, like .env and node_modules".to_string()];
        stays.extend(check.stays.iter().cloned());
        let mut lines = Vec::new();
        lines.push(line(
            "move-stays",
            machines.machine_icon(self.key.machine, cx),
            Color::Muted,
            format!("Stays here: {}.", stays.join("; ")),
        ));
        let mut stops: Vec<String> = check
            .stops
            .iter()
            .map(|stop| match stop.in_terminal {
                true => format!("{}, in this thread's terminal", stop.name),
                false => stop.name.clone(),
            })
            .collect();
        // Without a machine picked, nothing says whether it goes along.
        if let Some(at) = check.continues_at
            && self
                .new_move(cx)
                .is_some_and(|new_move| !new_move.same_login)
        {
            stops.push(format!(
                "Continue at reset, {}",
                format_moment(at, crate::clock::now())
            ));
        }
        if !stops.is_empty() {
            lines.push(line(
                "move-stops",
                IconName::Warning,
                Color::Warning,
                format!("Stops here: {}.", stops.join("; ")),
            ));
        }
        lines
    }
}

/// One of the form's 12 px lines.
pub(crate) fn line(
    selector: &'static str,
    icon: IconName,
    color: Color,
    words: impl Into<SharedString>,
) -> AnyElement {
    h_flex()
        .debug_selector(move || selector.into())
        .items_start()
        .gap_2()
        .child(
            div()
                .mt(rems_from_px(3_f32))
                .flex_none()
                .child(Icon::new(icon).size(IconSize::XSmall).color(color)),
        )
        .child(
            div()
                .min_w_0()
                .child(Label::new(words).size(LabelSize::Small).color(color)),
        )
        .into_any_element()
}

impl Render for MoveThreadForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let places = self.places.clone();
        let rows: Vec<AnyElement> = places
            .iter()
            .enumerate()
            .map(|(index, place)| self.render_row(index, place, window, cx))
            .collect();
        let colors = cx.theme().colors();
        let (border, focused) = (colors.border, colors.border_focused);
        let clone = match self.place().map(|place| &place.project) {
            Some(ProjectThere::ToClone(clone)) => Some(clone.repository.clone()),
            _ => None,
        };
        let lines = match &self.check {
            Some(Ok(check)) => self.check_lines(check, cx),
            Some(Err(_)) => Vec::new(),
            None => vec![shown_once_slow(
                "move-checking",
                "move-checking",
                loading_line("Looking at the thread…"),
            )],
        };
        // Plain, in quotes and whole: the words are the agent's, and a page may have given it
        // them.
        let goes_on = self.prompt.as_ref().map(|prompt| {
            line(
                "move-goes-on",
                IconName::PlayOutlined,
                Color::Default,
                format!("Goes on there: \u{201c}{prompt}\u{201d}"),
            )
        });
        let frame_background = cx.theme().colors().editor_background;
        v_flex()
            .map(|form| {
                if self.is_card {
                    form.gap_2()
                } else {
                    form.gap_3()
                }
            })
            .child(
                v_flex()
                    .debug_selector(|| "move-machines".into())
                    .when(self.is_card, |frame| frame.bg(frame_background))
                    .track_focus(&self.machines_focus)
                    .p_1()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(border)
                    .when(
                        self.machines_focus.is_focused(window) && window.last_input_was_keyboard(),
                        |frame| frame.border_color(focused),
                    )
                    .children(rows),
            )
            .children(clone.map(|repository| {
                v_flex()
                    .gap_1()
                    .child(
                        Label::new(format!("Clone {repository} into"))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        div()
                            .debug_selector(|| "move-clone-folder".into())
                            .child(dialog_input(&self.folder_input, false, window, cx)),
                    )
            }))
            .child(v_flex().gap_1p5().children(goes_on).children(lines))
    }
}
