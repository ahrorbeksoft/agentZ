//! The cards agentZ's server raises on a thread for the user (`design/agent-control-everything`
//! topics 2–6), drawn like the elicitation card: a change to allow (a shield, what it
//! changes a line each, then dim "You asked: …", with Deny and Allow on Zed's keys), an
//! account to sign in here (which becomes the Login round's card over the card's own login
//! session), an MCP server's page to sign in at, and a device to pair (whose code only the
//! app that allowed it shows). Every app showing the thread shows the card; the first
//! answer wins, and an answered card folds to a line under the row that raised it.

mod kinds;

use agentz_protocol::Response;
use agentz_protocol::network::{NetworkResponse, PairingOffer};
use agentz_protocol::thread::{SetupAnswer, SetupCard, SetupKind};
use gpui::{AnyElement, App, Context, Entity, SharedString, Task, Window};
use text_input::TextInput;
use ui::prelude::*;

use crate::agent_login::{AgentLogin, LoginLayout};
use crate::answer_line::{AnswerMark, answer_line};
use crate::controls::CONTROL_TEXT_SIZE;
use crate::project_store::ThreadStatus;
use crate::status_marks::render_status_icon;
use crate::thread_entity::AgentThread;

/// Keeps one view per open card on the thread, in its order, keeping each one's state (the
/// login it follows, the code it shows) while the card stays open. `asker` heads each card
/// when it shows outside its own thread (a subthread's, in its parent).
pub(crate) fn sync_setup_cards(
    views: &mut Vec<Entity<SetupCardView>>,
    thread: &Entity<AgentThread>,
    asker: Option<SharedString>,
    cx: &mut App,
) {
    let cards: Vec<SetupCard> = thread
        .read(cx)
        .state
        .setup_cards
        .iter()
        .filter(|card| card.outcome.is_none())
        .cloned()
        .collect();
    let mut previous: Vec<Entity<SetupCardView>> = std::mem::take(views);
    for card in cards {
        let view = match previous
            .iter()
            .position(|view| view.read(cx).card.id == card.id)
        {
            Some(index) => {
                let view = previous.remove(index);
                view.update(cx, |view, cx| view.set_card(card, asker.clone(), cx));
                view
            }
            None => {
                let thread = thread.clone();
                let asker = asker.clone();
                cx.new(|cx| SetupCardView::new(thread, card, asker, cx))
            }
        };
        views.push(view);
    }
}

/// The login a card follows once the user chose Sign In: the card's own login session,
/// shown as the Login round's rows.
struct CardLogin {
    session: u64,
    /// Kept for the session's page, which the web app's paste-back names.
    connection: Entity<AgentThread>,
    login: Entity<AgentLogin>,
}

pub struct SetupCardView {
    thread: Entity<AgentThread>,
    card: SetupCard,
    /// Who asks, when the card shows outside the thread that raised it.
    asker: Option<SharedString>,
    login: Option<CardLogin>,
    /// The pairing's code, only in the app that allowed it.
    offer: Option<PairingOffer>,
    /// An answer is on its way; the buttons wait for it.
    answering: bool,
    /// Why the last answer didn't go through.
    answer_error: Option<SharedString>,
    /// The web app's paste-back of the address a browser login ended on.
    paste: Entity<TextInput>,
    /// The page's whole address, folded behind its host.
    shows_address: bool,
    _answer: Task<()>,
}

impl SetupCardView {
    /// What the card is waiting for, as the thread's own status has it.
    pub(crate) fn status(&self) -> ThreadStatus {
        if self.card.kind.asks_approval() {
            ThreadStatus::PendingApproval
        } else {
            ThreadStatus::AwaitingInput
        }
    }

    fn new(
        thread: Entity<AgentThread>,
        card: SetupCard,
        asker: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let paste = cx.new(|cx| TextInput::new("http://localhost:…/callback?code=…", cx));
        let mut this = Self {
            thread,
            card,
            asker,
            login: None,
            offer: None,
            answering: false,
            answer_error: None,
            paste,
            shows_address: false,
            _answer: Task::ready(()),
        };
        this.follow_login(cx);
        this
    }

    fn set_card(&mut self, card: SetupCard, asker: Option<SharedString>, cx: &mut Context<Self>) {
        if self.asker != asker {
            self.asker = asker;
            cx.notify();
        }
        if self.card == card {
            return;
        }
        self.card = card;
        // A pairing that ended (its code expired, or another app answered) shows no code.
        if matches!(self.card.kind, SetupKind::Pairing { started: false, .. }) {
            self.offer = None;
        }
        self.follow_login(cx);
        cx.notify();
    }

    /// Follows the card's login session once it has one, as the Login round's card.
    fn follow_login(&mut self, cx: &mut Context<Self>) {
        let SetupKind::Login {
            agent_id,
            account_name,
            session: Some(session),
            ..
        } = &self.card.kind
        else {
            self.login = None;
            return;
        };
        if self
            .login
            .as_ref()
            .is_some_and(|login| login.session == *session)
        {
            return;
        }
        let session = *session;
        let client = self.thread.read(cx).client().clone();
        let agent_name = self.thread.read(cx).agent_name().clone();
        let agent_name = match &self.card.kind {
            SetupKind::Login { name, .. } => SharedString::from(name.clone()),
            _ => agent_name,
        };
        let connection =
            cx.new(|cx| AgentThread::follow_card_login(client, session, agent_name, cx));
        let agent_id = agent_id.clone();
        let account_name = SharedString::from(account_name.clone());
        let login = cx.new(|cx| {
            let mut login =
                AgentLogin::new(connection.clone(), LoginLayout::Rows, Some(agent_id), cx);
            login.set_account(Some(account_name), cx);
            login
        });
        self.login = Some(CardLogin {
            session,
            connection,
            login,
        });
    }

    /// Whether Zed's Allow and Deny keys answer this card: a change to allow.
    pub(crate) fn takes_keys(&self) -> bool {
        matches!(self.card.kind, SetupKind::Confirm { .. })
    }

    /// Sends the user's answer; a pairing's Allow comes back with its code.
    pub(crate) fn answer(&mut self, answer: SetupAnswer, cx: &mut Context<Self>) {
        if self.answering {
            return;
        }
        // Zed's Allow Always key on a card that can't be always allowed.
        if answer == SetupAnswer::AlwaysAllow
            && !matches!(
                self.card.kind,
                SetupKind::Confirm {
                    can_always_allow: true,
                    ..
                }
            )
        {
            return;
        }
        let Some(response) = self
            .thread
            .read(cx)
            .answer_setup_card(self.card.id, answer, cx)
        else {
            return;
        };
        self.answering = true;
        self.answer_error = None;
        if answer != SetupAnswer::Allow {
            self.offer = None;
        }
        cx.notify();
        self._answer = cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| {
                this.answering = false;
                match response {
                    Ok(Response::Network(NetworkResponse::Pairing(offer))) => {
                        this.offer = Some(offer)
                    }
                    Ok(_) => {}
                    Err(error) => this.answer_error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            })
            .ok();
        });
    }

    /// The web app's paste-back: the server replays the address on the agent's machine.
    fn complete_login(&mut self, cx: &mut Context<Self>) {
        let address = self.paste.read(cx).plain_text();
        if address.trim().is_empty() || self.answering {
            return;
        }
        let Some(response) = self
            .thread
            .read(cx)
            .complete_setup_login(self.card.id, address, cx)
        else {
            return;
        };
        self.answering = true;
        self.answer_error = None;
        cx.notify();
        self._answer = cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| {
                this.answering = false;
                if let Err(error) = response {
                    this.answer_error = Some(format!("{error:#}").into());
                }
                cx.notify();
            })
            .ok();
        });
    }

    /// The machine the card acts on, when it isn't the thread's own.
    fn other_machine(&self, cx: &App) -> Option<String> {
        let client = self.thread.read(cx).client().read(cx);
        (client.hostname() != Some(self.card.machine.as_str()) && !self.card.machine.is_empty())
            .then(|| self.card.machine.clone())
    }
}

impl Render for SetupCardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let id = self.card.id;
        let heading = kinds::heading(&self.card, cx);
        // Who asks heads a card outside its thread, with what it asks under it.
        let (title, heading) = match &self.asker {
            Some(asker) => (format!("{asker} asks"), Some(heading)),
            None => (heading, None),
        };
        let other_machine = self.other_machine(cx);
        v_flex()
            .debug_selector(move || format!("setup-card-{id}"))
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.panel_background)
            .overflow_hidden()
            .child(
                h_flex()
                    .px(px(14.))
                    .py(px(10.))
                    .gap_2()
                    .child(render_status_icon(self.status()))
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(title)
                                .size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
                                .truncate(),
                        ),
                    )
                    .children(other_machine.map(|machine| {
                        div()
                            .debug_selector(move || format!("setup-card-machine-{id}"))
                            .flex_none()
                            .child(
                                Label::new(format!("on {machine}"))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            )
                    })),
            )
            .children(heading.map(|heading| {
                div().px(px(14.)).pb_1().child(
                    Label::new(heading)
                        .size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
                        .weight(gpui::FontWeight::MEDIUM),
                )
            }))
            .child(self.render_body(window, cx))
            .child(self.render_footer(window, cx))
    }
}

/// The line an answered card folds to, under the row that raised it.
pub(crate) fn render_setup_outcome(card: &SetupCard, cx: &App) -> Option<AnyElement> {
    let outcome = card.outcome.clone()?;
    let id = card.id;
    let mark = outcome_mark(&outcome);
    let outcome = crate::privacy::mask_emails_in(&outcome, cx);
    Some(
        // As far in as the row, whose own answers have the same line.
        div()
            .mx_5()
            .child(
                answer_line(mark, outcome, None, cx)
                    .debug_selector(move || format!("setup-card-outcome-{id}")),
            )
            .into_any_element(),
    )
}

/// The mark for the server's words (`agentz_server`'s `server/tools/setup.rs`): a yes says what
/// it did ("You allowed it", "Logged in to Codex as Work").
fn outcome_mark(outcome: &str) -> AnswerMark {
    match outcome {
        "You allowed it from now on" => AnswerMark::FromNowOn,
        "You denied it" | "You chose Not Now" | "You cancelled it" => AnswerMark::No,
        "Not answered" => AnswerMark::Ended,
        _ => AnswerMark::Yes,
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::thread::{SetupCard, SetupKind};

    use super::{AnswerMark, kinds, outcome_mark};
    use crate::app_settings::AppSettingsStore;

    /// The server names an account by its email: a card, on the screen for a while, hides it
    /// as every other place does.
    #[gpui::test]
    fn privacy_mode_hides_a_cards_emails(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(|settings| settings.privacy_mode = true, cx)
            });
            let card = SetupCard {
                id: 1,
                after_entry: 0,
                machine: String::new(),
                because: String::new(),
                kind: SetupKind::Confirm {
                    title: "Log Codex's account sam@example.com out".into(),
                    lines: Vec::new(),
                    can_always_allow: true,
                },
                outcome: None,
            };
            assert_eq!(
                kinds::heading(&card, cx),
                "Log Codex's account s•m@example.com out"
            );
        });
    }

    /// Every outcome the server gives a card, in its words (`server/tools/setup.rs`).
    #[test]
    fn marks_what_the_user_answered() {
        for (outcome, mark) in [
            ("You allowed it", AnswerMark::Yes),
            ("Logged in to Codex as Work", AnswerMark::Yes),
            ("You allowed it from now on", AnswerMark::FromNowOn),
            ("You denied it", AnswerMark::No),
            ("You chose Not Now", AnswerMark::No),
            ("You cancelled it", AnswerMark::No),
            ("Not answered", AnswerMark::Ended),
        ] {
            assert_eq!(outcome_mark(outcome), mark, "{outcome}");
        }
    }
}
