//! The shortcut sheet, herdr's keybind help: Cmd-/ lists the shortcuts of what's focused (a
//! terminal, its find bar, a thread's message editor, its changes, a file, a sidebar's search),
//! then the app's,
//! filtered by command or key as you type. Each key is the one that would run from where the
//! sheet was opened, so a key another binding takes there is left out.

use std::rc::Rc;

use gpui::{
    Action, AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, KeyContext, ScrollHandle, Subscription, Window,
};
use text_input::{TextInput, TextInputEvent};
use ui::{WithScrollbar as _, prelude::*};

use crate::agent_view::{
    self, AcceptSlashCommand, AllowAlways, AllowOnce, ClearMessageQueue, CycleFavoriteModels,
    CycleModeSelector, DecreaseEffort, DismissThreadSearch, EditFirstQueuedMessage, FindInThread,
    IncreaseEffort, OpenParentThread, PasteRaw, PickFavorite, RejectOnce,
    ScrollOutputToNextMessage, ScrollOutputToPreviousMessage, SelectNextThreadMatch,
    SelectPreviousThreadMatch, SendNextQueuedMessage, ToggleCaseSensitive, ToggleDictation,
    ToggleModelSelector, ToggleRegex, ToggleWholeWord,
};
use crate::controls::{NO_MATCHES, picker_note};
use crate::dialog_layout::{DialogFrame, dialog_surface};
use crate::machines::Machines;
use crate::terminal_thread_view::{self, CloseTerminal};
use crate::terminal_view::{
    self, Clear, DismissFind, Find, ScrollLineDown, ScrollLineUp, ScrollPageDown, ScrollPageUp,
    ScrollToBottom, ScrollToTop, SelectNextMatch, SelectPreviousMatch,
};
use crate::{
    AddProject, BrowseFiles, CloseTab, GoTo, NewChat, NewThread, NextTab, OpenInEditor,
    OpenSettings, PreviousTab, Quit, ShowShortcuts, ToggleCommandPalette, ToggleDiff,
    ToggleFullScreen, ToggleProjectSwitcher, ToggleSidePanel, ToggleSidebar, ToggleTerminal,
    attachment_image, diff_panel, file_viewer, shell, sidebar, text_size,
};
use search_folding::{SearchText as _, fold_search_text};

const KEY_CONTEXT: &str = "ShortcutSheet";
/// About a row's height: how far ↑ and ↓ scroll.
const ROW_HEIGHT: Rems = rems(1.75);

/// The cards' keys and the favorites', named by how many the range covers: the composer's
/// favorites take the first ones, and the cards have the rest.
const THREAD_RANGES: [&str; 9] = [
    "Thread 1–9",
    "Thread 2–9",
    "Thread 3–9",
    "Thread 4–9",
    "Thread 5–9",
    "Thread 6–9",
    "Thread 7–9",
    "Thread 8–9",
    "Thread 9",
];
const FAVORITE_RANGES: [&str; 9] = [
    "Favorite Model 1",
    "Favorite Models 1–2",
    "Favorite Models 1–3",
    "Favorite Models 1–4",
    "Favorite Models 1–5",
    "Favorite Models 1–6",
    "Favorite Models 1–7",
    "Favorite Models 1–8",
    "Favorite Models 1–9",
];

gpui::actions!(
    shortcut_sheet,
    [
        /// Scrolls the list of shortcuts up by its height.
        ScrollSheetPageUp,
        /// Scrolls the list of shortcuts down by its height.
        ScrollSheetPageDown,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("pageup", ScrollSheetPageUp, Some(KEY_CONTEXT)),
        KeyBinding::new("pagedown", ScrollSheetPageDown, Some(KEY_CONTEXT)),
    ]);
}

/// A row: what it does, and its keys.
struct Shortcut {
    label: &'static str,
    /// The binding, or a range's first and last, as Thread 1–9's.
    bindings: Vec<KeyBinding>,
    /// The keys as typed (`cmd-d`) and as spelled out (`Command-D`), lowercased, to filter by.
    key_text: String,
}

struct ShortcutGroup {
    title: &'static str,
    shortcuts: Vec<Shortcut>,
}

pub struct ShortcutSheet {
    search: Entity<TextInput>,
    groups: Vec<ShortcutGroup>,
    scroll_handle: ScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for ShortcutSheet {}

impl Focusable for ShortcutSheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl ShortcutSheet {
    /// The sheet for what had focus, whose key contexts are `context_stack`; `favorites` is how
    /// many favorite models a composer focused there picks from.
    pub fn new(
        context_stack: Vec<KeyContext>,
        favorites: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextInput::new("Filter by command or shortcut…", cx));
        let subscription = cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
            this.scroll_handle.set_offset(gpui::point(px(0.), px(0.)));
            cx.notify();
        });
        window.focus(&search.focus_handle(cx), cx);
        Self {
            search,
            groups: shortcut_groups(&context_stack, favorites, cx),
            scroll_handle: ScrollHandle::new(),
            _subscription: subscription,
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    /// Scrolls the list by `distance`, down where it's positive; no row is selected in it.
    fn scroll_by(&mut self, distance: Pixels, cx: &mut Context<Self>) {
        let offset = self.scroll_handle.offset();
        let top = (offset.y - distance)
            .max(-self.scroll_handle.max_offset().y)
            .min(px(0.));
        self.scroll_handle.set_offset(gpui::point(offset.x, top));
        cx.notify();
    }

    fn page_height(&self) -> Pixels {
        self.scroll_handle.bounds().size.height
    }

    /// herdr's filter: rows whose command or key holds the query, ignoring case, in the groups
    /// that keep any.
    fn visible_groups(&self, cx: &App) -> Vec<(&'static str, Vec<&Shortcut>)> {
        let query = fold_search_text(self.search.read(cx).text().trim());
        self.groups
            .iter()
            .filter_map(|group| {
                let shortcuts = group
                    .shortcuts
                    .iter()
                    .filter(|shortcut| {
                        query.is_empty()
                            || shortcut.label.search_contains(&query)
                            || shortcut.key_text.contains(&query)
                    })
                    .collect::<Vec<_>>();
                (!shortcuts.is_empty()).then_some((group.title, shortcuts))
            })
            .collect()
    }
}

/// A group's title, and its rows: what each does, and its action, or a range's first and last.
type Entries = (&'static str, Vec<(&'static str, Vec<Box<dyn Action>>)>);

/// What the sheet calls each command, wherever it's named, for the command palette to find it
/// by.
pub(crate) fn command_titles(cx: &App) -> Vec<(&'static str, &'static str)> {
    sheet_entries(|_| true, 0, cx)
        .into_iter()
        .flat_map(|(_, entries)| entries)
        .flat_map(|(title, actions)| {
            actions
                .into_iter()
                .map(move |action| (action.name(), title))
        })
        .collect()
}

/// Every command the sheet names in the key contexts there are (`has`), whether or not a key
/// there runs it.
fn sheet_entries(has: impl Fn(&str) -> bool, favorites: usize, cx: &App) -> Vec<Entries> {
    let entry = |label: &'static str, action: &dyn Action| (label, vec![action.boxed_clone()]);
    let range = |first: PickFavorite, last: PickFavorite| -> Vec<Box<dyn Action>> {
        if first == last {
            vec![Box::new(first)]
        } else {
            vec![Box::new(first), Box::new(last)]
        }
    };
    let mut groups = Vec::new();
    if has(terminal_view::KEY_CONTEXT) {
        let mut terminal = Vec::new();
        if has(terminal_thread_view::KEY_CONTEXT) {
            terminal.push(entry("Close Terminal", &CloseTerminal));
        }
        terminal.extend([
            entry("Find", &Find),
            entry("Copy", &terminal_view::Copy),
            entry("Paste", &terminal_view::Paste),
            entry("Select All", &terminal_view::SelectAll),
            entry("Clear", &Clear),
            entry("Scroll Page Up", &ScrollPageUp),
            entry("Scroll Page Down", &ScrollPageDown),
            entry("Scroll Line Up", &ScrollLineUp),
            entry("Scroll Line Down", &ScrollLineDown),
            entry("Scroll to Top", &ScrollToTop),
            entry("Scroll to Bottom", &ScrollToBottom),
        ]);
        groups.push(("Terminal", terminal));
    }
    if has(terminal_view::FIND_KEY_CONTEXT) {
        groups.push((
            "Find in Terminal",
            vec![
                entry("Select Next Match", &SelectNextMatch),
                entry("Select Previous Match", &SelectPreviousMatch),
                entry("Close Search", &DismissFind),
            ],
        ));
    }
    if has(attachment_image::VIEWER_KEY_CONTEXT) {
        groups.push((
            "Image",
            vec![
                entry("Previous Image", &attachment_image::PreviousImage),
                entry("Next Image", &attachment_image::NextImage),
                entry("Move Up", &attachment_image::PanUp),
                entry("Move Down", &attachment_image::PanDown),
                entry(
                    "Zoom to 200% or the Whole Image",
                    &attachment_image::ToggleZoom,
                ),
                entry("Zoom In", &attachment_image::ZoomIn),
                entry("Zoom Out", &attachment_image::ZoomOut),
                entry("Show the Whole Image", &attachment_image::ZoomToFit),
                entry("Undo Mark", &attachment_image::UndoMark),
                entry("Redo Mark", &attachment_image::RedoMark),
                entry("Copy Image", &attachment_image::CopyImage),
                entry("Close Image", &menu::Cancel),
            ],
        ));
    }
    if has(file_viewer::find::FIND_KEY_CONTEXT) {
        groups.push((
            "Find in File",
            vec![
                entry("Select Next Match", &file_viewer::find::FindNext),
                entry("Select Previous Match", &file_viewer::find::FindPrevious),
                entry("Close Search", &file_viewer::find::CloseFind),
            ],
        ));
    }
    if has(file_viewer::KEY_CONTEXT) {
        let mut file = Vec::new();
        if has(file_viewer::media::MEDIA_KEY_CONTEXT) {
            file.extend([
                entry("Previous Image", &attachment_image::PreviousImage),
                entry("Next Image", &attachment_image::NextImage),
            ]);
        }
        file.extend([
            entry("Add to Prompt", &file_viewer::AddToPrompt),
            entry("Copy Lines", &file_viewer::CopyLines),
            entry("Select All Lines", &file_viewer::SelectAllLines),
            entry("Find", &file_viewer::Find),
            entry("Go to Line", &file_viewer::GoToLine),
            entry("Show Source or Preview", &file_viewer::TogglePreview),
        ]);
        groups.push(("File", file));
    }
    if has(diff_panel::KEY_CONTEXT) {
        groups.push((
            "Changes",
            vec![
                entry("Mark Viewed and Go to Next", &diff_panel::MarkViewedAndNext),
                entry("Next File", &diff_panel::ReviewNextFile),
                entry("Previous File", &diff_panel::ReviewPreviousFile),
                entry("Undo Revert", &diff_panel::UndoRevert),
            ],
        ));
    }
    if has(agent_view::KEY_CONTEXT) {
        let mut thread = vec![
            entry("Send Message", &menu::Confirm),
            entry("Stop Generation", &menu::Cancel),
            entry("Complete Slash Command", &AcceptSlashCommand),
            entry("Increase Effort", &IncreaseEffort),
            entry("Decrease Effort", &DecreaseEffort),
            entry("Change Model", &ToggleModelSelector),
            entry("Cycle Favorite Models", &CycleFavoriteModels),
        ];
        if let Some(last) = favorites.min(FAVORITE_RANGES.len()).checked_sub(1) {
            thread.push((
                FAVORITE_RANGES[last],
                range(PickFavorite(0), PickFavorite(last)),
            ));
        }
        thread.extend([
            entry("Cycle Through Modes", &CycleModeSelector),
            entry("Last Queued or Previous Prompt", &text_input::Up),
            entry("Next Prompt", &text_input::Down),
            entry("Paste as Plain Text", &PasteRaw),
            entry("Send Next Queued Message", &SendNextQueuedMessage),
            entry("Edit First Queued Message", &EditFirstQueuedMessage),
            entry("Clear Queue", &ClearMessageQueue),
            entry("Find in Thread", &FindInThread),
            entry("Previous Message", &ScrollOutputToPreviousMessage),
            entry("Next Message", &ScrollOutputToNextMessage),
            entry("Allow Once", &AllowOnce),
            entry("Allow Always", &AllowAlways),
            entry("Reject", &RejectOnce),
            entry("Start or Stop Dictation", &ToggleDictation),
            entry("Open Parent Thread", &OpenParentThread),
        ]);
        groups.push(("Thread", thread));
    }
    if has(agent_view::FIND_KEY_CONTEXT) {
        groups.push((
            "Find in Thread",
            vec![
                entry("Select Next Match", &SelectNextThreadMatch),
                entry("Select Previous Match", &SelectPreviousThreadMatch),
                entry("Match Case Sensitivity", &ToggleCaseSensitive),
                entry("Match Whole Words", &ToggleWholeWord),
                entry("Use Regular Expressions", &ToggleRegex),
                entry("Close Search", &DismissThreadSearch),
            ],
        ));
    }
    if has(sidebar::SEARCH_KEY_CONTEXT) {
        groups.push((
            "Sidebar Search",
            vec![
                entry("Next Result", &menu::SelectNext),
                entry("Previous Result", &menu::SelectPrevious),
                entry("Open Result", &menu::Confirm),
                entry("Clear Search", &menu::Cancel),
            ],
        ));
    }
    if has(shell::SIDE_PANEL_KEY_CONTEXT) {
        groups.push((
            "Side Panel",
            vec![
                entry("Close Tab", &CloseTab),
                entry("Next Tab", &NextTab),
                entry("Previous Tab", &PreviousTab),
                entry("Full Screen", &ToggleFullScreen),
            ],
        ));
    }
    if has(shell::KEY_CONTEXT) {
        let mut general = vec![entry("New Thread…", &NewThread)];
        if Machines::chats_enabled(cx) {
            general.push(entry("New Chat", &NewChat));
        }
        general.extend([
            entry("Add Project…", &AddProject),
            entry("Switch Project…", &ToggleProjectSwitcher),
            entry("Toggle Sidebar", &ToggleSidebar),
            entry("Toggle Side Panel", &ToggleSidePanel),
            // The open thread's panels, and the sidebar's cards.
            entry("Toggle Changes", &ToggleDiff),
            entry("Toggle Terminal", &ToggleTerminal),
            entry("Browse Files", &BrowseFiles),
            entry("Open in Editor", &OpenInEditor),
        ]);
        // The composer keeps the numbers its favorites have.
        let taken = if has(agent_view::KEY_CONTEXT) {
            favorites
        } else {
            0
        };
        if let Some(label) = THREAD_RANGES.get(taken) {
            let mut cards: Vec<Box<dyn Action>> = vec![Box::new(sidebar::OpenCard(taken + 1))];
            if taken + 1 < THREAD_RANGES.len() {
                cards.push(Box::new(sidebar::OpenCard(THREAD_RANGES.len())));
            }
            general.push((*label, cards));
        }
        general.extend([
            entry("Previous Thread", &sidebar::PreviousThread),
            entry("Next Thread", &sidebar::NextThread),
            entry("Undo Archive, Snooze or Unpin", &sidebar::UndoThreadAction),
            entry("Command Palette", &ToggleCommandPalette),
            entry("Go To…", &GoTo),
            entry("Show Shortcuts", &ShowShortcuts),
            entry("Settings…", &OpenSettings),
            entry("Increase Font Size", &text_size::IncreaseFontSize),
            entry("Decrease Font Size", &text_size::DecreaseFontSize),
            entry("Reset Font Size", &text_size::ResetFontSize),
            entry("Quit agentZ", &Quit),
        ]);
        groups.push(("General", general));
    }

    groups
}

/// The groups that apply where `context_stack` is: what's focused first.
fn shortcut_groups(context_stack: &[KeyContext], favorites: usize, cx: &App) -> Vec<ShortcutGroup> {
    let has = |context: &str| context_stack.iter().any(|entry| entry.contains(context));
    sheet_entries(has, favorites, cx)
        .into_iter()
        .map(|(title, entries)| ShortcutGroup {
            title,
            shortcuts: entries
                .into_iter()
                .filter_map(|(label, actions)| {
                    let bindings = actions
                        .iter()
                        .map(|action| binding_in(action.as_ref(), context_stack, favorites, cx))
                        .collect::<Option<Vec<_>>>()?;
                    let key_text = bindings
                        .iter()
                        .flat_map(|binding| {
                            let typed = binding
                                .keystrokes()
                                .iter()
                                .map(|keystroke| keystroke.unparse(cx.platform_info().os))
                                .collect::<Vec<_>>()
                                .join(" ");
                            [
                                typed,
                                ui::text_for_keybinding_keystrokes(binding.keystrokes(), cx),
                            ]
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase();
                    Some(Shortcut {
                        label,
                        bindings,
                        key_text,
                    })
                })
                .collect(),
        })
        .filter(|group| !group.shortcuts.is_empty())
        .collect()
}

/// The binding that runs `action` from `context_stack`, as GPUI shows one for the focused
/// element: the latest whose keys no other binding there takes first. The composer passes on
/// the keys of favorites it doesn't have.
fn binding_in(
    action: &dyn Action,
    context_stack: &[KeyContext],
    favorites: usize,
    cx: &App,
) -> Option<KeyBinding> {
    let passes_on = |binding: &KeyBinding| {
        binding
            .action()
            .as_any()
            .downcast_ref::<PickFavorite>()
            .is_some_and(|favorite| favorite.0 >= favorites)
    };
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    keymap
        .bindings_for_action(action)
        .rev()
        .find(|binding| {
            keymap
                .bindings_for_input(binding.keystrokes(), context_stack)
                .0
                .iter()
                .find(|winner| !passes_on(winner))
                .is_some_and(|winner| winner.action().partial_eq(binding.action()))
        })
        .cloned()
}

fn render_keys(bindings: &[KeyBinding]) -> AnyElement {
    let key = |binding: &KeyBinding| {
        ui::KeyBinding::from_keystrokes(Rc::from(binding.keystrokes()), false).into_any_element()
    };
    match bindings {
        [first, .., last] => h_flex()
            .gap_1()
            .child(key(first))
            .child(Label::new("–").size(LabelSize::Small).color(Color::Muted))
            .child(key(last))
            .into_any_element(),
        [binding] => key(binding),
        [] => gpui::Empty.into_any_element(),
    }
}

impl Render for ShortcutSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        let groups = self.visible_groups(cx);
        let empty_state = groups.is_empty().then(|| picker_note(NO_MATCHES));
        let groups =
            groups
                .into_iter()
                .map(|(title, shortcuts)| {
                    v_flex()
                        .debug_selector(move || format!("shortcut-group-{title}"))
                        .pb_2()
                        .child(
                            div().px_2().pt_1().pb_0p5().child(
                                Label::new(title).size(LabelSize::Small).color(Color::Muted),
                            ),
                        )
                        .children(shortcuts.into_iter().map(|shortcut| {
                            h_flex()
                                .debug_selector(|| format!("shortcut-{}", shortcut.label))
                                .px_2()
                                .py_0p5()
                                .gap_4()
                                .justify_between()
                                .child(div().min_w_0().child(Label::new(shortcut.label)))
                                .child(div().flex_none().child(render_keys(&shortcut.bindings)))
                        }))
                        .into_any_element()
                })
                .collect::<Vec<_>>();

        dialog_surface(DialogFrame::Picker, rems(30.), window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "shortcut-sheet".into())
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, window, cx| {
                this.scroll_by(-ROW_HEIGHT.to_pixels(window.rem_size()), cx)
            }))
            .on_action(cx.listener(|this, _: &menu::SelectNext, window, cx| {
                this.scroll_by(ROW_HEIGHT.to_pixels(window.rem_size()), cx)
            }))
            .on_action(cx.listener(|this, _: &ScrollSheetPageUp, _, cx| {
                this.scroll_by(-this.page_height(), cx)
            }))
            .on_action(cx.listener(|this, _: &ScrollSheetPageDown, _, cx| {
                this.scroll_by(this.page_height(), cx)
            }))
            .child(
                h_flex()
                    .flex_none()
                    .px_3()
                    .py_2p5()
                    .gap_3()
                    .border_b_1()
                    .border_color(divider)
                    .child(
                        div()
                            .flex_none()
                            .child(Label::new("Shortcuts").color(Color::Muted)),
                    )
                    .child(div().flex_1().min_w_0().child(self.search.clone())),
            )
            .child(
                // The scrollbar sits on this non-scrolling wrapper so it stays put, as in Zed.
                v_flex()
                    .id("shortcut-sheet-scroll")
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("shortcut-sheet-groups")
                            .min_h_0()
                            .max_h(rems(28.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_1()
                            .children(groups)
                            .children(empty_state),
                    )
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx),
            )
            // t3code's `BrowserKeybindingNotice`: a tab doesn't get the keys its browser keeps.
            .when(cfg!(any(target_family = "wasm", test)), |sheet| {
                sheet.child(
                    div()
                        .debug_selector(|| "shortcut-sheet-note".into())
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(divider)
                        // Rows the list's scroll clip straddles would else show through.
                        .bg(cx.theme().colors().elevated_surface_background)
                        .child(
                            Label::new(if cx.platform_info().is_mac() {
                                "The browser may take some shortcuts first (⌘N, ⌘T, ⌘W). \
                                 Installed as an app, or in the desktop app, agentZ gets them all."
                            } else {
                                "The browser may take some shortcuts first (Ctrl+N, Ctrl+T, \
                                 Ctrl+W). Installed as an app, or in the desktop app, agentZ gets \
                                 them all."
                            })
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    fn titles(sheet: &Entity<ShortcutSheet>, cx: &mut VisualTestContext) -> Vec<&'static str> {
        sheet.read_with(cx, |sheet, cx| {
            sheet
                .visible_groups(cx)
                .into_iter()
                .map(|(title, _)| title)
                .collect()
        })
    }

    fn labels(sheet: &Entity<ShortcutSheet>, cx: &mut VisualTestContext) -> Vec<&'static str> {
        sheet.read_with(cx, |sheet, cx| {
            sheet
                .visible_groups(cx)
                .into_iter()
                .flat_map(|(_, shortcuts)| shortcuts.into_iter().map(|shortcut| shortcut.label))
                .collect()
        })
    }

    fn stack(contexts: &[&str]) -> Vec<KeyContext> {
        contexts
            .iter()
            .map(|context| KeyContext::parse(context).expect("a valid context"))
            .collect()
    }

    #[gpui::test]
    fn the_sheet_lists_what_is_focused_first_and_filters_as_you_type(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
            agent_view::init(cx);
        });
        let in_terminal = stack(&["Shell", "TerminalThread", "Terminal"]);
        let (sheet, cx) =
            cx.add_window_view(|window, cx| ShortcutSheet::new(in_terminal, 0, window, cx));
        cx.run_until_parked();
        assert_eq!(titles(&sheet, cx), ["Terminal", "General"]);
        assert!(cx.debug_bounds("shortcut-Find").is_some());
        assert!(!labels(&sheet, cx).contains(&"Send Message"));

        // By command, ignoring case.
        cx.simulate_input("SCROLL TO");
        assert_eq!(titles(&sheet, cx), ["Terminal"]);
        assert_eq!(labels(&sheet, cx), ["Scroll to Top", "Scroll to Bottom"]);

        // By key, as typed or spelled out.
        sheet.update(cx, |sheet, cx| {
            sheet.search.update(cx, |search, cx| {
                search.set_text(crate::platform_keys("cmd-f", "ctrl-shift-f"), cx)
            })
        });
        assert_eq!(labels(&sheet, cx), ["Find"]);
        let spelled_out = crate::platform_keys("command-shift-e", "ctrl-shift-e");
        sheet.update(cx, |sheet, cx| {
            sheet
                .search
                .update(cx, |search, cx| search.set_text(spelled_out, cx))
        });
        assert!(labels(&sheet, cx).contains(&"Browse Files"));
        sheet.update(cx, |sheet, cx| {
            sheet
                .search
                .update(cx, |search, cx| search.set_text("nothing like this", cx))
        });
        assert!(titles(&sheet, cx).is_empty());
        cx.run_until_parked();
        assert!(cx.debug_bounds("shortcut-group-General").is_none());
    }

    #[gpui::test]
    fn a_thread_gets_its_own_shortcuts(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
            agent_view::init(cx);
        });
        let in_thread = stack(&[
            "Shell",
            "AgentThread",
            "AgentComposer",
            "TextInput multiline",
        ]);
        let (sheet, cx) =
            cx.add_window_view(|window, cx| ShortcutSheet::new(in_thread, 0, window, cx));
        assert_eq!(titles(&sheet, cx), ["Thread", "General"]);
        let all = labels(&sheet, cx);
        assert!(all.contains(&"Send Message"));
        assert!(all.contains(&"Increase Effort"));
        assert!(all.contains(&"Decrease Effort"));
        assert!(all.contains(&"Cycle Through Modes"));
        assert!(all.contains(&"Last Queued or Previous Prompt"));
        assert!(all.contains(&"Next Prompt"));
        assert!(all.contains(&"Paste as Plain Text"));
        assert!(all.contains(&"Send Next Queued Message"));
        assert!(all.contains(&"Edit First Queued Message"));
        assert!(all.contains(&"Clear Queue"));
        assert!(all.contains(&"Previous Message"));
        assert!(all.contains(&"Next Message"));
        assert!(all.contains(&"Find in Thread"));
        assert!(all.contains(&"Toggle Changes"));
        assert!(all.contains(&"New Chat"));
        assert!(all.contains(&"Allow Once"));

        // In the find bar, its own keys.
        let in_find = stack(&["Shell", "AgentThread", "AgentThreadFind", "TextInput"]);
        let find_titles: Vec<&str> = cx.update(|_, cx| {
            shortcut_groups(&in_find, 0, cx)
                .iter()
                .map(|group| group.title)
                .collect()
        });
        assert_eq!(find_titles, ["Find in Thread", "General"]);
    }

    /// The side panel's tabs have their keys there, others in a terminal, whose shell has the
    /// plain ones on Linux, and the thread's own tab leaves Close Terminal its key.
    #[gpui::test]
    fn the_side_panel_names_its_keys(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let close_tab = |contexts: &[&str], cx: &App| {
                let contexts = stack(contexts);
                shortcut_groups(&contexts, 0, cx)
                    .iter()
                    .find(|group| group.title == "Side Panel")
                    .and_then(|group| {
                        let mut shortcuts = group.shortcuts.iter();
                        shortcuts.find(|shortcut| shortcut.label == "Close Tab")
                    })
                    .map(|shortcut| {
                        shortcut.bindings[0].keystrokes()[0].unparse(cx.platform_info().os)
                    })
            };
            let plain = crate::platform_keys("cmd-w", "ctrl-w");
            let in_terminal = crate::platform_keys("cmd-w", "ctrl-shift-w");
            let changes = close_tab(&["Shell", "SidePanel", "DiffPanel"], cx);
            assert_eq!(changes.as_deref(), Some(plain));
            let terminal = close_tab(&["Shell", "SidePanel", "Terminal"], cx);
            assert_eq!(terminal.as_deref(), Some(in_terminal));
            let own = ["Shell", "SidePanel", "TerminalThread", "Terminal"];
            assert_eq!(close_tab(&own, cx), None);
            assert_eq!(close_tab(&["Shell", "DiffPanel"], cx), None);
        });
    }

    /// The composer's favorites have the first numbers, and the cards the rest; with no
    /// favorite the composer passes them all on.
    #[gpui::test]
    fn the_cards_have_the_numbers_the_favorites_leave(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            agent_view::init(cx);
            sidebar::init(cx);
        });
        let in_composer = stack(&["Shell", "AgentThread", "AgentComposer"]);
        let named = |favorites: usize, cx: &mut TestAppContext| -> Vec<(&'static str, usize)> {
            cx.update(|cx| {
                shortcut_groups(&in_composer, favorites, cx)
                    .into_iter()
                    .flat_map(|group| group.shortcuts)
                    .filter(|shortcut| {
                        shortcut.label.starts_with("Thread ")
                            || shortcut.label.starts_with("Favorite")
                    })
                    .map(|shortcut| (shortcut.label, shortcut.bindings.len()))
                    .collect()
            })
        };
        assert_eq!(named(0, cx), [("Thread 1–9", 2)]);
        assert_eq!(named(1, cx), [("Favorite Model 1", 1), ("Thread 2–9", 2)]);
        assert_eq!(named(8, cx), [("Favorite Models 1–8", 2), ("Thread 9", 1)]);
        assert_eq!(named(12, cx), [("Favorite Models 1–9", 2)]);
    }

    /// Commands with keys that the sheet leaves out on purpose.
    const LEFT_OUT: &[&str] = &[
        // Named by range, or keys that only mean something in what they're in.
        "agent::PickFavorite",
        "sidebar::OpenCard",
        "shortcut_sheet::ScrollSheetPageUp",
        "shortcut_sheet::ScrollSheetPageDown",
        "form::FocusNextField",
        "form::FocusPreviousField",
        "sheet::CloseSheet",
        // For looking into the app itself.
        "dev::ToggleFpsOverlay",
        "dev::ResetFrameOverlayStats",
    ];

    /// Whatever agentZ binds a key to is named somewhere in the sheet, or left out by name.
    #[gpui::test]
    fn every_command_with_a_key_is_listed(cx: &mut TestAppContext) {
        let everywhere = stack(&[
            "Shell",
            "AgentThread",
            "AgentThreadFind",
            "AgentComposer",
            "DiffPanel",
            "FileViewer",
            "FileViewerFind",
            "FileViewerMedia",
            "ImageViewer",
            "SidebarSearch",
            "SidePanel",
            "TerminalThread",
            "TerminalFind",
            "Terminal",
        ]);
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
            agent_view::init(cx);
            sidebar::init(cx);
            let listed: Vec<&str> = sheet_entries(|_| true, 9, cx)
                .iter()
                .flat_map(|(_, entries)| entries)
                .flat_map(|(_, actions)| actions)
                .map(|action| action.name())
                .collect();
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let mut missing: Vec<&str> = keymap
                .bindings()
                .map(|binding| binding.action().name())
                .filter(|name| {
                    // Lists' and text fields' own, and what a terminal sends its program.
                    let is_generic = ["menu::", "text_input::", "markdown::", "zed::"]
                        .iter()
                        .any(|namespace| name.starts_with(namespace))
                        || ["terminal::SendText", "terminal::SendKeystroke"].contains(name);
                    !is_generic && !listed.contains(name) && !LEFT_OUT.contains(name)
                })
                .collect();
            missing.sort_unstable();
            missing.dedup();
            assert!(missing.is_empty(), "not in the sheet: {missing:?}");
        });
    }

    /// In a window too short for it, the sheet ends above the window's bottom and its last row
    /// still scrolls into view, with the keyboard too.
    #[gpui::test]
    fn a_short_window_reaches_the_last_shortcut_with_the_keyboard(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            // Not in a terminal, whose shell has Ctrl-Q.
            ShortcutSheet::new(stack(&["Shell", "DiffPanel"]), 0, window, cx)
        });
        cx.simulate_resize(gpui::size(px(1100.), px(480.)));
        cx.run_until_parked();
        let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is drawn"))
        };
        let sheet = bounds("shortcut-sheet", cx);
        let room = px(480.) - crate::dialog_layout::PICKER_TOP;
        assert!(sheet.size.height < room, "{sheet:?}");
        let last = "shortcut-Quit agentZ";
        let at_the_top = bounds(last, cx).top();
        cx.simulate_keystrokes("down");
        let a_row_down = bounds(last, cx).top();
        assert!(a_row_down < at_the_top);
        for _ in 0..10 {
            cx.simulate_keystrokes("pagedown");
        }
        let note = bounds("shortcut-sheet-note", cx);
        assert!(note.bottom() <= sheet.bottom());
        assert!(bounds(last, cx).bottom() <= note.top());
        cx.simulate_keystrokes("pageup up");
        assert!(bounds(last, cx).bottom() > note.top());
    }

    /// Cmd-W closes a terminal thread; a thread's own terminal has no such key.
    #[gpui::test]
    fn a_terminal_thread_closes_with_cmd_w(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let in_terminal_thread = stack(&["Shell", "TerminalThread", "Terminal"]);
        let (sheet, cx) =
            cx.add_window_view(|window, cx| ShortcutSheet::new(in_terminal_thread, 0, window, cx));
        cx.simulate_input(crate::platform_keys("cmd-w", "ctrl-shift-w"));
        assert_eq!(labels(&sheet, cx), ["Close Terminal"]);

        let in_thread_terminal = stack(&["Shell", "Terminal"]);
        let thread_terminal_labels: Vec<&str> = cx.update(|_, cx| {
            shortcut_groups(&in_thread_terminal, 0, cx)
                .iter()
                .flat_map(|group| group.shortcuts.iter().map(|shortcut| shortcut.label))
                .collect()
        });
        assert!(thread_terminal_labels.contains(&"Find"));
        assert!(!thread_terminal_labels.contains(&"Close Terminal"));
    }
}
