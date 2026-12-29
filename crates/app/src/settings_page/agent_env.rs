//! An agent's Environment tab: the variables Shared or an account runs the agent with, edited a
//! row at a time and saved as they change, a moment after the last letter.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use agentz_protocol::accounts::SharedAccountSection;
use agentz_protocol::agents::AgentId;
use agentz_protocol::withheld::{ValuesOf, is_stand_in};
use gpui::{AnyElement, App, Context, Entity, Focusable as _, Subscription, Task, Window};
use text_input::{TextInput, TextInputEvent};
use ui::{Tooltip, prelude::*};

use super::agent_defaults::accounts_own_note;
use super::agent_panel::{AccountView, AgentTab, env_follows, offers_shared};
use super::mistakes::{Mistake, mistake_in};
use super::rows::{render_empty_row, render_section, render_section_with_actions};
use super::setting_values::WITHHELD_PLACEHOLDER;
use super::{SettingsPage, sharing};
use crate::controls::{error_line, text_field};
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
        row.subscriptions = vec![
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
                .as_ref()
                .map(|shared| shared.env.clone())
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
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        panel.env_view = view;
        panel.env_follows = follows;
        panel.env_known = env_of(&rows, cx);
        panel.env_rows = rows;
        if panel.tab == AgentTab::Environment {
            let of = match view {
                AccountView::Shared => ValuesOf::SharedAccounts(agent_id),
                AccountView::Account(account) => ValuesOf::Account(agent_id, account),
            };
            self.read_values(&client, of, cx);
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

    /// Saves the panel's variables after a pause.
    pub(super) fn env_changed(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        let env = env_of(&panel.env_rows, cx);
        if env == panel.env_known {
            return;
        }
        panel.env_known = env.clone();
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
    pub(super) fn render_agent_env(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        const TITLE: &str = "Environment variables";
        let Some(panel) = self.agent_panel() else {
            return div().into_any_element();
        };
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
        let mut rows = render_variable_rows(
            "remove-env",
            &panel.env_rows,
            None,
            |this, index, cx| {
                if let Some(panel) = this.agent_panel_mut()
                    && index < panel.env_rows.len()
                {
                    panel.env_rows.remove(index);
                }
                this.save_env(cx);
            },
            window,
            cx,
        );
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
            .on_click(cx.listener(|this, _, window, cx| {
                let row = this.new_env_row("", "", cx);
                // So the new name can be typed straight away.
                window.focus(&row.key.focus_handle(cx), cx);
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
                div()
                    .debug_selector(|| "add-env".into())
                    .child(add)
                    .into_any_element(),
                cx,
            ))
            .child(note)
            .into_any_element()
    }
}

pub(super) struct EnvRow {
    pub(super) key: Entity<TextInput>,
    pub(super) value: Entity<TextInput>,
    /// The name whose value only the server has yet, and what stands for it.
    pub(super) withheld: Option<(String, String)>,
    /// What it does as it's typed in, which its owner sets.
    pub(super) subscriptions: Vec<Subscription>,
}

pub(super) fn new_text_input(placeholder: &str, text: &str, cx: &mut App) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::new(placeholder.to_string(), cx);
        input.set_text(text.to_string(), cx);
        input
    })
}

/// The variables the rows name. Rows without a name are skipped, and of two with one name the
/// first is kept: the other says so meanwhile, and a name typed on through another's (`PATH` to
/// `PATH_X`) changes nothing of it.
pub(super) fn env_of(rows: &[EnvRow], cx: &App) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for row in rows {
        let key = row.key.read(cx).text().trim().to_string();
        if !key.is_empty() {
            env.entry(key).or_insert_with(|| row.value(cx));
        }
    }
    env
}

pub(super) const VALUE_PLACEHOLDER: &str = "value";

pub(super) fn new_variable_row(key: &str, value: &str, cx: &mut App) -> EnvRow {
    let is_withheld = is_stand_in(value);
    let (placeholder, shown) = if is_withheld {
        (WITHHELD_PLACEHOLDER, "")
    } else {
        (VALUE_PLACEHOLDER, value)
    };
    EnvRow {
        key: new_text_input("NAME", key, cx),
        value: new_text_input(placeholder, shown, cx),
        withheld: is_withheld.then(|| (key.to_string(), value.to_string())),
        subscriptions: Vec::new(),
    }
}

/// Environment variables as `NAME = value` rows with × to remove each, or "No variables.": an
/// agent's Environment tab's and a custom agent's form's. `remove_id` names their ×.
pub(super) fn render_variable_rows(
    remove_id: &'static str,
    rows: &[EnvRow],
    mistake: Option<&Mistake>,
    on_remove: fn(&mut SettingsPage, usize, &mut Context<SettingsPage>),
    window: &Window,
    cx: &mut Context<SettingsPage>,
) -> Vec<AnyElement> {
    if rows.is_empty() {
        return vec![render_empty_row("No variables.")];
    }
    let field = |input: &Entity<TextInput>, is_invalid: bool, cx: &App| {
        text_field(input, is_invalid, window, cx)
            .font_buffer(cx)
            .text_size(rems_from_px(12_f32))
    };
    let mut names = HashSet::new();
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let name = row.key.read(cx).text().trim().to_string();
            let is_duplicate = !name.is_empty() && !names.insert(name);
            let mistake = mistake_in(mistake, &row.key, cx).filter(|_| !is_duplicate);
            v_flex()
                .px_4()
                .py_2()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .debug_selector(move || format!("{remove_id}-name-{index}"))
                                .w(px(180.))
                                .child(field(&row.key, is_duplicate || mistake.is_some(), cx)),
                        )
                        .child(Label::new("=").color(Color::Muted))
                        .child(div().flex_1().min_w_0().child(field(&row.value, false, cx)))
                        .child(
                            IconButton::new((remove_id, index), IconName::Close)
                                .icon_size(IconSize::Small)
                                .tooltip(Tooltip::text("Remove Variable"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    on_remove(this, index, cx);
                                    cx.notify();
                                })),
                        ),
                )
                .when(is_duplicate, |row| {
                    row.child(
                        div()
                            .debug_selector(move || format!("{remove_id}-duplicate-{index}"))
                            .child(error_line("Duplicate name")),
                    )
                })
                .children(
                    mistake.map(|message| {
                        error_line(message).debug_selector(|| "field-mistake".into())
                    }),
                )
                .into_any_element()
        })
        .collect()
}
