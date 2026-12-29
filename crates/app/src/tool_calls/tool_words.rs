//! A tool's name as the words of a row: `create_issue` is "Created issue", "Creating issue"
//! while it runs and "Create issue" when it didn't (`design/small-and-wide`, topic 9 A).

use ui::utils::capitalize;

use super::row_parts::CallState;

/// Verbs that don't follow the rules, as an order, while it runs and once it's done.
const IRREGULAR: &[(&str, &str, &str, &str)] = &[
    ("backup", "Back up", "Backing up", "Backed up"),
    ("begin", "Begin", "Beginning", "Began"),
    ("build", "Build", "Building", "Built"),
    ("cancel", "Cancel", "Cancelling", "Cancelled"),
    ("commit", "Commit", "Committing", "Committed"),
    ("drag", "Drag", "Dragging", "Dragged"),
    ("draw", "Draw", "Drawing", "Drew"),
    // A tool that executes says what ran, as a command's row does.
    ("exec", "Run", "Running", "Ran"),
    ("execute", "Run", "Running", "Ran"),
    ("find", "Find", "Finding", "Found"),
    ("format", "Format", "Formatting", "Formatted"),
    ("get", "Get", "Getting", "Got"),
    ("give", "Give", "Giving", "Gave"),
    ("grep", "Grep", "Grepping", "Grepped"),
    ("log", "Log", "Logging", "Logged"),
    ("lookup", "Look up", "Looking up", "Looked up"),
    ("make", "Make", "Making", "Made"),
    ("plan", "Plan", "Planning", "Planned"),
    ("put", "Put", "Putting", "Put"),
    ("read", "Read", "Reading", "Read"),
    ("rebuild", "Rebuild", "Rebuilding", "Rebuilt"),
    ("rerun", "Rerun", "Rerunning", "Reran"),
    ("reset", "Reset", "Resetting", "Reset"),
    ("run", "Run", "Running", "Ran"),
    ("scan", "Scan", "Scanning", "Scanned"),
    ("send", "Send", "Sending", "Sent"),
    ("set", "Set", "Setting", "Set"),
    ("stop", "Stop", "Stopping", "Stopped"),
    ("submit", "Submit", "Submitting", "Submitted"),
    ("sync", "Sync", "Syncing", "Synced"),
    ("tag", "Tag", "Tagging", "Tagged"),
    ("take", "Take", "Taking", "Took"),
    ("transfer", "Transfer", "Transferring", "Transferred"),
    ("undo", "Undo", "Undoing", "Undid"),
    ("write", "Write", "Writing", "Wrote"),
];

/// Verbs that do.
const REGULAR: &[&str] = &[
    "accept",
    "activate",
    "add",
    "analyze",
    "append",
    "apply",
    "approve",
    "archive",
    "ask",
    "assign",
    "attach",
    "authenticate",
    "authorize",
    "batch",
    "block",
    "call",
    "capture",
    "change",
    "check",
    "clear",
    "click",
    "clone",
    "close",
    "comment",
    "compare",
    "complete",
    "compute",
    "configure",
    "connect",
    "convert",
    "copy",
    "count",
    "create",
    "deactivate",
    "define",
    "delete",
    "deploy",
    "describe",
    "destroy",
    "detect",
    "diff",
    "disable",
    "dismiss",
    "download",
    "draft",
    "duplicate",
    "edit",
    "enable",
    "encode",
    "end",
    "estimate",
    "evaluate",
    "expand",
    "export",
    "extract",
    "fetch",
    "fill",
    "filter",
    "finish",
    "fork",
    "generate",
    "handle",
    "hover",
    "import",
    "index",
    "insert",
    "inspect",
    "install",
    "invite",
    "invoke",
    "join",
    "kill",
    "label",
    "launch",
    "link",
    "list",
    "load",
    "lock",
    "mark",
    "match",
    "merge",
    "message",
    "migrate",
    "modify",
    "monitor",
    "move",
    "navigate",
    "notify",
    "open",
    "pause",
    "ping",
    "play",
    "post",
    "press",
    "preview",
    "print",
    "process",
    "provision",
    "publish",
    "pull",
    "purge",
    "push",
    "query",
    "rebase",
    "record",
    "refresh",
    "register",
    "remove",
    "rename",
    "render",
    "reopen",
    "replace",
    "reply",
    "report",
    "request",
    "resize",
    "resolve",
    "restart",
    "restore",
    "resume",
    "retrieve",
    "retry",
    "revert",
    "review",
    "revoke",
    "rotate",
    "save",
    "schedule",
    "scrape",
    "scroll",
    "search",
    "select",
    "share",
    "show",
    "sign",
    "sort",
    "start",
    "store",
    "subscribe",
    "suggest",
    "summarize",
    "test",
    "toggle",
    "track",
    "transform",
    "transition",
    "translate",
    "trigger",
    "type",
    "unarchive",
    "unassign",
    "uninstall",
    "unlink",
    "unlock",
    "unsubscribe",
    "update",
    "upgrade",
    "upload",
    "upsert",
    "use",
    "validate",
    "verify",
    "view",
    "wait",
    "watch",
];

/// Words of a name that are letters, not words.
const ACRONYMS: &[&str] = &[
    "ai", "api", "ast", "ci", "cpu", "css", "csv", "d1", "dns", "dom", "gpu", "html", "http", "id",
    "ip", "json", "kv", "llm", "mcp", "npm", "pdf", "pr", "qr", "r2", "sdk", "sha", "sms", "sql",
    "ssh", "ssl", "svg", "ui", "uri", "url", "vm", "xml",
];

/// A tool's name in words, by how the call went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ToolPhrase {
    verbs: [String; 3],
    /// What follows its verb: "issue" of `create_issue`.
    pub(super) rest: String,
    /// The verb is the tool's own, not "Used".
    has_verb: bool,
    searches: bool,
}

impl ToolPhrase {
    /// `server` is the MCP server's name, which some tools' names repeat (`slack_send_message`).
    pub(super) fn of(tool: &str, server: &str) -> Self {
        let server: Vec<String> = words_of(server);
        let mut words = words_of(tool);
        let is_prefix = |word: &str| server.iter().any(|name| name == word) || word == "browser";
        while words.len() > 1 && is_prefix(&words[0]) {
            words.remove(0);
        }
        while words.len() > 1 && words.last().is_some_and(|word| server.contains(word)) {
            words.pop();
        }
        // `query` alone names what it runs.
        if words == ["query"] {
            words.insert(0, "run".to_string());
        }
        // Some names have their verb second: `web_search`, `CronCreate`.
        if words.len() > 1 && conjugated(&words[0]).is_none() && conjugated(&words[1]).is_some() {
            words.swap(0, 1);
        }
        let verbs = words.first().and_then(|word| conjugated(word));
        let has_verb = verbs.is_some();
        let searches = words.first().is_some_and(|word| word == "search");
        let rest = &words[usize::from(has_verb).min(words.len())..];
        Self {
            verbs: verbs.unwrap_or_else(|| ["Use", "Using", "Used"].map(str::to_string)),
            rest: rest
                .iter()
                .map(|word| spelled(word))
                .collect::<Vec<_>>()
                .join(" "),
            has_verb,
            searches,
        }
    }

    fn verb(&self, state: CallState) -> &str {
        match state {
            CallState::Failed => &self.verbs[0],
            CallState::Running => &self.verbs[1],
            CallState::Done => &self.verbs[2],
        }
    }

    /// "Created issue"; a tool named by its verb alone, with nothing it acted on to follow,
    /// is one used ("Used search").
    pub(super) fn words(&self, state: CallState, has_subject: bool) -> String {
        let verb = self.verb(state);
        if !self.rest.is_empty() {
            return format!("{verb} {}", self.rest);
        }
        if self.has_verb && !has_subject {
            let used = match state {
                CallState::Failed => "Use",
                CallState::Running => "Using",
                CallState::Done => "Used",
            };
            return format!("{used} {}", self.verbs[0].to_lowercase());
        }
        if self.searches {
            return format!("{verb} for");
        }
        verb.to_string()
    }

    /// What it lists, when it names things ("issues" of `list_issues`).
    pub(super) fn plural(&self) -> Option<&str> {
        let last = self.rest.rsplit(' ').next()?;
        (last.len() > 3 && is_plural(last)).then_some(last)
    }

    pub(super) fn searches(&self) -> bool {
        self.searches
    }
}

/// Whether a word names several things: "issues", but not "status" or "access".
pub(super) fn is_plural(word: &str) -> bool {
    word.ends_with('s') && !word.ends_with("ss") && !word.ends_with("us")
}

/// A name's words, lowercase: `create_issue`, `create-issue` and `CreateIssue` are all
/// "create", "issue".
pub(super) fn words_of(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut previous_lower = false;
    let characters: Vec<char> = name.chars().collect();
    let is_lower = |at: usize| characters.get(at).is_some_and(|next| next.is_lowercase());
    for (at, character) in characters.iter().copied().enumerate() {
        if !character.is_alphanumeric() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            previous_lower = false;
            continue;
        }
        let ends_acronym = character.is_uppercase()
            && !word.is_empty()
            && is_lower(at + 1)
            // "PRs" is one word.
            && !(characters[at + 1] == 's' && !is_lower(at + 2));
        if !word.is_empty() && character.is_uppercase() && (previous_lower || ends_acronym) {
            words.push(std::mem::take(&mut word));
        }
        previous_lower = character.is_lowercase() || character.is_ascii_digit();
        word.extend(character.to_lowercase());
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Whether `word` starts a tool's name as its verb.
pub(super) fn is_verb(word: &str) -> bool {
    conjugated(word).is_some()
}

fn spelled(word: &str) -> String {
    if ACRONYMS.contains(&word) {
        return word.to_uppercase();
    }
    match word.strip_suffix('s') {
        Some(one) if one.len() > 1 && ACRONYMS.contains(&one) => {
            format!("{}s", one.to_uppercase())
        }
        _ => word.to_string(),
    }
}

fn conjugated(word: &str) -> Option<[String; 3]> {
    if let Some((_, base, present, past)) = IRREGULAR.iter().find(|(verb, ..)| *verb == word) {
        return Some([base, present, past].map(|verb| verb.to_string()));
    }
    REGULAR.contains(&word).then(|| {
        let base = capitalize(word);
        let (present, past) = if let Some(stem) = base.strip_suffix('e') {
            (format!("{stem}ing"), format!("{base}d"))
        } else if let Some(stem) = base
            .strip_suffix('y')
            .filter(|stem| !stem.ends_with(['a', 'e', 'o', 'u']))
        {
            (format!("{base}ing"), format!("{stem}ied"))
        } else {
            (format!("{base}ing"), format!("{base}ed"))
        };
        [base, present, past]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(tool: &str, server: &str) -> String {
        ToolPhrase::of(tool, server).words(CallState::Done, true)
    }

    #[test]
    fn a_tools_name_reads_as_what_it_did() {
        for (tool, server, words) in [
            ("create_issue", "linear", "Created issue"),
            ("list-pull-requests", "github", "Listed pull requests"),
            ("getDeploymentLogs", "vercel", "Got deployment logs"),
            ("query", "postgres", "Ran query"),
            ("execute_sql", "supabase", "Ran SQL"),
            ("slack_send_message", "slack", "Sent message"),
            ("browser_navigate", "playwright", "Navigated"),
            ("notion-search", "claude.ai Notion", "Searched for"),
            ("web_search_exa", "exa", "Searched web"),
            ("resolve-library-id", "context7", "Resolved library ID"),
            ("CronCreate", "", "Created cron"),
            ("ScheduleWakeup", "", "Scheduled wakeup"),
            ("copy_dns_records", "", "Copied DNS records"),
            ("d1_studio", "cloudflare-mcp", "Used D1 studio"),
            ("docs", "cloudflare-mcp", "Used docs"),
            ("list_PRs", "github", "Listed PRs"),
            ("transfer_issue", "github", "Transferred issue"),
            ("format_code", "", "Formatted code"),
            ("backup_database", "", "Backed up database"),
        ] {
            assert_eq!(done(tool, server), words, "{tool}");
        }
    }

    #[test]
    fn it_says_how_the_call_went() {
        let phrase = ToolPhrase::of("create_issue", "linear");
        assert_eq!(phrase.words(CallState::Running, true), "Creating issue");
        assert_eq!(phrase.words(CallState::Failed, true), "Create issue");
        // Nothing to follow the verb: the tool was used.
        let search = ToolPhrase::of("search", "cloudflare-mcp");
        assert_eq!(search.words(CallState::Done, false), "Used search");
        assert_eq!(search.words(CallState::Running, true), "Searching for");
    }

    #[test]
    fn it_knows_what_it_lists() {
        assert_eq!(
            ToolPhrase::of("list_issues", "linear").plural(),
            Some("issues")
        );
        assert_eq!(ToolPhrase::of("get_status", "linear").plural(), None);
        assert_eq!(ToolPhrase::of("create_issue", "linear").plural(), None);
    }
}
