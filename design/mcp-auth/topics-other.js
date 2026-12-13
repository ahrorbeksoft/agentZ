// MCP sign-in, part 5: smaller decisions found while reading. A header and a sign-in on the
// same server, and local servers' secrets in Shared.

// 12. An Authorization header and a sign-in on the same server.
TOPICS.push({
  id: 'headers', section: 'Other decisions', title: 'Headers and a sign-in on the same server',
  size: 'wide', rec: 'A',
  ask: 'sentry has <code>Authorization: Bearer sntrys_…</code> in its headers; another server has an <code>X-Org</code> header and also asks for a sign-in. What wins, and what goes to the server?',
  now: 'Headers are sent as written with each session. Zed offers Log Out only on an HTTP server without a static Authorization header (<code>has_static_auth_header</code>), so a header means “no sign-in”. t3code notes such a server as “Uses headers” and gives it to every agent.',
  options: [
    {
      key: 'A', name: 'An Authorization header means no sign-in', from: 'Zed (has_static_auth_header), t3code’s “Uses headers”',
      desc: 'A server with an <code>Authorization</code> header is never signed in: no Authenticate, and its row stays as today. Other headers always pass through the proxy, signed in or not. Adding an Authorization header to a signed-in server asks “Log out of linear? Its header will be used instead.”',
      good: 'Zed’s rule; a token you pasted keeps working as it does now.', cost: 'A server that wants both a fixed Authorization and OAuth (rare) can’t.',
      mock: () => maPage(maSection([MA.sentry({ tags: maTag('Header'), notes: ['Uses the Authorization header set here.'] }), maRow({ name: 'acme', detail: 'https://mcp.acme.dev/mcp', tags: maTag('Header'), state: 'auth', under: maUnder('info', 'Authenticate to connect this server · X-Org is sent too', maOutlined('Authenticate')) })]), { h: 370 }),
    },
    {
      key: 'B', name: 'The sign-in wins', from: 'new',
      desc: 'When a server asks for a sign-in, agentZ authenticates even if an Authorization header is set, and the proxy drops that header in favor of its token; the form warns that the header is unused.',
      good: 'A server that moved to OAuth just works after you sign in.', cost: 'A token you set by hand silently stops being sent.',
      mock: () => maForm({ name: 'sentry', url: 'https://mcp.sentry.dev/mcp', headers: [['Authorization', 'Bearer sntrys_••••••']], h: 560, after: `<span class="row g15 sm" style="color:var(--warn)">${ic('alert', 'xs')}sentry is signed in, so this Authorization header isn’t sent.</span>` }),
    },
  ],
});

// 13. Local servers' secrets, and Shared.
const MA_GITHUB = { command: 'npx', args: '-y @modelcontextprotocol/server-github' };
TOPICS.push({
  id: 'env-secrets', section: 'Other decisions', title: 'Local servers’ secrets in Shared',
  size: 'wide', rec: 'B',
  ask: 'github is a local server with <code>GITHUB_TOKEN=ghp_…</code> in its environment. As a Shared server, that value is copied into the app’s settings and to every machine as written. Should secrets in a local server’s variables (and a remote one’s headers) be handled differently?',
  now: 'Variables and headers are plain values in <code>mcp-servers.json</code> on each machine and in the app’s settings for Shared, shown in the form. t3code lets a value be <code>${NAME}</code>, filled in from the machine’s environment (its login shell’s) when a session starts (mcpEnvironmentReferences.ts).',
  options: [
    {
      key: 'A', name: 'As today', from: 'today',
      desc: 'Values travel as written.',
      good: 'Nothing changes.', cost: 'A token in a Shared server sits in the app’s settings file and on every machine.',
      mock: () => maForm({ name: 'github', local: MA_GITHUB, crumb: 'Configure MCP Server', h: 560, headers: [['GITHUB_TOKEN', 'ghp_8f2c41d09a7e3b55c1f0']] }),
    },
    {
      key: 'B', name: '<code>${NAME}</code> filled in on each machine', from: 't3code (mcpEnvironmentReferences.ts)',
      desc: 'A value can be <code>${GITHUB_TOKEN}</code>: each machine fills it in from its own environment (the server’s login shell) when a session starts, so Shared carries only the name. The form says “Use ${NAME} to take a value from the machine’s environment.”, and a machine where it’s unset says so on the row (“GITHUB_TOKEN isn’t set on proton.”).',
      good: 'Secrets stay on the machines that have them; one Shared server works with a different token per machine.', cost: 'You set the variable on each machine (in its shell profile).',
      mock: () => `<div style="display:flex;flex-direction:column;gap:14px">${maForm({ name: 'github', local: MA_GITHUB, crumb: 'Configure MCP Server', h: 560, headers: [['GITHUB_TOKEN', '${GITHUB_TOKEN}']], pairsNote: ' Use <code>${NAME}</code> to take a value from the machine’s environment.' })}${maPage(maSection([MA.agentz(), MA.github({ tags: maTag('Shared'), editable: false, notes: ['<span class="warnc">GITHUB_TOKEN isn’t set on proton.</span>'] })]), { machine: 'proton', h: 300 })}</div>`,
    },
    {
      key: 'C', name: 'Secret values kept per machine', from: 'new',
      desc: 'A variable or header can be marked secret (a lock in the form): it’s masked, kept only in the machine’s server data (0600), and Shared carries the name with an empty value that each machine fills in on its own page.',
      good: 'Secrets never enter the app’s settings; entered in agentZ, not a shell profile.', cost: 'A new field state and a per-machine value to fill in on each machine.',
      mock: () => `<div style="display:flex;flex-direction:column;gap:14px">${maForm({ name: 'github', local: MA_GITHUB, crumb: 'Configure MCP Server', h: 560, headers: [['GITHUB_TOKEN', '••••••••••••']], pairsNote: ' A locked value stays on this machine.' })}${maPage(maSection([MA.agentz(), MA.github({ tags: maTag('Shared'), editable: false, notes: [`<span class="row g15">${ic('lock', 'xs')}GITHUB_TOKEN is set on This Mac, not on proton</span>`] })]), { machine: 'This Mac', h: 300 })}</div>`,
    },
  ],
});
