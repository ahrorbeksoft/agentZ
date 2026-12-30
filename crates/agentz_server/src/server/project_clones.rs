//! Clone and Move: a project's repository cloned to this machine and added, for a thread that
//! moves here (`Request::CloneProject`).

use std::path::PathBuf;

use agentz_protocol::Response;
use anyhow::{Result, anyhow};
use projects::ProjectId;

use super::{ClientId, Server};
use crate::cloning;

impl Server {
    /// Clones the repository into `path` and adds it as a project.
    pub(super) fn clone_project(&mut self, client: ClientId, id: u64, url: String, path: PathBuf) {
        if !self.client_is_app(client) {
            let error = anyhow!("only the app clones projects");
            return self.respond(client, id, Err(error));
        }
        self.clone_project_then(url, path, move |server, result| {
            server.respond(client, id, result.map(Response::ProjectAdded));
        });
    }

    /// Clones the repository and adds it, for the app or a tool, then says what came of it.
    pub(super) fn clone_project_then(
        &mut self,
        url: String,
        path: PathBuf,
        done: impl FnOnce(&mut Server, Result<ProjectId>) + Send + 'static,
    ) {
        let path: PathBuf = crate::directories::expand_home(&path)
            .components()
            .collect();
        // Asked by two apps, or again by one that lost its connection.
        if !self.cloning.insert(path.clone()) {
            let error = anyhow!("{} is being cloned already.", path.display());
            return done(self, Err(error));
        }
        let url = agentz_protocol::thread_move::without_login(&url);
        self.spawn_then(
            async move {
                let cloned = cloning::clone(&url, &path).await;
                (path, cloned)
            },
            move |server, (path, cloned)| {
                server.cloning.remove(&path);
                let result = cloned.map(|()| {
                    let project_id = server.projects.add_project(path);
                    server.refresh_repositories();
                    project_id
                });
                done(server, result);
            },
        );
    }
}
