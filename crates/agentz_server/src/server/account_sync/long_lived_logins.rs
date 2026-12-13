//! Claude's long-lived login for an account's other machines (design/account-sync, topic 2,
//! the user's note: make it by itself). The first time a Claude account syncs, agentZ runs
//! `claude setup-token` in the account's folder, in a terminal as it runs terminal logins
//! ([`TerminalKey::LongLivedLogin`]): Claude's approval in the browser is the only step left to
//! the user. Once it exits, the token it printed is kept in the account's folder (mode 0600)
//! and serves every machine the account syncs to.

use std::collections::HashMap;
use std::path::PathBuf;

use agentz_protocol::account_sync::LongLivedLogin;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::{AgentCommand, AgentId};
use agentz_protocol::terminal::TerminalKey;
use anyhow::{Context as _, Result};
use util::ResultExt as _;

use crate::accounts::{self, TokenLogin};
use crate::server::Server;
use crate::terminals::{TerminalSize, TerminalSpawn};

impl Server {
    /// Runs the agent's command that makes the account's long-lived login, unless it runs.
    pub(in crate::server) fn make_long_lived_login(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
    ) -> Result<()> {
        let (description, home, logs_in_with_key) = self.syncing_account(agent_id, account)?;
        let token_login = description
            .login_sync
            .token_login(logs_in_with_key)
            .with_context(|| {
                format!(
                    "{} needs no long-lived login to sync.",
                    self.agent_name(agent_id)
                )
            })?
            .clone();
        let key = TerminalKey::LongLivedLogin {
            agent_id: agent_id.clone(),
            account,
        };
        if self
            .terminals
            .running
            .get(&key)
            .is_some_and(|running| running.terminal.exit().is_none())
        {
            return Ok(());
        }
        self.close_terminal(&key);
        self.set_long_lived_login(agent_id, account, LongLivedLogin::Running);
        let command = self.agent_command(agent_id, Some(account), true);
        let agent_id = agent_id.clone();
        self.spawn_then(command, move |server, command: Result<AgentCommand>| {
            let started = command.and_then(|command| {
                server.start_long_lived_terminal(key, &token_login, command, home)
            });
            if let Err(error) = started {
                server.set_long_lived_login(
                    &agent_id,
                    account,
                    LongLivedLogin::Failed(format!("{error:#}")),
                );
            }
        });
        Ok(())
    }

    fn start_long_lived_terminal(
        &mut self,
        key: TerminalKey,
        token_login: &TokenLogin,
        command: AgentCommand,
        home: PathBuf,
    ) -> Result<()> {
        let args: Vec<String> = if token_login.program.is_none() && token_login.after_agent_args {
            command
                .args
                .iter()
                .chain(&token_login.args)
                .cloned()
                .collect()
        } else {
            token_login.args.clone()
        };
        let program = token_login
            .program
            .clone()
            .unwrap_or_else(|| command.path.to_string_lossy().into_owned());
        let env: HashMap<String, String> = command.env.into_iter().collect();
        let removed: Vec<String> = command
            .env_remove
            .into_iter()
            .filter(|variable| !env.contains_key(variable))
            .collect();
        #[cfg(unix)]
        let (program, env_remove) = (
            crate::terminals::without_variables(program, args, removed),
            Vec::new(),
        );
        #[cfg(windows)]
        let (program, env_remove) = ((program, args), removed);
        self.start_terminal(
            key,
            TerminalSpawn {
                program: Some(program),
                cwd: home,
                env,
                env_remove,
            },
            TerminalSize::default(),
        )
    }

    /// The long-lived login's terminal exited: the token it printed is kept and the terminal
    /// closes, or it stays to show why there's none.
    pub(in crate::server) fn long_lived_login_ended(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        succeeded: bool,
    ) {
        let running = self
            .accounts
            .get(agent_id)
            .account(account)
            .is_some_and(|found| found.long_lived_login == LongLivedLogin::Running);
        if !running {
            return;
        }
        let key = TerminalKey::LongLivedLogin {
            agent_id: agent_id.clone(),
            account,
        };
        let Some(text) = self
            .terminals
            .running
            .get(&key)
            .map(|running| running.terminal.text())
        else {
            return;
        };
        let kept = (|| {
            anyhow::ensure!(succeeded, "It stopped before the login was made.");
            let (description, home, logs_in_with_key) = self.syncing_account(agent_id, account)?;
            let prefix = description
                .login_sync
                .token_login(logs_in_with_key)
                .context("It needs no long-lived login.")?
                .prefix
                .clone();
            let token = accounts::find_token(&text, &prefix)
                .context("It ended without printing a token.")?;
            accounts::store_long_lived_token(&home, &token)
        })();
        match kept {
            Ok(()) => {
                self.close_terminal(&key);
                self.set_long_lived_login(agent_id, account, LongLivedLogin::Idle);
                self.note_login_change(agent_id, account).log_err();
            }
            Err(error) => self.set_long_lived_login(
                agent_id,
                account,
                LongLivedLogin::Failed(format!("{error:#}")),
            ),
        }
    }

    fn set_long_lived_login(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        state: LongLivedLogin,
    ) {
        self.accounts.update(agent_id, |accounts| {
            if let Some(found) = accounts.account_mut(account) {
                found.long_lived_login = state;
            }
        });
    }

    /// A terminal making a long-lived login isn't handed to the next server, so none runs
    /// once it starts.
    pub(super) fn forget_long_lived_logins_in_progress(&mut self) {
        let running: Vec<(AgentId, AccountId)> = self
            .accounts
            .all()
            .iter()
            .flat_map(|(agent_id, accounts)| {
                accounts
                    .accounts
                    .iter()
                    .filter(|found| found.long_lived_login == LongLivedLogin::Running)
                    .map(move |found| (agent_id.clone(), found.id))
            })
            .collect();
        for (agent_id, account) in running {
            self.set_long_lived_login(
                &agent_id,
                account,
                LongLivedLogin::Failed("agentZ's server restarted before it was made.".into()),
            );
        }
    }
}
