//! The list Import from Agents and Add from GitHub share: the skills found, grouped by where
//! they sit, each with a box. Every new one starts checked, one of a name at a time, and what
//! agentZ already has is greyed out. Each dialog keeps its own request, status and errors.

use collections::{BTreeMap, HashSet};
use gpui::{AnyElement, Context, ScrollHandle, Window};
use ui::{Checkbox, ToggleState, WithScrollbar as _, prelude::*};

use super::super::account_tag;

/// Past this the skills scroll.
const LIST_MAX_HEIGHT: Pixels = px(330.);
/// Kept free at the rows' right, where the scrollbar draws over the list.
const SCROLLBAR_SPACE: Pixels = px(14.);

/// A skill the dialog offers.
pub(super) struct ChecklistItem {
    pub name: String,
    pub description: String,
    /// What it is, where it isn't a plain skill.
    pub tag: Option<&'static str>,
    /// Where it sits, at the row's end.
    pub path: Option<String>,
    /// agentZ has a skill of this name, so it can't be picked.
    pub already_added: bool,
}

pub(super) struct Checklist {
    /// What tests' selectors start with: "import" or "github".
    prefix: &'static str,
    items: Vec<ChecklistItem>,
    /// Each heading, and the indices in `items` of the skills under it.
    groups: Vec<(String, Vec<usize>)>,
    checked: HashSet<usize>,
    scroll_handle: ScrollHandle,
}

impl Checklist {
    /// Two folders can hold a skill of the same name, and both would land on the same
    /// `skills/<name>`: only the first starts checked.
    pub fn new(
        prefix: &'static str,
        items: Vec<ChecklistItem>,
        groups: Vec<(String, Vec<usize>)>,
    ) -> Self {
        let mut names = HashSet::default();
        let checked = items
            .iter()
            .enumerate()
            .filter(move |(_, item)| !item.already_added && names.insert(item.name.as_str()))
            .map(|(index, _)| index)
            .collect();
        Self {
            prefix,
            items,
            groups,
            checked,
            scroll_handle: ScrollHandle::new(),
        }
    }

    /// Checking a skill unchecks others of its name, as only one can come in.
    pub fn toggle(&mut self, index: usize) {
        if self.checked.remove(&index) {
            return;
        }
        let Some(item) = self.items.get(index) else {
            return;
        };
        let items = &self.items;
        self.checked
            .retain(|checked| items[*checked].name != item.name);
        self.checked.insert(index);
    }

    /// The skill `name` is agentZ's now: every one of that name is greyed out, and none goes
    /// again on another try.
    pub fn mark_added(&mut self, name: &str) {
        for item in &mut self.items {
            if item.name == name {
                item.already_added = true;
            }
        }
        let items = &self.items;
        self.checked.retain(|index| items[*index].name != name);
    }

    /// The checked skills' indices, in the order they were given.
    pub fn checked(&self) -> Vec<usize> {
        let mut checked: Vec<usize> = self.checked.iter().copied().collect();
        checked.sort_unstable();
        checked
    }

    pub fn checked_count(&self) -> usize {
        self.checked.len()
    }

    /// The list in `Dialog`, whose `on_toggle` hears of a click on a box; `disabled` while
    /// what's checked is on its way.
    pub fn render<Dialog: 'static>(
        &self,
        disabled: bool,
        on_toggle: fn(&mut Dialog, usize, &mut Context<Dialog>),
        window: &mut Window,
        cx: &mut Context<Dialog>,
    ) -> AnyElement {
        let prefix = self.prefix;
        let mut rows = v_flex()
            .id("skills-list")
            .debug_selector(move || format!("{prefix}-skills-list"))
            .max_h(LIST_MAX_HEIGHT)
            .pr(SCROLLBAR_SPACE)
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle);
        for (label, indices) in &self.groups {
            rows = rows.child(
                div()
                    .debug_selector(|| format!("{prefix}-skills-group-{label}"))
                    .pt_2()
                    .pb_px()
                    .child(
                        Label::new(label.clone())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    ),
            );
            for index in indices {
                rows = rows.child(self.render_row(*index, disabled, on_toggle, cx));
            }
        }
        // The scrollbar's on a wrapper that doesn't scroll, or it would leave with the rows.
        div()
            .id("skills-list-scroll")
            .child(rows)
            .vertical_scrollbar_for(&self.scroll_handle, window, cx)
            .into_any_element()
    }

    fn render_row<Dialog: 'static>(
        &self,
        index: usize,
        disabled: bool,
        on_toggle: fn(&mut Dialog, usize, &mut Context<Dialog>),
        cx: &mut Context<Dialog>,
    ) -> AnyElement {
        let prefix = self.prefix;
        let item = &self.items[index];
        let state = if self.checked.contains(&index) {
            ToggleState::Selected
        } else {
            ToggleState::Unselected
        };
        h_flex()
            .debug_selector(|| format!("{prefix}-skill-{}", item.name))
            .gap_2()
            .py(px(6.))
            .items_center()
            .when(item.already_added, |row| row.opacity(0.5))
            .child(
                div()
                    .debug_selector(|| format!("{prefix}-skill-check-{index}"))
                    .child(
                        Checkbox::new(("skill", index), state)
                            .disabled(item.already_added || disabled)
                            .on_click(
                                cx.listener(move |dialog, _, _, cx| on_toggle(dialog, index, cx)),
                            ),
                    ),
            )
            .child(Label::new(item.name.clone()).size(LabelSize::Small))
            .children(item.tag.map(|tag| account_tag(tag, Color::Muted, cx)))
            .when(item.already_added, |row| {
                row.child(account_tag("Already in agentZ", Color::Muted, cx))
            })
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(item.description.clone())
                        .size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .children(
                item.path
                    .clone()
                    .map(|path| Label::new(path).size(LabelSize::XSmall).color(Color::Muted)),
            )
            .into_any_element()
    }
}

/// `items`' indices grouped by their key, in the keys' order.
pub(super) fn group_by<T, Key: Ord>(
    items: &[T],
    key: impl Fn(&T) -> Key,
) -> Vec<(Key, Vec<usize>)> {
    let mut groups: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        groups.entry(key(item)).or_default().push(index);
    }
    groups.into_iter().collect()
}

/// The dialog's main button: "Add Skills" with none checked, "Add 1 Skill", "Add 3 Skills".
pub(super) fn button_label(verb: &str, count: usize) -> String {
    match count {
        0 => format!("{verb} Skills"),
        1 => format!("{verb} 1 Skill"),
        count => format!("{verb} {count} Skills"),
    }
}
