//! Settings › Instructions: the text every agent and account loads in agentZ threads, as its
//! own user-level file (design/skills-sharing topic 5 C). The machine's server writes it into
//! each account's file; Shared gives it to every machine that follows it, as skills are.

use std::time::Duration;

use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::agents::AgentId;
use agentz_protocol::instructions::Instructions;
use gpui::{AnyElement, App, Context, Focusable, Window};
use ui::{Switch, ToggleState, prelude::*};

use crate::agent_icons::agent_logo_or;
use crate::controls::field_frame;
use crate::shared_settings::SharedSection;

use super::account_entries::account_entry;
use super::agents_list::counts_as_installed;
use super::header::PageHeader;
use super::rows::{render_row, render_section, render_section_with_note};
use super::{MULTILINE_BODY_KEY_CONTEXT, SettingsPage, sharing};

/// Typing saves a moment after the last change, as an editor's autosave does.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(600);
/// The editor grows to this many lines.
pub(super) const EDITOR_LINES: usize = 8;

/// A save waiting out its debounce: the scope and text captured when typed, so leaving the
/// page or picking another machine still writes where the text was for.
pub(super) struct PendingInstructions {
    scope: sharing::MachineScope,
    settings: Instructions,
    /// Which change scheduled it; only the newest for a scope saves.
    rev: usize,
}

/// How long the server's echo of an older save may still come after a newer one.
const ECHO_WAIT: Duration = Duration::from_secs(10);

/// The texts the shown scope is known to have had: the one the editor was filled with, and
/// those saved from it since. Only the newest is left once no older one's echo can come any
/// more, so the same text set again from elsewhere shows.
pub(super) struct KnownInstructions {
    scope: sharing::MachineScope,
    texts: Vec<String>,
}

impl SettingsPage {
    /// The page's header, with Shared or the machine whose instructions it shows, as Skills'
    /// is.
    pub(super) fn instructions_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PageHeader {
        PageHeader::new("Instructions").actions(
            self.offers_shared_list(SharedSection::Instructions, cx)
                .then(|| {
                    self.render_scope_picker(
                        "instructions-machine",
                        self.lists_view(SharedSection::Instructions, cx),
                        |this, scope, cx| {
                            this.show_scope(scope, cx);
                            this.sync_instructions_input(cx);
                        },
                        window,
                        cx,
                    )
                }),
        )
    }

    /// The scope's instructions: Shared's, or the machine's server has.
    fn viewed_instructions(&self, scope: sharing::MachineScope, cx: &App) -> Instructions {
        match scope {
            sharing::MachineScope::Shared => self
                .shared_settings(cx)
                .instructions
                .clone()
                .unwrap_or_default(),
            sharing::MachineScope::Machine(machine) => self
                .machines
                .read(cx)
                .client(machine, cx)
                .map(|client| client.read(cx).instructions().clone())
                .unwrap_or_default(),
        }
    }

    /// The clients the shown scope's warnings and file rows come from: the one machine's,
    /// or every loaded machine's on Shared.
    fn instructions_clients(
        &self,
        scope: sharing::MachineScope,
        cx: &App,
    ) -> Vec<gpui::Entity<crate::server_client::ServerClient>> {
        match scope {
            sharing::MachineScope::Machine(machine) => self
                .machines
                .read(cx)
                .client(machine, cx)
                .into_iter()
                .collect(),
            sharing::MachineScope::Shared => self.machines.read(cx).clients().to_vec(),
        }
    }

    /// The editor shows the scope's text again after a scope pick or the page's open — the
    /// latest a pending save still holds for it where there is one.
    pub(super) fn sync_instructions_input(&mut self, cx: &mut Context<Self>) {
        let scope = self.lists_view(SharedSection::Instructions, cx);
        let known = self.viewed_instructions(scope, cx).text;
        self.instructions_known = Some(KnownInstructions {
            scope,
            texts: vec![known],
        });
        let text = self
            .instructions_pending
            .iter()
            .rev()
            .find(|pending| pending.scope == scope)
            .map(|pending| pending.settings.text.clone())
            .unwrap_or_else(|| self.viewed_instructions(scope, cx).text);
        self.instructions_input
            .update(cx, |input, cx| input.set_text(text, cx));
    }

    /// Shows the scope's text when it changed from elsewhere while the page is open (the
    /// machine connected, another device or a hand edited it): the editor's old text would be
    /// saved over it by the next letter. Not over what's typed here and unsaved, nor for the
    /// server's echo of an older save.
    pub(super) fn follow_instructions(&mut self, cx: &mut Context<Self>) {
        if self.section != super::Section::Instructions {
            return;
        }
        let scope = self.lists_view(SharedSection::Instructions, cx);
        let is_pending = self
            .instructions_pending
            .iter()
            .any(|pending| pending.scope == scope);
        let text = self.viewed_instructions(scope, cx).text;
        let is_known = self
            .instructions_known
            .as_ref()
            .is_some_and(|known| known.scope == scope && known.texts.contains(&text));
        if !is_pending && !is_known {
            self.sync_instructions_input(cx);
        }
    }

    /// Every save still waiting out its debounce, written now: on the page's close, so the
    /// last keystrokes are never dropped.
    pub(super) fn flush_instructions(&mut self, cx: &mut App) {
        for pending in std::mem::take(&mut self.instructions_pending) {
            self.write_instructions(pending.scope, pending.settings, cx);
        }
    }

    /// A keystroke's change: save what it was for after a pause, whoever shows then.
    pub(super) fn instructions_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.instructions_input.read(cx).text().to_string();
        let scope = self.lists_view(SharedSection::Instructions, cx);
        // Filling the editor reports a change too, once it's done.
        let is_as_filled = self
            .instructions_known
            .as_ref()
            .is_some_and(|known| known.scope == scope && known.texts.last() == Some(&text));
        let is_pending = self
            .instructions_pending
            .iter()
            .any(|pending| pending.scope == scope);
        if is_as_filled && !is_pending {
            return;
        }
        // The other fields the saved text joins, as the scope has them now.
        let settings = Instructions {
            text,
            ..self.viewed_instructions(scope, cx)
        };
        self.instructions_rev += 1;
        let rev = self.instructions_rev;
        self.instructions_pending
            .retain(|pending| pending.scope != scope);
        self.instructions_pending.push(PendingInstructions {
            scope,
            settings,
            rev,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DEBOUNCE).await;
            this.update(cx, |this, cx| this.save_instructions_now(rev, cx))
                .ok();
        })
        .detach();
    }

    fn save_instructions_now(&mut self, rev: usize, cx: &mut Context<Self>) {
        let Some(pos) = self
            .instructions_pending
            .iter()
            .position(|pending| pending.rev == rev)
        else {
            return;
        };
        let pending = self.instructions_pending.remove(pos);
        self.know_instructions(pending.scope, &pending.settings.text, cx);
        self.write_instructions(pending.scope, pending.settings, cx);
    }

    /// Notes a text this page saves, so it isn't taken for a change from elsewhere.
    fn know_instructions(
        &mut self,
        scope: sharing::MachineScope,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(known) = &mut self.instructions_known
            && known.scope == scope
        {
            // The newest last, as what the editor holds.
            known.texts.retain(|known| known != text);
            known.texts.push(text.to_string());
        }
        cx.spawn({
            let text = text.to_string();
            async move |this, cx| {
                cx.background_executor().timer(ECHO_WAIT).await;
                this.update(cx, |this, cx| this.forget_older_instructions(&text, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Ends the wait for echoes after the save of `text`, unless a newer save has its own.
    fn forget_older_instructions(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(known) = &mut self.instructions_known
            && known.texts.last().is_some_and(|last| last == text)
        {
            known.texts.drain(..known.texts.len() - 1);
            self.follow_instructions(cx);
        }
    }

    /// In place of the editor while the machine hasn't said what its instructions are, since
    /// an empty editor would be saved over them.
    fn unloaded_instructions_machine(
        &self,
        scope: sharing::MachineScope,
        settings: &Instructions,
        cx: &App,
    ) -> Option<AnyElement> {
        let sharing::MachineScope::Machine(machine) = scope else {
            return None;
        };
        let machines = self.machines.read(cx);
        let client = machines.client(machine, cx)?;
        // A copy kept from before shows meanwhile.
        if client.read(cx).is_session_loaded() || *settings != Instructions::default() {
            return None;
        }
        let label = machines.label(machine, cx);
        Some(
            div()
                .debug_selector(|| "instructions-not-connected".into())
                .px_4()
                .py_3()
                .child(Label::new(format!("{label} isn't connected.")).color(Color::Muted))
                .into_any_element(),
        )
    }

    /// Saves `settings` on the scope: Shared itself, or the machine's server — and Shared
    /// too while the machine follows it and there's only this Mac, as a title's change does.
    fn write_instructions(
        &self,
        scope: sharing::MachineScope,
        settings: Instructions,
        cx: &mut App,
    ) {
        match scope {
            sharing::MachineScope::Shared => {
                self.update_shared(|shared| shared.instructions = Some(settings), cx);
            }
            sharing::MachineScope::Machine(machine) => {
                if let Some(client) = self.machines.read(cx).client(machine, cx) {
                    client.update(cx, |client, cx| {
                        client.choose_instructions(settings.clone(), cx)
                    });
                }
                if !self.has_multiple_machines(cx)
                    && !self.sets_own(machine, SharedSection::Instructions, cx)
                {
                    self.update_shared(|shared| shared.instructions = Some(settings), cx);
                }
            }
        }
    }

    /// The page's rows: the editor and the "each agent's own" switch, then where every agent
    /// finds them. On a machine that follows Shared, "Use shared settings" stands first and
    /// the editor waits until it sets its own — as Thread titles are.
    pub(super) fn render_instructions(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let scope = self.lists_view(SharedSection::Instructions, cx);
        let has_multiple = self.has_multiple_machines(cx);
        let follows = match scope {
            sharing::MachineScope::Shared => false,
            sharing::MachineScope::Machine(machine) => {
                !self.sets_own(machine, SharedSection::Instructions, cx)
            }
        };
        let settings = self.viewed_instructions(scope, cx);
        let mut rows = Vec::new();
        if let sharing::MachineScope::Machine(machine) = scope {
            if has_multiple {
                rows.push(
                    self.render_use_shared_row(
                        machine,
                        SharedSection::Instructions,
                        instructions_summary(
                            &self
                                .shared_settings(cx)
                                .instructions
                                .clone()
                                .unwrap_or_default(),
                        ),
                        cx,
                    ),
                );
            }
        }
        // On this Mac alone there's nothing to follow: the editor is always there, as the
        // titles' page keeps its own when no shared settings are offered.
        if !has_multiple || !follows {
            match self.unloaded_instructions_machine(scope, &settings, cx) {
                Some(line) => rows.push(line),
                None => {
                    rows.push(self.render_instructions_editor(window, cx));
                    rows.push(self.render_own_instructions_row(scope, &settings, cx));
                }
            }
        }
        let note = match scope {
            sharing::MachineScope::Shared => {
                let mut note = "Machines that use shared settings load these instructions \
                                into every account on them."
                    .to_string();
                if let Some(own) = self.own_note(SharedSection::Instructions, cx) {
                    note.push(' ');
                    note.push_str(&own);
                }
                note
            }
            sharing::MachineScope::Machine(_) if follows && has_multiple => {
                "The machine loads Shared's instructions; set its own to change them here."
                    .to_string()
            }
            sharing::MachineScope::Machine(_) => {
                "Every agent and account on this machine loads these instructions in agentZ \
                 threads, as its own user-level file."
                    .to_string()
            }
        };
        let mut sections = vec![render_section_with_note("Instructions", rows, note, cx)];
        let file_rows = self.render_instructions_files(scope, cx);
        if !file_rows.is_empty() {
            sections.push(render_section("Where each agent finds them", file_rows, cx));
        }
        sections
    }

    /// The multiline editor the saved text comes from, framed as a form's field.
    fn render_instructions_editor(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self.instructions_input.clone();
        let is_focused = input.read(cx).focus_handle(cx).is_focused(window);
        div()
            .debug_selector(|| "instructions-editor".into())
            .px_4()
            .py_3()
            .child(
                field_frame(is_focused, false, cx)
                    .id("instructions-editor")
                    .h_auto()
                    .min_h(px(120.))
                    .py_1p5()
                    .items_start()
                    .cursor_text()
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.instructions_input.focus_handle(cx), cx);
                    }))
                    .key_context(MULTILINE_BODY_KEY_CONTEXT)
                    .child(div().flex_1().min_w_0().child(input)),
            )
            .into_any_element()
    }

    /// "Also load each agent's own instructions": agentZ's text first, the agent's own file
    /// after, where the agent reads one.
    fn render_own_instructions_row(
        &self,
        scope: sharing::MachineScope,
        settings: &Instructions,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings = settings.clone();
        render_row(
            "Also load each agent's own instructions",
            "After these: ~/.claude/CLAUDE.md for Claude Agent, ~/.codex/AGENTS.md for Codex, \
             and each agent's own.",
            div()
                .debug_selector(|| "instructions-also-own".into())
                .child(
                    Switch::new("instructions-also-own", settings.also_agents_own.into()).on_click(
                        cx.listener(move |this, state, _, cx| {
                            // The unsaved text counts — the editor's, not the scope's
                            // saved — and its pending save must not come back without the
                            // toggle.
                            this.instructions_pending
                                .retain(|pending| pending.scope != scope);
                            let scope_settings = Instructions {
                                text: this.instructions_input.read(cx).text().to_string(),
                                also_agents_own: *state == ToggleState::Selected,
                            };
                            this.know_instructions(scope, &scope_settings.text, cx);
                            this.write_instructions(scope, scope_settings, cx);
                        }),
                    ),
                )
                .into_any_element(),
            cx,
        )
    }

    /// One row per installed agent with an instructions file, and one warning row per account
    /// whose file isn't the server's to write.
    fn render_instructions_files(&self, scope: sharing::MachineScope, cx: &App) -> Vec<AnyElement> {
        let clients = self.instructions_clients(scope, cx);
        let multi_machine = clients.len() > 1;
        let mut rows = Vec::new();
        let mut agents_seen: Vec<AgentId> = Vec::new();
        for client in &clients {
            let client = client.read(cx);
            let machine = client.machine();
            for agent in client.registry().read(cx).agents() {
                let Some(support) = agent.accounts.as_ref() else {
                    continue;
                };
                let Some(file) = support.instructions_file.as_ref() else {
                    continue;
                };
                if !counts_as_installed(&agent.install_state) {
                    continue;
                }
                if agents_seen.contains(agent.id()) {
                    continue;
                }
                agents_seen.push(agent.id().clone());
                rows.push(render_instructions_file_row(
                    agent.id(),
                    agent_logo_or(agent.id(), IconName::Sparkle, Color::Muted, cx),
                    agent.name().clone(),
                    file.clone(),
                ));
            }
            for warning in client.instructions_warnings() {
                rows.push(self.render_instructions_warning(
                    warning,
                    multi_machine.then(|| self.machines.read(cx).label(machine, cx)),
                    client,
                    cx,
                ));
            }
        }
        rows
    }

    /// "{Agent} on {account}'s file isn't agentZ's to write": it has its own text or its
    /// folder is a link, so the machine's instructions never reach it.
    fn render_instructions_warning(
        &self,
        warning: &AgentAccount,
        machine: Option<SharedString>,
        client: &crate::server_client::ServerClient,
        cx: &App,
    ) -> AnyElement {
        let agent_name: SharedString = client
            .registry()
            .read(cx)
            .agent(&warning.agent_id)
            .map(|agent| agent.name().clone())
            .unwrap_or_else(|| warning.agent_id.0.clone());
        let account_name = client
            .agent_accounts(&warning.agent_id)
            .map(|accounts| account_entry(accounts, warning.account).name);
        let whom = match account_name {
            Some(name) => format!("{agent_name} on {name}"),
            None => agent_name.to_string(),
        };
        let description = match machine {
            Some(machine) => format!(
                "{machine}: {whom}'s instructions file isn't agentZ's to write — these don't \
                 reach it."
            ),
            None => format!(
                "{whom}'s instructions file isn't agentZ's to write — these don't reach it."
            ),
        };
        let selector = format!("instructions-warning-{}", warning.agent_id.0);
        render_row(
            "Left as it is",
            description,
            div()
                .debug_selector(move || selector)
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Small)
                        .color(Color::Warning),
                )
                .into_any_element(),
            cx,
        )
    }
}

/// An agent's row under "Where each agent finds them": its icon and name, the file in its
/// account's home, and that it carries agentZ's text.
fn render_instructions_file_row(
    agent_id: &AgentId,
    icon: Icon,
    agent_name: SharedString,
    file: String,
) -> AnyElement {
    let selector = format!("instructions-file-{}", agent_id.0);
    div()
        .debug_selector(move || selector)
        .px_4()
        .py_2p5()
        .child(
            // In a narrow window the last part goes to a line of its own.
            h_flex()
                .flex_wrap()
                .gap_x_2p5()
                .gap_y_0p5()
                .items_center()
                .child(icon.size(IconSize::Medium))
                .child(
                    div()
                        .w(px(110.))
                        .flex_none()
                        .child(Label::new(agent_name).size(LabelSize::Small).truncate()),
                )
                .child(
                    div().min_w_0().child(
                        Label::new(file)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .child(
                    div().ml_auto().flex_none().child(
                        Label::new("→ instructions.md")
                            .size(LabelSize::Small)
                            .color(Color::Accent),
                    ),
                ),
        )
        .into_any_element()
}

/// What "Use shared settings" on a machine says the shared instructions are.
fn instructions_summary(settings: &Instructions) -> SharedString {
    let lines = settings
        .text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    match (lines, settings.also_agents_own) {
        (0, false) => "Nothing set".into(),
        (0, true) => "Each agent's own".into(),
        (1, also) => summary_parts("1 line", also),
        (lines, also) => summary_parts(&format!("{lines} lines"), also),
    }
}

fn summary_parts(text: &str, also: bool) -> SharedString {
    if also {
        format!("{text} · and each agent's own").into()
    } else {
        text.to_string().into()
    }
}
