//! The thread's header: its toolbar, crumbs to the chat, project and parent, the title
//! menu, and renaming the thread in place.

use std::path::PathBuf;
use std::rc::Rc;

use agentz_protocol::thread::ConnectionStatus;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, Focusable, MouseButton, Pixels, PromptLevel,
    Stateful, WeakEntity, Window,
};
use projects::{Project, ProjectId, Thread, ThreadId};
use text_input::TextInput;
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*, rems_from_px};
use util::ResultExt as _;

use crate::NewChat;
use crate::machines::{Machines, ThreadKey, project_at};
use crate::project_info::{render_project_icon, workspace_icon};
use crate::project_store::{ProjectStore, RenameStart};
use crate::server_client::ServerClient;
use crate::thread_menu_entries::{
    FirstEntries, archive_entry, change_entry, move_entry, with_delete_entry, with_first_entries,
};

use super::checkout_pickers::render_folder_crumb;
use crate::top_row::{TopRow, holds_press, render_panel_icon, thread_header};

use super::layout::COMPACT_HEADER_WIDTH;
use super::{AgentView, AgentViewEvent, RENAME_KEY_CONTEXT, TOOLBAR_HEIGHT};

/// This narrow or narrower, the header's project shows only its icon. Wide enough that its
/// name, at its longest, fits beside the title's least and the ⋯ button.
const PROJECT_ICON_WIDTH: Pixels = px(400.);
/// The least the header leaves the title. The project's name never shrinks, so this is what
/// holds while a long title truncates.
pub(crate) const MIN_HEADER_TITLE_WIDTH: Pixels = px(120.);
/// The least in the narrowest window, where the window's own things take half of the header.
const MIN_CROWDED_TITLE_WIDTH: Pixels = px(48.);
/// Less room than this, and the title gives way to the header's buttons.
const CROWDED_TITLE_WIDTH: Pixels = px(280.);
/// How wide a header's crumb of another thread is ([`render_thread_crumb`]).
pub(crate) const MIN_THREAD_CRUMB_WIDTH: Pixels = px(48.);
pub(crate) const MAX_THREAD_CRUMB_WIDTH: Pixels = px(240.);

impl AgentView {
    /// t3code's breadcrumb: the project, where a click starts a new thread, then the title,
    /// which opens the thread's menu (a double-click renames it in place). The branch and the
    /// thread's buttons follow.
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let room = self.view_width - TopRow::get(cx).left;
        let home = self.render_home(fits_project_name(room), cx);
        let terminal = self.terminal_in_place();
        // A subthread or subchat shows where it is, as t3code's breadcrumb: its parent, which
        // a click goes back to, then its own title. A terminal in the thread's place does too.
        let title = if let Some(place) = terminal {
            self.render_terminal_crumbs(place, cx)
        } else if let Some(parent) = self.parent(cx) {
            self.render_lineage_crumbs(parent, cx)
        } else {
            self.render_title(cx)
        };
        // Narrow, the branch, the artifacts, the changes and Terminal are in ⋯.
        let is_compact = room > px(0.) && room < COMPACT_HEADER_WIDTH;
        thread_header(h_flex(), "thread-header", cx)
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            // The top row's color, as the sidebar and the panel beside it are, so the frame
            // around the conversation is one color (the user's ask of December 10, 2026).
            .bg(cx.theme().colors().title_bar_background)
            .children(home)
            // From the title's own width; the project's name gives way only once it's at its
            // least.
            .child(
                h_flex()
                    .debug_selector(|| "thread-header-title-slot".into())
                    .flex_auto()
                    .min_w(min_title_width(room))
                    .child(title),
            )
            .map(|toolbar| match terminal {
                Some(place) => toolbar
                    .child(self.render_terminal_menu(place.number, cx))
                    .child(self.render_toolbar_buttons(false, cx)),
                None => toolbar
                    .children(self.render_fork_source_pill(cx))
                    .when(!is_compact, |toolbar| {
                        toolbar.children(self.render_artifacts_pill(cx))
                    })
                    .child(self.render_toolbar_buttons(is_compact, cx)),
            })
            .children(render_panel_icon(cx))
    }

    /// Where the thread is, before its title: a click on its project starts a thread there.
    pub(super) fn render_home(
        &self,
        shows_name: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = cx.weak_entity();
        render_home_crumb(
            &self.store,
            self.thread_id,
            shows_name,
            move |project, _, cx| {
                view.update(cx, |_, cx| {
                    cx.emit(AgentViewEvent::NewThreadInProject(project))
                })
                .ok();
            },
            cx,
        )
    }

    /// What the header has beside the title, at the end of the tabs while the thread is one of
    /// them (`design/december-26`, topic 3 A).
    pub(crate) fn render_tab_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_compact = self.is_header_compact();
        h_flex()
            .debug_selector(|| "own-tab-tools".into())
            .flex_none()
            .gap_1()
            .children(self.render_fork_source_pill(cx))
            .when(!is_compact, |tools| {
                tools.children(self.render_artifacts_pill(cx))
            })
            .child(self.render_toolbar_buttons(is_compact, cx))
            .into_any_element()
    }

    /// A subthread's parent, whose header it opens under, as Zed's subagents do, and its
    /// machine's client: the parent may be on another machine.
    pub(super) fn header_parent(&self, cx: &App) -> Option<(Entity<ServerClient>, ThreadId)> {
        let parent = self.parent(cx)?;
        if parent.machine == self.client.read(cx).machine() {
            return Some((self.client.clone(), parent.thread));
        }
        let client = Machines::global(cx).read(cx).client(parent.machine, cx)?;
        Some((client, parent.thread))
    }

    pub(super) fn header_title(&self, cx: &App) -> SharedString {
        if self.is_chat(cx) && self.title.as_ref() == projects::NEW_THREAD_TITLE {
            "New chat".into()
        } else {
            self.title.clone()
        }
    }

    pub(super) fn parent_title(&self, cx: &App) -> SharedString {
        self.header_parent(cx)
            .and_then(|(client, parent)| {
                let title = client
                    .read(cx)
                    .projects()
                    .read(cx)
                    .thread(parent)?
                    .title
                    .clone();
                Some(SharedString::from(title))
            })
            .unwrap_or_default()
    }

    /// The title in the header or in a tab's breadcrumb line: the field while it's renamed, or
    /// else the trigger of the thread's menu.
    pub(super) fn render_title(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.renaming {
            self.render_rename_input(cx)
        } else {
            self.render_title_menu(cx)
        }
    }

    /// The title as the trigger of the thread's menu ([`Self::title_items`]).
    fn render_title_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let title = self.header_title(cx);
        let items = Rc::new(self.title_items(cx.weak_entity(), cx));
        PopoverMenu::new("thread-title-menu")
            .with_handle(self.title_menu.clone())
            // As wide as the header leaves it, so a long title truncates rather than running
            // over the branch and buttons.
            .full_width(true)
            .menu(move |window, cx| {
                let items = items.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, cx| {
                    items(menu, cx)
                }))
            })
            .trigger(TitleButton::new(title, move |window, cx| {
                view.update(cx, |view, cx| {
                    // The double-click's first click opened the menu. Only here: Rename in the
                    // menu runs while the menu is being updated, and it closes by itself.
                    view.title_menu.hide(cx);
                    view.start_rename(window, cx)
                })
                .log_err();
            }))
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)))
            .into_any_element()
    }

    /// Adds the thread's menu to its own tab's, where its title is. A subthread or subchat has
    /// it on its name, in the breadcrumb line under the tabs.
    pub(crate) fn add_title_items(
        view: &Entity<Self>,
        menu: ContextMenu,
        cx: &mut App,
    ) -> ContextMenu {
        let this = view.read(cx);
        if this.parent(cx).is_some() {
            return menu;
        }
        let items = this.title_items(view.downgrade(), cx);
        items(menu, cx).separator()
    }

    /// The thread's menu, on its title in the header or a tab's breadcrumb line, and on its own
    /// tab: Pin, Rename, Regenerate Title, Zed's Reload Agent, Archive and Delete. A Workspaces
    /// thread isn't archived. A subthread and a subchat aren't pinned or archived, and a
    /// subthread goes with its parent.
    fn title_items(
        &self,
        view: WeakEntity<Self>,
        cx: &App,
    ) -> impl Fn(ContextMenu, &mut App) -> ContextMenu + 'static {
        let has_parent = self.parent(cx).is_some();
        let (client, thread_id) = (self.client.clone(), self.thread_id);
        let store = self.store.clone();
        let is_archived = self.is_archived;
        let can_archive = self.can_archive(cx);
        let can_delete = self.can_delete(cx);
        // A draft has no conversation to title from.
        let is_draft = self.is_draft(cx);
        // One that takes no messages has no agent of its own here.
        let reloading = (!is_archived
            && self.takes_messages(cx)
            && self.thread.read(cx).status() != &ConnectionStatus::Connecting)
            .then(|| self.thread.clone());
        let title = self.header_title(cx);
        let move_key = crate::machines::ThreadKey {
            machine: client.read(cx).machine(),
            thread: thread_id,
        };
        move |menu, cx| {
            // Drafts, Workspaces threads and agents' subthreads aren't pinned.
            let is_pinned = store
                .read(cx)
                .thread(thread_id)
                .filter(|thread| thread.can_pin() && !has_parent)
                .map(Thread::is_pinned);
            let is_offline = client.read(cx).shows_offline();
            let first = FirstEntries {
                is_pinned,
                toggle_pinned: Rc::new({
                    let store = store.clone();
                    move |_, cx| {
                        pin_or_unpin_thread(&store, thread_id, is_pinned.unwrap_or_default(), cx)
                    }
                }),
                rename: Rc::new({
                    let view = view.clone();
                    move |window, cx| {
                        view.update(cx, |view, cx| view.start_rename(window, cx))
                            .log_err();
                    }
                }),
                conversation: (!is_draft).then(|| (client.clone(), thread_id, title.clone())),
                is_offline,
            };
            let menu = with_first_entries(menu, first, cx)
                .when_some(reloading.clone().filter(|_| !is_draft), |menu, thread| {
                    menu.item(change_entry(
                        "Reload Agent",
                        IconName::RotateCw,
                        false,
                        move |_, cx| thread.update(cx, |thread, cx| thread.reload(cx)),
                    ))
                })
                .when_some(
                    crate::machines::Machines::try_global(cx)
                        .and_then(|machines| machines.read(cx).offers_move(move_key, cx)),
                    |menu, can_move| {
                        let view = view.clone();
                        menu.item(move_entry(can_move, move |_, cx| {
                            view.update(cx, |_, cx| {
                                cx.emit(AgentViewEvent::MoveToMachine { to: None })
                            })
                            .log_err();
                        }))
                    },
                )
                .when(can_archive, |menu| {
                    let store = store.clone();
                    menu.item(archive_entry(is_archived, is_offline, move |_, cx| {
                        archive_or_unarchive_thread(&store, thread_id, is_archived, cx)
                    }))
                });
            if !can_delete {
                return menu;
            }
            let (store, title) = (store.clone(), title.clone());
            with_delete_entry(menu, is_offline, move |window, cx| {
                confirm_delete_thread(&store, thread_id, &title, window, cx)
            })
        }
    }

    /// Workspaces threads aren't archived, nor is a thread that belongs to another.
    pub(super) fn can_archive(&self, cx: &App) -> bool {
        let thread = self.store.read(cx).thread(self.thread_id);
        self.parent(cx).is_none()
            && !self.is_subthread(cx)
            && thread.is_some_and(|thread| !thread.in_workspaces())
    }

    /// A subthread goes with its parent.
    pub(super) fn can_delete(&self, cx: &App) -> bool {
        !self.is_subthread(cx)
    }

    pub(super) fn render_rename_input(&self, cx: &mut Context<Self>) -> AnyElement {
        render_rename_field(
            &self.rename_input,
            self.is_phone(),
            cx.listener(|this, _: &menu::Confirm, window, cx| this.end_rename(window, cx)),
            cx.listener(|this, _: &menu::Cancel, window, cx| this.cancel_rename(window, cx)),
            cx,
        )
    }

    /// The branch the thread works on, the icon of its worktree or pasture (a branch's in the
    /// project's own folder), and its folder.
    pub(super) fn thread_branch(&self, cx: &App) -> Option<(SharedString, IconName, PathBuf)> {
        let store = self.store.read(cx);
        let folder = store.thread_folder(self.thread_id)?;
        let workspace = store.thread_workspace(self.thread_id).cloned();
        let branch = store
            .git_head(&folder)
            .map(|head| head.branch.clone())
            .or_else(|| workspace.as_ref()?.branch.clone())?;
        let icon = workspace.as_ref().map_or(IconName::GitBranch, |workspace| {
            workspace_icon(workspace.kind)
        });
        Some((branch.into(), icon, folder))
    }

    pub(crate) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        if !store.update(cx, |store, cx| store.take_change(cx)) {
            return;
        }
        if self.is_phone() {
            window.request_virtual_keyboard();
        }
        // Cleared while the text is set, so that change doesn't count as a rename.
        self.renaming = false;
        let title = self.header_title(cx);
        self.rename_input.update(cx, |input, cx| {
            input.set_text(title, cx);
            input.select_all_text(cx);
        });
        self.renaming = true;
        self.rename_start = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .map(RenameStart::new);
        cx.emit(AgentViewEvent::Renaming);
        cx.notify();
        let view = cx.weak_entity();
        once_menu_has_closed(window, move |window, cx| {
            view.update(cx, |view, cx| view.focus_rename(window, cx))
                .log_err();
        });
    }

    fn focus_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.renaming {
            return;
        }
        let focus_handle = self.rename_input.focus_handle(cx);
        window.focus(&focus_handle, cx);
        // Clicking elsewhere ends it, as in the sidebar.
        self._rename_blur = Some(cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.renaming = false;
            this.rename_start = None;
            this._rename_blur = None;
            cx.notify();
        }));
    }

    /// Renames as you type, as the sidebar does; an empty title goes back to the automatic one.
    pub(super) fn apply_rename(&mut self, cx: &mut Context<Self>) {
        if !self.renaming {
            return;
        }
        let title = self.rename_input.read(cx).text().trim().to_string();
        if let Some(start) = &mut self.rename_start {
            start.rename(title, &self.store, self.thread_id, cx);
        }
    }

    pub(crate) fn is_renaming(&self) -> bool {
        self.renaming
    }

    /// Escape: the title goes back to what it was.
    pub(crate) fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(start) = self.rename_start.take() {
            start.restore(&self.store, self.thread_id, cx);
        }
        self.end_rename(window, cx);
    }

    /// Enter, or after Escape: the title is saved as typed, and typing goes back to the
    /// composer.
    fn end_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming = false;
        self.rename_start = None;
        self._rename_blur = None;
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }
}

/// The field a thread's title is renamed in, in its place in the header.
pub(crate) fn render_rename_field(
    input: &Entity<TextInput>,
    is_phone: bool,
    on_confirm: impl Fn(&menu::Confirm, &mut Window, &mut App) + 'static,
    on_cancel: impl Fn(&menu::Cancel, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    div()
        .debug_selector(|| "header-rename".into())
        // Selecting in it doesn't move the window.
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex_1()
        .min_w_0()
        .max_w(px(480.))
        .key_context(RENAME_KEY_CONTEXT)
        .on_action(on_confirm)
        .on_action(on_cancel)
        .px_1()
        .rounded_sm()
        .border_1()
        .border_color(cx.theme().colors().border_focused)
        .when(is_phone, |this| this.text_size(rems_from_px(16_f32)))
        .when(!is_phone, |this| this.text_ui_sm(cx))
        .child(input.clone())
        .into_any_element()
}

/// Runs `then` when what was chosen in a menu can take the focus: the menu takes it two frames
/// after it opens, and gives it back as it closes.
pub(crate) fn once_menu_has_closed(
    window: &mut Window,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, _| window.on_next_frame(then));
    });
}

/// The thread's title in its header, the trigger of the thread's menu. A double-click renames
/// it instead: its second click closes the menu the first opened, then lands here.
#[derive(IntoElement)]
pub(crate) struct TitleButton {
    title: SharedString,
    icon: Option<IconName>,
    tooltip: Option<SharedString>,
    is_open: bool,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    on_double_click: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl TitleButton {
    pub(crate) fn new(
        title: SharedString,
        on_double_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            title,
            icon: None,
            tooltip: None,
            is_open: false,
            on_click: None,
            on_double_click: Rc::new(on_double_click),
        }
    }

    /// Before the title.
    pub(crate) fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(crate) fn tooltip(mut self, tooltip: Option<SharedString>) -> Self {
        self.tooltip = tooltip;
        self
    }
}

impl Clickable for TitleButton {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    fn cursor_style(self, _: gpui::CursorStyle) -> Self {
        self
    }
}

impl Toggleable for TitleButton {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.is_open = selected;
        self
    }
}

impl RenderOnce for TitleButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let hover = colors.ghost_element_hover;
        let on_click = self.on_click;
        let on_double_click = self.on_double_click;
        let chip = h_flex()
            .id("thread-header-title")
            .debug_selector(|| "thread-header-title".into())
            .min_w_0()
            .gap_1()
            .px_1()
            .py_0p5()
            .rounded_sm()
            .cursor_pointer()
            // A press leaves the keys where they are, for when the menu closes.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when(self.is_open, |this| this.bg(colors.ghost_element_selected))
            .hover(move |style| style.bg(hover))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .children(self.icon.map(|icon| {
                        div()
                            .flex_none()
                            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                    }))
                    .child(
                        div()
                            .debug_selector(|| "thread-header-title-label".into())
                            .min_w_0()
                            .child(Label::new(self.title).size(LabelSize::Small).truncate()),
                    ),
            )
            .child(
                div().flex_none().child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
            )
            .when_some(self.tooltip.filter(|_| !self.is_open), |this, tooltip| {
                this.tooltip(Tooltip::text(tooltip))
            })
            .on_click(move |event, window, cx| {
                if event.click_count() >= 2 {
                    on_double_click(window, cx);
                } else if let Some(on_click) = &on_click {
                    on_click(event, window, cx);
                }
            });
        // The row takes the header's room; the chip fits its title, shrinking with it.
        h_flex().w_full().min_w_0().child(chip)
    }
}

/// Asks first, as the sidebar does.
pub(crate) fn confirm_delete_thread(
    store: &Entity<ProjectStore>,
    thread_id: ThreadId,
    title: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let detail = crate::sidebar::delete_thread_detail(store.read(cx), thread_id, cx);
    let answer = window.prompt(
        PromptLevel::Warning,
        &format!("Delete “{title}”?"),
        Some(&detail),
        &["Delete", "Cancel"],
        cx,
    );
    let store = store.clone();
    cx.spawn(async move |cx| {
        if answer.await == Ok(0) {
            store.update(cx, |store, cx| store.delete_thread(thread_id, cx));
        }
    })
    .detach();
}

/// Pins or unpins the thread, as the title menu's Pin row does (the phone's thread menu
/// sheet calls it too).
pub(super) fn pin_or_unpin_thread(
    store: &Entity<ProjectStore>,
    thread_id: ThreadId,
    is_pinned: bool,
    cx: &mut App,
) {
    if is_pinned {
        store.update(cx, |store, cx| store.unpin_thread(thread_id, cx));
    } else {
        let key = ThreadKey {
            machine: store.read(cx).machine(),
            thread: thread_id,
        };
        Machines::pin_thread(&Machines::global(cx), key, cx);
    }
}

/// Archives or unarchives the thread, as the title menu's Archive row does.
pub(super) fn archive_or_unarchive_thread(
    store: &Entity<ProjectStore>,
    thread_id: ThreadId,
    is_archived: bool,
    cx: &mut App,
) {
    store.update(cx, |store, cx| {
        if is_archived {
            store.unarchive_thread(thread_id, cx)
        } else {
            store.archive_thread(thread_id, cx)
        }
    })
}

/// Whether a header this wide, zero until it's known, has room for its project's name.
pub(crate) fn fits_project_name(width: Pixels) -> bool {
    width <= px(0.) || width > PROJECT_ICON_WIDTH
}

/// The least a header with this much room, zero until it's known, leaves its title.
pub(crate) fn min_title_width(room: Pixels) -> Pixels {
    if room > px(0.) && room < CROWDED_TITLE_WIDTH {
        MIN_CROWDED_TITLE_WIDTH
    } else {
        MIN_HEADER_TITLE_WIDTH
    }
}

/// The project a thread's header starts with. A terminal's is where its shell is now, as the
/// sidebar has it.
pub(crate) fn home_project<'a>(store: &'a ProjectStore, thread: &Thread) -> Option<&'a Project> {
    if thread.terminal.is_none() {
        return store.project(thread.project_id);
    }
    match store.terminal_folder(thread.id) {
        Some(folder) => project_at(store.projects(), &folder.path),
        None => store.project(store.thread_project(thread.id)?),
    }
}

/// Where a thread is, before its title and the "/": its project, where a click starts a new
/// thread; Chat, where one starts another chat; or the folder of a thread with no project. Also
/// before the thread in the header of what's open in its place. The project shows only its icon
/// without `shows_name`.
pub(crate) fn render_home_crumb(
    store: &Entity<ProjectStore>,
    thread_id: ThreadId,
    shows_name: bool,
    new_thread: impl Fn(ProjectId, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<AnyElement> {
    let store = store.read(cx);
    let thread = store.thread(thread_id);
    let crumb = if thread.is_some_and(Thread::is_chat) {
        render_crumb(
            "thread-header-chat",
            Icon::new(IconName::Chat)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element(),
            Some("Chat".into()),
            cx,
        )
        .tooltip(|_, cx| Tooltip::for_action("New Chat", &NewChat, cx))
        .on_click(move |_, window, cx| new_thread(ProjectId::CHATS, window, cx))
    } else if let Some(project) = thread.and_then(|thread| home_project(store, thread)) {
        let machine = store.machine();
        let name = Machines::global(cx)
            .read(cx)
            .project_label(machine, project, cx);
        let project_id = project.id;
        render_crumb(
            "thread-header-project",
            render_project_icon(machine, project, px(14.), cx).into_any_element(),
            shows_name.then(|| name.clone()),
            cx,
        )
        .tooltip(Tooltip::text(format!("New Thread in {name}")))
        .on_click(move |_, window, cx| new_thread(project_id, window, cx))
    } else {
        // A Workspaces thread has no project, nor may a terminal: its folder stands in.
        return store
            .terminal_folder(thread_id)
            .map(|folder| folder.path.clone())
            .or_else(|| store.thread_folder(thread_id))
            .map(render_folder_crumb);
    };
    Some(
        h_flex()
            .flex_none()
            .gap_1()
            .child(crumb)
            .child(render_crumb_slash())
            .into_any_element(),
    )
}

/// Its name never shrinks, only the title truncates (a name over its cap still does); very
/// narrow it shows only its icon.
fn render_crumb(
    id: &'static str,
    icon: AnyElement,
    name: Option<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let hover = cx.theme().colors().ghost_element_hover;
    h_flex()
        .id(id)
        .debug_selector(move || id.into())
        .min_w_0()
        .gap_1p5()
        .px_1()
        .py_0p5()
        .rounded_sm()
        .cursor_pointer()
        .map(holds_press)
        .hover(move |style| style.bg(hover))
        .child(div().flex_none().child(icon))
        .children(name.map(|name| {
            div()
                .debug_selector(move || format!("{id}-name"))
                .min_w_0()
                .max_w(px(160.))
                .child(
                    Label::new(name)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
        }))
}

/// Between a header's crumbs.
pub(crate) fn render_crumb_slash() -> impl IntoElement {
    div()
        .debug_selector(|| "thread-header-crumb-slash".into())
        .child(Label::new("/").size(LabelSize::Small).color(Color::Muted))
}

/// The thread a header's crumb goes back to: a subthread's parent, or the one that what's open
/// in its place covers. The caller says how wide it is and what a click does.
pub(crate) fn render_thread_crumb(
    id: &'static str,
    lead: Option<Icon>,
    title: SharedString,
    cx: &App,
) -> Stateful<Div> {
    let hover = cx.theme().colors().ghost_element_hover;
    h_flex()
        .id(id)
        .debug_selector(move || id.into())
        .gap_1()
        .px_1()
        .py_0p5()
        .rounded_sm()
        .cursor_pointer()
        .map(holds_press)
        .hover(move |style| style.bg(hover))
        .children(lead)
        .child(
            div()
                .debug_selector(move || format!("{id}-label"))
                .min_w_0()
                .child(
                    Label::new(title)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
        )
}
