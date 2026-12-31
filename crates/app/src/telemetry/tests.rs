use std::sync::Mutex;

use futures::AsyncReadExt as _;
use gpui::TestAppContext;
use http_client::{AsyncBody, FakeHttpClient, Response};
use serde_json::{Value, json};

use super::*;

/// What the server got, and the status it answers with.
struct Server {
    reports: Arc<Mutex<Vec<Value>>>,
    status: Arc<Mutex<u16>>,
}

impl Server {
    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut self.reports.lock().unwrap())
    }
}

fn start_for_test(cx: &mut TestAppContext) -> (Server, Entity<Telemetry>, tempfile::TempDir) {
    let server = Server {
        reports: Arc::default(),
        status: Arc::new(Mutex::new(200)),
    };
    let http = FakeHttpClient::create({
        let reports = server.reports.clone();
        let status = server.status.clone();
        move |request| {
            let reports = reports.clone();
            let status = *status.lock().unwrap();
            async move {
                assert_eq!(request.uri().path(), "/api/telemetry");
                let mut body = Vec::new();
                request.into_body().read_to_end(&mut body).await?;
                reports.lock().unwrap().push(serde_json::from_slice(&body)?);
                Ok(Response::builder()
                    .status(status)
                    .body(AsyncBody::from("{}"))?)
            }
        }
    });
    let folder = tempfile::tempdir().expect("a temporary folder");
    let telemetry = cx.update(|cx| {
        crate::init_for_test(cx);
        let api = AccountApi::with_base_url(http, DEFAULT_ACCOUNT_BASE_URL);
        start(api, folder.path().join("telemetry.json"), cx);
        global(cx).expect("telemetry")
    });
    (server, telemetry, folder)
}

fn an_hour_later(cx: &mut TestAppContext) {
    cx.executor().advance_clock(REPORT_INTERVAL);
    cx.run_until_parked();
}

#[gpui::test]
fn a_day_is_reported_whole_until_the_server_has_it(cx: &mut TestAppContext) {
    let (server, telemetry, _folder) = start_for_test(cx);
    cx.update(window_activated);
    cx.run_until_parked();
    let first = server.take();
    let [first] = first.as_slice() else {
        panic!("one report: {first:?}")
    };
    let install = first["install"].as_str().expect("an install id");
    assert_eq!(install.len(), 32);
    assert_eq!(first["days"][0]["messages"], json!({}));

    // In front again the same day, there's nothing new to say.
    cx.update(window_activated);
    an_hour_later(cx);
    assert_eq!(server.take(), Vec::<Value>::new());

    *server.status.lock().unwrap() = 503;
    telemetry.update(cx, |telemetry, cx| {
        telemetry.count_message("codex-acp".into(), cx);
        telemetry.count_message("codex-acp".into(), cx);
    });
    an_hour_later(cx);
    *server.status.lock().unwrap() = 200;
    an_hour_later(cx);
    let reports = server.take();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0], reports[1]);
    assert_eq!(reports[1]["install"], install);
    assert_eq!(reports[1]["days"][0]["messages"], json!({"codex-acp": 2}));
    an_hour_later(cx);
    assert_eq!(server.take(), Vec::<Value>::new());
}

#[gpui::test]
fn turned_off_it_forgets_the_install_and_sends_nothing(cx: &mut TestAppContext) {
    let (server, telemetry, folder) = start_for_test(cx);
    cx.update(window_activated);
    cx.run_until_parked();
    let before = server.take()[0]["install"].clone();

    let share = |on: bool, cx: &mut TestAppContext| {
        cx.update(|cx| {
            AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(|settings| settings.share_usage = on, cx)
            })
        });
        cx.run_until_parked();
    };
    share(false, cx);
    let kept = std::fs::read(folder.path().join("telemetry.json")).expect("the file");
    assert_eq!(
        serde_json::from_slice::<Kept>(&kept).unwrap(),
        Kept::default()
    );
    cx.update(window_activated);
    telemetry.update(cx, |telemetry, cx| {
        telemetry.count_message("codex-acp".into(), cx)
    });
    an_hour_later(cx);
    assert_eq!(server.take(), Vec::<Value>::new());

    share(true, cx);
    cx.update(window_activated);
    cx.run_until_parked();
    assert_ne!(server.take()[0]["install"], before);
}
