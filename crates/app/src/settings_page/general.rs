//! Settings › General, Threads and Subthreads: what's about agentZ itself (combining projects,
//! the server, what's experimental) and the threads' own settings, each a row that every machine
//! gets.

use gpui::{AnyElement, App, Context, Window};
use projects::ThreadOrder;
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};
use util::ResultExt as _;

use super::defaults::reset_app_setting;
use super::rows::{
    ResetToDefault, StepperButton, render_row, render_row_with_reset, render_section,
    render_stepper,
};
use super::{MAX_SUBTHREAD_LIMIT, MIN_SUBTHREAD_LIMIT, SettingsPage};
use crate::app_settings::{AutoArchive, UsageWindow};
use crate::machines::{Machines, ProjectGroupingMode};
use crate::settings_page::rows::SettingsSelect as _;

impl SettingsPage {
    /// General keeps what's about agentZ itself: combining projects, the server and what's
    /// experimental.
    pub(super) fn render_general(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        vec![
            render_section("Projects", self.render_grouping_rows(window, cx), cx),
            render_section(
                "Server",
                vec![
                    render_row(
                        "Start at login",
                        "Starts the server when you log in, before agentZ opens, so scripts \
                         using agentz-server call can reach it.",
                        Switch::new("start-at-login", self.starts_at_login.into())
                            .on_click(cx.listener(|this, state, _, cx| {
                                let enabled = *state == ToggleState::Selected;
                                if crate::login_item::set_enabled(enabled).log_err().is_some() {
                                    this.starts_at_login = enabled;
                                    cx.notify();
                                }
                            }))
                            .into_any_element(),
                        cx,
                    ),
                    self.render_continue_after_restarts_row(cx),
                ],
                cx,
            ),
            render_section(
                "Experimental",
                vec![
                    self.render_acp_v2_row(cx),
                    self.render_prompt_suggestions_row(cx),
                ],
                cx,
            ),
        ]
    }

    /// The threads' own settings, and Chats.
    pub(super) fn render_threads(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let current = self.machines.read(cx).thread_order(cx);
        let store = Machines::local(cx).read(cx).projects().clone();
        let reset_store = store.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for (order, label) in [
                (ThreadOrder::LastActivity, "Latest activity"),
                (ThreadOrder::Created, "Newest first"),
            ] {
                let store = store.clone();
                menu = menu.toggleable_entry(
                    label,
                    current == order,
                    IconPosition::End,
                    None,
                    move |_, cx| store.update(cx, |store, cx| store.set_thread_order(order, cx)),
                );
            }
            menu
        });
        let label = match current {
            ThreadOrder::LastActivity => "Latest activity",
            ThreadOrder::Created => "Newest first",
        };
        vec![
            render_section(
                "Threads",
                vec![
                    render_row_with_reset(
                        "Thread order",
                        "How threads are sorted in the sidebar.",
                        DropdownMenu::new("thread-order", label, menu)
                            .settings_select()
                            .into_any_element(),
                        (current != ThreadOrder::default()).then(|| -> ResetToDefault {
                            Box::new(move |_, cx| {
                                reset_store.update(cx, |store, cx| {
                                    store.set_thread_order(ThreadOrder::default(), cx)
                                })
                            })
                        }),
                        cx,
                    ),
                    self.render_modifier_to_send_row(cx),
                    self.render_show_thinking_row(cx),
                    self.render_working_group_row(cx),
                    self.render_auto_archive_row(window, cx),
                    self.render_usage_window_row(window, cx),
                ],
                cx,
            ),
            render_section("Chats", vec![self.render_chats_row(cx)], cx),
        ]
    }

    /// Where subthreads open, and how many run at once.
    pub(super) fn render_subthreads(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        vec![render_section(
            "Subthreads",
            vec![
                self.render_native_subagents_row(cx),
                self.render_subthread_open_row(window, cx),
                self.render_subthread_limit_row(cx),
            ],
            cx,
        )]
    }

    /// t3code's `nativeSubagents` (`design/composer-subthreads` topic 16), which every
    /// machine's server keeps.
    fn render_native_subagents_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().native_subagents;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Agents use their own subagents",
            "On, an agent may use its own subagents (Claude's Agent, Codex's spawn_agent) for \
             work it splits off by itself. Asking for a subthread, or for background work, \
             always makes an agentZ subthread.",
            div()
                .debug_selector(|| "native-subagents".to_string())
                .child(Switch::new("native-subagents", enabled.into()).on_click(
                    move |state, _, cx| {
                        let enabled = *state == ToggleState::Selected;
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.native_subagents = enabled, cx)
                        })
                    },
                ))
                .into_any_element(),
            reset_app_setting!(self, cx, native_subagents),
            cx,
        )
    }

    /// t3code's Continue threads after restarts, which every machine's server keeps.
    fn render_continue_after_restarts_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self
            .app_settings
            .read(cx)
            .settings()
            .continue_after_restarts;
        let app_settings = self.app_settings.clone();
        render_row(
            "Continue threads after restarts",
            "When a server restarts (an update, a crash, a reboot), the turns it cut short go \
             on by themselves, on every machine. Threads waiting for you, stopped, archived or \
             snoozed don't.",
            div()
                .debug_selector(|| "continue-after-restarts".to_string())
                .child(
                    Switch::new("continue-after-restarts", enabled.into()).on_click(
                        move |state, _, cx| {
                            let enabled = *state == ToggleState::Selected;
                            app_settings.update(cx, |store, cx| {
                                store.update(
                                    |settings| settings.continue_after_restarts = enabled,
                                    cx,
                                )
                            })
                        },
                    ),
                )
                .into_any_element(),
            cx,
        )
    }

    /// Asks agents for ACP v2 on every machine, which most agents don't speak reliably yet.
    fn render_acp_v2_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().acp_v2;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "ACP v2",
            "Asks agents for the draft ACP v2 before v1, on every machine. Most agents' v2 \
             isn't stable yet. Agents started after it changes use it.",
            div()
                .debug_selector(|| "acp-v2".to_string())
                .child(
                    Switch::new("acp-v2", enabled.into()).on_click(move |state, _, cx| {
                        let enabled = *state == ToggleState::Selected;
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.acp_v2 = enabled, cx)
                        })
                    }),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, acp_v2),
            cx,
        )
    }

    /// t3code's "Suggest next prompt" (`design/prompt-suggestions`, topic 3 A).
    fn render_prompt_suggestions_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().prompt_suggestions;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Suggest next prompt",
            "Show a predicted next message in the empty composer after a turn. Tab uses it. \
             Each is an extra request on your plan. Only Claude Agent sends them; agents \
             started before the change keep their setting until they restart.",
            div()
                .debug_selector(|| "prompt-suggestions".to_string())
                .child(Switch::new("prompt-suggestions", enabled.into()).on_click(
                    move |state, _, cx| {
                        let enabled = *state == ToggleState::Selected;
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.prompt_suggestions = enabled, cx)
                        })
                    },
                ))
                .into_any_element(),
            reset_app_setting!(self, cx, prompt_suggestions),
            cx,
        )
    }

    /// Zed's "Use Modifier To Send", in its words.
    fn render_modifier_to_send_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().use_modifier_to_send;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Use modifier to send",
            "Whether to always use cmd-enter (or ctrl-enter on Linux or Windows) to send \
             messages.",
            Switch::new("use-modifier-to-send", enabled.into())
                .on_click(move |state, _, cx| {
                    let enabled = *state == ToggleState::Selected;
                    app_settings.update(cx, |store, cx| {
                        store.update(|settings| settings.use_modifier_to_send = enabled, cx)
                    })
                })
                .into_any_element(),
            reset_app_setting!(self, cx, use_modifier_to_send),
            cx,
        )
    }

    fn render_show_thinking_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().show_thinking;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Show thinking",
            "Whether the agent's thoughts show in threads, each as a row that opens to it.",
            Switch::new("show-thinking", enabled.into())
                .on_click(move |state, _, cx| {
                    let enabled = *state == ToggleState::Selected;
                    app_settings.update(cx, |store, cx| {
                        store.update(|settings| settings.show_thinking = enabled, cx)
                    })
                })
                .into_any_element(),
            reset_app_setting!(self, cx, show_thinking),
            cx,
        )
    }

    /// t3code's Working shelf: the threads whose agents are working, grouped in the sidebar.
    fn render_working_group_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().working_group;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Group working threads",
            "Whether the sidebar groups the threads whose agents are working under Working. \
             Threads waiting for you, and pinned ones, stay where they are.",
            Switch::new("working-group", enabled.into())
                .on_click(move |state, _, cx| {
                    let enabled = *state == ToggleState::Selected;
                    app_settings.update(cx, |store, cx| {
                        store.update(|settings| settings.working_group = enabled, cx)
                    })
                })
                .into_any_element(),
            reset_app_setting!(self, cx, working_group),
            cx,
        )
    }

    /// Archives threads left alone: every machine's server does it, going by each thread's last
    /// activity.
    fn render_auto_archive_row(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = self.app_settings.read(cx).settings().auto_archive;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in AutoArchive::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.auto_archive = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Auto-archive threads",
            "Archives a thread nobody has used for this long, going by its last activity. \
             Pinned threads, ones that are working or waiting for you, and ones that are open \
             stay.",
            div()
                .debug_selector(|| "auto-archive".to_string())
                .child(DropdownMenu::new("auto-archive", current.label(), menu).settings_select())
                .into_any_element(),
            reset_app_setting!(self, cx, auto_archive),
            cx,
        )
    }

    /// How many subthreads a thread runs at once, which every machine's server is given: a
    /// stepper, as the design defaults' variants, from 1 to 16 and then No limit
    /// (`design/planned-ui`, topic 5 A); − from No limit goes back to 16.
    fn render_subthread_limit_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.app_settings.read(cx).settings().subthread_limit;
        let change = |step: fn(Option<u32>) -> Option<u32>| {
            let app_settings = self.app_settings.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                app_settings.update(cx, |store, cx| {
                    store.update(
                        |settings| settings.subthread_limit = step(settings.subthread_limit),
                        cx,
                    )
                })
            }
        };
        let value = current.map_or("No limit".to_string(), |limit| limit.to_string());
        let stepper = render_stepper(
            "subthread-limit",
            value,
            StepperButton::new(
                "fewer-subthreads",
                current.is_some_and(|limit| limit <= MIN_SUBTHREAD_LIMIT),
                change(|limit| {
                    Some(limit.map_or(MAX_SUBTHREAD_LIMIT, |limit| {
                        limit.saturating_sub(1).max(MIN_SUBTHREAD_LIMIT)
                    }))
                }),
            ),
            StepperButton::new(
                "more-subthreads",
                current.is_none(),
                change(|limit| {
                    limit.and_then(|limit| (limit < MAX_SUBTHREAD_LIMIT).then_some(limit + 1))
                }),
            ),
            cx,
        );
        render_row_with_reset(
            "Subthreads at once",
            "How many subthreads a thread runs at once; more wait their turn.",
            stepper,
            reset_app_setting!(self, cx, subthread_limit),
            cx,
        )
    }

    /// Which of an account's windows the composer's gauge and agent picker show.
    fn render_usage_window_row(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = self.app_settings.read(cx).settings().usage_window;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in UsageWindow::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.usage_window = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Usage shown in the composer",
            "The window of an account's limits the composer's gauge and its agent picker \
             show. The current session is the shortest window, the 5-hour one, unless a longer \
             window is used up: then that one shows, since nothing works until it resets.",
            div()
                .debug_selector(|| "usage-window".to_string())
                .child(DropdownMenu::new("usage-window", current.label(), menu).settings_select())
                .into_any_element(),
            reset_app_setting!(self, cx, usage_window),
            cx,
        )
    }

    fn render_chats_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().chats;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Chats",
            "Threads for general conversation, outside every project. They show among the \
             threads, with Chat in place of a project.",
            Switch::new("chats", enabled.into())
                .on_click(move |state, _, cx| {
                    let enabled = *state == ToggleState::Selected;
                    app_settings.update(cx, |store, cx| {
                        store.update(|settings| settings.chats = enabled, cx)
                    })
                })
                .into_any_element(),
            reset_app_setting!(self, cx, chats),
            cx,
        )
    }

    /// t3code's "Combine matching repositories" switch, which turns grouping off or back to
    /// the mode last used, and that mode.
    fn render_grouping_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let grouping = self.app_settings.read(cx).settings().project_grouping;
        let app_settings = self.app_settings.clone();
        let switch = Switch::new("combine-repositories", grouping.combines().into()).on_click(
            move |state, _, cx| {
                let combine = *state == ToggleState::Selected;
                app_settings.update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            if combine {
                                settings.project_grouping = match settings.last_combined_grouping {
                                    ProjectGroupingMode::Separate => {
                                        ProjectGroupingMode::Repository
                                    }
                                    mode => mode,
                                };
                            } else {
                                if settings.project_grouping.combines() {
                                    settings.last_combined_grouping = settings.project_grouping;
                                }
                                settings.project_grouping = ProjectGroupingMode::Separate;
                            }
                        },
                        cx,
                    )
                });
            },
        );
        // The default combines, by repository.
        let reset = (!grouping.combines()).then(|| -> ResetToDefault {
            let app_settings = self.app_settings.clone();
            Box::new(move |_, cx| {
                app_settings.update(cx, |store, cx| {
                    store.update(
                        |settings| settings.project_grouping = ProjectGroupingMode::default(),
                        cx,
                    )
                })
            })
        });
        let mut rows = vec![render_row_with_reset(
            "Combine matching repositories across machines",
            "Checkouts of one repository, on this machine or others, share one entry in the \
             projects list.",
            switch.into_any_element(),
            reset,
            cx,
        )];
        if grouping.combines() {
            let app_settings = self.app_settings.clone();
            let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
                for mode in [
                    ProjectGroupingMode::Repository,
                    ProjectGroupingMode::RepositoryPath,
                ] {
                    let app_settings = app_settings.clone();
                    menu = menu.toggleable_entry(
                        mode.label(),
                        grouping == mode,
                        IconPosition::End,
                        None,
                        move |_, cx| {
                            app_settings.update(cx, |store, cx| {
                                store.update(
                                    |settings| {
                                        settings.project_grouping = mode;
                                        settings.last_combined_grouping = mode;
                                    },
                                    cx,
                                )
                            })
                        },
                    );
                }
                menu
            });
            rows.push(render_row_with_reset(
                "Combine by",
                grouping.description(),
                DropdownMenu::new("project-grouping", grouping.label(), menu)
                    .settings_select()
                    .into_any_element(),
                reset_app_setting!(self, cx, project_grouping),
                cx,
            ));
        }
        let show_owner = self.app_settings.read(cx).settings().show_repository_owner;
        let app_settings = self.app_settings.clone();
        rows.push(render_row_with_reset(
            "Show repository owner",
            "Combined projects named by their repository show it as owner/repo.",
            Switch::new("show-repository-owner", show_owner.into())
                .on_click(move |state, _, cx| {
                    let show = *state == ToggleState::Selected;
                    app_settings.update(cx, |store, cx| {
                        store.update(|settings| settings.show_repository_owner = show, cx)
                    })
                })
                .into_any_element(),
            reset_app_setting!(self, cx, show_repository_owner),
            cx,
        ));
        rows
    }
}
