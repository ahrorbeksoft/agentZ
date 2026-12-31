//! t3code's project icon dialogs, opened from a project's settings. Choose Icon picks one of
//! the app's icons in a color (Zed's icons, where t3code has Lucide's), an emoji, or a
//! monogram. Choose File picks an image file in the project, listed by its machine's server,
//! or, on this Mac, any file the system's file picker opens.

use std::path::PathBuf;
use std::rc::Rc;

use agentz_protocol::{Request, Response};
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    ScrollHandle, Stateful, Subscription, Task, Window,
};
use projects::{ProjectIcon, ProjectId};
use strum::IntoEnumIterator as _;
use text_input::{TextInput, TextInputEvent};
use ui::utils::capitalize;
use ui::{
    HighlightedLabel, ListItem, ListItemSpacing, ListSubHeader, ToggleButtonSimple, Tooltip,
    WithScrollbar as _, prelude::*,
};
use unicode_properties::UnicodeEmoji as _;
use unicode_segmentation::UnicodeSegmentation as _;

use crate::controls::{SCROLLBAR_SPACE, field_label, key_hint, nothing_listed, wide_choice_switch};
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_heading, dialog_input,
    dialog_surface, footer_button, in_sheet, picker_search_row,
};
use crate::project_info::{
    MONOGRAM_COLORS, automatic_monogram, emoji_font, monogram_swatch, monogram_text, named_color,
    render_monogram,
};
use crate::quick_loading::loading_line;
use crate::server_client::ServerClient;
use search_folding::{fold_search_text, fuzzy_match, rank_files};

const ICON_PICKER_KEY_CONTEXT: &str = "ProjectIconPicker";
const IMAGE_PICKER_KEY_CONTEXT: &str = "ProjectImagePicker";
/// t3code's dialog is 32rem wide.
const ICON_PICKER_WIDTH: Pixels = px(512.);
const GRID_COLUMNS: u16 = 10;
/// A grid tile and the gap between two, and a phone dialog's padding around the grid
/// (`dialog_body`'s in a sheet).
const TILE_SIZE: Pixels = px(40.);
const TILE_GAP: Pixels = px(4.);
const CARD_PADDING: Pixels = px(16.);
/// The least room under the tabs, so they stay under the mouse as one is picked or a search
/// finds little: what Icons takes with its colors, its field and two rows of tiles, in pixels
/// and in the label's text.
const LEAST_TAB_HEIGHT: (Pixels, Rems) = (px(177.), rems(1.25));
/// t3code's grids scroll past 16rem.
const GRID_MAX_HEIGHT: Pixels = px(256.);
/// t3code's search shows its first 60 icons.
const ICON_SEARCH_LIMIT: usize = 60;
/// t3code's `PROJECT_FILE_PICKER_RESULT_LIMIT`.
const IMAGE_LIMIT: usize = 200;
/// t3code's default, `folder-code`, is a folder here.
const DEFAULT_ICON: IconName = IconName::Folder;
const DEFAULT_EMOJI: &str = "💻";

/// t3code's popular icons, shown before a search, as far as Zed has them: a folder for
/// `folder-code`, a globe for `globe-2`, a box for `package`, a hammer for `wrench`, and so on.
const POPULAR_ICONS: [IconName; 18] = [
    IconName::Folder,
    IconName::Code,
    IconName::Terminal,
    IconName::ToolWeb,
    IconName::Server,
    IconName::DatabaseZap,
    IconName::Bot,
    IconName::Sparkle,
    IconName::Laptop,
    IconName::Screen,
    IconName::Cloud,
    IconName::Box,
    IconName::Book,
    IconName::Lock,
    IconName::Image,
    IconName::GitBranch,
    IconName::Blocks,
    IconName::ToolHammer,
];

/// t3code's `PROJECT_EMOJIS`.
const PROJECT_EMOJIS: [(&str, &str); 30] = [
    ("💻", "Computer"),
    ("🛠️", "Tools"),
    ("🚀", "Rocket"),
    ("🤖", "Robot"),
    ("✨", "Sparkles"),
    ("⚡", "Lightning"),
    ("🌐", "Web"),
    ("📱", "Mobile"),
    ("🖥️", "Desktop"),
    ("⌨️", "Keyboard"),
    ("⚙️", "Gear"),
    ("🗄️", "Database"),
    ("☁️", "Cloud"),
    ("📦", "Package"),
    ("📚", "Books"),
    ("🧪", "Test tube"),
    ("🔒", "Lock"),
    ("🎮", "Game"),
    ("🎵", "Music"),
    ("🎬", "Movie"),
    ("🖼️", "Picture"),
    ("🛍️", "Shopping"),
    ("🔥", "Fire"),
    ("💡", "Idea"),
    ("🧩", "Puzzle"),
    ("📊", "Chart"),
    ("🧠", "Brain"),
    ("🦄", "Unicorn"),
    ("🐙", "Octopus"),
    ("🌱", "Seedling"),
];

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(ICON_PICKER_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(ICON_PICKER_KEY_CONTEXT)),
        KeyBinding::new("up", menu::SelectPrevious, Some(IMAGE_PICKER_KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(IMAGE_PICKER_KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(IMAGE_PICKER_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(IMAGE_PICKER_KEY_CONTEXT)),
    ]);
}

/// The icons whose names have the query in them, as t3code searches Lucide's, or the popular
/// ones without a query.
fn matching_icons(query: &str) -> Vec<IconName> {
    let query = fold_search_text(query.trim());
    let query = query
        .split(|character: char| character.is_whitespace() || character == '-')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    if query.is_empty() {
        return POPULAR_ICONS.to_vec();
    }
    IconName::iter()
        .filter(|icon| <&'static str>::from(*icon).contains(&query))
        .take(ICON_SEARCH_LIMIT)
        .collect()
}

/// An icon's name in words, as t3code labels one: `git_branch` is "Git Branch".
fn icon_label(icon: IconName) -> String {
    <&'static str>::from(icon)
        .split('_')
        .map(capitalize)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first emoji in what was pasted, as t3code's `firstEmoji` finds it: the first grapheme,
/// if it's a pictograph, a flag or a keycap.
fn first_emoji(value: &str) -> Option<&str> {
    let grapheme = value.trim().graphemes(true).next()?;
    let characters: Vec<char> = grapheme.chars().collect();
    let is_regional_indicator = |character: &char| ('\u{1F1E6}'..='\u{1F1FF}').contains(character);
    let is_flag = characters.len() == 2 && characters.iter().all(is_regional_indicator);
    let is_keycap = matches!(
        characters[..],
        [base, '\u{20E3}'] | [base, '\u{FE0F}', '\u{20E3}']
            if base.is_ascii_digit() || base == '#' || base == '*'
    );
    // Digits, `#` and `*` are emoji characters too, but only as keycaps.
    let is_pictograph = characters.iter().any(|character| {
        !character.is_ascii() && !is_regional_indicator(character) && character.is_emoji_char()
    });
    (is_flag || is_keycap || is_pictograph).then_some(grapheme)
}

/// What the monogram's letters are kept as, if they're one or two letters or numbers.
fn valid_monogram(letters: &str) -> Option<String> {
    let text = letters.trim().to_uppercase();
    let count = text.chars().count();
    ((1..=2).contains(&count) && text.chars().all(char::is_alphanumeric)).then_some(text)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Icons,
    Emoji,
    Monogram,
}

/// t3code's "Choose project icon" dialog.
pub struct ProjectIconPicker {
    focus_handle: FocusHandle,
    mode: Mode,
    icon: IconName,
    /// One of [`MONOGRAM_COLORS`]' names.
    color: &'static str,
    emoji: SharedString,
    automatic_monogram: String,
    search: Entity<TextInput>,
    letters: Entity<TextInput>,
    custom_emoji: Entity<TextInput>,
    icons_scroll: ScrollHandle,
    emoji_scroll: ScrollHandle,
    on_save: Rc<dyn Fn(ProjectIcon, &mut Window, &mut App)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for ProjectIconPicker {}

impl Focusable for ProjectIconPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ProjectIconPicker {
    /// Opens on the project's current icon, or on the folder icon in the project's automatic
    /// color.
    pub fn new(
        current: Option<&ProjectIcon>,
        project_name: &str,
        on_save: impl Fn(ProjectIcon, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (automatic_monogram, automatic_color) = automatic_monogram(project_name);
        let mode = match current {
            Some(ProjectIcon::Emoji { .. }) => Mode::Emoji,
            Some(ProjectIcon::Monogram { .. }) => Mode::Monogram,
            Some(ProjectIcon::Icon { .. } | ProjectIcon::Image { .. }) | None => Mode::Icons,
        };
        let icon = match current {
            Some(ProjectIcon::Icon { name, .. }) => name.parse().unwrap_or(DEFAULT_ICON),
            _ => DEFAULT_ICON,
        };
        let color = match current {
            Some(ProjectIcon::Icon { color, .. } | ProjectIcon::Monogram { color, .. }) => {
                MONOGRAM_COLORS
                    .iter()
                    .find(|(name, _, _)| name == color)
                    .map(|(name, _, _)| *name)
            }
            _ => None,
        }
        .unwrap_or(automatic_color);
        let emoji = match current {
            Some(ProjectIcon::Emoji { emoji }) => emoji.clone(),
            _ => DEFAULT_EMOJI.to_string(),
        };
        let letters_text = match current {
            Some(ProjectIcon::Monogram { text, .. }) => text.clone(),
            _ => automatic_monogram.clone(),
        };
        let search = cx.new(|cx| TextInput::new("Search icons", cx));
        let letters = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            input.set_text(letters_text, cx);
            input
        });
        let custom_emoji = cx.new(|cx| TextInput::new("Paste an emoji", cx));
        let subscriptions = vec![
            cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
                this.icons_scroll.scroll_to_item(0);
                cx.notify();
            }),
            cx.subscribe(&letters, |_, _, _: &TextInputEvent, cx| cx.notify()),
            cx.subscribe(&custom_emoji, |this, input, _: &TextInputEvent, cx| {
                if let Some(emoji) = first_emoji(input.read(cx).text()) {
                    this.emoji = emoji.to_string().into();
                    cx.notify();
                }
            }),
        ];
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let this = Self {
            focus_handle,
            mode,
            icon,
            color,
            emoji: emoji.into(),
            automatic_monogram,
            search,
            letters,
            custom_emoji,
            icons_scroll: ScrollHandle::new(),
            emoji_scroll: ScrollHandle::new(),
            on_save: Rc::new(on_save),
            _subscriptions: subscriptions,
        };
        this.focus_field(window, cx);
        this
    }

    /// The open tab's field takes the keys, ready to type in. Not in a phone's sheet, which its
    /// keyboard would cover.
    fn focus_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        if in_sheet(window) {
            return;
        }
        let field = match self.mode {
            Mode::Icons => &self.search,
            Mode::Emoji => &self.custom_emoji,
            Mode::Monogram => {
                self.letters
                    .update(cx, |letters, cx| letters.select_all_text(cx));
                &self.letters
            }
        };
        window.focus(&field.focus_handle(cx), cx);
    }

    fn monogram(&self, cx: &App) -> Option<String> {
        valid_monogram(self.letters.read(cx).text())
    }

    /// What Save Icon keeps, unless the monogram's letters aren't valid.
    fn chosen(&self, cx: &App) -> Option<ProjectIcon> {
        Some(match self.mode {
            Mode::Icons => ProjectIcon::Icon {
                name: <&'static str>::from(self.icon).to_string(),
                color: self.color.to_string(),
            },
            Mode::Emoji => ProjectIcon::Emoji {
                emoji: self.emoji.to_string(),
            },
            Mode::Monogram => ProjectIcon::Monogram {
                text: self.monogram(cx)?,
                color: self.color.to_string(),
            },
        })
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(icon) = self.chosen(cx) else {
            return;
        };
        cx.emit(DismissEvent);
        (self.on_save)(icon, window, cx);
    }

    /// Enter saves as Save Icon does, but only what the tab shows: not an icon chosen before
    /// that the search leaves out, nor an emoji other than what was typed.
    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let is_shown = match self.mode {
            Mode::Icons => matching_icons(self.search.read(cx).text()).contains(&self.icon),
            Mode::Emoji => {
                let typed = self.custom_emoji.read(cx).text();
                typed.trim().is_empty() || first_emoji(typed).is_some()
            }
            Mode::Monogram => true,
        };
        if is_shown {
            self.save(window, cx);
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.focus_field(window, cx);
        cx.notify();
    }

    fn render_mode_tabs(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |label: &'static str, mode: Mode, cx: &mut Context<Self>| {
            ToggleButtonSimple::new(
                label,
                cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)),
            )
        };
        div()
            .debug_selector(|| "project-icon-modes".into())
            .child(wide_choice_switch(
                "project-icon-modes",
                [
                    tab("Icons", Mode::Icons, cx),
                    tab("Emoji", Mode::Emoji, cx),
                    tab("Monogram", Mode::Monogram, cx),
                ],
                match self.mode {
                    Mode::Icons => 0,
                    Mode::Emoji => 1,
                    Mode::Monogram => 2,
                },
                in_sheet(window),
            ))
    }

    fn render_colors(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let selected_border = colors.text.opacity(0.64);
        v_flex()
            .gap_2()
            .child(field_label("Color"))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1p5()
                    .children(MONOGRAM_COLORS.iter().map(|(name, light, dark)| {
                        let is_selected = *name == self.color;
                        div()
                            .id(SharedString::from(format!("project-icon-color-{name}")))
                            .debug_selector(move || format!("project-icon-color-{name}"))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(if is_selected {
                                selected_border
                            } else {
                                gpui::transparent_black()
                            })
                            .cursor_pointer()
                            .tooltip(Tooltip::text(capitalize(name)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.color = name;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .size(px(16.))
                                    .rounded_full()
                                    .bg(monogram_swatch(*light, *dark, cx)),
                            )
                    })),
            )
    }

    /// A grid's tile, outlined and filled while it's the one chosen, as t3code's.
    fn tile(id: SharedString, is_selected: bool, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors();
        let hover = colors.element_hover;
        div()
            .id(id)
            .h(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .border_1()
            .border_color(if is_selected {
                colors.border
            } else {
                gpui::transparent_black()
            })
            .when(is_selected, |tile| tile.bg(colors.element_selected))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
    }

    /// A grid that scrolls past t3code's height, its scrollbar on a wrapper that doesn't.
    fn scrolling_grid(
        id: &'static str,
        scroll: &ScrollHandle,
        tiles: Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Fewer columns on a phone, where ten would crush the tiles: as many 40 px tiles,
        // 4 px apart, as fit the sheet's width inside the dialog's padding.
        let columns = if in_sheet(window) {
            let available = window.viewport_size().width - CARD_PADDING * 2.;
            let fitting = ((available + TILE_GAP) / (TILE_SIZE + TILE_GAP)).floor();
            (fitting.max(3.) as u16).min(GRID_COLUMNS)
        } else {
            GRID_COLUMNS
        };
        div()
            .id(SharedString::from(format!("{id}-scroll")))
            // Its scrollbar is in the dialog's padding, clear of the last tiles.
            .mr(-SCROLLBAR_SPACE)
            .child(
                div()
                    .id(id)
                    .max_h(GRID_MAX_HEIGHT)
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .child(
                        div()
                            .grid()
                            .grid_cols(columns)
                            .gap_1()
                            .p_0p5()
                            .mr(SCROLLBAR_SPACE)
                            .children(tiles),
                    ),
            )
            .vertical_scrollbar_for(scroll, window, cx)
    }

    fn render_icons(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let icons = matching_icons(self.search.read(cx).text());
        let color = named_color(self.color, cx).unwrap_or(cx.theme().colors().icon);
        let tiles: Vec<AnyElement> = icons
            .iter()
            .map(|icon| {
                let icon = *icon;
                let name: &'static str = icon.into();
                Self::tile(format!("project-icon-{name}").into(), icon == self.icon, cx)
                    .debug_selector(move || format!("project-icon-{name}"))
                    .tooltip(Tooltip::text(icon_label(icon)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.icon = icon;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(icon)
                            .size(IconSize::Custom(rems_from_px(20_f32)))
                            .color(Color::Custom(color)),
                    )
                    .into_any_element()
            })
            .collect();
        v_flex()
            .gap_2()
            .child(dialog_input(&self.search, false, window, cx))
            .when(icons.is_empty(), |this| {
                this.child(
                    h_flex().justify_center().py_8().child(
                        Label::new(nothing_listed(self.search.read(cx).text(), "No icons"))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                )
            })
            .when(!icons.is_empty(), |this| {
                this.child(Self::scrolling_grid(
                    "project-icons",
                    &self.icons_scroll,
                    tiles,
                    window,
                    cx,
                ))
            })
    }

    fn render_emoji(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tiles: Vec<AnyElement> = PROJECT_EMOJIS
            .iter()
            .enumerate()
            .map(|(index, (emoji, label))| {
                let emoji = *emoji;
                emoji_font(Self::tile(
                    format!("project-emoji-{index}").into(),
                    *self.emoji == *emoji,
                    cx,
                ))
                .debug_selector(move || format!("project-emoji-{label}"))
                .tooltip(Tooltip::text(*label))
                .text_size(px(20.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.emoji = emoji.into();
                    cx.notify();
                }))
                .child(emoji)
                .into_any_element()
            })
            .collect();
        v_flex()
            .gap_4()
            .child(Self::scrolling_grid(
                "project-emoji",
                &self.emoji_scroll,
                tiles,
                window,
                cx,
            ))
            .child(
                v_flex()
                    .gap_2()
                    .child(field_label("Or paste any emoji"))
                    .child(dialog_input(&self.custom_emoji, false, window, cx)),
            )
    }

    fn render_monogram(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let monogram = self.monogram(cx);
        let is_invalid = monogram.is_none();
        let preview = monogram.unwrap_or_else(|| self.automatic_monogram.clone());
        let color = named_color(self.color, cx).unwrap_or(cx.theme().colors().icon);
        let font_family = theme::theme_settings(cx).buffer_font(cx).family.clone();
        h_flex()
            .gap_4()
            .py_2()
            .child(render_monogram(
                monogram_text(&preview).into(),
                color,
                font_family,
                px(48.),
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .gap_2()
                    .child(Label::new("Letters").size(LabelSize::Small))
                    .child(
                        div()
                            .debug_selector(|| "project-monogram-letters".into())
                            .child(dialog_input(&self.letters, is_invalid, window, cx)),
                    )
                    .child(
                        Label::new("One or two letters or numbers.")
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
    }
}

impl Render for ProjectIconPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_save = self.chosen(cx).is_some();
        let body = match self.mode {
            Mode::Icons => self.render_icons(window, cx).into_any_element(),
            Mode::Emoji => self.render_emoji(window, cx).into_any_element(),
            Mode::Monogram => self.render_monogram(window, cx).into_any_element(),
        };
        dialog_surface(DialogFrame::Card, ICON_PICKER_WIDTH, window, cx)
            .key_context(ICON_PICKER_KEY_CONTEXT)
            .debug_selector(|| "project-icon-picker".into())
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(
                dialog_body(window)
                    .gap_4()
                    .child(dialog_heading(
                        "Choose project icon",
                        "Choose an icon, emoji, or monogram.",
                        window,
                        cx,
                    ))
                    .child(self.render_mode_tabs(window, cx))
                    .child(
                        v_flex()
                            .gap_4()
                            .when(!in_sheet(window), |tab| {
                                let (pixels, text) = LEAST_TAB_HEIGHT;
                                tab.min_h(pixels + text.to_pixels(window.rem_size()))
                            })
                            .when(self.mode != Mode::Emoji, |tab| {
                                tab.child(self.render_colors(cx))
                            })
                            .child(body),
                    ),
            )
            .child(dialog_footer(
                None,
                vec![
                    footer_button(
                        "project-icon-cancel",
                        "Cancel",
                        FooterRole::Cancel,
                        false,
                        cx.listener(|this, _, window, cx| this.cancel(&menu::Cancel, window, cx)),
                        window,
                    ),
                    footer_button(
                        "project-icon-save",
                        "Save Icon",
                        FooterRole::Primary,
                        !can_save,
                        cx.listener(|this, _, window, cx| this.save(window, cx)),
                        window,
                    ),
                ],
                window,
                cx,
            ))
    }
}

/// t3code's file picker for a project's icon: the image files in the project, searched by
/// path.
pub struct ProjectImagePicker {
    project_name: SharedString,
    search: Entity<TextInput>,
    /// The files' paths in the project, once its server has listed them, or why it couldn't.
    files: Option<Result<Vec<String>, SharedString>>,
    /// The files that match, by index, with where their paths matched, ranked as the Files list
    /// ranks them.
    matches: Vec<(usize, Vec<usize>)>,
    selected_index: usize,
    scroll_handle: ScrollHandle,
    on_select: Rc<dyn Fn(PathBuf, &mut Window, &mut App)>,
    /// Opens this Mac's file picker, for a file outside the project.
    on_pick_external: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    _list: Task<()>,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for ProjectImagePicker {}

impl Focusable for ProjectImagePicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl ProjectImagePicker {
    pub fn new(
        client: &Entity<ServerClient>,
        project: ProjectId,
        project_name: SharedString,
        on_select: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
        on_pick_external: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextInput::new("Search image files…", cx));
        let subscription = cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
            this.selected_index = 0;
            this.update_matches(cx);
        });
        window.focus(&search.focus_handle(cx), cx);
        let listing = client.read(cx).request(Request::ProjectImageFiles(project));
        let list = cx.spawn(async move |this, cx| {
            let files = match listing.await {
                Ok(Response::Files(listing)) => Ok(listing
                    .entries
                    .into_iter()
                    .filter(|entry| !entry.is_dir)
                    .map(|entry| entry.path)
                    .collect()),
                Ok(response) => Err(format!("Unexpected response: {response:?}").into()),
                Err(error) => Err(format!("{error:#}").into()),
            };
            this.update(cx, |this, cx| {
                this.files = Some(files);
                this.update_matches(cx);
            })
            .ok();
        });
        Self {
            project_name,
            search,
            files: None,
            matches: Vec::new(),
            selected_index: 0,
            scroll_handle: ScrollHandle::new(),
            on_select: Rc::new(on_select),
            on_pick_external,
            _list: list,
            _subscription: subscription,
        }
    }

    /// t3code's query: leading `@`, `.` and `/` and every space dropped.
    fn query(&self, cx: &App) -> String {
        let query = self
            .search
            .read(cx)
            .text()
            .trim()
            .trim_start_matches(['@', '.', '/'])
            .split_whitespace()
            .collect::<String>();
        fold_search_text(&query)
    }

    fn update_matches(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        self.matches = match &self.files {
            Some(Ok(files)) if query.is_empty() => (0..files.len().min(IMAGE_LIMIT))
                .map(|index| (index, Vec::new()))
                .collect(),
            Some(Ok(files)) => rank_files(&query, files.iter().map(String::as_str), IMAGE_LIMIT)
                .into_iter()
                .map(|file| (file.index, file.positions))
                .collect(),
            _ => Vec::new(),
        };
        self.selected_index = self
            .selected_index
            .min(self.matches.len().saturating_sub(1));
        self.scroll_handle.scroll_to_item(0);
        cx.notify();
    }

    fn path(&self, index: usize) -> Option<&str> {
        let (file, _) = self.matches.get(index)?;
        match &self.files {
            Some(Ok(files)) => files.get(*file).map(String::as_str),
            _ => None,
        }
    }

    fn select_next(&mut self, _: &menu::SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if !self.matches.is_empty() {
            self.selected_index = (self.selected_index + 1) % self.matches.len();
            // The project's heading is the list's first item.
            self.scroll_handle.scroll_to_item(self.selected_index + 1);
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
            self.scroll_handle.scroll_to_item(self.selected_index + 1);
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.path(self.selected_index).map(PathBuf::from) {
            self.choose(path, window, cx);
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn choose(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
        (self.on_select)(path, window, cx);
    }

    fn pick_external(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = self.on_pick_external.clone() else {
            return;
        };
        cx.emit(DismissEvent);
        pick(window, cx);
    }

    fn render_empty_message(&self, cx: &App) -> AnyElement {
        let query = self.query(cx);
        let message: SharedString = match &self.files {
            Some(Err(error)) => error.clone(),
            None => {
                return loading_line(if !query.is_empty() {
                    "Searching project files…"
                } else {
                    "Indexing project files…"
                })
                .label_size(LabelSize::Default)
                .into_any_element();
            }
            Some(Ok(_)) => nothing_listed(&query, "No image files").into(),
        };
        Label::new(message).color(Color::Muted).into_any_element()
    }

    fn render_match(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, path_positions) = self.matches.get(index)?;
        let path = self.path(index)?.to_string();
        let name_start = path.rfind('/').map_or(0, |slash| slash + 1);
        let name = path[name_start..].to_string();
        let name_positions = fuzzy_match(&self.query(cx), &name).unwrap_or_default();
        let selector = format!("project-image-{path}");
        Some(
            ListItem::new(("project-image", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(index == self.selected_index)
                .start_slot(
                    Icon::new(IconName::Image)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    h_flex()
                        .debug_selector(move || selector)
                        .min_w_0()
                        .gap_2()
                        .child(HighlightedLabel::new(name, name_positions))
                        .child(
                            HighlightedLabel::new(path.clone(), path_positions.clone())
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose(PathBuf::from(&path), window, cx)
                }))
                .into_any_element(),
        )
    }
}

impl Render for ProjectImagePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        let mut rows = Vec::with_capacity(self.matches.len() + 1);
        if !self.matches.is_empty() {
            rows.push(
                ListSubHeader::new(self.project_name.clone())
                    .inset(true)
                    .into_any_element(),
            );
        }
        rows.extend((0..self.matches.len()).filter_map(|index| self.render_match(index, cx)));
        // A browser picks one of its own files, which the project's machine keeps.
        let external_label = if cfg!(target_family = "wasm") {
            "Choose from This Device…".to_string()
        } else if cx.platform_info().is_mac() {
            "Open in Finder".to_string()
        } else if cx.platform_info().os == gpui::OperatingSystem::Windows {
            "Open in File Explorer".to_string()
        } else {
            "Open in Files".to_string()
        };
        let hint = |key: &'static str, label: &'static str, cx: &App| {
            h_flex()
                .gap_1()
                .child(key_hint(key, cx))
                .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
        };
        dialog_surface(DialogFrame::Picker, rems(34.), window, cx)
            .key_context(IMAGE_PICKER_KEY_CONTEXT)
            .debug_selector(|| "project-image-picker".into())
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(picker_search_row(&self.search, cx))
            .child(
                // The scrollbar sits on this non-scrolling wrapper so it stays put, as in Zed.
                v_flex()
                    .id("project-images-scroll")
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("project-images")
                            .min_h_0()
                            .max_h(rems(24.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p_1()
                            .children(rows)
                            .when(self.matches.is_empty(), |list| {
                                list.child(
                                    div().px_2().py_1p5().child(self.render_empty_message(cx)),
                                )
                            }),
                    )
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx),
            )
            .child(
                h_flex()
                    .px_3()
                    .py_1p5()
                    .gap_3()
                    .border_t_1()
                    .border_color(divider)
                    .child(hint("↵", "Select icon", cx))
                    .child(hint("esc", "Close", cx))
                    .child(div().flex_1())
                    .when(self.on_pick_external.is_some(), |footer| {
                        footer.child(
                            div()
                                .debug_selector(|| "project-image-external".into())
                                .child(
                                    Button::new("project-image-external", external_label)
                                        .style(ButtonStyle::Subtle)
                                        .label_size(LabelSize::Small)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.pick_external(window, cx)
                                        })),
                                ),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests;
