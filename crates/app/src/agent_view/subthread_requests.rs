//! What this thread's subthreads, at any depth, need from the user, asked and answered at the
//! conversation's end as the thread's own requests are: a permission or a plan to approve, a
//! question or a form, a change to agentZ to allow, and a secret. One of the agent's own
//! subagents asks for permission in the thread whose agent runs it, so its request shows
//! beside them. The subthread's line in its card says what it waits for (`subthread_card.rs`).

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, PermissionRequest, ToolCall};
use gpui::{AnyElement, App, ClickEvent, Context, Entity, Subscription, Window};
use markdown::{Markdown, MarkdownElement};
use projects::ThreadId;
use ui::{ScrollAxes, prelude::*};

use crate::elicitation_card::{ElicitationCard, sync_elicitation_cards};
use crate::secret_card::{SecretCard, sync_secret_cards};
use crate::setup_card::{SetupCardView, sync_setup_cards};
use crate::subthread_rows::wants_other_place;
use crate::subthread_state::SubthreadState;
use crate::thread_entity::AgentThread;
use crate::tool_calls::{ToolCallKind, commands};

use super::rendered_markdown::{opens_in_browser, prose_style};
use super::subthread_card::{render_line, wanted_line};
use super::tool_call::is_plan;
use super::{AgentView, with_scrollbar};

/// A subthread that waits for the user, followed where it works: a task delegated to another
/// machine asks there.
pub(super) struct AskingSubthread {
    thread: Entity<AgentThread>,
    questions: Vec<Entity<ElicitationCard>>,
    setup_cards: Vec<Entity<SetupCardView>>,
    secret_cards: Vec<Entity<SecretCard>>,
    /// The plans it asks to approve, by their tool call.
    plans: Vec<(acp::ToolCallId, Entity<Markdown>, Subscription)>,
    _subscription: Subscription,
}

impl AskingSubthread {
    pub(super) fn thread(&self) -> &Entity<AgentThread> {
        &self.thread
    }

    /// The questions waiting for an answer. A login's belong to the login, not to the
    /// conversation.
    pub(super) fn waiting_questions<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = &'a Entity<ElicitationCard>> {
        self.questions.iter().filter(|card| {
            let card = card.read(cx);
            card.is_waiting() && !card.is_for_request()
        })
    }

    pub(super) fn setup_cards(&self) -> &[Entity<SetupCardView>] {
        &self.setup_cards
    }

    pub(super) fn secret_cards(&self) -> &[Entity<SecretCard>] {
        &self.secret_cards
    }
}

/// A permission one of the subthreads waits for.
struct AskedPermission {
    /// The subthread that asks, which this machine may not know for an agent's own subagent.
    subthread: Option<ThreadId>,
    asker: SharedString,
    /// The thread the request is answered in: the subthread's own, or for one of its agent's
    /// subagents this one.
    thread: Entity<AgentThread>,
    request: PermissionRequest,
    /// The step it's for, once here whole.
    tool_call: Option<ToolCall>,
}

/// The step `request` is for, by its entry.
pub(super) fn requested_call<'a>(
    thread: &'a AgentThread,
    request: &PermissionRequest,
) -> Option<(usize, &'a ToolCall)> {
    thread
        .entries()
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, entry)| match entry {
            Entry::ToolCall(tool_call) if tool_call.id == request.tool_call_id => {
                Some((index, tool_call))
            }
            _ => None,
        })
}

fn is_cut_short(thread: &AgentThread, entry: usize) -> bool {
    thread.elided(entry).is_some_and(|elided| !elided.complete)
}

impl AgentView {
    /// Follows the subthreads that wait for the user, and stops following those that no
    /// longer do.
    pub(super) fn sync_asking_subthreads(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let asking: Vec<ThreadId> = store
            .thread_and_subthreads(self.thread_id)
            .into_iter()
            .skip(1)
            .filter(|thread_id| {
                store
                    .thread(*thread_id)
                    .and_then(|thread| SubthreadState::of(store, thread))
                    == Some(SubthreadState::NeedsYou)
            })
            .collect();
        let followed = self.asking_subthreads.len();
        self.asking_subthreads
            .retain(|thread_id, _| asking.contains(thread_id));
        if self.asking_subthreads.len() < followed {
            self.remeasure_tail();
        }
        for thread_id in asking {
            if !self.asking_subthreads.contains_key(&thread_id) {
                let Some(subthread) = self.store.read(cx).thread(thread_id) else {
                    continue;
                };
                let (client, working_thread) = self.working_thread(subthread, cx);
                let thread = AgentThread::shared(&client, working_thread, cx);
                let subscription = cx.observe(&thread, move |this, _, cx| {
                    this.sync_asking_subthread(thread_id, cx);
                    cx.notify();
                });
                self.asking_subthreads.insert(
                    thread_id,
                    AskingSubthread {
                        thread,
                        questions: Vec::new(),
                        setup_cards: Vec::new(),
                        secret_cards: Vec::new(),
                        plans: Vec::new(),
                        _subscription: subscription,
                    },
                );
            }
            // Its title may have changed.
            self.sync_asking_subthread(thread_id, cx);
        }
    }

    fn sync_asking_subthread(&mut self, thread_id: ThreadId, cx: &mut Context<Self>) {
        let asker: SharedString = self
            .store
            .read(cx)
            .thread(thread_id)
            .map(|thread| thread.title.clone())
            .unwrap_or_default()
            .into();
        let Some(asking) = self.asking_subthreads.get_mut(&thread_id) else {
            return;
        };
        let thread = asking.thread.clone();
        sync_elicitation_cards(&mut asking.questions, &thread, Some(asker.clone()), cx);
        sync_setup_cards(&mut asking.setup_cards, &thread, Some(asker.clone()), cx);
        sync_secret_cards(&mut asking.secret_cards, &thread, Some(asker), cx);

        let mut plans: Vec<(acp::ToolCallId, String)> = Vec::new();
        let mut cut_short: Vec<usize> = Vec::new();
        let read = thread.read(cx);
        for request in &read.state.permission_requests {
            let Some((entry, tool_call)) = requested_call(read, request) else {
                continue;
            };
            if is_plan(tool_call) {
                plans.push((tool_call.id.clone(), tool_call.text.join("\n\n")));
            }
            if is_cut_short(read, entry) {
                cut_short.push(entry);
            }
        }
        asking
            .plans
            .retain(|(kept, ..)| plans.iter().any(|(id, _)| id == kept));
        for (id, text) in plans {
            match asking.plans.iter().find(|(kept, ..)| *kept == id) {
                Some((_, markdown, _)) => markdown.update(cx, |markdown, cx| {
                    if markdown.source().as_ref() != text {
                        markdown.replace(text, cx);
                    }
                }),
                None => {
                    let markdown = cx.new(|cx| Markdown::new(text.into(), None, None, cx));
                    // It parses in the background, and the card grows with it.
                    let subscription = cx.observe(&markdown, |this, _, cx| {
                        this.remeasure_tail();
                        cx.notify();
                    });
                    asking.plans.push((id, markdown, subscription));
                }
            }
        }
        if !cut_short.is_empty() {
            thread.update(cx, |thread, cx| thread.fetch_bodies(cut_short, cx));
        }
        self.remeasure_tail();
    }

    /// The permissions the subthreads wait for: this thread's agent's own subagents', in the
    /// order they asked, then the others' in their order.
    fn asked_permissions(&self, cx: &App) -> Vec<AskedPermission> {
        let own_thread = self.thread.read(cx);
        // A step of an agent's own subagent is in its thread, not in the one that asks.
        let subagent_step = |subthread: Option<ThreadId>, request: &PermissionRequest| {
            let steps = self.asking_subthreads.get(&subthread?)?.thread.read(cx);
            let (entry, tool_call) = requested_call(steps, request)?;
            (!is_cut_short(steps, entry)).then(|| tool_call.clone())
        };
        let own = own_thread
            .state
            .permission_requests
            .iter()
            .filter_map(|request| {
                let card = request.subagent_card.as_ref()?;
                let call = own_thread.entries().iter().find_map(|entry| match entry {
                    Entry::ToolCall(tool_call) if &tool_call.id == card => Some(tool_call),
                    _ => None,
                })?;
                let asker = match ToolCallKind::of(call) {
                    ToolCallKind::Subagent(subagent) => subagent.description,
                    _ => call.title.clone(),
                };
                Some(AskedPermission {
                    subthread: call.subthread,
                    asker: asker.into(),
                    thread: self.thread.clone(),
                    tool_call: subagent_step(call.subthread, request),
                    request: request.clone(),
                })
            });
        let others = self
            .asking_subthreads
            .iter()
            .flat_map(|(thread_id, asking)| {
                let thread = asking.thread.read(cx);
                let asker: SharedString = self
                    .store
                    .read(cx)
                    .thread(*thread_id)
                    .map(|thread| thread.title.clone())
                    .unwrap_or_default()
                    .into();
                thread.state.permission_requests.iter().map(move |request| {
                    let tool_call = requested_call(thread, request)
                        .filter(|(entry, _)| !is_cut_short(thread, *entry))
                        .map(|(_, tool_call)| tool_call.clone());
                    AskedPermission {
                        subthread: Some(*thread_id),
                        asker: asker.clone(),
                        thread: asking.thread.clone(),
                        request: request.clone(),
                        tool_call,
                    }
                })
            });
        own.chain(others).collect()
    }

    /// Whether a subthread waits for the user here, for the waiting pill.
    pub(super) fn has_subthread_request(&self, cx: &App) -> bool {
        self.thread
            .read(cx)
            .state
            .permission_requests
            .iter()
            .any(|request| request.subagent_card.is_some())
            || self.asking_subthreads.values().any(|asking| {
                !asking.thread.read(cx).state.permission_requests.is_empty()
                    || asking.waiting_questions(cx).next().is_some()
                    || !asking.setup_cards.is_empty()
                    || !asking.secret_cards.is_empty()
            })
    }

    /// The requests, after the thread's own. A phone's dock has the permissions and questions.
    pub(super) fn render_subthread_requests(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let phone = self.is_phone();
        let mut rows = Vec::new();
        if !phone {
            let first = self.first_permission_request(cx);
            for (place, asked) in self.asked_permissions(cx).into_iter().enumerate() {
                let shows_keys = first.as_ref().is_some_and(|(thread, tool_call_id)| {
                    *thread == asked.thread && *tool_call_id == asked.request.tool_call_id
                });
                rows.push(self.render_subthread_permission(place, asked, shows_keys, window, cx));
            }
        }
        for asking in self.asking_subthreads.values() {
            let questions = asking
                .waiting_questions(cx)
                .filter(|_| !phone)
                .map(|card| card.clone().into_any_element());
            let setup_cards = asking
                .setup_cards
                .iter()
                .map(|card| card.clone().into_any_element());
            let secret_cards = asking
                .secret_cards
                .iter()
                .map(|card| card.clone().into_any_element());
            rows.extend(
                questions
                    .chain(setup_cards)
                    .chain(secret_cards)
                    .map(|card| div().px_5().py_1p5().child(card).into_any_element()),
            );
        }
        rows
    }

    /// A subthread's permission as a card: who asks and for what, which opens the subthread;
    /// what there is to read before answering; and the request's choices.
    fn render_subthread_permission(
        &self,
        place: usize,
        asked: AskedPermission,
        shows_keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let details = self.render_permission_details(place, &asked, window, cx);
        let AskedPermission {
            subthread,
            asker,
            thread,
            request,
            tool_call,
        } = asked;
        let buttons = {
            let view = cx.entity().downgrade();
            let tool_call_id = request.tool_call_id.clone();
            self.permission_option_buttons(
                &format!("subthread-permission-{place}"),
                &request.options,
                shows_keys,
                move |option_id, cx| {
                    view.update(cx, |this, cx| {
                        this.answer_permission(&thread, &tool_call_id, option_id, cx)
                    })
                    .ok();
                },
                cx,
            )
        };
        let wanted = wanted_line(tool_call.as_ref(), &request.title);
        let border = Self::tool_card_border_color(cx);
        let hover = cx.theme().colors().ghost_element_hover;
        let header = h_flex()
            .id(("subthread-permission-header", place))
            .debug_selector(move || format!("subthread-permission-header-{place}"))
            .min_h(px(32.))
            .px_2p5()
            .gap_2()
            .bg(Self::tool_card_header_bg(cx))
            .child(
                Icon::new(IconName::Warning)
                    .size(IconSize::Small)
                    .color(Color::Warning),
            )
            .child(
                div().min_w_0().max_w(relative(0.5)).child(
                    Label::new(asker)
                        .size(LabelSize::Custom(rems_from_px(13_f32)))
                        .weight(gpui::FontWeight::MEDIUM)
                        .truncate(),
                ),
            )
            .child(render_line(
                format!("subthread-permission-line-{place}"),
                wanted,
                Color::Muted,
                true,
                cx,
            ))
            .when_some(subthread, |header, thread_id| {
                header
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        let other_place = wants_other_place(event, cx);
                        this.open_subthread(thread_id, other_place, cx);
                    }))
                    .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if event.is_middle_click() {
                            this.open_subthread(thread_id, true, cx);
                        }
                    }))
            });
        v_flex()
            .debug_selector(move || format!("subthread-permission-{place}"))
            .my_1p5()
            .mx_5()
            .rounded_md()
            .border_1()
            .border_color(border)
            .bg(cx.theme().colors().editor_background)
            .overflow_hidden()
            .child(header)
            .children(details.map(|details| div().border_t_1().border_color(border).child(details)))
            .child(
                v_flex()
                    .p_1()
                    .gap_0p5()
                    .border_t_1()
                    .border_color(border)
                    .children(buttons),
            )
            .into_any_element()
    }

    /// What there is to read before answering, past the header's line: the plan, the edit's
    /// diffs, or the whole of a command of several lines.
    fn render_permission_details(
        &self,
        place: usize,
        asked: &AskedPermission,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tool_call = asked.tool_call.as_ref()?;
        let folder = asked
            .subthread
            .and_then(|thread_id| self.store.read(cx).thread_folder(thread_id));
        let details: Vec<AnyElement> = if is_plan(tool_call) {
            let plan = self.render_subthread_plan(asked.subthread?, &tool_call.id, window, cx)?;
            vec![div().px(px(12.)).py(px(10.)).child(plan).into_any_element()]
        } else if !tool_call.diffs.is_empty() {
            // Beyond the entries, whose own diffs have their places' ids.
            let entry = self.thread.read(cx).entries().len() + place;
            tool_call
                .diffs
                .iter()
                .enumerate()
                .map(|(part, diff)| {
                    let with_header = tool_call.diffs.len() > 1;
                    self.render_file_diff(
                        diff,
                        (entry, part),
                        with_header,
                        folder.as_deref(),
                        window,
                        cx,
                    )
                })
                .collect()
        } else {
            let command = commands::command(tool_call, folder.as_deref())
                .filter(|command| command.more_lines() > 0)?;
            vec![
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .font_buffer(cx)
                    .text_size(rems_from_px(12_f32))
                    .line_height(rems_from_px(17_f32))
                    .child(command.command)
                    .into_any_element(),
            ]
        };
        Some(
            with_scrollbar(
                v_flex()
                    .id(("subthread-permission-details", place))
                    .debug_selector(move || format!("subthread-permission-details-{place}"))
                    .max_h(rems(24.))
                    .overflow_y_scroll()
                    .children(details),
                div(),
                format!("subthread-permission-details-{}", tool_call.id),
                ScrollAxes::Vertical,
                window,
                cx,
            )
            .into_any_element(),
        )
    }

    /// The plan a subthread asks to approve, as markdown.
    pub(super) fn render_subthread_plan(
        &self,
        subthread: ThreadId,
        tool_call_id: &acp::ToolCallId,
        window: &Window,
        cx: &App,
    ) -> Option<MarkdownElement> {
        let (_, plan, _) = self
            .asking_subthreads
            .get(&subthread)?
            .plans
            .iter()
            .find(|(id, ..)| id == tool_call_id)?;
        Some(
            MarkdownElement::new(plan.clone(), prose_style(window, cx)).on_url_click(
                |url, _, cx| {
                    // A file named in it opens from the subthread, whose folder it's in.
                    if opens_in_browser(&url) {
                        cx.open_url(&url);
                    }
                },
            ),
        )
    }
}
