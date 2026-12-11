//! Go To's search of what threads said (`Request::SearchMessages`), answered from
//! [`MessageIndex`] on a blocking thread, so a first read of long transcripts doesn't hold up
//! the server's loop.

use std::sync::{Arc, Mutex};

use agentz_protocol::Response;
use agentz_protocol::message_search::MessageSearch;
use anyhow::anyhow;

use super::{ClientId, Server};
use crate::message_search::MessageIndex;

impl Server {
    pub(super) fn search_messages(&mut self, client: ClientId, id: u64, search: MessageSearch) {
        let index: Arc<Mutex<MessageIndex>> = self.message_index.clone();
        let data_dir = self.data_dir.clone();
        let saver = self.transcript_saver.handle();
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut index = index
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    index.search(&data_dir, saver.as_ref(), &search)
                })
                .await
            },
            move |server, found| {
                let result = found
                    .map(Response::MessageMatches)
                    .map_err(|error| anyhow!(error).context("searching messages"));
                server.respond(client, id, result);
            },
        );
    }
}
