//! Cmd-Shift-P: Zed's command palette. It lists the actions that apply where it was opened,
//! named as Zed names them ("agentz: toggle sidebar") with their keys, and runs the one
//! chosen there.

use gpui::{
    Action, AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, ScrollHandle, Subscription, Window,
};
use search_folding::{MatchRank, SearchQuery, fold_search_text};
use text_input::{TextInput, TextInputEvent};
use ui::{HighlightedLabel, ListItem, ListItemSpacing, WithScrollbar as _, prelude::*};

use crate::controls::{nothing_listed, picker_note};
use crate::dialog_layout::{
    DialogFrame, PICKER_LIST_HEIGHT, PICKER_WIDTH, dialog_surface, picker_search_row,
};
use crate::shortcut_sheet::command_titles;

const KEY_CONTEXT: &str = "CommandPalette";

/// A list's and a text field's own keys (select next, backspace), which do nothing useful on
/// their own.
const HIDDEN_NAMESPACES: &[&str] = &["menu", "text_input"];

/// t3code's search terms: words that find a command besides its name, as "messages" finds
/// t3code's "Find in current thread".
const SEARCH_TERMS: &[(&str, &[&str])] = &[
    (
        "agent::FindInThread",
        &["find", "search", "messages", "plans"],
    ),
    // What it was called before.
    ("agentz::AddProject", &["open folder"]),
];

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

struct Command {
    name: SharedString,
    action: Box<dyn Action>,
    /// What finds it besides its name, folded as a query is.
    search_terms: Vec<String>,
}

pub struct CommandPalette {
    commands: Vec<Command>,
    /// Where the palette was opened: its actions are listed, and the chosen one runs there.
    previous_focus: FocusHandle,
    search: Entity<TextInput>,
    /// The commands that match, by index, with where their names matched, the closest first.
    matches: Vec<(usize, Vec<usize>)>,
    selected_index: usize,
    scroll_handle: ScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for CommandPalette {}

impl Focusable for CommandPalette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl CommandPalette {
    /// Opened while `previous_focus` still has focus, so its actions are the available ones.
    pub fn new(previous_focus: FocusHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let titles = command_titles(cx);
        let mut commands: Vec<Command> = window
            .available_actions(cx)
            .into_iter()
            .filter(|action| {
                let namespace = action.name().split("::").next().unwrap_or_default();
                !HIDDEN_NAMESPACES.contains(&namespace)
            })
            .map(|action| Command {
                name: humanize_action_name(action.name()).into(),
                search_terms: search_terms(action.name(), &titles),
                action,
            })
            .collect();
        commands.sort_by(|a, b| a.name.cmp(&b.name));
        let search = cx.new(|cx| TextInput::new("Execute a command…", cx));
        let subscription = cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
            this.selected_index = 0;
            this.update_matches(cx);
        });
        window.focus(&search.focus_handle(cx), cx);
        let mut this = Self {
            commands,
            previous_focus,
            search,
            matches: Vec::new(),
            selected_index: 0,
            scroll_handle: ScrollHandle::new(),
            _subscription: subscription,
        };
        this.update_matches(cx);
        this
    }

    fn update_matches(&mut self, cx: &mut Context<Self>) {
        self.matches = matching_commands(self.search.read(cx).text(), &self.commands);
        self.selected_index = self
            .selected_index
            .min(self.matches.len().saturating_sub(1));
        self.scroll_handle.scroll_to_item(0);
        cx.notify();
    }

    fn select_next(&mut self, _: &menu::SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if !self.matches.is_empty() {
            self.selected_index = (self.selected_index + 1) % self.matches.len();
            self.scroll_handle.scroll_to_item(self.selected_index);
            cx.notify();
        }
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.matches.is_empty() {
            self.selected_index = self
                .selected_index
                .checked_sub(1)
                .unwrap_or(self.matches.len() - 1);
            self.scroll_handle.scroll_to_item(self.selected_index);
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        match self.matches.get(self.selected_index) {
            Some((command, _)) => self.run(*command, window, cx),
            None => cx.emit(DismissEvent),
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    /// As Zed's: focus goes back first, so the action runs where the palette was opened.
    fn run(&mut self, command: usize, window: &mut Window, cx: &mut Context<Self>) {
        let action = self.commands[command].action.boxed_clone();
        window.focus(&self.previous_focus, cx);
        cx.emit(DismissEvent);
        window.dispatch_action(action, cx);
    }

    fn render_match(
        &self,
        index: usize,
        touch_layout: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (command_index, positions) = self.matches.get(index)?;
        let command = &self.commands[*command_index];
        let command_index = *command_index;
        Some(
            ListItem::new(("command", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(index == self.selected_index)
                .child(
                    h_flex()
                        .debug_selector(|| format!("command-{}", command.name))
                        .w_full()
                        .justify_between()
                        .gap_2()
                        .child(
                            HighlightedLabel::new(command.name.clone(), positions.clone())
                                .truncate(),
                        )
                        .children((!touch_layout).then(|| {
                            div().flex_shrink_0().child(ui::KeyBinding::for_action_in(
                                command.action.as_ref(),
                                &self.previous_focus,
                                cx,
                            ))
                        })),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.run(command_index, window, cx)),
                )
                .into_any_element(),
        )
    }
}

impl Render for CommandPalette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Touch layouts have no keyboard to speak of (design/mobile-view, topic 16 B).
        let touch_layout = crate::responsive::is_touch_layout(window);
        let rows: Vec<AnyElement> = (0..self.matches.len())
            .filter_map(|index| self.render_match(index, touch_layout, cx))
            .collect();

        dialog_surface(DialogFrame::Picker, PICKER_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "command-palette".into())
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(picker_search_row(&self.search, cx))
            .child(
                // The scrollbar sits on this non-scrolling wrapper so it stays put, as in Zed.
                v_flex()
                    .id("command-palette-scroll")
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("command-palette-entries")
                            .min_h_0()
                            .max_h(PICKER_LIST_HEIGHT)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_1()
                            .children(rows)
                            .when(self.matches.is_empty(), |list| {
                                let query = self.search.read(cx).text();
                                list.child(picker_note(nothing_listed(query, "No commands here")))
                            }),
                    )
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx),
            )
    }
}

/// A command's own search terms, and what the shortcut sheet calls it ("Change Model" for
/// "agent: toggle model selector").
fn search_terms(action_name: &str, titles: &[(&'static str, &'static str)]) -> Vec<String> {
    let own = SEARCH_TERMS
        .iter()
        .filter(|(name, _)| *name == action_name)
        .flat_map(|(_, terms)| terms.iter());
    titles
        .iter()
        .filter(|(name, _)| *name == action_name)
        .map(|(_, title)| title)
        .chain(own)
        .map(|term| normalize_action_query(&fold_search_text(term)))
        .collect()
}

/// The commands `typed` finds, by index, with where their names matched. As Zed's palette sorts
/// them, the closest come first, since Enter runs the first; those as close stay in order.
fn matching_commands(typed: &str, commands: &[Command]) -> Vec<(usize, Vec<usize>)> {
    let query = SearchQuery::new(&normalize_action_query(&fold_search_text(typed)));
    let mut matches: Vec<(usize, MatchRank, Vec<usize>)> = commands
        .iter()
        .enumerate()
        .filter_map(|(index, command)| {
            let (rank, positions) = match_command(&query, command)?;
            Some((index, rank, positions))
        })
        .collect();
    matches.sort_by_key(|(_, rank, _)| *rank);
    matches
        .into_iter()
        .map(|(index, _, positions)| (index, positions))
        .collect()
}

/// How `query` matches the command's name, with its namespace or without ("go to" is all of
/// "agentz: go to"), and where. One that one of its search terms holds comes after the names
/// that hold it, before those with its letters scattered in them, with nothing to light up.
fn match_command(query: &SearchQuery, command: &Command) -> Option<(MatchRank, Vec<usize>)> {
    let in_name = query.rank(&command.name).map(|(rank, positions)| {
        let own_name = command.name.split_once(": ").map(|(_, name)| name);
        let own_rank = own_name.and_then(|name| query.rank(name));
        (own_rank.map_or(rank, |(own, _)| own.min(rank)), positions)
    });
    if in_name.as_ref().is_some_and(|(rank, _)| rank.is_whole()) {
        return in_name;
    }
    if command.search_terms.iter().any(|term| query.is_in(term)) {
        return Some((MatchRank::Letters(0), Vec::new()));
    }
    in_name
}

/// Zed's: drops repeated spaces and the second colon of `::`, and reads underscores as spaces,
/// so a query matches the humanized name whether typed that way or as the keymap names it.
fn normalize_action_query(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut last_char = None;
    for char in input.trim().chars() {
        let normalized_char = if char == '_' { ' ' } else { char };
        match (last_char, normalized_char) {
            (Some(':'), ':') => continue,
            (Some(last_char), char) if last_char.is_whitespace() && char.is_whitespace() => {
                continue;
            }
            _ => last_char = Some(normalized_char),
        }
        result.push(normalized_char);
    }
    result
}

/// Zed's: `agentz::GoTo` reads "agentz: go to", keeping acronyms whole.
fn humanize_action_name(name: &str) -> String {
    let chars = name.chars().collect::<Vec<_>>();
    let capacity = name.len() + chars.iter().filter(|char| char.is_uppercase()).count();
    let mut result = String::with_capacity(capacity);
    let mut index = 0;
    while index < chars.len() {
        let char = chars[index];
        if char == ':' {
            if result.ends_with(':') {
                result.push(' ');
            } else {
                result.push(':');
            }
            index += 1;
        } else if char == '_' {
            result.push(' ');
            index += 1;
        } else if char.is_uppercase() {
            let start = index;
            index += 1;
            while chars
                .get(index)
                .is_some_and(|next_char| next_char.is_uppercase())
            {
                index += 1;
            }
            let uppercase_run = &chars[start..index];
            if uppercase_run.len() > 1 {
                let split_before_last = chars
                    .get(index)
                    .is_some_and(|next_char| next_char.is_lowercase());
                let acronym_end = if split_before_last {
                    uppercase_run.len() - 1
                } else {
                    uppercase_run.len()
                };
                if acronym_end > 0 {
                    if !result.ends_with(' ') {
                        result.push(' ');
                    }
                    result.extend(&uppercase_run[..acronym_end]);
                }
                if split_before_last {
                    if !result.ends_with(' ') {
                        result.push(' ');
                    }
                    result.extend(uppercase_run[acronym_end].to_lowercase());
                }
            } else {
                if !result.ends_with(' ') {
                    result.push(' ');
                }
                result.extend(char.to_lowercase());
            }
        } else {
            result.push(char);
            index += 1;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{Command, humanize_action_name, matching_commands, normalize_action_query};

    fn commands(names: &[&str]) -> Vec<Command> {
        names
            .iter()
            .map(|name| Command {
                name: humanize_action_name(name).into(),
                action: Box::new(menu::Confirm),
                search_terms: super::search_terms(name),
            })
            .collect()
    }

    fn found(query: &str, commands: &[Command]) -> Vec<String> {
        matching_commands(query, commands)
            .into_iter()
            .map(|(index, _)| commands[index].name.to_string())
            .collect()
    }

    /// Enter runs the first, so what's typed finds the command it names before one that only
    /// has its letters, and with nothing typed they stay in order.
    #[test]
    fn the_closest_command_comes_first() {
        let commands = commands(&[
            "agent::ClearMessageQueue",
            "agent::CycleModeSelector",
            "agent::PasteRaw",
            "agentz::GoTo",
            "agentz::NewChat",
            "agentz::NewThread",
            "agentz::ToggleTerminal",
        ]);
        assert_eq!(found("go to", &commands)[0], "agentz: go to");
        assert_eq!(found("agentz::GoTo", &commands)[0], "agentz: go to");
        assert_eq!(
            found("new", &commands)[..2],
            ["agentz: new chat", "agentz: new thread"]
        );
        assert_eq!(found("term", &commands)[0], "agentz: toggle terminal");
        let all: Vec<String> = commands.iter().map(|it| it.name.to_string()).collect();
        assert_eq!(found("", &commands), all);
    }

    #[test]
    fn a_command_is_found_by_its_search_terms_too() {
        let commands = commands(&["agent::FindInThread", "agentz::NewThread"]);
        let find = "agent: find in thread";
        assert_eq!(found("messages", &commands), [find]);
        assert_eq!(found("plan", &commands), [find]);
        // Its name has nothing to light up then.
        let positions = |query: &str| matching_commands(query, &commands)[0].1.clone();
        assert!(positions("messages").is_empty());
        assert_eq!(positions("find"), [7, 8, 9, 10]);
    }

    /// Typing what the shortcut sheet calls a command finds it, for every one the palette can
    /// list.
    #[gpui::test]
    fn a_command_is_found_by_what_the_shortcut_sheet_calls_it(cx: &mut gpui::TestAppContext) {
        let titles = cx.update(|cx| {
            crate::init_for_test(cx);
            crate::shortcut_sheet::command_titles(cx)
        });
        let mut names: Vec<&str> = titles
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| {
                let namespace = name.split("::").next().unwrap_or_default();
                !super::HIDDEN_NAMESPACES.contains(&namespace)
            })
            .collect();
        names.sort_unstable();
        names.dedup();
        let commands: Vec<Command> = names
            .iter()
            .map(|name| Command {
                name: humanize_action_name(name).into(),
                action: Box::new(menu::Confirm),
                search_terms: super::search_terms(name, &titles),
            })
            .collect();
        let found = |title: &str| -> Vec<&str> {
            let query = super::fold_query(title);
            commands
                .iter()
                .filter(|command| match_command(&query, command).is_some())
                .map(|command| command.name.as_ref())
                .collect()
        };
        for (title, name) in [
            ("Change Model", "agent: toggle model selector"),
            ("Paste as Plain Text", "agent: paste raw"),
            ("Switch Project…", "agentz: toggle project switcher"),
            ("Toggle Changes", "agentz: toggle diff"),
        ] {
            assert_eq!(found(title), [name]);
        }
        for (name, title) in &titles {
            if names.contains(name) {
                assert!(
                    found(title).contains(&humanize_action_name(name).as_str()),
                    "{title} finds {name}"
                );
            }
        }
    }

    #[test]
    fn action_names_read_as_zed_reads_them() {
        assert_eq!(
            humanize_action_name("agentz::ToggleSidePanel"),
            "agentz: toggle side panel"
        );
        assert_eq!(
            humanize_action_name("agentz::ToggleProjectSwitcher"),
            "agentz: toggle project switcher"
        );
        assert_eq!(humanize_action_name("go_to::Toggle"), "go to: toggle");
        assert_eq!(humanize_action_name("editor::OpenURL"), "editor: open URL");
        assert_eq!(
            humanize_action_name("editor::OpenURLParser"),
            "editor: open URL parser"
        );
    }

    #[test]
    fn queries_match_either_way_of_naming() {
        assert_eq!(normalize_action_query("split  right"), "split right");
        assert_eq!(
            normalize_action_query("agentz::togglesidepanel"),
            "agentz:togglesidepanel"
        );
        assert_eq!(normalize_action_query("new_thread"), "new thread");
    }
}
