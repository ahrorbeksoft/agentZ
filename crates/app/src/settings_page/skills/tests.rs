//! Settings › Skills' tests: skip reasons, and listing, creating and deleting skills on a
//! machine and in Shared.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::Request;
use agentz_protocol::Response;
use agentz_protocol::accounts::{AccountSupport, AgentAccount};
use agentz_protocol::agents::{InstallState, RegistrySnapshot};
use agentz_protocol::skills::SkippedSkill;
use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Focusable, TestAppContext};

use super::super::Section;
use super::super::SettingsPageEvent;
use super::super::tests::{account, listing};
use super::*;
use crate::confirm_dialog::ConfirmRequest;
use crate::server_client::ServerClient;

fn accounts() -> AgentAccounts {
    AgentAccounts {
        accounts: vec![
            account(1, Some("Work"), None),
            account(2, Some("Side"), None),
            account(3, Some("Team"), None),
        ],
        ..AgentAccounts::default()
    }
}

#[test]
fn skip_reasons_name_the_accounts_unless_all_skip() {
    let accounts = accounts();
    let reason =
        |skipping: &[Option<AccountId>]| skip_reason("Claude Agent", "review", &accounts, skipping);
    assert_eq!(
        reason(&[Some(AccountId(1)), Some(AccountId(2)), Some(AccountId(3))]),
        "Claude Agent has its own skill named review, so it keeps that one."
    );
    assert_eq!(
        reason(&[Some(AccountId(2))]),
        "Claude Agent on Side has its own skill named review, so it keeps that one."
    );
    assert_eq!(
        reason(&[Some(AccountId(1)), Some(AccountId(3))]),
        "Claude Agent on Work and Team has its own skill named review, so it keeps that one."
    );
}

#[gpui::test]
fn skills_are_listed_created_and_deleted(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        let registry = client.read(cx).registry().clone();
        let mut mock_listing = listing(
            "mock",
            "Mock",
            InstallState::Installed {
                version: "2.0.0".into(),
                update_available: false,
            },
        );
        mock_listing.accounts = Some(AccountSupport {
            loads_skills: true,
            ..AccountSupport::default()
        });
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::CreateSkill { .. }
                    | Request::DeleteSkill(_)
                    | Request::SetSkillKeptOff { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_accounts_for_test([(mock.clone(), accounts())].into(), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Skills, window, cx)
    });
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let sent = |request: &Request| requests.borrow().contains(request);
    let is_creating = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, _| {
            matches!(page.skills_page, SkillsPage::Create(_))
        })
    };

    // With none yet, the page offers to create one.
    click("skill-create-empty", cx);
    assert!(is_creating(cx));
    let is_name_focused = |cx: &mut gpui::VisualTestContext| {
        page.update_in(cx, |page, window, cx| match &page.skills_page {
            SkillsPage::Create(form) => form.name.focus_handle(cx).is_focused(window),
            SkillsPage::List => false,
        })
    };
    assert!(is_name_focused(cx));
    assert!(cx.debug_bounds("settings-crumb-skills").is_some());
    // Tab goes round the form's fields, from the body too, as Zed's skill creator's does, and
    // Shift-Tab back.
    let focused_field = |cx: &mut gpui::VisualTestContext| {
        page.update_in(cx, |page, window, cx| match &page.skills_page {
            SkillsPage::Create(form) => form
                .fields()
                .iter()
                .position(|field| field.focus_handle(cx).is_focused(window)),
            SkillsPage::List => None,
        })
    };
    for expected in [1, 2, 0] {
        cx.simulate_keystrokes("tab");
        assert_eq!(focused_field(cx), Some(expected));
    }
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused_field(cx), Some(2));
    cx.simulate_keystrokes("tab");
    assert!(is_name_focused(cx));

    // Zed's checks: nothing is sent until every field is right.
    click("skill-save", cx);
    let errors = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, _| match &page.skills_page {
            SkillsPage::Create(form) => (form.name_error, form.description_error, form.body_error),
            SkillsPage::List => panic!("the form is open"),
        })
    };
    assert_eq!(
        errors(cx),
        (
            Some("Skill name cannot be empty"),
            Some("Skill description cannot be empty"),
            Some("Body is required."),
        )
    );
    page.update_in(cx, |page, window, cx| {
        if let SkillsPage::Create(form) = &page.skills_page {
            window.focus(&form.name.focus_handle(cx), cx);
        }
    });
    cx.simulate_input("Review");
    assert_eq!(
        errors(cx).0,
        Some("Skill name must contain only lowercase letters, numbers, and hyphens")
    );
    page.update(cx, |page, cx| {
        if let SkillsPage::Create(form) = &page.skills_page {
            form.name
                .update(cx, |input, cx| input.set_text("review", cx));
            form.description
                .update(cx, |input, cx| input.set_text("Reviews a change.", cx));
        }
    });
    // Enter starts a new line in the skill's content.
    click("skill-body", cx);
    cx.simulate_input("Read the diff.");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("Say what's wrong.");
    assert_eq!(errors(cx), (None, None, None));
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::CreateSkill { .. }))
    );
    click("skill-save", cx);
    assert!(sent(&Request::CreateSkill {
        name: "review".into(),
        description: "Reviews a change.".into(),
        body: "Read the diff.\nSay what's wrong.".into(),
    }));
    assert!(!is_creating(cx));

    // The server lists it, with the account that keeps its own.
    let skills = vec![
        Skill {
            name: "release-notes".into(),
            description: "Writes release notes.".into(),
            path: "/tmp/agentz-test/skills/release-notes/SKILL.md".into(),
            skipped: Vec::new(),
            kept_off: Vec::new(),
        },
        Skill {
            name: "review".into(),
            description: "Reviews a change.".into(),
            path: "/tmp/agentz-test/skills/review/SKILL.md".into(),
            skipped: vec![SkippedSkill {
                agent_id: mock.clone(),
                account: Some(AccountId(1)),
                own: "/tmp/agentz-test/accounts/mock/1/.mock/skills/review".into(),
            }],
            kept_off: Vec::new(),
        },
    ];
    client.update(cx, |client, cx| {
        client.set_skills_for_test(skills.clone(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("skill-create-empty").is_none());
    let first = cx
        .debug_bounds("skill-release-notes")
        .expect("a skill is listed");
    let second = cx
        .debug_bounds("skill-review")
        .expect("the new skill is listed");
    assert!(first.top() < second.top());
    let reasons = page.read_with(cx, |page, cx| {
        skills
            .iter()
            .map(|skill| page.skip_reasons(skill, cx))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        reasons,
        [
            Vec::new(),
            vec!["Mock on Work has its own skill named review, so it keeps that one.".to_string()],
        ]
    );

    // Deleting asks first, naming the folder.
    click("skill-delete-1", cx);
    assert!(!sent(&Request::DeleteSkill("review".into())));
    let confirm = confirms.borrow_mut().pop().expect("deleting asks first");
    assert_eq!(confirm.title.as_ref(), "Delete the skill \"review\"?");
    assert!(confirm.message.contains("/tmp/agentz-test/skills/review "));
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    assert!(sent(&Request::DeleteSkill("review".into())));

    // Its accounts menu keeps it off one of Mock's four accounts.
    click("skill-accounts-review", cx);
    click("skill-accounts-review-mock-2", cx);
    assert!(sent(&Request::SetSkillKeptOff {
        name: "review".into(),
        kept_off: vec![AgentAccount {
            agent_id: mock,
            account: Some(AccountId(2)),
        }],
    }));
}

/// Shared's skills are written in the app's data directory and listed there; a machine
/// that was given one marks it, and it's deleted on Shared, which asks first.
#[gpui::test]
fn shared_skills_are_kept_by_the_app_and_marked_on_a_machine(cx: &mut TestAppContext) {
    use super::super::sharing::tests::{DEVBOX, click, shared, update_shared};

    let (_, devbox) = super::super::tests::machines_with_copies(cx);
    cx.update(|cx| super::super::init(cx));
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Skills, window, cx)
    });
    cx.run_until_parked();

    // It opens on Shared, which has none yet.
    assert!(cx.debug_bounds("skills-machine").is_some());
    assert!(cx.debug_bounds("use-shared-skills").is_none());
    click("skill-create-empty", cx);
    page.update(cx, |page, cx| {
        if let SkillsPage::Create(form) = &page.skills_page {
            form.name
                .update(cx, |input, cx| input.set_text("review", cx));
            form.description
                .update(cx, |input, cx| input.set_text("Reviews a change.", cx));
            form.body
                .update(cx, |input, cx| input.set_text("Read the diff.", cx));
        }
    });
    click("skill-save", cx);
    assert!(page.read_with(cx, |page, _| matches!(page.skills_page, SkillsPage::List)));
    let folder = cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .shared_skills_folder()
            .join("review")
    });
    let names: Vec<String> = shared(cx)
        .skills
        .into_iter()
        .map(|skill| skill.name)
        .collect();
    assert_eq!(names, ["review"]);
    assert!(folder.join("SKILL.md").exists());
    assert!(cx.debug_bounds("skill-review").is_some());

    // Devbox 1 was given it, so it says so and has no delete there.
    let revision = shared(cx).skills[0].revision;
    update_shared(
        |shared| {
            shared
                .sharing_mut(DEVBOX)
                .skills_given
                .insert("review".into(), revision);
        },
        cx,
    );
    devbox.update(cx, |client, cx| {
        client.set_skills_for_test(
            vec![Skill {
                name: "review".into(),
                description: "Reviews a change.".into(),
                path: "/root/.agentz/skills/review/SKILL.md".into(),
                skipped: Vec::new(),
                kept_off: Vec::new(),
            }],
            cx,
        )
    });
    page.update(cx, |page, cx| {
        page.show_lists(MachineScope::Machine(DEVBOX), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("use-shared-skills").is_some());
    assert!(cx.debug_bounds("skill-review").is_some());
    assert!(cx.debug_bounds("skill-delete-0").is_none());

    page.update(cx, |page, cx| page.show_lists(MachineScope::Shared, cx));
    cx.run_until_parked();
    click("skill-delete-0", cx);
    let confirm = confirms.borrow_mut().pop().expect("deleting asks first");
    assert!(
        confirm
            .message
            .contains("every machine that uses shared settings")
    );
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    assert!(shared(cx).skills.is_empty());
    assert!(!folder.exists());
}
