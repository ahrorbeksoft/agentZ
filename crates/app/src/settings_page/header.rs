//! The bar over each page (`design/settings-3` topic 3 A; t3code's `_chat.settings.tsx` and
//! `SettingsBreadcrumb`): 48 px with a line under it, holding the breadcrumb "Settings ›
//! General", the page's actions at the right (a machine picker, Add Agent…) and ×. It stays
//! put while the page scrolls. A sub-page adds its crumb (Settings › Agents › Claude Agent),
//! and each crumb before the open page's is a link back to it. The Usage sheet's header is
//! this bar too (`design/usage-3` topic 5 A), drawn by [`render_header_bar`].

use std::rc::Rc;

use gpui::{AnyElement, App, Context, FontWeight, Window};
use ui::{Tooltip, prelude::*};

use super::{CloseSettings, SettingsPage, SettingsPageEvent};

/// The bar's height, t3code's `h-12`, which the nav's search band matches so their lines meet.
pub(crate) const HEADER_HEIGHT: Pixels = px(48.);

/// The breadcrumb's first crumb, the sheet's name, muted as t3code's.
pub(crate) fn render_first_crumb(name: &'static str) -> AnyElement {
    Label::new(name)
        .weight(FontWeight::MEDIUM)
        .color(Color::Muted)
        .into_any_element()
}

/// What goes between two crumbs.
pub(crate) fn render_crumb_separator() -> AnyElement {
    Icon::new(IconName::ChevronRight)
        .size(IconSize::XSmall)
        .color(Color::Placeholder)
        .into_any_element()
}

/// The bar: 48 px, 20 px in, with a line under it; the breadcrumb at the left, then the
/// actions and × at the right. `name` names it and its breadcrumb in tests
/// (`settings-header`, `settings-breadcrumb`).
pub(crate) fn render_header_bar(
    name: &'static str,
    breadcrumb: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    close: AnyElement,
    cx: &App,
) -> Div {
    h_flex()
        .debug_selector(move || format!("{name}-header"))
        .h(HEADER_HEIGHT)
        .flex_none()
        .pl_5()
        .pr_2()
        .gap_3()
        .border_b_1()
        .border_color(cx.theme().colors().border)
        .child(
            h_flex()
                .debug_selector(move || format!("{name}-breadcrumb"))
                .flex_1()
                .min_w_0()
                .gap_2()
                .children(breadcrumb),
        )
        .child(h_flex().flex_none().gap_1().children(actions).child(close))
}

pub(super) type CrumbClick = Rc<dyn Fn(&mut SettingsPage, &mut Window, &mut Context<SettingsPage>)>;

/// A page in the breadcrumb, and how to go back to it once a sub-page is open.
pub(super) struct Crumb {
    pub(super) label: SharedString,
    pub(super) link: Option<(SharedString, CrumbClick)>,
}

/// What the open page puts in the bar: its crumbs after "Settings", and its actions.
#[derive(Default)]
pub(super) struct PageHeader {
    pub(super) crumbs: Vec<Crumb>,
    pub(super) actions: Vec<AnyElement>,
}

impl PageHeader {
    pub(super) fn new(title: impl Into<SharedString>) -> Self {
        Self {
            crumbs: vec![Crumb {
                label: title.into(),
                link: None,
            }],
            actions: Vec::new(),
        }
    }

    /// A sub-page of the page so far, whose crumb (`id`) goes back to it.
    pub(super) fn sub_page(
        mut self,
        title: impl Into<SharedString>,
        id: impl Into<SharedString>,
        back: impl Fn(&mut SettingsPage, &mut Window, &mut Context<SettingsPage>) + 'static,
    ) -> Self {
        if let Some(parent) = self.crumbs.last_mut() {
            parent.link = Some((id.into(), Rc::new(back)));
        }
        self.crumbs.push(Crumb {
            label: title.into(),
            link: None,
        });
        self
    }

    pub(super) fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    pub(super) fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> Self {
        self.actions.extend(actions);
        self
    }
}

impl SettingsPage {
    pub(super) fn render_header(
        &self,
        header: PageHeader,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let is_phone = crate::responsive::is_phone(window);
        let count = header.crumbs.len();
        let mut breadcrumb: Vec<AnyElement> = if is_phone {
            vec![
                h_flex()
                    .id("mobile-settings-back")
                    .debug_selector(|| "mobile-settings-back".into())
                    .min_h(crate::responsive::TOUCH_TARGET_MIN)
                    .pr_2()
                    .gap_1()
                    .items_center()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.mobile_detail_open = false;
                        cx.notify();
                    }))
                    .child(
                        Icon::new(IconName::ChevronLeft)
                            .size(IconSize::Small)
                            .color(Color::Accent),
                    )
                    .child(Label::new("Settings").color(Color::Accent))
                    .into_any_element(),
            ]
        } else {
            vec![render_first_crumb("Settings")]
        };
        for (index, crumb) in header.crumbs.into_iter().enumerate() {
            breadcrumb.push(render_crumb_separator());
            let is_open = index + 1 == count;
            let element = match crumb.link {
                Some((id, back)) => {
                    let full_text = colors.text;
                    div()
                        .id(id.clone())
                        .debug_selector(move || id.to_string())
                        .flex_none()
                        .cursor_pointer()
                        .text_ui(cx)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.text_muted)
                        .hover(move |style| style.text_color(full_text))
                        .on_click(cx.listener(move |this, _, window, cx| back(this, window, cx)))
                        .child(crumb.label)
                        .into_any_element()
                }
                None => Label::new(crumb.label)
                    .weight(FontWeight::MEDIUM)
                    .color(if is_open {
                        Color::Default
                    } else {
                        Color::Muted
                    })
                    .truncate()
                    .into_any_element(),
            };
            breadcrumb.push(element);
        }
        let close = div()
            .debug_selector(|| "close-settings".into())
            .child(
                IconButton::new("close-settings", IconName::Close)
                    .icon_size(IconSize::Small)
                    .tooltip(|_, cx| Tooltip::for_action("Close Settings", &CloseSettings, cx))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsPageEvent::Close))),
            )
            .into_any_element();
        render_header_bar("settings", breadcrumb, header.actions, close, cx).into_any_element()
    }
}
