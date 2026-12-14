// Section 1: Account & Security (storage security, auth model, first visit on agent.1lc.uz).

// 1. How machine connections & tokens are stored in D1.
TOPICS.push({
  id: 'token-security', section: 'Account & Security', title: 'How machine tokens are stored in Cloudflare D1',
  size: 'wide', rec: 'A',
  ask: 'Device tokens let anyone holding them run agents and shells on your machines. What goes into D1?',
  now: 'No cloud database exists. Each desktop app saves settings.json and machine-tokens.json on disk; each browser keeps its own list in localStorage.',
  issues: ['Opening a new browser or Mac requires re-pairing every machine and re-configuring settings.'],
  options: [
    {
      key: 'A', name: 'End-to-end encrypted vault', from: 'Bitwarden / 1Password / Syncthing',
      desc: 'Your password derives two keys on the client: an auth hash for the Worker, and a vault key (PBKDF2/Argon2id + salt) that encrypts machines, routes, pinned cert fingerprints, device tokens, and settings with AES-256-GCM before uploading to D1. Sign in on any new browser or Mac and every machine connects immediately.',
      good: 'Zero re-pairing on new devices; Cloudflare and D1 leaks only ever see ciphertext.',
      cost: 'Forgetting your password means you cannot decrypt the vault (you reset and re-upload from a signed-in device).',
      mock: () => naPiece(`<div class="col" style="padding:22px 24px;gap:14px">
        <div class="row" style="justify-content:space-between">
          <span class="b5" style="font-size:14px">Client-side encrypted vault</span>
          ${uaBadge('Zero-knowledge D1', 'ok', 'lock')}
        </div>
        <div class="row" style="align-items:stretch;gap:6px">
          ${uaBox('Your device (app / web)', `
            <span>Password → <span class="mono-font ac">authKey</span> + <span class="mono-font okc">vaultKey</span></span>
            ${uaCodeLine('settings + machines + device tokens', 't')}
            <span class="xs okc row g1">${ic('lock', 'xs')}Encrypted locally (AES-256-GCM)</span>
          `, { icon: 'laptop', tone: 'ok' })}
          ${uaArrow('ciphertext', 'ok')}
          ${uaBox('Cloudflare Worker + D1', `
            <span>Stores only user row + opaque blob:</span>
            ${uaCodeLine('vault_blob: "9f2a…c8e1" (cannot read)', 'ph')}
            <span class="xs mu">Never sees tokens, IPs, or SSH hosts</span>
          `, { icon: 'database', tone: 'b' })}
          ${uaArrow('ciphertext', 'ok')}
          ${uaBox('New browser / phone', `
            <span>Sign in with same password → decrypt</span>
            ${uaCodeLine('devbox1 · proton · t3-home ✓', 'ok')}
            <span class="xs okc">Connects immediately, no re-pairing</span>
          `, { icon: 'phone', tone: 'ok' })}
        </div>
      </div>`, { w: 960, h: 210 }),
    },
    {
      key: 'B', name: 'Catalog in D1, tokens stay local', from: 't3code hosted catalog + Tailscale identity',
      desc: 'D1 stores settings, machine names, Tailscale/LAN addresses, and pinned cert fingerprints in plain JSON, never device tokens. A new device signs in, sees all your machines right away, and authenticates automatically over Tailscale (“Trust my Tailscale account”) or with a one-time code.',
      good: 'No secrets in D1; each device has its own revocable token; password reset never loses your settings.',
      cost: 'Browsers without Tailscale auto-trust still need one pairing code per machine once.',
      mock: () => naPiece(`<div class="col" style="padding:22px 24px;gap:14px">
        <div class="row" style="justify-content:space-between">
          <span class="b5" style="font-size:14px">Synced catalog + per-device local tokens</span>
          ${uaBadge('No tokens in cloud', 'ac', 'shield')}
        </div>
        <div class="row" style="align-items:stretch;gap:6px">
          ${uaBox('Your device', `
            <span>Uploads settings &amp; routes only:</span>
            ${uaCodeLine('devbox1.tail4c2e.ts.net + cert_sha256', 't')}
            <span class="xs mu row g1">${ic('key', 'xs')}Device token stays on this device</span>
          `, { icon: 'laptop' })}
          ${uaArrow('plain JSON', 'ac')}
          ${uaBox('Cloudflare Worker + D1', `
            <span>Readable tables:</span>
            ${uaCodeLine('settings, machines, routes, fingerprints', 'ac')}
            <span class="xs okc">Zero device tokens stored</span>
          `, { icon: 'database', tone: 'ac' })}
          ${uaArrow('catalog', 'ac')}
          ${uaBox('New browser / Mac', `
            <span>Loads machine list + settings</span>
            ${uaCodeLine('Tailscale trust → auto-token (or 1 code)', 'warn')}
            <span class="xs mu">Revoking phone never touches Mac</span>
          `, { icon: 'phone' })}
        </div>
      </div>`, { w: 960, h: 210 }),
    },
    {
      key: 'C', name: 'Plain JSON in D1 behind login', from: 'Standard web SaaS',
      desc: 'D1 stores your settings, machines, routes, and device tokens in standard rows behind your Worker session cookie. Simplest backend and easy password reset, with Cloudflare D1 holding the tokens directly.',
      good: 'Simplest to build and debug; easy account recovery.',
      cost: 'Anyone with D1 database access or a leaked admin token holds live tokens to all your machines.',
      mock: () => naPiece(`<div class="col" style="padding:22px 24px;gap:14px">
        <div class="row" style="justify-content:space-between">
          <span class="b5" style="font-size:14px">Direct D1 storage (server-readable)</span>
          ${uaBadge('Tokens readable in D1', 'warn', 'alert')}
        </div>
        <div class="row" style="align-items:stretch;gap:6px">
          ${uaBox('Your device', `
            <span>Uploads everything over HTTPS:</span>
            ${uaCodeLine('settings + machines + raw device tokens', 'warn')}
            <span class="xs mu">No client-side key derivation</span>
          `, { icon: 'laptop' })}
          ${uaArrow('HTTPS JSON', 'warn')}
          ${uaBox('Cloudflare Worker + D1', `
            <span>Plain columns in D1:</span>
            ${uaCodeLine('machines(id, host, cert, device_token)', 'warn')}
            <span class="xs warnc">DB holds live machine access keys</span>
          `, { icon: 'database', tone: 'warn' })}
          ${uaArrow('HTTPS JSON', 'warn')}
          ${uaBox('New browser / phone', `
            <span>Sign in → fetch rows → connect</span>
            ${uaCodeLine('devbox1 · proton · t3-home ✓', 'ok')}
            <span class="xs mu">Instant connect; easy password reset</span>
          `, { icon: 'phone' })}
        </div>
      </div>`, { w: 960, h: 210 }),
    },
  ],
});

// 2. Auth model & registration policy.
TOPICS.push({
  id: 'auth-model', section: 'Account & Security', title: 'Login, password & who can sign up',
  size: 'medium', rec: 'A',
  ask: 'agent.1lc.uz runs on your Cloudflare account. Who should be able to create an account there?',
  now: 'No authentication on agent.1lc.uz — it only serves static files.',
  options: [
    {
      key: 'A', name: 'Login + password, invite-gated sign-up', from: 'Vaultwarden / self-hosted apps',
      desc: 'Username (or email) + password sign-in. Creating an account requires an optional SIGNUP_CODE secret in Wrangler (or auto-locks after the first owner account is created), so strangers cannot fill your D1 database.',
      good: 'Zero spam accounts; still lets you create an account cleanly from the UI.',
      cost: 'One Wrangler secret (or one-time first-user setup).',
      mock: () => naPiece(`<div style="padding:20px;display:grid;place-items:center">${naDialog('Create account', `<div class="col" style="gap:10px">
        <div class="col" style="gap:4px"><span class="xs mu">Username</span>${naField('ahrorbek')}</div>
        <div class="col" style="gap:4px"><span class="xs mu">Password</span>${naField('••••••••••••••••')}</div>
        <div class="col" style="gap:4px"><span class="xs mu">Invite code <span class="ph">(from Worker secret)</span></span>${naField('AZ-HOME-2026', { focus: true, mono: true })}</div>
      </div>`, { w: 380, buttons: `${naBtn('Sign in instead', { ghost: true })}${naBtn('Create account', { primary: true })}` })}</div>`, { w: 460, h: 310 }),
    },
    {
      key: 'B', name: 'Login + password, open sign-up', from: 'Standard web apps',
      desc: 'Anyone visiting agent.1lc.uz can register with a username and password and get their own isolated rows in D1, rate-limited per IP by Cloudflare.',
      good: 'No invite code or CLI step; friends or teammates can make accounts anytime.',
      cost: 'Public endpoint writing to your D1 database.',
      mock: () => naPiece(`<div style="padding:20px;display:grid;place-items:center">${naDialog('Create account', `<div class="col" style="gap:10px">
        <div class="col" style="gap:4px"><span class="xs mu">Username</span>${naField('ahrorbek')}</div>
        <div class="col" style="gap:4px"><span class="xs mu">Password</span>${naField('••••••••••••••••')}</div>
        <div class="col" style="gap:4px"><span class="xs mu">Confirm password</span>${naField('••••••••••••••••', { focus: true })}</div>
      </div>`, { w: 380, buttons: `${naBtn('Sign in instead', { ghost: true })}${naBtn('Create account', { primary: true })}` })}</div>`, { w: 460, h: 310 }),
    },
    {
      key: 'C', name: 'Password + optional passkeys', from: 'GitHub / 1Password',
      desc: 'Start with username + password (invite-gated as in A), and optionally register Touch ID / Face ID passkeys per device in Settings › Account for one-tap browser sign-in.',
      good: 'Instant sign-in on Mac and iPhone browsers.',
      cost: 'WebAuthn challenge flow to implement and test alongside password auth.',
      mock: () => naPiece(`<div style="padding:20px;display:grid;place-items:center">${naDialog('Sign in to agentZ', `<div class="col" style="gap:10px">
        <div class="col" style="gap:4px"><span class="xs mu">Username</span>${naField('ahrorbek')}</div>
        <div class="col" style="gap:4px"><span class="xs mu">Password</span>${naField('••••••••••••••••')}</div>
        <div class="row g2" style="margin-top:2px"><div style="flex:1;height:1px;background:var(--bv)"></div><span class="xs ph">or</span><div style="flex:1;height:1px;background:var(--bv)"></div></div>
        <div class="btn" style="justify-content:center;height:30px">${ic('fingerprint', 'sm ac')}Sign in with Passkey (Touch ID)</div>
      </div>`, { w: 380, buttons: `${naBtn('Sign In', { primary: true })}` })}</div>`, { w: 460, h: 310 }),
    },
    {
      key: 'D', name: 'CLI-provisioned accounts only', from: 'Minimal self-hosted tools',
      desc: 'No Sign Up screen in the app at all — only Sign In. You create accounts or reset passwords with a small wrangler/node script against your D1 database.',
      good: 'Smallest attack surface; impossible for anyone else to register.',
      cost: 'Need terminal access to create or edit an account.',
      mock: () => naPiece(`<div class="col" style="padding:18px 20px;gap:12px">
        ${frame(term([`${C('tg', '$')} ./tooling/account-admin.sh create ahrorbek`, `Password: ${C('mu', '••••••••••••')}`, `${C('tg', '✓')} Created user ${B('ahrorbek')} in D1 (agentz-web)`], 'padding:10px 12px;font-size:11.5px'), { w: 420, h: 96 })}
        <div style="display:grid;place-items:center">${naDialog('Sign in to agentZ', `<div class="col" style="gap:8px">${naField('ahrorbek')}${naField('••••••••••••••••')}</div>`, { w: 360, buttons: naBtn('Sign In', { primary: true }) })}</div>
      </div>`, { w: 460, h: 310 }),
    },
  ],
});

// 3. First visit on agent.1lc.uz.
TOPICS.push({
  id: 'first-visit', section: 'Account & Security', title: 'What a new browser sees at agent.1lc.uz',
  size: 'wide', rec: 'B',
  ask: 'You open agent.1lc.uz in a fresh browser with no machines saved. Should Sign In be the main card, or sit beside Add Machine?',
  now: 'A fresh browser at agent.1lc.uz shows the Welcome screen with “Add Machine…” (pairing link / address + code) and no account option.',
  options: [
    {
      key: 'A', name: 'Sign in first, “Pair without account” link', from: 't3code T3 Connect / Linear',
      desc: 'Opening agent.1lc.uz with no saved state shows a centered Sign In card (username, password, Sign In). A quiet link underneath (“Continue without an account → Pair a machine”) opens the direct pairing dialog.',
      good: 'Fastest path when you use an account on every browser and phone.',
      cost: 'One extra click if you only wanted to paste a pairing link on a throwaway browser (direct /pair# links still work immediately).',
      mock: () => uaWelcomeShell(`
        ${uaSiteMark()}
        <span style="font-size:18px;font-weight:500">Sign in to agentZ</span>
        <span class="sm mu">Sync your machines and settings across every device.</span>
        <div class="col card" style="width:340px;padding:16px;gap:10px">
          <div class="col" style="gap:4px"><span class="xs mu">Username</span>${naField('ahrorbek')}</div>
          <div class="col" style="gap:4px"><span class="xs mu">Password</span>${naField('••••••••••••••••', { focus: true })}</div>
          <div class="btn primary" style="justify-content:center;height:30px;margin-top:4px">Sign In</div>
        </div>
        <span class="sm mu">Or <span class="ac">continue without an account</span> (pair a machine directly)</span>
      `, { w: 960, h: 480 }),
    },
    {
      key: 'B', name: 'Welcome screen with Sign In & Add Machine', from: 'agentZ’s existing Welcome screen',
      desc: 'Keeps agentZ’s familiar Welcome screen and adds “Sign in to sync machines & settings…” as the primary Get Started row right above “Add Machine…”. No login wall.',
      good: 'Feels native to agentZ; both account sync and direct pairing are one click away.',
      cost: 'One click to open the Sign In dialog instead of typing right on the landing page.',
      mock: () => uaWelcomeShell(`
        <div class="col" style="width:420px;gap:16px">
          <div class="row g2">${uaSiteMark()}<div class="col"><span style="font-size:20px;font-weight:600">agentZ</span><span class="sm mu">No machines connected yet.</span></div></div>
          <div class="col" style="gap:6px">
            <span class="xs ph">GET STARTED</span>
            <div class="col card" style="overflow:hidden">
              <div class="row g2" style="padding:12px 14px;border-bottom:1px solid var(--bv);background:var(--hov)">
                ${ic('cloud', 'sm ac')}
                <div class="col grow"><span class="b5" style="font-size:13px">Sign in to agentZ…</span><span class="xs mu">Load your synced machines and settings from agent.1lc.uz</span></div>
                ${ic('chev-right', 'xs mu')}
              </div>
              <div class="row g2" style="padding:12px 14px">
                ${ic('server', 'sm mu')}
                <div class="col grow"><span style="font-size:13px">Add Machine…</span><span class="xs mu">Paste a pairing link or code without signing in</span></div>
                ${ic('chev-right', 'xs mu')}
              </div>
            </div>
          </div>
        </div>
      `, { w: 960, h: 480 }),
    },
    {
      key: 'C', name: 'Mandatory sign-in on web', from: 'Hosted SaaS apps',
      desc: 'agent.1lc.uz always requires signing in before loading the workspace (desktop app stays account-optional). Every browser session is tied to your account.',
      good: 'One clean model on web: your browser state always matches your account.',
      cost: 'Cannot use agent.1lc.uz purely locally without an account.',
      mock: () => uaWelcomeShell(`
        ${uaSiteMark()}
        <span style="font-size:18px;font-weight:500">agentZ</span>
        <span class="sm mu">Sign in to access your workspace at agent.1lc.uz</span>
        <div class="col card" style="width:340px;padding:16px;gap:10px">
          <div class="col" style="gap:4px"><span class="xs mu">Username</span>${naField('ahrorbek')}</div>
          <div class="col" style="gap:4px"><span class="xs mu">Password</span>${naField('••••••••••••••••')}</div>
          <div class="btn primary" style="justify-content:center;height:30px;margin-top:4px">Sign In</div>
        </div>
        <span class="xs ph">Desktop app works offline without signing in.</span>
      `, { w: 960, h: 480 }),
    },
  ],
});
