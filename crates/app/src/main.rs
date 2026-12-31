// In a browser the page starts the app (`start`), not a `main`.
#![cfg_attr(target_family = "wasm", no_main)]
// A release on Windows is a window, with no console beside it (as Zed's is).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod add_project_modal;
mod agent_icons;
mod agent_login;
mod agent_view;
mod animated_height;
mod answer_line;
mod app_settings;
mod artifacts_list;
mod attachment_image;
mod back_line;
mod background_tasks;
mod boot_service;
mod branch_picker;
#[cfg(any(target_family = "wasm", test))]
mod browser_data;
#[cfg(target_family = "wasm")]
mod browser_files;
mod clock;
mod clone_project;
mod command_args;
mod command_palette;
mod confirm_dialog;
mod connect_app_modal;
mod controls;
mod diagnostics;
mod dialog_layout;
mod dictation;
mod diff_panel;
mod discovery;
mod edge_swipe;
mod elicitation_card;
mod file_explorer;
mod file_urls;
mod file_viewer;
mod find_bar;
mod fixed_rows;
mod followed_tab;
mod form_fields;
mod go_to_picker;
mod image_assets;
mod image_markup;
#[cfg(not(target_family = "wasm"))]
mod loopback_callback;
#[cfg(target_os = "macos")]
mod mac_menu;
mod machine_files;
mod machine_icon_picker;
#[cfg(not(target_family = "wasm"))]
mod machine_modal;
mod machines;
mod main_window;
mod markdown_text;
mod mcp_sign_in;
mod mention_menu;
mod message_secret;
mod model_picker;
mod move_thread_dialog;
mod move_thread_form;
mod names;
mod new_thread_modal;
mod open_in_editor;
mod page_callback;
mod pair_modal;
mod pairing;
mod panel_layouts;
mod privacy;
mod project_copies;
mod project_icon_picker;
mod project_info;
mod project_store;
mod project_switcher;
mod quick_loading;
mod registry_store;
mod responsive;
mod secret_card;
#[cfg(target_family = "wasm")]
mod selectable_text;
mod server_client;
mod settings_page;
mod setup_card;
mod shared_settings;
#[cfg(not(target_family = "wasm"))]
mod shared_ssh;
mod sheet_drag;
mod sheet_header;
mod shell;
mod shortcut_sheet;
mod show_more;
mod sidebar;
mod sidebar_drawer;
mod sizes;
mod slide_drag;
mod slider;
mod snooze;
mod sound;
mod stats_view;
mod status_marks;
mod storage;
mod subthread_rows;
mod subthread_state;
mod tab_line;
mod tabbed_panel;
mod telemetry;
mod terminal_drawer;
mod terminal_element;
mod terminal_entity;
mod terminal_mouse;
mod terminal_thread_view;
mod terminal_view;
mod text_size;
mod theme_colors;
mod thread_entity;
mod thread_find;
mod thread_inspector;
mod thread_markdown;
mod thread_menu_entries;
mod thread_place;
mod thread_terminals;
mod times;
mod tool_calls;
mod top_row;
mod touch_controls;
mod touch_pan;
mod ui_prompt;
mod updates;
mod usage_limits;
mod usage_stats;
mod usage_timeline;
mod usage_view;
mod user_account;
mod user_account_modal;
mod view_part;
#[cfg(target_family = "wasm")]
mod web_fonts;
#[cfg(target_family = "wasm")]
mod web_media;
mod web_routes;
#[cfg(target_family = "wasm")]
mod web_storage;
#[cfg(target_family = "wasm")]
mod web_transfer;
mod welcome;
mod window_decorations;
#[cfg(windows)]
mod windows_window_controls;

use std::sync::Arc;

use assets::Assets;
use gpui::{App, Font, KeyBinding, Menu, MenuItem, Pixels, actions};
use text_input::secondary;
use theme::{LoadThemes, ThemeRegistry, ThemeSettingsProvider, UiDensity};
use ui::prelude::*;

use crate::shell::Shell;

actions!(
    agentz,
    [
        /// Quits the application.
        Quit,
        /// Adds one or more folders as projects.
        AddProject,
        /// Clones a repository and adds it as a project.
        CloneRepository,
        /// Opens the project switcher in the title bar.
        ToggleProjectSwitcher,
        /// Starts a new thread in the selected project.
        NewThread,
        /// Starts a chat: a thread outside every project, on this machine.
        NewChat,
        /// Opens the settings page.
        OpenSettings,
        /// Opens Settings › Dictation, as a dictation's capsule does.
        OpenDictationSettings,
        /// Opens the Usage sheet: every account's limits, on every machine.
        OpenUsage,
        /// Opens the Stats sheet: tokens and cost over time.
        OpenStats,
        /// Says how Claude Code, ChatGPT and other apps get agentZ's tools.
        ConnectApp,
        /// Shows or hides the open thread's changes.
        ToggleDiff,
        /// Shows or hides the sidebar.
        ToggleSidebar,
        /// Shows or hides the side panel, which what's opened then goes to as a tab.
        ToggleSidePanel,
        /// Closes the tab that shows in the side panel's focused group.
        CloseTab,
        /// Shows the next tab of the side panel's focused group.
        NextTab,
        /// Shows the tab before in the side panel's focused group.
        PreviousTab,
        /// Shows the side panel over the thread's place, or beside it again.
        ToggleFullScreen,
        /// Shows the open thread's files in its panel.
        BrowseFiles,
        /// Shows the open thread's terminal, or leaves it running and goes back.
        ToggleTerminal,
        /// Puts the sidebar and the panels back to their default sizes.
        ResetLayout,
        /// Opens the open thread's folder in the editor last used for it.
        OpenInEditor,
        /// Lists the shortcuts for what's focused, and the app's.
        ShowShortcuts,
        /// Opens the command palette, to run what applies to what's focused.
        ToggleCommandPalette,
        /// Goes to a thread, or to a message in one.
        GoTo,
    ]
);

/// The app's id on Linux: its desktop entry's name, as the bundle id is on macOS; on Windows,
/// its AppUserModelID.
const APP_ID: &str = "dev.agentz.agentZ";

const UI_FONT_FAMILY: &str = "IBM Plex Sans";
const MONO_FONT_FAMILY: &str = "Lilex";

struct AppThemeSettings {
    ui_font: Font,
    buffer_font: Font,
}

impl ThemeSettingsProvider for AppThemeSettings {
    fn ui_font<'a>(&'a self, _cx: &'a App) -> &'a Font {
        &self.ui_font
    }

    fn buffer_font<'a>(&'a self, _cx: &'a App) -> &'a Font {
        &self.buffer_font
    }

    fn ui_font_size(&self, cx: &App) -> Pixels {
        text_size::ui_font_size(cx)
    }

    fn buffer_font_size(&self, cx: &App) -> Pixels {
        text_size::code_font_size(cx)
    }

    fn ui_density(&self, _cx: &App) -> UiDensity {
        UiDensity::Default
    }
}

fn init_theme(cx: &mut App) {
    theme::init(LoadThemes::All(Box::new(Assets)), cx);
    let registry = ThemeRegistry::global(cx);
    theme_json::load_bundled_themes(&registry);
    theme::set_theme_settings_provider(
        Box::new(AppThemeSettings {
            ui_font: gpui::font(UI_FONT_FAMILY),
            buffer_font: gpui::font(MONO_FONT_FAMILY),
        }),
        cx,
    );
    app_settings::init(cx);
    ui::set_control_accent(theme_colors::control_accent, cx);
}

/// What the views need in a headless test, without the user's settings or servers.
#[cfg(test)]
fn init_for_test(cx: &mut App) {
    theme::init(LoadThemes::All(Box::new(Assets)), cx);
    theme_json::load_bundled_themes(&ThemeRegistry::global(cx));
    theme::set_theme_settings_provider(
        Box::new(AppThemeSettings {
            ui_font: gpui::font(UI_FONT_FAMILY),
            buffer_font: gpui::font(MONO_FONT_FAMILY),
        }),
        cx,
    );
    app_settings::init_for_test(cx);
    ui::set_control_accent(theme_colors::control_accent, cx);
    agent_icons::init(cx);
    text_input::init(cx);
    form_fields::init(cx);
    artifacts_list::init(cx);
    thread_inspector::init(cx);
    agent_login::init(cx);
    elicitation_card::init(cx);
    secret_card::init(cx);
    terminal_view::init(cx);
    terminal_thread_view::init(cx);
    branch_picker::init(cx);
    model_picker::init(cx);
    mcp_sign_in::init(cx);
    message_secret::init(cx);
    move_thread_dialog::init(cx);
    clone_project::init(cx);
    agent_view::init(cx);
    diff_panel::init(cx);
    file_explorer::init(cx);
    file_viewer::init(cx);
    sheet_header::init(cx);
    stats_view::init(cx);
    updates::init_for_test(cx);
    bind_keys(cx);
}

/// The keys a test presses: the Mac's, or their Linux counterparts.
#[cfg(test)]
pub(crate) fn platform_keys(mac: &'static str, linux: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        linux
    }
}

/// The shell's keys are bound in its context, not globally: GPUI ranks a binding without a
/// context above any view's own, so a global one would take its key from the view in focus.
fn bind_keys(cx: &mut App) {
    let context = Some(shell::KEY_CONTEXT);
    text_size::bind_keys(context, cx);
    shell::init_side_panel_keys(cx);
    #[cfg(windows)]
    cx.bind_keys([KeyBinding::new("alt-f4", Quit, None)]);
    cx.bind_keys([
        KeyBinding::new(secondary!("q"), Quit, None),
        KeyBinding::new(secondary!("o"), AddProject, context),
        KeyBinding::new(secondary!("alt-o"), ToggleProjectSwitcher, context),
        KeyBinding::new(secondary!("n"), NewThread, context),
        // t3code's mod+alt+n.
        KeyBinding::new(secondary!("alt-n"), NewChat, context),
        KeyBinding::new(secondary!(","), OpenSettings, context),
        KeyBinding::new(secondary!("d"), ToggleDiff, context),
        // Zed's key for its left dock.
        KeyBinding::new(secondary!("b"), ToggleSidebar, context),
        // Zed's for its right dock, and t3code's for its right panel.
        KeyBinding::new(secondary!("alt-b"), ToggleSidePanel, context),
        KeyBinding::new("escape", menu::Cancel, Some(shell::FULL_PLACE_KEY_CONTEXT)),
        // Zed's, in every menu. A text field with a menu of its own has the owner's keys.
        KeyBinding::new("escape", menu::Cancel, Some("menu && !TextInput")),
        KeyBinding::new("enter", menu::Confirm, Some("menu && !TextInput")),
        // Zed's, for its project panel.
        KeyBinding::new(secondary!("shift-e"), BrowseFiles, context),
        // Zed's, which a terminal leaves alone: on Linux the shell takes Ctrl-J. Bound first,
        // so what names one key names Ctrl-J wherever that works.
        KeyBinding::new("ctrl-`", ToggleTerminal, context),
        KeyBinding::new(secondary!("j"), ToggleTerminal, context),
        // Not Cmd-O, which is Add Project here (t3code's Open in Editor key).
        KeyBinding::new(secondary!("shift-o"), OpenInEditor, context),
        // herdr's help is prefix-?; Cmd-? is macOS's Help menu search.
        KeyBinding::new(secondary!("/"), ShowShortcuts, context),
        // Zed's keys: its command palette, and its file finder for places.
        KeyBinding::new(secondary!("shift-p"), ToggleCommandPalette, context),
        KeyBinding::new(secondary!("p"), GoTo, context),
        // Zed's, the same on macOS.
        KeyBinding::new("ctrl-alt-shift-p", diagnostics::ToggleFpsOverlay, context),
        KeyBinding::new(
            "ctrl-alt-shift-o",
            diagnostics::ResetFrameOverlayStats,
            context,
        ),
    ]);
    // A binding without a context wins over a view's own unless that one is bound later, and a
    // shell uses Ctrl-Q.
    if !cx.platform_info().is_mac() {
        let ctrl_q = terminal_view::SendKeystroke("ctrl-q".to_string());
        cx.bind_keys([KeyBinding::new(
            "ctrl-q",
            ctrl_q,
            Some(terminal_view::KEY_CONTEXT),
        )]);
    }
}

fn init_actions(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    bind_keys(cx);
    #[cfg(target_os = "macos")]
    mac_menu::init(cx);
    let mut app_items = vec![
        MenuItem::action("Check for Updates…", updates::CheckForUpdates),
        MenuItem::separator(),
        MenuItem::action("Settings…", OpenSettings),
        MenuItem::separator(),
    ];
    #[cfg(target_os = "macos")]
    app_items.extend(mac_menu::app_items());
    app_items.push(MenuItem::action("Quit agentZ", Quit));
    let menus = [
        Menu::new("agentZ").items(app_items),
        Menu::new("File").items([
            MenuItem::action("New Thread…", NewThread),
            MenuItem::action("Add Project…", AddProject),
            MenuItem::action("Clone Repository…", CloneRepository),
            MenuItem::action("Switch Project…", ToggleProjectSwitcher),
            MenuItem::separator(),
            MenuItem::action("Open in Editor", OpenInEditor),
        ]),
        Menu::new("View").items([
            MenuItem::action("Sidebar", ToggleSidebar),
            MenuItem::action("Side Panel", ToggleSidePanel),
            MenuItem::action("Changes", ToggleDiff),
            MenuItem::action("Terminal", ToggleTerminal),
            MenuItem::separator(),
            MenuItem::action("Reset Layout", ResetLayout),
        ]),
    ];
    #[cfg(target_os = "macos")]
    let menus = menus.into_iter().chain([mac_menu::window_menu()]);
    cx.set_menus(menus);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    use reqwest_client::ReqwestClient;

    // Started by an agent, the app is the user's.
    // SAFETY: no other thread runs yet.
    unsafe { agentz_protocol::agents::forget_launch() };
    env_logger::init();

    let http_client = match ReqwestClient::user_agent(concat!("agentZ/", env!("CARGO_PKG_VERSION")))
    {
        Ok(client) => Arc::new(client),
        Err(error) => {
            log::error!("failed to create the HTTP client: {error:#}");
            Arc::new(ReqwestClient::new())
        }
    };
    run(gpui_platform::application(), http_client);
}

/// The web app (design/network-access, "The browser"): GPUI's web platform, single-threaded,
/// drawing into the page, with the browser's `fetch` for HTTP.
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    let platform = std::rc::Rc::new(gpui_web::WebPlatform::new_with_backend_and_font_fallback(
        false,
        gpui_web::WebBackendPreference::default(),
        gpui_web::CanvasFontFallback::All,
    ));
    let http_client = Arc::new(platform.fetch_http_client());
    run(gpui::Application::with_platform(platform), http_client);
}

fn run(application: gpui::Application, http_client: Arc<dyn http_client::HttpClient>) {
    application
        .with_assets(Assets)
        .with_http_client(http_client.clone())
        .run(move |cx: &mut App| {
            // Windows shows a toast only for an app with an AppUserModelID, whose name it
            // shows on it (decision: sounds and toast notifications on Windows).
            #[cfg(target_os = "windows")]
            cx.set_app_identity(APP_ID, "agentZ");
            if let Err(error) = Assets.load_fonts(cx) {
                log::error!("failed to load fonts: {error:#}");
            }
            #[cfg(target_family = "wasm")]
            {
                web_fonts::init(cx);
                text_size::watch_system_scale(cx);
            }
            init_theme(cx);
            diagnostics::init(cx);
            text_input::init(cx);
            form_fields::init(cx);
            project_switcher::init(cx);
            artifacts_list::init(cx);
            new_thread_modal::init(cx);
            branch_picker::init(cx);
            model_picker::init(cx);
            mcp_sign_in::init(cx);
            message_secret::init(cx);
            move_thread_dialog::init(cx);
            add_project_modal::init(cx);
            clone_project::init(cx);
            #[cfg(not(target_family = "wasm"))]
            machine_modal::init(cx);
            #[cfg(not(target_family = "wasm"))]
            shared_ssh::init(cx);
            pair_modal::init(cx);
            user_account_modal::init(cx);
            connect_app_modal::init(cx);
            confirm_dialog::init(cx);
            shortcut_sheet::init(cx);
            command_palette::init(cx);
            go_to_picker::init(cx);
            snooze::init(cx);
            project_icon_picker::init(cx);
            ui_prompt::init(cx);
            agent_view::init(cx);
            dictation::init(cx);
            thread_inspector::init(cx);
            agent_login::init(cx);
            elicitation_card::init(cx);
            secret_card::init(cx);
            sidebar::init(cx);
            diff_panel::init(cx);
            file_explorer::init(cx);
            file_viewer::init(cx);
            terminal_view::init(cx);
            terminal_thread_view::init(cx);
            settings_page::init(cx);
            sheet_header::init(cx);
            stats_view::init(cx);
            agent_icons::init(cx);
            discovery::Discovery::init(cx);
            machines::init(cx);
            user_account::init(http_client.clone(), cx);
            user_account::init_cloud_relays(cx);
            updates::init(http_client.clone(), cx);
            telemetry::init(http_client, cx);
            init_actions(cx);

            let window = cx.open_window(main_window::main_window_options(cx), |window, cx| {
                let shell = cx.new(|cx| Shell::new(window, cx));
                shell.update(cx, |shell, cx| shell.focus_main(window, cx));
                // A pairing link opens Add Machine with its address and secret filled in
                // (decision 9 A).
                #[cfg(target_family = "wasm")]
                if let Some(found) = pair_modal::take_pairing_link() {
                    shell.update(cx, |shell, cx| {
                        shell.open_browser_pairing(Some(found), window, cx)
                    });
                }
                #[cfg(target_family = "wasm")]
                {
                    if let Err(error) = web_transfer::listen(shell.downgrade(), cx) {
                        log::error!("couldn't take dropped files: {error:#}");
                    }
                    shell.update(cx, |shell, cx| {
                        shell.listen_to_history(window, cx);
                        shell.keep_all_when_hidden(window, cx);
                    });
                }
                shell
            });
            cx.spawn(async move |cx| {
                if let Err(error) = window.await {
                    log::error!("failed to open window: {error:#}");
                    cx.update(|cx| cx.quit());
                    return;
                }
                // Launch Services brings a bundled app forward itself, except when it's opened
                // in the background (`open -g`). From a terminal, nothing else would.
                if !runs_from_bundle() {
                    cx.update(|cx| cx.activate(true));
                }
            })
            .detach();
        });
}

fn runs_from_bundle() -> bool {
    std::env::current_exe().is_ok_and(|executable| {
        executable
            .parent()
            .is_some_and(|directory| directory.ends_with("Contents/MacOS"))
    })
}
