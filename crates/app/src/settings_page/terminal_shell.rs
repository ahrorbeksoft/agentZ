//! Settings › General › Shell (`design/windows` decision 10 A): the shell new terminals on this
//! computer start, picked from those its server finds (PowerShell 7, Windows PowerShell,
//! Command Prompt, Git Bash, WSL) or Default. Only a Windows server finds any, so the row shows
//! only there; Macs and Linux follow the login shell.

use agentz_protocol::terminal::{TerminalShell, TerminalShells};
use agentz_protocol::{Request, Response};
use gpui::{AnyElement, Context, Task, Window};
use ui::{ContextMenu, DropdownMenu, prelude::*};

use super::SettingsPage;
use super::rows::{SettingsSelect as _, on_page, render_row_with_status};
use crate::machines::MachineId;

/// What the row shows: the server's shells, once read.
#[derive(Default)]
pub(super) struct ShellSetting {
    pub(super) shells: Option<TerminalShells>,
    error: Option<SharedString>,
    task: Option<Task<()>>,
}

impl SettingsPage {
    /// Asks this computer's server which shells it has.
    pub(super) fn read_terminal_shells(&mut self, cx: &mut Context<Self>) {
        self.request_terminal_shells(Request::TerminalShells, cx);
    }

    fn set_terminal_shell(&mut self, shell: Option<TerminalShell>, cx: &mut Context<Self>) {
        self.request_terminal_shells(Request::SetTerminalShell(shell), cx);
    }

    fn request_terminal_shells(&mut self, request: Request, cx: &mut Context<Self>) {
        if cfg!(target_family = "wasm") {
            return;
        }
        let Some(client) = self.machines.read(cx).client(MachineId::Local, cx) else {
            return;
        };
        let answer = client.read(cx).request(request);
        self.shell.task = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(Response::TerminalShells(shells)) => {
                        this.shell.shells = Some(shells);
                        this.shell.error = None;
                    }
                    Ok(other) => log::error!("unexpected answer to the shells: {other:?}"),
                    Err(error) => {
                        log::error!("reading the terminal shells failed: {error:#}");
                        this.shell.error = Some(format!("{error:#}").into());
                    }
                }
                this.shell.task = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// None where the server found no shells to pick from.
    pub(super) fn render_shell_row(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shells = self.shell.shells.as_ref()?;
        if shells.found.is_empty() {
            return None;
        }
        let chosen = shells.chosen.clone();
        let selected = match &chosen {
            None => "Default".to_string(),
            Some(shell) => shell.label.clone(),
        };
        let found = shells.found.clone();
        let page = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            menu = menu.custom_entry(
                {
                    let is_chosen = chosen.is_none();
                    move |_, _| {
                        render_shell_entry(
                            "default",
                            "Default".into(),
                            "PowerShell 7 if installed, else Windows PowerShell".into(),
                            is_chosen,
                        )
                    }
                },
                on_page(&page, |page, _, cx| page.set_terminal_shell(None, cx)),
            );
            for shell in &found {
                let is_chosen = chosen
                    .as_ref()
                    .is_some_and(|chosen| chosen.path == shell.path);
                let label: SharedString = shell.label.clone().into();
                let path: SharedString = shell.path.display().to_string().into();
                let picked = shell.clone();
                menu = menu.custom_entry(
                    move |_, _| render_shell_entry(&label, label.clone(), path.clone(), is_chosen),
                    on_page(&page, move |page, _, cx| {
                        page.set_terminal_shell(Some(picked.clone()), cx)
                    }),
                );
            }
            menu
        });
        let missing = shells
            .chosen
            .as_ref()
            .filter(|chosen| !shells.found.iter().any(|shell| shell.path == chosen.path));
        let status = self
            .shell
            .error
            .clone()
            .map(|error| (error, Color::Error))
            .or_else(|| {
                missing.map(|shell| {
                    (
                        format!(
                            "{} isn't at {} any more: terminals use the default.",
                            shell.label,
                            shell.path.display()
                        )
                        .into(),
                        Color::Warning,
                    )
                })
            });
        Some(render_row_with_status(
            "Shell",
            "The shell new terminals start on this computer. Running ones keep theirs.",
            status,
            div()
                .debug_selector(|| "terminal-shell".to_string())
                .child(
                    DropdownMenu::new("terminal-shell", selected, menu)
                        .settings_select()
                        .disabled(self.shell.task.is_some()),
                )
                .into_any_element(),
            cx,
        ))
    }
}

/// A shell's name over its path, checked when it's the one in use.
fn render_shell_entry(
    selector: &str,
    label: SharedString,
    detail: SharedString,
    is_chosen: bool,
) -> AnyElement {
    let selector = format!(
        "terminal-shell-{}",
        selector.to_lowercase().replace(' ', "-")
    );
    h_flex()
        .w_full()
        .gap_3()
        .debug_selector(move || selector)
        .child(
            v_flex().child(Label::new(label)).child(
                Label::new(detail)
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            ),
        )
        .child(div().flex_1().min_w(px(16.)))
        .when(is_chosen, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        })
        .into_any_element()
}
