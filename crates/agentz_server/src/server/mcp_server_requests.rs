//! Adding, changing and deleting agentZ's MCP servers ([`crate::mcp_servers`]).

use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};

use super::Server;
use crate::mcp_servers;

impl Server {
    pub(super) fn mcp_server_request(&mut self, request: Request) -> Result<Response> {
        let data_dir = self.data_dir.clone();
        match request {
            Request::SaveMcpServer {
                replacing,
                mut server,
            } => {
                self.complete_mcp_server(replacing.as_deref(), &mut server)?;
                let name = server.name.trim().to_string();
                mcp_servers::save_server(
                    &data_dir,
                    &mut self.mcp_servers,
                    replacing.as_deref(),
                    server,
                )?;
                // A changed name, URL or Authorization header ends its sign-in, and the
                // saved server is probed for whether it asks for one.
                self.mcp_servers_changed(replacing.as_deref(), Some(name));
            }
            Request::DeleteMcpServer(name) => {
                mcp_servers::delete_server(&data_dir, &mut self.mcp_servers, &name)?;
                self.mcp_server_removed(&name);
            }
            Request::SetMcpServerEnabled { name, enabled } => {
                mcp_servers::change(&data_dir, &mut self.mcp_servers, &name, |server| {
                    server.enabled = enabled
                })?;
                self.mcp_server_toggled(&name);
            }
            Request::SetMcpServerKeptOff { name, kept_off } => {
                mcp_servers::change(&data_dir, &mut self.mcp_servers, &name, |server| {
                    server.kept_off = kept_off
                })?;
                self.mcp_server_toggled(&name);
            }
            _ => return Err(anyhow!("not an MCP server request")),
        }
        Ok(Response::Ok)
    }

    /// `mcp_servers` is private; catalog tests inject servers with marker values.
    #[cfg(test)]
    pub(crate) fn set_mcp_servers(
        &mut self,
        servers: Vec<agentz_protocol::mcp_servers::McpServer>,
    ) {
        self.mcp_servers = servers;
    }
}
