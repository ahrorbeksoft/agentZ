//! Slash commands and sending: matching and accepting commands, sending, steering and
//! queueing messages, compacting the context, and stopping a turn.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::PromptPart;
use agentz_protocol::thread::ConnectionStatus;
use gpui::{App, Context, Focusable, Window};

use super::{AcceptSlashCommand, AgentView};
use search_folding::{SearchText as _, fold_search_text};

/// agentZ's command for a side question in a subchat (t3code's `/btw`).
const BTW_COMMAND: &str = "btw";
/// agentZ's command forking from the last finished reply (t3code's `/fork`,
/// `design/upstream-features`, topic 6 A).
const FORK_COMMAND: &str = "fork";
/// agentZ's command adding a secret to the message (t3code's `/secret`, topic 5 A).
const SECRET_COMMAND: &str = "secret";
/// Starts a terminal in the thread's folder and shows it.
const TERMINAL_COMMAND: &str = "terminal";

impl AgentView {
    /// agentZ's own commands this thread offers now, each yielding to an agent's command of
    /// the same name, which the agent runs.
    fn own_commands(&self, cx: &App) -> Vec<acp::AvailableCommand> {
        let agent_commands = self.thread.read(cx).available_commands();
        [
            (
                BTW_COMMAND,
                self.can_start_subchat(cx),
                "Ask a side question while this thread keeps working",
            ),
            (
                FORK_COMMAND,
                self.can_fork_command(cx),
                "Fork from the last response",
            ),
            (
                SECRET_COMMAND,
                self.can_add_secret(cx),
                "Add a key or password, kept out of chat",
            ),
            (
                TERMINAL_COMMAND,
                self.can_have_terminals(cx),
                "Start a terminal in this thread's folder",
            ),
        ]
        .into_iter()
        .filter(|(name, offered, _)| {
            *offered && !agent_commands.iter().any(|command| command.name == *name)
        })
        .map(|(name, _, description)| acp::AvailableCommand::new(name, description))
        .collect()
    }

    /// Whether `/name` is one of agentZ's own commands this thread offers now.
    fn is_own_command(&self, name: &str, cx: &App) -> bool {
        self.own_commands(cx)
            .iter()
            .any(|command| command.name == name)
    }

    /// `/fork`, `/secret` and `/terminal` run as they're picked: they take nothing after them.
    /// Whether `name` was one of them.
    fn run_own_command(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        let run: fn(&mut Self, &mut Context<Self>) = match name {
            FORK_COMMAND => Self::fork_last_reply,
            SECRET_COMMAND => Self::add_secret,
            TERMINAL_COMMAND => |this, cx| this.open_terminal(None, cx),
            _ => return false,
        };
        if !self.is_own_command(name, cx) {
            return false;
        }
        self.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        run(self, cx);
        cx.notify();
        true
    }

    #[cfg(test)]
    pub(crate) fn run_command_for_test(&mut self, name: &str, cx: &mut Context<Self>) {
        assert!(self.run_own_command(name, cx), "/{name} is offered");
    }

    /// The `/name` being typed at the start of the message, folded for search, while its menu
    /// isn't dismissed.
    fn command_query(&self, cx: &App) -> Option<String> {
        let text = self.composer.read(cx).text();
        if self.command_menu_dismissed_for.as_ref() == Some(text) {
            return None;
        }
        let query = text.strip_prefix('/')?;
        (!query.contains(char::is_whitespace)).then(|| fold_search_text(query))
    }

    /// The commands matching a `/name` being typed at the start of the message: agentZ's own,
    /// then the agent's.
    pub(super) fn matching_commands(&self, cx: &App) -> Vec<acp::AvailableCommand> {
        let Some(query) = self.command_query(cx) else {
            return Vec::new();
        };
        let matches = |command: &acp::AvailableCommand| command.name.search_starts_with(&query);
        let mut commands = self.own_commands(cx);
        commands.retain(matches);
        commands.extend(
            self.thread
                .read(cx)
                .available_commands()
                .iter()
                .filter(|command| matches(command))
                .cloned(),
        );
        commands
    }

    /// Whether [`Self::matching_commands`] has any, asked a few times a frame: an agent can
    /// have a hundred commands, which aren't copied for it.
    pub(super) fn has_matching_commands(&self, cx: &App) -> bool {
        let Some(query) = self.command_query(cx) else {
            return false;
        };
        let matches = |command: &acp::AvailableCommand| command.name.search_starts_with(&query);
        self.thread
            .read(cx)
            .available_commands()
            .iter()
            .any(matches)
            || self.own_commands(cx).iter().any(matches)
    }

    /// `/btw <question>`: the question, when the message is agentZ's `/btw` (an empty one for
    /// `/btw` alone), and the thread can start a subchat.
    fn btw_question(&self, text: &str, cx: &App) -> Option<String> {
        let rest = text.trim().strip_prefix('/')?.strip_prefix(BTW_COMMAND)?;
        if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            return None;
        }
        self.is_own_command(BTW_COMMAND, cx)
            .then(|| rest.trim().to_string())
    }

    pub(super) fn select_next_command(
        &mut self,
        _: &menu::SelectNext,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mention_query.is_some() {
            let count = self.mention_matches.len().max(1);
            self.mention_index = (self.mention_index + 1) % count;
            cx.notify();
            return;
        }
        let count = self.matching_commands(cx).len();
        if count == 0 {
            cx.propagate();
            return;
        }
        self.command_menu_index = (self.command_menu_index + 1) % count;
        cx.notify();
    }

    pub(super) fn select_previous_command(
        &mut self,
        _: &menu::SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mention_query.is_some() {
            let count = self.mention_matches.len().max(1);
            self.mention_index = self.mention_index.checked_sub(1).unwrap_or(count - 1);
            cx.notify();
            return;
        }
        let count = self.matching_commands(cx).len();
        if count == 0 {
            cx.propagate();
            return;
        }
        self.command_menu_index = self.command_menu_index.checked_sub(1).unwrap_or(count - 1);
        cx.notify();
    }

    /// Whether [`Self::accept_slash_command`] has something to take: a mention, a command, the
    /// suggested prompt or the login's card.
    pub(super) fn has_something_to_accept(&self, cx: &App) -> bool {
        (self.mention_query.is_some() && !self.mention_matches.is_empty())
            || !self.matching_commands(cx).is_empty()
            || self.offered_prompt_suggestion(cx).is_some()
            || self.shows_login_card(cx)
    }

    /// Whether the login's card is in the thread's middle, where Tab goes.
    pub(super) fn shows_login_card(&self, cx: &App) -> bool {
        self.needs_login(cx) && self.thread.read(cx).entries().is_empty()
    }

    pub(super) fn accept_slash_command(
        &mut self,
        _: &AcceptSlashCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mention_query.is_some() && !self.mention_matches.is_empty() {
            self.accept_mention(self.mention_index, cx);
            return;
        }
        let commands = self.matching_commands(cx);
        match commands.get(
            self.command_menu_index
                .min(commands.len().saturating_sub(1)),
        ) {
            Some(command) => {
                let name = command.name.clone();
                self.accept_command(&name, cx);
            }
            None if self.accept_prompt_suggestion(cx) => {}
            None if self.shows_login_card(cx) => {
                window.focus(&self.login.focus_handle(cx), cx);
                window.focus_next_in_scope(true, cx);
                // An agent that offers no way to log in has nothing there to take the keys.
                if self.login.focus_handle(cx).is_focused(window) {
                    window.focus(&self.composer.focus_handle(cx), cx);
                }
            }
            None => cx.propagate(),
        }
    }

    pub(super) fn accept_command(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.run_own_command(name, cx) {
            return;
        }
        let text = format!("/{name} ");
        self.composer
            .update(cx, |composer, cx| composer.set_text(text, cx));
        cx.notify();
    }

    /// Whether the agent needs a login before it takes messages.
    pub(super) fn needs_login(&self, cx: &App) -> bool {
        self.thread.read(cx).status() == &ConnectionStatus::AuthRequired
    }

    pub(super) fn send(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.mention_query.is_some() && !self.mention_matches.is_empty() {
            self.accept_mention(self.mention_index, cx);
            return;
        }
        if self.send_after_dictation(cx) {
            return;
        }
        if self.steer_next_queued_message(window, cx) {
            return;
        }
        self.send_message(cx);
        // The tap on Send puts a phone's keyboard away, so the box goes back to its one line
        // with it rather than at the next touch, moving what that touch is on.
        if self.composer.read(cx).plain_text().trim().is_empty() {
            self.put_phone_keyboard_away(window, cx);
        }
    }

    /// The key that queued a message, pressed again in the focused, empty composer, steers the
    /// message next in the queue: nothing else could be meant by it. A message already
    /// steering is left alone, since steering it again would stop it.
    fn steer_next_queued_message(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.is_archived
            || !self.composer.focus_handle(cx).is_focused(window)
            || !self.composer.read(cx).plain_text().trim().is_empty()
        {
            return false;
        }
        let thread = self.thread.read(cx);
        if !thread.is_working() || thread.state.steering_queued {
            return false;
        }
        let Some(next) = thread.state.queued_messages.first() else {
            return false;
        };
        let id = next.id;
        // One this app queued is with the server in a moment; it steers once there.
        if thread.pending_queued(id).is_some() {
            return false;
        }
        self.list_state.scroll_to_end();
        self.thread
            .update(cx, |thread, cx| thread.steer_queued_message(id, cx));
        true
    }

    pub(crate) fn send_message(&mut self, cx: &mut Context<Self>) {
        // This thread is about to go: the message goes from the one made in its place.
        if self.replacing.is_some() {
            self.send_once_remade(cx);
            return;
        }
        // While the machine switches routes, Send waits for it (`design/connections`, 6 A).
        if self.client.read(cx).is_switching() {
            self.send_when_connected = true;
            cx.notify();
            return;
        }
        if !self.client.read(cx).is_online() || self.needs_login(cx) {
            return;
        }
        // As Zed waits for its mentions to load: the message goes once its files are there.
        if !self.uploads.is_empty() {
            self.send_after_uploads = true;
            return;
        }
        let commands = self.matching_commands(cx);
        if let Some(command) = commands.get(
            self.command_menu_index
                .min(commands.len().saturating_sub(1)),
        ) {
            let name = command.name.clone();
            // As in Zed, one typed in full that takes no words is sent. agentZ's own run or
            // take their words in `accept_command`.
            let is_whole = command.input.is_none()
                && self.composer.read(cx).text().strip_prefix('/') == Some(name.as_str())
                && !self.is_own_command(&name, cx);
            if !is_whole {
                self.accept_command(&name, cx);
                return;
            }
        }
        let text = self.composer.read(cx).plain_text();
        if text.trim().is_empty() {
            return;
        }
        // `/btw` asks in a subchat beside the thread, which keeps working
        // (`design/thread-panel-2`, topic 6 A): the subchat opens with the question sent.
        if let Some(question) = self.btw_question(&text, cx) {
            // One is still being made: the question stays until it can be asked.
            if self.creating_subchat.is_some() {
                return;
            }
            let asked = self.held_draft(cx);
            self.composer
                .update(cx, |composer, cx| composer.set_text("", cx));
            self.new_subchat((!question.is_empty()).then_some(question), Some(asked), cx);
            return;
        }
        // `/fork` or `/secret` typed out, or completed and sent.
        if let Some(name) = text.trim().strip_prefix('/')
            && self.run_own_command(name, cx)
        {
            return;
        }
        // As in Zed, `/login` and `/logout` bring up the agent's login methods, unless the agent
        // has its own `/logout`, which may need to reset its state.
        let trimmed = text.trim();
        if trimmed == "/login" || trimmed == "/logout" {
            let thread = self.thread.read(cx);
            let can_login = !thread.auth_methods().is_empty();
            let agent_handles_logout = trimmed == "/logout"
                && thread
                    .available_commands()
                    .iter()
                    .any(|command| command.name == "logout");
            if can_login && !agent_handles_logout {
                self.composer
                    .update(cx, |composer, cx| composer.set_text("", cx));
                self.thread
                    .update(cx, |thread, cx| thread.reauthenticate(cx));
                return;
            }
        }
        if !self.marked_chips.is_empty() {
            self.forget_removed_mentions(cx);
            for (chip, marked) in std::mem::take(&mut self.marked_chips) {
                self.draw_marked_image(chip, marked, cx);
            }
            if !self.uploads.is_empty() {
                self.send_after_uploads = true;
                return;
            }
        }
        let prompt = self.composer_prompt(cx);
        // An edit's composer empties once the edit has gone.
        if self.editing.is_some() {
            self.attachment_error = None;
            self.send_edit(prompt, cx);
            return;
        }
        if let Some(id) = self.editing_queued_message(cx) {
            let edit = self.held_draft(cx);
            self.composer
                .update(cx, |composer, cx| composer.set_text("", cx));
            self.attachment_error = None;
            self.editing_queued = None;
            self.send_queued_edit(id, prompt, edit, cx);
            cx.notify();
            return;
        }
        self.editing_queued = None;
        // The mentions stay, so undo brings the message back whole, as in Zed.
        self.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        self.attachment_error = None;
        self.send_prompt(prompt, cx);
    }

    /// Sends the agent's own compact command, as typing `/compact` does.
    pub(super) fn compact_context(&mut self, cx: &mut Context<Self>) {
        if !self.client.read(cx).is_online() || self.needs_login(cx) {
            return;
        }
        self.send_prompt(PromptPart::text("/compact"), cx);
    }

    fn send_prompt(&mut self, prompt: Vec<PromptPart>, cx: &mut Context<Self>) {
        self.forget_failed_move(cx);
        // Messages typed while the agent works wait in the queue the server keeps, which
        // sends them one at a time as each turn ends, like Zed's.
        let thread = self.thread.read(cx);
        // The first message waits for the thread's new worktree or pasture; the next ones
        // wait behind it.
        if thread.is_working()
            || !thread.state.queued_messages.is_empty()
            || !thread.state.steering_messages.is_empty()
            || thread.workspace_setup().is_some()
        {
            self.queue_expanded = true;
            self.thread
                .update(cx, |thread, cx| thread.queue_message(prompt, cx));
            cx.notify();
            return;
        }
        self.list_state.scroll_to_end();
        self.thread.update(cx, |thread, cx| thread.send(prompt, cx));
    }

    pub(super) fn stop(&mut self, _: &menu::Cancel, window: &mut Window, cx: &mut Context<Self>) {
        // t3code's: Escape cancels a dictation before anything else.
        if self.cancel_dictation(cx) {
            return;
        }
        if let Some(query) = &self.mention_query {
            self.mention_dismissed_at = Some(query.at);
            self.mention_query = None;
            cx.notify();
            return;
        }
        if self.has_matching_commands(cx) {
            self.command_menu_dismissed_for = Some(self.composer.read(cx).text().clone());
            cx.notify();
            return;
        }
        // Zed's: Escape in the message editor closes the search before it stops the turn.
        if self.close_find(window, cx) {
            return;
        }
        if self.dismiss_prompt_suggestion(cx) {
            return;
        }
        if self.cancel_edit(cx) {
            return;
        }
        if self.cancel_queued_edit(cx) {
            return;
        }
        if self.go_back_on_escape(cx) {
            return;
        }
        self.stop_turn(cx);
    }
}
