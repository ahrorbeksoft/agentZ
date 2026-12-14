// Section 2: What Syncs (scope & merge behavior).

// 4. What the account stores and syncs (multi-pick).
TOPICS.push({
  id: 'sync-scope', section: 'What Syncs', title: 'What your account stores and syncs',
  size: 'medium', type: 'multi', rec: ['A', 'B', 'C'],
  ask: 'Which parts of your agentZ setup should follow your account across desktop and web? (Pick any.)',
  now: 'Nothing syncs across devices. App preferences live in local settings.json / localStorage; machine connections live in settings.json + machine-tokens.json.',
  options: [
    {
      key: 'A', name: 'Machines, routes & tokens', from: 'agentZ Machines + network pairing',
      desc: 'Every saved machine (label, machine ID, Tailscale/LAN addresses, pinned cert fingerprint, SSH target for desktop, and device token when vault is enabled). Add a server once and every Mac and browser gets it.',
      good: 'The main pain solved: zero re-pairing when switching browsers or laptops.',
      cost: 'SSH targets are desktop-only (browsers ignore them and use Tailscale/HTTPS routes).',
      mock: () => naPiece(naPage('', [naSection('Synced machines', [
        naMachineRow('devbox', naRoute('ts', 'devbox1.tail4c2e.ts.net') + ' · ' + naTag('Pinned cert'), { buttons: uaBadge('Synced', 'ok', 'check') }),
        naMachineRow('proton', naRoute('ts', 'proton.tail4c2e.ts.net') + ' · ' + naTag('SSH + Tailscale'), { buttons: uaBadge('Synced', 'ok', 'check') }),
      ])], { w: 460 }), { w: 460, h: 245 }),
    },
    {
      key: 'B', name: 'Appearance & app preferences', from: 'AppSettings (settings.json)',
      desc: 'Theme mode, dark/light theme (JetBrains Dark), accent color, notification sounds, sidebar project grouping/order, thread panel layout, favorite models, and Usage/Stats filter defaults.',
      good: 'Every browser and Mac immediately looks and behaves like yours.',
      cost: 'Tiny JSON payload (~3 KB).',
      mock: () => naPiece(naPage('', [naSection('Synced preferences', [
        naRow('Appearance', 'Dark · JetBrains Dark · Blue accent', uaBadge('Synced', 'ok', 'check')),
        naRow('Layout & Favorites', 'Group by repo · 4 favorite models · Sounds', uaBadge('Synced', 'ok', 'check')),
      ])], { w: 460 }), { w: 460, h: 230 }),
    },
    {
      key: 'C', name: 'Shared skills, instructions & MCP list', from: 'agentZ shared setup',
      desc: 'Your global agent instructions, skills catalog metadata, and MCP server definitions (URLs/commands; OAuth secrets only if encrypted vault is picked).',
      good: 'New machines or fresh installs start with your MCP servers and instructions.',
      cost: 'Need clear distinction between global account definitions and per-machine overrides.',
      mock: () => naPiece(naPage('', [naSection('Synced agent setup', [
        naRow('MCP Servers', 'linear · github · svelte-mcp (3 definitions)', uaBadge('Synced', 'ok', 'check')),
        naRow('Instructions & Skills', 'Global rules + 5 installed skill refs', uaBadge('Synced', 'ok', 'check')),
      ])], { w: 460 }), { w: 460, h: 230 }),
    },
    {
      key: 'D', name: 'Default agent behavior for new machines', from: 'Per-machine server settings',
      desc: 'Stores your preferred default agent, model preferences, ACP v2, prompt suggestions, subthread limit, and auto-archive as account defaults (applied to newly connected machines without clobbering existing ones).',
      good: 'Spinning up a fresh VPS automatically inherits your agent defaults.',
      cost: 'Existing machines already own their own server settings, so sync is default-only or opt-in.',
      mock: () => naPiece(naPage('', [naSection('Account defaults', [
        naRow('Default agent & models', 'Devin · Claude Sonnet · ACP v2 on', uaBadge('Default', 'ac')),
        naRow('Threads & Subthreads', 'Subthread limit 4 · Auto-archive 14 days', uaBadge('Default', 'ac')),
      ])], { w: 460 }), { w: 460, h: 230 }),
    },
    {
      key: 'E', name: 'Window background picture', from: 'Appearance › Background',
      desc: 'Uploads your chosen custom window background image (capped size or stored in R2) so every browser and Mac shares the same backdrop.',
      good: 'Complete visual continuity.',
      cost: 'Binary asset storage (D1 blob limit or an extra R2 bucket).',
      mock: () => naPiece(naPage('', [naSection('Background picture', [
        naRow('Custom wallpaper', 'tokyo-night.jpg · 420 KB · Opacity 18%', uaBadge('Synced', 'ok', 'check')),
      ])], { w: 460 }), { w: 460, h: 165 }),
    },
  ],
});

// 5. Sync & conflict behavior.
TOPICS.push({
  id: 'sync-behavior', section: 'What Syncs', title: 'How changes sync and merge across devices',
  size: 'medium', rec: 'B',
  ask: 'You change a theme on your Mac and pair a new server on your phone. How should sync keep them in step?',
  now: 'No sync. Everything is local-only.',
  options: [
    {
      key: 'A', name: 'Silent automatic sync (section-level merge)', from: 'Zed / iCloud settings',
      desc: 'Local changes save immediately (works offline) and push after ~2 seconds. Devices pull on startup, window focus, and every 60s. Machines merge by machine_id (with tombstones for removals) and settings merge by section revision.',
      good: 'Zero prompts; edit theme on Mac and add a server on phone without clobbering either.',
      cost: 'First sign-in on a device with existing local settings merges silently without asking.',
      mock: () => naPiece(`<div class="col" style="padding:18px 20px;gap:12px">
        <div class="row" style="justify-content:space-between"><span class="b5" style="font-size:13px">Background merge</span>${uaBadge('Auto · 2s debounce', 'ok', 'refresh')}</div>
        <div class="col card" style="padding:12px 14px;gap:8px;font-size:12px">
          <div class="row g2">${ic('laptop', 'xs ac')}<span class="b5">This Mac</span><span class="mu">changed theme → JetBrains Dark</span><span class="xs ph" style="margin-left:auto">rev 14</span></div>
          <div class="row g2">${ic('phone', 'xs okc')}<span class="b5">iPhone Safari</span><span class="mu">added machine t3-home</span><span class="xs ph" style="margin-left:auto">rev 15</span></div>
          <div style="height:1px;background:var(--bv)"></div>
          <div class="row g2 okc">${ic('check', 'xs')}<span>Both kept — merged into rev 16 automatically</span></div>
        </div>
      </div>`, { w: 460, h: 185 }),
    },
    {
      key: 'B', name: 'Automatic sync + first-sign-in Merge / Replace', from: 'VS Code Settings Sync',
      desc: 'Ongoing sync is automatic like A, but the very first time you sign in on a device that already has local machines or settings, a quick card asks: Merge with cloud (recommended), Replace local with cloud, or Push local to cloud.',
      good: 'Prevents surprises when signing in on a machine that already has its own setup.',
      cost: 'One dialog on first sign-in (skipped automatically on a blank browser).',
      mock: () => naPiece(`<div style="padding:16px;display:grid;place-items:center">${naDialog('Existing local setup found', `<div class="col" style="gap:8px;font-size:12.5px">
        <span class="mu">This Mac has <b>3 machines</b>; your cloud account has <b>2 machines</b>.</span>
        <div class="col" style="gap:6px;margin-top:2px">
          <div class="row g2" style="padding:8px 10px;border-radius:6px;border:1px solid var(--bf);background:var(--hov)">${ic('merge2', 'sm ac')}<div class="col"><span class="b5">Merge both (recommended)</span><span class="xs mu">Keep all 4 unique machines, use newest settings</span></div></div>
          <div class="row g2" style="padding:8px 10px;border-radius:6px;border:1px solid var(--bv)">${ic('download', 'sm mu')}<div class="col"><span>Use cloud copy</span><span class="xs mu">Replace this device’s local list</span></div></div>
        </div>
      </div>`, { w: 420, buttons: `${naBtn('Cancel', { ghost: true })}${naBtn('Merge & Sync', { primary: true })}` })}</div>`, { w: 460, h: 255 }),
    },
    {
      key: 'C', name: 'Manual Sync / Push / Pull buttons', from: 'Dotfiles / git sync',
      desc: 'Nothing uploads or downloads in the background. You click Sync Now (or Pull / Push) in Settings › Account whenever you want to update.',
      good: 'Total manual control; zero background network requests.',
      cost: 'Easy to forget to push before switching devices.',
      mock: () => naPiece(naPage('', [naSection('Cloud sync', [
        naRow('Last synced 2 hours ago', '2 local changes not uploaded yet (added t3-home).', `<span class="row g15">${naBtn('Pull', { ghost: true })}${naBtn('Push', { primary: true })}</span>`),
      ])], { w: 460 }), { w: 460, h: 185 }),
    },
  ],
});
