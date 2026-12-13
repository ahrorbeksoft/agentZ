// MCP sign-in, part 2: the browser step. Where the browser opens, where its callback lands on
// each kind of machine, the web app at agent.1lc.uz, and how agentZ registers as a client.

const maSignInDialog = (body, { title = 'Authenticate linear', sub = 'Approve agentZ’s access in your browser.' } = {}) => naDialog(title, body, { sub, w: 470, buttons: naBtn('Cancel') });

// 4. Where the browser's callback lands.
TOPICS.push({
  id: 'browser', section: 'Signing in', title: 'The browser step, on each kind of machine',
  size: 'wide', rec: 'B',
  ask: 'You click Authenticate on linear. A browser has to open where you are (this Mac), and after you approve, linear sends the browser to a <code>redirect_uri</code> with a one-time code. Whatever catches that code must hand it to the server that keeps the sign-in: on This Mac, on devbox1 (over SSH) or on proton (Tailscale only, no SSH route). Where does it land?',
  now: 'Zed’s sign-in (context_server oauth.rs) runs a callback server on <code>http://127.0.0.1:&lt;any port&gt;/callback</code> for two minutes, takes one request and shows “Authorization Successful. You can close this tab and return to Zed.” agentZ’s own browser logins for agents on SSH machines forward the <code>localhost</code> port the page names through the machine’s SSH connection (<code>ssh -O forward</code>), then open the page on the Mac (“Continue in your browser”, Copy Link, “Open &lt;host&gt;”). A machine reached only over this network or Tailscale has no such forward. t3code doesn’t listen at all: you paste back the address the browser lands on.',
  options: [
    {
      key: 'A', name: 'On the machine’s server, forwarded over SSH', from: 'Zed’s loopback callback, with agentZ’s SSH browser logins (agent_login::loopback_forwards)',
      desc: 'The machine’s server listens on <code>127.0.0.1:&lt;port&gt;/callback</code>, as Zed does. On This Mac the browser reaches it directly. On devbox1, the app forwards that port over the SSH connection first, as it does for Codex’s login. On proton (no SSH), nothing can forward it, so the dialog falls back to pasting the address (C).',
      good: 'Reuses the SSH forward agents’ logins already use; the code never passes through the app.', cost: 'Two ways to finish depending on the route; a network-only machine always pastes.',
      mock: () => maDiagram(`${maFlow(asBox('globe', 'Browser on This Mac', 'linear.app → 127.0.0.1:53817/callback', { w: 200 }), asArrow('ssh -O forward 53817', { w: 150 }), maServer('devbox1', 'callback on 127.0.0.1:53817<br>exchanges the code, keeps the token', { accent: true, w: 230 }))}${maFlow(asBox('globe', 'Browser on This Mac', 'same page', { w: 200 }), asArrow('no SSH: nothing listens', { color: 'warn', dashed: true, w: 150 }), maServer('proton', 'paste the address instead', { w: 230 }))}`, { h: 250, caption: 'Over SSH the callback is forwarded; a Tailscale-only machine falls back to paste-back.' }),
    },
    {
      key: 'B', name: 'The app catches it and passes it on', from: 'new (Zed’s loopback callback, run by the app; the code goes over the connection the app already has)',
      desc: 'The app, which is where your browser is, listens on <code>127.0.0.1:&lt;port&gt;/callback</code> for that one request. The machine’s server makes the sign-in (PKCE, state, registration) and keeps the verifier; the app opens the page, catches the callback, shows Zed’s “Authorization Successful … return to agentZ.” and sends the callback address to the server, which checks the state and exchanges the code. It works the same on This Mac, devbox1 over SSH, and proton over Tailscale. The dialog shows “Continue in your browser” with Copy Link and Open linear.app, as agentZ’s browser logins do, and Cancel.',
      good: 'One path for every route; nothing to forward; the code is useless without the verifier the server kept.', cost: 'The app must be open to sign in (it is: you clicked the button); a callback port on the Mac for up to two minutes.',
      mock: () => `<div style="display:flex;gap:16px;align-items:flex-start">${maDim(maPage(maSection([MA.agentz(), MA.linear({ state: 'authing', under: maUnder('spin', 'Authenticating…', maOutlined('Cancel')) })]), { machine: 'proton', h: 440 }), maSignInDialog(`<div class="col" style="gap:10px"><span class="row g2">${ic('globe', 'sm mu')}<span>Continue in your browser</span></span><span class="sm mu">The sign-in is for linear on proton. agentZ finishes it once you approve.</span><div class="row g2">${naBtn('Copy Link', { icon: 'copy' })}${naBtn('Open linear.app', { icon: 'external' })}</div></div>`), { h: 440 })}${naBrowser('127.0.0.1:53817/callback?code=…&amp;state=…', maDone(), { w: 520, h: 440, secure: false, title: 'agentZ' })}</div>`,
    },
    {
      key: 'C', name: 'Paste the address back, everywhere', from: 't3code’s sign-in dialog (McpSignInDialog.tsx)',
      desc: 'Nothing listens. The dialog says “Approve access in your browser. It then opens a page that may not load: copy that page’s address and paste it here.”, with Open sign-in page, Copy link and a field for the address. The server checks it and exchanges the code.',
      good: 'Works from anywhere, the web app too; nothing to listen on or forward.', cost: 'Every sign-in ends on a broken page and a paste.',
      mock: () => maDim(maPage(maSection([MA.agentz(), MA.linear({ state: 'authing' })]), { h: 460 }), maSignInDialog(`<div class="col" style="gap:10px"><span class="sm mu">Approve access in your browser. It then opens a page that may not load: copy that page’s address and paste it here.</span><div class="row g2">${naBtn('Open sign-in page', { icon: 'external' })}${naBtn('Copy link', { icon: 'copy', ghost: true })}</div><span class="sm">Address of the page your browser opened</span>${naField('http://127.0.0.1:53817/callback?code=Lx8…&amp;state=f3…', { mono: true, focus: true })}<div class="row" style="justify-content:flex-end">${naBtn('Continue', { primary: true })}</div></div>`, { title: 'Sign in to linear', sub: '' }), { h: 460 }),
    },
  ],
});

// 5. The web app at agent.1lc.uz.
TOPICS.push({
  id: 'web-app', section: 'Signing in', title: 'Signing in from the web app',
  size: 'wide', rec: 'C',
  ask: 'In a browser at agent.1lc.uz there’s no app to listen on a port. Can you authenticate a server from there, and how does the code get back?',
  now: 'The web app does almost everything the desktop app does (web-parity.md). Browser logins for agents there show the page to open; a <code>localhost</code> callback lands on the computer the browser runs on, where nothing listens unless that computer runs the machine’s server.',
  options: [
    {
      key: 'A', name: 'Not from the web app', from: 'new',
      desc: 'The row says “Authenticate from the agentZ app” and has no button in a browser. Signed-in servers work from the web app as anywhere, since the sign-in is on the machine.',
      good: 'Nothing to build.', cost: 'From a phone or another computer you can’t fix a revoked sign-in.',
      mock: () => naBrowser('agent.1lc.uz/settings', `<div style="padding:0">${maPage(maSection([MA.agentz(), MA.linear({ state: 'auth', under: maUnder('info', 'Authenticate to connect this server from the agentZ app') })]), { h: 400, w: 860, machine: 'proton' })}</div>`, { w: 900, h: 480 }),
    },
    {
      key: 'B', name: 'Paste-back in the web app only', from: 't3code’s dialog (topic 5 C), only where nothing can listen',
      desc: 'The desktop app does topic 5’s pick; the web app shows t3code’s paste-back dialog.',
      good: 'Works with no page of our own on agent.1lc.uz.', cost: 'A broken page and a paste, in the web app.',
      mock: () => naBrowser('agent.1lc.uz/settings', maDim(maPage(maSection([MA.agentz(), MA.linear({ state: 'authing' })]), { h: 430, w: 860, machine: 'proton' }), maSignInDialog(`<div class="col" style="gap:10px"><span class="sm mu">Approve access in your browser. It then opens a page that may not load: copy that page’s address and paste it here.</span><div class="row g2">${naBtn('Open sign-in page', { icon: 'external' })}</div>${naField('', { placeholder: 'http://127.0.0.1:…/callback?code=…', mono: true, focus: true })}</div>`, { title: 'Sign in to linear', sub: '' }), { w: 860, h: 430 }), { w: 900, h: 510 }),
    },
    {
      key: 'C', name: 'A callback page on agent.1lc.uz', from: 'new, with the web app’s own origin',
      desc: 'In the web app the <code>redirect_uri</code> is <code>https://agent.1lc.uz/oauth/callback</code>, a static page beside the app. It hands the code and state to the agentZ tab that started the sign-in (same origin, a BroadcastChannel) and says “Authorization Successful. You can close this tab and return to agentZ.”; the tab sends it to the machine’s server, as the desktop app does in topic 5 B. The code is useless without the verifier the server kept, and the page sends nothing anywhere else.',
      good: 'The same one-click sign-in in the browser.', cost: 'A page to publish on agent.1lc.uz, and its address in agentZ’s client registration (topic 7); servers that only allow loopback redirects need A or B there.',
      mock: () => `<div style="display:flex;gap:16px;align-items:flex-start">${naBrowser('agent.1lc.uz/settings', maDim(maPage(maSection([MA.agentz(), MA.linear({ state: 'authing', under: maUnder('spin', 'Authenticating…', maOutlined('Cancel')) })]), { h: 400, w: 640, machine: 'proton' }), maSignInDialog(`<div class="col" style="gap:10px"><span class="row g2">${ic('globe', 'sm mu')}<span>Continue in your browser</span></span><div class="row g2">${naBtn('Copy Link', { icon: 'copy' })}${naBtn('Open linear.app', { icon: 'external' })}</div></div>`), { w: 640, h: 400 }), { w: 680, h: 480 })}${naBrowser('agent.1lc.uz/oauth/callback?code=…', maDone(), { w: 460, h: 480 })}</div>`,
    },
  ],
});

// 6. How agentZ registers with a server's authorization server.
TOPICS.push({
  id: 'client', section: 'Signing in', title: 'How agentZ introduces itself to the server',
  size: 'wide', rec: 'B',
  ask: 'Before a sign-in, the authorization server must know the client. MCP allows three ways: a client metadata document at an HTTPS address (CIMD), dynamic client registration (DCR), or a client ID you registered by hand. Which does agentZ use, and when do you see a Client ID field?',
  now: 'The Remote form has no OAuth fields (“ACP has neither”). Zed tries its own metadata document first (<code>https://zed.dev/oauth/client-metadata.json</code>), then DCR, and keeps an optional <code>oauth.client_id</code> (and secret) in settings, asking “Enter your OAuth client secret, or leave empty for public clients” when needed. t3code uses DCR, else a client ID you add, saying “&lt;server&gt; needs a client you register with it. Add its client ID (and secret) to the server.”',
  options: [
    {
      key: 'A', name: 'DCR, else a Client ID you add', from: 't3code (McpClientOAuth.ts)',
      desc: 'agentZ registers itself with each server that offers DCR, per machine, and keeps the registration with the sign-in. A server without DCR fails with t3code’s message, and the Remote form then shows <b>OAuth Client ID</b> and <b>Client Secret</b> (optional, masked) under Headers.',
      good: 'Nothing to publish; most MCP servers today offer DCR.', cost: 'A new registration per machine and per sign-in clutters your list of authorized apps at some vendors; servers moving to CIMD-only won’t work.',
      mock: () => maForm({ name: 'acme', url: 'https://mcp.acme.dev/mcp', h: 860, extra: [maFormSection('OAuth client', [maFormRow('OAuth Client ID', 'Only for a server that doesn’t register clients by itself.', naField('agentz-dana', { mono: true, focus: true })), maFormRow('Client Secret', 'Leave empty for public clients.', naField('••••••••••••', { mono: true }))])], after: `<span class="row g15 sm" style="color:var(--warn)">${ic('alert', 'xs')}acme needs a client you register with it. Add its client ID (and secret) to the server.</span>` }),
    },
    {
      key: 'B', name: 'agentZ’s own client document, then DCR, then a Client ID', from: 'Zed’s order (CIMD_URL, determine_registration_strategy), agentZ’s document on agent.1lc.uz',
      desc: 'agentZ publishes its client metadata at <code>https://agent.1lc.uz/oauth/client-metadata.json</code> (name agentZ, loopback redirects and topic 6’s callback page). A server that takes such documents knows agentZ by that address, with no registration at all; else DCR; else A’s Client ID fields, shown only once a sign-in has failed for want of a client, as Zed asks for a secret only when needed.',
      good: 'The cleanest consent screens (“agentZ”), one identity on every machine; works with CIMD-only servers.', cost: 'A JSON file to publish on agent.1lc.uz and keep there; agentZ’s sign-ins then depend on that address staying up.',
      mock: () => maDiagram(`${maFlow(maServer('This Mac', 'discovers linear’s authorization server', { w: 200 }), asArrow('1 · client_id = agent.1lc.uz/oauth/…', { w: 200 }), asBox('shield', 'auth.linear.app', 'client_id_metadata_document_supported', { w: 200, accent: true }))}${maFlow(asBox('globe', 'agent.1lc.uz', 'oauth/client-metadata.json<br>name, redirect URIs', { w: 200 }), asArrow('2 · fetched by the server', { back: true, w: 200 }), asBox('shield', 'without CIMD', 'DCR, else the Client ID fields', { w: 200 }))}`, { h: 260, caption: 'Zed’s order: a client document first, then dynamic registration, then a client ID you give.' }),
    },
    {
      key: 'C', name: 'DCR only', from: 'new',
      desc: 'agentZ registers with DCR and nothing else; a server without it can’t be signed in, and you put a token in its Authorization header instead.',
      good: 'The least to build.', cost: 'Servers that only take a client registered by hand can’t be signed in.',
      mock: () => maPage(maSection([MA.agentz(), maRow({ name: 'acme', detail: 'https://mcp.acme.dev/mcp', state: 'error', under: maUnder('x-circle', 'acme doesn’t register clients by itself. Put a token in an Authorization header instead.', '', { iconCls: 'delc' }) })]), { h: 340 }),
    },
  ],
});
