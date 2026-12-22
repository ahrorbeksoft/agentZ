//! The conversation with one agent. Layout, spacing and colors follow Zed's agent thread view
//! (`agent_ui::conversation_view::thread_view`).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::AgentId;
use agentz_protocol::workspace::ProjectGit;
use collections::{HashMap, HashSet};
use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FollowMode, Hsla,
    ImageSource, KeyBinding, ListAlignment, ListState, Pixels, Point, ScrollHandle, Stateful,
    Subscription, Task, Window,
};
use markdown::Markdown;
use projects::{ProjectId, ThreadId};
use text_input::{ChipId, TextInput, TextInputEvent, secondary};
use ui::{ContextMenu, PopoverMenuHandle, ScrollAxes, Scrollbars, WithScrollbar as _, prelude::*};

mod activity_bar;
mod agent_picker;
mod artifacts;
mod attachments;
mod background_tasks_section;
mod checkout_pickers;
mod composer;
mod conversation;
mod delegation;
mod delivery;
mod described_calls;
mod dictation;
mod drafts;
mod entries;
mod failed_turns;
mod file_chips;
mod files;
mod find;
mod forks;
mod format;
mod handoffs;
mod header;
mod images;
mod keeping;
mod layout;
mod limit_notice;
mod mcp_sign_in;
mod mentions;
mod message_edits;
mod message_menu;
mod message_secrets;
mod messages;
mod model_picker_targets;
mod model_settings;
mod motion;
mod new_thread;
mod new_thread_choices;
mod notices;
mod panes;
mod permissions;
mod phone;
mod phone_composer;
mod phone_docks;
mod phone_sheet;

pub(crate) use phone_sheet::PhoneSheet;
mod open_subthread;
mod prompt_history;
mod prompt_suggestion;
mod read_lines;
mod rendered_markdown;
mod reply_footer;
mod secret_requests;
mod send_button;
mod sending;
mod setup_cards;
mod subthread_card;
mod subthread_head;
pub(crate) mod subthreads;
mod thread_media;
mod thread_panel;
mod timeline;
mod tool_call;
mod tool_call_block;
mod tool_call_body;
mod tool_call_details;
mod tool_call_label;
mod tool_call_live;
mod turn_marks;
mod turn_rail;
mod usage;
mod who_answers;
mod work_group_steps;
mod work_groups;
mod workspace_setup;

pub(crate) use drafts::ComposerDraft;
use drafts::{UnsentDraft, unsent_prompt};
pub(crate) use format::{diff_stat, format_elapsed};
pub(crate) use header::confirm_delete_thread;
use images::{ComposerImage, HoveredImage};
pub(crate) use rendered_markdown::chat_style as chat_markdown_style;
pub(crate) use thread_media::{MediaPlace, ThreadMedia};
pub(crate) use thread_panel::{ChangeStat, load_change_stat, render_changes_button};
use timeline::Row;
use turn_rail::TurnRailHover;
use work_groups::is_work;

use crate::mention_menu::{Mention, MentionKind, MentionMatch, MentionQuery};

use crate::agent_icons::agent_logo_or;
use crate::agent_login::{AgentLogin, LoginDialog, LoginLayout};
use crate::attachment_image::{ImageViewer, ViewedImage};
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::AgentIcon;
use crate::elicitation_card::{ElicitationCard, sync_elicitation_cards};
use crate::image_markup::MarkedImage;
use crate::machines::ThreadKey;
use crate::model_picker::ModelPicker;
use crate::project_store::ProjectStore;
use crate::registry_store::AgentRegistryStore;
use crate::server_client::ServerClient;
use crate::terminal_drawer::TerminalDrawer;
use crate::terminal_view::TerminalView;
use crate::thread_entity::AgentThread;
use crate::thread_find::ThreadFind;
use crate::thread_inspector::ThreadInspector;

pub(crate) const KEY_CONTEXT: &str = "AgentComposer";
const RENAME_KEY_CONTEXT: &str = "ThreadHeaderRename";
/// The whole thread view, so a subthread's keys work wherever its focus is.
pub(crate) const THREAD_KEY_CONTEXT: &str = "AgentThread";
/// The find bar's, around its query.
pub(crate) const FIND_KEY_CONTEXT: &str = "AgentThreadFind";

gpui::actions!(
    agent,
    [
        /// Completes the highlighted slash command in the message editor.
        AcceptSlashCommand,
        /// Opens the thread that delegated the open subthread, or that the open subchat is
        /// beside.
        OpenParentThread,
        /// Starts a subchat beside the open thread (t3code's side chat), which opens full
        /// screen.
        StartSubchat,
        /// Shows or hides the thread's details card.
        ToggleThreadDetails,
        /// Answers the first permission request waiting with its first "allow once" choice.
        AllowOnce,
        /// Answers the first permission request waiting with its first "always allow" choice.
        AllowAlways,
        /// Answers the first permission request waiting with its first "reject once" choice.
        RejectOnce,
        /// Raises the agent's reasoning effort to its next level, from the highest to the lowest.
        IncreaseEffort,
        /// Lowers the agent's reasoning effort to its previous level, from the lowest to the
        /// highest.
        DecreaseEffort,
        /// Opens the model picker, or closes it.
        ToggleModelSelector,
        /// Moves the thread to the agent's next favorite model, in their order, wrapping around.
        CycleFavoriteModels,
        /// Moves the thread to the agent's next mode, wrapping around.
        CycleModeSelector,
        /// Pastes the clipboard's text into the message editor as it is, however long.
        PasteRaw,
        /// Sends the next queued message now, stopping the turn.
        SendNextQueuedMessage,
        /// Takes the next queued message back into the message editor to edit.
        EditFirstQueuedMessage,
        /// Clears every message from the queue.
        ClearMessageQueue,
        /// Scrolls the conversation to the user's message before the one at its top.
        ScrollOutputToPreviousMessage,
        /// Scrolls the conversation to the user's next message below its top.
        ScrollOutputToNextMessage,
        /// Finds text in the conversation, or, with find open, selects its query to type over.
        FindInThread,
        /// Goes to the next match in the conversation.
        SelectNextThreadMatch,
        /// Goes to the previous match in the conversation.
        SelectPreviousThreadMatch,
        /// Closes find and puts the cursor back in the message editor.
        DismissThreadSearch,
        /// Matches only text in the query's case, or any case.
        ToggleCaseSensitive,
        /// Matches only whole words, or any text.
        ToggleWholeWord,
        /// Reads the query as a regular expression, or as typed.
        ToggleRegex,
    ]
);

/// Picks the favorite model with this number, counting from 0 (⌘1–⌘9).
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = agent, no_json)]
pub struct PickFavorite(pub usize);

/// t3code's conversation column, 46rem.
const MAX_CONTENT_WIDTH: Pixels = px(736.);
/// Every header along the top of a view: the thread, terminal and diff toolbars, the
/// workspace tabs (`ui::Tab`) and pane headers, and the sidebars' search and settings
/// rows, so their bottom borders line up.
pub(crate) const TOOLBAR_HEIGHT: Pixels = px(36.);

/// t3code's default drawer height.
const DRAWER_HEIGHT: Pixels = px(280.);

/// The strip along a panel's edge that drags to resize it.
pub(crate) const RESIZE_EDGE_SIZE: Pixels = px(6.);

pub fn init(cx: &mut App) {
    crate::dictation::session::init(cx);
    dictation::bind_keys(cx);
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new(
            "escape",
            menu::Cancel,
            Some(thread_panel::BLOCKS_MENU_KEY_CONTEXT),
        ),
        // Only acted on while the slash-command menu is open.
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("tab", AcceptSlashCommand, Some(KEY_CONTEXT)),
        // Zed's key for cycling the thinking effort steps up; with Shift, down. Shift-' is read
        // as `"`, with no Shift.
        KeyBinding::new("ctrl-'", IncreaseEffort, Some(KEY_CONTEXT)),
        KeyBinding::new("ctrl-\"", DecreaseEffort, Some(KEY_CONTEXT)),
        // Zed's keys for its model selector and favorites: ⌥⌘/ (Ctrl-Alt-/ on Linux) and ⌥⇥.
        KeyBinding::new(secondary!("alt-/"), ToggleModelSelector, Some(KEY_CONTEXT)),
        KeyBinding::new("alt-tab", CycleFavoriteModels, Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("1"), PickFavorite(0), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("2"), PickFavorite(1), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("3"), PickFavorite(2), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("4"), PickFavorite(3), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("5"), PickFavorite(4), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("6"), PickFavorite(5), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("7"), PickFavorite(6), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("8"), PickFavorite(7), Some(KEY_CONTEXT)),
        KeyBinding::new(secondary!("9"), PickFavorite(8), Some(KEY_CONTEXT)),
        // Zed's key for its mode selector.
        KeyBinding::new("shift-tab", CycleModeSelector, Some(KEY_CONTEXT)),
        // Zed's key for pasting as it is, which t3code takes for a large paste typed in.
        KeyBinding::new(secondary!("shift-v"), PasteRaw, Some(KEY_CONTEXT)),
    ]);
    // Zed's keys for its message queue.
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new(
                "cmd-shift-alt-enter",
                SendNextQueuedMessage,
                Some(KEY_CONTEXT),
            ),
            KeyBinding::new("cmd-ctrl-e", EditFirstQueuedMessage, Some(KEY_CONTEXT)),
            KeyBinding::new("cmd-alt-backspace", ClearMessageQueue, Some(KEY_CONTEXT)),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new(
                "ctrl-shift-alt-enter",
                SendNextQueuedMessage,
                Some(KEY_CONTEXT),
            ),
            KeyBinding::new("ctrl-alt-e", EditFirstQueuedMessage, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-alt-backspace", ClearMessageQueue, Some(KEY_CONTEXT)),
        ]);
    }
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(RENAME_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(RENAME_KEY_CONTEXT)),
        // Zed's `use_modifier_to_send`: Cmd-Enter sends and Enter makes a new line.
        KeyBinding::new(
            "enter",
            text_input::Newline,
            Some("AgentComposer && use_modifier_to_send > TextInput"),
        ),
        KeyBinding::new(
            secondary!("enter"),
            menu::Confirm,
            Some("AgentComposer && use_modifier_to_send > TextInput"),
        ),
        // While a menu is open for the composer, its keys act in the menu rather than in the
        // composer's lines.
        KeyBinding::new("up", menu::SelectPrevious, Some("TextInput && menu")),
        KeyBinding::new("down", menu::SelectNext, Some("TextInput && menu")),
        KeyBinding::new("enter", menu::Confirm, Some("TextInput && menu")),
        // Zed's key for copying what's selected in a message.
        KeyBinding::new(secondary!("c"), markdown::Copy, Some("Markdown")),
        // Zed's Go Back in its agent thread, which leaves a subagent for its parent. Ctrl on
        // macOS too, as in Zed.
        KeyBinding::new("ctrl--", OpenParentThread, Some(THREAD_KEY_CONTEXT)),
        // Without a composer, which has its own: back from a subthread in Full Screen.
        KeyBinding::new("escape", menu::Cancel, Some(THREAD_KEY_CONTEXT)),
        // Zed's keys for going between the user's messages, from anywhere in the thread. A
        // terminal keeps them for its scrollback.
        KeyBinding::new(
            "shift-pageup",
            ScrollOutputToPreviousMessage,
            Some(THREAD_KEY_CONTEXT),
        ),
        KeyBinding::new(
            "shift-pagedown",
            ScrollOutputToNextMessage,
            Some(THREAD_KEY_CONTEXT),
        ),
        // Zed's thread search bar's keys.
        KeyBinding::new("enter", SelectNextThreadMatch, Some(FIND_KEY_CONTEXT)),
        KeyBinding::new(
            "shift-enter",
            SelectPreviousThreadMatch,
            Some(FIND_KEY_CONTEXT),
        ),
        KeyBinding::new("escape", DismissThreadSearch, Some(FIND_KEY_CONTEXT)),
    ]);
    // Zed's keys for its thread search, from anywhere in the thread. A terminal keeps its own
    // Find; on Linux the shell keeps these keys too, as Zed's terminal does.
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-f", FindInThread, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("cmd-g", SelectNextThreadMatch, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new(
                "cmd-shift-g",
                SelectPreviousThreadMatch,
                Some(THREAD_KEY_CONTEXT),
            ),
            KeyBinding::new("alt-cmd-c", ToggleCaseSensitive, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("alt-cmd-w", ToggleWholeWord, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("alt-cmd-x", ToggleRegex, Some(THREAD_KEY_CONTEXT)),
        ]);
    } else {
        let context = Some("AgentThread && !Terminal");
        cx.bind_keys([
            KeyBinding::new("ctrl-f", FindInThread, context),
            KeyBinding::new("f3", SelectNextThreadMatch, context),
            KeyBinding::new("shift-f3", SelectPreviousThreadMatch, context),
            KeyBinding::new("alt-c", ToggleCaseSensitive, context),
            KeyBinding::new("alt-w", ToggleWholeWord, context),
            KeyBinding::new("alt-r", ToggleRegex, context),
        ]);
    }
    // Zed's keys for answering a permission request.
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-y", AllowOnce, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("cmd-alt-y", AllowAlways, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("cmd-alt-z", RejectOnce, Some(THREAD_KEY_CONTEXT)),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("shift-alt-a", AllowOnce, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("shift-alt-q", AllowAlways, Some(THREAD_KEY_CONTEXT)),
            KeyBinding::new("shift-alt-x", RejectOnce, Some(THREAD_KEY_CONTEXT)),
        ]);
    }
    crate::attachment_image::init(cx);
}

/// Identifies one rendered piece of markdown: an entry, and which part of it.
type MarkdownKey = (usize, usize);

/// Streamed markdown waiting to be appended. Its text is the whole suffix after the markdown's
/// flushed source, not one chunk, so later chunks replace it instead of duplicating it.
struct PendingMarkdownAppend {
    text: String,
    _flush: Task<()>,
}

/// Where an image is in its entry's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ImagePlace {
    /// A tool call's image, by its index.
    Tool(usize),
    /// An image in one of the entry's markdowns, by where it starts in it.
    Markdown { part: usize, offset: usize },
    /// An image the turn's work viewed, under its work group's line, by its place there.
    Viewed(usize),
}
/// The [`MarkdownKey`] part holding a tool call's raw input.
const RAW_INPUT_PART: usize = usize::MAX;
/// The [`MarkdownKey`] part holding the summary of the first subthread a task notice announced
/// ([`summary_part`]).
const SUMMARY_PART: usize = usize::MAX - 1;
/// The [`MarkdownKey`] part holding what the agent sent of a tool call, once the user asked
/// to see it.
const SENT_PART: usize = usize::MAX - 2;

/// The [`MarkdownKey`] part holding the summary of a notice's subthread, by its place among
/// them.
fn summary_part(position: usize) -> usize {
    SUMMARY_PART - position
}

pub enum AgentViewEvent {
    Unarchive,
    /// Show another thread: a subthread from its card, or a subthread's parent.
    OpenThread(ThreadId),
    /// Show a thread on another machine: the parent of a task delegated from there.
    OpenThreadOn(ThreadKey),
    /// The details card's changes: show the diff panel against the base branch.
    OpenChangesAgainstBase,
    /// An open subthread's result: show everything the thread changed.
    OpenChanges,
    /// Ask before a destructive action, in the shell's modal layer.
    Confirm(ConfirmRequest),
    /// A server's sign-in card's Sign In or Authenticate: the dialog over the thread.
    OpenMcpSignIn(Entity<crate::mcp_sign_in::McpSignInDialog>),
    /// The composer's Secret… or `/secret`: Add a secret over the thread.
    OpenAddSecret(Entity<crate::message_secret::AddSecretDialog>),
    /// The header's project was clicked: a new thread in it, as in t3code.
    NewThreadInProject(ProjectId),
    /// The new thread was made again with another agent, account, checkout or machine, or as
    /// a terminal: show `thread` in its place, with `draft` in its composer. This one is
    /// deleted right after.
    Replaced {
        thread: ThreadKey,
        draft: ComposerDraft,
    },
    /// A subthread or subchat opened as a tab: show it in the tabbed panel beside the thread.
    OpenInPanel(ThreadKey),
    /// A file picked in the explorer, or a link to one in a message: show it as a tab of the
    /// tabbed panel, at `line` (from 1). Tool calls never do: they open to it in place.
    OpenFile {
        path: PathBuf,
        line: Option<u32>,
    },
    /// The explorer beside a file in Full Screen was left: the thread comes back.
    BackToThread,
    /// The header's panel button: the tabbed panel shows or hides.
    TogglePanel,
    /// ⌘J with the terminals in the tabbed panel: their tab shows, or the panel hides.
    ToggleTerminalTab,
    /// The terminals' Full Screen, as a tab: the panel's.
    TerminalTabFullScreen,
    /// The terminals' last one closed, as a tab: the tab closes.
    TerminalTabClosed,
    /// Manage Models…, from the model picker: the agent's Models tab on the thread's machine.
    OpenAgentModels {
        agent_id: AgentId,
    },
    /// A tool row's link to the setting an agent changed, on the thread's machine.
    OpenSettingsPlace(agentz_protocol::setup::SettingsPlace),
}

/// One placeholder in every state, as t3code's composer has (PR #24865); a login the agent needs
/// is asked for over the composer.
const COMPOSER_PLACEHOLDER: &str = "Message the agent…";
/// A subthread's, from `design/composer-subthreads` topic 9.
const SUBTHREAD_PLACEHOLDER: &str = "Message the subthread…";
/// As picked in `design/composer/`: growing with the text to eight lines, then scrolling.
const COMPOSER_MAX_LINES: usize = 8;
/// t3code's editor rests two lines tall (`min-h-[…2lh…]`, `ComposerPromptEditorTiptap.tsx`).
const COMPOSER_MIN_LINES: usize = 2;

pub struct AgentView {
    thread_id: ThreadId,
    /// Focused instead of the message editor on a subthread, which has none.
    focus_handle: FocusHandle,
    /// Archived threads stay readable but take no new messages until they're unarchived.
    is_archived: bool,
    /// In a workspace pane, the pane's header shows the title and the agent options, so the
    /// thread doesn't stack a second header under it. There it has no terminal drawer, as
    /// the workspace has shells beside it, and no changes, which the shell shows only beside
    /// the Threads view's thread.
    is_in_pane: bool,
    /// A tab of the shell's tabbed panel: shown as in a pane, but beside a thread.
    is_panel_tab: bool,
    in_mobile_shell: bool,
    /// Where the composer is in the window, as last drawn, and how it shows that it takes a
    /// thread held from the sidebar.
    composer_bounds: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
    thread_place: Option<crate::thread_place::PlaceLook>,
    /// Touch-driven layout (a phone, or a coarse pointer), set at the render's top.
    touch_layout: bool,
    /// The phone composer's expanded card: the pill grows once tapped and only collapses
    /// back on a tap on the conversation while it's empty (`design/mobile-view`, topic 8 A).
    phone_composer_open: bool,
    /// The bottom sheet open over the window (topic 9): the phone's replacement for the
    /// desktop's popover menus.
    phone_sheet: Option<phone_sheet::PhoneSheet>,
    /// Where the open sheet's content is scrolled.
    phone_sheet_scroll: ScrollHandle,
    /// Kept hidden by the shell, to show again at once (`keeping.rs`).
    is_kept: bool,
    /// Whether the shell shows this thread's changes beside it.
    is_diff_open: bool,
    /// The tabbed panel beside this thread: whether it shows, or `None` when it has nothing
    /// to show (a chat with no tabs, or a thread not in the Threads view).
    tabbed_panel: Option<bool>,
    thread: Entity<AgentThread>,
    title: SharedString,
    /// The thread's machine.
    client: Entity<ServerClient>,
    store: Entity<ProjectStore>,
    registry: Entity<AgentRegistryStore>,
    /// The thread's agent, which follows the store's as the thread goes on with another.
    agent_id: Option<AgentId>,
    composer: Entity<TextInput>,
    /// The Copy menu over a message's text: the menu, where it opened, whether a touch
    /// opened it, and the subscription that clears it.
    message_menu: Option<(Entity<ContextMenu>, Point<Pixels>, bool, Subscription)>,
    /// The conversation: a head row, the entries, then a tail row, drawn only where visible
    /// (Zed's thread list).
    list_state: ListState,
    /// The conversation's width when it was last drawn, which places the turn rail.
    conversation_width: Pixels,
    /// The conversation list's height when its contents were last built.
    conversation_height: Pixels,
    /// The view's width, set as its contents are laid out, which the header and composer
    /// fit; zero until it's first drawn.
    view_width: Pixels,
    /// Its height, which the new thread screen fits.
    view_height: Pixels,
    /// The window's rem size when the view was last laid out, which the panel's width
    /// follows.
    rem_size: Pixels,
    turn_rail_hover: TurnRailHover,
    /// Where the turn rail's strips were last drawn, to find the turn under the mouse.
    turn_rail_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The entries' revisions the rows and markdowns were last synced with.
    synced_revisions: Vec<u64>,
    markdowns: HashMap<MarkdownKey, Entity<Markdown>>,
    /// Each markdown's row is measured again when it changes, as when it's parsed. Keyed
    /// like the markdowns so both are pruned together when entries go.
    markdown_subscriptions: HashMap<MarkdownKey, Subscription>,
    /// Streaming chunks awaiting the next markdown append, coalesced so a long reply doesn't
    /// copy and reparse its whole text for every chunk.
    pending_markdown_appends: HashMap<MarkdownKey, PendingMarkdownAppend>,
    /// The markdown keys each synced entry made, so pruning them doesn't scan unchanged entries.
    markdown_keys_by_entry: HashMap<usize, Vec<MarkdownKey>>,
    /// Diff line counts found when each tool call last changed, so a collapsed edit doesn't
    /// split its files' lines again on every frame.
    tool_diff_stats: HashMap<acp::ToolCallId, (usize, usize)>,
    /// The thread's first fetched entry when the rows were laid out: older ones fetched
    /// since come in above without moving what's in view.
    laid_out_first_loaded: usize,
    /// A turn above what's fetched, to scroll to once it is.
    turn_to_reveal: Option<usize>,
    /// Tool calls the user opened or closed, relative to their default (those with images
    /// open, others closed).
    toggled_tool_calls: HashSet<acp::ToolCallId>,
    /// The lines of the reads opened, and those still waiting for their bodies.
    opened_reads: HashMap<acp::ToolCallId, read_lines::OpenedRead>,
    waiting_reads: HashSet<acp::ToolCallId>,
    /// Images drawn while they were still loading, by their entry and place in it: their rows
    /// are measured again once they're there, since their size wasn't known. Markdown draws
    /// its images after the view has rendered, so it's shared with it.
    loading_images: Rc<RefCell<HashMap<(usize, ImagePlace), ImageSource>>>,
    /// The tool calls showing what their agent sent (their row's menu).
    shown_sent: HashSet<acp::ToolCallId>,
    described_calls: described_calls::DescribedCalls,
    /// The conversation's rows ([`timeline::lay_out`]), which the list draws.
    rows: Vec<Row>,
    /// The row each entry is drawn in, or folded under.
    entry_rows: Vec<usize>,
    /// The finished turns the user opened, by their first entry ([`TurnHead::start`]).
    opened_turns: HashSet<usize>,
    /// The opened turns folding, whose rows shrink away before they go.
    closing_turns: HashSet<usize>,
    /// The rows of turns' folds growing or shrinking as they open or fold.
    fold_motions: Vec<motion::FoldMotion>,
    /// What the user opened or closed in the last 200 ms (a tool call's details, a run's
    /// steps, a folded message, the queue): when, and whether it's closing, its content then
    /// staying drawn while its height shrinks.
    moving_contents: HashMap<SharedString, motion::ContentMotion>,
    /// The runs of work the user opened, by their first step.
    opened_groups: HashSet<usize>,
    /// Where each opened run's steps are scrolled, by its first step: they scroll past 18 rem.
    group_scrolls: RefCell<HashMap<usize, work_group_steps::StepsScroll>>,
    /// The reply being read aloud, and the speech reading it.
    reading_aloud: Option<(usize, Task<()>)>,
    /// Whether the rows were laid out with the thinking row wanted ([`Self::thinks`]).
    laid_out_thinking: bool,
    /// Whether the conversation was scrolled to its end when it was last drawn, for the
    /// Scroll to End pill.
    drawn_at_end: bool,
    /// The details in the panel at the thread's right (`render_thread_panel`): none in a
    /// workspace pane, whose header has the thread's controls.
    inspector: Option<Entity<ThreadInspector>>,
    _inspector_events: Vec<Subscription>,
    /// The panel's file explorer, while it's been opened.
    file_explorer: files::FilesState,
    /// Whether the panel shows beside the conversation, which the header's button toggles.
    is_inspector_open: bool,
    /// Where the view is too narrow for the panel beside the conversation, whether it floats
    /// over it, opened from the header's button.
    is_inspector_floating: bool,
    /// The shell has no room for the panel beside the conversation (`set_undocked`).
    is_panel_undocked: bool,
    /// Settings › Appearance › Thread panel is Card: the panel sits over the conversation's
    /// top right rather than docked beside it (`design/panels`, topic 1 A). Read as it draws.
    is_panel_card: bool,
    /// A block of the panel being dragged, and its "Choose what to show" menu.
    panel_blocks: thread_panel::PanelBlocksState,
    /// Settings › Threads' "Show thinking", as the rows were laid out with it.
    shows_thoughts: bool,
    toggled_thoughts: HashSet<usize>,
    /// The compactions whose summary is open.
    expanded_compactions: HashSet<usize>,
    /// The compaction whose just-opened summary is scrolled into view once it's laid out.
    revealed_compaction: Rc<Cell<Option<usize>>>,
    /// Whether the conversation followed its end when that compaction opened.
    revealed_compaction_followed_tail: Rc<Cell<bool>>,
    /// The messages from other agents opened from their folded line.
    expanded_messages: HashSet<usize>,
    plan_expanded: bool,
    /// The find bar, while it's open.
    find: Option<ThreadFind>,
    /// What each of the composer's chips mentions.
    mentions: HashMap<ChipId, Mention>,
    /// Files of this Mac being sent to another machine's thread, by their chips, which mention
    /// them once they're there.
    uploads: HashMap<ChipId, Task<()>>,
    /// The message was sent while files were still on their way, so it goes once they're there.
    send_after_uploads: bool,
    /// Send was pressed while the machine was switching routes: the message goes once it's
    /// back, or stays in the composer if it shows as offline (`design/connections`, 6 A).
    send_when_connected: bool,
    /// The composer's images marked up, by their chips. The marks are drawn into a copy of
    /// each only as the message is sent, so they stay editable until then.
    marked_chips: HashMap<ChipId, MarkedImage>,
    /// Why a pasted or dropped file couldn't be attached.
    attachment_error: Option<SharedString>,
    hovered_image: Option<HoveredImage>,
    hovered_file: Option<file_chips::HoveredFile>,
    /// The images to show in the viewer and which of them first, and the composer's image to
    /// mark up, which opens at the next render, where the window is.
    pending_image_viewer: Option<(Vec<ViewedImage>, usize, Option<ComposerImage>)>,
    image_viewer: Option<(Entity<ImageViewer>, Vec<Subscription>)>,
    /// The `@query` the composer's cursor is at, while its menu is open.
    mention_query: Option<MentionQuery>,
    mention_kind: MentionKind,
    mention_matches: Vec<MentionMatch>,
    mention_index: usize,
    mention_menu_scroll: crate::mention_menu::MenuScroll,
    /// The `@` whose menu the user closed.
    mention_dismissed_at: Option<usize>,
    /// The thread folder's files, for @, once asked for.
    files: Option<agentz_protocol::FileListing>,
    files_loading: bool,
    /// The files arrived, or the kind changed, since the matches were found.
    files_changed: bool,
    _files_load: Task<()>,
    queue_expanded: bool,
    command_menu_index: usize,
    command_menu_scroll: crate::mention_menu::MenuScroll,
    /// The composer text for which the user dismissed the slash-command menu.
    command_menu_dismissed_for: Option<SharedString>,
    /// The sent prompt Up put in the composer, and the draft it replaced.
    prompt_history: Option<prompt_history::PromptHistoryPosition>,
    /// Where a press of 🌐 (fn) is on its way to a dictation (`dictation/fn_key.rs`).
    fn_key: dictation::FnKey,
    /// What each subthread changed, for its row.
    subthread_changes: HashMap<ThreadId, ChangeStat>,
    /// The turn completion each subthread's changes were last asked for at.
    subthread_changes_asked_for: HashMap<ThreadId, Option<SystemTime>>,
    _subthread_change_loads: HashMap<ThreadId, Task<()>>,
    /// Subthreads at any depth waiting for a permission answer, which is given here (t3code).
    blocked_subthreads: HashMap<ThreadId, (Entity<AgentThread>, Subscription)>,
    /// The subthreads at work with a line in a card, which says what they do now: the agent's
    /// own subagents and those `delegate_task` started.
    subagent_threads: HashMap<ThreadId, (Entity<AgentThread>, Subscription)>,
    /// The subthreads each `delegate_task` or `delegate_tasks` call started, and each card of
    /// the agent's own subagents, by the call's entry, in order.
    delegated_subthreads: BTreeMap<usize, Vec<ThreadId>>,
    /// The subthreads' results unfolded to the whole of them, by their notice's entry and
    /// subthread.
    opened_results: HashSet<(usize, ThreadId)>,
    /// The subthreads whose question is open under their line in the card, to be answered.
    answering_subthreads: HashSet<ThreadId>,
    /// An open subthread's task line and result, over its work.
    subthread_head: subthread_head::SubthreadHead,
    /// How many rows the card of started subthreads, or how many results a notice, shows, by
    /// its entry, once the user asked for more than [`SUBTHREADS_INITIAL_COUNT`].
    shown_subthreads: HashMap<usize, usize>,
    /// The thread's terminals (t3code's drawer). Kept while hidden, so its layout stays.
    drawer: Option<(Entity<TerminalDrawer>, Subscription)>,
    is_drawer_open: bool,
    /// The focus of a drawer whose last terminal ended, for the composer to take over.
    ended_drawer_focus: Option<FocusHandle>,
    /// The drawer's height, as its top edge was last dragged.
    drawer_height: Pixels,
    /// The drawer fills the thread's area.
    drawer_full_screen: bool,
    /// The drawer is a tab of the tabbed panel, not under the conversation.
    is_terminal_in_panel: bool,
    /// That tab shows, so nothing in its terminals runs out of sight.
    is_terminal_tab_shown: bool,
    /// The terminals the agent runs its commands in, by the ids it got, shown in their tool
    /// calls.
    tool_terminals: HashMap<String, Entity<TerminalView>>,
    /// The agent's login methods, shown in an empty thread while it needs a login.
    login: Entity<AgentLogin>,
    /// The login after a message, opened from the line over the composer.
    login_dialog: Option<(Entity<LoginDialog>, Subscription)>,
    /// What the agent is asking the user, by ACP's `elicitation/create`.
    elicitation_cards: Vec<Entity<ElicitationCard>>,
    /// The server's open setup cards on this thread.
    setup_cards: Vec<Entity<crate::setup_card::SetupCardView>>,
    /// The answered cards whose rows were remeasured for their folded line.
    folded_setup_cards: Vec<u64>,
    /// The secrets the agent waits for (`request_secret`, design/secrets).
    secret_cards: Vec<Entity<crate::secret_card::SecretCard>>,
    /// Subthreads at any depth waiting for input, whose secret requests are answered here too.
    secret_subthreads: HashMap<ThreadId, secret_requests::SecretSubthread>,
    /// The header title's menu: Pin, Rename, Regenerate Title, Archive, Delete.
    title_menu: PopoverMenuHandle<ContextMenu>,
    /// The who-answers chip's picker, which ⌥⌘/ opens.
    model_menu: PopoverMenuHandle<ModelPicker>,
    /// The picker while it's open, and for which composer, so it follows the thread to the
    /// agent or account picked in it.
    open_model_picker:
        Rc<RefCell<Option<(agent_picker::PickerFor, gpui::WeakEntity<ModelPicker>)>>>,
    /// Search, tab and scroll carried over from the draft this view replaced, consumed on the
    /// picker's first layout.
    pending_picker_restore: Rc<RefCell<Option<crate::model_picker::PickerSnapshot>>>,
    /// Choices just picked while a draft replacement or agent switch is still starting its
    /// session, so the chip and picker show the picked model immediately.
    pending_model_choices: Option<(
        AgentId,
        Option<agentz_protocol::accounts::AccountId>,
        projects::ConfigValueChoices,
    )>,
    /// The header's title, while it's renamed in place.
    rename_input: Entity<TextInput>,
    renaming: bool,
    /// The title the thread had as its rename started, which Escape goes back to.
    rename_start: Option<crate::project_store::RenameStart>,
    _rename_blur: Option<Subscription>,
    /// The composer's handoff chip that shows what goes to the agent, by when its handoff was
    /// made.
    expanded_handoff: Option<SystemTime>,
    /// [`Self::fork_divider_rows`] as last measured.
    synced_fork_rows: Vec<usize>,
    /// Why a switch to another agent or account, a fork or its merge back, or the limit
    /// notice's Continue at the reset, Snooze Until Reset or Use Reset,
    /// didn't work.
    continue_error: Option<SharedString>,
    /// Fork from This Response, while the fork is being made.
    forking: Option<Task<()>>,
    /// The user's message being edited in the composer (Edit from Here).
    editing: Option<message_edits::EditingMessage>,
    /// The queued message in the composer to edit, which keeps its place in the queue until
    /// Send updates it.
    editing_queued: Option<u64>,
    /// What the edits whose divider was opened replaced, by when each was made.
    replaced_messages: HashMap<SystemTime, message_edits::ReplacedMessages>,
    /// The header's Merge Back, while it's on its way.
    merging: Option<Task<()>>,
    /// The composer's switch to another agent or account, while it's on its way.
    switching_agent: Option<Task<()>>,
    /// The last non-Plan mode seen on this thread, so clicking `Plan ×` returns to it.
    last_non_plan_mode: Option<String>,
    /// Use Reset, from the limit notice or the usage gauge, while it's on its way.
    using_limit_reset: Option<Task<()>>,
    /// The panel's Refresh of the account's usage, till the read is in, and its hovered row.
    panel_usage: thread_panel::usage::PanelUsage,
    /// The limit notice was closed, until the next turn.
    limit_notice_dismissed: bool,
    failed_turns: failed_turns::FailedTurns,
    /// Details unfolded under the background work line, and whether the line fits.
    background_work_details: background_tasks_section::BackgroundWorkDetails,
    /// The made-skill notices' Add to agentZ requests on their way, by the skill's path.
    adopting_skills: HashSet<PathBuf>,
    /// Error callouts the user closed, by their text, until the view itself is gone.
    dismissed_errors: HashSet<SharedString>,
    /// The error callout opened to its full text, by its text.
    expanded_error: Option<SharedString>,
    /// The project's repository, for the new thread screen's checkout picker. Asked for the
    /// first time that screen shows.
    draft_git: Option<ProjectGit>,
    _draft_git_load: Option<Task<()>>,
    /// What's being made in place of the new thread, from its pickers.
    replacing: Option<SharedString>,
    /// Why the new thread couldn't be made again with what was picked.
    replace_error: Option<SharedString>,
    _replacing: Task<()>,
    /// What the server was last told is typed in the composer (t3code's composer draft).
    saved_unsent: UnsentDraft,
    /// The server's copy as last seen, to notice when it's discarded elsewhere.
    observed_unsent_text: Option<String>,
    _save_unsent_text: Task<()>,
    _subscriptions: Vec<Subscription>,
    _elapsed_refresh: Task<()>,
}

impl AgentView {
    pub fn new(
        thread_id: ThreadId,
        thread: Entity<AgentThread>,
        title: SharedString,
        agent_id: Option<AgentId>,
        cx: &mut Context<Self>,
    ) -> Self {
        let client = thread.read(cx).client().clone();
        let store = client.read(cx).projects().clone();
        let registry = client.read(cx).registry().clone();
        let composer = cx.new(|cx| {
            TextInput::new(COMPOSER_PLACEHOLDER, cx)
                .multi_line(COMPOSER_MAX_LINES)
                .min_lines(COMPOSER_MIN_LINES)
                .handles_paste()
                .input_action(gpui::TextInputAction::Send)
        });
        let rename_input = cx.new(|cx| TextInput::new("Thread title", cx));
        let login =
            cx.new(|cx| AgentLogin::new(thread.clone(), LoginLayout::Card, agent_id.clone(), cx));
        let mut subscriptions = vec![
            // Settings › Threads' "Show thinking" shows or hides every thought's row.
            cx.observe(
                &crate::app_settings::AppSettingsStore::global(cx),
                |this, settings, cx| {
                    let shows_thoughts = settings.read(cx).settings().show_thinking;
                    if shows_thoughts != this.shows_thoughts {
                        this.shows_thoughts = shows_thoughts;
                        this.lay_out_rows(&[], cx);
                        this.list_state.remeasure();
                    }
                    // The panel's blocks follow their order and what's shown.
                    cx.notify();
                },
            ),
            cx.subscribe(&rename_input, |this, _, _: &TextInputEvent, cx| {
                this.apply_rename(cx)
            }),
            cx.observe(&thread, |this, thread, cx| {
                if thread.read(cx).is_working() {
                    this.limit_notice_dismissed = false;
                }
                if !thread.read(cx).config_options().is_empty()
                    && this
                        .pending_model_choices
                        .as_ref()
                        .is_some_and(|(agent_id, _, _)| this.agent_id.as_ref() == Some(agent_id))
                {
                    this.pending_model_choices = None;
                    this.sync_open_model_picker(cx);
                }
                this.remember_non_plan_mode(cx);
                this.sync_entries(cx);
                this.load_waiting_reads(cx);
                sync_elicitation_cards(&mut this.elicitation_cards, &thread, cx);
                this.sync_setup_cards(cx);
                this.sync_secret_cards(cx);
                this.schedule_find_rescan(cx);
                cx.notify();
            }),
            // The agent's display name and icon come from the registry, which may load later.
            cx.observe(&registry, |_, _, cx| cx.notify()),
            cx.observe(&store, |this, _, cx| {
                this.sync_agent(cx);
                this.sync_open_model_picker(cx);
                this.sync_fork_dividers(cx);
                this.sync_blocked_subthreads(cx);
                this.load_subthread_changes(cx);
                this.sync_delegated_cards(cx);
                this.sync_subthread_head(cx);
                this.follow_discarded_unsent_text(cx);
                cx.notify();
            }),
            // Whether messages can be sent follows the machine's connection.
            cx.observe(&client, |this, client, cx| {
                this.load_subthread_changes(cx);
                if this.send_when_connected {
                    if client.read(cx).is_online() {
                        this.send_when_connected = false;
                        this.send_message(cx);
                    } else if client.read(cx).shows_offline() {
                        this.send_when_connected = false;
                    }
                }
                cx.notify();
            }),
            // Dictation lives outside this view, so its state changes have to notify it:
            // the mic turns red here even when this composer did not start it.
            cx.observe(
                &crate::dictation::session::DictationSession::global(cx),
                |_, _, cx| cx.notify(),
            ),
        ];
        // What's typed is saved as the view closes, when the user leaves the thread.
        cx.on_release(|this, cx| {
            this.save_unsent_text_now(cx);
            let kept = this.is_kept;
            this.thread
                .update(cx, |thread, cx| thread.remove_view(kept, cx));
            crate::image_assets::prune_image_assets(cx);
        })
        .detach();
        thread.update(cx, |thread, cx| thread.add_view(false, cx));
        subscriptions.push(cx.subscribe(
            &crate::panel_layouts::PanelLayouts::global(cx),
            |this, _, _: &crate::panel_layouts::LayoutReset, cx| {
                this.drawer_height = DRAWER_HEIGHT;
                cx.notify();
            },
        ));
        subscriptions.push(cx.subscribe(
            &composer,
            |this, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed => {
                    // A removed chip's mention is kept, for undo to bring the chip back with it.
                    this.command_menu_index = 0;
                    this.command_menu_scroll.reset();
                    this.save_unsent_text(cx);
                    this.dictation_draft_changed(cx);
                    cx.notify();
                }
                TextInputEvent::Paste { item, plain } => this.paste_into_composer(item, *plain, cx),
                TextInputEvent::ChipClicked(chip) => {
                    if let Some(Mention::Image(id)) = this.mentions.get(chip).cloned() {
                        this.view_composer_image(*chip, id, cx);
                    }
                }
                TextInputEvent::PlaceholderClicked => {
                    this.accept_prompt_suggestion(cx);
                }
            },
        ));
        // Keeps the elapsed-time labels ticking while the agent works, its background tasks
        // run, or its subthreads do.
        let elapsed_refresh = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let still_open = this.update(cx, |this, cx| {
                    let thread = this.thread.read(cx);
                    if thread.is_working()
                        || !thread.state.background_tasks.is_empty()
                        || this.subthreads_at_work(cx).is_some()
                    {
                        this.sync_live_lines(cx);
                        cx.notify();
                    }
                });
                if still_open.is_err() {
                    break;
                }
            }
        });
        let mut this = Self {
            thread_id,
            focus_handle: cx.focus_handle(),
            thread,
            title,
            is_archived: false,
            is_in_pane: false,
            is_panel_tab: false,
            in_mobile_shell: false,
            composer_bounds: Rc::default(),
            thread_place: None,
            touch_layout: false,
            phone_composer_open: false,
            phone_sheet: None,
            phone_sheet_scroll: ScrollHandle::new(),
            is_kept: false,
            is_diff_open: false,
            tabbed_panel: None,
            client,
            store,
            registry,
            agent_id,
            composer,
            message_menu: None,
            list_state: {
                let list_state = ListState::new(0, ListAlignment::Top, px(2048.));
                list_state.set_follow_mode(FollowMode::Tail);
                list_state
            },
            conversation_width: px(0.),
            conversation_height: px(0.),
            view_width: px(0.),
            view_height: px(0.),
            rem_size: px(16.),
            turn_rail_hover: TurnRailHover::default(),
            turn_rail_bounds: Rc::default(),
            synced_revisions: Vec::new(),
            markdowns: HashMap::default(),
            markdown_subscriptions: HashMap::default(),
            pending_markdown_appends: HashMap::default(),
            markdown_keys_by_entry: HashMap::default(),
            tool_diff_stats: HashMap::default(),
            laid_out_first_loaded: 0,
            turn_to_reveal: None,
            toggled_tool_calls: HashSet::default(),
            opened_reads: HashMap::default(),
            waiting_reads: HashSet::default(),
            loading_images: Rc::default(),
            shown_sent: HashSet::default(),
            described_calls: Default::default(),
            rows: Vec::new(),
            entry_rows: Vec::new(),
            opened_turns: HashSet::default(),
            closing_turns: HashSet::default(),
            fold_motions: Vec::new(),
            moving_contents: HashMap::default(),
            opened_groups: HashSet::default(),
            group_scrolls: RefCell::default(),
            reading_aloud: None,
            laid_out_thinking: false,
            drawn_at_end: true,
            inspector: None,
            _inspector_events: Vec::new(),
            file_explorer: Default::default(),
            is_inspector_open: true,
            is_inspector_floating: false,
            is_panel_undocked: false,
            is_panel_card: false,
            panel_blocks: Default::default(),
            shows_thoughts: crate::app_settings::AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .show_thinking,
            toggled_thoughts: HashSet::default(),
            expanded_compactions: HashSet::default(),
            revealed_compaction: Rc::default(),
            revealed_compaction_followed_tail: Rc::default(),
            expanded_messages: HashSet::default(),
            plan_expanded: false,
            find: None,
            mentions: HashMap::default(),
            uploads: HashMap::default(),
            send_after_uploads: false,
            send_when_connected: false,
            marked_chips: HashMap::default(),
            attachment_error: None,
            hovered_image: None,
            hovered_file: None,
            pending_image_viewer: None,
            image_viewer: None,
            mention_query: None,
            mention_kind: MentionKind::Any,
            mention_matches: Vec::new(),
            mention_index: 0,
            mention_menu_scroll: Default::default(),
            mention_dismissed_at: None,
            files: None,
            files_loading: false,
            files_changed: false,
            _files_load: Task::ready(()),
            queue_expanded: true,
            command_menu_index: 0,
            command_menu_scroll: Default::default(),
            command_menu_dismissed_for: None,
            prompt_history: None,
            fn_key: Default::default(),
            subthread_changes: HashMap::default(),
            subthread_changes_asked_for: HashMap::default(),
            _subthread_change_loads: HashMap::default(),
            blocked_subthreads: HashMap::default(),
            subagent_threads: HashMap::default(),
            delegated_subthreads: BTreeMap::new(),
            opened_results: HashSet::default(),
            answering_subthreads: HashSet::default(),
            subthread_head: Default::default(),
            shown_subthreads: HashMap::default(),
            drawer: None,
            is_drawer_open: false,
            ended_drawer_focus: None,
            drawer_height: DRAWER_HEIGHT,
            drawer_full_screen: false,
            is_terminal_in_panel: false,
            is_terminal_tab_shown: false,
            tool_terminals: HashMap::default(),
            login,
            login_dialog: None,
            elicitation_cards: Vec::new(),
            setup_cards: Vec::new(),
            folded_setup_cards: Vec::new(),
            secret_cards: Vec::new(),
            secret_subthreads: HashMap::default(),
            title_menu: PopoverMenuHandle::default(),
            model_menu: PopoverMenuHandle::default(),
            open_model_picker: Rc::default(),
            pending_picker_restore: Rc::default(),
            pending_model_choices: None,
            rename_input,
            renaming: false,
            rename_start: None,
            _rename_blur: None,
            expanded_handoff: None,
            synced_fork_rows: Vec::new(),
            continue_error: None,
            forking: None,
            editing: None,
            editing_queued: None,
            replaced_messages: HashMap::default(),
            merging: None,
            switching_agent: None,
            last_non_plan_mode: None,
            using_limit_reset: None,
            panel_usage: Default::default(),
            limit_notice_dismissed: false,
            failed_turns: Default::default(),
            background_work_details: Default::default(),
            adopting_skills: HashSet::default(),
            dismissed_errors: HashSet::default(),
            expanded_error: None,
            draft_git: None,
            _draft_git_load: None,
            replacing: None,
            replace_error: None,
            _replacing: Task::ready(()),
            saved_unsent: UnsentDraft::default(),
            observed_unsent_text: None,
            _save_unsent_text: Task::ready(()),
            _subscriptions: subscriptions,
            _elapsed_refresh: elapsed_refresh,
        };
        this.remember_non_plan_mode(cx);
        this.make_inspector(cx);
        let unsent = this
            .store
            .read(cx)
            .thread(thread_id)
            .map(|thread| UnsentDraft {
                text: thread.unsent_text.clone(),
                mentions: thread.unsent_mentions.clone(),
            })
            .unwrap_or_default();
        // What the app before a restart into an update carried, which the machine may not
        // have had yet.
        let machine = this.store.read(cx).machine();
        let carried =
            crate::updates::carried_for(machine, thread_id, cx).map(|(text, mentions)| {
                UnsentDraft {
                    text: Some(text),
                    mentions,
                }
            });
        let shown = carried.unwrap_or_else(|| unsent.clone());
        if let Some(text) = &shown.text {
            let prompt = unsent_prompt(text, &shown.mentions);
            this.restore_prompt(&prompt, cx);
        }
        this.observed_unsent_text = unsent.text.clone();
        this.saved_unsent = unsent;
        crate::updates::register_composer(cx.weak_entity(), cx);
        this.sync_entries(cx);
        let thread = this.thread.clone();
        sync_elicitation_cards(&mut this.elicitation_cards, &thread, cx);
        this.sync_setup_cards(cx);
        this.sync_secret_cards(cx);
        this.sync_blocked_subthreads(cx);
        this.load_subthread_changes(cx);
        this.sync_subthread_head(cx);
        this
    }

    /// The agent's logo in its own color, or else in `color`.
    fn agent_icon(&self, color: Color, cx: &App) -> Icon {
        match &self.agent_id {
            Some(agent_id) => agent_logo_or(agent_id, IconName::Terminal, color, cx),
            None => Icon::new(IconName::Terminal).color(color),
        }
    }

    /// The agent's icon along a conversation and in the composer: its logo, or white on the
    /// thread's account's color while its agent has more than one account.
    fn thread_agent_icon(&self, cx: &App) -> AgentIcon {
        let account_color = self.agent_id.as_ref().and_then(|agent_id| {
            let account = self.store.read(cx).thread(self.thread_id)?.account;
            self.account_icon_color(agent_id, account, cx)
        });
        AgentIcon::new(self.agent_icon(Color::Muted, cx), account_color)
    }

    pub(crate) fn set_in_mobile_shell(&mut self, in_mobile_shell: bool) {
        self.in_mobile_shell = in_mobile_shell;
    }

    pub(crate) fn agent_name(&self, cx: &App) -> SharedString {
        self.agent_id
            .as_ref()
            .and_then(|agent_id| self.registry.read(cx).agent(agent_id))
            .map(|agent| agent.name().clone())
            .unwrap_or_else(|| self.thread.read(cx).agent_name().clone())
    }

    /// Unfilled, as Zed's tool call cards are: the card's own editor color.
    fn tool_card_header_bg(cx: &App) -> Hsla {
        cx.theme().colors().editor_background
    }

    fn tool_card_border_color(cx: &App) -> Hsla {
        cx.theme().colors().border
    }

    fn activity_bar_bg(cx: &App) -> Hsla {
        let colors = cx.theme().colors();
        colors
            .editor_background
            .blend(colors.element_selected.opacity(0.3))
    }
}

/// A scrolling area in the thread with Zed's scrollbar, which goes on a wrapper that doesn't
/// scroll, else it would scroll away with the content. The rows of the conversation share the
/// call sites, so each area's handle and scrollbar are kept by `key` (a tool call's has its
/// id), for as long as the area is drawn.
pub(crate) fn with_scrollbar(
    scroller: Stateful<Div>,
    wrapper: Div,
    key: String,
    axes: ScrollAxes,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let handle = window
        .use_keyed_state(
            ElementId::Name(format!("{key}-scroll").into()),
            cx,
            |_, _| ScrollHandle::new(),
        )
        .read(cx)
        .clone();
    wrapper
        .child(scroller.track_scroll(&handle))
        .custom_scrollbars(
            Scrollbars::new(axes)
                .tracked_scroll_handle(&handle)
                .id(ElementId::Name(format!("{key}-scrollbar").into())),
            window,
            cx,
        )
}

impl Focusable for AgentView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if !self.takes_messages(cx) {
            self.focus_handle.clone()
        } else {
            self.composer.focus_handle(cx)
        }
    }
}

impl EventEmitter<AgentViewEvent> for AgentView {}

#[cfg(test)]
mod tests;
