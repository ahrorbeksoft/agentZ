//! The thread's header: its toolbar, crumbs to the chat, project and parent, the title
//! menu, and renaming the thread in place.

use std::path::PathBuf;
use std::rc::Rc;

use agentz_protocol::thread::ConnectionStatus;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, Focusable, MouseButton, Pixels, PromptLevel,
    Stateful, WeakEntity, Window,
};
use projects::{ProjectId, Thread, ThreadId};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*, rems_from_px};
use util::ResultExt as _;

use crate::NewChat;
use crate::machines::{Machines, ThreadKey};
use crate::project_info::{render_project_icon, workspace_icon};
use crate::project_store::{ProjectStore, RenameStart};
use crate::server_client::ServerClient;

use super::checkout_pickers::render_folder_crumb;
use super::{AgentView, AgentViewEvent, RENAME_KEY_CONTEXT, TOOLBAR_HEIGHT};

/// This narrow or narrower, the header's project shows only its icon. Wide enough that its
/// name, at its longest, fits beside the title's least and the ⋯ button.
const PROJECT_ICON_WIDTH: Pixels = px(400.);
/// The least the header leaves the title. The project's name never shrinks, so this is what
/// holds while a long title truncates.
pub(super) const MIN_HEADER_TITLE_WIDTH: Pixels = px(120.);
/// How wide a header's crumb of another thread is ([`render_thread_crumb`]).
pub(crate) const MIN_THREAD_CRUMB_WIDTH: Pixels = px(48.);
pub(crate) const MAX_THREAD_CRUMB_WIDTH: Pixels = px(240.);

impl AgentView {
    /// t3code's breadcrumb: the project, where a click starts a new thread, then the title,
    /// which opens the thread's menu (a double-click renames it in place). The branch and the
    /// thread's buttons follow.
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let home = render_home_crumb(
            &self.store,
            self.thread_id,
            self.view_width,
            move |project, _, cx| {
                view.update(cx, |_, cx| {
                    cx.emit(AgentViewEvent::NewThreadInProject(project))
                })
                .ok();
            },
            cx,
        );
        let terminal = self.terminal_in_place();
        // A subthread or subchat shows where it is, as t3code's breadcrumb: its parent, which
        // a click goes back to, then its own title. A terminal in the thread's place does too.
        let title = if let Some(place) = terminal {
            self.render_terminal_crumbs(place, cx)
        } else if let Some(parent) = self.parent(cx) {
            self.render_lineage_crumbs(parent, cx)
        } else if self.renaming {
            self.render_rename_input(cx)
        } else {
            self.render_title_menu(cx)
        };
        // Narrow, the branch, the artifacts, the changes and Terminal are in ⋯.
        let is_compact = self.is_header_compact();
        h_flex()
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            // The top bar's color, as the sidebar and the panel beside it are, so the frame
            // around the conversation is one color (the user's ask of December 10, 2026).
            .bg(cx.theme().colors().title_bar_background)
            .children(home)
            // From the title's own width; the project's name gives way only once it's at its
            // least.
            .child(
                h_flex()
                    .debug_selector(|| "thread-header-title-slot".into())
                    .flex_auto()
                    .min_w(MIN_HEADER_TITLE_WIDTH)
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

    /// The thread the header shows, and its machine's client: a subthread's parent, or else
    /// the thread itself.
    pub(super) fn header_thread(&self, cx: &App) -> (Entity<ServerClient>, ThreadId) {
        self.header_parent(cx)
            .unwrap_or_else(|| (self.client.clone(), self.thread_id))
    }

    pub(super) fn header_title(&self, cx: &App) -> SharedString {
        match self.header_parent(cx) {
            Some(_) => self.parent_title(cx),
            None if self.is_chat(cx) && self.title.as_ref() == projects::NEW_THREAD_TITLE => {
                "New chat".into()
            }
            None => self.title.clone(),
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
                view.update(cx, |view, cx| view.start_rename(window, cx))
                    .log_err();
            }))
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)))
            .into_any_element()
    }

    /// Adds the thread's menu to its own tab's, where its title is. A subthread's header has
    /// none either.
    pub(crate) fn add_title_items(
        view: &Entity<Self>,
        menu: ContextMenu,
        cx: &mut App,
    ) -> ContextMenu {
        let this = view.read(cx);
        if this.header_parent(cx).is_some() {
            return menu;
        }
        let items = this.title_items(view.downgrade(), cx);
        items(menu, cx).separator()
    }

    /// The thread's menu, on its title in the header and on its own tab: Pin, Rename,
    /// Regenerate Title, Zed's Reload Agent, Archive and Delete. A Workspaces thread isn't
    /// archived. In a subthread, they're its parent's.
    fn title_items(
        &self,
        view: WeakEntity<Self>,
        cx: &App,
    ) -> impl Fn(ContextMenu, &mut App) -> ContextMenu + 'static {
        let is_subthread = self.header_parent(cx).is_some();
        let (client, thread_id) = self.header_thread(cx);
        let store = client.read(cx).projects().clone();
        let is_archived = if is_subthread {
            store
                .read(cx)
                .thread(thread_id)
                .is_some_and(|thread| thread.archived_at.is_some())
        } else {
            self.is_archived
        };
        // Workspaces threads aren't archived.
        let can_archive = store
            .read(cx)
            .thread(thread_id)
            .is_some_and(|thread| !thread.in_workspaces());
        // A draft has no conversation to title from.
        let is_draft = self.is_draft(cx);
        let reloading = (!is_subthread
            && !is_archived
            && self.thread.read(cx).status() != &ConnectionStatus::Connecting)
            .then(|| self.thread.clone());
        let title = self.header_title(cx);
        move |menu, cx| {
            // Drafts, Workspaces threads and agents' subthreads aren't pinned.
            let is_pinned = store
                .read(cx)
                .thread(thread_id)
                .filter(|thread| thread.can_pin())
                .map(Thread::is_pinned);
            let rename = {
                let view = view.clone();
                move |window: &mut Window, cx: &mut App| {
                    view.update(cx, |view, cx| view.start_rename(window, cx))
                        .log_err();
                }
            };
            let toggle_pinned = {
                let store = store.clone();
                move |is_pinned: bool| {
                    let store = store.clone();
                    move |_: &mut Window, cx: &mut App| {
                        pin_or_unpin_thread(&store, thread_id, is_pinned, cx)
                    }
                }
            };
            let archive = {
                let store = store.clone();
                move |_: &mut Window, cx: &mut App| {
                    archive_or_unarchive_thread(&store, thread_id, is_archived, cx)
                }
            };
            let delete = {
                let store = store.clone();
                let title = title.clone();
                move |window: &mut Window, cx: &mut App| {
                    confirm_delete_thread(&store, thread_id, &title, window, cx)
                }
            };
            let mut menu = menu
                .when_some(is_pinned, |menu, is_pinned| {
                    menu.item(
                        ContextMenuEntry::new(if is_pinned { "Unpin" } else { "Pin" })
                            .icon(if is_pinned {
                                IconName::Unpin
                            } else {
                                IconName::Pin
                            })
                            .icon_color(Color::Muted)
                            .handler(toggle_pinned(is_pinned)),
                    )
                })
                .item(
                    ContextMenuEntry::new("Rename")
                        .icon(IconName::Pencil)
                        .icon_color(Color::Muted)
                        .handler(rename),
                );
            if !is_draft {
                menu = crate::sidebar::with_regenerate_title(menu, &client, thread_id, cx);
                menu = crate::thread_markdown::with_markdown_items(
                    menu,
                    &client,
                    thread_id,
                    title.clone(),
                );
                menu = menu.when_some(reloading.clone(), |menu, thread| {
                    menu.item(
                        ContextMenuEntry::new("Reload Agent")
                            .icon(IconName::RotateCw)
                            .icon_color(Color::Muted)
                            .handler(move |_, cx| {
                                thread.update(cx, |thread, cx| thread.reload(cx))
                            }),
                    )
                });
            }
            menu.separator()
                .when(can_archive, |menu| {
                    menu.item(
                        ContextMenuEntry::new(if is_archived { "Unarchive" } else { "Archive" })
                            .icon(if is_archived {
                                IconName::Undo
                            } else {
                                IconName::Archive
                            })
                            .icon_color(Color::Muted)
                            .handler(archive),
                    )
                })
                .item(
                    ContextMenuEntry::new("Delete…")
                        .icon(IconName::Trash)
                        .icon_color(Color::Muted)
                        .handler(delete),
                )
        }
    }

    pub(super) fn render_rename_input(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        div()
            .debug_selector(|| "header-rename".into())
            .flex_1()
            .min_w_0()
            .max_w(px(480.))
            .key_context(RENAME_KEY_CONTEXT)
            .on_action(
                cx.listener(|this, _: &menu::Confirm, window, cx| this.end_rename(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &menu::Cancel, window, cx| this.cancel_rename(window, cx)),
            )
            .px_1()
            .rounded_sm()
            .border_1()
            .border_color(colors.border_focused)
            .when(self.is_phone(), |this| this.text_size(rems_from_px(16_f32)))
            .when(!self.is_phone(), |this| this.text_ui_sm(cx))
            .child(self.rename_input.clone())
            .into_any_element()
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
        // The double-click's first click opened the menu.
        self.title_menu.hide(cx);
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
        let (client, thread_id) = self.header_thread(cx);
        self.rename_start = client
            .read(cx)
            .projects()
            .read(cx)
            .thread(thread_id)
            .map(RenameStart::new);
        cx.emit(AgentViewEvent::Renaming);
        cx.notify();
        // A menu takes focus two frames after it opens, and gives it back as it closes: the
        // field takes it after both.
        let view = cx.weak_entity();
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |window, cx| {
                    view.update(cx, |view, cx| view.focus_rename(window, cx))
                        .log_err();
                });
            });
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
        let (client, thread_id) = self.header_thread(cx);
        let store = client.read(cx).projects().clone();
        let is_unchanged = store
            .read(cx)
            .thread(thread_id)
            .is_none_or(|thread| thread.title == title);
        if !is_unchanged {
            if let Some(start) = &mut self.rename_start {
                start.note_renamed();
            }
            store.update(cx, |store, cx| store.set_custom_title(thread_id, title, cx));
        }
    }

    /// Escape: the title goes back to what it was.
    fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(start) = self.rename_start.take() {
            let (client, thread_id) = self.header_thread(cx);
            let store = client.read(cx).projects().clone();
            start.restore(&store, thread_id, cx);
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

/// The thread's title in its header, the trigger of the thread's menu. A double-click renames
/// it instead: its second click closes the menu the first opened, then lands here.
#[derive(IntoElement)]
struct TitleButton {
    title: SharedString,
    is_open: bool,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    on_double_click: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl TitleButton {
    fn new(title: SharedString, on_double_click: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self {
            title,
            is_open: false,
            on_click: None,
            on_double_click: Rc::new(on_double_click),
        }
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
            .child(Label::new(self.title).size(LabelSize::Small).truncate())
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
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

/// Where a thread is, before its title and the "/": its project, where a click starts a new
/// thread; Chat, where one starts another chat; or the folder of a thread with no project. Also
/// before the thread in the header of what's open in its place. The header is
/// `width` wide, zero until it's known.
pub(crate) fn render_home_crumb(
    store: &Entity<ProjectStore>,
    thread_id: ThreadId,
    width: Pixels,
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
    } else if let Some(project) = thread.and_then(|thread| store.project(thread.project_id)) {
        let machine = store.machine();
        let name = Machines::global(cx)
            .read(cx)
            .project_label(machine, project, cx);
        let project_id = project.id;
        render_crumb(
            "thread-header-project",
            render_project_icon(machine, project, px(14.), cx).into_any_element(),
            (width <= px(0.) || width > PROJECT_ICON_WIDTH).then(|| name.clone()),
            cx,
        )
        .tooltip(Tooltip::text(format!("New Thread in {name}")))
        .on_click(move |_, window, cx| new_thread(project_id, window, cx))
    } else {
        // A Workspaces thread has no project: its folder stands in.
        return store.thread_folder(thread_id).map(render_folder_crumb);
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
