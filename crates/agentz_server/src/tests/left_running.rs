//! What agents leave running, as the server's threads end: real processes on Linux, where
//! every one can be read.

use super::*;

/// Whether the process runs: one that ended but that nobody waited for doesn't.
pub(super) fn runs(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, fields)| !fields.trim_start().starts_with(['Z', 'X']))
    })
}

/// An idle agent whose dev server listens isn't stopped by its timeout, which would end the
/// server, though nobody has the app open to have read which listen. Archived, the thread is
/// done with it, and both end.
#[tokio::test(flavor = "multi_thread")]
async fn a_dev_server_keeps_its_idle_agent_until_the_thread_is_archived() {
    let Some(command) = mock_agent() else {
        return;
    };
    let python = command.path.to_string_lossy().into_owned();
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        executable: "/usr/bin/true".into(),
        socket: data_dir.path().join("server.sock"),
    };
    let Some(server) = TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .prompt_and_wait(
            thread_id,
            &format!("leave-running exec {python} -m http.server 0 --bind 127.0.0.1"),
        )
        .await;
    let dev_server: u32 = agent_text(client.thread(connection))
        .trim_start_matches("Left running: ")
        .trim_end_matches('.')
        .parse()
        .expect("its id");
    // It listens once its socket is in the kernel's table, under one of its descriptors.
    eventually("the server listens", || {
        let listening = std::fs::read_to_string("/proc/net/tcp").unwrap_or_default();
        let inodes: Vec<&str> = listening
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>())
            .filter(|fields| fields.get(3) == Some(&"0A"))
            .filter_map(|fields| fields.get(9).copied())
            .collect();
        std::fs::read_dir(format!("/proc/{dev_server}/fd")).is_ok_and(|descriptors| {
            descriptors.flatten().any(|descriptor| {
                std::fs::read_link(descriptor.path()).is_ok_and(|link| {
                    inodes
                        .iter()
                        .any(|inode| link.to_string_lossy() == format!("socket:[{inode}]"))
                })
            })
        })
    })
    .await;
    client.ok(Request::UnsubscribeThread(connection)).await;

    let timeout = Duration::from_secs(31 * 60);
    server
        .handle
        .on_server(move |server| server.idle_for(thread_id, timeout))
        .await;
    // Kept, it's asked about again after another timeout.
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let (idle, agent) = server
            .handle
            .on_server(move |server| (server.idle_time(thread_id), server.agent_pid(thread_id)))
            .await;
        assert!(agent.is_some(), "the agent was stopped");
        if idle.is_some_and(|idle| idle < timeout) {
            break;
        }
        assert!(Instant::now() < deadline, "nothing was decided");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(runs(dev_server));

    client.ok(Request::ArchiveThread(thread_id)).await;
    eventually("the archived thread's server ends", || !runs(dev_server)).await;
    let agent = server
        .handle
        .on_server(move |server| server.agent_pid(thread_id))
        .await;
    assert_eq!(agent, None);
}
