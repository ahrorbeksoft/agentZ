//! What the user sends while a server hands off.

use agentz_protocol::PromptPart;

use super::*;

/// A new server that starts, or with `fails` gives up, once `go_on` is there.
fn slow_server(folder: &Path, go_on: &Path, fails: bool) -> std::path::PathBuf {
    let path = folder.join(if fails { "fails" } else { "starts" });
    let then = if fails {
        "exit 1".to_string()
    } else {
        format!("exec '{}' \"$@\"", env!("CARGO_BIN_EXE_agentz-server"))
    };
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\ntouch '{started}'\ntries=0\n\
             while [ ! -e '{go_on}' ] && [ $tries -lt 1200 ]; do\n\
             sleep 0.05\ntries=$((tries + 1))\ndone\n{then}\n",
            started = go_on.with_extension("started").display(),
            go_on = go_on.display(),
        ),
    )
    .expect("a script");
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");
    path
}

/// The new server has read what the old one kept, so a message that comes meanwhile isn't
/// answered as sent, only to go with the old one: the app sends it to the new one by itself. If
/// that doesn't take over, the old one goes on with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_during_a_handoff_isnt_lost() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let old_pid = connection.welcome().pid;
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    prompt(&connection, thread, "permission").await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.state.permission_requests.is_empty()
    })
    .await;

    for fails in [true, false] {
        let go_on = project_dir.path().join(format!("go-on-{fails}"));
        let hand_off = connection.request(Request::HandOff {
            stop_running_turns: false,
            executable: Some(slow_server(project_dir.path(), &go_on, fails)),
        });
        let started = go_on.with_extension("started");
        let deadline = Instant::now() + TIMEOUT;
        while !started.exists() {
            assert!(Instant::now() < deadline, "no new server");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let queued = connection.request(Request::QueueMessage {
            connection: thread,
            prompt: PromptPart::text(if fails { "one" } else { "two" }),
            message_id: None,
        });
        // Answered after the message would have been.
        connection.request(Request::Ping).await.expect("answers");
        std::fs::write(&go_on, "").expect("goes on");
        let (hand_off, queued) = futures::join!(hand_off, queued);
        assert_eq!(hand_off.is_err(), fails, "{hand_off:?}");
        assert_eq!(queued.is_ok(), fails, "{queued:?}");
    }

    let connection = wait_for_new_server(&socket, old_pid).await;
    let Response::Thread(window) = connection
        .request(Request::SubscribeThread(thread))
        .await
        .expect("subscribes")
    else {
        panic!("expected the thread");
    };
    let queued: Vec<_> = window
        .into_view()
        .state
        .queued_messages
        .iter()
        .map(|message| message.prompt.clone())
        .collect();
    assert_eq!(queued, [PromptPart::text("one")]);
    shut_down(connection, &socket).await;
}
