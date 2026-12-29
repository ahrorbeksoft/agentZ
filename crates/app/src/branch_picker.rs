//! The branches a new worktree or pasture can start from (t3code's branch picker): a search,
//! the local branches and then origin's, each with its mark, and a Fetch for origin's. New
//! Thread's "From main" opens it.

use std::rc::Rc;

use agentz_protocol::workspace::{GitBranch, ProjectGit};
use anyhow::Result;
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, ScrollHandle, Subscription, Task, Window,
};
use search_folding::{MatchRank, SearchQuery};
use text_input::{TextInput, TextInputEvent};
use ui::{
    ButtonLike, Divider, HighlightedLabel, ListItem, ListItemSpacing, Tooltip, WithScrollbar as _,
    prelude::*,
};

use crate::controls::{error_line, nothing_listed, picker_note};
use crate::dialog_layout::picker_search_row;
use crate::fixed_rows::fixed_rows;
use crate::quick_loading::ask_again_icon;

pub(crate) const KEY_CONTEXT: &str = "BranchPicker";
const PICKER_WIDTH: Rems = rems(20.);
const LIST_PADDING: Rems = rems(0.25);
/// Above and below the line before origin's branches.
const DIVIDER_PADDING: Rems = rems(0.25);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

/// `git fetch origin`, resolving to the repository's branches after it.
pub type FetchOrigin = Rc<dyn Fn(&mut App) -> Task<Result<ProjectGit>>>;

#[derive(Clone)]
struct BranchEntry {
    branch: GitBranch,
    mark: Option<&'static str>,
    positions: Vec<usize>,
}

pub struct BranchPicker {
    git: ProjectGit,
    /// The branch the new one starts from now.
    chosen: String,
    fetch: Option<FetchOrigin>,
    on_choose: Rc<dyn Fn(String, &mut Window, &mut App)>,
    search: Entity<TextInput>,
    entries: Vec<BranchEntry>,
    selected_index: usize,
    scroll_handle: ScrollHandle,
    /// A row's height as last drawn, to scroll to one: only those in view are made.
    row_height: Pixels,
    fetching: Option<Task<()>>,
    fetch_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for BranchPicker {}

impl Focusable for BranchPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl BranchPicker {
    /// `fetch` is offered when the repository has an origin.
    pub fn new(
        git: ProjectGit,
        chosen: String,
        fetch: Option<FetchOrigin>,
        on_choose: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextInput::new("Search branches…", cx));
        let subscriptions = vec![cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
            this.selected_index = 0;
            this.scroll_handle.scroll_to_item(0);
            this.update_entries(cx)
        })];
        window.focus(&search.focus_handle(cx), cx);
        let mut this = Self {
            fetch: fetch.filter(|_| git.has_origin),
            git,
            chosen,
            on_choose: Rc::new(on_choose),
            search,
            entries: Vec::new(),
            selected_index: 0,
            scroll_handle: ScrollHandle::new(),
            row_height: px(0.),
            fetching: None,
            fetch_error: None,
            _subscriptions: subscriptions,
        };
        this.update_entries(cx);
        this.selected_index = this
            .entries
            .iter()
            .position(|entry| entry.branch.name == this.chosen)
            .unwrap_or_default();
        this
    }

    fn update_entries(&mut self, cx: &mut Context<Self>) {
        let query = SearchQuery::new(self.search.read(cx).text().trim());
        let mut entries: Vec<(MatchRank, BranchEntry)> = self
            .git
            .branches
            .iter()
            .filter_map(|branch| {
                let (rank, positions) = query.rank(&branch.name)?;
                let entry = BranchEntry {
                    mark: self.git.mark(branch),
                    branch: branch.clone(),
                    positions,
                };
                Some((rank, entry))
            })
            .collect();
        // origin's stay under their divider.
        entries.sort_by_key(|(rank, entry)| (entry.branch.is_remote, *rank));
        self.entries = entries.into_iter().map(|(_, entry)| entry).collect();
        self.selected_index = self
            .selected_index
            .min(self.entries.len().saturating_sub(1));
        cx.notify();
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(fetch) = self.fetch.clone() else {
            return;
        };
        if self.fetching.is_some() {
            return;
        }
        let fetched = fetch(cx);
        self.fetch_error = None;
        self.fetching = Some(cx.spawn(async move |this, cx| {
            let fetched = fetched.await;
            this.update(cx, |this, cx| {
                this.fetching = None;
                match fetched {
                    Ok(git) => {
                        this.git = git;
                        this.update_entries(cx);
                    }
                    Err(error) => {
                        this.fetch_error = Some(format!("{error:#}").into());
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// How many local branches come before origin's.
    fn local_count(&self) -> usize {
        self.entries
            .iter()
            .position(|entry| entry.branch.is_remote)
            .unwrap_or(self.entries.len())
    }

    /// Scrolls no further than it takes to show the selected row.
    fn scroll_to_selection(&self, window: &Window) {
        let rem = window.rem_size();
        let padding = LIST_PADDING.to_pixels(rem);
        let local_count = self.local_count();
        let mut top = padding + self.row_height * self.selected_index as f32;
        if local_count > 0 && self.selected_index >= local_count {
            top += DIVIDER_PADDING.to_pixels(rem) * 2. + px(1.);
        }
        let bottom = top + self.row_height + padding;
        let view_height = self.scroll_handle.bounds().size.height;
        let offset = self.scroll_handle.offset();
        let y = offset.y.min(view_height - bottom).max(padding - top);
        self.scroll_handle.set_offset(gpui::point(offset.x, y));
    }

    fn select_next(&mut self, _: &menu::SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        if !self.entries.is_empty() {
            self.selected_index = (self.selected_index + 1) % self.entries.len();
            self.scroll_to_selection(window);
            cx.notify();
        }
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.entries.is_empty() {
            self.selected_index = self
                .selected_index
                .checked_sub(1)
                .unwrap_or(self.entries.len() - 1);
            self.scroll_to_selection(window);
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(self.selected_index) {
            let name = entry.branch.name.clone();
            self.choose(name, window, cx);
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn choose(&mut self, branch: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
        (self.on_choose)(branch, window, cx);
    }

    /// The rows from `first` on, `count` of them, of which only those in view are made: a
    /// repository can have thousands of branches.
    fn render_rows(&self, first: usize, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let picker = cx.entity();
        fixed_rows(count, self.row_height, move |row, _, cx| {
            picker.update(cx, |picker, cx| {
                match picker.entries.get(first + row).cloned() {
                    Some(entry) => picker.render_entry(first + row, entry, cx),
                    None => div().into_any_element(),
                }
            })
        })
        .into_any_element()
    }

    /// How tall a row is, from the first one.
    fn measure_row(&self, window: &mut Window, cx: &mut Context<Self>) -> Pixels {
        let Some(entry) = self.entries.first().cloned() else {
            return self.row_height;
        };
        let space = gpui::size(
            gpui::AvailableSpace::Definite(PICKER_WIDTH.to_pixels(window.rem_size())),
            gpui::AvailableSpace::MinContent,
        );
        self.render_entry(0, entry, cx)
            .layout_as_root(space, window, cx)
            .height
    }

    fn render_entry(&self, index: usize, entry: BranchEntry, cx: &mut Context<Self>) -> AnyElement {
        let is_chosen = entry.branch.name == self.chosen;
        let name = entry.branch.name.clone();
        let selector = format!("branch-{name}");
        let item =
            ListItem::new(("branch-picker-entry", index))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(index == self.selected_index)
                .start_slot(
                    Icon::new(IconName::GitBranch)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    div().min_w_0().overflow_hidden().child(
                        HighlightedLabel::new(entry.branch.name, entry.positions).truncate(),
                    ),
                )
                .end_slot(
                    h_flex()
                        .gap_1()
                        .children(entry.mark.map(|mark| {
                            Label::new(mark).size(LabelSize::XSmall).color(Color::Muted)
                        }))
                        .child(div().w(IconSize::Small.rems()).when(is_chosen, |this| {
                            this.child(
                                Icon::new(IconName::Check)
                                    .size(IconSize::Small)
                                    .color(Color::Accent),
                            )
                        })),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.choose(name.clone(), window, cx)),
                );
        div()
            .debug_selector(move || selector)
            .child(item)
            .into_any_element()
    }

    fn render_head(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        let is_fetching = self.fetching.is_some();
        h_flex()
            .px_3()
            .py_1()
            .gap_2()
            .border_b_1()
            .border_color(divider)
            .child(
                div().flex_1().child(
                    Label::new("Start from")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
            )
            .when(self.fetch.is_some(), |head| {
                // Zed's Fetch: its icon turns while it runs.
                head.child(
                    div().debug_selector(|| "branch-picker-fetch".into()).child(
                        ButtonLike::new("branch-picker-fetch")
                            .size(ButtonSize::Compact)
                            .disabled(is_fetching)
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(ask_again_icon(IconSize::XSmall, is_fetching))
                                    .child(Label::new("Fetch").size(LabelSize::Small)),
                            )
                            .tooltip(Tooltip::text("Fetch Origin's Branches"))
                            .on_click(cx.listener(|this, _, _, cx| this.fetch(cx))),
                    ),
                )
            })
    }
}

impl Render for BranchPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        self.row_height = self.measure_row(window, cx);
        let local_count = self.local_count();
        let remote_count = self.entries.len() - local_count;
        let mut rows = Vec::new();
        if local_count > 0 {
            rows.push(self.render_rows(0, local_count, cx));
        }
        if local_count > 0 && remote_count > 0 {
            rows.push(
                div()
                    .debug_selector(|| "branch-picker-remotes".into())
                    .flex_none()
                    .py(DIVIDER_PADDING)
                    .child(Divider::horizontal())
                    .into_any_element(),
            );
        }
        if remote_count > 0 {
            rows.push(self.render_rows(local_count, remote_count, cx));
        }

        v_flex()
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "branch-picker".into())
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .w(PICKER_WIDTH)
            .elevation_3(cx)
            .overflow_hidden()
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(self.render_head(cx))
            .child(
                // A smaller popover than the pickers, so a tighter row.
                picker_search_row(&self.search, cx).py_1p5(),
            )
            .child(
                div()
                    .id("branch-picker-scroll")
                    .child(
                        v_flex()
                            .id("branch-picker-entries")
                            .max_h(rems(20.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .p(LIST_PADDING)
                            .children(rows)
                            .when(self.entries.is_empty(), |list| {
                                let query = self.search.read(cx).text();
                                list.child(picker_note(nothing_listed(query, "No branches yet")))
                            }),
                    )
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx),
            )
            .children(self.fetch_error.clone().map(|error| {
                div()
                    .debug_selector(|| "branch-picker-fetch-error".into())
                    .px_3()
                    .py_1p5()
                    .border_t_1()
                    .border_color(divider)
                    .child(error_line(error))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use std::cell::{Cell, RefCell};

    fn branch(name: &str, is_remote: bool, is_checked_out: bool) -> GitBranch {
        GitBranch {
            name: name.into(),
            is_remote,
            is_checked_out,
        }
    }

    fn git() -> ProjectGit {
        ProjectGit {
            is_repository: true,
            branch: Some("login-fix".into()),
            default_branch: Some("main".into()),
            has_origin: true,
            branches: vec![
                branch("login-fix", false, true),
                branch("main", false, false),
                branch("agentz/docs", false, true),
                branch("spike", false, false),
                branch("origin/main", true, false),
            ],
            ..Default::default()
        }
    }

    fn rows(
        picker: &Entity<BranchPicker>,
        cx: &mut VisualTestContext,
    ) -> Vec<(String, Option<&'static str>)> {
        picker.read_with(cx, |picker, _| {
            picker
                .entries
                .iter()
                .map(|entry| (entry.branch.name.clone(), entry.mark))
                .collect()
        })
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    /// Local branches come first, each with t3code's mark, then origin's after a divider;
    /// the search narrows them, and Fetch brings origin's new ones, or says why it couldn't.
    #[gpui::test]
    fn origins_branches_follow_the_local_ones_and_fetch_adds_theirs(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let chosen: Rc<RefCell<Vec<String>>> = Rc::default();
        let fetches = Rc::new(Cell::new(0));
        let fetch: FetchOrigin = {
            let fetches = fetches.clone();
            Rc::new(move |_: &mut App| {
                fetches.set(fetches.get() + 1);
                if fetches.get() == 1 {
                    return Task::ready(Err(anyhow::anyhow!("Could not resolve host")));
                }
                let mut fetched = git();
                fetched
                    .branches
                    .push(branch("origin/teammate", true, false));
                Task::ready(Ok(fetched))
            })
        };
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let chosen = chosen.clone();
            BranchPicker::new(
                git(),
                "main".into(),
                Some(fetch),
                move |branch, _, _| chosen.borrow_mut().push(branch),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let named = |rows: &[(&str, Option<&'static str>)]| {
            rows.iter()
                .map(|(name, mark)| (name.to_string(), *mark))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(&picker, cx),
            named(&[
                ("login-fix", Some("current")),
                ("main", Some("default")),
                ("agentz/docs", Some("worktree")),
                ("spike", None),
                ("origin/main", Some("remote")),
            ])
        );
        // The base chosen now is selected.
        assert_eq!(picker.read_with(cx, |picker, _| picker.selected_index), 1);
        let spike = cx.debug_bounds("branch-spike").expect("spike is listed");
        let divider = cx
            .debug_bounds("branch-picker-remotes")
            .expect("a divider before origin's");
        let remote = cx
            .debug_bounds("branch-origin/main")
            .expect("origin/main is listed");
        assert!(spike.bottom() <= divider.top() && divider.bottom() <= remote.top());

        cx.simulate_input("main");
        assert_eq!(
            rows(&picker, cx),
            named(&[("main", Some("default")), ("origin/main", Some("remote"))])
        );
        picker.update_in(cx, |picker, window, cx| {
            picker
                .search
                .update(cx, |search, cx| search.set_text("", cx));
            picker.update_entries(cx);
            window.focus(&picker.search.focus_handle(cx), cx);
        });

        click("branch-picker-fetch", cx);
        assert!(cx.debug_bounds("branch-picker-fetch-error").is_some());
        assert!(cx.debug_bounds("branch-origin/teammate").is_none());
        click("branch-picker-fetch", cx);
        assert_eq!(fetches.get(), 2);
        assert!(cx.debug_bounds("branch-picker-fetch-error").is_none());
        click("branch-origin/teammate", cx);
        assert_eq!(*chosen.borrow(), vec!["origin/teammate".to_string()]);
    }

    /// Enter takes the branch named as typed, not a later one that only has the letters.
    #[gpui::test]
    fn the_branch_named_as_typed_comes_first(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let git = ProjectGit {
                branches: vec![
                    branch("agentz/make-an-index", false, false),
                    branch("fix-main-menu", false, false),
                    branch("main", false, false),
                    branch("origin/make-an-index", true, false),
                    branch("origin/main", true, false),
                ],
                ..git()
            };
            BranchPicker::new(git, "main".into(), None, |_, _, _| {}, window, cx)
        });
        cx.simulate_input("main");
        let names: Vec<String> = rows(&picker, cx)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            [
                "main",
                "fix-main-menu",
                "agentz/make-an-index",
                "origin/main",
                "origin/make-an-index",
            ]
        );
    }

    /// A long list makes only the rows in view, and ↑ and ↓ bring the selected one there, round
    /// the ends and past the line before origin's too.
    #[gpui::test]
    fn a_long_list_makes_the_rows_in_view(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        cx.update(init);
        let branches = (0..40)
            .map(|index| branch(&format!("local-{index}"), false, false))
            .chain((0..40).map(|index| branch(&format!("origin/{index}"), true, false)))
            .collect();
        let git = ProjectGit { branches, ..git() };
        let (picker, cx) = cx.add_window_view(|window, cx| {
            BranchPicker::new(git, "local-0".into(), None, |_, _, _| {}, window, cx)
        });
        cx.run_until_parked();
        let in_view = |selector: &'static str, cx: &mut VisualTestContext| {
            cx.run_until_parked();
            let view = picker.read_with(cx, |picker, _| picker.scroll_handle.bounds());
            cx.debug_bounds(selector)
                .is_some_and(|row| row.top() >= view.top() && row.bottom() <= view.bottom())
        };
        assert!(in_view("branch-local-0", cx));
        assert!(cx.debug_bounds("branch-local-39").is_none());
        cx.simulate_keystrokes("up");
        assert!(in_view("branch-origin/39", cx));
        assert!(cx.debug_bounds("branch-local-0").is_none());
        cx.simulate_keystrokes("down");
        assert!(in_view("branch-local-0", cx));
        for _ in 0..40 {
            cx.simulate_keystrokes("down");
        }
        assert!(in_view("branch-origin/0", cx));
        assert!(in_view("branch-picker-remotes", cx));
    }

    /// Without an origin there's nothing to fetch, so Fetch isn't offered.
    #[gpui::test]
    fn fetch_is_offered_only_with_an_origin(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let fetch: FetchOrigin = Rc::new(|_: &mut App| Task::ready(Ok(git())));
        let (_, cx) = cx.add_window_view(|window, cx| {
            let git = ProjectGit {
                has_origin: false,
                ..git()
            };
            BranchPicker::new(git, "main".into(), Some(fetch), |_, _, _| {}, window, cx)
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("branch-picker-fetch").is_none());
        assert!(cx.debug_bounds("branch-main").is_some());
    }
}
