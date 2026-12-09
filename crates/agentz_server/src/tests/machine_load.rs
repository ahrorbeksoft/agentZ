//! The machine's load, sampled while a client subscribes.

use agentz_protocol::machine_load::MachineLoad;

use super::*;

fn last_load(client: &TestClient) -> Option<&MachineLoad> {
    client.events.iter().rev().find_map(|event| match event {
        Event::MachineLoad(load) => Some(load),
        _ => None,
    })
}

fn load_count(client: &TestClient) -> usize {
    client
        .events
        .iter()
        .filter(|event| matches!(event, Event::MachineLoad(_)))
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_machines_load_is_sampled_while_a_client_subscribes() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut first = server.connect().await;
    assert_eq!(first.ok(Request::SubscribeMachineLoad).await, Response::Ok);
    first.wait_until(|client| last_load(client).is_some()).await;
    let load = last_load(&first).expect("a sample").clone();
    assert!(load.cpu_count > 0);
    assert!(
        load.cpu_utilization
            .is_some_and(|used| (0. ..=1.).contains(&used))
    );
    assert!(load.total_memory_bytes > 0);
    assert!(load.available_memory_bytes <= load.total_memory_bytes);
    // The data folder's disk is the gauge's.
    let total = load.disk_total_bytes.expect("the data folder's disk");
    assert!(load.disk_free_bytes.is_some_and(|free| free <= total));
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        assert!(
            load.disks.iter().any(|disk| disk.total_bytes > 0),
            "local disks: {:?}",
            load.disks
        );
    }

    // Another client gets the last sample as it subscribes.
    let mut second = server.connect().await;
    assert_eq!(second.ok(Request::SubscribeMachineLoad).await, Response::Ok);
    assert!(last_load(&second).is_some());

    // Once neither subscribes, sampling stops, and its last sample is dropped: subscribing
    // again sends nothing at once, and a fresh sample soon.
    assert_eq!(
        second.ok(Request::UnsubscribeMachineLoad).await,
        Response::Ok
    );
    assert_eq!(
        first.ok(Request::UnsubscribeMachineLoad).await,
        Response::Ok
    );
    let before = load_count(&first);
    assert_eq!(first.ok(Request::SubscribeMachineLoad).await, Response::Ok);
    assert_eq!(
        load_count(&first),
        before,
        "no old sample once nobody subscribed"
    );
    first.wait_until(|client| load_count(client) > before).await;
}
