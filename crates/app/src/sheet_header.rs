//! What the Usage and Stats sheets' headers share (`design/usage-stats` topics 15 A, 18 B):
//! the view's name, then t3code's breadcrumb menus of ticks ("All machines ⌄"), and ↻ and ×
//! at the right; and the filters those menus keep, which the app's settings remember.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{AnyElement, App, KeyBinding, Window, actions};
use serde::{Deserialize, Serialize};
use ui::{
    ButtonLike, CommonAnimationExt as _, ContextMenu, DropdownMenu, DropdownStyle,
    ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple, Tooltip, prelude::*,
};

use crate::machines::{MachineId, Machines};
use crate::server_client::MachineStatus;

/// The sheets' key context, where Escape closes them.
pub(crate) const KEY_CONTEXT: &str = "UsageSheet";
/// The header's height (`design/app-redesign` topic 6 B: comfortable 56 px sheet header).
const HEADER_HEIGHT: Pixels = px(56.);

actions!(
    sheet,
    [
        /// Closes the Usage or Stats sheet.
        CloseSheet,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseSheet, Some(KEY_CONTEXT))]);
}

/// What a breadcrumb menu leaves out, so anything new (a machine added later) shows: t3code's
/// hidden providers. Nothing left out is "All".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Filter<T: Ord> {
    hidden: BTreeSet<T>,
}

impl<T: Ord> Default for Filter<T> {
    fn default() -> Self {
        Self {
            hidden: BTreeSet::new(),
        }
    }
}

impl<T: Ord + Clone> Filter<T> {
    pub(crate) fn shows(&self, item: &T) -> bool {
        !self.hidden.contains(item)
    }

    pub(crate) fn set_shown(&mut self, item: &T, shown: bool) {
        if shown {
            self.hidden.remove(item);
        } else {
            self.hidden.insert(item.clone());
        }
    }

    /// Whether every one of `items` shows, which ticks "All".
    pub(crate) fn shows_all<'a>(&self, items: impl IntoIterator<Item = &'a T>) -> bool
    where
        T: 'a,
    {
        items.into_iter().all(|item| self.shows(item))
    }

    /// "All", ticked: every item shows. Unticked: none of `items` does.
    pub(crate) fn set_all<'a>(&mut self, shown: bool, items: impl IntoIterator<Item = &'a T>)
    where
        T: 'a,
    {
        if shown {
            self.hidden.clear();
        } else {
            self.hidden.extend(items.into_iter().cloned());
        }
    }

    /// The menu's label, as t3code's: "All machines", the one shown, "2 machines" or "No
    /// machines".
    pub(crate) fn label(&self, items: &[(T, SharedString)], all: &str, noun: &str) -> SharedString {
        let shown: Vec<&SharedString> = items
            .iter()
            .filter(|(item, _)| self.shows(item))
            .map(|(_, name)| name)
            .collect();
        match shown.as_slice() {
            _ if shown.len() == items.len() => all.to_string().into(),
            [] => format!("No {noun}").into(),
            [one] => (*one).clone(),
            shown => format!("{} {noun}", shown.len()).into(),
        }
    }
}

/// The machines a view shows.
pub(crate) type MachineFilter = Filter<MachineId>;

/// An entry of a breadcrumb menu: what it ticks, its name and icon, and a state after it
/// ("Connecting…", "Can't be reached").
pub(crate) struct MenuItem<T> {
    pub(crate) item: T,
    pub(crate) name: SharedString,
    pub(crate) icon: Option<Icon>,
    pub(crate) state: Option<(SharedString, Color)>,
}

/// Every machine, This Mac first, with the state `state` gives it.
pub(crate) fn machine_items(
    cx: &App,
    state: impl Fn(MachineId, &App) -> Option<(SharedString, Color)>,
) -> Vec<MenuItem<MachineId>> {
    let machines = Machines::global(cx).read(cx);
    machines
        .clients()
        .iter()
        .map(|client| {
            let machine = client.read(cx).machine();
            MenuItem {
                item: machine,
                name: client.read(cx).label().clone(),
                icon: Some(Icon::new(machines.machine_icon(machine, cx)).color(Color::Muted)),
                state: state(machine, cx),
            }
        })
        .collect()
}

/// Rows a breadcrumb menu adds after its items, as it's rebuilt.
pub(crate) type MenuRows = Rc<dyn Fn(ContextMenu, &mut App) -> ContextMenu>;

/// A breadcrumb menu of ticks (t3code's `UsageEnvironmentFilter` and `UsageProviderFilter`):
/// All, a line, then each item, staying open as they're ticked. `filter` reads what's kept
/// now, as the menu is rebuilt after each tick, and `on_change` keeps a new one. `more` adds
/// rows after the items (Stats' External switches).
pub(crate) fn render_filter_menu<T: Ord + Clone + 'static>(
    id: &'static str,
    all: &'static str,
    noun: &'static str,
    items: Vec<MenuItem<T>>,
    filter: Rc<dyn Fn(&App) -> Filter<T>>,
    on_change: Rc<dyn Fn(Filter<T>, &mut App)>,
    more: Option<MenuRows>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let names: Vec<(T, SharedString)> = items
        .iter()
        .map(|item| (item.item.clone(), item.name.clone()))
        .collect();
    let label = filter(cx).label(&names, all, noun);
    let items = Rc::new(items);
    let menu = ContextMenu::build_persistent(window, cx, move |mut menu, _, cx| {
        menu = menu.keep_open_on_confirm(true);
        let kept = filter(cx);
        let keys: Vec<T> = items.iter().map(|item| item.item.clone()).collect();
        let shows_all = kept.shows_all(&keys);
        {
            let (on_change, keys, kept) = (on_change.clone(), keys.clone(), kept.clone());
            let selector = format!("{id}-all");
            menu = menu.custom_entry(
                move |_, _| render_tick_row(&selector, shows_all, None, all.into(), None),
                move |_, cx| {
                    let mut next = kept.clone();
                    next.set_all(!shows_all, &keys);
                    on_change(next, cx)
                },
            );
        }
        menu = menu.separator();
        for item in items.iter() {
            let shown = kept.shows(&item.item);
            let selector = format!("{id}-{}", names_index(&keys, &item.item));
            let (name, state) = (item.name.clone(), item.state.clone());
            let icon = item.icon.clone();
            let (on_change, target, kept) = (on_change.clone(), item.item.clone(), kept.clone());
            menu = menu.custom_entry(
                move |_, _| {
                    render_tick_row(&selector, shown, icon.clone(), name.clone(), state.clone())
                },
                move |_, cx| {
                    let mut next = kept.clone();
                    next.set_shown(&target, !shown);
                    on_change(next, cx)
                },
            );
        }
        match &more {
            Some(more) => more(menu, cx),
            None => menu,
        }
    });
    let trigger = Label::new(label).color(Color::Muted).into_any_element();
    div()
        .debug_selector(move || id.to_string())
        .child(
            DropdownMenu::new_with_element(id, trigger, menu)
                .style(DropdownStyle::Ghost)
                .trigger_icon(IconName::ChevronDown),
        )
        .into_any_element()
}

/// An item's place in its menu, which names its row in tests.
fn names_index<T: PartialEq>(keys: &[T], item: &T) -> usize {
    keys.iter().position(|key| key == item).unwrap_or_default()
}

fn render_tick_row(
    selector: &str,
    ticked: bool,
    icon: Option<Icon>,
    name: SharedString,
    state: Option<(SharedString, Color)>,
) -> AnyElement {
    let selector = selector.to_string();
    h_flex()
        .debug_selector(move || selector)
        .w_full()
        .min_w(px(180.))
        .gap_2()
        .child(
            div()
                .size(IconSize::Small.rems())
                .flex_none()
                .children(ticked.then(|| {
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Accent)
                })),
        )
        .children(icon.map(|icon| icon.size(IconSize::Small)))
        .child(Label::new(name))
        .child(div().flex_1().min_w(px(16.)))
        .children(state.map(|(state, color)| Label::new(state).size(LabelSize::Small).color(color)))
        .into_any_element()
}

/// `Limits | Activity & Cost` tab switch shared by the Usage and Stats sheets
/// (`design/app-redesign` topic 6 B).
pub(crate) fn render_usage_stats_tabs(
    is_stats: bool,
    on_limits: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_stats: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .debug_selector(|| "usage-sheet-tabs".into())
        .child(
            ToggleButtonGroup::single_row(
                "usage-sheet-tabs",
                [
                    ToggleButtonSimple::new("Limits", on_limits),
                    ToggleButtonSimple::new("Activity & Cost", on_stats),
                ],
            )
            .style(ToggleButtonGroupStyle::Outlined)
            .label_size(LabelSize::Small)
            .auto_width()
            .selected_index(usize::from(is_stats)),
        )
        .into_any_element()
}

/// The header: the view's name and its breadcrumb menus at the left, `controls` then ↻ and ×
/// at the right.
pub(crate) fn render_sheet_header(
    name: &'static str,
    crumbs: Vec<AnyElement>,
    controls: Vec<AnyElement>,
    refresh: Option<AnyElement>,
    on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let close_selector = format!("close-{}", name.to_lowercase());
    h_flex()
        .h(HEADER_HEIGHT)
        .flex_none()
        .pl(px(22.))
        .pr(px(14.))
        .gap_1p5()
        .bg(colors.panel_background)
        .border_b_1()
        .border_color(colors.border)
        .child(
            div().mr_1().child(
                Label::new(name)
                    .size(LabelSize::Large)
                    .weight(gpui::FontWeight::SEMIBOLD),
            ),
        )
        .children(crumbs.into_iter().flat_map(|crumb| {
            [
                Label::new("›").color(Color::Placeholder).into_any_element(),
                crumb,
            ]
        }))
        .child(div().flex_1())
        .child(h_flex().gap_2().children(controls))
        .children(refresh)
        .child(
            div().debug_selector(move || close_selector).child(
                IconButton::new(SharedString::from(format!("close-{name}")), IconName::Close)
                    .icon_size(IconSize::Small)
                    .tooltip(move |_, cx| {
                        Tooltip::for_action(format!("Close {name}"), &CloseSheet, cx)
                    })
                    .on_click(on_close),
            ),
        )
        .into_any_element()
}

/// t3code's Refresh: ↻, spinning while what it asked for comes in.
pub(crate) fn render_refresh_button(
    id: impl Into<SharedString>,
    tooltip: &'static str,
    refreshing: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let icon = Icon::new(IconName::RotateCw)
        .size(IconSize::Small)
        .color(Color::Muted);
    let id = id.into();
    div()
        .debug_selector({
            let id = id.clone();
            move || id.to_string()
        })
        .child(
            ButtonLike::new(id)
                .size(ButtonSize::Medium)
                .disabled(refreshing)
                .child(div().p_0p5().child(if refreshing {
                    icon.with_rotate_animation(2).into_any_element()
                } else {
                    icon.into_any_element()
                }))
                .tooltip(Tooltip::text(tooltip))
                .on_click(on_click),
        )
        .into_any_element()
}

/// How a machine's server is reached, for the menu and the status line.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Reach {
    /// Connected, with its accounts.
    Online,
    /// Connecting, or connected and still sending its state.
    Connecting,
    Unreachable,
}

pub(crate) fn machine_reach(machine: MachineId, cx: &App) -> Reach {
    let Some(client) = Machines::global(cx).read(cx).client(machine, cx) else {
        return Reach::Unreachable;
    };
    let client = client.read(cx);
    match client.status() {
        MachineStatus::Online if client.is_session_loaded() => Reach::Online,
        MachineStatus::Online | MachineStatus::Connecting => Reach::Connecting,
        MachineStatus::Reconnecting(_) | MachineStatus::Attention { .. } => Reach::Unreachable,
    }
}

/// A machine's state in a breadcrumb menu (topic 15 A): connecting, out of reach, or online
/// with a server older than the app.
pub(crate) fn machine_state(machine: MachineId, cx: &App) -> Option<(SharedString, Color)> {
    match machine_reach(machine, cx) {
        Reach::Connecting => Some(("Connecting…".into(), Color::Muted)),
        Reach::Unreachable => Some(("Can't be reached".into(), Color::Warning)),
        Reach::Online => Machines::global(cx)
            .read(cx)
            .client(machine, cx)
            .filter(|client| client.read(cx).is_outdated())
            .map(|_| ("Update required".into(), Color::Warning)),
    }
}

/// "proton", "This Mac and proton", "This Mac, devbox1 and proton".
pub(crate) fn join_names(names: &[SharedString]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!(
            "{} and {last}",
            rest.iter()
                .map(SharedString::as_ref)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}
