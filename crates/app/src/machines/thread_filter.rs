//! The machines whose threads the sidebar lists (`design/upstream-features` topic 3 A, t3code's
//! environment filter, 16397d2fb and 31a06fa58): picked under the project picker's Machines and
//! kept in the app's settings beside the picked project. It keeps what's left out, so a
//! machine added later shows.

use gpui::App;
use ui::SharedString;

use super::{MachineId, Machines};
use crate::app_settings::AppSettingsStore;
use crate::sheet_header::MachineFilter;

impl Machines {
    pub(crate) fn thread_machine_filter(cx: &App) -> MachineFilter {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .thread_machines
            .clone()
    }

    pub(crate) fn set_thread_machine_filter(filter: MachineFilter, cx: &mut App) {
        AppSettingsStore::global(cx).update(cx, |settings, cx| {
            settings.update(|settings| settings.thread_machines = filter, cx)
        });
    }

    /// Every machine with its name, This Mac first.
    pub fn machine_names(&self, cx: &App) -> Vec<(MachineId, SharedString)> {
        self.clients
            .iter()
            .map(|client| {
                let client = client.read(cx);
                (client.machine(), client.label().clone())
            })
            .collect()
    }

    /// Whether the filter leaves out any machine there is now: one removed since doesn't count.
    pub fn hides_machines(&self, cx: &App) -> bool {
        let filter = Self::thread_machine_filter(cx);
        !filter.shows_all(self.machine_names(cx).iter().map(|(machine, _)| machine))
    }

    /// What the filter shows, as t3code names it: "All machines", the one shown, "2 machines"
    /// or "No machines".
    pub fn machine_filter_label(&self, cx: &App) -> SharedString {
        Self::thread_machine_filter(cx).label(&self.machine_names(cx), "All machines", "machines")
    }

    /// Shows every machine's threads again, as the empty list's Show All Machines does.
    pub fn show_all_machines(cx: &mut App) {
        Self::set_thread_machine_filter(MachineFilter::default(), cx);
    }
}
