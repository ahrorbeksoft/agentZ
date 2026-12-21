//! Settings' search, as Zed's (`settings_ui.rs`, `update_matches`): every word of the query
//! must begin a word of a setting's title or description, or of its page's or group's name, and
//! the sections list and the page narrow to what matches.
//!
//! The pages build their rows and sections as without a search. While a page renders under
//! one, `render_row` marks its row with the query words it matched, `render_section` keeps the
//! rows that its own name and its page's title complete (or none, leaving the section out), and
//! the page keeps the sections that matched. The sections list knows which pages match by
//! rendering each once per query.

use gpui::{
    AnyElement, App, Bounds, Context, Display, Element, ElementId, Global, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Style, Window,
};
use ui::{Tooltip, prelude::*};

use super::{AgentsPage, Section, SettingsPage, mcp_servers, skills};

/// One bit for each of the query's words.
type WordSet = u64;
/// The words of a query that count, so they fit a [`WordSet`].
const MAX_QUERY_WORDS: usize = 64;

/// The query, while a page renders under a search.
pub(super) struct SearchScope {
    words: Vec<String>,
    /// The words the page's title matched.
    page: WordSet,
}

impl Global for SearchScope {}

impl SearchScope {
    fn new(query: &str, page_title: &str) -> Option<Self> {
        let words = query_words(query);
        if words.is_empty() {
            return None;
        }
        let mut scope = Self { words, page: 0 };
        scope.page = scope.matched(&[page_title]);
        Some(scope)
    }

    fn all(&self) -> WordSet {
        match self.words.len() {
            MAX_QUERY_WORDS => WordSet::MAX,
            count => (1 << count) - 1,
        }
    }

    /// The query words that begin a word of `texts`, as Zed's exact matches.
    fn matched(&self, texts: &[&str]) -> WordSet {
        let text_words: Vec<String> = texts.iter().flat_map(|text| text_words(text)).collect();
        self.words
            .iter()
            .enumerate()
            .filter(|(_, word)| {
                text_words
                    .iter()
                    .any(|text_word| text_word.starts_with(*word))
            })
            .fold(0, |set, (index, _)| set | (1 << index))
    }
}

fn query_words(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split_whitespace()
        .take(MAX_QUERY_WORDS)
        .map(str::to_string)
        .collect()
}

/// A text's words, as Zed's index splits them.
fn text_words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

enum Hit {
    /// A setting's row, with the query words its title and description matched.
    Row(WordSet),
    /// A section with rows to show.
    Section,
}

/// A row or section as the search left it, which its section or page keeps or leaves out. A
/// section left out has nothing to draw.
struct SearchHit {
    hit: Hit,
    element: Option<AnyElement>,
}

impl Element for SearchHit {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout_id = match &mut self.element {
            Some(element) => element.request_layout(window, cx),
            None => window.request_layout(
                Style {
                    display: Display::None,
                    ..Default::default()
                },
                None,
                cx,
            ),
        };
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(element) = &mut self.element {
            element.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(element) = &mut self.element {
            element.paint(window, cx);
        }
    }
}

/// A row the search finds by its title and description.
pub(super) fn searchable(
    title: &str,
    description: &str,
    element: AnyElement,
    cx: &App,
) -> AnyElement {
    match cx.try_global::<SearchScope>() {
        Some(scope) => SearchHit {
            hit: Hit::Row(scope.matched(&[title, description])),
            element: Some(element),
        }
        .into_any_element(),
        None => element,
    }
}

/// The rows of the section titled `title` that the search keeps, or `None` when it keeps none.
/// Its title or its page's matching every word keeps them all.
pub(super) fn section_rows(
    title: &str,
    mut rows: Vec<AnyElement>,
    cx: &App,
) -> Option<Vec<AnyElement>> {
    let Some(scope) = cx.try_global::<SearchScope>() else {
        return Some(rows);
    };
    let all = scope.all();
    let group = scope.page | scope.matched(&[title]);
    if group == all {
        return Some(rows);
    }
    rows.retain_mut(|row| {
        matches!(
            row.downcast_mut::<SearchHit>(),
            Some(SearchHit { hit: Hit::Row(matched), .. }) if *matched | group == all
        )
    });
    (!rows.is_empty()).then_some(rows)
}

/// A section the search kept (or left out, with `None`), which its page keeps.
pub(super) fn searched_section(section: Option<AnyElement>, cx: &App) -> AnyElement {
    match (cx.has_global::<SearchScope>(), section) {
        (false, Some(section)) => section,
        (_, element) => SearchHit {
            hit: Hit::Section,
            element,
        }
        .into_any_element(),
    }
}

/// A section inside `wrap`'s element, which the page keeps as the section, or leaves out with
/// it.
pub(super) fn wrap_section(
    mut section: AnyElement,
    wrap: impl FnOnce(AnyElement) -> AnyElement,
) -> AnyElement {
    match section.downcast_mut::<SearchHit>() {
        Some(SearchHit {
            hit: Hit::Section,
            element,
        }) => match element.take() {
            Some(inner) => SearchHit {
                hit: Hit::Section,
                element: Some(wrap(inner)),
            }
            .into_any_element(),
            None => section,
        },
        _ => wrap(section),
    }
}

/// A row inside `wrap`'s element (dimmed, say), which the search still finds as the row.
pub(super) fn wrap_row(
    mut row: AnyElement,
    wrap: impl FnOnce(AnyElement) -> AnyElement,
) -> AnyElement {
    match row.downcast_mut::<SearchHit>() {
        Some(SearchHit {
            hit: Hit::Row(matched),
            element,
        }) => match element.take() {
            Some(inner) => SearchHit {
                hit: Hit::Row(*matched),
                element: Some(wrap(inner)),
            }
            .into_any_element(),
            None => row,
        },
        _ => wrap(row),
    }
}

/// Whether the page keeps one of its elements: under a search whose words its title doesn't
/// all match, only the sections that matched.
pub(super) fn is_kept(element: &mut AnyElement, cx: &App) -> bool {
    let Some(scope) = cx.try_global::<SearchScope>() else {
        return true;
    };
    scope.page == scope.all()
        || matches!(
            element.downcast_mut::<SearchHit>(),
            Some(SearchHit {
                hit: Hit::Section,
                element: Some(_),
            })
        )
}

/// What the search box holds, and the pages that match it.
#[derive(Default)]
pub(super) struct SearchState {
    query: String,
    /// The pages that match, in the sections list's order; `None` until they're found again.
    pages: Option<Vec<Section>>,
}

impl SearchState {
    pub(super) fn is_on(&self) -> bool {
        !query_words(&self.query).is_empty()
    }

    /// Whether the sections list shows the page.
    pub(super) fn shows(&self, section: Section) -> bool {
        match &self.pages {
            Some(pages) if self.is_on() => pages.contains(&section),
            _ => true,
        }
    }

    /// The pages may match differently now, as a page's rows changed.
    pub(super) fn pages_changed(&mut self) {
        self.pages = None;
    }
}

impl SettingsPage {
    /// Puts the page under a search while it renders, as `render` takes it back.
    pub(super) fn begin_search_scope(&self, cx: &mut App) {
        if let Some(scope) =
            SearchScope::new(&self.search.query, &self.page_title(self.section, cx))
        {
            cx.set_global(scope);
        }
    }

    pub(super) fn end_search_scope(cx: &mut App) {
        if cx.has_global::<SearchScope>() {
            cx.remove_global::<SearchScope>();
        }
    }

    /// Follows the search box: a new query finds the pages that match and opens the one whose
    /// title matches best, or else the first, as Zed's `open_best_matching_nav_page`.
    pub(super) fn update_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).text().to_string();
        let is_new = query != self.search.query;
        if is_new {
            let was_on = self.search.is_on();
            self.search.query = query;
            self.search.pages = None;
            self.scroll_content_to_top();
            // Every page is searched from its top, not from one agent's or a form.
            if !was_on && self.search.is_on() {
                self.show_page_roots(window, cx);
            }
        }
        if !self.search.is_on() || self.search.pages.is_some() {
            return;
        }
        let shown = self.section;
        let pages: Vec<Section> = self
            .pages(cx)
            .into_iter()
            .map(|(_, section)| section)
            .filter(|section| {
                self.section = *section;
                self.page_matches(window, cx)
            })
            .collect();
        self.section = shown;
        if is_new {
            let words = query_words(&self.search.query);
            let titles = self.pages(cx);
            let best = pages
                .iter()
                .map(|section| {
                    let title = titles
                        .iter()
                        .find(|(_, listed)| listed == section)
                        .map(|(title, _)| title.to_lowercase())
                        .unwrap_or_default();
                    let count = words
                        .iter()
                        .filter(|word| {
                            title
                                .split_whitespace()
                                .any(|title_word| title_word.starts_with(word.as_str()))
                        })
                        .count();
                    (*section, count)
                })
                .fold(
                    None,
                    |best: Option<(Section, usize)>, (section, count)| match best {
                        Some((_, best_count)) if best_count >= count => best,
                        _ if count > 0 => Some((section, count)),
                        _ => best,
                    },
                )
                .map(|(section, _)| section)
                .or_else(|| pages.first().copied());
            if let Some(best) = best
                && best != self.section
            {
                self.select(best, window, cx);
            }
        }
        self.search.pages = Some(pages);
    }

    /// Whether the open page has anything the search keeps.
    fn page_matches(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (_, rows) = self.render_content(window, cx);
        !rows.is_empty()
    }

    /// Leaves an agent's page, a form or the registry for its page's top.
    fn show_page_roots(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.agents_page, AgentsPage::Installed) {
            self.show_agents_page(AgentsPage::Installed, window, cx);
        }
        self.skills_page = skills::SkillsPage::List;
        self.mcp_servers_page = mcp_servers::McpServersPage::List;
    }

    /// Zed's search field atop the sections list, with Clear while it holds a query.
    pub(super) fn render_search_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let has_query = !self.search_input.read(cx).text().is_empty();
        h_flex()
            .debug_selector(|| "settings-search".into())
            .w_full()
            .h(px(28.))
            .pl_2()
            .pr_0p5()
            .gap_1p5()
            .flex_none()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .child(
                Icon::new(IconName::MagnifyingGlass)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(div().flex_1().min_w_0().child(self.search_input.clone()))
            .when(has_query, |search| {
                search.child(
                    div()
                        .debug_selector(|| "settings-search-clear".into())
                        .child(
                            IconButton::new("settings-search-clear", IconName::Close)
                                .icon_color(Color::Muted)
                                .icon_size(IconSize::Small)
                                .tooltip(Tooltip::text("Clear"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.search_input
                                        .update(cx, |input, cx| input.set_text("", cx));
                                })),
                        ),
                )
            })
    }

    /// Zed's page for a search that matches nothing.
    pub(super) fn render_no_results(&self) -> AnyElement {
        v_flex()
            .debug_selector(|| "settings-no-results".into())
            .flex_1()
            .h_full()
            .items_center()
            .justify_center()
            .gap_1()
            .child(Label::new("No Results"))
            .child(
                Label::new(format!("No settings match \"{}\"", self.search.query))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .into_any_element()
    }

    pub(super) fn shows_no_results(&self) -> bool {
        self.search.is_on() && self.search.pages.as_ref().is_some_and(Vec::is_empty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_begin_a_word() {
        let scope = SearchScope::new("sound fin", "Notifications").expect("a query");
        assert_eq!(scope.all(), 0b11);
        assert_eq!(scope.matched(&["Sound when finished"]), 0b11);
        assert_eq!(scope.matched(&["Sounds", "Volume"]), 0b01);
        assert_eq!(scope.matched(&["Refinished"]), 0);
        assert_eq!(scope.page, 0);
        assert!(SearchScope::new("  ", "General").is_none());
        let scope = SearchScope::new("NOTIF", "Notifications").expect("a query");
        assert_eq!(scope.page, scope.all());
    }
}
