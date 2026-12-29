//! The agent's predictions of the user's next prompt (`prompt_suggestions_update`), taken only
//! when the user turned them on.

use agent_client_protocol::v1::schema as acp;

use super::*;

fn start_suggesting(command: AgentCommand, prompt_suggestions: bool) -> TestThread {
    let acp_v2 = command.env.contains_key("MOCK_ACP_V2");
    TestThread::new(AgentThread::start(
        tokio::runtime::Handle::current(),
        "Mock".into(),
        ready(command),
        std::env::temp_dir(),
        None,
        None,
        None,
        acp_v2,
        prompt_suggestions,
    ))
}

fn suggestion(text: &str) -> acp::SessionUpdate {
    acp::SessionUpdate::PromptSuggestionsUpdate(acp::PromptSuggestionsUpdate::new(vec![
        acp::PromptSuggestion::new(vec![acp::ContentBlock::Text(acp::TextContent::new(text))]),
    ]))
}

/// Told agentZ takes them, the agent suggests the next prompt once its turn ends, and the next
/// turn withdraws it.
#[tokio::test(flavor = "multi_thread")]
async fn offers_the_agents_next_prompt_until_the_next_turn() {
    if let Some(command) = mock_agent(&[]) {
        offers_until_the_next_turn(command).await;
    }
}

/// An agent on ACP v2 reads v2's own capabilities.
#[tokio::test(flavor = "multi_thread")]
async fn offers_the_next_prompt_of_an_agent_on_v2() {
    if let Some(mut command) = mock_agent(&[]) {
        command.env.insert("MOCK_ACP_V2".into(), "1".into());
        offers_until_the_next_turn(command).await;
    }
}

async fn offers_until_the_next_turn(command: AgentCommand) {
    let mut thread = start_suggesting(command, true);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("suggest Fix the failing test".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.prompt_suggestion().is_some())
        .await;
    assert_eq!(
        thread.thread.prompt_suggestion().map(|text| text.as_ref()),
        Some("Fix the failing test")
    );

    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| last_agent_message(thread).as_deref() == Some("Echo: hello"))
        .await;
    assert_eq!(thread.thread.prompt_suggestion(), None);
}

/// Off (the default), agentZ doesn't say it takes them, so the agent sends none.
#[tokio::test(flavor = "multi_thread")]
async fn asks_for_no_suggestions_while_they_are_off() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start_suggesting(command, false);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("suggest".into()));
    thread
        .wait_until(|thread| last_agent_message(thread).as_deref() == Some("Echo: suggest"))
        .await;
    assert_eq!(thread.thread.prompt_suggestion(), None);
}

/// A blank prediction, or one imitating agentZ's notice of ended tasks, offers nothing, and an
/// empty list withdraws what was offered.
#[test]
fn leaves_out_suggestions_that_are_blank_or_imitate_task_notices() {
    let mut thread = AgentThread::failed("Mock".into(), "not started");
    thread.apply_update(suggestion("Delegated task 12 (Fix login) [completed]"));
    assert_eq!(thread.prompt_suggestion(), None);
    thread.apply_update(suggestion("   "));
    assert_eq!(thread.prompt_suggestion(), None);

    thread.apply_update(suggestion("  Commit it  "));
    assert_eq!(
        thread.prompt_suggestion().map(|text| text.as_ref()),
        Some("Commit it")
    );
    thread.apply_update(acp::SessionUpdate::PromptSuggestionsUpdate(
        acp::PromptSuggestionsUpdate::new(Vec::new()),
    ));
    assert_eq!(thread.prompt_suggestion(), None);
}
