//! The Usage sheet's header, the same on its Limits and Activity & Cost tabs (`design/usage-3`
//! topic 5 A and its comment): Settings' header bar with the breadcrumb "Usage › All
//! machines ⌄", the `Limits | Activity & Cost` switch and ×. Also t3code's breadcrumb menus
//! of ticks (`design/usage-stats` topics 15 A, 18 B), the filters they keep, which the app's
//! settings remember, and the ↻ both tabs draw.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use gpui::{AnyElement, App, FontWeight, KeyBinding, Window, actions};
use serde::{Deserialize, Serialize};
use ui::rems_from_px;
use ui::{ContextMenu, DropdownMenu, DropdownStyle, ToggleButtonSimple, Tooltip, prelude::*};

use crate::app_settings::AppSettingsStore;
use crate::controls::{choice_switch, wide_choice_switch};
use crate::machines::{MachineId, Machines};
use crate::responsive::is_phone;
use crate::server_client::MachineStatus;
use crate::settings_page::{
    SETTINGS_CORNER_RADIUS, render_crumb_separator, render_first_crumb, render_header_bar,
};

/// The sheets' key context, where Escape closes them.
pub(crate) const KEY_CONTEXT: &str = "UsageSheet";

actions!(
    sheet,
    [
        /// Closes the Usage or Stats sheet.
        CloseSheet,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseSheet, Some(KEY_CONTEXT))]);
    // To the buttons of a page with nothing to show yet.
    crate::form_fields::bind_keys(KEY_CONTEXT, cx);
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

    /// What's left out.
    pub(crate) fn hidden(&self) -> impl Iterator<Item = &T> {
        self.hidden.iter()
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

/// The machines both tabs show: the header's "All machines ⌄", one pick for both, so switching
/// tabs changes nothing in the header.
pub(crate) fn machine_filter(cx: &App) -> MachineFilter {
    AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .usage_filters
        .machines
        .clone()
}

pub(crate) fn set_machine_filter(machines: MachineFilter, cx: &mut App) {
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(|settings| settings.usage_filters.machines = machines, cx)
    });
}

/// An entry of a breadcrumb menu: what it ticks, its name and icon, and a state after it
/// ("Connecting…", "Can't be reached").
pub(crate) struct MenuItem<T> {
    pub(crate) item: T,
    pub(crate) name: SharedString,
    pub(crate) icon: Option<Icon>,
    pub(crate) state: Option<(SharedString, Color)>,
}

/// Every machine, This Mac first, with its state in `states`.
fn machine_items(
    states: &HashMap<MachineId, (SharedString, Color)>,
    cx: &App,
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
                icon: Some(Icon::new(machines.machine_mark(machine, cx)).color(Color::Muted)),
                state: states.get(&machine).cloned(),
            }
        })
        .collect()
}

/// Where a menu of ticks sits, which sets how its trigger looks.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum MenuPlace {
    /// A crumb of the header's breadcrumb, 14 medium as Settings' open page.
    Crumb,
    /// In a toolbar, framed at 12 as the switches beside it.
    Toolbar,
}

/// A breadcrumb menu of ticks (t3code's `UsageEnvironmentFilter` and `UsageProviderFilter`):
/// All, a line, then each item, staying open as they're ticked. `filter` reads what's kept
/// now, as the menu is rebuilt after each tick, and `on_change` keeps a new one.
pub(crate) fn render_filter_menu<T: Ord + Clone + 'static>(
    id: &'static str,
    place: MenuPlace,
    all: &'static str,
    noun: &'static str,
    items: Vec<MenuItem<T>>,
    filter: Rc<dyn Fn(&App) -> Filter<T>>,
    on_change: Rc<dyn Fn(Filter<T>, &mut App)>,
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
        menu
    });
    let (trigger, style) = match place {
        MenuPlace::Crumb => (
            Label::new(label).weight(FontWeight::MEDIUM),
            DropdownStyle::Ghost,
        ),
        MenuPlace::Toolbar => (
            Label::new(label).size(LabelSize::Small),
            DropdownStyle::Bordered,
        ),
    };
    div()
        .debug_selector(move || id.to_string())
        .flex_none()
        .child(
            DropdownMenu::new_with_element(id, trigger.into_any_element(), menu)
                .style(style)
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
/// On a phone, `fills`, across the whole header and tall enough for a finger.
pub(crate) fn render_usage_stats_tabs(
    is_stats: bool,
    fills: bool,
    on_limits: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_stats: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let tabs = [
        ToggleButtonSimple::new("Limits", on_limits),
        ToggleButtonSimple::new("Activity & cost", on_stats),
    ];
    let id = "usage-sheet-tabs";
    let picked = usize::from(is_stats);
    div()
        .debug_selector(|| "usage-sheet-tabs".into())
        .child(if fills {
            wide_choice_switch(id, tabs, picked, true)
        } else {
            choice_switch(id, tabs, picked)
        })
        .into_any_element()
}

/// The header, the same on both tabs: "Usage › All machines ⌄" (each machine's state in the
/// menu as `states` gives it), the switch with `is_stats`'s tab picked, and ×.
pub(crate) fn render_sheet_header(
    is_stats: bool,
    states: HashMap<MachineId, (SharedString, Color)>,
    on_limits: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_stats: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let machines = render_filter_menu(
        "usage-machines",
        MenuPlace::Crumb,
        "All machines",
        "machines",
        machine_items(&states, cx),
        Rc::new(machine_filter),
        Rc::new(set_machine_filter),
        window,
        cx,
    );
    if crate::responsive::has_phone_chrome(window) {
        return render_phone_header(
            machines,
            render_usage_stats_tabs(is_stats, true, on_limits, on_stats),
            on_close,
            cx,
        );
    }
    let close = div()
        .debug_selector(|| "close-usage".into())
        .child(
            IconButton::new("close-usage", IconName::Close)
                .icon_size(IconSize::Small)
                .tooltip(move |_, cx| Tooltip::for_action("Close Usage", &CloseSheet, cx))
                .on_click(on_close),
        )
        .into_any_element();
    // A phone has no room for the sheet's name beside the switch, whose tabs say it.
    let breadcrumb = if is_phone(window) {
        vec![machines]
    } else {
        vec![
            render_first_crumb("Usage"),
            render_crumb_separator(),
            machines,
        ]
    };
    render_header_bar(
        "usage",
        breadcrumb,
        vec![render_usage_stats_tabs(
            is_stats, false, on_limits, on_stats,
        )],
        close,
        cx,
    )
    // A child isn't clipped to the sheet's round corners, so its fill rounds its own, inside
    // the sheet's border.
    .rounded_t(SETTINGS_CORNER_RADIUS - px(1.))
    .bg(cx.theme().colors().panel_background)
    .into_any_element()
}

/// The phone's: Back, the sheet's name and the machines in one bar, as its other pages have,
/// and the switch under it, where both fit at every text size.
fn render_phone_header(
    machines: AnyElement,
    tabs: AnyElement,
    on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    v_flex()
        .debug_selector(|| "usage-header".into())
        .flex_none()
        .w_full()
        .bg(colors.panel_background)
        .border_b_1()
        .border_color(colors.border)
        .child(
            h_flex()
                .min_h(px(52.))
                .pl_2()
                .pr_4()
                .gap_1()
                .child(
                    div()
                        .id("close-usage")
                        .debug_selector(|| "close-usage".into())
                        .role(gpui::Role::Button)
                        .aria_label("Back")
                        .size(crate::responsive::TOUCH_TARGET_MIN)
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(on_close)
                        .child(
                            Icon::new(IconName::ChevronLeft)
                                .size(IconSize::Custom(rems_from_px(20_f32)))
                                .color(Color::Accent),
                        ),
                )
                .child(
                    div().flex_1().min_w_0().child(
                        Label::new("Usage")
                            .size(LabelSize::Custom(rems_from_px(16_f32)))
                            .weight(gpui::FontWeight::SEMIBOLD)
                            .truncate(),
                    ),
                )
                .child(div().flex_none().child(machines)),
        )
        .child(div().px_4().pb_2p5().child(tabs))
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
        MachineStatus::Reconnecting(_)
        | MachineStatus::Attention { .. }
        | MachineStatus::NeedsUpdate { .. } => Reach::Unreachable,
    }
}

/// A machine's state in a breadcrumb menu (topic 15 A): connecting, out of reach, or online
/// with a server older than the app.
pub(crate) fn machine_state(machine: MachineId, cx: &App) -> Option<(SharedString, Color)> {
    let needs_update = Machines::global(cx)
        .read(cx)
        .client(machine, cx)
        .is_some_and(|client| client.read(cx).needs_update());
    if needs_update {
        return Some(("Update required".into(), Color::Warning));
    }
    match machine_reach(machine, cx) {
        Reach::Connecting => Some(("Connecting…".into(), Color::Muted)),
        Reach::Unreachable => Some(("Can't be reached".into(), Color::Warning)),
        Reach::Online => None,
    }
}
