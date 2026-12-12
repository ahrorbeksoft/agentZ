# Linux verification of main

Run on Ubuntu 22.04.5 LTS x86_64 (kernel 6.8, glibc, `/bin/sh` is dash 0.5.11), Rust 1.100.0
(the pinned toolchain), against `main` at `04196a4a` and rebased on `main` before each step.
Every server, service and update test used a scratch `AGENTZ_DATA_DIR=$(mktemp -d)` and, for
installs, a scratch `HOME`; nothing touched `~/.agentz`.

## 1. Build and check

Commands:

```sh
cargo build -p app -p agentz_server
cargo fmt --all
cargo clippy -p app -p agent_thread -p projects -p registry -p releases -p text_input \
  -p agentz_protocol -p agentz_server -p agentz_client -p child_process --all-targets
GIT_CONFIG_GLOBAL=/dev/null cargo test --no-fail-fast -p app -p agent_thread -p projects \
  -p registry -p releases -p agentz_protocol -p agentz_server -p agentz_client -p child_process
```

**Passes now:** the build, fmt, clippy with no warnings, and every test (agentz_server 443 +
binary 8 + handoff 3 + restarts 1 + ssh 3 + browser 3 + agent_control 1, app 702,
agent_thread 105, agentz_protocol 95, projects 33, registry 17, agentz_client 12, releases 5,
child_process 4). The launcher's pidfd watch, subreaper and `/proc` zombie check, and the
app's updater (`crates/app/src/updates/`), compiled and passed their tests without changes.

**Fixed:**

- `workspaces/pastures.rs`, `tests.rs` (`pasture_cleanup`), `shell/modal_tests.rs`: imports
  and a test module only macOS uses warned on Linux; gated to macOS.
- `util/src/command.rs`: the Linux `Command::output` wrapper tripped `clippy.toml`'s ban on
  `smol::process::Command::output`. The ban exists for darwin's inherited pipes; Linux opens
  pipes close-on-exec atomically, so it's allowed there with that reason.
- `machine_load.rs`: `u64::from` on `statvfs` fields is a no-op on glibc (clippy's
  `useless_conversion`) but needed on other libcs; allowed on that function.
- `terminals/pty.rs` (real bug): an adopted terminal (one taken over in a handoff) never saw
  its shell end on Linux, so it showed as running forever. Its watcher asked `kill(pid, 0)`,
  which a zombie still answers; it now reads the state in `/proc/<pid>/stat` as the launcher
  already does.
- `detect/process.rs` (real bug): a program run by its `#!/bin/sh` line read as a shell, so
  such an agent wasn't detected, because Linux lists the interpreter first in its arguments
  (macOS lists the script). When the kernel named the process after the script, the
  interpreter is dropped.
- `tests/terminal_threads.rs`, `tests/spaces.rs`: the agent-detection tests run their fake
  agent with `/bin/sh -c`, and dash, unlike bash and zsh, doesn't exec a `-c` command, so the
  agent never led its process group. The tests `exec` it.
- `terminals/tests.rs`: `runs_commands_and_reports_their_output_and_exit` typed its command
  before the shell's prompt and, under load, saw the output beside the prompt; it waits for
  the prompt.

**Environment, not code:** this machine's global git config rewrites `github.com` URLs to a
proxy, which fails three tests that check a repository's canonical URL
(`repositories::tests::resolves_a_checkout`, `tests::machines::…`, `tests::turns::…`); they
pass with `GIT_CONFIG_GLOBAL=/dev/null`.

**Still open:** a user whose login shell is dash gets the same undetected `-c` agent as the
tests did (agentZ runs a thread's command with `$SHELL -l -i -c`). Rare, and fixing it would
change detection for every platform, so left as is.
