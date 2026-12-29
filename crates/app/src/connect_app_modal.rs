//! Connect an App: how Claude Code, Codex, claude.ai, ChatGPT or any other app that takes an
//! MCP server gets agentZ's tools, a tab for each. Everything happens in that app and on the
//! account's own page, which it opens; this only says how, with what to copy.

use gpui::{
    AnyElement, App, ClipboardItem, Context, DismissEvent, EventEmitter, FocusHandle, Focusable,
    KeyBinding, Subscription, Window,
};
use ui::{ToggleButtonSimple, Tooltip, prelude::*};

use crate::controls::wide_choice_switch;
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_heading, dialog_surface,
    footer_button, in_sheet,
};
use crate::user_account::UserAccountStore;

const KEY_CONTEXT: &str = "ConnectAppModal";
/// The longest tab's, so the tabs stay under the pointer going through them.
const LINES_HEIGHT: Pixels = px(276.);
const CHATGPT_PLUGINS: &str = "https://chatgpt.com/plugins";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("left", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("right", menu::SelectNext, Some(KEY_CONTEXT)),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConnectTab {
    ClaudeCode,
    Codex,
    ClaudeAi,
    ChatGpt,
    Other,
}

impl ConnectTab {
    const ALL: [Self; 5] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::ClaudeAi,
        Self::ChatGpt,
        Self::Other,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::ClaudeAi => "claude.ai",
            Self::ChatGpt => "ChatGPT",
            Self::Other => "Other",
        }
    }
}

/// A line of a tab: a numbered step, or a muted one after them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Step(String),
    /// A step whose first words open a page.
    LinkStep {
        words: &'static str,
        url: String,
        rest: &'static str,
    },
    /// Under the step before it.
    Copy(String),
    Note(String),
}

/// What a tab says, for the address apps are given.
pub(crate) fn lines(tab: ConnectTab, address: &str) -> Vec<Line> {
    const THE_PAGE: &str = "A page opens. Sign in, pick what it may do, then Allow.";
    let step = |text: &str| Line::Step(text.to_string());
    let note = |text: &str| Line::Note(text.to_string());
    match tab {
        ConnectTab::ClaudeCode => vec![
            step("Run these two in a terminal, on any computer."),
            Line::Copy(format!(
                "claude mcp add --scope user --transport http agentz {address}\n\
                 claude mcp login agentz"
            )),
            step(THE_PAGE),
            step("Start a new Claude Code session."),
            note(
                "Over SSH it prints a link instead. Open it here, then paste the address you land \
                 on back into that terminal.",
            ),
        ],
        ConnectTab::Codex => vec![
            step("Run this in a terminal, on any computer."),
            Line::Copy(format!("codex mcp add agentz --url {address}")),
            step(THE_PAGE),
            step("Start a new Codex session."),
            note(
                "Over SSH, press Ctrl+C once it's added and run\n\
                 codex mcp login agentz --no-browser",
            ),
        ],
        ConnectTab::ClaudeAi => {
            let filled_in: String = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("modal", "add-custom-connector")
                .append_pair("connectorName", "agentZ")
                .append_pair("connectorUrl", address)
                .finish();
            vec![
                Line::LinkStep {
                    words: "Open claude.ai",
                    url: format!("https://claude.ai/customize/connectors?{filled_in}"),
                    rest: "with agentZ filled in. Press Add, then Connect.",
                },
                step(THE_PAGE),
                note(
                    "Works on every Claude plan. Free allows one custom connector. In a team, an \
                     owner adds it.",
                ),
            ]
        }
        ConnectTab::ChatGpt => vec![
            step("Copy the address."),
            Line::Copy(address.to_string()),
            Line::LinkStep {
                words: "Open ChatGPT's plugins",
                url: CHATGPT_PLUGINS.to_string(),
                rest: "and press +, then Add custom MCP server. Paste the address and choose \
                       OAuth.",
            },
            step(
                "Create it, then install it. A page opens. Sign in, pick what it may do, then \
                 Allow.",
            ),
            step("In a new chat, type @ and pick agentZ."),
            note("Not every ChatGPT plan can add one."),
        ],
        ConnectTab::Other => vec![
            step("Give the app this address."),
            Line::Copy(address.to_string()),
            step(THE_PAGE),
            note(
                "Any app that takes an MCP server with sign-in (OAuth), on the web or on a \
                 computer.",
            ),
        ],
    }
}

pub struct ConnectAppModal {
    tab: ConnectTab,
    focus_handle: FocusHandle,
    _account: Option<Subscription>,
}

impl EventEmitter<DismissEvent> for ConnectAppModal {}

impl Focusable for ConnectAppModal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ConnectAppModal {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let account = UserAccountStore::try_global(cx).map(|account| {
            // Cloud Relay may have been turned on since they were last read.
            account.update(cx, |account, cx| account.refresh_connected_apps(cx));
            cx.observe(&account, |_, _, cx| cx.notify())
        });
        Self {
            tab: ConnectTab::ClaudeCode,
            focus_handle,
            _account: account,
        }
    }

    pub(crate) fn show(&mut self, tab: ConnectTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    fn step_tab(&mut self, by: usize, cx: &mut Context<Self>) {
        let count = ConnectTab::ALL.len();
        self.show(ConnectTab::ALL[(self.tab as usize + by) % count], cx);
    }

    /// Why no app can connect now, if none can.
    fn problem(&self, cx: &App) -> Option<SharedString> {
        let account = UserAccountStore::try_global(cx)?;
        let account = account.read(cx);
        if account.offers_no_apps() {
            return Some("Apps can't connect to your account yet.".into());
        }
        let Some(connected) = account.connected_apps() else {
            return Some(match account.connected_apps_error() {
                Some(error) => error.to_string().into(),
                None => "Loading…".into(),
            });
        };
        (connected.machines == 0).then(|| "Turn on Cloud Relay in Settings › Sharing first.".into())
    }

    fn render_line(&self, index: usize, line: Line, step: usize, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let numbered = |content: AnyElement| {
            h_flex()
                .items_start()
                .gap_2p5()
                .child(
                    div()
                        .flex_none()
                        .size(px(18.))
                        .mt(px(1.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(colors.element_background)
                        .child(
                            Label::new(step.to_string())
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                )
                .child(div().flex_1().min_w_0().child(content))
                .into_any_element()
        };
        // Under the words, past the number.
        let indented = |content: AnyElement| div().pl(px(28.)).child(content).into_any_element();
        match line {
            Line::Step(text) => numbered(Label::new(text).into_any_element()),
            Line::LinkStep { words, url, rest } => numbered(
                v_flex()
                    .items_start()
                    .child(
                        div()
                            .id(("connect-app-link", index))
                            .debug_selector(|| "connect-app-link".into())
                            .cursor_pointer()
                            .on_click(move |_, _, cx| cx.open_url(&url))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(Label::new(words).color(Color::Accent))
                                    .child(
                                        Icon::new(IconName::ArrowUpRight)
                                            .size(IconSize::XSmall)
                                            .color(Color::Accent),
                                    ),
                            ),
                    )
                    .child(Label::new(rest))
                    .into_any_element(),
            ),
            Line::Copy(text) => {
                let copied = text.clone();
                indented(
                    h_flex()
                        .items_start()
                        .gap_2()
                        .pl_3()
                        .pr_1p5()
                        .py_1p5()
                        .rounded_md()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.editor_background)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .py_0p5()
                                .children(text.lines().map(|line| {
                                    Label::new(line.to_string())
                                        .size(LabelSize::Small)
                                        .buffer_font(cx)
                                })),
                        )
                        .child(
                            div().debug_selector(|| "connect-app-copy".into()).child(
                                IconButton::new(("connect-app-copy", index), IconName::Copy)
                                    .icon_size(IconSize::Small)
                                    .tooltip(Tooltip::text("Copy"))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copied.clone(),
                                        ))
                                    }),
                            ),
                        )
                        .into_any_element(),
                )
            }
            Line::Note(text) => indented(
                Label::new(text)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
            ),
        }
    }
}

impl Render for ConnectAppModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sheet = in_sheet(window);
        let address = UserAccountStore::try_global(cx)
            .map(|account| account.read(cx).apps_address())
            .unwrap_or_default();
        let problem = self.problem(cx);
        let tabs = ConnectTab::ALL.map(|tab| {
            ToggleButtonSimple::new(
                tab.label(),
                cx.listener(move |this, _, _, cx| this.show(tab, cx)),
            )
        });
        let mut step = 0;
        let lines: Vec<AnyElement> = lines(self.tab, &address)
            .into_iter()
            .enumerate()
            .map(|(index, line)| {
                if matches!(line, Line::Step(_) | Line::LinkStep { .. }) {
                    step += 1;
                }
                self.render_line(index, line, step, cx)
            })
            .collect();
        dialog_surface(DialogFrame::Card, px(480.), window, cx)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .debug_selector(|| "connect-app-modal".into())
            .on_action(cx.listener(|_, _: &menu::Confirm, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| this.step_tab(1, cx)))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| {
                this.step_tab(ConnectTab::ALL.len() - 1, cx)
            }))
            .child(
                dialog_body(window)
                    .child(dialog_heading(
                        "Connect an app",
                        "It gets agentZ's tools on all your machines, as far as you allow.",
                        window,
                        cx,
                    ))
                    .map(|body| match problem {
                        Some(problem) => body.child(
                            div()
                                .debug_selector(|| "connect-app-problem".into())
                                .child(Label::new(problem)),
                        ),
                        None => body
                            .child(
                                div().debug_selector(|| "connect-app-tabs".into()).child(
                                    wide_choice_switch(
                                        "connect-app-tabs",
                                        tabs,
                                        self.tab as usize,
                                        sheet,
                                    )
                                    // Five names side by side, whole on a 360 px phone.
                                    .when(sheet, |tabs| {
                                        tabs.label_size(LabelSize::Custom(rems_from_px(11.5_f32)))
                                    }),
                                ),
                            )
                            .child(v_flex().gap_3().min_h(LINES_HEIGHT).children(lines)),
                    }),
            )
            .child(dialog_footer(
                None,
                vec![footer_button(
                    "connect-app-done",
                    "Done",
                    FooterRole::Primary,
                    false,
                    cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                    window,
                )],
                window,
                cx,
            ))
    }
}
