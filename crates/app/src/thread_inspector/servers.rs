//! t3code's Servers (`ThreadServersPanel.tsx`): the local servers the thread's agent and
//! terminals started that are listening, a row each, "localhost:3000" and the program, which
//! opens the page, with Stop. Hidden while none listen.

use agentz_protocol::Request;
use gpui::{AnyElement, Context, px};
use projects::LocalServer;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::ThreadInspector;
use crate::machines::MachineId;

impl ThreadInspector {
    /// The server rows and why a Stop failed, for the panel to put in its scrolling part.
    pub(crate) fn render_servers(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let servers = self.store.read(cx).local_servers(self.thread_id).to_vec();
        if servers.is_empty() {
            return None;
        }
        let is_local = self.machine(cx) == MachineId::Local;
        let rows: Vec<AnyElement> = servers
            .into_iter()
            .enumerate()
            .map(|(index, server)| self.render_server_row(index, server, is_local, cx))
            .collect();
        Some(
            v_flex()
                .children(rows)
                .children(self.server_error.clone().map(|error| {
                    div().px_2().pb_1().child(
                        Label::new(error)
                            .size(LabelSize::XSmall)
                            .color(Color::Error),
                    )
                }))
                .into_any_element(),
        )
    }

    fn render_server_row(
        &self,
        index: usize,
        server: LocalServer,
        is_local: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let url: SharedString = format!("http://localhost:{}", server.port).into();
        let address = format!("localhost:{}", server.port);
        let stopping = self.stopping_servers.contains(&server.pid);
        let pid = server.pid;
        h_flex()
            .id(("inspector-server", index))
            .debug_selector(move || format!("inspector-server-{index}"))
            .min_h(px(30.))
            .pl_2()
            .pr_0p5()
            .gap_2()
            .rounded_md()
            .when(is_local, |row| {
                let url = url.clone();
                row.cursor_pointer()
                    .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
                    .on_click(move |_, _, cx| cx.open_url(&url))
            })
            .tooltip(move |_, cx| {
                let title = if is_local {
                    "Open in Browser"
                } else {
                    // Its localhost is the other machine's.
                    "Runs on another machine"
                };
                Tooltip::with_meta(title, None, url.clone(), cx)
            })
            .child(
                Icon::new(IconName::Public)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .child(Label::new(address).truncate())
                    .children(server.process_name.map(|name| {
                        Label::new(name)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate()
                    })),
            )
            .child(
                div()
                    .debug_selector(move || format!("inspector-server-stop-{index}"))
                    .child(
                        IconButton::new(("inspector-server-stop", index), IconName::Stop)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .disabled(stopping)
                            .tooltip(Tooltip::text(if stopping {
                                "Stopping…"
                            } else {
                                "Stop Server"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.stop_server(pid, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn stop_server(&mut self, pid: u32, cx: &mut Context<Self>) {
        if !self.stopping_servers.insert(pid) {
            return;
        }
        self.server_error = None;
        let request = self
            .client
            .read(cx)
            .request(Request::StopLocalServer { pid });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.stopping_servers.remove(&pid);
                if let Err(error) = result {
                    this.server_error = Some(format!("Couldn't stop it: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }
}
