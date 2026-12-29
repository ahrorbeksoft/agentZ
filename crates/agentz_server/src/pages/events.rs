//! What open pages hear while they're shown (`/events`, SSE): publishes, picks, deletions,
//! other machines coming and going, and the app's theme. Each page keeps a stream open for as
//! long as it's looked at, so ending one with its browser matters.

use agentz_protocol::artifacts::ArtifactId;
use anyhow::Result;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::broadcast::error::RecvError;

use super::{Pages, Reading, Writing, picture_link};

/// Something an open page should hear of.
#[derive(Clone, Debug)]
pub(crate) enum PageEvent {
    /// Published again, or its picks changed; `machine` is `None` for this one, else the
    /// other's name in the app.
    Artifact {
        machine: Option<String>,
        id: ArtifactId,
    },
    Deleted {
        machine: Option<String>,
        id: ArtifactId,
    },
    /// Which other machines the app reaches changed.
    Machines,
    Theme,
}

impl PageEvent {
    fn json(self, pages: &Pages) -> Value {
        match self {
            PageEvent::Artifact { machine, id } => {
                json!({"type": "artifact", "machine": machine, "id": id.0})
            }
            PageEvent::Deleted { machine, id } => {
                json!({"type": "deleted", "machine": machine, "id": id.0})
            }
            PageEvent::Machines => json!({"type": "machines"}),
            PageEvent::Theme => {
                let theme = pages.theme();
                json!({
                    "type": "theme",
                    "dark": theme.dark,
                    "variables": theme.variables,
                    "picture": picture_link(pages, &theme),
                    "chats": theme.chats,
                })
            }
        }
    }
}

/// The events stream: one `data:` line per [`PageEvent`], until the browser goes.
pub(super) async fn stream(
    reader: &mut Reading,
    writing: &mut Writing,
    pages: &Pages,
) -> Result<()> {
    let headers = b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-store\r\nconnection: close\r\n\r\n";
    writing.write_all(headers).await?;
    let mut events = pages.events.subscribe();
    // A page doesn't listen while it's hidden, and the theme may have changed meanwhile.
    let mut event = PageEvent::Theme;
    let mut nothing_more = [0; 1];
    loop {
        let data = event.json(pages);
        writing
            .write_all(format!("data: {data}\n\n").as_bytes())
            .await?;
        writing.flush().await?;
        event = loop {
            tokio::select! {
                // A browser sends nothing after its request, so this ends when it goes. A
                // write would tell only with the second event after that, which may be days.
                _ = reader.read(&mut nothing_more) => return Ok(()),
                received = events.recv() => match received {
                    Ok(event) => break event,
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return Ok(()),
                },
            }
        };
    }
}
