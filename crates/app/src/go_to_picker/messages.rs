//! Go To's Messages (`design/next-ideas` topic 1, t3code's `CommandPaletteThreadItems`): what
//! the threads Go To lists said, searched on every machine's server
//! ([`Request::SearchMessages`]) as the query changes, under the title matches. A row is its
//! thread's title with its project · machine, and a snippet of the message ("You:" or
//! "Agent:", the match in bold) with when it was written.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, SystemTime};

use agentz_protocol::message_search::{MESSAGE_MATCH_LIMIT, MessageMatch, MessageSearch};
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};
use futures::FutureExt as _;
use futures::future::BoxFuture;
use futures::stream::{FuturesUnordered, StreamExt as _};
use gpui::{AnyElement, Context, Entity, FontWeight, HighlightStyle, StyledText, Task};
use search_folding::{fold_search_text, folded_range};
use ui::{ListItem, ListItemSpacing, prelude::*};

use super::{GoToPicker, Place};
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::markdown_text::markdown_text;
use crate::server_client::ServerClient;

/// A pause in typing before the machines are asked, so each key doesn't search them all.
const SEARCH_DELAY: Duration = Duration::from_millis(150);

/// The messages found for the query, as the machines answer.
#[derive(Default)]
pub(super) struct MessageResults {
    /// What was searched for, as typed: Find opens on it.
    query: SharedString,
    /// The most recently written first, at most [`MESSAGE_MATCH_LIMIT`].
    pub rows: Vec<MessageRow>,
    /// The machines yet to answer.
    pub waiting: usize,
    _search: Option<Task<()>>,
}

pub(super) struct MessageRow {
    thread: ThreadKey,
    entry: usize,
    from_user: bool,
    snippet: SharedString,
    /// Where the query is in the snippet, to show in bold.
    matches: Vec<Range<usize>>,
    written_at: Option<SystemTime>,
}

/// Messages are searched once a word of the query is three characters long, as t3code's
/// message search needs a token that long.
fn searches_messages(query: &str) -> bool {
    query
        .split_whitespace()
        .any(|word| word.chars().count() >= 3)
}

impl GoToPicker {
    /// Searches the listed threads' messages for the query, but those its title matches show:
    /// a title match isn't repeated below.
    pub(super) fn search_messages(&mut self, cx: &mut Context<Self>) {
        let query: SharedString = self.search.read(cx).text().trim().to_string().into();
        self.messages = MessageResults::default();
        if !searches_messages(&query) {
            return;
        }
        let shown: HashSet<ThreadKey> = self
            .matches
            .iter()
            .filter_map(|(place, _)| match self.places[*place].place {
                Place::Thread(thread) => Some(thread),
                _ => None,
            })
            .collect();
        let machines = Machines::global(cx);
        let machines = machines.read(cx);
        let mut threads: HashMap<MachineId, Vec<projects::ThreadId>> = HashMap::default();
        for thread in self.message_threads.keys() {
            if !shown.contains(thread) && machines.is_online(thread.machine, cx) {
                threads
                    .entry(thread.machine)
                    .or_default()
                    .push(thread.thread);
            }
        }
        let searches: Vec<(MachineId, Entity<ServerClient>, MessageSearch)> = threads
            .into_iter()
            .filter_map(|(machine, threads)| {
                let search = MessageSearch {
                    query: query.to_string(),
                    threads,
                    limit: MESSAGE_MATCH_LIMIT,
                };
                Some((machine, machines.client(machine, cx)?, search))
            })
            .collect();
        self.messages.query = query;
        self.messages.waiting = searches.len();
        if searches.is_empty() {
            return;
        }
        self.messages._search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let Ok(mut answers) = this.update(cx, |_, cx| {
                searches
                    .into_iter()
                    .map(|(machine, client, search)| {
                        let answer = client.read(cx).search_messages(search);
                        async move { (machine, answer.await) }
                    })
                    .collect::<FuturesUnordered<_>>()
            }) else {
                return;
            };
            while let Some((machine, answer)) = answers.next().await {
                if this
                    .update(cx, |this, cx| this.add_message_matches(machine, answer, cx))
                    .is_err()
                {
                    return;
                }
            }
        }));
    }

    /// One machine's answer, merged in with the others' by when the messages were written. The
    /// selected message stays selected.
    fn add_message_matches(
        &mut self,
        machine: MachineId,
        answer: Result<Vec<MessageMatch>>,
        cx: &mut Context<Self>,
    ) {
        self.messages.waiting = self.messages.waiting.saturating_sub(1);
        let found = match answer {
            Ok(found) => found,
            Err(error) => {
                log::warn!("searching messages: {error:#}");
                Vec::new()
            }
        };
        let selected = self.selected_message().map(|row| (row.thread, row.entry));
        let query = fold_search_text(&self.messages.query);
        for found in found {
            let thread = ThreadKey {
                machine,
                thread: found.thread_id,
            };
            if !self.message_threads.contains_key(&thread) {
                continue;
            }
            let snippet = markdown_text(&found.snippet);
            let matches = bold_ranges(&snippet, &query);
            self.messages.rows.push(MessageRow {
                thread,
                entry: found.entry,
                from_user: found.from_user,
                snippet: snippet.into(),
                matches,
                written_at: found.written_at,
            });
        }
        self.messages
            .rows
            .sort_by_key(|row| std::cmp::Reverse(row.written_at));
        self.messages.rows.truncate(MESSAGE_MATCH_LIMIT);
        if let Some(selected) = selected
            && let Some(index) = self
                .messages
                .rows
                .iter()
                .position(|row| (row.thread, row.entry) == selected)
        {
            self.selected_index = self.matches.len() + index;
        }
        self.selected_index = self.selected_index.min(self.row_count().saturating_sub(1));
        cx.notify();
    }

    fn selected_message(&self) -> Option<&MessageRow> {
        self.messages
            .rows
            .get(self.selected_index.checked_sub(self.matches.len())?)
    }

    /// The message row's place: its thread, with Find on the query at the message.
    pub(super) fn message_place(&self, index: usize) -> Option<Place> {
        let row = self.messages.rows.get(index)?;
        Some(Place::Message {
            thread: row.thread,
            entry: row.entry,
            query: self.messages.query.clone(),
        })
    }

    /// The mockup's row: the thread's icon and title with its project · machine at the right,
    /// and under the title the snippet and when the message was written.
    pub(super) fn render_message(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let row = self.messages.rows.get(index)?;
        let (place, detail) = self.message_threads.get(&row.thread)?;
        let entry = &self.places[*place];
        let place = self.message_place(index)?;
        let row_index = self.matches.len() + index;
        let (who, who_color) = if row.from_user {
            ("You:", Color::Accent)
        } else {
            ("Agent:", Color::Success)
        };
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            color: Some(Color::Default.color(cx)),
            ..Default::default()
        };
        let snippet = StyledText::new(row.snippet.clone())
            .with_highlights(row.matches.iter().map(|range| (range.clone(), bold)));
        let written = row
            .written_at
            .map(|time| written_label(time, crate::clock::now()))
            .unwrap_or_default();
        Some(
            ListItem::new(("go-to-message", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(row_index == self.selected_index)
                .child(
                    v_flex()
                        .debug_selector(move || format!("go-to-message-{index}"))
                        .w_full()
                        .min_w_0()
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .gap_2()
                                .child(entry.icon.clone().size(IconSize::Small))
                                .child(
                                    div()
                                        .min_w_0()
                                        .child(Label::new(entry.label.clone()).truncate()),
                                )
                                .child(div().flex_1())
                                .child(
                                    div().flex_none().max_w(relative(0.45)).child(
                                        Label::new(detail.clone())
                                            .size(LabelSize::XSmall)
                                            .color(Color::Placeholder)
                                            .truncate(),
                                    ),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .gap_2()
                                // Under the title, past the icon.
                                .pl(rems(1.375))
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            Label::new(who).size(LabelSize::Small).color(who_color),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_ui_sm(cx)
                                                .text_color(Color::Muted.color(cx))
                                                .child(snippet),
                                        ),
                                )
                                .child(
                                    Label::new(written)
                                        .size(LabelSize::XSmall)
                                        .color(Color::Placeholder),
                                ),
                        ),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.choose(place.clone(), window, cx)),
                )
                .into_any_element(),
        )
    }
}

/// Where the folded query is in the snippet, as written.
fn bold_ranges(snippet: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let folded = fold_search_text(snippet);
    folded
        .match_indices(query)
        .map(|(start, found)| folded_range(snippet, start..start + found.len()))
        .collect()
}

/// When a message was written, as the mockup shows it: the time today, the day this week,
/// and the date before.
fn written_label(time: SystemTime, now: SystemTime) -> String {
    use chrono::Datelike as _;
    let time = chrono::DateTime::<chrono::Local>::from(time);
    let now = chrono::DateTime::<chrono::Local>::from(now);
    let days_ago = (now.date_naive() - time.date_naive()).num_days();
    if days_ago <= 0 {
        time.format("%H:%M").to_string()
    } else if days_ago < 7 {
        time.format("%a").to_string()
    } else if time.year() == now.year() {
        time.format("%b %-d").to_string()
    } else {
        time.format("%b %-d, %Y").to_string()
    }
}

impl ServerClient {
    /// Go To's search of what the machine's threads said ([`Request::SearchMessages`]).
    pub fn search_messages(
        &self,
        search: MessageSearch,
    ) -> BoxFuture<'static, Result<Vec<MessageMatch>>> {
        let response = self.request(Request::SearchMessages(search));
        async move {
            match response.await? {
                Response::MessageMatches(found) => Ok(found),
                response => Err(anyhow!("expected message matches, got {response:?}")),
            }
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_match_is_bold_as_written() {
        let snippet = "Wire the Pay button, then the pay-button test";
        let ranges: Vec<&str> = bold_ranges(snippet, "pay button")
            .into_iter()
            .map(|range| &snippet[range])
            .collect();
        assert_eq!(ranges, ["Pay button"]);
        let snippet = "Le Café ouvert";
        let ranges: Vec<&str> = bold_ranges(snippet, "cafe")
            .into_iter()
            .map(|range| &snippet[range])
            .collect();
        assert_eq!(ranges, ["Café"]);
    }

    #[test]
    fn messages_are_searched_from_a_word_of_three_characters() {
        assert!(!searches_messages("pa"));
        assert!(!searches_messages("a b cd"));
        assert!(searches_messages("pay"));
        assert!(searches_messages("a pay"));
    }
}
