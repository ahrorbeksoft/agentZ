//! Settings › General, Threads and Subthreads: what's about agentZ itself (its updates,
//! combining projects, the server, what's experimental) and the threads' own settings. Server-side
//! settings read from the shown machine's server, or Shared when managing multiple machines.

use std::rc::Rc;

use gpui::{AnyElement, App, Context, Window};
use projects::ThreadOrder;
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};

use super::defaults::reset_app_setting;
use super::rows::{
    ResetToDefault, StepperButton, render_row, render_row_with_reset, render_section,
    render_stepper,
};
use super::sharing::MachineScope;
use super::{MAX_SUBTHREAD_LIMIT, MIN_SUBTHREAD_LIMIT, SettingsPage};
use crate::app_settings::{AutoArchive, UsageWindow};
use crate::machines::{Machines, ProjectGroupingMode};
use crate::settings_page::rows::SettingsSelect as _;
use crate::shared_settings::{
    SharedAutoArchive, SharedGeneralSettings, SharedSection, SharedSubthreads,
};

impl SettingsPage {
    /// General keeps what's about agentZ itself: its updates, combining projects, the server
    /// and what's experimental.
    pub(super) fn render_general(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut sections = vec![
            self.render_updates(cx),
            render_section("Privacy", vec![self.render_privacy_mode_row(cx)], cx),
            render_section("Projects", self.render_grouping_rows(window, cx), cx),
        ];
        // Windows only: Macs and Linux follow the login shell.
        if let Some(shell) = self.render_shell_row(window, cx) {
            sections.push(render_section("Terminals", vec![shell], cx));
        }
        let scope = self.behavior_view(cx);
        let has_multiple = self.has_multiple_machines(cx);
        let (general, show_server_rows) = match scope {
            MachineScope::Shared => (self.shared_settings(cx).general.unwrap_or_default(), true),
            MachineScope::Machine(machine) => {
                let follows = !self.sets_own(machine, SharedSection::General, cx);
                let current = self
                    .machines
                    .read(cx)
                    .client(machine, cx)
                    .map(|client| client.read(cx).general_settings())
                    .unwrap_or_default();
                (current, !has_multiple || !follows)
            }
        };
        let mut server_rows = Vec::new();
        // A browser runs no server: Keep running is set on the machine itself.
        if !cfg!(target_family = "wasm") {
            server_rows.push(self.render_keep_running_row(cx));
        }
        if has_multiple && let MachineScope::Machine(machine) = scope {
            let shared = self.shared_settings(cx).general.unwrap_or_default();
            server_rows.push(self.render_use_shared_row(
                machine,
                SharedSection::General,
                general_summary(shared),
                cx,
            ));
        }
        if show_server_rows {
            server_rows.push(self.render_continue_after_restarts_row(
                scope,
                general.continue_after_restarts,
                cx,
            ));
            server_rows.push(self.render_approve_in_bypass_row(
                scope,
                general.approve_in_bypass,
                cx,
            ));
        }
        sections.push(render_section("Server", server_rows, cx));
        if show_server_rows {
            sections.push(render_section(
                "Experimental",
                vec![
                    self.render_acp_v2_row(scope, general.acp_v2, cx),
                    self.render_prompt_suggestions_row(scope, general.prompt_suggestions, cx),
                ],
                cx,
            ));
        }
        sections
    }

    fn render_privacy_mode_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().privacy_mode;
        let app_settings = self.app_settings.clone();
        render_row(
            "Privacy mode",
            "Blurs email addresses across the app. Click any email to reveal or hide it; tooltips show masked addresses.",
            div()
                .debug_selector(|| "privacy-mode".to_string())
                .child(
                    Switch::new("privacy-mode", enabled.into()).on_click(move |state, _, cx| {
                        let enabled = *state == ToggleState::Selected;
                        if !enabled {
                            crate::privacy::clear_revealed(cx);
                        }
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.privacy_mode = enabled, cx)
                        });
                        cx.refresh_windows();
                    }),
                )
                .into_any_element(),
            cx,
        )
    }

    fn update_general_setting(
        &self,
        scope: MachineScope,
        change: impl Fn(&mut SharedGeneralSettings) + 'static,
        cx: &App,
    ) -> Rc<dyn Fn(&mut App)> {
        let change = Rc::new(change);
        let store = self.app_settings.clone();
        match scope {
            MachineScope::Shared => Rc::new(move |cx| {
                let change = change.clone();
                store.update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            let mut next = settings.shared.general.unwrap_or_default();
                            change(&mut next);
                            settings.shared.general = Some(next);
                        },
                        cx,
                    )
                });
            }),
            MachineScope::Machine(machine) => {
                let client = self.machines.read(cx).client(machine, cx);
                let writes_shared = !self.has_multiple_machines(cx)
                    && !self.sets_own(machine, SharedSection::General, cx);
                Rc::new(move |cx| {
                    let Some(client) = &client else {
                        return;
                    };
                    let mut next = client.read(cx).general_settings();
                    change(&mut next);
                    client.update(cx, |client, cx| {
                        client.choose_continue_after_restarts(next.continue_after_restarts, cx);
                        client.choose_approve_in_bypass(next.approve_in_bypass, cx);
                        client.choose_acp_v2(next.acp_v2, cx);
                        client.choose_prompt_suggestions(next.prompt_suggestions, cx);
                    });
                    if writes_shared {
                        store.update(cx, |store, cx| {
                            store.update(|settings| settings.shared.general = Some(next), cx)
                        });
                    }
                })
            }
        }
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
        let scope = self.behavior_view(cx);
        let has_multiple = self.has_multiple_machines(cx);
        let mut thread_rows = vec![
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
        ];
        let show_auto_archive = match scope {
            MachineScope::Shared => true,
            MachineScope::Machine(machine) => {
                let follows = !self.sets_own(machine, SharedSection::AutoArchive, cx);
                if has_multiple {
                    let shared = self.shared_settings(cx).auto_archive.unwrap_or_default();
                    thread_rows.push(self.render_use_shared_row(
                        machine,
                        SharedSection::AutoArchive,
                        AutoArchive::days_label(shared.days),
                        cx,
                    ));
                }
                !has_multiple || !follows
            }
        };
        if show_auto_archive {
            thread_rows.push(self.render_auto_archive_row(scope, window, cx));
        }
        thread_rows.push(self.render_usage_window_row(window, cx));
        vec![
            render_section("Threads", thread_rows, cx),
            self.render_snooze_section(window, cx),
            render_section("Chats", vec![self.render_chats_row(cx)], cx),
        ]
    }

    /// Whether agents use their own subagents, and how many subthreads run at once.
    pub(super) fn render_subthreads(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let scope = self.behavior_view(cx);
        let has_multiple = self.has_multiple_machines(cx);
        let (subthreads, show_server_rows) = match scope {
            MachineScope::Shared => (
                self.shared_settings(cx).subthreads.unwrap_or_default(),
                true,
            ),
            MachineScope::Machine(machine) => {
                let follows = !self.sets_own(machine, SharedSection::Subthreads, cx);
                let current = self
                    .machines
                    .read(cx)
                    .client(machine, cx)
                    .map(|client| client.read(cx).shared_subthreads())
                    .unwrap_or_default();
                (current, !has_multiple || !follows)
            }
        };
        let mut rows = Vec::new();
        if has_multiple && let MachineScope::Machine(machine) = scope {
            let shared = self.shared_settings(cx).subthreads.unwrap_or_default();
            rows.push(self.render_use_shared_row(
                machine,
                SharedSection::Subthreads,
                subthreads_summary(shared),
                cx,
            ));
        }
        if show_server_rows {
            rows.push(self.render_native_subagents_row(scope, subthreads.native_subagents, cx));
        }
        if show_server_rows {
            rows.push(self.render_subthread_limit_row(scope, subthreads.subthread_limit, cx));
        }
        vec![render_section("Subthreads", rows, cx)]
    }

    fn update_subthread_setting(
        &self,
        scope: MachineScope,
        change: impl Fn(&mut SharedSubthreads) + 'static,
        cx: &App,
    ) -> Rc<dyn Fn(&mut App)> {
        let change = Rc::new(change);
        let store = self.app_settings.clone();
        match scope {
            MachineScope::Shared => Rc::new(move |cx| {
                let change = change.clone();
                store.update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            let mut next = settings.shared.subthreads.unwrap_or_default();
                            change(&mut next);
                            settings.shared.subthreads = Some(next);
                        },
                        cx,
                    )
                });
            }),
            MachineScope::Machine(machine) => {
                let client = self.machines.read(cx).client(machine, cx);
                let writes_shared = !self.has_multiple_machines(cx)
                    && !self.sets_own(machine, SharedSection::Subthreads, cx);
                Rc::new(move |cx| {
                    let Some(client) = &client else {
                        return;
                    };
                    let mut next = client.read(cx).shared_subthreads();
                    change(&mut next);
                    client.update(cx, |client, cx| {
                        client.choose_native_subagents(next.native_subagents, cx);
                        client.choose_subthread_limit(next.subthread_limit, cx);
                    });
                    if writes_shared {
                        store.update(cx, |store, cx| {
                            store.update(|settings| settings.shared.subthreads = Some(next), cx)
                        });
                    }
                })
            }
        }
    }

    /// t3code's `nativeSubagents` (`design/composer-subthreads` topic 16), kept on each
    /// machine's server.
    fn render_native_subagents_row(
        &self,
        scope: MachineScope,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggle = self.update_subthread_setting(
            scope,
            move |subthreads| subthreads.native_subagents = !enabled,
            cx,
        );
        let default = SharedSubthreads::default().native_subagents;
        let reset = (enabled != default).then(|| -> ResetToDefault {
            let apply = self.update_subthread_setting(
                scope,
                move |subthreads| subthreads.native_subagents = default,
                cx,
            );
            Box::new(move |_, cx| apply(cx))
        });
        render_row_with_reset(
            "Agents use their own subagents",
            "On, an agent may use its own subagents (Claude's Agent, Codex's spawn_agent) for \
             work it splits off by itself. Asking for a subthread, or for background work, \
             always makes an agentZ subthread.",
            div()
                .debug_selector(|| "native-subagents".to_string())
                .child(
                    Switch::new("native-subagents", enabled.into())
                        .on_click(move |_, _, cx| toggle(cx)),
                )
                .into_any_element(),
            reset,
            cx,
        )
    }

    /// t3code's Continue threads after restarts, kept on each machine's server.
    fn render_continue_after_restarts_row(
        &self,
        scope: MachineScope,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggle = self.update_general_setting(
            scope,
            move |general| general.continue_after_restarts = !enabled,
            cx,
        );
        render_row(
            "Continue threads after restarts",
            "When a server restarts (an update, a crash, a reboot), the turns it cut short go \
             on by themselves. Threads waiting for you, stopped, archived or snoozed don't.",
            div()
                .debug_selector(|| "continue-after-restarts".to_string())
                .child(
                    Switch::new("continue-after-restarts", enabled.into())
                        .on_click(move |_, _, cx| toggle(cx)),
                )
                .into_any_element(),
            cx,
        )
    }

    /// Allows what an agent still asks for in a mode that approves everything, kept on each
    /// machine's server.
    fn render_approve_in_bypass_row(
        &self,
        scope: MachineScope,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggle = self.update_general_setting(
            scope,
            move |general| general.approve_in_bypass = !enabled,
            cx,
        );
        let default = SharedGeneralSettings::default().approve_in_bypass;
        let reset = (enabled != default).then(|| -> ResetToDefault {
            let apply = self.update_general_setting(
                scope,
                move |general| general.approve_in_bypass = default,
                cx,
            );
            Box::new(move |_, cx| apply(cx))
        });
        render_row_with_reset(
            "Approve everything in Bypass permissions",
            "Claude still asks in that mode where your own “ask” rules or its safety checks say \
             so. On, those are allowed without asking, in subthreads too, as is what Codex asks \
             in Full access. Questions, plans and forms still come to you, and deletes Claude \
             Code finds dangerous are refused.",
            div()
                .debug_selector(|| "approve-in-bypass".to_string())
                .child(
                    Switch::new("approve-in-bypass", enabled.into())
                        .on_click(move |_, _, cx| toggle(cx)),
                )
                .into_any_element(),
            reset,
            cx,
        )
    }

    /// Asks agents for ACP v2, kept on each machine's server.
    fn render_acp_v2_row(
        &self,
        scope: MachineScope,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggle =
            self.update_general_setting(scope, move |general| general.acp_v2 = !enabled, cx);
        let default = SharedGeneralSettings::default().acp_v2;
        let reset = (enabled != default).then(|| -> ResetToDefault {
            let apply =
                self.update_general_setting(scope, move |general| general.acp_v2 = default, cx);
            Box::new(move |_, cx| apply(cx))
        });
        render_row_with_reset(
            "ACP v2",
            "Asks agents for the draft ACP v2 before v1. Most agents' v2 isn't stable yet. \
             Agents started after it changes use it.",
            div()
                .debug_selector(|| "acp-v2".to_string())
                .child(Switch::new("acp-v2", enabled.into()).on_click(move |_, _, cx| toggle(cx)))
                .into_any_element(),
            reset,
            cx,
        )
    }

    /// t3code's "Suggest next prompt" (`design/prompt-suggestions`, topic 3 A).
    fn render_prompt_suggestions_row(
        &self,
        scope: MachineScope,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggle = self.update_general_setting(
            scope,
            move |general| general.prompt_suggestions = !enabled,
            cx,
        );
        let default = SharedGeneralSettings::default().prompt_suggestions;
        let reset = (enabled != default).then(|| -> ResetToDefault {
            let apply = self.update_general_setting(
                scope,
                move |general| general.prompt_suggestions = default,
                cx,
            );
            Box::new(move |_, cx| apply(cx))
        });
        render_row_with_reset(
            "Suggest next prompt",
            "Show a predicted next message in the empty composer after a turn. Tab uses it. \
             Each is an extra request on your plan. Only Claude Agent sends them; agents \
             started before the change keep their setting until they restart.",
            div()
                .debug_selector(|| "prompt-suggestions".to_string())
                .child(
                    Switch::new("prompt-suggestions", enabled.into())
                        .on_click(move |_, _, cx| toggle(cx)),
                )
                .into_any_element(),
            reset,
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

    /// Archives threads left alone: kept on each machine's server, going by each thread's last
    /// activity.
    fn render_auto_archive_row(
        &self,
        scope: MachineScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current_days = match scope {
            MachineScope::Shared => {
                self.shared_settings(cx)
                    .auto_archive
                    .unwrap_or_default()
                    .days
            }
            MachineScope::Machine(machine) => self
                .machines
                .read(cx)
                .client(machine, cx)
                .and_then(|client| client.read(cx).auto_archive_days()),
        };
        let store = self.app_settings.clone();
        let client = match scope {
            MachineScope::Shared => None,
            MachineScope::Machine(machine) => self.machines.read(cx).client(machine, cx),
        };
        let writes_shared = match scope {
            MachineScope::Shared => true,
            MachineScope::Machine(machine) => {
                !self.has_multiple_machines(cx)
                    && !self.sets_own(machine, SharedSection::AutoArchive, cx)
            }
        };
        let apply = Rc::new(move |days: Option<u32>, cx: &mut App| {
            if let Some(client) = &client {
                client.update(cx, |client, cx| client.choose_auto_archive(days, cx));
            }
            if writes_shared {
                store.update(cx, |store, cx| {
                    store.update(
                        |settings| settings.shared.auto_archive = Some(SharedAutoArchive { days }),
                        cx,
                    )
                });
            }
        });
        let menu_apply = apply.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in AutoArchive::ALL {
                let apply = menu_apply.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current_days == value.days(),
                    IconPosition::End,
                    None,
                    move |_, cx| apply(value.days(), cx),
                );
            }
            menu
        });
        let reset = current_days.is_some().then(|| -> ResetToDefault {
            let apply = apply.clone();
            Box::new(move |_, cx| apply(None, cx))
        });
        render_row_with_reset(
            "Auto-archive threads",
            "Archives a thread nobody has used for this long, going by its last activity. \
             Pinned threads, ones that are working or waiting for you, and ones that are open \
             stay.",
            div()
                .debug_selector(|| "auto-archive".to_string())
                .child(
                    DropdownMenu::new("auto-archive", AutoArchive::days_label(current_days), menu)
                        .settings_select(),
                )
                .into_any_element(),
            reset,
            cx,
        )
    }

    /// How many subthreads a thread runs at once, kept on each machine's server: a stepper, as
    /// the design defaults' variants, from 1 to 16 and then No limit (`design/planned-ui`, topic
    /// 5 A); − from No limit goes back to 16.
    fn render_subthread_limit_row(
        &self,
        scope: MachineScope,
        current: Option<u32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fewer = self.update_subthread_setting(
            scope,
            |subthreads| {
                subthreads.subthread_limit = Some(
                    subthreads
                        .subthread_limit
                        .map_or(MAX_SUBTHREAD_LIMIT, |limit| {
                            limit.saturating_sub(1).max(MIN_SUBTHREAD_LIMIT)
                        }),
                );
            },
            cx,
        );
        let more = self.update_subthread_setting(
            scope,
            |subthreads| {
                subthreads.subthread_limit = subthreads
                    .subthread_limit
                    .and_then(|limit| (limit < MAX_SUBTHREAD_LIMIT).then_some(limit + 1));
            },
            cx,
        );
        let default = SharedSubthreads::default().subthread_limit;
        let reset = (current != default).then(|| -> ResetToDefault {
            let apply = self.update_subthread_setting(
                scope,
                move |subthreads| subthreads.subthread_limit = default,
                cx,
            );
            Box::new(move |_, cx| apply(cx))
        });
        let value = current.map_or("No limit".to_string(), |limit| limit.to_string());
        let stepper = render_stepper(
            "subthread-limit",
            value,
            StepperButton::new(
                "fewer-subthreads",
                current.is_some_and(|limit| limit <= MIN_SUBTHREAD_LIMIT),
                move |_, _, cx| fewer(cx),
            ),
            StepperButton::new("more-subthreads", current.is_none(), move |_, _, cx| {
                more(cx)
            }),
            cx,
        );
        render_row_with_reset(
            "Subthreads at once",
            "How many subthreads a thread runs at once; its agent can't start more until one ends.",
            stepper,
            reset,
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

fn general_summary(settings: SharedGeneralSettings) -> String {
    let mut parts = Vec::new();
    parts.push(if settings.continue_after_restarts {
        "Continue after restarts"
    } else {
        "Don't continue after restarts"
    });
    if settings.approve_in_bypass {
        parts.push("Approve in Bypass");
    }
    if settings.acp_v2 {
        parts.push("ACP v2");
    }
    if settings.prompt_suggestions {
        parts.push("Suggest next prompt");
    }
    parts.join(" · ")
}

fn subthreads_summary(settings: SharedSubthreads) -> String {
    let native = if settings.native_subagents {
        "Own subagents on"
    } else {
        "Own subagents off"
    };
    let limit = match settings.subthread_limit {
        Some(limit) => format!("{limit} at once"),
        None => "No limit".to_string(),
    };
    format!("{native} · {limit}")
}
