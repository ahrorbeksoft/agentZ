//! What connected apps may do with agentZ's tools (`server/connected_apps.rs`), called as the
//! network listener does once a credential let them in: what each level gets, that a call never
//! leaves its machine, what belongs to a thread or asks the user, requests made once, the
//! limits, and what's kept of it all.

use projects::ConnectedAppId;

use super::*;
use crate::server::{AppCall, AppLevel};

mod organized;
mod reading;
mod working;

/// An app the user let in.
#[derive(Clone)]
struct App {
    server: ServerHandle,
    id: ConnectedAppId,
    name: &'static str,
    access: AppLevel,
}

/// An answer as the app reads it.
#[derive(Debug, PartialEq)]
struct Answered {
    is_error: bool,
    text: String,
}

impl Answered {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("not JSON: {}", self.text))
    }
}

impl App {
    fn new(server: &TestServer, number: u128, name: &'static str, access: AppLevel) -> Self {
        Self {
            server: server.handle.clone(),
            id: ConnectedAppId(uuid::Uuid::from_u128(number)),
            name,
            access,
        }
    }

    fn reads(server: &TestServer) -> Self {
        Self::new(server, 1, "ChatGPT", AppLevel::Read)
    }

    fn works(server: &TestServer) -> Self {
        Self::new(server, 2, "Claude Code", AppLevel::Full)
    }

    /// The answer, or why there are too many calls.
    async fn try_call(&self, tool: &str, arguments: Value) -> Result<Answered, String> {
        let call = AppCall {
            app: self.id,
            name: self.name.into(),
            access: self.access,
            tool: tool.into(),
            arguments,
        };
        let answer = self.server.call_for_app(call).await?;
        Ok(Answered {
            is_error: answer["isError"].as_bool().expect("isError"),
            text: answer["content"][0]["text"]
                .as_str()
                .expect("a text")
                .to_string(),
        })
    }

    async fn call(&self, tool: &str, arguments: Value) -> Answered {
        self.try_call(tool, arguments).await.expect("not too many")
    }

    /// Calls a tool expecting it to work.
    async fn does(&self, tool: &str, arguments: Value) -> Value {
        let answer = self.call(tool, arguments).await;
        assert!(!answer.is_error, "{tool} failed: {}", answer.text);
        answer.json()
    }

    /// Calls a tool expecting a refusal, and returns its words.
    async fn is_refused(&self, tool: &str, arguments: Value) -> String {
        let answer = self.call(tool, arguments).await;
        assert!(answer.is_error, "{tool} went through: {}", answer.text);
        answer.json()["message"].as_str().expect("why").to_string()
    }
}

/// A client that keeps the server's projects, with a project.
async fn with_project(server: &TestServer) -> (TestClient, ProjectId) {
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    (client, project_id)
}
