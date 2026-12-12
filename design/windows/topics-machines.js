// Windows, part 4: pastures without APFS, a Windows machine over SSH, and the Windows app
// reaching Mac and Linux machines.

// A new thread's checkout menu, as checkout_pickers.rs draws it.
const wnCheckoutMenu = (items, { note = '' } = {}) => waPiece(`<div class="col" style="padding:16px 20px;gap:8px;height:300px"><span class="sm mu">New thread in storefront</span><div class="row g2"><span class="chip">${ic('monitor', 'xs')}This Computer</span><span class="chip" style="border-color:var(--bf);color:var(--t)">${ic('pasture', 'xs')}Pasture${ic('chev-down', 'xs')}</span><span class="chip">${ic('branch', 'xs')}From main</span></div><div class="menu" style="position:relative;width:420px;margin-top:2px">${items.map(([icon, name, sub, state]) => `<div class="it ${state === 'hl' ? 'hl' : ''} ${state === 'dis' ? 'dis' : ''}" style="height:auto;padding:6px 8px;align-items:flex-start">${ic(icon, 'sm')}<span class="col grow" style="gap:1px"><span>${name}</span>${sub ? `<span class="xs" style="color:var(--ph);white-space:normal">${sub}</span>` : ''}</span></div>`).join('')}</div>${note ? `<span class="xs mu" style="width:420px">${note}</span>` : ''}</div>`, { w: 520, h: 300 });

// 14. Pastures.
TOPICS.push({
  id: 'pastures', section: 'Workspaces and machines', title: 'Pastures on Windows',
  size: 'medium', rec: 'A',
  ask: 'A pasture is an instant copy of the project (APFS clones on a Mac, reflinks on Linux). NTFS has no such copy. What does Pasture do on Windows?',
  now: 'Pastures copy with <code>clonefile(2)</code> on macOS, <code>cp --reflink</code> or a full copy on Linux (<code>workspaces/pastures.rs</code>, cow’s <code>create</code>), skipping build folders. Windows has block cloning only on ReFS, which Windows 11’s Dev Drive uses (<code>FSCTL_DUPLICATE_EXTENTS_TO_FILE</code>); a project on NTFS (C:) can only be copied whole. Pastures and skills use symlinks (<code>storage.rs</code>, <code>skills.rs</code>), which Windows allows only with Developer Mode or admin; folders can be junctions instead.',
  options: [
    {
      key: 'A', name: 'Clone on a Dev Drive, copy elsewhere, as Linux does', from: 'cow (reflink, else a full copy), new for ReFS',
      desc: 'On a Dev Drive (ReFS) the pasture is block-cloned: instant, sharing space. On NTFS it’s a full copy without build folders, as on Linux without reflinks; the menu says so before you pick it (“Full copy, about 1.2 GB”).',
      good: 'Pastures work everywhere; fast where they can be.', cost: 'A full copy of a big repository takes time and space on C:.',
      mock: () => wnCheckoutMenu([['folder', 'Local', 'Work in ~\\projects\\storefront'], ['worktree', 'New worktree', 'git worktree, shares the repository'], ['pasture', 'New pasture', 'Full copy, about 1.2 GB (C: can’t clone; a Dev Drive can)', 'hl']]),
    },
    {
      key: 'B', name: 'Only on a Dev Drive', from: 'new',
      desc: 'Pasture is offered only for projects on a ReFS Dev Drive; elsewhere it’s greyed with “Needs a Dev Drive” and worktrees are the choice.',
      good: 'A pasture is always instant, as its name promises.', cost: 'Most projects (on C:) can’t have one.',
      mock: () => wnCheckoutMenu([['folder', 'Local', 'Work in ~\\projects\\storefront'], ['worktree', 'New worktree', 'git worktree, shares the repository', 'hl'], ['pasture', 'New pasture', 'Needs a Dev Drive: this project is on C: (NTFS)', 'dis']]),
    },
    {
      key: 'C', name: 'No pastures on Windows', from: 'new',
      desc: 'Pasture is hidden on Windows; threads work locally or in worktrees.',
      good: 'Nothing to port in pastures.', cost: 'Threads on Windows lose untracked files and ignored setup a pasture would carry.',
      mock: () => wnCheckoutMenu([['folder', 'Local', 'Work in ~\\projects\\storefront'], ['worktree', 'New worktree', 'git worktree, shares the repository', 'hl']]),
    },
  ],
});

// 15. A Windows machine over SSH.
TOPICS.push({
  id: 'ssh-target', section: 'Workspaces and machines', title: 'A Windows machine as an SSH machine',
  size: 'wide', rec: 'A',
  ask: 'winbox, a Windows mini PC, runs OpenSSH Server. Can Add Machine add it from a Mac, as devbox1 is?',
  now: 'Add Machine runs <code>uname -sm</code> over ssh, uploads the matching server to <code>~/.agentz/server/</code> with <code>head -c</code>, and runs <code>agentz-server proxy</code> (<code>agentz_client/src/ssh/session.rs</code>, <code>ssh.rs</code>). All of it assumes a Unix shell; a Windows sshd starts cmd or PowerShell, and kills what a session started when it ends (its job object) unless it breaks away.',
  nowImg: 'img/now-add-machine.png',
  options: [
    {
      key: 'A', name: 'Install as today, in PowerShell', from: 'herdr (remote/attach.rs: detects Windows, installs the package)',
      desc: 'When <code>uname</code> fails, agentZ asks PowerShell for the OS and architecture, uploads <code>agentz-server.exe</code> (with ConPTY’s two files) to <code>~\\.agentz\\server\\</code> the way it uploads today, and runs <code>proxy</code>. The server starts outside sshd’s job (herdr starts it through WMI for this) so it outlives the connection. Updates restart it (topic 8).',
      good: 'Windows machines join like any other, with no setup on them but OpenSSH.', cost: 'A second set of remote commands to keep working.',
      mock: () => waPiece(waPage('Machines', [waSection('Machines', [waMachineRow('mac', `${waRoute('local', '', { label: 'Local' })} · Connected`), waMachineRow('devbox', `${waRoute('ssh', 'devbox1')} · Connected`), waMachineRow('winbox', `${waRoute('ssh', 'sam@winbox')} · Installing server for Windows x86_64 · 62%`, { after: '<span style="height:3px;border-radius:2px;background:var(--hov);margin-top:4px;display:block;width:220px"><i style="display:block;height:3px;width:62%;background:var(--ac);border-radius:2px"></i></span>' })], { right: waMachinesHeader() })]), { h: 330 }),
    },
    {
      key: 'B', name: 'Install with install.ps1 there', from: 'herdr (scp the package and run install.ps1, after asking)',
      desc: 'agentZ copies the release’s package over (scp) and runs <code>install.ps1</code> on winbox, after asking: “winbox runs Windows. Install agentZ’s server there?”, so the server lands where a local install would put it.',
      good: 'One installer for local and remote Windows.', cost: 'Two install paths for the server on Windows; a confirm step the other machines don’t have.',
      mock: () => waOverWindow(waDialog('Install the server on winbox?', '<span class="sm mu" style="line-height:1.5">winbox runs Windows 11 (x86_64). agentZ will copy its server package there and run install.ps1, which installs it in ~\\.agentz and starts it.</span>', { buttons: `${waBtn('Cancel')}${waBtn('Install', { primary: true })}`, w: 460 }), { w: 760, h: 380 }),
    },
    {
      key: 'C', name: 'Not in this release', from: 'new',
      desc: 'Add Machine says “winbox runs Windows: install agentZ there and use it on that PC” and stops. Windows runs the app locally only, for now.',
      good: 'Smallest first release.', cost: 'A headless Windows box can’t be worked on from a Mac.',
      mock: () => waOverWindow(waDialog('Add Machine', `<div class="col" style="gap:6px"><span class="sm mu">SSH address</span>${waField('sam@winbox', { focus: true })}</div><span class="row g15 sm" style="color:var(--warn)">${ic('alert', 'xs')}winbox runs Windows. Machines over SSH must run macOS or Linux for now.</span>`, { buttons: `${waBtn('Cancel')}${waBtn('Add', { primary: true })}`, w: 460 }), { w: 760, h: 380 }),
    },
  ],
});

// 16. The Windows app reaching other machines.
TOPICS.push({
  id: 'ssh-client', section: 'Workspaces and machines', title: 'The Windows app reaching Mac and Linux machines',
  size: 'wide', rec: 'A',
  ask: 'On Windows, which SSH does the app use to reach devbox1 and studio?',
  now: 'The app runs OpenSSH’s <code>ssh</code> with <code>BatchMode</code> and a shared ControlMaster (<code>ssh/session.rs</code>: <code>ControlMaster=auto</code>, <code>ControlPersist=600</code>), so uploads, forwarded ports and the proxy share one login. Windows 10 and 11 ship OpenSSH’s <code>ssh.exe</code>, but its Windows port doesn’t support ControlMaster.',
  options: [
    {
      key: 'A', name: 'Windows’ ssh.exe, one connection per use', from: 'Zed (system ssh on Windows), herdr',
      desc: 'agentZ runs <code>C:\\Windows\\System32\\OpenSSH\\ssh.exe</code>, which reads <code>~\\.ssh\\config</code> and uses Windows’ ssh-agent service. Without ControlMaster, each upload, forwarded port and the proxy is its own login; with a key in the agent that’s quick. The machine’s row reads as today.',
      good: 'Nothing to bundle; the SSH people already set up.', cost: 'Several logins per machine (slower to connect; passphrase prompts if the agent isn’t running); the stuck-connection recovery built on the master doesn’t apply.',
      mock: () => waPiece(waPage('Machines', [waSection('Machines', [waMachineRow('pc', `${waRoute('local', '', { label: 'Local' })} · Connected`, { buttons: waIbtn('rotate', { tip: 'Restart Server…' }) }), waMachineRow('devbox', `${waRoute('ssh', 'devbox1')} · Connected`), waMachineRow('studio', `${waRoute('ssh', 'studio.local')} · Connected`)], { right: waMachinesHeader() })]), { h: 330 }),
    },
    {
      key: 'B', name: 'An SSH client built into agentZ', from: 'new (a Rust SSH library)',
      desc: 'agentZ speaks SSH itself, one connection per machine carrying everything (as a master would), reading <code>~\\.ssh\\config</code> and keys, and asking Windows’ ssh-agent or Pageant for them.',
      good: 'One login per machine, as on a Mac.', cost: 'Reimplements what OpenSSH does (config, ProxyJump, known hosts, agents); one more security-critical piece to keep.',
      mock: () => wnFlow([[wnBox('agentZ', 'built-in SSH client'), wnArrow('one connection'), wnBox('devbox1', 'proxy, uploads, ports multiplexed', { accent: true })], [wnBox('reads', '~\\.ssh\\config, keys, known_hosts'), wnArrow(''), wnBox('Windows ssh-agent / Pageant', 'for keys with passphrases')]], { w: 760 }),
    },
    {
      key: 'C', name: 'Git for Windows’ ssh when it’s there, else A', from: 'new',
      desc: 'Git for Windows bundles an MSYS2 build of OpenSSH whose ControlMaster may work; agentZ prefers it when found.',
      good: 'Possibly a shared connection without new code.', cost: 'Not verified; a different ssh than people configured, with its own agent and known hosts.',
      mock: () => wnFlow([[wnBox('agentZ'), wnArrow('if found'), wnBox('C:\\Program Files\\Git\\usr\\bin\\ssh.exe', 'ControlMaster, maybe', { accent: true, w: 300 })], ['<div style="width:200px;flex:none"></div>', wnArrow('otherwise'), wnBox('C:\\Windows\\System32\\OpenSSH\\ssh.exe', 'one connection per use', { w: 300 })]], { w: 760 }),
    },
  ],
});
