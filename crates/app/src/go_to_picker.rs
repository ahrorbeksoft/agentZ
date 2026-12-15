//! Cmd-P: go to a workspace, a tab or a pane, or a thread in Threads, as herdr's Go To picker
//! does. The view on screen's places come first; typing filters them by name or by where
//! they are, and searches what the threads said (`messages`), listed under them.

mod messages;

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, ScrollHandle, Subscription, Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::{
    Divider, HighlightedLabel, ListItem, ListItemSpacing, ListSubHeader, WithScrollbar as _,
    prelude::*,
};

use crate::controls::AgentIcon;
use crate::dialog_layout::{DialogFrame, dialog_surface};
use crate::machines::{Machines, ProjectKey, ThreadKey};
use crate::project_info::render_project_icon;
use crate::sidebar::thread_agent_icon;
use crate::spaces_view::{PaneKey, SpaceKey, TabKey};
use search_folding::{SearchText as _, fold_search_text, fuzzy_match};

const KEY_CONTEXT: &str = "GoToPicker";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Space(SpaceKey),
    Tab(TabKey),
    Pane(PaneKey),
    Thread(ThreadKey),
    /// A thread at one of its messages, with Find on the query that found it.
    Message {
        thread: ThreadKey,
        entry: usize,
        query: SharedString,
    },
}

#[derive(Clone)]
pub enum PlaceIcon {
    /// Colored already: a thread's agent icon can be on its account's color.
    Icon(AgentIcon),
    /// The project's own icon, as its rows show it.
    Project(ProjectKey),
}

#[derive(Clone)]
pub struct PlaceEntry {
    pub place: Place,
    pub icon: PlaceIcon,
    pub label: SharedString,
    /// Where it is, beside its name.
    pub detail: SharedString,
    pub section: SharedString,
}

/// The Threads view's threads, as its sidebar lists them, then the chats among them.
pub fn thread_places(cx: &App) -> Vec<PlaceEntry> {
    let machines = Machines::global(cx);
    let machines = machines.read(cx);
    let has_remotes = machines.has_remotes();
    let (chats, threads): (Vec<_>, Vec<_>) = machines
        .active_threads(cx)
        .into_iter()
        .partition(|(_, thread)| thread.is_chat());
    let chats = chats.into_iter().map(|(machine, thread)| {
        let detail = if has_remotes {
            machines.label(machine, cx)
        } else {
            SharedString::default()
        };
        PlaceEntry {
            place: Place::Thread(ThreadKey {
                machine,
                thread: thread.id,
            }),
            icon: PlaceIcon::Icon(thread_agent_icon(machine, &thread, Color::Muted, cx)),
            label: thread.title.into(),
            detail,
            section: "Chats".into(),
        }
    });
    threads
        .into_iter()
        .map(|(machine, thread)| {
            let project = machines.projects(machine, cx).and_then(|store| {
                store
                    .read(cx)
                    .project(thread.project_id)
                    .map(|project| machines.project_label(machine, project, cx))
            });
            let detail: SharedString = match (has_remotes, project) {
                (true, Some(project)) => {
                    format!("{} · {project}", machines.label(machine, cx)).into()
                }
                (true, None) => machines.label(machine, cx),
                (false, project) => project.unwrap_or_default(),
            };
            PlaceEntry {
                place: Place::Thread(ThreadKey {
                    machine,
                    thread: thread.id,
                }),
                icon: PlaceIcon::Icon(thread_agent_icon(machine, &thread, Color::Muted, cx)),
                label: thread.title.into(),
                detail,
                section: "Threads".into(),
            }
        })
        .chain(chats)
        .collect()
}

pub struct GoToPicker {
    places: Vec<PlaceEntry>,
    on_choose: Rc<dyn Fn(Place, &mut Window, &mut App)>,
    search: Entity<TextInput>,
    /// The places that match, by index, with where their names matched.
    matches: Vec<(usize, Vec<usize>)>,
    /// The threads listed, whose messages are searched: their places, and the project and
    /// machine their messages' rows name.
    message_threads: HashMap<ThreadKey, (usize, SharedString)>,
    /// What the threads said that matches, under the places (`messages`).
    messages: messages::MessageResults,
    /// Into the places that match, then the messages.
    selected_index: usize,
    scroll_handle: ScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for GoToPicker {}

impl Focusable for GoToPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl GoToPicker {
    pub fn new(
        places: Vec<PlaceEntry>,
        on_choose: impl Fn(Place, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextInput::new("Go to a workspace, tab, pane or thread…", cx));
        let subscription = cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
            this.selected_index = 0;
            this.update_matches(cx);
        });
        window.focus(&search.focus_handle(cx), cx);
        let message_threads = message_threads(&places, cx);
        let mut this = Self {
            places,
            on_choose: Rc::new(on_choose),
            search,
            matches: Vec::new(),
            message_threads,
            messages: Default::default(),
            selected_index: 0,
            scroll_handle: ScrollHandle::new(),
            _subscription: subscription,
        };
        this.update_matches(cx);
        this
    }

    fn update_matches(&mut self, cx: &mut Context<Self>) {
        let query = fold_search_text(self.search.read(cx).text().trim());
        self.matches = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                fuzzy_match(&query, &entry.label)
                    .or_else(|| entry.detail.search_contains(&query).then(Vec::new))
                    .map(|positions| (index, positions))
            })
            .collect();
        self.search_messages(cx);
        self.selected_index = self.selected_index.min(self.row_count().saturating_sub(1));
        self.scroll_handle.scroll_to_item(0);
        cx.notify();
    }

    /// The places that match, then the messages.
    fn row_count(&self) -> usize {
        self.matches.len() + self.messages.rows.len()
    }

    fn section(&self, index: usize) -> Option<&SharedString> {
        static MESSAGES: SharedString = SharedString::new_static("Messages");
        match self.matches.get(index) {
            Some((place, _)) => Some(&self.places[*place].section),
            None => (index < self.row_count()).then_some(&MESSAGES),
        }
    }

    fn starts_section(&self, index: usize) -> bool {
        index == 0 || self.section(index - 1) != self.section(index)
    }

    fn scroll_to_selection(&self) {
        let headings = (0..=self.selected_index)
            .filter(|index| self.starts_section(*index))
            .count();
        self.scroll_handle
            .scroll_to_item(self.selected_index + headings);
    }

    fn select_next(&mut self, _: &menu::SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if self.row_count() > 0 {
            self.selected_index = (self.selected_index + 1) % self.row_count();
            self.scroll_to_selection();
            cx.notify();
        }
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.row_count() > 0 {
            self.selected_index = self
                .selected_index
                .checked_sub(1)
                .unwrap_or(self.row_count() - 1);
            self.scroll_to_selection();
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let place = match self.matches.get(self.selected_index) {
            Some((place, _)) => Some(self.places[*place].place.clone()),
            None => self.message_place(self.selected_index - self.matches.len()),
        };
        if let Some(place) = place {
            self.choose(place, window, cx);
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn choose(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
        let on_choose = self.on_choose.clone();
        // After the picker has closed and given focus back, so the place can take it.
        window.defer(cx, move |window, cx| on_choose(place, window, cx));
    }

    fn render_icon(icon: &PlaceIcon, cx: &App) -> AnyElement {
        match icon {
            PlaceIcon::Icon(icon) => icon.clone().size(IconSize::Small).into_any_element(),
            PlaceIcon::Project(key) => {
                let project = Machines::global(cx)
                    .read(cx)
                    .projects(key.machine, cx)
                    .and_then(|store| store.read(cx).project(key.project).cloned());
                match project {
                    Some(project) => render_project_icon(key.machine, &project, px(16.), cx),
                    None => Icon::new(IconName::Folder)
                        .size(IconSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                }
            }
        }
    }

    fn render_match(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (place, positions) = self.matches.get(index)?;
        let entry = &self.places[*place];
        let place = entry.place.clone();
        Some(
            ListItem::new(("go-to-entry", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(index == self.selected_index)
                .start_slot(Self::render_icon(&entry.icon, cx))
                .child(
                    h_flex()
                        .debug_selector(|| format!("go-to-{}", entry.label))
                        .min_w_0()
                        .gap_2()
                        .child(HighlightedLabel::new(
                            entry.label.clone(),
                            positions.clone(),
                        ))
                        .child(
                            Label::new(entry.detail.clone())
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.choose(place.clone(), window, cx)),
                )
                .into_any_element(),
        )
    }
}

impl Render for GoToPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        let mut rows = Vec::with_capacity(self.row_count() * 2);
        for index in 0..self.row_count() {
            if self.starts_section(index)
                && let Some(section) = self.section(index).cloned()
            {
                rows.push(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .when(index > 0, |this| this.mt_1().child(Divider::horizontal()))
                        .child(ListSubHeader::new(section).inset(true))
                        .into_any_element(),
                );
            }
            match index.checked_sub(self.matches.len()) {
                None => rows.extend(self.render_match(index, cx)),
                Some(message) => rows.extend(self.render_message(message, cx)),
            }
        }
        let is_searching = self.messages.waiting > 0;

        dialog_surface(DialogFrame::Picker, rems(34.), window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "go-to-picker".into())
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .border_b_1()
                    .border_color(divider)
                    .child(
                        Icon::new(IconName::MagnifyingGlass)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(self.search.clone()),
            )
            .child(
                // The scrollbar sits on this non-scrolling wrapper so it stays put, as in Zed.
                div()
                    .id("go-to-scroll")
                    .child(
                        v_flex()
                            .id("go-to-entries")
                            .max_h(rems(24.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_1()
                            .children(rows)
                            .when(self.row_count() == 0 && !is_searching, |list| {
                                list.child(
                                    div()
                                        .px_2()
                                        .py_1p5()
                                        .child(Label::new("Nothing matches").color(Color::Muted)),
                                )
                            }),
                    )
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx),
            )
            .when(is_searching, |this| {
                this.child(
                    h_flex()
                        .debug_selector(|| "go-to-searching".into())
                        .justify_end()
                        .px_3()
                        .py_1()
                        .border_t_1()
                        .border_color(divider)
                        .child(
                            Label::new("Searching messages…")
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        ),
                )
            })
    }
}

/// The listed threads by key, with their places and where their messages' rows say they are:
/// the project, and the machine when there are others.
fn message_threads(places: &[PlaceEntry], cx: &App) -> HashMap<ThreadKey, (usize, SharedString)> {
    let machines = Machines::global(cx);
    let machines = machines.read(cx);
    let has_remotes = machines.has_remotes();
    let projects: HashMap<ThreadKey, SharedString> = machines
        .active_threads(cx)
        .into_iter()
        .filter_map(|(machine, thread)| {
            let store = machines.projects(machine, cx)?;
            let store = store.read(cx);
            let project = store.project(thread.project_id)?;
            let key = ThreadKey {
                machine,
                thread: thread.id,
            };
            Some((key, machines.project_label(machine, project, cx)))
        })
        .collect();
    places
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let Place::Thread(thread) = entry.place else {
                return None;
            };
            let machine = has_remotes.then(|| machines.label(thread.machine, cx));
            let detail = match (projects.get(&thread).cloned(), machine) {
                (Some(project), Some(machine)) => format!("{project} · {machine}").into(),
                (Some(project), None) => project,
                (None, Some(machine)) => machine,
                (None, None) => SharedString::default(),
            };
            Some((thread, (index, detail)))
        })
        .collect()
}
