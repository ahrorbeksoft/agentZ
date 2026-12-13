// MCP sign-in, part 3: how agents use agentZ's sign-in. Whether the token goes to the agent or
// agentZ stands between them, and if it stands between, how agents reach it.

// 7. How agents receive the sign-in.
TOPICS.push({
  id: 'delivery', section: 'How agents get it', title: 'How agents use agentZ’s sign-in',
  size: 'wide', rec: 'B',
  ask: 'agentZ holds a token for linear. How do Claude, Codex and Cursor sessions use it? Access tokens usually last minutes to hours, and a session can run for days. Cursor (and any agent that takes local servers only) gets no remote server today.',
  now: '<code>mcp_servers::for_session</code> gives each <code>session/new</code> the server’s URL and headers as written; agents that don’t announce HTTP get nothing. Each agent CLI signs in by itself with its own client and keeps the token in its own folder, where agentZ never looks.',
  options: [
    {
      key: 'A', name: 'An Authorization header in each session', from: 'today’s Remote servers, with the token as a header',
      desc: 'agentZ adds <code>Authorization: Bearer &lt;token&gt;</code> to the server’s headers in each <code>session/new</code>, renewing first if the token is near its end.',
      good: 'A few lines; agents talk to the server directly.', cost: 'The token is fixed for the session’s life: when it ends (often within an hour) every call fails until the thread restarts. Agents keep it in their own config and logs. Cursor and other local-only agents still get nothing.',
      mock: () => maDiagram(`${maFlow(maServer('This Mac', 'renews, then writes the token into session/new', { w: 200 }), asArrow('headers: Bearer eyJ… (fixed)', { w: 190 }), maAgent('Claude Agent', 'keeps it for the session'), asArrow('Bearer eyJ…', { w: 100 }), maMcp())}${maFlow(maAgent('Cursor', 'local servers only'), asArrow('nothing', { color: 'del', dashed: true, w: 120 }), asBox('ban', '', '<span class="delc">no remote servers</span>', { w: 150 }))}`, { h: 250, caption: '<span class="warnc">An hour later the token ends and every linear call in a long thread fails.</span>' }),
    },
    {
      key: 'B', name: 'agentZ stands between them (a proxy)', from: 't3code’s Labs MCP gateway (McpGateway.ts, McpGatewayHttp.ts): agents reach /mcp/up/&lt;name&gt;, T3 adds the token on the last hop',
      desc: 'Agents never see linear’s token. Their session gets a server named <code>linear</code> that points at agentZ (topic 9 says how), with a credential for that session only. agentZ passes each request on to <code>mcp.linear.app</code> unchanged except for the <code>Authorization</code> header, which it fills with a token it renews before it ends, and once more on a 401. Responses and streams come back byte for byte. Local-only agents (Cursor) reach it through a local command, so they get remote servers too. <b>This is agentZ calling your own MCP server with your own sign-in, not an agent vendor’s traffic: the HTTPS exit’s rule against standing in a vendor’s TLS doesn’t apply, and vendor traffic is never touched.</b>',
      good: 'Tokens are always fresh, even in a week-long thread; nothing secret in agents’ configs or transcripts; every agent gets every server; one sign-in serves every account.', cost: 'agentZ is in the path of every MCP call (a hop on the same machine); a bug there breaks the server for every agent; more to build and test.',
      mock: () => maDiagram(`${maFlow(maAgent('Claude Agent', 'linear → agentZ', { w: 140 }), asArrow('session credential', { w: 120 }), maServer('This Mac', `adds ${maKey('Authorization: Bearer …', 'ok')}<br>renews before it ends`, { accent: true, w: 210 }), asArrow('fresh token', { color: 'ok', w: 110 }), maMcp())}${maFlow(maAgent('Cursor', 'linear as a local command', { w: 140 }), asArrow('stdio bridge', { w: 120 }), asBox('laptop', 'same proxy', 'same sign-in, same token', { w: 210 }))}`, { h: 250, caption: 'Agents never hold linear’s token; agentZ adds a fresh one on the last hop.' }),
    },
    {
      key: 'C', name: 'Hand the token to each agent’s own MCP sign-in', from: 'new',
      desc: 'agentZ writes its token where each agent CLI keeps MCP sign-ins (Claude Code’s credentials, Codex’s), so their own clients use and renew it.',
      good: 'Agents talk to the server directly with their own client.', cost: 'Breaks the rule that agentZ never touches an agent’s stored logins; every CLI stores them differently and changes it; two clients renewing one grant log each other out. Not recommended.',
      mock: () => maDiagram(maFlow(maServer('This Mac', 'writes into each CLI’s store', { w: 200 }), asArrow('copies', { color: 'del', w: 100 }), asBox('file', 'accounts/claude/1/.credentials', 'accounts/codex/2/auth…', { w: 210 }), asArrow('both renew', { color: 'del', w: 110 }), maMcp('refresh token spent twice')), { h: 200, caption: '<span class="delc">Against AGENTS.md: agentZ never reads, writes or renews an agent’s stored login.</span>' }),
    },
  ],
});

// 8. How agents reach agentZ's proxy.
TOPICS.push({
  id: 'proxy-shape', section: 'How agents get it', title: 'How agents reach agentZ’s proxy',
  size: 'wide', rec: 'A',
  ask: 'With topic 8 B, agentZ stands between agents and linear. How does an agent’s session reach it? MCP over HTTP (streamable HTTP) has sessions (<code>Mcp-Session-Id</code>), streams (SSE), and server-to-client requests (elicitation, notifications) that a proxy should keep.',
  now: 'agentZ’s own <code>agentz</code> tools reach agents two ways: on the agent’s ACP connection (MCP-over-ACP, <code>mcp/message</code>, MCP’s stateless revision 2026-07-28 with no <code>initialize</code>), where an agent announces <code>mcpCapabilities.acp</code>; else as <code>agentz-server mcp-bridge</code>, a stdio MCP server that passes calls to the server. The server also runs a pages server on <code>127.0.0.1</code> (artifacts), whose port survives an update.',
  options: [
    {
      key: 'A', name: 'A loopback HTTP relay, and a stdio bridge for local-only agents', from: 't3code’s gateway (/mcp/up/&lt;name&gt;, a verbatim relay), with agentZ’s mcp-bridge',
      desc: 'Agents that take HTTP get <code>http://127.0.0.1:&lt;port&gt;/mcp/up/linear</code> on the server’s loopback port, with a session credential as their Authorization header. agentZ relays requests and responses verbatim, SSE and <code>Mcp-Session-Id</code> included, swapping only the Authorization header. Cursor and other local-only agents get <code>agentz-server mcp-bridge --server linear</code>, which speaks MCP over stdio to the agent and posts each message to the same relay.',
      good: 'The bytes pass untouched, so anything the server speaks reaches the agent; one relay for everything; the bridge is small.', cost: 'A loopback port with per-session credentials (other local programs can’t use it without one); the bridge has to carry streams for local-only agents.',
      mock: () => maDiagram(`${maFlow(maAgent('Claude Agent', 'takes HTTP', { w: 140 }), asArrow('http://127.0.0.1:7433/mcp/up/linear', { w: 230 }), maServer('This Mac', 'verbatim relay<br>swaps Authorization', { accent: true, w: 180 }), asArrow('', { w: 50 }), maMcp('', { w: 120 }))}${maFlow(maAgent('Cursor', 'local servers only', { w: 140 }), asArrow('stdio: agentz-server mcp-bridge --server linear', { w: 230 }), asBox('terminal', 'mcp-bridge', 'posts each message to the relay', { w: 180 }))}`, { h: 260, caption: 'One relay on the loopback port; local-only agents get a bridge command.' }),
    },
    {
      key: 'B', name: 'On the ACP connection where agents take it, else the bridge', from: 'agentZ’s agentz tools (mcp_over_acp.rs, mcp_bridge.rs)',
      desc: 'As agentZ’s own tools: an agent that announces MCP-over-ACP gets <code>linear</code> on its ACP connection and sends <code>mcp/message</code>s, which agentZ answers by calling linear; the others get the stdio bridge.',
      good: 'No port at all; the same two paths agentZ’s own tools already use.', cost: 'MCP-over-ACP speaks the stateless 2026-07-28 revision, while hosted servers speak older ones with sessions, so agentZ must translate: hold linear’s session itself, map requests, and carry server-to-client messages, which the stateless revision handles differently. That translation is where bugs live; few agents announce MCP-over-ACP yet.',
      mock: () => maDiagram(`${maFlow(maAgent('Claude Agent', 'announces mcpCapabilities.acp', { w: 150 }), asArrow('mcp/message (stateless)', { w: 160 }), maServer('This Mac', 'translates to linear’s revision<br>holds its Mcp-Session-Id', { accent: true, w: 220 }), asArrow('2025-06-18', { w: 90 }), maMcp('', { w: 120 }))}${maFlow(maAgent('Cursor', 'local servers only', { w: 150 }), asArrow('stdio bridge', { w: 160 }), asBox('terminal', 'mcp-bridge', 'same translation', { w: 220 }))}`, { h: 260 }),
    },
    {
      key: 'C', name: 'The stdio bridge for every agent', from: 'agentZ’s mcp-bridge',
      desc: 'Every agent gets <code>linear</code> as a local command (<code>agentz-server mcp-bridge --server linear</code>), which talks to linear with agentZ’s token.',
      good: 'One path; every agent that takes local servers gets it; no port.', cost: 'A process per server per session (a thread with five servers starts five); the bridge carries every stream.',
      mock: () => maDiagram(maFlow(maAgent('Any agent', 'local server', { w: 140 }), asArrow('stdio', { w: 90 }), asBox('terminal', 'mcp-bridge --server linear', 'one per session and server', { w: 220, accent: true }), asArrow('token from the server', { w: 150 }), maMcp('', { w: 120 })), { h: 190 }),
    },
  ],
});
