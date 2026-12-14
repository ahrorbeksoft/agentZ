// Section 3: Where It Lives in the App & Section 4: Hosting.

// 6. Where Account lives in Settings & the shell.
TOPICS.push({
  id: 'where-in-settings', section: 'Where It Lives', title: 'Where Account lives in the app',
  size: 'wide', rec: 'A',
  ask: 'Where should you see that you’re signed in (or click to sign in)?',
  now: 'Settings has four nav groups (agentZ, Threads, Agents, Machines). The sidebar footer has only the Settings gear icon.',
  nowImg: 'img/now-settings.png',
  options: [
    {
      key: 'A', name: 'Settings › Account + quiet sidebar footer pill', from: 't3code / Zed',
      desc: 'Adds “Account” at the top of Settings › agentZ (above General), plus a compact avatar + username button in the sidebar footer beside the Settings gear (shows a subtle dot if sync failed). Clicking opens Settings › Account.',
      good: 'Always one click away and immediately visible whether this device is signed in.',
      cost: 'Adds one small pill to the sidebar footer.',
      mock: () => `<div style="display:flex;gap:16px;align-items:stretch;width:960px">
        <div class="m win" style="width:255px;height:420px;overflow:hidden;flex:none">${uaSidebarStrip({
          h: 420,
          footer: `<span class="row g15 grow" style="height:26px;padding:0 6px;border-radius:6px;background:var(--hov);cursor:pointer">${uaAvatar('A', { size: 18 })}<span class="sm trunc" style="color:var(--t)">ahrorbek</span><span class="dot done" style="margin-left:auto" title="Synced"></span></span>${naIbtn('settings')}`,
        })}</div>
        ${uaSettingsShell({
          w: 689, h: 420, active: 'Account',
          body: naPage('Account', [naSection('Signed in', [
            naRow(`${uaAvatar('A', { size: 28 })}<div class="col" style="margin-left:8px"><span class="b5">ahrorbek</span><span class="xs mu">agent.1lc.uz · Synced just now</span></div>`, '', naBtn('Sign Out', { ghost: true })),
          ])], { w: 470 }),
        })}
      </div>`,
    },
    {
      key: 'B', name: 'Settings › Account only (clean sidebar)', from: 'agentZ’s current Settings nav',
      desc: 'Adds “Account” under Settings › agentZ, and leaves the main workspace sidebar and title bar completely untouched.',
      good: 'Zero extra chrome in the workspace when you’re coding.',
      cost: 'Have to open Settings to check sign-in or sync status.',
      mock: () => `<div style="display:flex;gap:16px;align-items:stretch;width:960px">
        <div class="m win" style="width:255px;height:420px;overflow:hidden;flex:none">${uaSidebarStrip({
          h: 420,
          footer: `${naIbtn('settings')}<span class="xs ph" style="margin-left:auto">Sidebar unchanged</span>`,
        })}</div>
        ${uaSettingsShell({
          w: 689, h: 420, active: 'Account',
          body: naPage('Account', [naSection('Signed in', [
            naRow(`${uaAvatar('A', { size: 28 })}<div class="col" style="margin-left:8px"><span class="b5">ahrorbek</span><span class="xs mu">agent.1lc.uz · Synced just now</span></div>`, '', naBtn('Sign Out', { ghost: true })),
          ])], { w: 470 }),
        })}
      </div>`,
    },
    {
      key: 'C', name: 'Account section at the top of Settings › General', from: 'Compact settings (no new page)',
      desc: 'No new page in the Settings nav; an “Account & Sync” section card sits at the top of Settings › General above Updates.',
      good: 'Keeps the Settings sidebar short.',
      cost: 'Less room if you also want per-category sync switches and a signed-in devices list.',
      mock: () => uaSettingsShell({
        w: 960, h: 420, active: 'General', hasAccountNav: false,
        body: naPage('General', [
          naSection('Account & Sync', [
            naRow(`${uaAvatar('A', { size: 26 })}<span class="b5" style="margin-left:6px">ahrorbek</span>${uaBadge('Synced', 'ok')}`, '3 machines · Appearance · Skills synced with agent.1lc.uz', `<span class="row g15">${naBtn('Sync Now', { ghost: true })}${naBtn('Sign Out', { ghost: true })}</span>`),
          ]),
          naSection('Updates', [
            naRow('agentZ 0.5.0', 'Up to date.', naBtn('Check Now', { ghost: true })),
          ]),
        ], { w: 720 }),
      }),
    },
    {
      key: 'D', name: 'Avatar menu in the title bar', from: 'Zed’s GitHub avatar in title bar',
      desc: 'A small avatar button in the top-right of the title bar opens a compact popover with sync status, Sync Now, Account Settings, and Sign Out.',
      good: 'Familiar from Zed and browsers; works identically on desktop and web.',
      cost: 'Adds an element to the top title bar next to view controls.',
      mock: () => `<div class="m win" style="width:960px;height:360px;position:relative">
        <div class="titlebar">${lights()}<span class="sm mu">agentZ</span><span class="grow"></span><span class="viewtabs"><span class="on">Threads</span><span>Workspaces</span></span><span style="margin-left:8px;position:relative">${uaAvatar('A', { size: 22 })}</span></div>
        <div class="body" style="position:relative;background:var(--ed)">
          ${uaSidebarStrip({ h: 326, footer: naIbtn('settings') })}
          <div class="grow" style="padding:20px 28px"><span class="mu sm">Thread view…</span></div>
          <div class="menu" style="top:6px;right:10px;width:230px">
            <div class="row g2" style="padding:8px 8px 6px">${uaAvatar('A', { size: 26 })}<div class="col"><span class="b5" style="font-size:13px">ahrorbek</span><span class="xs okc">Synced · just now</span></div></div>
            <div class="hr"></div>
            <div class="it hl">${ic('refresh', 'sm')}Sync Now</div>
            <div class="it">${ic('user', 'sm')}Account Settings…</div>
            <div class="hr"></div>
            <div class="it danger">${ic('logout', 'sm')}Sign Out</div>
          </div>
        </div>
      </div>`,
    },
  ],
});

// 7. Settings › Account page layout.
TOPICS.push({
  id: 'account-page', section: 'Where It Lives', title: 'Settings › Account page (signed in)',
  size: 'wide', rec: 'A',
  ask: 'Once signed in, how much detail should the Account page show?',
  now: 'Nothing yet.',
  options: [
    {
      key: 'A', name: 'Profile + Sync switches + Signed-in devices', from: 'agentZ Settings (Sharing / Machines style)',
      desc: 'Three native Settings sections: (1) Account card with username, Change Password, and Sign Out; (2) Cloud Sync with last synced time, Sync Now, and toggles for what syncs; (3) Signed-in Devices (This Mac, Chrome on macOS, Safari on iPhone) with Sign Out per session.',
      good: 'Matches Settings › Sharing exactly; lets you kick out a lost phone or browser session in one click.',
      cost: 'Three sections to maintain.',
      mock: () => naPiece(naPage('Account', [
        naSection('Account', [
          naRow(`<span class="row g2">${uaAvatar('A', { size: 32 })}<span class="col"><span class="b5">ahrorbek</span><span class="xs mu">Signed in to agent.1lc.uz · Encrypted vault</span></span></span>`, '', `<span class="row g15">${naBtn('Change Password…', { ghost: true })}${naBtn('Sign Out')}</span>`),
        ]),
        naSection('Cloud Sync', [
          naRow('Sync status', 'Synced 12 seconds ago · 4 machines, appearance, 3 MCP servers.', naBtn('Sync Now', { icon: 'refresh', ghost: true })),
          naRow('Machines & connections', 'Sync machine list, routes, pinned cert fingerprints, and vault tokens.', naSwitch(true)),
          naRow('Appearance & preferences', 'Sync theme, accent, notifications, layout, and favorite models.', naSwitch(true)),
        ]),
        naSection('Signed-in devices', [
          naRow(`<span class="row g15">${ic('laptop', 'sm mu')}This Mac ${uaBadge('Current', 'ac')}</span>`, 'macOS app · Active now', ''),
          naRow(`<span class="row g15">${ic('globe', 'sm mu')}Chrome on macOS</span>`, 'agent.1lc.uz · Last seen 4m ago', naBtn('Sign Out', { ghost: true })),
          naRow(`<span class="row g15">${ic('phone', 'sm mu')}Safari on iPhone</span>`, 'agent.1lc.uz · Last seen yesterday', naBtn('Sign Out', { ghost: true })),
        ]),
      ], { w: 720 }), { w: 720, h: 660 }),
    },
    {
      key: 'B', name: 'Compact single section', from: 'Minimal settings',
      desc: 'One Account card showing username, sync status, Sync Now, Change Password, and Sign Out. Everything enabled in topic 4 syncs together with no per-item toggles or sessions list.',
      good: 'Tiny, zero clutter, fastest to ship.',
      cost: 'No way to revoke a single lost browser without changing your password.',
      mock: () => naPiece(naPage('Account', [
        naSection('agentZ Account', [
          naRow(`<span class="row g2">${uaAvatar('A', { size: 32 })}<span class="col"><span class="b5">ahrorbek</span><span class="xs okc">Synced just now · agent.1lc.uz</span></span></span>`, '', `<span class="row g15">${naBtn('Sync Now', { ghost: true })}${naBtn('Sign Out')}</span>`),
          naRow('Password & Vault', 'Encrypts your synced machines and settings before upload.', naBtn('Change Password…', { ghost: true })),
          naRow('Delete account', 'Permanently removes your synced data from Cloudflare D1.', `<span class="btn sm" style="color:var(--del);border-color:rgba(208,114,119,.4)">Delete…</span>`),
        ]),
      ], { w: 720 }), { w: 720, h: 270 }),
    },
    {
      key: 'C', name: 'Synced data summary cards + backup', from: 'Raycast Cloud Sync / 1Password',
      desc: 'Profile bar at top, then two side-by-side summary cards listing the exact machines and preferences stored in your cloud vault, plus an Export encrypted backup button.',
      good: 'Crystal-clear visibility into exactly what is stored in D1.',
      cost: 'Two-column card layout differs slightly from agentZ’s single-column Settings sections.',
      mock: () => naPiece(naPage('Account', [
        naSection('Account', [
          naRow(`<span class="row g2">${uaAvatar('A', { size: 30 })}<span class="col"><span class="b5">ahrorbek</span><span class="xs mu">agent.1lc.uz · Vault unlocked</span></span></span>`, '', `<span class="row g15">${naBtn('Export Backup', { ghost: true })}${naBtn('Sign Out')}</span>`),
        ]),
        `<div class="row" style="gap:12px;align-items:stretch">
          ${uaBox('Synced machines', `
            <div class="row g15">${dot('done')}<span>This Mac</span><span class="xs ph" style="margin-left:auto">Local</span></div>
            <div class="row g15">${dot('done')}<span>devbox1</span><span class="xs ph" style="margin-left:auto">Tailscale</span></div>
            <div class="row g15">${dot('done')}<span>proton</span><span class="xs ph" style="margin-left:auto">Tailscale</span></div>
            <div class="row g15">${dot('idle')}<span>t3-home</span><span class="xs ph" style="margin-left:auto">SSH + TS</span></div>
          `, { sub: '4 saved', icon: 'server' })}
          ${uaBox('Synced settings', `
            <span>Theme: <b>JetBrains Dark</b></span>
            <span>Accent: <b>Blue</b> · Sounds: <b>On</b></span>
            <span>Favorite models: <b>4 pinned</b></span>
            <span>MCP servers: <b>3 definitions</b></span>
          `, { sub: 'rev 16 · 12s ago', icon: 'cloud' })}
        </div>`,
      ], { w: 720 }), { w: 720, h: 330 }),
    },
  ],
});

// 8. Sign In & Create Account flow.
TOPICS.push({
  id: 'signin-dialog', section: 'Where It Lives', title: 'Sign In & Create Account UI',
  size: 'medium', rec: 'A',
  ask: 'When you sign in from Settings or Welcome, should it use a modal dialog, an inline Settings form, or browser login on desktop?',
  now: 'Nothing yet (Add Machine uses a centered modal dialog).',
  options: [
    {
      key: 'A', name: 'Modal dialog with Sign In / Create toggle', from: 'agentZ Add Machine modal',
      desc: 'Same centered modal used by Add Machine, with a segmented [Sign In | Create Account] toggle at the top, Username + Password fields, inline errors, and Enter to submit. Identical on desktop and web.',
      good: 'Consistent with Add Machine; works right from Welcome, sidebar footer, or Settings.',
      cost: 'Modal over dimmed window.',
      mock: () => naPiece(`<div style="padding:18px;display:grid;place-items:center">${naDialog('agentZ Account', `<div class="col" style="gap:12px">
        <div class="seg" style="align-self:flex-start"><span class="on">Sign In</span><span>Create Account</span></div>
        <div class="col" style="gap:4px"><span class="xs mu">Username</span>${naField('ahrorbek')}</div>
        <div class="col" style="gap:4px"><span class="xs mu">Password</span>${naField('••••••••••••••••', { focus: true })}</div>
      </div>`, { w: 390, sub: 'Syncs with https://agent.1lc.uz', buttons: `${naBtn('Cancel', { ghost: true })}${naBtn('Sign In', { primary: true })}` })}</div>`, { w: 460, h: 290 }),
    },
    {
      key: 'B', name: 'Inline form in Settings › Account', from: 't3code Settings forms',
      desc: 'No modal: when signed out, Settings › Account displays the Username and Password fields directly inside its section card.',
      good: 'No modal overlay; natural inside Settings.',
      cost: 'Clicking Sign In from the Welcome screen opens Settings.',
      mock: () => naPiece(naPage('Account', [naSection('Sign in to agentZ', [
        `<div class="col" style="padding:14px 16px;gap:10px">
          <div class="row g2"><div class="col grow" style="gap:4px"><span class="xs mu">Username</span>${naField('ahrorbek')}</div><div class="col grow" style="gap:4px"><span class="xs mu">Password</span>${naField('••••••••••••')}</div></div>
          <div class="row" style="justify-content:space-between;margin-top:4px"><span class="xs ac">Create an account instead</span>${naBtn('Sign In', { primary: true })}</div>
        </div>`,
      ])], { w: 460 }), { w: 460, h: 220 }),
    },
    {
      key: 'C', name: 'Browser sign-in with loopback callback on desktop', from: 'Zed / VS Code / Codex login',
      desc: 'Web signs in directly at agent.1lc.uz; desktop clicks “Sign in in browser…”, signs in at agent.1lc.uz (so browser password managers & passkeys work automatically), and hands the session back via localhost callback.',
      good: '1Password / Apple Passwords / Safari Touch ID autofill works natively on desktop.',
      cost: 'If using an E2E vault (topic 1 A), desktop still needs your password once to unlock the vault locally.',
      mock: () => naPiece(naPage('Account', [naSection('Sign in', [
        naRow('Sign in with your browser', 'Opens https://agent.1lc.uz/auth/desktop so your password manager can autofill.', naBtn('Sign In in Browser…', { icon: 'external', primary: true })),
      ])], { w: 460 }), { w: 460, h: 170 }),
    },
  ],
});

// 9. Cloudflare Worker + D1 layout.
TOPICS.push({
  id: 'cloudflare-layout', section: 'Hosting & Operations', title: 'Cloudflare Worker & D1 setup',
  size: 'wide', rec: 'A',
  ask: 'Today site/web/wrangler.jsonc serves static assets only. How should the account API and D1 database be hosted?',
  now: 'site/web/wrangler.jsonc deploys static files from target/web to agent.1lc.uz with no Worker code and no D1 database.',
  options: [
    {
      key: 'A', name: 'Same agentz-web Worker (/api/*) + one D1 DB', from: 'Cloudflare Workers with Static Assets',
      desc: 'Add main: "worker/index.ts" and one D1 binding (DB) to site/web/wrangler.jsonc. Static SPA assets keep serving at /, while /api/auth/* and /api/sync/* run on the exact same origin with HttpOnly cookies and zero CORS setup.',
      good: 'One deploy (existing web.yml workflow), same-origin cookies, free Cloudflare D1 tier.',
      cost: 'Adds a small TypeScript Worker (~300 lines) and SQL migrations under site/web/.',
      mock: () => naPiece(`<div class="col" style="padding:20px 24px;gap:12px">
        <div class="row" style="justify-content:space-between"><span class="b5">Single Worker on agent.1lc.uz</span>${uaBadge('Zero CORS · One deploy', 'ok')}</div>
        <div class="row" style="align-items:stretch;gap:8px">
          ${uaBox('agent.1lc.uz (agentz-web)', `
            ${uaCodeLine('GET  /*          → static target/web (SPA)', 't')}
            ${uaCodeLine('POST /api/auth/* → login, register, sessions', 'ac')}
            ${uaCodeLine('GET/PUT /api/sync → encrypted vault / settings', 'ok')}
          `, { icon: 'globe', tone: 'ac' })}
          ${uaArrow('D1 binding', 'ok')}
          ${uaBox('Cloudflare D1 (agentz-db)', `
            ${uaCodeLine('users (id, username, salt, auth_hash)', 'mu')}
            ${uaCodeLine('sessions (id, user_id, device, expires)', 'mu')}
            ${uaCodeLine('sync_blobs (user_id, rev, payload, updated)', 'ok')}
          `, { icon: 'database', tone: 'ok' })}
        </div>
      </div>`, { w: 960, h: 205 }),
    },
    {
      key: 'B', name: 'Separate API Worker (api.agent.1lc.uz) + D1', from: 'Split frontend & backend',
      desc: 'Keep agent.1lc.uz purely static assets and deploy a separate Cloudflare Worker at api.agent.1lc.uz bound to D1, with CORS allowed for https://agent.1lc.uz and desktop bearer tokens.',
      good: 'Static site deploy stays completely separate from API deploys.',
      cost: 'Two Wrangler configs, extra DNS route, and cross-origin cookie/CORS handling.',
      mock: () => naPiece(`<div class="col" style="padding:20px 24px;gap:12px">
        <div class="row" style="justify-content:space-between"><span class="b5">Split static site + API Worker</span>${uaBadge('2 deploys · CORS', 'mu')}</div>
        <div class="row" style="align-items:stretch;gap:8px">
          ${uaBox('agent.1lc.uz', `
            ${uaCodeLine('Static WASM + HTML only', 'mu')}
            <span class="xs mu">Unchanged site/web/wrangler.jsonc</span>
          `, { icon: 'globe' })}
          ${uaArrow('CORS fetch', 'mu')}
          ${uaBox('api.agent.1lc.uz', `
            ${uaCodeLine('POST /auth/* · GET/PUT /sync', 'ac')}
            <span class="xs mu">Separate Worker + deploy job</span>
          `, { icon: 'server', tone: 'ac' })}
          ${uaArrow('D1 binding', 'ok')}
          ${uaBox('Cloudflare D1', `
            ${uaCodeLine('users · sessions · sync_blobs', 'ok')}
          `, { icon: 'database', tone: 'ok' })}
        </div>
      </div>`, { w: 960, h: 195 }),
    },
    {
      key: 'C', name: 'Same Worker as A + custom Server URL option', from: 'Bitwarden self-host server URL',
      desc: 'Same single Worker + D1 as A, plus a collapsible “Sync server” URL field in the Sign In dialog (defaults to https://agent.1lc.uz) so anyone self-hosting their own Worker + D1 can point agentZ at it.',
      good: 'Zero friction for you (defaults to agent.1lc.uz) while keeping self-hosting first-class.',
      cost: 'One tiny collapsible URL field in Sign In.',
      mock: () => naPiece(`<div class="row" style="padding:18px 24px;gap:16px;align-items:center">
        <div class="col grow" style="gap:8px">
          <span class="b5">Single Worker + optional self-host URL</span>
          <span class="sm mu">Defaults to <code>https://agent.1lc.uz</code> out of the box. Advanced users can deploy <code>site/web</code> to their own Cloudflare account and point the app there.</span>
          ${uaCodeLine('wrangler d1 create agentz-db && wrangler deploy', 'ok')}
        </div>
        ${naDialog('Sign In', `<div class="col" style="gap:8px">
          ${naField('ahrorbek')}
          ${naField('••••••••••••••••')}
          <div class="col" style="gap:3px;padding-top:4px;border-top:1px solid var(--bv)"><span class="xs ph row g1">${ic('chev-down', 'xs')}Sync server</span>${naField('https://agent.1lc.uz', { mono: true })}</div>
        </div>`, { w: 320, buttons: naBtn('Sign In', { primary: true }) })}
      </div>`, { w: 960, h: 245 }),
    },
  ],
});
