//! The picker's Machines group (`design/upstream-features` topic 3 A, t3code's
//! `SidebarEnvironmentFilter`): at its bottom while there's more than one machine or the filter
//! leaves one out, open while it does. All machines and a tick for each machine, This Mac
//! marked This machine; ticking keeps the picker open, as t3code's does.

use gpui::{AnyElement, Context};
use ui::{Checkbox, ListItem, ListItemSpacing, ToggleState, prelude::*};

use super::ProjectSwitcher;
use crate::machines::{MachineId, Machines};

impl ProjectSwitcher {
    pub(super) fn render_machine_filter(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let machines = self.machines.read(cx);
        let names = machines.machine_names(cx);
        let filter = Machines::thread_machine_filter(cx);
        let shown = names
            .iter()
            .filter(|(machine, _)| filter.shows(machine))
            .count();
        let shows_all = shown == names.len();
        if names.len() < 2 && shows_all {
            return None;
        }
        let all_state = if shows_all {
            ToggleState::Selected
        } else if shown == 0 {
            ToggleState::Unselected
        } else {
            ToggleState::Indeterminate
        };
        let expanded = self.machines_expanded;
        let header = ListItem::new("machine-filter-header")
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .start_slot(
                Icon::new(IconName::Server)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(Label::new("Machines"))
            .end_slot(
                Icon::new(if expanded {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .size(IconSize::XSmall)
                .color(Color::Muted),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.machines_expanded = !this.machines_expanded;
                cx.notify();
            }));
        let rows = expanded.then(|| {
            let all_machines: Vec<MachineId> = names.iter().map(|(machine, _)| *machine).collect();
            let all = ListItem::new("machine-filter-all")
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .start_slot(Checkbox::new("machine-filter-all-check", all_state))
                .child(
                    div()
                        .debug_selector(|| "machine-filter-all".into())
                        .child(Label::new("All machines")),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    let mut filter = Machines::thread_machine_filter(cx);
                    filter.set_all(!shows_all, &all_machines);
                    Machines::set_thread_machine_filter(filter, cx);
                    cx.notify();
                }));
            let each = names.into_iter().map(|(machine, name)| {
                let is_shown = filter.shows(&machine);
                let slug = machine.slug();
                ListItem::new(SharedString::from(format!("machine-filter-{slug}")))
                    .inset(true)
                    .spacing(ListItemSpacing::Sparse)
                    .start_slot(
                        h_flex()
                            .gap_2()
                            .child(Checkbox::new(
                                SharedString::from(format!("machine-filter-check-{slug}")),
                                is_shown.into(),
                            ))
                            .child(
                                Icon::new(machines.machine_icon(machine, cx))
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(move || {
                                let state = if is_shown { "shown" } else { "hidden" };
                                format!("machine-filter-{state}-{slug}")
                            })
                            .min_w_0()
                            .child(Label::new(name).truncate()),
                    )
                    .end_slot::<Label>((machine == MachineId::Local).then(|| {
                        Label::new("This machine")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                    }))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let mut filter = Machines::thread_machine_filter(cx);
                        filter.set_shown(&machine, !is_shown);
                        Machines::set_thread_machine_filter(filter, cx);
                        cx.notify();
                    }))
            });
            std::iter::once(all).chain(each).collect::<Vec<_>>()
        });
        Some(
            v_flex()
                .debug_selector(|| "machine-filter".into())
                .p_1()
                .border_t_1()
                .border_color(cx.theme().colors().border)
                .child(header)
                .children(rows.into_iter().flatten())
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::spaces::SpacesSnapshot;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::ProjectSwitcher;
    use crate::machines::{MachineId, Machines};
    use crate::server_client::ServerClient;

    fn hidden(cx: &mut VisualTestContext) -> Vec<MachineId> {
        cx.update(|_, cx| {
            let filter = Machines::thread_machine_filter(cx);
            [MachineId::Local, MachineId::Remote(1)]
                .into_iter()
                .filter(|machine| !filter.shows(machine))
                .collect()
        })
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }

    /// With two machines, Machines sits at the picker's bottom, closed while both show. Open,
    /// a tick hides a machine and keeps the picker open; All machines shows every one again,
    /// or hides them all. The picker opens with the group open while one is hidden.
    #[gpui::test]
    fn the_machines_group_ticks_whose_threads_show(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let clients = [
                (MachineId::Local, "This Mac"),
                (MachineId::Remote(1), "Devbox"),
            ]
            .map(|(machine, label)| {
                ServerClient::new_for_test(machine, label.into(), SpacesSnapshot::default(), cx)
            });
            crate::machines::init_for_test(clients.to_vec(), cx);
        });
        let (_, cx) =
            cx.add_window_view(|window, cx| ProjectSwitcher::new(|_, _, _| {}, window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("machine-filter").is_some());
        assert!(cx.debug_bounds("machine-filter-shown-local").is_none());

        click("machine-filter", cx);
        assert!(cx.debug_bounds("machine-filter-shown-local").is_some());
        click("machine-filter-shown-remote-1", cx);
        assert_eq!(hidden(cx), vec![MachineId::Remote(1)]);
        assert!(cx.debug_bounds("machine-filter-hidden-remote-1").is_some());

        // All machines, partly ticked, shows them all; ticked, hides them all.
        click("machine-filter-all", cx);
        assert_eq!(hidden(cx), Vec::new());
        click("machine-filter-all", cx);
        assert_eq!(hidden(cx), vec![MachineId::Local, MachineId::Remote(1)]);

        let (_, cx) =
            cx.add_window_view(|window, cx| ProjectSwitcher::new(|_, _, _| {}, window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("machine-filter-hidden-local").is_some());
    }

    /// With This Mac alone and nothing hidden, there's no group.
    #[gpui::test]
    fn one_machine_has_no_machines_group(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(
                MachineId::Local,
                "This Mac".into(),
                SpacesSnapshot::default(),
                cx,
            );
            crate::machines::init_for_test(vec![client], cx);
        });
        let (_, cx) =
            cx.add_window_view(|window, cx| ProjectSwitcher::new(|_, _, _| {}, window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("machine-filter").is_none());
    }
}
