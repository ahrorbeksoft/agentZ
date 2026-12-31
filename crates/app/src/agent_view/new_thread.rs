//! The new thread screen: its headline with the project menu, and the start chat link.

use gpui::{AnyElement, App, Context, Pixels, Window};
use ui::{ButtonLike, ContextMenu, ContextMenuEntry, PopoverMenu, ScrollAxes, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::machines::{MachineId, Machines, ProjectKey};
use crate::project_info::render_project_icon;
use crate::{AddProject, CloneRepository, NewChat};

use super::composer::ComposerStyle;
use super::{AgentView, with_scrollbar};

/// A project in the menu of a new thread's headline: where picking it moves the draft (`None`
/// while every machine it's on is offline), shown as the sidebar shows it.
#[derive(Clone)]
struct HeadlineProject {
    target: Option<ProjectKey>,
    icon_machine: MachineId,
    icon_project: projects::Project,
    name: SharedString,
    is_current: bool,
}

impl HeadlineProject {
    fn render(&self, cx: &App) -> AnyElement {
        let color = if self.target.is_some() {
            Color::Default
        } else {
            Color::Disabled
        };
        let name = self.name.clone();
        h_flex()
            .debug_selector(move || format!("headline-project-{name}"))
            .w_full()
            .min_w(px(200.))
            .gap_2()
            .child(render_project_icon(
                self.icon_machine,
                &self.icon_project,
                px(14.),
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(self.name.clone()).color(color).truncate()),
            )
            .child(div().flex_none().w(px(14.)).when(self.is_current, |slot| {
                slot.child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Accent),
                )
            }))
            .into_any_element()
    }
}

impl AgentView {
    /// The new thread screen (t3code's): a headline, the composer as a card, and under it
    /// where the thread works. Until the first message, the agent, checkout and machine can
    /// still change.
    pub(super) fn render_new_thread(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_compact = self.is_new_thread_compact();
        let headline = self.render_new_thread_headline(is_compact, cx);
        let screen = v_flex()
            .id("new-thread")
            .debug_selector(|| "new-thread".into())
            .flex_1()
            .min_h_0()
            .w_full()
            .items_center()
            .map(|this| if is_compact { this.p_2() } else { this.px_4() })
            .overflow_y_scroll()
            .child(
                v_flex()
                    .w_full()
                    .max_w(NEW_THREAD_WIDTH)
                    // Centered while it fits. Once it doesn't (a small pane), it starts at the
                    // top and scrolls, where centering would cut its top off.
                    .my_auto()
                    .map(|this| {
                        if is_compact {
                            this.gap_3()
                        } else {
                            this.gap_6()
                        }
                    })
                    .child(headline)
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                self.render_message_editor(
                                    ComposerStyle::NewThread,
                                    self.render_account_notice(cx)
                                        .into_iter()
                                        .chain(self.render_no_images_notice(cx))
                                        .collect(),
                                    window,
                                    cx,
                                ),
                            )
                            // Where a thread has its panel, the strip's pickers are there
                            // (`design/thread-panel`, topic 4 A).
                            // A phone's panel is a sheet away, so its rows for where the thread
                            // will work are here too.
                            .children(
                                self.is_phone()
                                    .then(|| self.render_phone_place(window, cx))
                                    .flatten(),
                            )
                            .when(!self.has_own_panel(), |this| {
                                this.child(self.render_composer_strip(ComposerStyle::NewThread, cx))
                            }),
                    ),
            );
        with_scrollbar(
            screen,
            v_flex().flex_1().min_h_0().w_full(),
            "new-thread".into(),
            ScrollAxes::Vertical,
            window,
            cx,
        )
        .into_any_element()
    }

    /// The new thread's headline. A project's draft names its project, as t3code's
    /// `DraftHeroHeadline` does: the name opens a menu that moves the draft to a chat or
    /// another project, and "or start a chat" sits under it. A chat asks what to talk about.
    fn render_new_thread_headline(&self, is_compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let headline = v_flex()
            .debug_selector(|| "new-thread-headline".into())
            .items_center()
            .gap_1()
            .text_center()
            .map(|this| {
                if is_compact {
                    this.text_base()
                } else {
                    this.text_2xl()
                }
            })
            .text_color(cx.theme().colors().text);
        // A fork stays in its source's project, so the headline names none to change.
        if self.is_fresh_fork(cx) {
            return headline.child("What should we work on?").into_any_element();
        }
        if self.is_chat(cx) {
            return headline
                .child("What do you want to talk about?")
                .into_any_element();
        }
        let project = {
            let store = self.store.read(cx);
            store
                .thread(self.thread_id)
                .filter(|thread| !thread.in_workspaces() && !self.is_panel_tab)
                .and_then(|thread| store.project(thread.project_id))
                .cloned()
        };
        let Some(project) = project else {
            return headline.child("What should we work on?").into_any_element();
        };
        let offers_chat = Machines::chats_enabled(cx);
        headline
            .child(
                h_flex()
                    .justify_center()
                    .flex_wrap()
                    .child("What should we build in")
                    .child(
                        div()
                            .debug_selector(|| "new-thread-project".into())
                            // With the trigger's own padding, about a space.
                            .ml_1()
                            .child(self.render_headline_project_menu(&project, offers_chat, cx)),
                    )
                    .child(
                        // The project trigger brings the padding a button keeps at its right.
                        div().ml(-DynamicSpacing::Base04.rems(cx)).child("?"),
                    ),
            )
            .when(offers_chat, |headline| {
                headline.child(self.render_start_chat_link(cx))
            })
            .into_any_element()
    }

    /// The headline's project, opening Chat, the projects shown and Add Project….
    fn render_headline_project_menu(
        &self,
        project: &projects::Project,
        offers_chat: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machines = Machines::global(cx).read(cx);
        let machine = self.store.read(cx).machine();
        let name = machines.project_label(machine, project, cx);
        let current_group = machines
            .group_of(machine, project.id, cx)
            .map(|group| group.key);
        // A project on the draft's machine stays there, on its account.
        let rows: Vec<HeadlineProject> = machines
            .visible_groups(cx)
            .into_iter()
            .filter_map(|group| {
                let (icon_machine, icon_project) = group.primary()?;
                let target = group
                    .members
                    .iter()
                    .find(|(member_machine, _)| *member_machine == machine)
                    .map(|(_, member)| ProjectKey {
                        machine,
                        project: member.id,
                    })
                    .filter(|_| machines.is_online(machine, cx))
                    .or_else(|| machines.new_thread_member(&group, cx));
                Some(HeadlineProject {
                    target,
                    icon_machine,
                    icon_project: icon_project.clone(),
                    name: group.name(),
                    is_current: current_group.as_ref() == Some(&group.key),
                })
            })
            .collect();
        let muted = cx.theme().colors().text_muted;
        let trigger = ButtonLike::new("new-thread-project-trigger")
            .style(ButtonStyle::Subtle)
            .height(px(36.).into())
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .max_w(px(320.))
                            .truncate()
                            .border_b_1()
                            .border_dashed()
                            .border_color(muted)
                            .child(name.clone()),
                    )
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
            );
        let view = cx.weak_entity();
        PopoverMenu::new("new-thread-project")
            .menu(move |window, cx| {
                let view = view.clone();
                let rows = rows.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    if offers_chat {
                        let view = view.clone();
                        menu = menu
                            .item(
                                ContextMenuEntry::new("Chat")
                                    .icon(IconName::Chat)
                                    .icon_color(Color::Muted)
                                    .handler(move |_, cx| {
                                        view.update(cx, |view, cx| {
                                            view.change_new_thread_to_chat(cx)
                                        })
                                        .log_err();
                                    }),
                            )
                            .separator();
                    }
                    for row in &rows {
                        let view = view.clone();
                        let target = row.target;
                        let is_current = row.is_current;
                        let row = row.clone();
                        menu = menu
                            .custom_entry(
                                move |_, cx| row.render(cx),
                                move |_, cx| {
                                    if let Some(target) = target {
                                        view.update(cx, |view, cx| {
                                            view.change_new_thread_project(target, cx)
                                        })
                                        .log_err();
                                    }
                                },
                            )
                            .selectable(target.is_some())
                            .toggled(is_current);
                    }
                    if !rows.is_empty() {
                        menu = menu.separator();
                    }
                    menu.item(
                        ContextMenuEntry::new("Add Project…")
                            .icon(IconName::FolderOpen)
                            .icon_color(Color::Muted)
                            .handler(|window, cx| window.dispatch_action(Box::new(AddProject), cx)),
                    )
                    .item(
                        ContextMenuEntry::new("Clone Repository…")
                            .icon(IconName::GitBranch)
                            .icon_color(Color::Muted)
                            .handler(|window, cx| {
                                window.dispatch_action(Box::new(CloneRepository), cx)
                            }),
                    )
                }))
            })
            .trigger_with_tooltip(trigger, Tooltip::text(name))
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)))
            .into_any_element()
    }

    /// Under a project draft's headline: the draft made again as a chat, keeping what's typed.
    fn render_start_chat_link(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let muted = colors.text_muted;
        h_flex()
            .justify_center()
            .child(
                div()
                    .id("new-thread-start-chat")
                    .debug_selector(|| "new-thread-start-chat".into())
                    .text_ui_sm(cx)
                    .text_color(colors.text_placeholder)
                    .border_b_1()
                    .border_dashed()
                    .border_color(colors.text_placeholder)
                    .cursor_pointer()
                    .hover(move |style| style.text_color(muted))
                    .child("or start a chat")
                    .tooltip(|_, cx| Tooltip::for_action("Start a Chat", &NewChat, cx))
                    .on_click(cx.listener(|this, _, _, cx| this.change_new_thread_to_chat(cx))),
            )
            .into_any_element()
    }
}

/// The new thread screen's column, narrower than a conversation, as in t3code.
const NEW_THREAD_WIDTH: Pixels = px(680.);
