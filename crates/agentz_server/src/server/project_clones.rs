//! Clone and Move: a project's repository cloned to this machine and added, for a thread that
//! moves here (`Request::CloneProject`).

use std::path::PathBuf;

use agentz_protocol::Response;
use anyhow::anyhow;

use super::{ClientId, Server};
use crate::cloning;

impl Server {
    /// Clones the repository into `path` and adds it as a project.
    pub(super) fn clone_project(&mut self, client: ClientId, id: u64, url: String, path: PathBuf) {
        if !self.client_is_app(client) {
            let error = anyhow!("only the app clones projects");
            return self.respond(client, id, Err(error));
        }
        let path: PathBuf = crate::directories::expand_home(&path)
            .components()
            .collect();
        // Asked by two apps, or again by one that lost its connection.
        if !self.cloning.insert(path.clone()) {
            let error = anyhow!("{} is being cloned already.", path.display());
            return self.respond(client, id, Err(error));
        }
        let url = agentz_protocol::thread_move::without_login(&url);
        self.spawn_then(
            async move {
                let cloned = cloning::clone(&url, &path).await;
                (path, cloned)
            },
            move |server, (path, cloned)| {
                server.cloning.remove(&path);
                let response = cloned.map(|()| {
                    let project_id = server.projects.add_project(path);
                    server.refresh_repositories();
                    Response::ProjectAdded(project_id)
                });
                server.respond(client, id, response);
            },
        );
    }
}
