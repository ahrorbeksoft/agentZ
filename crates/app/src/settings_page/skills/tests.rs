//! Settings › Skills' tests: skip reasons, and listing, creating and deleting skills on a
//! machine and in Shared.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agentz_protocol::Request;
use agentz_protocol::Response;
use agentz_protocol::accounts::{AccountSupport, AgentAccount};
use agentz_protocol::agents::{InstallState, RegistrySnapshot};
use agentz_protocol::skills::{
    FoundKind, FoundSkill, RepoRequest, RepoSkill, RepoSkills, SkillSource, SkillUpdate,
    SkippedSkill,
};
use gpui::{Focusable, TestAppContext};

use super::super::Section;
use super::super::SettingsPageEvent;
use super::super::tests::{account, listing, open_page_with_dialogs};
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
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        let mut mock_listing = listing("mock", "Mock", InstallState::installed("2.0.0"));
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
    // Tab goes through the form's fields, from the body too, as Zed's skill creator's does, then
    // to its buttons, and Shift-Tab back.
    let focused_field = |cx: &mut gpui::VisualTestContext| {
        page.update_in(cx, |page, window, cx| match &page.skills_page {
            SkillsPage::Create(form) => form
                .fields()
                .iter()
                .position(|field| field.focus_handle(cx).is_focused(window)),
            SkillsPage::List => None,
        })
    };
    for expected in [Some(1), Some(2), None] {
        cx.simulate_keystrokes("tab");
        assert_eq!(focused_field(cx), expected);
    }
    for expected in [Some(2), Some(1), Some(0)] {
        cx.simulate_keystrokes("shift-tab");
        assert_eq!(focused_field(cx), expected);
    }
    // Escape goes back to the list and keeps what was typed, which Create a Skill shows again.
    cx.simulate_input("my-draft");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_creating(cx));
    click("skill-create-empty", cx);
    let name = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| match &page.skills_page {
            SkillsPage::Create(form) => form.name.read(cx).text().to_string(),
            SkillsPage::List => panic!("the form is open"),
        })
    };
    assert_eq!(name(cx), "my-draft");
    // Cancel throws it away.
    click("skill-cancel", cx);
    click("skill-create-empty", cx);
    assert_eq!(name(cx), "");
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
            Some("Give it a name."),
            Some("Say when to use it."),
            Some("Write what the agent should do."),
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
        Some("Use only lowercase letters, numbers and hyphens.")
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
            source: None,
            update: None,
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
            source: None,
            update: None,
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

    // Deleting, from its ⋯ menu, asks first, naming the folder.
    click("skill-menu-1", cx);
    click("MENU_ITEM-Delete review…", cx);
    assert!(!sent(&Request::DeleteSkill("review".into())));
    let confirm = confirms.borrow_mut().pop().expect("deleting asks first");
    assert_eq!(confirm.title.as_ref(), "Delete the skill “review”?");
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
                source: None,
                update: None,
            }],
            cx,
        )
    });
    page.update(cx, |page, cx| {
        page.show_scope(MachineScope::Machine(DEVBOX), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("use-shared-skills").is_some());
    assert!(cx.debug_bounds("skill-review").is_some());
    assert!(cx.debug_bounds("skill-delete-0").is_none());

    page.update(cx, |page, cx| page.show_scope(MachineScope::Shared, cx));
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

/// Add Skill's Import from Agents…: the dialog lists each skill and command the scan found,
/// grouped by whose folder it sits in; agentZ's own stay greyed, one of a name can be
/// checked, and Import copies the checked ones in (design/skills-sharing topic 1 C).
#[gpui::test]
fn importing_skills_from_the_agents(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let found = vec![
        FoundSkill {
            name: "design-board".into(),
            description: "Run a design round.".into(),
            path: "/home/alex/.mock/skills/design-board".into(),
            agents: vec![mock.clone()],
            account: None,
            kind: FoundKind::Skill,
            already_added: false,
        },
        FoundSkill {
            name: "pdf".into(),
            description: "Make PDFs.".into(),
            path: "/tmp/agentz-test/accounts/mock/1/.mock/skills/pdf".into(),
            agents: vec![mock.clone()],
            account: Some(AccountId(1)),
            kind: FoundKind::Skill,
            already_added: false,
        },
        // The same name in the agent's own folder imports to the same skills/pdf.
        FoundSkill {
            name: "pdf".into(),
            description: "Make PDFs.".into(),
            path: "/home/alex/.mock/skills/pdf".into(),
            agents: vec![mock.clone()],
            account: None,
            kind: FoundKind::Skill,
            already_added: false,
        },
        FoundSkill {
            name: "review".into(),
            description: "Review a diff.".into(),
            path: "/home/alex/.mock/skills/review".into(),
            agents: vec![mock.clone()],
            account: None,
            kind: FoundKind::Skill,
            already_added: true,
        },
        FoundSkill {
            name: "ship".into(),
            description: "Ship the change.".into(),
            path: "/home/alex/.mock/commands/ship.md".into(),
            agents: vec![mock.clone()],
            account: None,
            kind: FoundKind::Command,
            already_added: false,
        },
    ];
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        let mut mock_listing = listing("mock", "Mock", InstallState::installed("2.0.0"));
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
        let found = found.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::FindSkills => Some(Response::FoundSkills(found.clone())),
                    Request::AdoptSkill { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_accounts_for_test([(mock.clone(), accounts())].into(), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
    });
    let (page, cx) = open_page_with_dialogs(cx);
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

    click("add-skill", cx);
    click("MENU_ITEM-Import from Agents…", cx);
    assert!(cx.debug_bounds("import-skills-dialog").is_some());
    for selector in [
        "import-skill-design-board",
        "import-skill-review",
        "import-skill-ship",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }

    // The account's pdf starts checked, the agent's own copy of the same name doesn't, and
    // checking it drops the account's: both would import to skills/pdf.
    click("import-skill-check-2", cx);
    // What agentZ already has can't be picked again.
    click("import-skill-check-3", cx);
    click("import-skills-import", cx);
    let adopted: Vec<std::path::PathBuf> = requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::AdoptSkill { path } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        adopted,
        vec![
            found[4].path.clone(), // commands sorts before skills
            found[0].path.clone(),
            found[2].path.clone(),
        ]
    );
    assert!(cx.debug_bounds("import-skills-dialog").is_none());
}

/// A scan that fails shows why with Retry in place of its loading line, and Retry looks again.
/// A failed import has no Retry of its own: Enter, or the button, tries it again. An account's
/// skills and its commands are told apart by their headings.
#[gpui::test]
fn a_failed_look_for_skills_is_tried_again(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let in_account = |name: &str, path: &str, kind: FoundKind| FoundSkill {
        name: name.into(),
        description: "Does it.".into(),
        path: format!("/tmp/agentz-test/accounts/mock/1/.mock/{path}").into(),
        agents: vec![mock.clone()],
        account: Some(AccountId(1)),
        kind,
        already_added: false,
    };
    let found = vec![
        in_account("pdf", "skills/pdf", FoundKind::Skill),
        in_account("ship", "commands/ship.md", FoundKind::Command),
    ];
    // Unanswered requests fail, as they do while the machine isn't connected.
    let is_connected = Rc::new(std::cell::Cell::new(false));
    let adopts = Rc::new(std::cell::Cell::new(0));
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let is_connected = is_connected.clone();
        let adopts = adopts.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| match request {
                Request::FindSkills if is_connected.get() => {
                    Some(Response::FoundSkills(found.clone()))
                }
                Request::AdoptSkill { .. } => {
                    adopts.set(adopts.get() + 1);
                    is_connected.get().then_some(Response::Ok)
                }
                _ => None,
            });
            client.set_accounts_for_test([(mock.clone(), accounts())].into(), cx);
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Skills, window, cx);
        page.open_import_skills(window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("import-skills-error").is_some());
    assert!(cx.debug_bounds("import-skills-scanning").is_none());

    is_connected.set(true);
    let retry = cx
        .debug_bounds("import-skills-retry")
        .expect("a failed scan offers Retry");
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("import-skills-error").is_none());
    for heading in [
        "import-skills-group-mock on Work · its own folder",
        "import-skills-group-mock on Work · its own commands",
    ] {
        assert!(cx.debug_bounds(heading).is_some(), "{heading} is shown");
    }

    is_connected.set(false);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(adopts.get(), 1);
    assert!(cx.debug_bounds("import-skills-error").is_some());
    assert!(cx.debug_bounds("import-skills-retry").is_none());

    is_connected.set(true);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(adopts.get(), 3);
    assert!(cx.debug_bounds("import-skills-dialog").is_none());
}

#[test]
fn the_add_dialogs_count_their_skills() {
    use super::checklist::button_label;

    assert_eq!(button_label("Import", 0), "Import Skills");
    assert_eq!(button_label("Add", 1), "Add 1 Skill");
    assert_eq!(button_label("Add", 3), "Add 3 Skills");

    let skill = RepoSkill {
        path: "skills/pdf".into(),
        name: "pdf".into(),
        description: "Make PDFs.".into(),
    };
    let mut listing = RepoSkills {
        repo: "anthropics/skills".into(),
        ref_name: "main".into(),
        commit: "abc1234def".into(),
        skills: vec![skill.clone()],
    };
    assert_eq!(
        super::github::listing_status(&listing),
        "1 skill in anthropics/skills at main · abc1234"
    );
    listing.skills.push(skill);
    assert_eq!(
        super::github::listing_status(&listing),
        "2 skills in anthropics/skills at main · abc1234"
    );
}

/// Add Skill's Add from GitHub… (design/skills-sharing topic 8 A): Repository lists the
/// repository's skills on Enter or a pause, what agentZ already has stays greyed, and Add, or
/// Enter again, sends the checked folders at the commit they were listed at.
#[gpui::test]
fn github_skill_adds_the_checked_ones(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let repo_skills = RepoSkills {
        repo: "anthropics/skills".into(),
        ref_name: "main".into(),
        commit: "abc1234def".into(),
        skills: vec![
            RepoSkill {
                path: "skills/pdf".into(),
                name: "pdf".into(),
                description: "Make PDFs.".into(),
            },
            RepoSkill {
                path: "skills/deploy".into(),
                name: "deploy".into(),
                description: "Ship it.".into(),
            },
            RepoSkill {
                path: "".into(),
                name: "rooted".into(),
                description: "At the repository's root.".into(),
            },
        ],
    };
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let requests = requests.clone();
        let repo_skills = repo_skills.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::RepoSkills {
                        action: RepoRequest::List { .. },
                        ..
                    } => Some(Response::RepoSkills(repo_skills.clone())),
                    Request::RepoSkills {
                        action: RepoRequest::Add { .. },
                        ..
                    } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_skills_for_test(
                vec![Skill {
                    name: "pdf".into(),
                    description: "Make PDFs.".into(),
                    path: "/tmp/agentz-test/skills/pdf/SKILL.md".into(),
                    skipped: Vec::new(),
                    kept_off: Vec::new(),
                    source: None,
                    update: None,
                }],
                cx,
            );
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Skills, window, cx)
    });
    cx.run_until_parked();
    // Opening Skills checks the sources in the background.
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::RepoSkills {
            action: RepoRequest::Check,
            ..
        }
    )));
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };

    click("add-skill", cx);
    click("MENU_ITEM-Add from GitHub…", cx);
    assert!(cx.debug_bounds("github-skills-dialog").is_some());
    click("github-repo-field", cx);
    cx.simulate_input("anthropics/skills");
    // Enter lists it at once, and the pause that was running doesn't list it again.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("github-skill-deploy").is_some());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(700));
    cx.run_until_parked();
    let listed = || -> Vec<String> {
        requests
            .borrow()
            .iter()
            .filter_map(|request| match request {
                Request::RepoSkills {
                    action: RepoRequest::List { repository },
                } => Some(repository.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(listed(), ["anthropics/skills"]);

    // pdf is agentZ's already; deploy and the root skill come checked.
    assert!(cx.debug_bounds("github-skill-pdf").is_some());
    assert!(cx.debug_bounds("github-skill-deploy").is_some());
    assert!(cx.debug_bounds("github-skill-rooted").is_some());
    click("github-skill-check-1", cx);
    // With none checked Enter does nothing: listing it again would check them all.
    click("github-skill-check-2", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(listed(), ["anthropics/skills"]);
    assert!(cx.debug_bounds("github-skills-dialog").is_some());
    // From the field, Enter adds what's checked.
    click("github-skill-check-2", cx);
    click("github-repo-field", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let added: Vec<Vec<String>> = requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::RepoSkills {
                action: RepoRequest::Add { paths, .. },
                ..
            } => Some(paths.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(added, vec![vec!["".to_string()]]);
    assert!(cx.debug_bounds("github-skills-dialog").is_none());
}

/// An updated skill's Update (topic 9 A) replaces it with the offered commit, edited or not,
/// and a second click while it runs asks for nothing.
#[gpui::test]
fn github_skill_update_replaces_it(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let answers = Rc::new(Cell::new(true));
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let requests = requests.clone();
        let answers = answers.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::RepoSkills {
                        action: RepoRequest::Update { .. },
                    } if answers.get() => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_skills_for_test(
                vec![Skill {
                    name: "pdf".into(),
                    description: "Make PDFs.".into(),
                    path: "/tmp/agentz-test/skills/pdf/SKILL.md".into(),
                    skipped: Vec::new(),
                    kept_off: Vec::new(),
                    source: Some(SkillSource {
                        repo: "anthropics/skills".into(),
                        path: "skills/pdf".into(),
                        ref_name: "main".into(),
                        commit: "old-sha-0".into(),
                        tree_sha: "tree-0".into(),
                    }),
                    update: Some(SkillUpdate {
                        commit: "new-sha-1".into(),
                        behind: 3,
                    }),
                }],
                cx,
            );
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Skills, window, cx)
    });
    cx.run_until_parked();
    let bounds = cx
        .debug_bounds("skill-update-0")
        .expect("the row offers Update");
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let updates = || -> Vec<Request> {
        requests
            .borrow()
            .iter()
            .filter(|request| {
                matches!(
                    request,
                    Request::RepoSkills {
                        action: RepoRequest::Update { .. }
                    }
                )
            })
            .cloned()
            .collect()
    };
    assert_eq!(
        updates(),
        [Request::RepoSkills {
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: "new-sha-1".into(),
            },
        }]
    );

    // Answered, it can be asked for again; until this one is, no more.
    answers.set(false);
    client.update(cx, |client, _| client.hold_unanswered_for_test());
    for _ in 0..2 {
        let bounds = cx
            .debug_bounds("skill-update-0")
            .expect("the row still offers Update");
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }
    assert_eq!(updates().len(), 2);
}

/// A skill from GitHub that Shared gave the machine has no Update, so its row doesn't say one
/// is available either.
#[gpui::test]
fn a_shared_skill_says_nothing_of_an_update(cx: &mut TestAppContext) {
    use super::super::sharing::tests::{DEVBOX, update_shared};

    let (_, devbox) = super::super::tests::machines_with_copies(cx);
    cx.update(|cx| super::super::init(cx));
    devbox.update(cx, |client, cx| {
        client.set_skills_for_test(
            vec![Skill {
                name: "pdf".into(),
                description: "Make PDFs.".into(),
                path: "/root/.agentz/skills/pdf/SKILL.md".into(),
                skipped: Vec::new(),
                kept_off: Vec::new(),
                source: Some(SkillSource {
                    repo: "anthropics/skills".into(),
                    path: "skills/pdf".into(),
                    ref_name: "main".into(),
                    commit: "old-sha-0".into(),
                    tree_sha: "tree-0".into(),
                }),
                update: Some(SkillUpdate {
                    commit: "new-sha-1".into(),
                    behind: 3,
                }),
            }],
            cx,
        )
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Skills, window, cx);
        page.show_scope(MachineScope::Machine(DEVBOX), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("skill-update-line-0").is_some());
    assert!(cx.debug_bounds("skill-update-0").is_some());

    update_shared(
        |shared| {
            shared
                .sharing_mut(DEVBOX)
                .skills_given
                .insert("pdf".into(), 1);
        },
        cx,
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("skill-pdf").is_some());
    assert!(cx.debug_bounds("skill-update-line-0").is_none());
    assert!(cx.debug_bounds("skill-update-0").is_none());
}

/// What Add names as its repository is the string that produced the listing — a tree
/// URL's branch and folder included, not the normalized `owner/repo`. Typing again after
/// a listing throws every choice made on it away at once, before the next answer lands.
#[gpui::test]
fn github_skill_add_sends_the_repository_as_typed(cx: &mut TestAppContext) {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let repo_skills = RepoSkills {
        repo: "anthropics/skills".into(),
        ref_name: "dev".into(),
        commit: "abc1234def".into(),
        skills: vec![
            RepoSkill {
                path: "skills/pdf".into(),
                name: "pdf".into(),
                description: "Make PDFs.".into(),
            },
            RepoSkill {
                path: "skills/deploy".into(),
                name: "deploy".into(),
                description: "Ship it.".into(),
            },
        ],
    };
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let requests = requests.clone();
        let repo_skills = repo_skills.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::RepoSkills {
                        action: RepoRequest::List { .. },
                        ..
                    } => Some(Response::RepoSkills(repo_skills.clone())),
                    Request::RepoSkills {
                        action: RepoRequest::Add { .. },
                        ..
                    } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_skills_for_test(Vec::new(), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
    });
    let (page, cx) = open_page_with_dialogs(cx);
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

    click("add-skill", cx);
    click("MENU_ITEM-Add from GitHub…", cx);
    click("github-repo-field", cx);
    let url = "https://github.com/anthropics/skills/tree/dev/skills";
    cx.simulate_input(url);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(700));
    cx.run_until_parked();
    assert!(cx.debug_bounds("github-skill-pdf").is_some());
    assert!(cx.debug_bounds("github-skill-deploy").is_some());

    // One more character invalidates the listing at once — rows and their checks die
    // before the debounce fires again; the answer that was still in flight is ignored.
    cx.simulate_input("x");
    cx.run_until_parked();
    assert!(cx.debug_bounds("github-skill-pdf").is_none());
    assert!(cx.debug_bounds("github-skill-deploy").is_none());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(700));
    cx.run_until_parked();
    let lists: Vec<String> = requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::RepoSkills {
                action: RepoRequest::List { repository },
                ..
            } => Some(repository.clone()),
            _ => None,
        })
        .collect();
    assert!(lists.contains(&url.to_string()), "{lists:?}");
    assert!(lists.contains(&format!("{url}x")), "{lists:?}");
    // The fresh listing stands again — the stale one never decided.
    assert!(cx.debug_bounds("github-skill-pdf").is_some());

    click("github-skill-check-0", cx);
    click("github-skills-add", cx);
    let added: Vec<(String, Vec<String>)> = requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::RepoSkills {
                action:
                    RepoRequest::Add {
                        repository, paths, ..
                    },
                ..
            } => Some((repository.clone(), paths.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        added,
        vec![(format!("{url}x"), vec!["skills/deploy".to_string()])]
    );
    assert!(cx.debug_bounds("github-skills-dialog").is_none());
}
