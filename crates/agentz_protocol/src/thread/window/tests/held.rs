//! A client's copy as the server keeps it ([`super::super::held`]): what changes in a thread
//! applies to what the client holds, cut short or not fetched.

use super::*;

/// The server's copy of what a client holds, and the client's own, which only sees the
/// messages.
struct Copies {
    server: (ThreadView, HeldBodies),
    client: (ThreadView, HeldBodies),
}

impl Copies {
    fn open(view: &ThreadView) -> Self {
        let window = view.window();
        let client = hold_window(&decoded(&window));
        Self {
            server: hold_window(&window),
            client,
        }
    }

    /// Sends what changed in `view` since the client's copy; returns the message's bytes.
    fn send(&mut self, view: &ThreadView) -> usize {
        let (held, bodies) = &mut self.server;
        let Some(update) = view.changes_for_held(held, 0, bodies) else {
            return 0;
        };
        hold_update(held, bodies, &update);
        let bytes = serde_json::to_vec(&update).expect("encodes").len();
        let update = decoded(&update);
        let (held, bodies) = &mut self.client;
        held.apply(update.clone());
        hold_bodies(bodies, &update);
        self.assert_same();
        bytes
    }

    fn fetch_calls(&mut self, view: &ThreadView, entries: &[usize]) {
        let calls = view.tool_call_bodies(entries);
        let (held, bodies) = &mut self.server;
        hold_calls(held, bodies, &calls);
        let (held, bodies) = &mut self.client;
        hold_calls(held, bodies, &decoded(&calls));
        self.assert_same();
    }

    fn fetch_page(&mut self, view: &ThreadView, before: usize, from: Option<usize>) -> EntryPage {
        let page = view.page_before(before, from);
        let (held, bodies) = &mut self.server;
        hold_page(held, bodies, &page);
        let (held, bodies) = &mut self.client;
        hold_page(held, bodies, &decoded(&page));
        self.assert_same();
        page
    }

    fn assert_same(&self) {
        assert_eq!(self.server.0, self.client.0);
        assert_eq!(self.server.1, self.client.1);
    }
}

fn decoded<T: serde::Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
    serde_json::from_str(&serde_json::to_string(value).expect("encodes")).expect("decodes")
}

fn running_command(output_bytes: usize) -> ToolCall {
    let mut call = command("build", output_bytes);
    call.status = acp::ToolCallStatus::InProgress;
    call.text = vec![format!(
        "```\n{}",
        "Compiling crate\n".repeat(output_bytes / 16)
    )];
    call
}

fn call_at(view: &ThreadView, index: usize) -> &ToolCall {
    match &view.entries[index] {
        Entry::ToolCall(tool_call) => tool_call,
        entry => panic!("not a tool call: {entry:?}"),
    }
}

fn call_at_mut(view: &mut ThreadView, index: usize) -> &mut ToolCall {
    match &mut view.entries[index] {
        Entry::ToolCall(tool_call) => tool_call,
        entry => panic!("not a tool call: {entry:?}"),
    }
}

/// A long command streams into a call the client opened the thread on cut short: each chunk
/// moves the end its row shows, not the whole output; opened midway, it's whole, and what
/// streams after goes onto all of it.
#[test]
fn a_long_command_streams_into_a_call_held_cut_short_then_fetched() {
    let mut view = ThreadView {
        state: ThreadState::default(),
        entries: vec![
            Entry::UserMessage("build it".into()),
            Entry::ToolCall(running_command(64 * 1024)),
        ],
    };
    let mut copies = Copies::open(&view);
    assert!(copies.client.1.contains_key(&1), "sent cut short");
    let chunk = "Compiling another crate with a long name\n";
    for _ in 0..20 {
        call_at_mut(&mut view, 1).text[0].push_str(chunk);
        let bytes = copies.send(&view);
        assert!(bytes > 0 && bytes < 1024, "{bytes} bytes for a chunk");
        assert_eq!(
            copies.client.0.entries[1],
            preview_entry(1, &view.entries[1]).0
        );
        assert_eq!(
            copies.client.1.get(&1),
            preview_entry(1, &view.entries[1]).1.as_ref()
        );
    }

    copies.fetch_calls(&view, &[1]);
    assert!(copies.client.1.is_empty());
    assert_eq!(copies.client.0.entries[1], view.entries[1]);
    for _ in 0..20 {
        call_at_mut(&mut view, 1).text[0].push_str(chunk);
        let bytes = copies.send(&view);
        assert!(bytes < chunk.len() + 300, "{bytes} bytes for a chunk");
        assert_eq!(copies.client.0.entries[1], view.entries[1]);
    }
    let call = call_at_mut(&mut view, 1);
    call.text[0].push_str("Exit code 0\n```");
    call.status = acp::ToolCallStatus::Completed;
    copies.send(&view);
    assert_eq!(copies.client.0, view);
}

/// Before it's opened, the call ends: the client holds its new preview, and opening it
/// later fetches it as it ended.
#[test]
fn a_call_held_cut_short_ends_cut_short() {
    let mut view = ThreadView {
        state: ThreadState::default(),
        entries: vec![
            Entry::UserMessage("build it".into()),
            Entry::ToolCall(running_command(64 * 1024)),
        ],
    };
    let mut copies = Copies::open(&view);
    let call = call_at_mut(&mut view, 1);
    call.text[0].push_str("Exit code 0\n```");
    call.status = acp::ToolCallStatus::Completed;
    copies.send(&view);
    assert_eq!(
        call_at(&copies.client.0, 1).status,
        acp::ToolCallStatus::Completed
    );
    assert!(
        call_at(&copies.client.0, 1).text[0].ends_with("Exit code 0\n```"),
        "its row reads how it ended"
    );
    copies.fetch_calls(&view, &[1]);
    assert_eq!(copies.client.0, view);
}

/// Entries the client hasn't fetched get no changes; once fetched, they do.
#[test]
fn entries_not_fetched_get_no_changes() {
    let mut view = long_thread(40, 3, 100);
    let mut copies = Copies::open(&view);
    let start = copies
        .client
        .0
        .entries
        .iter()
        .position(|entry| *entry != Entry::Unloaded);
    let start = start.expect("a window");
    assert!(start > 4);
    view.entries[1] = Entry::AgentMessage("an older entry changed".into());
    assert_eq!(copies.send(&view), 0, "nothing for what isn't held");

    let page = copies.fetch_page(&view, start, Some(0));
    assert_eq!(page.start, 0);
    assert_eq!(
        copies.client.0.entries[1],
        Entry::AgentMessage("an older entry changed".into())
    );
    view.entries[1] = Entry::AgentMessage("and again".into());
    assert!(copies.send(&view) > 0);
}

/// A call the agent asks about goes whole, as answering it needs it all, and stays whole.
#[test]
fn a_call_asked_about_goes_whole() {
    let mut view = ThreadView {
        state: ThreadState::default(),
        entries: vec![
            Entry::UserMessage("build it".into()),
            Entry::ToolCall(running_command(64 * 1024)),
        ],
    };
    let mut copies = Copies::open(&view);
    assert!(copies.client.1.contains_key(&1));
    view.state
        .permission_requests
        .push(crate::thread::PermissionRequest {
            tool_call_id: call_at(&view, 1).id.clone(),
            title: "Run it?".into(),
            options: Vec::new(),
            subagent_card: None,
        });
    copies.send(&view);
    assert!(copies.client.1.is_empty());
    assert_eq!(copies.client.0.entries[1], view.entries[1]);

    view.state.permission_requests.clear();
    call_at_mut(&mut view, 1).text[0].push_str("more\n");
    copies.send(&view);
    assert_eq!(copies.client.0, view);
}

/// A conversation shortened before a call held cut short (an edit of an older message) drops
/// what was left out of it.
#[test]
fn shortening_drops_what_was_left_out() {
    let mut view = ThreadView {
        state: ThreadState::default(),
        entries: vec![
            Entry::UserMessage("build it".into()),
            Entry::ToolCall(command("build", 64 * 1024)),
        ],
    };
    let mut copies = Copies::open(&view);
    assert!(copies.client.1.contains_key(&1));
    view.entries.truncate(1);
    copies.send(&view);
    assert!(copies.client.1.is_empty());
    view.entries
        .push(Entry::AgentMessage("Something else".into()));
    copies.send(&view);
    assert_eq!(copies.client.0, view);
}
