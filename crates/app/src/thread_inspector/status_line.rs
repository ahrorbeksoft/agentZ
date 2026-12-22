//! The checkout's rows as Workspace mode's status line has them (`design/small-and-wide`,
//! topic 18 A): each does what its row in the panel does.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, MouseDownEvent, Pixels, canvas, deferred, px};
use ui::{Tooltip, prelude::*};

use super::{InspectorMenu, ThreadInspector, ThreadInspectorEvent};
use crate::agent_view::diff_stat;
use crate::machines::Machines;

/// How far over the line a menu opens.
const MENU_GAP: Pixels = px(8.);

/// Where the branch was last drawn: a press there closes its menu by toggling it.
pub(super) type BranchBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

/// Something in the status line: an icon and a word or two, muted, brighter under the
/// pointer when a click does something.
pub(crate) fn status_item(id: &'static str) -> gpui::Stateful<Div> {
    h_flex()
        .id(id)
        .debug_selector(move || id.into())
        .relative()
        .min_w_0()
        .h(px(20.))
        .px_1p5()
        .gap_1p5()
        .rounded_sm()
}

pub(crate) fn status_icon(icon: IconName) -> Icon {
    Icon::new(icon).size(IconSize::Small).color(Color::Muted)
}

pub(crate) fn status_label(text: impl Into<SharedString>) -> Label {
    Label::new(text)
        .size(LabelSize::Small)
        .color(Color::Muted)
        .truncate()
}

impl ThreadInspector {
    /// The machine, which reveals the thread's folder where the panel's row does.
    pub(crate) fn render_status_machine(&self, cx: &mut Context<Self>) -> AnyElement {
        let machine = self.machine(cx);
        let machines = Machines::global(cx).read(cx);
        let folder = self
            .store
            .read(cx)
            .thread_folder(self.thread_id)
            .filter(|_| !self.is_chat(cx));
        let can_reveal = folder.is_some() && crate::machine_files::can_reveal(machine, cx);
        let hover = cx.theme().colors().ghost_element_hover;
        status_item("status-machine")
            .child(status_icon(machines.machine_icon(machine, cx)))
            .child(status_label(machines.label(machine, cx)))
            .when_some(folder, |item, folder| {
                let path: SharedString = folder.display().to_string().into();
                item.tooltip(move |_, cx| {
                    if can_reveal {
                        Tooltip::with_meta(
                            ui::utils::reveal_in_file_manager_label(false),
                            None,
                            path.clone(),
                            cx,
                        )
                    } else {
                        Tooltip::simple(path.clone(), cx)
                    }
                })
                .when(can_reveal, |item| {
                    item.cursor_pointer()
                        .hover(move |item| item.bg(hover))
                        .on_click(move |_, _, cx| {
                            crate::machine_files::reveal(machine, &folder, cx)
                        })
                })
            })
            .into_any_element()
    }

    /// The branch, whose menu switches or makes one, over the line unless the panel shows it.
    pub(crate) fn render_status_branch(
        &self,
        is_panel_shown: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_chat(cx) {
            return None;
        }
        let (branch, icon) = self.branch(cx)?;
        let is_open = self.open_menu == Some(InspectorMenu::Branches);
        let colors = cx.theme().colors();
        let hover = colors.ghost_element_hover;
        let border = colors.border;
        let mut background = colors.elevated_surface_background;
        background.a = 1.;
        let drawn = self.status_branch_bounds.clone();
        let menu = (is_open && !is_panel_shown).then(|| {
            let trigger = self.status_branch_bounds.clone();
            deferred(
                div()
                    .debug_selector(|| "status-branch-menu".into())
                    .absolute()
                    .bottom(px(20.) + MENU_GAP)
                    .left_0()
                    .w(rems_from_px(280_f32))
                    .pt_1()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(background)
                    .shadow_md()
                    .occlude()
                    .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let on_trigger = trigger
                            .get()
                            .is_some_and(|bounds| bounds.contains(&event.position));
                        if !on_trigger {
                            this.open_menu = None;
                            cx.notify();
                        }
                    }))
                    .child(self.render_branch_menu(cx))
                    .children(self.render_outcome(InspectorMenu::Branches)),
            )
            .with_priority(1)
        });
        Some(
            div()
                .relative()
                .min_w_0()
                .child(
                    status_item("status-branch")
                        .cursor_pointer()
                        .hover(move |item| item.bg(hover))
                        .when(is_open, |item| item.bg(hover))
                        .child(
                            canvas(move |bounds, _, _| drawn.set(Some(bounds)), |_, _, _, _| {})
                                .absolute()
                                .size_full(),
                        )
                        .child(status_icon(icon))
                        .child(status_label(branch))
                        .when(!is_open, |item| {
                            item.tooltip(Tooltip::text("Switch Branch"))
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_menu(InspectorMenu::Branches, window, cx)
                        })),
                )
                .children(menu)
                .into_any_element(),
        )
    }

    /// The changes against the base, which open. None are claimed until they're read, nor for
    /// a thread that has done nothing yet.
    pub(crate) fn render_status_changes(
        &self,
        has_turns: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_chat(cx) || self.is_quiet_until_work(has_turns) {
            return None;
        }
        let changes = self.base_changes.as_ref()?;
        let base = changes.base_ref.as_deref().unwrap_or("base");
        let tooltip = format!("Show Changes vs {base}");
        let hover = cx.theme().colors().ghost_element_hover;
        Some(
            status_item("status-changes")
                .flex_none()
                .cursor_pointer()
                .hover(move |item| item.bg(hover))
                .child(status_icon(IconName::FileDiff))
                .child(diff_stat(changes.additions, changes.deletions))
                .tooltip(Tooltip::text(tooltip))
                .on_click(
                    cx.listener(|_, _, _, cx| {
                        cx.emit(ThreadInspectorEvent::OpenChangesAgainstBase)
                    }),
                )
                .into_any_element(),
        )
    }
}
