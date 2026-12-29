//! An agent's Environment tab: the variables Shared or an account runs the agent with, edited a
//! row at a time and saved as they change, a moment after the last letter.

use std::collections::BTreeMap;
use std::time::Duration;

use agentz_protocol::accounts::SharedAccountSection;
use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, Entity, Subscription, Task};
use text_input::{TextInput, TextInputEvent};
use ui::{Tooltip, prelude::*};

use super::agent_defaults::accounts_own_note;
use super::agent_panel::{AccountView, env_follows, offers_shared};
use super::rows::{render_section, render_section_with_actions};
use super::{SettingsPage, sharing};
use crate::server_client::ServerClient;

/// Typing saves a moment after the last change, as Settings › Instructions does, so the server
/// doesn't write its files at each letter and no agent starts with half a value.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(600);

/// The variables as typed and whose they are, so leaving the page or picking another account
/// still writes them there.
pub(super) struct PendingEnv {
    client: Entity<ServerClient>,
    agent_id: AgentId,
    view: AccountView,
    env: BTreeMap<String, String>,
    /// Dropping it calls the save off.
    save: Task<()>,
}

impl PendingEnv {
    fn write(self, cx: &mut App) -> Task<()> {
        self.client.update(cx, |client, cx| {
            self.view.update_settings(
                client,
                &self.agent_id,
                |settings| settings.env = self.env,
                cx,
            )
        });
        self.save
    }
}

impl SettingsPage {
    /// A variable on the Environment tab, saved as it's typed.
    fn new_env_row(&self, key: &str, value: &str, cx: &mut Context<Self>) -> EnvRow {
        let mut row = new_variable_row(key, value, cx);
        row._subscriptions = vec![
            cx.subscribe(&row.key, |this, _, _: &TextInputEvent, cx| {
                this.env_changed(cx)
            }),
            cx.subscribe(&row.value, |this, _, _: &TextInputEvent, cx| {
                this.env_changed(cx)
            }),
        ];
        row
    }

    /// The Environment tab's rows for the view's variables: Shared's, or what the account
    /// runs with.
    pub(super) fn view_env_rows(
        &self,
        client: &Entity<ServerClient>,
        agent_id: &AgentId,
        view: AccountView,
        cx: &mut Context<Self>,
    ) -> Vec<EnvRow> {
        let env = match view {
            AccountView::Shared => client
                .read(cx)
                .accounts(agent_id)
                .shared
                .map(|shared| shared.env)
                .unwrap_or_default(),
            AccountView::Account(account) => {
                client.read(cx).account_settings(agent_id, account).env
            }
        };
        env.iter()
            .map(|(key, value)| self.new_env_row(key, value, cx))
            .collect()
    }

    /// Shows the view's variables on the Environment tab, read again from its settings.
    pub(super) fn show_env(&mut self, view: AccountView, cx: &mut Context<Self>) {
        self.flush_env(cx);
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let client = panel.client(cx);
        let agent_id = panel.agent_id.clone();
        let follows = env_follows(&client.read(cx).accounts(&agent_id), view);
        let rows = self.view_env_rows(&client, &agent_id, view, cx);
        if let Some(panel) = self.agent_panel_mut() {
            panel.env_view = view;
            panel.env_follows = follows;
            panel.env_rows = rows;
        }
        cx.notify();
    }

    /// Writes the panel's variables to their account's settings now.
    pub(super) fn save_env(&mut self, cx: &mut Context<Self>) {
        self.env_changed(cx);
        self.flush_env(cx);
    }

    /// Writes what was typed and not saved yet.
    pub(super) fn flush_env(&mut self, cx: &mut App) {
        if let Some(pending) = self.pending_env.take() {
            drop(pending.write(cx));
        }
    }

    /// Saves the panel's variables after a pause; rows without a name are skipped.
    pub(super) fn env_changed(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let env: BTreeMap<String, String> = panel
            .env_rows
            .iter()
            .filter_map(|row| {
                let key = row.key.read(cx).text().trim().to_string();
                (!key.is_empty()).then(|| (key, row.value.read(cx).text().to_string()))
            })
            .collect();
        let client = panel.client(cx);
        let agent_id = panel.agent_id.clone();
        let view = panel.env_view;
        self.pending_env = Some(PendingEnv {
            client,
            agent_id,
            view,
            env,
            save: cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SAVE_DEBOUNCE).await;
                this.update(cx, |this, cx| {
                    if let Some(pending) = this.pending_env.take() {
                        // This is that task, done but for this.
                        pending.write(cx).detach();
                    }
                })
                .ok();
            }),
        });
    }

    /// The variables the agent starts with, one row each.
    pub(super) fn render_agent_env(&self, cx: &mut Context<Self>) -> AnyElement {
        const TITLE: &str = "Environment Variables";
        let Some(panel) = self.agent_panel() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors().clone();
        let agent_name = panel.external.connection.read(cx).agent_name().clone();
        let accounts = panel.client(cx).read(cx).accounts(&panel.agent_id);
        let note = match panel.env_view {
            AccountView::Shared => {
                let mut note = format!(
                    "Passed to {agent_name} when it starts on an account that uses shared \
                     settings. Running threads pick them up after Reload Agent."
                );
                if let Some(own) = accounts_own_note(&accounts, SharedAccountSection::Environment) {
                    note.push(' ');
                    note.push_str(&own);
                }
                note
            }
            AccountView::Account(_) => {
                let starts = if accounts.listed().len() > 1 {
                    "when it starts on this account"
                } else {
                    "when it starts"
                };
                format!(
                    "Passed to {agent_name} {starts}. Running threads pick them up after Reload \
                     Agent."
                )
            }
        };
        let note = Label::new(note).size(LabelSize::Small).color(Color::Muted);
        let mut shared_row = None;
        if let AccountView::Account(account) = panel.env_view
            && offers_shared(&accounts)
        {
            let count = accounts
                .shared
                .as_ref()
                .map_or(0, |shared| shared.env.len());
            let row = self.render_use_shared_account_row(
                &accounts,
                account,
                SharedAccountSection::Environment,
                sharing::count_summary(count, "shared variable", "shared variables"),
                cx,
            );
            if !accounts.sets_own(account, SharedAccountSection::Environment) {
                return v_flex()
                    .gap_2()
                    .child(render_section(TITLE, vec![row], cx))
                    .child(note)
                    .into_any_element();
            }
            shared_row = Some(row);
        }
        let input_box = |input: Entity<TextInput>| {
            div()
                .h(px(28.))
                .px_2()
                .flex()
                .items_center()
                .overflow_hidden()
                .rounded_md()
                .border_1()
                .border_color(colors.border)
                .bg(colors.editor_background)
                .child(input)
        };
        let mut rows: Vec<AnyElement> = panel
            .env_rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                h_flex()
                    .px_4()
                    .py_2()
                    .gap_2()
                    .child(div().w(px(180.)).child(input_box(row.key.clone())))
                    .child(Label::new("=").color(Color::Muted))
                    .child(div().flex_1().min_w_0().child(input_box(row.value.clone())))
                    .child(
                        IconButton::new(("remove-env", index), IconName::Close)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text("Remove Variable"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(panel) = this.agent_panel_mut()
                                    && index < panel.env_rows.len()
                                {
                                    panel.env_rows.remove(index);
                                }
                                this.save_env(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        if rows.is_empty() {
            rows.push(
                div()
                    .px_4()
                    .py_3()
                    .child(Label::new("No variables.").color(Color::Muted))
                    .into_any_element(),
            );
        }
        rows.splice(0..0, shared_row);
        let add = Button::new("add-env", "Add Variable")
            .style(ButtonStyle::Subtle)
            .label_size(LabelSize::Small)
            .color(Color::Muted)
            .start_icon(
                Icon::new(IconName::Plus)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let row = this.new_env_row("", "", cx);
                if let Some(panel) = this.agent_panel_mut() {
                    panel.env_rows.push(row);
                }
                cx.notify();
            }));
        v_flex()
            .gap_2()
            .child(render_section_with_actions(
                TITLE,
                rows,
                add.into_any_element(),
                cx,
            ))
            .child(note)
            .into_any_element()
    }
}

pub(super) struct EnvRow {
    pub(super) key: Entity<TextInput>,
    pub(super) value: Entity<TextInput>,
    _subscriptions: Vec<Subscription>,
}

pub(super) fn new_text_input(placeholder: &str, text: &str, cx: &mut App) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::new(placeholder.to_string(), cx);
        input.set_text(text.to_string(), cx);
        input
    })
}

pub(super) fn new_variable_row(key: &str, value: &str, cx: &mut App) -> EnvRow {
    EnvRow {
        key: new_text_input("NAME", key, cx),
        value: new_text_input("value", value, cx),
        _subscriptions: Vec::new(),
    }
}
