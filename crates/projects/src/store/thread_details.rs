//! What a thread remembers: drafts, subchats, forks, its session, agent, model and title.

use std::time::SystemTime;

use crate::{
    AccountId, AgentSession, ForkPoint, LoginIdentity, NEW_THREAD_TITLE, ProjectStore, Subchat,
    Thread, ThreadId, UnsentMention,
};

impl ProjectStore {
    pub fn set_draft(&mut self, id: ThreadId, is_draft: bool) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.is_draft != is_draft
        {
            thread.is_draft = is_draft;
            self.changed();
        }
    }

    /// Keeps what's typed in the thread's composer, and the mentions in it; blank text is none.
    /// Mentions out of order or outside the text are dropped.
    pub fn set_unsent_text(
        &mut self,
        id: ThreadId,
        text: Option<String>,
        mentions: Vec<UnsentMention>,
    ) {
        let text = text.filter(|text| !text.trim().is_empty());
        let mut end = 0;
        let mentions: Vec<UnsentMention> = mentions
            .into_iter()
            .filter(|mention| {
                let fits = mention.range.start >= end
                    && !mention.range.is_empty()
                    && text
                        .as_deref()
                        .is_some_and(|text| text.get(mention.range.clone()).is_some());
                if fits {
                    end = mention.range.end;
                }
                fits
            })
            .collect();
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && (thread.unsent_text != text || thread.unsent_mentions != mentions)
        {
            thread.unsent_text = text;
            thread.unsent_mentions = mentions;
            self.changed();
        }
    }

    /// [`Thread::continues_at`].
    pub fn set_continues_at(&mut self, id: ThreadId, at: Option<SystemTime>) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.continues_at != at
        {
            thread.continues_at = at;
            self.changed();
        }
    }

    pub fn set_subchat(&mut self, id: ThreadId, subchat: Subchat) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.subchat = Some(subchat);
            self.changed();
        }
    }

    /// The subchats started beside the thread, but those left empty: started with nothing
    /// sent or typed, they go once the user leaves them.
    pub fn subchats(&self, id: ThreadId) -> impl Iterator<Item = &Thread> {
        self.threads.iter().filter(move |thread| {
            thread.subchat.is_some_and(|subchat| subchat.parent == id)
                && !(thread.is_draft && thread.unsent_text.is_none())
        })
    }

    pub fn set_forked_from(&mut self, id: ThreadId, from: ForkPoint) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
            thread.forked_from = Some(from);
            self.changed();
        }
    }

    /// The forks of this thread, oldest first.
    pub fn forks(&self, id: ThreadId) -> impl Iterator<Item = &Thread> {
        self.threads.iter().filter(move |thread| {
            thread
                .forked_from
                .is_some_and(|fork_point| fork_point.thread == id)
        })
    }

    pub fn set_thread_session(&mut self, id: ThreadId, session_id: String) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.session_id.as_deref() != Some(session_id.as_str())
        {
            thread.session_id = Some(session_id);
            // The new session's login comes once the agent reports it.
            thread.session_login = None;
            self.changed();
        }
    }

    /// The thread's agent starts a new session next time, as one moved to another folder must.
    /// The sessions of the agents it went on from are forgotten too.
    pub fn forget_thread_session(&mut self, id: ThreadId) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && (thread.session_id.is_some() || !thread.other_sessions.is_empty())
        {
            thread.session_id = None;
            thread.session_login = None;
            thread.other_sessions.clear();
            self.changed();
        }
    }

    /// The thread goes on with `agent_id` on `account`. The session it had keeps, with the
    /// `seen` entries it has seen, to go back to; the one the new agent and account had, if
    /// they were in the thread before, is the thread's again. Returns that one. A finished
    /// compaction at entry `compacted_at` retires the sessions that hadn't seen it: they're
    /// never gone back to (t3code 2d59394e6; `design/upstream-features/`, topic 13 B).
    pub fn switch_thread_agent(
        &mut self,
        id: ThreadId,
        agent_id: String,
        account: Option<AccountId>,
        seen: usize,
        compacted_at: Option<usize>,
    ) -> Option<AgentSession> {
        let thread = self.threads.iter_mut().find(|thread| thread.id == id)?;
        if let (Some(current), Some(session_id)) =
            (thread.agent_id.clone(), thread.session_id.take())
        {
            let account = thread.account;
            thread.other_sessions.retain(|session| {
                session.retired || !(session.agent_id == current && session.account == account)
            });
            thread.other_sessions.push(AgentSession {
                agent_id: current,
                account,
                session_id,
                session_login: thread.session_login.take(),
                seen,
                retired: false,
            });
        }
        if let Some(compacted_at) = compacted_at {
            for session in &mut thread.other_sessions {
                if session.seen <= compacted_at {
                    session.retired = true;
                }
            }
        }
        let returning = thread
            .other_sessions
            .iter()
            .position(|session| {
                !session.retired && session.agent_id == agent_id && session.account == account
            })
            .map(|index| thread.other_sessions.remove(index));
        thread.session_id = returning.as_ref().map(|session| session.session_id.clone());
        thread.session_login = returning
            .as_ref()
            .and_then(|session| session.session_login.clone());
        thread.agent_id = Some(agent_id);
        thread.account = account;
        thread.next_agent = None;
        // Filled in once the agent's session opens.
        thread.model = None;
        // Its modes are its own, even one of the same name.
        thread.mode_before_plan = None;
        self.changed();
        returning
    }

    /// Whether `agent_id` on `account` had a session in the thread that a compaction retired
    /// ([`AgentSession::retired`]).
    pub fn has_retired_session(
        &self,
        id: ThreadId,
        agent_id: &str,
        account: Option<AccountId>,
    ) -> bool {
        self.thread(id).is_some_and(|thread| {
            thread.other_sessions.iter().any(|session| {
                session.retired && session.agent_id == agent_id && session.account == account
            })
        })
    }

    /// Sets or drops the agent and account the thread goes on with once its turn ends.
    pub fn set_next_agent(&mut self, id: ThreadId, next_agent: Option<crate::NextAgent>) {
        let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) else {
            return;
        };
        if thread.next_agent != next_agent {
            thread.next_agent = next_agent;
            self.changed();
        }
    }

    pub fn set_session_login(&mut self, id: ThreadId, login: LoginIdentity) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.session_login.as_ref() != Some(&login)
        {
            thread.session_login = Some(login);
            self.changed();
        }
    }

    pub fn set_thread_model(&mut self, id: ThreadId, model: String) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.model.as_deref() != Some(model.as_str())
        {
            thread.model = Some(model);
            self.changed();
        }
    }

    /// The thread entered Plan mode from `mode`, or left it (`None`).
    pub fn set_mode_before_plan(&mut self, id: ThreadId, mode: Option<String>) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && thread.mode_before_plan != mode
        {
            thread.mode_before_plan = mode;
            self.changed();
        }
    }

    /// Sets an automatic title (from the first prompt, the agent, or a shell's folder). It
    /// shows unless the user renamed the thread, and is kept for when they clear their title.
    pub fn rename_thread(&mut self, id: ThreadId, title: String) {
        let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) else {
            return;
        };
        let mut changed = false;
        if thread.automatic_title.as_ref() != Some(&title) {
            thread.automatic_title = Some(title.clone());
            changed = true;
        }
        if !thread.has_custom_title && thread.title != title {
            thread.title = title;
            changed = true;
        }
        if changed {
            self.changed();
        }
    }

    /// [`Self::rename_thread`] with a title a CLI wrote, noting that it did.
    pub fn set_generated_title(&mut self, id: ThreadId, title: String) {
        if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id)
            && !thread.has_generated_title
        {
            thread.has_generated_title = true;
            self.changed();
        }
        self.rename_thread(id, title);
    }

    /// Sets a title chosen by the user. An empty one goes back to the automatic title.
    pub fn set_custom_title(&mut self, id: ThreadId, title: String) {
        let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) else {
            return;
        };
        let title = title.trim();
        if title.is_empty() {
            if !thread.has_custom_title {
                return;
            }
            thread.has_custom_title = false;
            thread.title = thread
                .automatic_title
                .clone()
                .unwrap_or_else(|| NEW_THREAD_TITLE.to_string());
        } else {
            if thread.has_custom_title && thread.title == title {
                return;
            }
            // A thread from before automatic titles were kept: its title was the automatic one.
            if thread.automatic_title.is_none() && !thread.has_custom_title {
                thread.automatic_title = Some(thread.title.clone());
            }
            thread.title = title.to_string();
            thread.has_custom_title = true;
        }
        self.changed();
    }
}
