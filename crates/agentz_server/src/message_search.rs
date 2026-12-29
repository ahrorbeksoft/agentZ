//! Go To's search of what threads said ([`agentz_protocol::Request::SearchMessages`]), as
//! t3code's command palette searches its threads' messages: the user's and the agents'
//! messages in each thread's transcript, matched ignoring case and accents. Each thread's
//! messages are read from its transcript once and kept, folded, until the file changes, so
//! each key typed searches memory rather than JSON. It runs off the server's loop.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::path::Path;
use std::time::SystemTime;

use agentz_protocol::message_search::{MessageMatch, MessageSearch};
use aho_corasick::AhoCorasick;
use anyhow::{Context as _, Result};
use projects::ThreadId;
use regex::{Regex, RegexBuilder};
use search_folding::{fold_search_text, folded_range, phrase_pattern};
use serde::de::{self, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use util::ResultExt as _;

use crate::transcripts::{self, TranscriptSaverHandle};

/// t3code's: a snippet starts this many characters before its match, at a word, so the match
/// shows on a one-line row.
const SNIPPET_LEAD: usize = 24;
/// t3code's: at most this many characters of a message in its snippet.
const SNIPPET_LENGTH: usize = 240;

/// The threads' messages as last read from their transcripts.
#[derive(Default)]
pub(crate) struct MessageIndex {
    threads: HashMap<ThreadId, IndexedThread>,
}

struct IndexedThread {
    /// The transcript's size and time of change when read: it's read again once they change.
    stamp: (u64, Option<SystemTime>),
    messages: Vec<IndexedMessage>,
}

struct IndexedMessage {
    entry: usize,
    from_user: bool,
    text: String,
    /// The text folded ([`fold_search_text`]), when that's more than ASCII's lowercase, which
    /// the search ignores itself.
    folded: Option<String>,
    written_at: Option<SystemTime>,
}

impl MessageIndex {
    /// The messages of `search`'s threads that hold its query, the most recently written
    /// first. Waits for any save of them that's queued, so what was just said is found.
    pub(crate) fn search(
        &mut self,
        data_dir: &Path,
        saver: Option<&TranscriptSaverHandle>,
        search: &MessageSearch,
    ) -> Vec<MessageMatch> {
        let query = fold_search_text(search.query.trim());
        let requested: HashSet<ThreadId> = search.threads.iter().copied().collect();
        // Threads not asked about now stay while they have a transcript, as a title match's.
        self.threads.retain(|thread_id, _| {
            requested.contains(thread_id) || transcripts::path(data_dir, *thread_id).exists()
        });
        if query.is_empty() || search.limit == 0 {
            return Vec::new();
        }
        let Some(finder) = Finder::new(&query).log_err() else {
            return Vec::new();
        };

        let mut found = Vec::new();
        for &thread_id in &requested {
            if let Some(saver) = saver {
                saver.flush_thread(thread_id);
            }
            let Some(thread) = self.thread(data_dir, thread_id) else {
                continue;
            };
            for (index, message) in thread.messages.iter().enumerate() {
                let searched = message.folded.as_deref().unwrap_or(&message.text);
                if let Some(at) = finder.find(searched) {
                    found.push((message.written_at, message.entry, thread_id, index, at));
                }
            }
        }
        // The most recently written first, then the later in a conversation, as t3code's
        // rank newer messages first.
        found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        found.truncate(search.limit);
        found
            .into_iter()
            .filter_map(|(written_at, entry, thread_id, index, range)| {
                let message = self.threads.get(&thread_id)?.messages.get(index)?;
                let range = match &message.folded {
                    Some(_) => folded_range(&message.text, range),
                    None => range,
                };
                Some(MessageMatch {
                    thread_id,
                    entry,
                    from_user: message.from_user,
                    snippet: snippet(&message.text, range.start),
                    written_at,
                })
            })
            .collect()
    }

    /// The thread's messages, read again when its transcript changed since.
    fn thread(&mut self, data_dir: &Path, thread_id: ThreadId) -> Option<&IndexedThread> {
        let path = transcripts::path(data_dir, thread_id);
        let Ok(metadata) = std::fs::metadata(&path) else {
            self.threads.remove(&thread_id);
            return None;
        };
        let stamp = (metadata.len(), metadata.modified().ok());
        let current = self
            .threads
            .get(&thread_id)
            .is_some_and(|thread| thread.stamp == stamp);
        if !current {
            let messages = read_messages(&path).log_err()?;
            self.threads
                .insert(thread_id, IndexedThread { stamp, messages });
        }
        self.threads.get(&thread_id)
    }
}

/// Finds a folded query in a folded message.
enum Finder {
    Word(AhoCorasick),
    /// Several words, which the message can have Markdown between ([`phrase_pattern`]).
    Phrase(Regex),
}

impl Finder {
    fn new(query: &str) -> Result<Self> {
        if query.contains(char::is_whitespace) {
            let pattern = phrase_pattern(query);
            return Ok(Self::Phrase(
                RegexBuilder::new(&pattern).case_insensitive(true).build()?,
            ));
        }
        Ok(Self::Word(
            AhoCorasick::builder()
                .ascii_case_insensitive(true)
                .build([query])?,
        ))
    }

    fn find(&self, text: &str) -> Option<Range<usize>> {
        match self {
            Self::Word(finder) => finder.find(text).map(|at| at.range()),
            Self::Phrase(finder) => finder.find(text).map(|at| at.range()),
        }
    }
}

/// The messages of a transcript, with when each was written, leaving out the notices agentZ
/// sends in the user's place and prompts other agents sent, which aren't the user's words.
fn read_messages(path: &Path) -> Result<Vec<IndexedMessage>> {
    let json = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let transcript: SearchedTranscript =
        serde_json::from_slice(&json).with_context(|| format!("reading {}", path.display()))?;
    Ok(transcript.messages())
}

/// The parts of a transcript ([`agent_thread::Transcript`]) a search reads: its messages'
/// text, without the tool calls' output and the rest.
#[derive(Default, Deserialize)]
#[serde(default)]
struct SearchedTranscript {
    entries: Vec<SearchedEntry>,
    finished_turns: Vec<TurnEnd>,
    sent_times: Vec<(usize, SystemTime)>,
    task_notices: Vec<usize>,
    prompts_from_agents: Vec<(usize, IgnoredAny)>,
}

#[derive(Deserialize)]
struct TurnEnd {
    #[serde(default)]
    entries_start: usize,
    entries_end: usize,
    #[serde(default)]
    ended_at: Option<SystemTime>,
}

impl SearchedTranscript {
    fn messages(self) -> Vec<IndexedMessage> {
        let not_the_users: HashSet<usize> = self
            .task_notices
            .iter()
            .copied()
            .chain(self.prompts_from_agents.iter().map(|(entry, _)| *entry))
            .collect();
        let sent_times: HashMap<usize, SystemTime> = self.sent_times.iter().copied().collect();
        // An agent's message was written by the time its turn ended; in a turn still running,
        // or one from before turns were timed, when the message it answers was sent.
        let written_at = |entry: usize, from_user: bool| {
            if from_user {
                return sent_times.get(&entry).copied();
            }
            self.finished_turns
                .iter()
                .find(|turn| (turn.entries_start..turn.entries_end).contains(&entry))
                .and_then(|turn| turn.ended_at)
                .or_else(|| {
                    self.sent_times
                        .iter()
                        .filter(|(sent, _)| *sent <= entry)
                        .map(|(_, time)| *time)
                        .max()
                })
        };
        self.entries
            .into_iter()
            .enumerate()
            .filter_map(|(entry, searched)| {
                let (from_user, text) = match searched {
                    SearchedEntry::UserMessage(text) if !not_the_users.contains(&entry) => {
                        (true, text)
                    }
                    SearchedEntry::AgentMessage(text) => (false, text),
                    _ => return None,
                };
                // Most replies hold a dash or a curly quote, which folding leaves alone, and
                // the finder ignores ASCII case by itself.
                let folded = (!text.is_ascii())
                    .then(|| fold_search_text(&text))
                    .filter(|folded| !folded.eq_ignore_ascii_case(&text));
                Some(IndexedMessage {
                    entry,
                    from_user,
                    written_at: written_at(entry, from_user),
                    text,
                    folded,
                })
            })
            .collect()
    }
}

/// An entry of the conversation ([`agentz_protocol::thread::Entry`]), keeping only messages'
/// text: everything else is skipped as it's read.
enum SearchedEntry {
    UserMessage(String),
    AgentMessage(String),
    Other,
}

impl<'de> Deserialize<'de> for SearchedEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct EntryVisitor;

        impl<'de> Visitor<'de> for EntryVisitor {
            type Value = SearchedEntry;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a conversation entry")
            }

            // A variant without data, as `Plan`.
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(SearchedEntry::Other)
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entry = SearchedEntry::Other;
                while let Some(variant) = map.next_key::<String>()? {
                    entry = match variant.as_str() {
                        "UserMessage" => SearchedEntry::UserMessage(map.next_value()?),
                        "AgentMessage" => SearchedEntry::AgentMessage(map.next_value()?),
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                            SearchedEntry::Other
                        }
                    };
                }
                Ok(entry)
            }
        }

        deserializer.deserialize_any(EntryVisitor)
    }
}

/// t3code's `buildSearchSnippet`: the message from a few words before the match at `start`,
/// its white space made single spaces, with ellipses where it was cut.
fn snippet(text: &str, start: usize) -> String {
    let start = start.min(text.len());
    let mut from = text[..start]
        .char_indices()
        .rev()
        .nth(SNIPPET_LEAD - 1)
        .map_or(0, |(index, _)| index);
    // From the first whole word in the lead.
    if from > 0
        && let Some((space, character)) = text[from..start]
            .char_indices()
            .find(|(_, character)| character.is_whitespace())
    {
        from += space + character.len_utf8();
    }
    let mut shown = String::new();
    let mut count = 0;
    let mut rest = text[from..].chars().peekable();
    while let Some(character) = rest.next() {
        if character.is_whitespace() {
            while rest.next_if(|next| next.is_whitespace()).is_some() {}
            if !shown.is_empty() && rest.peek().is_some() {
                shown.push(' ');
                count += 1;
            }
        } else {
            shown.push(character);
            count += 1;
        }
        if count >= SNIPPET_LENGTH {
            break;
        }
    }
    let cut = rest.any(|character| !character.is_whitespace());
    format!(
        "{}{}{}",
        if from > 0 { "…" } else { "" },
        shown.trim_end(),
        if cut { "…" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_snippet_starts_a_few_words_before_its_match() {
        let text = "We talked about many things today, and then: wire the pay button\n\n  to the orders API.";
        let start = text.find("pay").expect("the match");
        assert_eq!(
            snippet(text, start),
            "…and then: wire the pay button to the orders API."
        );
        assert_eq!(snippet("Wire the pay button", 9), "Wire the pay button");
        let long = format!("pay {}", "word ".repeat(100));
        let shown = snippet(&long, 0);
        assert!(shown.ends_with('…'), "{shown}");
        assert_eq!(shown.chars().count(), SNIPPET_LENGTH + 1);
    }

    #[test]
    fn a_phrase_is_found_through_what_markdown_puts_between_its_words() {
        let finds = |query: &str, text: &str| {
            Finder::new(&fold_search_text(query))
                .expect("a finder")
                .find(&fold_search_text(text))
                .is_some()
        };
        for (query, text) in [
            ("run vp test", "Then run **`vp`** _test_ first"),
            ("run VP test", "then run vp test"),
            ("pay button", "wire the pay\n  button"),
            ("cafe ouvert", "Le **Café** ouvert"),
            ("call kwargs", "call **kwargs"),
            ("call **kwargs", "call **kwargs"),
            ("a.b c", "a.b c"),
        ] {
            assert!(finds(query, text), "{query:?} in {text:?}");
        }
        for (query, text) in [
            ("foo bar", "foo_bar"),
            ("alpha bravo", "**alpha**\n\nbravo"),
            ("call **kwargs", "call kwargs"),
            ("a.b c", "axb c"),
        ] {
            assert!(!finds(query, text), "{query:?} in {text:?}");
        }
    }

    #[test]
    fn only_messages_are_read_with_when_they_were_written() {
        let sent = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        let ended = SystemTime::UNIX_EPOCH + Duration::from_secs(160);
        let transcript = serde_json::json!({
            "entries": [
                {"UserMessage": "Wire the pay button"},
                {"AgentThought": "thinking about the pay button"},
                {"ToolCall": {"anything": ["the pay button"]}},
                "Plan",
                {"AgentMessage": "The pay button is wired."},
                {"UserMessage": "A task finished: pay button"},
            ],
            "finished_turns": [{"entries_start": 1, "entries_end": 5, "duration": {"secs": 60, "nanos": 0}, "ended_at": ended}],
            "sent_times": [[0, sent]],
            "task_notices": [5],
            "plan": [{"anything": true}],
        });
        let transcript: SearchedTranscript =
            serde_json::from_value(transcript).expect("a transcript");
        let messages: Vec<_> = transcript
            .messages()
            .into_iter()
            .map(|message| (message.entry, message.from_user, message.written_at))
            .collect();
        assert_eq!(messages, [(0, true, Some(sent)), (4, false, Some(ended))]);
    }

    #[test]
    fn accented_messages_match_and_snippets_show_them_as_written() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let thread_id = ThreadId(3);
        let path = transcripts::path(data_dir.path(), thread_id);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("created");
        std::fs::write(
            &path,
            r#"{"entries":[{"UserMessage":"Le Café est ouvert"},{"AgentMessage":"CAFE noted"}]}"#,
        )
        .expect("written");
        let mut index = MessageIndex::default();
        let search = MessageSearch {
            query: "cafe".into(),
            threads: vec![thread_id],
            limit: 10,
        };
        let found = index.search(data_dir.path(), None, &search);
        let snippets: Vec<_> = found.iter().map(|found| found.snippet.as_str()).collect();
        // Neither has a time, so the later in the conversation is first.
        assert_eq!(snippets, ["CAFE noted", "Le Café est ouvert"]);

        // A changed transcript is read again.
        std::fs::write(
            &path,
            r#"{"entries":[{"UserMessage":"Nothing here at all, now"}]}"#,
        )
        .expect("written");
        assert!(index.search(data_dir.path(), None, &search).is_empty());
    }
}
