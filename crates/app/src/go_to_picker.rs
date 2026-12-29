//! Cmd-P: go to a thread, as herdr's Go To picker does. Typing filters them by name or by
//! where they are, the closest names first, and searches what the threads said (`messages`),
//! listed under them.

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

use crate::controls::{AgentIcon, nothing_listed, picker_note};
use crate::dialog_layout::{
    DialogFrame, PICKER_LIST_HEIGHT, PICKER_WIDTH, dialog_surface, picker_search_row,
};
use crate::machines::{Machines, ThreadKey};
use crate::quick_loading::loading_line;
use crate::sidebar::thread_agent_icon;
use search_folding::{MatchRank, SearchQuery};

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
    Thread(ThreadKey),
    /// A thread at one of its messages, with Find on the query that found it.
    Message {
        thread: ThreadKey,
        entry: usize,
        query: SharedString,
    },
}

#[derive(Clone)]
pub struct PlaceEntry {
    pub place: Place,
    /// Colored already: a thread's agent icon can be on its account's color.
    pub icon: AgentIcon,
    pub label: SharedString,
    /// Where it is, beside its name.
    pub detail: SharedString,
    pub section: SharedString,
}

/// The threads, as the sidebar lists them, then the chats among them.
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
            icon: thread_agent_icon(machine, &thread, Color::Muted, cx),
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
                    format!("{project} · {}", machines.label(machine, cx)).into()
                }
                (true, None) => machines.label(machine, cx),
                (false, project) => project.unwrap_or_default(),
            };
            PlaceEntry {
                place: Place::Thread(ThreadKey {
                    machine,
                    thread: thread.id,
                }),
                icon: thread_agent_icon(machine, &thread, Color::Muted, cx),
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
    /// The places that match, by index, with where their names matched: section by section,
    /// the closest names first.
    matches: Vec<(usize, Vec<usize>)>,
    /// The threads listed, whose messages are searched, and each one's place.
    message_threads: HashMap<ThreadKey, usize>,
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
        let search = cx.new(|cx| TextInput::new("Go to a thread…", cx));
        let subscription = cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
            this.selected_index = 0;
            this.update_matches(cx);
        });
        window.focus(&search.focus_handle(cx), cx);
        let message_threads = places
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| match entry.place {
                Place::Thread(thread) => Some((thread, index)),
                Place::Message { .. } => None,
            })
            .collect();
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
        let query = SearchQuery::new(self.search.read(cx).text().trim());
        let mut matches: Vec<(usize, MatchRank, Vec<usize>)> = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let (rank, positions) =
                    query.rank_or(&entry.label, |query| query.is_in(&entry.detail))?;
                Some((index, rank, positions))
            })
            .collect();
        // The places come section by section, and stay so.
        for section in matches
            .chunk_by_mut(|(a, ..), (b, ..)| self.places[*a].section == self.places[*b].section)
        {
            section.sort_by_key(|(_, rank, _)| *rank);
        }
        self.matches = matches
            .into_iter()
            .map(|(index, _, positions)| (index, positions))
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

    fn render_match(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (place, positions) = self.matches.get(index)?;
        let entry = &self.places[*place];
        let place = entry.place.clone();
        Some(
            ListItem::new(("go-to-entry", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(index == self.selected_index)
                .start_slot(entry.icon.clone().size(IconSize::Small))
                .child(
                    h_flex()
                        .debug_selector(|| format!("go-to-{}", entry.label))
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .child(
                            div().flex_1().min_w_0().child(
                                HighlightedLabel::new(entry.label.clone(), positions.clone())
                                    .truncate(),
                            ),
                        )
                        .child(render_detail(entry)),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.choose(place.clone(), window, cx)),
                )
                .into_any_element(),
        )
    }
}

/// Where a thread is, at its row's right end: a long title leaves it room.
fn render_detail(entry: &PlaceEntry) -> gpui::Div {
    div()
        .debug_selector(|| format!("go-to-detail-{}", entry.label))
        .flex_none()
        .max_w(relative(0.45))
        .child(
            Label::new(entry.detail.clone())
                .size(LabelSize::Small)
                .color(Color::Muted)
                .truncate(),
        )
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

        dialog_surface(DialogFrame::Picker, PICKER_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "go-to-picker".into())
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(picker_search_row(&self.search, cx))
            .child(
                // The scrollbar sits on this non-scrolling wrapper so it stays put, as in Zed.
                v_flex()
                    .id("go-to-scroll")
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("go-to-entries")
                            .min_h_0()
                            .max_h(PICKER_LIST_HEIGHT)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_1()
                            .children(rows)
                            .when(self.row_count() == 0 && !is_searching, |list| {
                                let query = self.search.read(cx).text();
                                list.child(picker_note(nothing_listed(query, "No threads yet")))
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
                        .child(loading_line("Searching messages…").label_size(LabelSize::XSmall)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use projects::ThreadId;

    use super::*;
    use crate::machines::MachineId;
    use crate::server_client::ServerClient;

    /// A long title is cut before its project, which stays in the row, and in a short window the
    /// last row still scrolls into the picker.
    #[gpui::test]
    fn a_long_title_leaves_its_project_room(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            crate::machines::init_for_test(vec![client], cx);
        });
        let place = |id: u64, label: String| PlaceEntry {
            place: Place::Thread(ThreadKey {
                machine: MachineId::Local,
                thread: ThreadId(id),
            }),
            icon: Icon::new(IconName::Chat).into(),
            label: label.into(),
            detail: "storefront".into(),
            section: "Threads".into(),
        };
        let places = (0..40)
            .map(|id| place(id, format!("Thread {id}")))
            .chain([place(40, "long title ".repeat(30))])
            .collect();
        let (_, cx) =
            cx.add_window_view(|window, cx| GoToPicker::new(places, |_, _, _| {}, window, cx));
        cx.simulate_resize(gpui::size(px(1100.), px(480.)));
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        let long: &'static str = Box::leak("long title ".repeat(30).into_boxed_str());
        let bounds = |prefix: &str, cx: &mut VisualTestContext| {
            let selector: &'static str = Box::leak(format!("{prefix}{long}").into_boxed_str());
            cx.debug_bounds(selector).expect("the row is drawn")
        };
        let picker = cx
            .debug_bounds("go-to-picker")
            .expect("the picker is drawn");
        let row = bounds("go-to-", cx);
        let detail = bounds("go-to-detail-", cx);
        assert!(detail.size.width > px(0.));
        assert!(detail.right() <= row.right() && row.right() <= picker.right());
        assert!(picker.size.height < px(480.) - crate::dialog_layout::PICKER_TOP);
        assert!(row.bottom() <= picker.bottom(), "{row:?} in {picker:?}");
    }
}
