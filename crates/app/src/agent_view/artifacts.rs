//! The thread's artifacts: the pill and menu listing what it published, a published
//! artifact's card, and exporting one.

use std::time::{Duration, SystemTime};

use agentz_protocol::artifacts::{
    Artifact, ArtifactId, ArtifactKind, ArtifactReply, ArtifactRequest,
};
use agentz_protocol::thread::Entry;
use agentz_protocol::{Request, Response};
use gpui::{Anchor, AnyElement, App, ClickEvent, ClipboardItem, Context, Window};
use ui::{ButtonLike, ContextMenu, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::artifacts_list::{ShowInList, artifact_icon, render_design_state};
use crate::machines::{Machines, ThreadKey};
use crate::times::{format_ago, format_relative_time};
use crate::tool_calls;

use super::AgentView;
use super::format::one_line;
use super::work_groups::work_row_color;

impl AgentView {
    /// The artifacts this thread published, for its header's pill, newest first.
    fn thread_artifacts(&self, cx: &App) -> Vec<Artifact> {
        let key = ThreadKey {
            machine: self.store.read(cx).machine(),
            thread: self.thread_id,
        };
        Machines::global(cx).read(cx).artifacts_for_thread(&key, cx)
    }

    /// Claude Code's ⧉ pill, before the branch (`design/artifacts-2`, topic 3A): the artifact,
    /// opening it, or with several their count, opening a list of only this thread's, each
    /// with a design's state.
    pub(super) fn render_artifacts_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let artifacts = self.thread_artifacts(cx);
        let first = artifacts.first()?;
        let machine = self.store.read(cx).machine();
        let border = cx.theme().colors().border;
        let hover = cx.theme().colors().ghost_element_hover;
        let pill = |icon: IconName, label: SharedString, has_menu: bool| {
            h_flex()
                .id("thread-header-artifacts")
                .debug_selector(|| "thread-header-artifacts".into())
                .flex_none()
                .max_w(px(200.))
                .h(px(22.))
                .px_1p5()
                .gap_1()
                .rounded_sm()
                .border_1()
                .border_color(border)
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
                .child(
                    Label::new(label)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
                .when(has_menu, |pill| {
                    pill.child(
                        Icon::new(IconName::ChevronDown)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                })
        };
        if artifacts.len() == 1 {
            let link = Machines::global(cx)
                .read(cx)
                .artifact_link(machine, &first.id, None, cx);
            return Some(
                pill(artifact_icon(first.kind), first.title.clone().into(), false)
                    .tooltip(Tooltip::text("Open in the Browser"))
                    .when_some(link, |this, link| {
                        this.on_click(move |_, _, cx| cx.open_url(&link))
                    })
                    .into_any_element(),
            );
        }
        let trigger = pill(
            IconName::Layers,
            format!("{} artifacts", artifacts.len()).into(),
            true,
        );
        Some(
            PopoverMenu::new("thread-artifacts-menu")
                .trigger(ButtonLike::new("thread-artifacts-trigger").child(trigger))
                .anchor(Anchor::TopRight)
                .menu(move |window, cx| {
                    let machines = Machines::global(cx).read(cx);
                    let entries: Vec<(Artifact, Option<String>)> = artifacts
                        .iter()
                        .map(|artifact| {
                            (
                                artifact.clone(),
                                machines.artifact_link(machine, &artifact.id, None, cx),
                            )
                        })
                        .collect();
                    Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                        for (artifact, link) in entries {
                            menu = menu.custom_entry(
                                move |_, cx| render_thread_artifact_row(&artifact, cx),
                                move |_, cx| {
                                    if let Some(link) = &link {
                                        cx.open_url(link);
                                    }
                                },
                            );
                        }
                        menu
                    }))
                })
                .into_any_element(),
        )
    }

    /// A publish's row (`design/artifacts`, topics 1B and 2D): this thread's newest publish of
    /// a page is its card, opening it; an earlier one a line that opens the version it made.
    /// `None` once the artifact is deleted, for the plain row.
    pub(super) fn render_published_artifact(
        &self,
        index: usize,
        id: ArtifactId,
        version: u32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let machine = self.store.read(cx).machine();
        let machines = Machines::global(cx).read(cx);
        let artifact = machines
            .client(machine, cx)?
            .read(cx)
            .artifacts()
            .artifacts
            .iter()
            .find(|artifact| artifact.id == id)?
            .clone();
        let later = self
            .thread
            .read(cx)
            .entries()
            .get(index + 1..)
            .unwrap_or_default();
        let is_newest = !later.iter().any(|entry| match entry {
            Entry::ToolCall(later) => {
                // The titles first: the calls after it may have printed megabytes, and this
                // is asked on every frame the card is drawn.
                tool_calls::may_publish(later)
                    && later.text.iter().any(|text| text.contains(&id.0))
                    && tool_calls::published_artifact(later)
                        .is_some_and(|(later_id, _)| later_id == id)
            }
            _ => false,
        });
        // The latest version's link follows the page as it's published again.
        let link = machines.artifact_link(
            machine,
            &id,
            (version < artifact.latest()).then_some(version),
            cx,
        );
        let colors = cx.theme().colors();
        let hover = colors.ghost_element_hover;
        let open = {
            let link = link.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                if let Some(link) = &link {
                    cx.open_url(link);
                }
            }
        };
        if !is_newest {
            return Some(
                h_flex()
                    .id(("artifact-line", index))
                    .debug_selector(move || format!("artifact-line-{index}"))
                    .mx_5()
                    .min_h(px(24.))
                    .gap_1p5()
                    .px_0p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(open)
                    .child(
                        h_flex().w(px(24.)).flex_none().justify_center().child(
                            Icon::new(artifact_icon(artifact.kind))
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_1()
                            .text_size(rems_from_px(13_f32))
                            .text_color(work_row_color(cx))
                            .child(div().flex_none().child("Published an artifact:"))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(colors.text_muted)
                                    .child(one_line(&artifact.title)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(colors.text_placeholder)
                                    .child(format!("· v{version}")),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let published = artifact
            .version(version)
            .map(|version| published_ago(version.published_at))
            .unwrap_or_default();
        // "Design · 5 variants · v1 · published 2m ago" (`design/artifacts-2`, topic 18).
        let detail = match &artifact.design {
            Some(design) => format!(
                "{} · {} · v{version} · {published}",
                artifact.kind.label(),
                design.size()
            ),
            None => format!("{} · v{version} · {published}", artifact.kind.label()),
        };
        let menu = {
            let view = cx.entity().downgrade();
            let title = artifact.title.clone();
            let kind = artifact.kind;
            move |window: &mut Window, cx: &mut App| {
                let view = view.clone();
                let link = link.clone();
                let id = id.clone();
                let title = title.clone();
                ContextMenu::build(window, cx, move |menu, _, _| {
                    let export_id = id.clone();
                    let show_in_list = ShowInList {
                        machine,
                        id: id.clone(),
                    };
                    menu.when_some(link.clone(), |menu, link| {
                        menu.entry("Copy Link", None, move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()))
                        })
                    })
                    // A design's page has no Export: it's the picks that matter, which the
                    // agent reads.
                    .when(kind == ArtifactKind::Document, |menu| {
                        let view = view.clone();
                        let title = title.clone();
                        menu.entry("Export…", None, move |_, cx| {
                            view.update(cx, |view, cx| {
                                view.export_artifact(export_id.clone(), version, &title, kind, cx)
                            })
                            .log_err();
                        })
                    })
                    .entry("Show in List", None, move |window, cx| {
                        window.dispatch_action(Box::new(show_in_list.clone()), cx);
                    })
                })
            }
        };
        let tile_background = colors.element_background;
        let border = Self::tool_card_border_color(cx);
        Some(
            h_flex()
                .id(("artifact-card", index))
                .debug_selector(move || format!("artifact-card-{index}"))
                .mx_5()
                .my_1()
                .p_2()
                .gap_2p5()
                .max_w(px(520.))
                .rounded_md()
                .border_1()
                .border_color(border)
                .bg(colors.editor_background)
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .on_click(open.clone())
                .child(
                    h_flex()
                        .flex_none()
                        .size(px(36.))
                        .justify_center()
                        .rounded_md()
                        .bg(tile_background)
                        .child(
                            Icon::new(artifact_icon(artifact.kind))
                                .size(IconSize::Medium)
                                .color(Color::Muted),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(rems_from_px(13_f32))
                                .child(one_line(&artifact.title)),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(rems_from_px(12_f32))
                                .text_color(colors.text_muted)
                                .child(detail),
                        ),
                )
                .child(
                    Button::new(("artifact-card-open", index), "Open")
                        .style(ButtonStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .on_click(open),
                )
                .child(
                    PopoverMenu::new(("artifact-card-menu", index))
                        .trigger_with_tooltip(
                            IconButton::new(("artifact-card-more", index), IconName::Ellipsis)
                                .icon_size(IconSize::Small),
                            Tooltip::text("Artifact Options"),
                        )
                        .anchor(Anchor::TopRight)
                        .menu(move |window, cx| Some(menu(window, cx))),
                )
                .into_any_element(),
        )
    }

    /// The card's Export…: one version's file, saved where the user picks.
    pub(super) fn export_artifact(
        &mut self,
        id: ArtifactId,
        version: u32,
        title: &str,
        kind: ArtifactKind,
        cx: &mut Context<Self>,
    ) {
        let client = self.thread.read(cx).client().clone();
        let response = client
            .read(cx)
            .request(Request::Artifact(ArtifactRequest::Read {
                id,
                version: Some(version),
            }));
        let name: String = title
            .chars()
            .map(|character| {
                if character.is_alphanumeric() || " -_".contains(character) {
                    character
                } else {
                    '-'
                }
            })
            .collect();
        let name = format!("{}.{}", name.trim(), kind.extension());
        // A browser saves it as a download, where the browser keeps its downloads.
        #[cfg(target_family = "wasm")]
        {
            cx.spawn(async move |this, cx| {
                let exported = page_source(response.await).and_then(|source| {
                    crate::browser_files::download(&name, source.as_bytes(), "text/plain")
                });
                if let Err(error) = exported {
                    this.update(cx, |this, cx| this.export_failed(&error, cx))
                        .ok();
                }
            })
            .detach();
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let folder = dirs::home_dir().unwrap_or_default();
            let path = cx.prompt_for_new_path(&folder, Some(&name));
            cx.spawn(async move |this, cx| {
                let exported = match path.await {
                    Ok(Ok(Some(path))) => match page_source(response.await) {
                        Ok(source) => cx
                            .background_spawn(async move { std::fs::write(&path, source) })
                            .await
                            .map_err(anyhow::Error::from),
                        Err(error) => Err(error),
                    },
                    Ok(Err(error)) => Err(error),
                    // The user closed the dialog.
                    Ok(Ok(None)) | Err(_) => Ok(()),
                };
                if let Err(error) = exported {
                    this.update(cx, |this, cx| this.export_failed(&error, cx))
                        .ok();
                }
            })
            .detach();
        }
    }

    fn export_failed(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        self.attachment_failed(format!("Couldn't export the artifact: {error:#}"), cx);
    }

    /// A narrow header's ⋯ with the artifacts pill's artifacts, newest first, each opening.
    pub(super) fn render_artifacts_menu(&self, cx: &App) -> Option<AnyElement> {
        let machine = self.store.read(cx).machine();
        let machines = Machines::global(cx).read(cx);
        let artifacts: Vec<(Artifact, Option<String>)> = self
            .thread_artifacts(cx)
            .into_iter()
            .map(|artifact| {
                let link = machines.artifact_link(machine, &artifact.id, None, cx);
                (artifact, link)
            })
            .collect();
        if artifacts.is_empty() {
            return None;
        }
        let menu = PopoverMenu::new("thread-artifacts-menu")
            .menu(move |window, cx| {
                let artifacts = artifacts.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    menu = menu.header("Artifacts");
                    for (artifact, link) in artifacts {
                        let selector = format!("thread-options-artifact-{}", artifact.id.0);
                        menu = menu.custom_entry(
                            move |_, cx| {
                                let selector = selector.clone();
                                div()
                                    .debug_selector(move || selector)
                                    .child(render_thread_artifact_row(&artifact, cx))
                                    .into_any_element()
                            },
                            move |_, cx| {
                                if let Some(link) = &link {
                                    cx.open_url(link);
                                }
                            },
                        );
                    }
                    menu
                }))
            })
            .trigger_with_tooltip(
                IconButton::new("thread-artifacts-trigger", IconName::Ellipsis)
                    .icon_size(IconSize::Small),
                Tooltip::text("Artifacts"),
            )
            .anchor(gpui::Anchor::TopRight);
        Some(
            div()
                .debug_selector(|| "thread-artifacts-menu".into())
                .child(menu)
                .into_any_element(),
        )
    }
}

/// The source of the page an artifact's read answered with.
fn page_source(response: anyhow::Result<Response>) -> anyhow::Result<String> {
    match response? {
        Response::Artifact(ArtifactReply::Page { source, .. }) => Ok(source),
        response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
    }
}

/// One of the thread's artifacts in its pill's list: its kind, title, and a design's state or
/// when it was published.
fn render_thread_artifact_row(artifact: &Artifact, cx: &App) -> AnyElement {
    let end = match &artifact.design {
        Some(design) => render_design_state(design, cx),
        None => Label::new(format_relative_time(
            SystemTime::UNIX_EPOCH + Duration::from_millis(artifact.published_at()),
            crate::clock::now(),
        ))
        .size(LabelSize::Small)
        .color(Color::Muted)
        .into_any_element(),
    };
    h_flex()
        .w(px(280.))
        .gap_2()
        .child(
            Icon::new(artifact_icon(artifact.kind))
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(one_line(&artifact.title)).truncate()),
        )
        .child(end)
        .into_any_element()
}

/// "published 2m ago", from milliseconds since the epoch.
fn published_ago(published_at: u64) -> String {
    let time = SystemTime::UNIX_EPOCH + Duration::from_millis(published_at);
    format!("published {}", format_ago(time, crate::clock::now()))
}
