//! Settings › Machines: this Mac and each saved machine, the route it's connected over and how
//! its connection is doing ([`super::machine_routes`]), its server's update, restart and
//! removal, and the servers found that aren't added.

use gpui::{AnyElement, App, Context, Entity, PromptLevel, Window};
use ui::{PopoverMenu, Switch, Tooltip, prelude::*};
#[cfg(target_family = "wasm")]
use util::ResultExt as _;

use agentz_client::routes::{Route, RouteKind};

use super::header::PageHeader;
use super::machine_routes::{render_route, render_route_part};
use super::rows::render_section;
use super::{SettingsPage, SettingsPageEvent};
use crate::app_settings::MachineProfile;
use crate::confirm_dialog::ConfirmRequest;
use crate::machine_icon_picker::MachineIconPicker;
use crate::machines::{MachineId, Machines};
use crate::quick_loading::{ask_again_button, ask_again_icon};
use crate::server_client::{MachineStatus, ServerClient, ServerUpdate, VERSION};

impl SettingsPage {
    fn confirm_restart_server(
        &mut self,
        client: Entity<ServerClient>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Warning,
            "Restart the background server?",
            Some("Agents that are working now will stop."),
            &["Restart", "Cancel"],
            cx,
        );
        cx.spawn(async move |_, cx| {
            if answer.await == Ok(0) {
                // The app starts the server again when the connection drops.
                cx.update(|cx| client.read(cx).restart_server(cx));
            }
        })
        .detach();
    }

    /// Hands the server's terminals to the binary installed now. While turns run, asks first
    /// whether to stop them. One that can't hand off restarts instead, asking first.
    pub(super) fn update_server(
        &mut self,
        client: Entity<ServerClient>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One that can't hand off restarts, which asks first (round topic 8 A in
        // `design/windows/`).
        if client.read(cx).restarts_to_update() {
            self.confirm_restart_updates(vec![client], cx);
            return;
        }
        if !client.read(cx).can_update_server() {
            return;
        }
        let machine = client.read(cx).machine();
        if !self.updating.insert(machine) {
            return;
        }
        let update = client.read(cx).update_server(false, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = match update.await {
                Ok(ServerUpdate::TurnsRunning(threads)) => {
                    let detail = format!(
                        "{} will stop: {}. Terminals keep running.",
                        if threads.len() == 1 {
                            "This thread's turn".to_string()
                        } else {
                            format!("These {} threads' turns", threads.len())
                        },
                        threads.join(", ")
                    );
                    let Ok(answer) = cx.update(|window, cx| {
                        window.prompt(
                            PromptLevel::Warning,
                            "Stop the running turns and update?",
                            Some(&detail),
                            &["Update", "Cancel"],
                            cx,
                        )
                    }) else {
                        return;
                    };
                    if answer.await != Ok(0) {
                        this.update(cx, |this, _| this.updating.remove(&machine))
                            .ok();
                        return;
                    }
                    let update = client.read_with(cx, |client, cx| client.update_server(true, cx));
                    update.await
                }
                // A server too old to connect to, asked over the bare connection, that can't
                // hand off.
                Ok(ServerUpdate::WouldRestart { .. }) => {
                    this.update(cx, |this, cx| {
                        this.updating.remove(&machine);
                        this.confirm_restart_updates(vec![client.clone()], cx);
                    })
                    .ok();
                    return;
                }
                result => result,
            };
            this.update(cx, |this, _| this.updating.remove(&machine))
                .ok();
            // A machine too old to connect to waits to retry; the new server is there now.
            if matches!(result, Ok(ServerUpdate::Started)) {
                client.update(cx, |client, _| client.retry());
            }
            // The old server took its terminals and agents back, so it keeps running them
            // (herdr's failed live handoff); restarting applies the update anyway, ending them.
            if let Err(error) = result {
                this.update(cx, |_, cx| {
                    let message = {
                        let client = client.read(cx);
                        handoff_failed_message(
                            client.label(),
                            client.server_version(),
                            client.running_turns(cx).len(),
                            client.running_terminals(cx).len(),
                        )
                    };
                    let request = ConfirmRequest::restart_after_failed_handoff(
                        message,
                        format!("{error:#}"),
                        move |_, cx| {
                            // The app starts the server again when the connection drops.
                            client.read(cx).restart_server(cx);
                        },
                    );
                    cx.emit(SettingsPageEvent::Confirm(request));
                })
                .ok();
            }
        })
        .detach();
    }

    /// Update All: servers that hand off do it at once, since nothing stops; those that
    /// restart are asked about together, then go one machine at a time.
    fn update_all(
        &mut self,
        clients: &[Entity<ServerClient>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (restarting, handing_off): (Vec<_>, Vec<_>) = clients
            .iter()
            .cloned()
            .partition(|client| client.read(cx).restarts_to_update());
        for client in handing_off {
            self.update_server(client, window, cx);
        }
        self.confirm_restart_updates(restarting, cx);
    }

    /// Settings › Machines: this Mac, the saved machines with how their connections are doing,
    /// and the form that adds or edits one (herdr's endpoints).
    pub(super) fn render_machines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let profiles = self.app_settings.read(cx).settings().machines.clone();
        let mut rows = Vec::new();
        // A browser has no machine of its own (decision 13 B).
        #[cfg(not(target_family = "wasm"))]
        rows.push(self.render_machine_row(None, cx));
        rows.extend(
            profiles
                .iter()
                .map(|profile| self.render_machine_row(Some(profile), cx)),
        );
        let mut sections = Vec::new();
        if !profiles.is_empty() {
            sections.push(self.render_route_order(cx));
        }
        sections.push(render_section("Machines", rows, cx));
        sections.extend(self.render_found(cx));
        sections
    }

    /// The page's header, with t3code's actions: Update All for the outdated servers, and Add.
    pub(super) fn machines_header(&self, cx: &mut Context<Self>) -> PageHeader {
        let updatable: Vec<Entity<ServerClient>> = self
            .machines
            .read(cx)
            .clients()
            .into_iter()
            .filter(|client| client.read(cx).needs_update())
            .cloned()
            .collect();
        let remote: Vec<Entity<ServerClient>> = self
            .machines
            .read(cx)
            .clients()
            .into_iter()
            .filter(|client| client.read(cx).machine() != MachineId::Local)
            .cloned()
            .collect();
        let actions = h_flex()
            .gap_1()
            .when(!remote.is_empty(), |actions| {
                actions.child(
                    Button::new("machines-check-all", "Check All")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .color(Color::Muted)
                        .start_icon(ask_again_icon(
                            IconSize::XSmall,
                            remote
                                .iter()
                                .any(|client| client.read(cx).is_checking_routes()),
                        ))
                        .tooltip(Tooltip::text("Try every machine's routes now"))
                        .on_click(move |_, _, cx| {
                            for client in &remote {
                                client.update(cx, |client, cx| client.check_routes(cx));
                            }
                        }),
                )
            })
            .when(!updatable.is_empty(), |actions| {
                actions.child(
                    Button::new("machines-update-all", "Update All")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .color(Color::Muted)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.update_all(&updatable, window, cx)
                        })),
                )
            })
            .child(
                Button::new("machines-add", "Add Machine")
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .color(Color::Muted)
                    .start_icon(
                        Icon::new(IconName::Plus)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .on_click(
                        cx.listener(|_, _, _, cx| cx.emit(SettingsPageEvent::EditMachine(None))),
                    ),
            );
        PageHeader::new("Machines").action(actions)
    }

    /// t3code's `EnvironmentRow`: the machine's icon (which opens the icon picker), its name
    /// over one line of how it's reached, its status and (when there's an update) its server's
    /// version, then its actions as buttons and another machine's switch. A switched-off row
    /// dims.
    fn render_machine_row(
        &self,
        profile: Option<&MachineProfile>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machine = profile.map_or(MachineId::Local, |profile| MachineId::Remote(profile.id));
        let client = self.machines.read(cx).client(machine, cx);
        let is_enabled = profile.is_none_or(|profile| profile.enabled);
        let label: SharedString = match profile {
            Some(profile) => profile.display_label().into(),
            None => crate::machines::LOCAL_MACHINE_NAME.into(),
        };
        // Its route, with every route on hover (round topic 1 A); a switched-off machine's SSH
        // target, as it has no client.
        let route = render_route_part(machine, client.as_ref(), cx).or_else(|| {
            profile
                .filter(|profile| !profile.target.is_empty())
                .map(|profile| {
                    let route = Route::new(RouteKind::Ssh, &profile.target, &profile.target);
                    render_route(&route, None, None, Color::Muted, cx)
                })
        });
        let connection = match &client {
            None => ConnectionLine {
                status: "Off".into(),
                ..ConnectionLine::default()
            },
            Some(client) => connection_line(client, cx),
        };
        let ConnectionLine {
            status,
            is_error,
            hint,
            server_version,
            warning,
        } = connection;
        // How its server runs (`design/standalone-server` topic 8 A).
        let service = (profile.is_some()
            && client
                .as_ref()
                .is_some_and(|client| client.read(cx).runs_as_service()))
        .then(|| "Service".to_string());
        let rest = [service, Some(status), server_version]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let subtitle: SharedString = if route.is_some() {
            format!("· {rest}").into()
        } else {
            rest.into()
        };
        let is_online = client
            .as_ref()
            .is_some_and(|client| client.read(cx).is_online());
        let needs_update = client
            .as_ref()
            .is_some_and(|client| client.read(cx).needs_update());
        let id_suffix = machine.slug();
        let element_id = |action: &str| SharedString::from(format!("machine-{action}-{id_suffix}"));
        let current_icon = self.machines.read(cx).machine_icon(machine, cx);

        // Updating hands the terminals to the new server, or restarts an older one; either
        // asks first only when something running would stop.
        let update_button = client.clone().filter(|_| needs_update).map(|client| {
            IconButton::new(element_id("update"), IconName::CircleArrowUp)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                // This Mac's app updates itself; elsewhere the server brings its app along.
                .tooltip(move |_, cx| {
                    if machine == MachineId::Local && cfg!(not(target_family = "wasm")) {
                        Tooltip::simple("Update Server", cx)
                    } else {
                        Tooltip::with_meta(
                            "Update Server",
                            None,
                            "Its installed app updates too",
                            cx,
                        )
                    }
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.update_server(client.clone(), window, cx)
                }))
        });
        // Another machine's switch connects to it or not; Remove… is its own button.
        let switch = profile.map(|profile| {
            let id = profile.id;
            let tooltip = if profile.enabled {
                "Switch Off"
            } else {
                "Switch On"
            };
            div()
                .id(element_id("switch-tooltip"))
                .tooltip(Tooltip::text(tooltip))
                .child(
                    Switch::new(element_id("switch"), profile.enabled.into()).on_click(
                        cx.listener(move |this, state: &ToggleState, _, cx| {
                            let enabled = *state == ToggleState::Selected;
                            this.update_machine(id, |profile| profile.enabled = enabled, cx)
                        }),
                    ),
                )
        });
        // Retry Now while offline; Reconnect while connected, from the top of the order
        // (`design/connections`, topic 10 E). This Mac's socket has nothing to switch to.
        let retry_button = client
            .clone()
            .filter(|client| !needs_update && (profile.is_some() || !client.read(cx).is_online()))
            .map(|client| {
                let tooltip = if client.read(cx).is_online() {
                    "Reconnect"
                } else {
                    "Retry Now"
                };
                let is_connecting = client.read(cx).is_connecting();
                ask_again_button(
                    element_id("retry"),
                    tooltip,
                    is_connecting,
                    move |_, _, cx| client.update(cx, |client, cx| client.reconnect(cx)),
                )
            });
        let restart_button = (profile.is_none() && is_online).then(|| {
            // While it restarts, Retry Now turns in its place.
            ask_again_button(
                element_id("restart"),
                "Restart Server…",
                false,
                cx.listener(|this, _, window, cx| {
                    this.confirm_restart_server(Machines::local(cx), window, cx)
                }),
            )
        });
        // A paired machine's address and name come from pairing; there's nothing to edit.
        let edit_button = profile
            .filter(|_| cfg!(not(target_family = "wasm")))
            .map(|profile| {
                let profile = profile.clone();
                IconButton::new(element_id("edit"), IconName::Pencil)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text("Edit…"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(SettingsPageEvent::EditMachine(Some(profile.clone())))
                    }))
            });
        let remove_button = profile.map(|profile| {
            let id = profile.id;
            let name = label.clone();
            IconButton::new(element_id("remove"), IconName::Trash)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .tooltip(Tooltip::text("Remove…"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.confirm_remove_machine(id, name.clone(), window, cx)
                }))
        });
        // "4 routes", which opens the machine's routes under its row (topic 1 A).
        let route_count = client
            .as_ref()
            .filter(|_| profile.is_some())
            .map_or(0, |client| client.read(cx).routes().len());
        let routes_button =
            (route_count > 0).then(|| self.render_routes_button(machine, route_count, cx));
        let routes_list = profile
            .zip(client.as_ref())
            .filter(|_| self.open_routes.contains(&machine))
            .map(|(profile, client)| self.render_routes_list(profile.id, client, cx));
        let icon_picker = PopoverMenu::new(element_id("icon"))
            .menu(move |window, cx| {
                let client = client.clone();
                Some(cx.new(|cx| MachineIconPicker::new(client, window, cx)))
            })
            .trigger_with_tooltip(
                IconButton::new(element_id("icon-trigger"), current_icon)
                    .icon_size(IconSize::Medium)
                    .icon_color(Color::Muted),
                Tooltip::text("Change Icon"),
            )
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)));
        let row =
            h_flex()
                .debug_selector(|| format!("machine-row-{id_suffix}"))
                .gap_3()
                .child(icon_picker)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(label).truncate())
                        .child(
                            h_flex()
                                .min_w_0()
                                .gap_1()
                                .children(route)
                                .child(
                                    Label::new(subtitle)
                                        .size(LabelSize::Small)
                                        .color(if is_error { Color::Error } else { Color::Muted })
                                        .truncate(),
                                )
                                .children(warning.map(|warning| {
                                    Label::new(format!(" · {warning}"))
                                        .size(LabelSize::Small)
                                        .color(Color::Warning)
                                        .truncate()
                                }))
                                .children(routes_button),
                        )
                        .children(hint.map(|hint| {
                            Label::new(hint).size(LabelSize::Small).color(Color::Muted)
                        })),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .gap_1()
                        .children(update_button)
                        .children(retry_button)
                        .children(restart_button)
                        .children(edit_button)
                        .children(remove_button)
                        .children(switch),
                );
        v_flex()
            .px_4()
            .py_2p5()
            .when(!is_enabled, |row| row.opacity(0.6))
            .child(row)
            .children(routes_list)
            .into_any_element()
    }

    pub(super) fn update_machine(
        &mut self,
        id: u64,
        change: impl FnOnce(&mut MachineProfile),
        cx: &mut Context<Self>,
    ) {
        self.app_settings.update(cx, |store, cx| {
            store.update(
                |settings| {
                    if let Some(profile) = settings
                        .machines
                        .iter_mut()
                        .find(|profile| profile.id == id)
                    {
                        change(profile);
                    }
                },
                cx,
            )
        });
    }

    fn confirm_remove_machine(
        &mut self,
        id: u64,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Remove {name}?"),
            Some(
                "agentZ stops connecting to it. Its server keeps running there, with its agents and threads; add it again to see them.",
            ),
            &["Remove", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                this.update(cx, |this, cx| {
                    this.app_settings.update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                // A browser forgets the machine's device token with it.
                                #[cfg(target_family = "wasm")]
                                if let Some(profile) =
                                    settings.machines.iter().find(|profile| profile.id == id)
                                {
                                    for address in &profile.addresses {
                                        crate::web_storage::forget_token(address).log_err();
                                    }
                                }
                                settings.machines.retain(|profile| profile.id != id)
                            },
                            cx,
                        )
                    });
                })
                .ok();
            }
        })
        .detach();
    }
}

/// What the dialog says when Update Server couldn't hand over (`design/planned-ui`, topic 15
/// A): the old server still runs, and what restarting it would start and stop.
pub(crate) fn handoff_failed_message(
    machine: &str,
    running_version: Option<&str>,
    turns: usize,
    terminals: usize,
) -> String {
    let still = match running_version {
        Some(version) => format!("still v{version}"),
        None => "still running".to_string(),
    };
    let count = |count: usize, one: &str, many: &str| {
        format!("{count} {}", if count == 1 { one } else { many })
    };
    let stopped: Vec<String> = [
        (turns > 0).then(|| count(turns, "running turn", "running turns")),
        (terminals > 0).then(|| count(terminals, "terminal", "terminals")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let stops = if stopped.is_empty() {
        String::new()
    } else {
        format!(" and stops {}", stopped.join(" and "))
    };
    format!(
        "The server on {machine} is {still}, so nothing stopped. Restarting starts \
         v{VERSION}{stops}."
    )
}

/// How a machine's connection is doing, under its name.
#[derive(Default)]
pub(super) struct ConnectionLine {
    pub(super) status: String,
    pub(super) is_error: bool,
    /// What may fix it.
    pub(super) hint: Option<SharedString>,
    /// Its server's version, when there's an update.
    pub(super) server_version: Option<String>,
    /// What's off about its server, in the warning color: this Mac's running from another
    /// binary than the app's.
    pub(super) warning: Option<String>,
}

pub(super) fn connection_line(client: &Entity<ServerClient>, cx: &App) -> ConnectionLine {
    let client = client.read(cx);
    let mut line = ConnectionLine::default();
    match client.status() {
        MachineStatus::Connecting => {
            line.status = "Connecting".into();
            // A browser installs nothing on the machine.
            #[cfg(not(target_family = "wasm"))]
            if let Some(progress) = client.upload_progress() {
                line.status = format!("Uploading agentz-server · {}%", progress.percent());
            }
        }
        MachineStatus::Online => {
            // `design/standalone-server` topic 6 B: a server the app didn't start, and where
            // Update Server takes it.
            if let Some((executable, version)) = client.runs_elsewhere() {
                line.warning = Some(format!("Runs {} {version}", home_relative(&executable)));
                #[cfg(not(target_family = "wasm"))]
                {
                    line.hint = crate::server_client::server_binary().ok().map(|own| {
                        format!(
                            "Update Server hands it over to {} {VERSION}.",
                            home_relative(&own)
                        )
                        .into()
                    });
                }
            } else if client.is_outdated() {
                line.server_version = client
                    .connection()
                    .map(|connection| connection.welcome().server_version.clone());
            }
            line.status = "Connected".into();
        }
        MachineStatus::Reconnecting(error) => {
            line.status = format!("Reconnecting: {error}");
            line.is_error = true;
        }
        MachineStatus::NeedsUpdate { server_version } => {
            line.status = "Needs an update to connect".into();
            line.server_version = Some(format!("runs {server_version}"));
        }
        MachineStatus::Attention { error, hint } => {
            line.status = error.to_string();
            line.is_error = true;
            line.hint = hint.clone();
        }
    }
    line
}

/// A path with the home folder as `~`.
fn home_relative(path: &std::path::Path) -> String {
    // A browser has no home folder of its own.
    #[cfg(target_family = "wasm")]
    return path.display().to_string();
    #[cfg(not(target_family = "wasm"))]
    match path.strip_prefix(util::paths::home_dir()) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}
