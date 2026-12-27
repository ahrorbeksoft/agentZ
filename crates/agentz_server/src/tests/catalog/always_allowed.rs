//! Always Allow: a card's answer runs the change and lets the tool change without asking
//! from then on, which the app can undo; only the app sets it.

use super::*;

/// Skills named `names`, made through the catalog.
async fn make_skills(client: &mut TestClient, caller: &ToolCaller, names: &[&str]) {
    for name in names {
        client
            .call_tool(
                caller.clone(),
                "agentz_skill_create",
                json!({"name": name, "description": "d", "body": "b"}),
            )
            .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn always_allow_lets_the_tool_change_without_asking() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    make_skills(&mut client, &caller, &["first", "second", "third"]).await;

    let mut user = server.connect().await;
    let connection = ConnectionId::Thread(thread_id);
    user.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_skill_delete",
        json!({"name": "first"}),
    )
    .await;
    let card_id = wait_for_card(&mut user, connection).await;
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::AlwaysAllow,
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["deleted"], json!("first"));
    user.wait_until(|client| {
        client
            .thread(connection)
            .state
            .setup_cards
            .iter()
            .any(|card| card.outcome.as_deref() == Some("You allowed it from now on"))
    })
    .await;
    let allowed = server
        .handle
        .on_server(|server| server.always_allows("agentz_skill_delete"))
        .await;
    assert!(allowed);

    // The next one runs at once, with no card.
    let result = client
        .call_tool(
            caller.clone(),
            "agentz_skill_delete",
            json!({"name": "second"}),
        )
        .await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["deleted"], json!("second"));
    assert_eq!(user.thread(connection).state.setup_cards.len(), 1);

    // Settings › Activity's switch makes it ask again.
    user.ok(Request::SetAlwaysAllowedTools(Vec::new())).await;
    call_started(
        &mut client,
        caller.clone(),
        "agentz_skill_delete",
        json!({"name": "third"}),
    )
    .await;
    wait_for_card(&mut user, connection).await;
}

/// Only the app may say what changes without asking, and only tools that ask can.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_app_sets_what_changes_without_asking() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut cli = server.connect_as(ClientKind::Cli).await;
    assert!(
        cli.request(Request::SetAlwaysAllowedTools(vec![
            "agentz_workspace_remove".into()
        ]))
        .await
        .is_err()
    );
    let mut user = server.connect().await;
    user.ok(Request::SetAlwaysAllowedTools(vec![
        "agentz_thread_list".into(),
        "agentz_workspace_remove".into(),
    ]))
    .await;
    let allowed = server
        .handle
        .on_server(|server| {
            (
                server.always_allows("agentz_workspace_remove"),
                server.always_allows("agentz_thread_list"),
            )
        })
        .await;
    assert_eq!(allowed, (true, false));
}
