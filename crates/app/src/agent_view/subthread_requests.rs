//! What this thread's subthreads and subchats, at any depth, need from the user, asked and
//! answered at the conversation's end as the thread's own requests are: a permission or a plan
//! to approve, a question or a form, a change to agentZ to allow, and a secret. One of an
//! agent's own subagents asks for permission in the thread whose agent runs it, for a step in
//! its own. The subthread's line in its card says what it waits for (`subthread_card.rs`).

use std::path::PathBuf;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, PermissionRequest, ToolCall};
use gpui::{AnyElement, App, ClickEvent, Context, Entity, Subscription, Window};
use markdown::{Markdown, MarkdownElement};
use projects::ThreadId;
use ui::{ScrollAxes, prelude::*};

use crate::elicitation_card::{ElicitationCard, sync_elicitation_cards};
use crate::project_store::ThreadStatus;
use crate::secret_card::{SecretCard, sync_secret_cards};
use crate::setup_card::{SetupCardView, sync_setup_cards};
use crate::status_marks::render_status_icon;
use crate::subthread_rows::wants_other_place;
use crate::thread_entity::AgentThread;
use crate::tool_calls::{ToolCallKind, commands};

use super::rendered_markdown::{opens_in_browser, prose_style};
use super::subthread_card::{render_line, wanted_line};
use super::tool_call::is_plan;
use super::{AgentView, with_scrollbar};

/// A subthread or subchat that waits for the user, followed where it works: a task delegated
/// to another machine asks there.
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

    pub(super) fn questions(&self) -> &[Entity<ElicitationCard>] {
        &self.questions
    }

    pub(super) fn setup_cards(&self) -> &[Entity<SetupCardView>] {
        &self.setup_cards
    }

    pub(super) fn secret_cards(&self) -> &[Entity<SecretCard>] {
        &self.secret_cards
    }
}

/// A permission one of the subthreads waits for.
pub(super) struct AskedPermission {
    /// The subthread that asks, which this machine may not know for an agent's own subagent.
    subthread: Option<ThreadId>,
    pub(super) asker: SharedString,
    /// The thread the request is answered in: the subthread's own, or for an agent's own
    /// subagent the one whose agent runs it.
    thread: Entity<AgentThread>,
    request: PermissionRequest,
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
            // As the thread's own status counts them ([`ProjectStore::thread_status`]).
            .filter(|thread_id| {
                store.is_thread_blocked(*thread_id) || store.is_thread_awaiting_input(*thread_id)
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
                    this.sync_asked_steps(cx);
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
        self.sync_asked_steps(cx);
    }

    fn sync_asking_subthread(&mut self, thread_id: ThreadId, cx: &mut Context<Self>) {
        let asker = self.subthread_title(thread_id, cx);
        let Some(asking) = self.asking_subthreads.get_mut(&thread_id) else {
            return;
        };
        let thread = asking.thread.clone();
        sync_elicitation_cards(&mut asking.questions, &thread, Some(asker.clone()), cx);
        sync_setup_cards(&mut asking.setup_cards, &thread, Some(asker.clone()), cx);
        sync_secret_cards(&mut asking.secret_cards, &thread, Some(asker), cx);
        self.remeasure_tail();
    }

    /// Keeps the plans the subthreads ask to approve as markdown, and fetches the steps they
    /// ask for that were sent cut short.
    pub(super) fn sync_asked_steps(&mut self, cx: &mut Context<Self>) {
        let mut plans: Vec<(ThreadId, acp::ToolCallId, String)> = Vec::new();
        let mut cut_short: Vec<(Entity<AgentThread>, usize)> = Vec::new();
        for asked in self.asked_permissions(cx) {
            let Some((thread, entry, tool_call)) = self.asked_step(&asked, cx) else {
                continue;
            };
            if let Some(subthread) = asked.subthread
                && is_plan(tool_call)
            {
                let text = tool_call.text.join("\n\n");
                plans.push((subthread, tool_call.id.clone(), text));
            }
            if is_cut_short(thread.read(cx), entry) {
                cut_short.push((thread.clone(), entry));
            }
        }
        for (thread_id, asking) in &mut self.asking_subthreads {
            asking.plans.retain(|(kept, ..)| {
                plans
                    .iter()
                    .any(|(subthread, id, _)| subthread == thread_id && id == kept)
            });
        }
        for (subthread, id, text) in plans {
            let Some(asking) = self.asking_subthreads.get_mut(&subthread) else {
                continue;
            };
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
        for (thread, entry) in cut_short {
            thread.update(cx, |thread, cx| thread.fetch_bodies([entry], cx));
        }
    }

    fn subthread_title(&self, thread_id: ThreadId, cx: &App) -> SharedString {
        self.store
            .read(cx)
            .thread(thread_id)
            .map(|thread| thread.title.clone())
            .unwrap_or_default()
            .into()
    }

    /// The permissions the subthreads wait for: this thread's agent's own subagents', in the
    /// order they asked, then the others' in their order.
    fn asked_permissions(&self, cx: &App) -> Vec<AskedPermission> {
        let others = self
            .asking_subthreads
            .iter()
            .map(|(thread_id, asking)| (&asking.thread, Some(*thread_id)));
        std::iter::once((&self.thread, None))
            .chain(others)
            .flat_map(|(thread, subthread)| {
                let requests = &thread.read(cx).state.permission_requests;
                requests.iter().filter_map(move |request| {
                    self.asked_permission(thread, subthread, request, cx)
                })
            })
            .collect()
    }

    /// `request`, which waits in `thread`: this one, which asks here only for its agent's own
    /// subagents, or `subthread`'s.
    fn asked_permission(
        &self,
        thread: &Entity<AgentThread>,
        subthread: Option<ThreadId>,
        request: &PermissionRequest,
        cx: &App,
    ) -> Option<AskedPermission> {
        let read = thread.read(cx);
        let subagent = request.subagent_card.as_ref().and_then(|card| {
            read.entries().iter().find_map(|entry| match entry {
                Entry::ToolCall(tool_call) if &tool_call.id == card => Some(tool_call),
                _ => None,
            })
        });
        let (subthread, asker) = match subagent {
            Some(call) => {
                let asker = match ToolCallKind::of(call) {
                    ToolCallKind::Subagent(subagent) => subagent.description,
                    _ => call.title.clone(),
                };
                // Another machine's own ids mean nothing here.
                let own = call.subthread.filter(|_| read.client() == &self.client);
                (own.or(subthread), asker.into())
            }
            None => (subthread, self.subthread_title(subthread?, cx)),
        };
        Some(AskedPermission {
            subthread,
            asker,
            thread: thread.clone(),
            request: request.clone(),
        })
    }

    /// The permission that waits in `thread` for `tool_call_id`, if a subthread asks for it.
    pub(super) fn asked_permission_for(
        &self,
        thread: &Entity<AgentThread>,
        tool_call_id: &acp::ToolCallId,
        cx: &App,
    ) -> Option<AskedPermission> {
        self.asked_permissions(cx)
            .into_iter()
            .find(|asked| asked.thread == *thread && asked.request.tool_call_id == *tool_call_id)
    }

    /// The step a permission is for, with the thread it's in and its entry there: the
    /// subthread's own, a subagent's too, though its agent asks elsewhere.
    fn asked_step<'a>(
        &'a self,
        asked: &'a AskedPermission,
        cx: &'a App,
    ) -> Option<(&'a Entity<AgentThread>, usize, &'a ToolCall)> {
        let thread = match &asked.request.subagent_card {
            Some(_) => &self.asking_subthreads.get(&asked.subthread?)?.thread,
            None => &asked.thread,
        };
        let (entry, tool_call) = requested_call(thread.read(cx), &asked.request)?;
        Some((thread, entry, tool_call))
    }

    /// The step a permission is for, once here whole.
    pub(super) fn asked_tool_call(&self, asked: &AskedPermission, cx: &App) -> Option<ToolCall> {
        let (thread, entry, tool_call) = self.asked_step(asked, cx)?;
        (!is_cut_short(thread.read(cx), entry)).then(|| tool_call.clone())
    }

    /// What the subthreads wait for here, the most pressing of it, for the waiting pill.
    pub(super) fn subthreads_waiting_for(&self, cx: &App) -> Option<ThreadStatus> {
        let own_subagents = self
            .thread
            .read(cx)
            .state
            .permission_requests
            .iter()
            .any(|request| request.subagent_card.is_some());
        let approval = own_subagents.then_some(ThreadStatus::PendingApproval);
        let others = self.asking_subthreads.values().flat_map(|asking| {
            let asks_permission = !asking.thread.read(cx).state.permission_requests.is_empty();
            let asks_input =
                asking.waiting_questions(cx).next().is_some() || !asking.secret_cards.is_empty();
            asks_permission
                .then_some(ThreadStatus::PendingApproval)
                .into_iter()
                .chain(asks_input.then_some(ThreadStatus::AwaitingInput))
                .chain(asking.setup_cards.iter().map(|card| card.read(cx).status()))
        });
        approval.into_iter().chain(others).max()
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
        let tool_call = self.asked_tool_call(&asked, cx);
        let details = tool_call.as_ref().and_then(|tool_call| {
            self.render_permission_details(place, &asked, tool_call, window, cx)
        });
        let AskedPermission {
            subthread,
            asker,
            thread,
            request,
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
            .child(render_status_icon(ThreadStatus::PendingApproval))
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
        tool_call: &ToolCall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let details: Vec<AnyElement> = if is_plan(tool_call) {
            let plan = self.render_asked_plan(asked, window, cx)?;
            vec![div().px(px(12.)).py(px(10.)).child(plan).into_any_element()]
        } else if !tool_call.diffs.is_empty() {
            self.render_asked_diffs(place, asked, tool_call, window, cx)
        } else {
            let folder = self.asker_folder(asked, cx);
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

    /// The folder the subthread works in, which its files are named from.
    fn asker_folder(&self, asked: &AskedPermission, cx: &App) -> Option<PathBuf> {
        self.store.read(cx).thread_folder(asked.subthread?)
    }

    /// The diffs of the edit a subthread asks for.
    pub(super) fn render_asked_diffs(
        &self,
        place: usize,
        asked: &AskedPermission,
        tool_call: &ToolCall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let folder = self.asker_folder(asked, cx);
        // Beyond the entries, whose own diffs have their places' ids.
        let entry = self.thread.read(cx).entries().len() + place;
        let with_header = tool_call.diffs.len() > 1;
        tool_call
            .diffs
            .iter()
            .enumerate()
            .map(|(part, diff)| {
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
    }

    /// The plan a subthread asks to approve, as markdown.
    pub(super) fn render_asked_plan(
        &self,
        asked: &AskedPermission,
        window: &Window,
        cx: &App,
    ) -> Option<MarkdownElement> {
        let (_, plan, _) = self
            .asking_subthreads
            .get(&asked.subthread?)?
            .plans
            .iter()
            .find(|(id, ..)| *id == asked.request.tool_call_id)?;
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
