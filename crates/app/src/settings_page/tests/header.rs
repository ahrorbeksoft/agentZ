//! The page's header bar and the nav beside it (`design/settings-3` topics 2 A and 3 A).

use super::*;

/// This Mac, with Claude Agent installed.
fn page_with_an_agent(
    cx: &mut TestAppContext,
) -> (Entity<SettingsPage>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client
            .read(cx)
            .registry()
            .clone()
            .update(cx, |registry, cx| {
                registry.set_snapshot(
                    RegistrySnapshot {
                        agents: vec![listing(
                            "claude",
                            "Claude Agent",
                            InstallState::Installed {
                                version: "2.0.0".into(),
                                update_available: false,
                            },
                        )],
                        is_fetching: false,
                        fetch_error: None,
                    },
                    cx,
                )
            });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.run_until_parked();
    (page, cx)
}

fn bounds(selector: &'static str, cx: &mut gpui::VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn contains(outer: gpui::Bounds<Pixels>, inner: gpui::Bounds<Pixels>) -> bool {
    outer.contains(&inner.origin)
        && outer.contains(&(inner.bottom_right() - gpui::point(px(1.), px(1.))))
}

/// A 48 px bar over the page holds its breadcrumb and ×, and its line meets the line under
/// the nav's search; the nav's pages are 32 px rows.
#[gpui::test]
fn the_header_bar_lines_up_with_the_nav(cx: &mut TestAppContext) {
    let (_page, cx) = page_with_an_agent(cx);

    let header = bounds("settings-header", cx);
    assert_eq!(header.size.height, px(48.));
    let nav_top = bounds("settings-nav-top", cx);
    assert_eq!(nav_top.bottom(), header.bottom());
    let search = bounds("settings-search", cx);
    assert!(contains(nav_top, search));
    // It spans the band, 8 px in from each side.
    assert_eq!(search.size.width, nav_top.size.width - px(16.));
    assert!(contains(header, bounds("settings-breadcrumb", cx)));
    let close = bounds("close-settings", cx);
    assert!(contains(header, close));
    assert!(close.left() > bounds("settings-breadcrumb", cx).right() - px(1.));

    assert_eq!(bounds("settings-nav-general", cx).size.height, px(32.));
    assert!(bounds("settings-nav-general", cx).top() > nav_top.bottom());
}

/// When the nav is taller than the window it scrolls rather than squeezing its rows.
#[gpui::test]
fn an_overflowing_nav_keeps_its_rows_their_height(cx: &mut TestAppContext) {
    let (_page, cx) = page_with_an_agent(cx);
    cx.simulate_resize(gpui::size(px(1000.), px(420.)));
    cx.run_until_parked();
    assert_eq!(bounds("settings-nav-general", cx).size.height, px(32.));
}

/// The bar stays put while the page scrolls under it.
#[gpui::test]
fn the_header_stays_while_the_page_scrolls(cx: &mut TestAppContext) {
    let (page, cx) = page_with_an_agent(cx);
    // Short enough that General scrolls.
    cx.simulate_resize(gpui::size(px(1000.), px(640.)));
    cx.run_until_parked();
    let header = bounds("settings-header", cx);
    let row = bounds("continue-after-restarts", cx);
    assert!(row.top() >= header.bottom());

    page.update_in(cx, |page, _, cx| {
        page.content_list.scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(40.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(bounds("settings-header", cx), header);
    assert_eq!(
        bounds("continue-after-restarts", cx).top(),
        row.top() - px(40.)
    );
}

/// A page's actions sit in the header, not on its first section.
#[gpui::test]
fn a_pages_actions_sit_in_the_header(cx: &mut TestAppContext) {
    let (page, cx) = page_with_an_agent(cx);
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();

    let header = bounds("settings-header", cx);
    let add = bounds("agents-add", cx);
    assert!(contains(header, add));
    assert!(add.right() <= bounds("close-settings", cx).left());
    assert!(bounds("agent-row-claude", cx).top() >= header.bottom());
}

/// A sub-page's breadcrumb links back: Settings › Agents › Claude Agent goes back to Agents.
#[gpui::test]
fn a_sub_pages_crumbs_link_back(cx: &mut TestAppContext) {
    let (page, cx) = page_with_an_agent(cx);
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    // The open page's crumb isn't a link.
    assert!(cx.debug_bounds("settings-crumb-agents").is_none());

    let claude = bounds("agent-row-claude", cx);
    cx.simulate_click(claude.center(), gpui::Modifiers::none());
    assert_eq!(agent_page_id(&page, cx).as_deref(), Some("claude"));
    // The old "← Agents" over the agent's heading went to the header.
    assert!(cx.debug_bounds("agents-back").is_none());
    // An agent's page has no Add Agent.
    assert!(cx.debug_bounds("agents-add").is_none());
    let crumb = bounds("settings-crumb-agents", cx);
    assert!(contains(bounds("settings-breadcrumb", cx), crumb));

    cx.simulate_click(crumb.center(), gpui::Modifiers::none());
    assert_eq!(agent_page_id(&page, cx), None);
    assert!(cx.debug_bounds("agent-row-claude").is_some());
    assert!(cx.debug_bounds("settings-crumb-agents").is_none());

    // Add Custom Agent's form links back the same way.
    page.update_in(cx, |page, window, cx| {
        page.open_custom_agent_form(None, window, cx)
    });
    cx.run_until_parked();
    let crumb = bounds("settings-crumb-agents", cx);
    cx.simulate_click(crumb.center(), gpui::Modifiers::none());
    assert!(cx.debug_bounds("agent-row-claude").is_some());
}

/// With the phone chrome, the pushed header's back control goes up the crumb's one level:
/// an agent back to Agents, then Agents back to the root list.
#[gpui::test]
fn the_phone_back_control_goes_up_one_level(cx: &mut TestAppContext) {
    let (page, cx) = page_with_an_agent(cx);
    cx.simulate_resize(gpui::size(px(390.), px(844.)));
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();

    let claude = bounds("agent-row-claude", cx);
    cx.simulate_click(claude.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(agent_page_id(&page, cx).as_deref(), Some("claude"));

    let back = bounds("mobile-settings-back", cx);
    cx.simulate_click(back.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(agent_page_id(&page, cx), None);
    assert!(cx.debug_bounds("agent-row-claude").is_some());
    assert!(cx.debug_bounds("mobile-settings-root-header").is_none());

    let back = bounds("mobile-settings-back", cx);
    cx.simulate_click(back.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-settings-root-header").is_some());
}
