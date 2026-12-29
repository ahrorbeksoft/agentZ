//! Until when to snooze the thread, as a phone's sheet: the snooze menu's times
//! (`crate::snooze`), and Custom….

use gpui::{Context, px};
use ui::prelude::*;
use ui::rems_from_px;
use util::ResultExt as _;

use super::super::{AgentView, AgentViewEvent};
use super::{sheet_divider, sheet_row};
use crate::machines::ThreadKey;
use crate::snooze;

impl AgentView {
    pub(super) fn render_snooze_sheet(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (client, thread) = (&self.client, self.thread_id);
        let key = ThreadKey {
            machine: client.read(cx).machine(),
            thread,
        };
        let now = crate::clock::now();
        let resets_at = client
            .read(cx)
            .projects()
            .read(cx)
            .thread(thread)
            .and_then(|thread| snooze::limit_reset(thread, client.read(cx), now));
        let muted = cx.theme().colors().text_muted;
        let mut presets = snooze::offered_presets(now, cx);
        if let Some(resets_at) = resets_at {
            presets.insert(0, snooze::limit_reset_preset(resets_at, now));
        }
        let rows = presets.into_iter().map(|preset| {
            let (until, after) = (preset.until, preset.after);
            let id = preset.id;
            sheet_row(SharedString::from(id.clone()), cx)
                .debug_selector(move || format!("phone-snooze-{id}"))
                .min_h(px(48.))
                .text_size(rems_from_px(16_f32))
                .child(div().flex_1().min_w_0().child(preset.label))
                .child(div().flex_none().text_color(muted).child(preset.when))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_phone_sheet(cx);
                    snooze::snooze_thread(key, snooze::snoozed_until(until, after), cx).log_err();
                }))
        });
        v_flex().children(rows).child(sheet_divider(cx)).child(
            sheet_row("phone-snooze-custom", cx)
                .debug_selector(|| "phone-snooze-custom".into())
                .min_h(px(48.))
                .text_size(rems_from_px(16_f32))
                .child("Custom…")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_phone_sheet(cx);
                    cx.emit(AgentViewEvent::CustomSnooze(key));
                })),
        )
    }
}
