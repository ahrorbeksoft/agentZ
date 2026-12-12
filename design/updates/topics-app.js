// Updates, part 1: the app. How it learns of a release, where that shows, one Update or two,
// installing and restarting, Settings, and what changed.

const upPage = (heading, sections, options = {}) => naPage(heading, sections, options);
const upStep = (n, title, line) => `<div class="col" style="gap:3px;padding:10px 12px;border:1px solid var(--b);border-radius:8px;background:var(--panel);width:220px"><span class="xs" style="color:var(--ph)">${n}</span><span style="font-size:13px">${title}</span><span class="sm mu">${line}</span></div>`;
const upSteps = (steps, { w = 760, h = 120 } = {}) => naPiece(`<div class="row" style="gap:10px;padding:16px;align-items:stretch">${steps.join(`<span class="row" style="color:var(--ph)">${ic('arrow', 'sm')}</span>`)}</div>`, { w, h });

// 1. Checking for app updates.
TOPICS.push({
  id: 'check', section: 'The app', title: 'Learning of a new release',
  size: 'wide', rec: 'A',
  ask: 'agentZ 0.5.1 is out on GitHub. How does the app find out, and does it download it before you ask?',
  now: 'It never looks. You learn of a release elsewhere and run <code>site/install.sh</code> again, which takes the latest GitHub release, checks it against <code>SHA256SUMS</code> and replaces <code>/Applications/agentZ.app</code> (on Linux <code>~/.local/agentz.app</code>), then says “quit and reopen it”. The app already reads its own release for other machines’ servers (<code>remote_server_binary</code>, cached in <code>remote-servers/&lt;tag&gt;/</code>).',
  issues: ['A development build (no <code>AGENTZ_RELEASE_TAG</code>) has no release to compare with, so it should never check.'],
  options: [
    {
      key: 'A', name: 'Download in the background, then Restart to Update', from: 'Zed’s auto_update (poll hourly, download, install, “Restart to Update”)',
      desc: 'The app asks GitHub for the latest release 15 seconds after it starts, every hour and right after the Mac wakes (t3code’s timing). When it’s newer, it downloads the app for this Mac’s chip, checks it against the release’s SHA256SUMS and installs it beside the running one (topic 4). Only then does anything show: Restart to Update.',
      good: 'One click, and the restart takes a second: nothing to wait for.', cost: 'Downloads every release, even one you skip.',
      mock: () => `<div style="display:flex;flex-direction:column;gap:10px">${upTitleStrip(`${upButton('Downloading agentZ 0.5.1… 42%', { spin: true, dismiss: false })}${upMark('server')}`)}${upTitleStrip(`${upButton('Restart to Update')}${upMark('server')}`)}<span class="sm" style="color:#9aa3b2;font-size:12px">Downloading shows only while you look for it (Zed shows it only for a manual check); the second strip is what you see.</span></div>`,
    },
    {
      key: 'B', name: 'Say it’s there, download on click', from: 't3code’s DesktopUpdates (checks 15 s after start, hourly, on wake; never downloads by itself)',
      desc: 'The same checks, but the app only says “Update available · 0.5.1”. Clicking downloads it with its progress on the button, checks it, then restarts (topic 4).',
      good: 'Nothing downloaded unasked.', cost: 'You wait for the download at the moment you want the update.',
      mock: () => `<div style="display:flex;flex-direction:column;gap:10px">${upTitleStrip(`${upButton('Update available · 0.5.1', { icon: 'arrow-up-circle' })}${upMark('server')}`)}${upTitleStrip(`${upButton('Downloading 0.5.1… 42%', { spin: true, dismiss: false })}${upMark('server')}`)}</div>`,
    },
    {
      key: 'C', name: 'Only a notice to reinstall', from: 'herdr’s auto_update (a notice in the TUI, installing is yours)',
      desc: 'The app checks as A does and shows “agentZ 0.5.1 is out” with the install command to copy. Installing stays <code>install.sh</code>.',
      good: 'No installer in the app.', cost: 'Not an update from within the app.',
      mock: () => `<div style="display:flex;flex-direction:column;gap:10px">${upTitleStrip(`${upButton('agentZ 0.5.1 is out', { icon: 'arrow-up-circle' })}${upMark('server')}`)}<div class="m" style="width:760px;padding:12px 14px;border:1px solid var(--b);border-radius:8px;background:var(--panel);font-size:12.5px"><div class="row g2"><span class="grow mono-font" style="font-size:11.5px">curl -fsSL https://ahrorbeksoft.github.io/agentZ/install.sh | sh</span>${naBtn('Copy', { icon: 'copy' })}</div></div></div>`,
    },
    {
      key: 'D', name: 'Only when you ask', from: 'new',
      desc: 'No checks by itself. Check for Updates (topic 5) looks, then downloads and offers Restart to Update.',
      good: 'No requests to GitHub you didn’t make.', cost: 'You never hear of a release.',
      mock: () => `<div style="display:flex;flex-direction:column;gap:10px">${upTitleStrip(upMark('server'))}<span class="sm" style="color:#9aa3b2;font-size:12px">Nothing shows until you check in Settings or the agentZ menu.</span></div>`,
    },
  ],
});

// 2. Where an available update shows.
TOPICS.push({
  id: 'where', section: 'The app', title: 'Where an update shows',
  size: 'wide', rec: 'C',
  ask: 'The app has 0.5.1 ready and three servers run 0.5.0. Where do you see that, and what’s listed before you click?',
  now: 'Only outdated servers show: each as its machine’s icon at the right of the title bar with an accent dot, “devbox1 · Update available / Runs an older agentz-server” in its tooltip, a click opening Settings › Machines (<code>title_bar.rs</code> <code>render_connection_status</code>). There Update Server and Update All update them.',
  nowImg: 'img/now-machines.png',
  options: [
    {
      key: 'A', name: 'Restart to Update in the title bar', from: 'Zed’s title bar UpdateButton',
      desc: 'A Restart to Update button left of the machine marks, with an x to hide it until the next release; “Update to 0.5.1” in its tooltip. Outdated servers keep their own marks.',
      good: 'As Zed; the app and servers stay separate things.', cost: 'Two kinds of update marks side by side.',
      mock: () => naPiece(`${upTitleBar({ right: `${upButton('Restart to Update')}${upMark('server')}${upMark('server')}` })}${naTip('Update to 0.5.1', 'top:42px;right:250px')}`, { w: 760, h: 90 }),
    },
    {
      key: 'B', name: 'A capsule above Settings', from: 't3code’s SidebarUpdateCapsule',
      desc: 'A rounded capsule at the bottom of the sidebar, “Update available”. Its popover lists what will update, the app and each server with its versions, and the Update button.',
      good: 'As t3code; hovering previews everything.', cost: 'Hidden when the sidebar is.',
      mock: () => upApp({ w: 900, h: 500, footExtra: upCapsule('Update available'), overlay: upPop(upEverythingRows(), 'left:180px;bottom:84px', { footer: naBtn('Update', { primary: true }) }) }),
    },
    {
      key: 'C', name: 'One Update in the title bar, the list on hover', from: 'Zed’s button, with t3code’s hover preview; new merge',
      desc: 'One “Update” button in the title bar covers the app and every outdated server, so outdated servers lose their own marks (offline and needing-attention marks stay). Hovering it lists what will update, as B’s popover; clicking starts it (topic 3).',
      good: 'One place, one word, whatever is out of date.', cost: 'A server alone being old still shows “Update”, which needs the hover to explain.',
      mock: () => naPiece(`${upTitleBar({ right: `${upButton('Update', { dismiss: false })}` })}${upPop(upEverythingRows(), 'top:42px;right:150px', { w: 280 })}`, { w: 760, h: 200 }),
    },
    {
      key: 'D', name: 'Only in Settings', from: 'Today’s Settings › Machines',
      desc: 'Nothing new in the window. Settings › General shows the app’s update (topic 5) and Machines its servers, with today’s marks for servers.',
      good: 'A quiet window.', cost: 'You find out only if you open Settings.',
      mock: () => naPiece(upTitleBar({ right: `${upMark('server')}${upMark('server')}` }), { w: 760, h: 40 }),
    },
  ],
});

// 3. One Update for everything or separate ones.
TOPICS.push({
  id: 'everything', section: 'The app', title: 'One Update for everything, or separate',
  size: 'wide', rec: 'A',
  ask: 'The app and its servers ship together, and a server hands its turns and terminals to the new one. Does one click update the app and every server, or are they separate?',
  now: 'Servers only: Update Server per machine and Update All on Settings › Machines, which hand off live (a turn that can’t be handed over yet, starting or logging in, asks “Stop the running turns and update?”). The app itself is reinstalled by hand. The app is only a window onto its servers, so quitting it stops nothing.',
  options: [
    {
      key: 'A', name: 'One Update, listed in a dialog first', from: 't3code’s UpdateEverythingDialog and useUpdateEverything',
      desc: 'Update opens “Update 4 machines?”: each with its versions, the app marked “restarts last”, and the machines skipped with why (switched off, offline, no way to get the release). Servers move to the app’s new version, then the app restarts. Its footer says what t3code can’t: nothing stops.',
      good: 'You see where it reaches before it does.', cost: 'One more click.',
      mock: () => upOverApp(naDialog('Update 4 machines?', `${upTable([
        ['This app', upArrow(), 'restarts last'],
        ['This Mac', upArrow(), 'server, with the app'],
        ['devbox1', upArrow(), '2 turns running'],
        ['proton', upArrow(), '1 turn running'],
      ])}<span class="row g1 xs mu">${ic('chev-down', 'xs')}1 skipped</span><div class="row xs mu" style="gap:12px;padding-left:16px;margin-top:-8px"><span>studio</span><span>switched off</span></div>`, { sub: `agentZ ${upVer(UP_TO)}`, w: 520, buttons: `<span class="grow sm mu" style="max-width:300px">Nothing stops: running turns and terminals carry over to the new servers.</span>${naBtn('Cancel')}${naBtn('Update', { primary: true })}` }), { w: 900, h: 500, titleRight: upButton('Update', { dismiss: false }) }),
    },
    {
      key: 'B', name: 'One Update, no dialog', from: 'new',
      desc: 'Clicking Update starts at once: the button becomes “Updating · 1 of 4” with each machine’s state in its list, and the app restarts last. A dialog shows only when something would stop (a turn that can’t be handed over yet).',
      good: 'One click.', cost: 'Remote machines change without being listed first.',
      mock: () => naPiece(`${upTitleBar({ right: upButton('Updating · 1 of 4', { spin: true, dismiss: false }) })}${upPop([upListRow('This Mac', 'done', { stateColor: 'ok' }), upListRow('devbox1', 'handing off 4s'), upListRow('proton', 'downloading 12s'), upListRow('This app', 'restarts last')], 'top:42px;right:150px', { w: 280 })}`, { w: 760, h: 180 }),
    },
    {
      key: 'C', name: 'Separate, as today plus the app', from: 'Zed (app) and today’s Update Server',
      desc: 'Restart to Update restarts the app alone. Servers keep their marks and their buttons on Settings › Machines (Update Server, Update All).',
      good: 'Nothing new for servers.', cost: 'Two steps every release, and an app newer than its servers until you do the second (topic 9).',
      mock: () => naPiece(`${upTitleBar({ right: `${upButton('Restart to Update')}${upMark('server')}${upMark('server')}` })}<div style="padding:0 0 0 0">${naPage('Machines', [naSection('Machines', [naMachineRow('devbox', upMachineLine('devbox', `Connected · ${upVer(UP_FROM)}`), { buttons: `${naIbtn('arrow-up-circle', { tip: 'Update Server' })}${naSwitch(true)}${naIbtn('pencil')}` })], { right: naMachinesHeader() })], { w: 760 })}</div>`, { w: 760, h: 250 }),
    },
    {
      key: 'D', name: 'Servers follow the app by themselves', from: 'new',
      desc: 'You update only the app. Once it runs 0.5.1, every connected server that’s older hands off to 0.5.1 by itself whenever nothing there would stop, and says so in a notice; one where something would stop waits for you, marked as today.',
      good: 'One update to think of, ever.', cost: 'Machines change without a click.',
      mock: () => naPiece(`${upApp({ w: 900, h: 420 })}<div class="toast" style="right:16px;bottom:16px"><div class="row g2">${ic('check', 'sm okc')}<span class="grow">Updated devbox1 and proton to 0.5.1</span>${ic('x', 'xs mu')}</div><span class="sm mu" style="display:block;margin-top:4px;padding-left:22px">studio is switched off; it updates when it connects.</span></div>`, { w: 900, h: 420 }),
    },
  ],
});

// 4. Installing the app and restarting.
TOPICS.push({
  id: 'install', section: 'The app', title: 'Installing the app and restarting',
  size: 'wide', rec: 'A',
  ask: 'The verified 0.5.1 is on disk. When does it replace the running app, and does the restart wait or count down?',
  now: '<code>install.sh</code> does it from a shell: on a Mac it mounts the DMG for the chip, copies <code>agentZ.app</code> out with <code>ditto</code> into <code>/Applications</code> (curl doesn’t quarantine it, so the self-signed bundle opens with no notarization); on Linux it unpacks the tar.xz into <code>~/.local/agentz.app</code>. You quit and reopen. Windows is the Windows round’s.',
  issues: ['Whichever is picked, a Mac gets the DMG for its chip, not the running build’s (an Intel build on Apple Silicon moves to the Apple one, as t3code warns), and Linux the tar.xz into <code>~/.local/agentz.app</code>.', 'An app that isn’t where <code>install.sh</code> puts it (a package, a build in <code>target/</code>) doesn’t install itself and says so (topic 5).'],
  options: [
    {
      key: 'A', name: 'Installed once downloaded; Restart only relaunches', from: 'Zed’s auto_update (Installing, then Restart to Update)',
      desc: 'Right after the check, the new app replaces the old one at its place (renamed in, the old bundle moved aside and removed after the restart); the running app goes on from memory. Restart to Update quits and opens the new one at once, and quitting any other way gets you 0.5.1 next time. This Mac’s server comes from the same bundle, so it hands off to 0.5.1 as the app returns.',
      good: 'No countdown needed: restarting stops no work, and nothing’s left to do then.', cost: 'The app on disk is newer than the one running until you restart.',
      mock: () => upSteps([upStep('In the background', 'Download and check', `agentZ-macos-aarch64.dmg against SHA256SUMS`), upStep('Still in the background', 'Swap', '/Applications/agentZ.app is now 0.5.1'), upStep('When you click', 'Restart to Update', 'Quits and opens 0.5.1; This Mac’s server hands off')]),
    },
    {
      key: 'B', name: 'Installed on click, with a countdown and Later', from: 't3code’s updateEverythingRun (5 s, Later)',
      desc: 'Nothing is swapped until you click. Then the capsule counts down “Restart in 5s · Later”, and installs and relaunches when it ends.',
      good: 'The app on disk never changes behind you.', cost: 'A countdown that protects nothing here; t3code needs it because its restart interrupts tasks.',
      mock: () => frame(`<div style="padding:10px 8px">${upCapsule('Restart in 5s', { action: 'Later' })}</div>`, { w: 280, h: 70, style: 'background:var(--panel)' }),
    },
    {
      key: 'C', name: 'Installed on click, restart at once', from: 'new',
      desc: 'As B, without the countdown: clicking swaps the app and relaunches it within a second or two.',
      good: 'Simple; nothing changes until you ask.', cost: 'Quitting without clicking keeps 0.5.0.',
      mock: () => upSteps([upStep('When you click', 'Swap', '/Applications/agentZ.app becomes 0.5.1'), upStep('Then', 'Relaunch', 'The window returns as it was')], { w: 520 }),
    },
    {
      key: 'D', name: 'Only when you quit', from: 'new',
      desc: 'No Restart button: “agentZ 0.5.1 opens next time” in the title bar, and the swap happens as the app quits.',
      good: 'Never interrupts you.', cost: 'A Mac that runs agentZ for weeks never updates.',
      mock: () => upTitleStrip(`${upButton('0.5.1 opens next time', { icon: 'check' })}`),
    },
  ],
});

// 5. Version and checking in Settings.
TOPICS.push({
  id: 'settings', section: 'The app', title: 'The version and Check for Updates',
  size: 'wide', rec: 'D',
  ask: 'Where do you see which agentZ you run, look for an update yourself, or turn the checks off?',
  now: 'Nowhere for the app. Settings › Machines shows a server’s version only when it’s older; the agentZ menu has Settings… and Quit agentZ (<code>main.rs</code> <code>set_menus</code>).',
  nowImg: 'img/now-general.png',
  options: [
    {
      key: 'A', name: 'An Updates section in General', from: 'Zed’s auto_update setting, t3code’s Settings › General update row',
      desc: 'General gets “Updates”: “agentZ 0.5.0 · Up to date, checked 2 minutes ago” with Check Now, and “Download updates automatically” (topic 1). A build that can’t update itself says why: “Runs from target/debug, so it doesn’t update itself.”',
      good: 'Beside the Server switches; searchable.', cost: 'One more section in a long page.',
      mock: () => naPiece(upPage('General', [naSection('Updates', [naRow(`agentZ ${upVer(UP_FROM)}`, 'Up to date · checked 2 minutes ago', naBtn('Check Now', { ghost: true })), naRow('Download updates automatically', 'Checks GitHub hourly and downloads a new release, ready for Restart to Update.', naSwitch(true))]), naSection('Server', [naRow('Start at login', 'Starts the server when you log in, before agentZ opens.', naSwitch(false))])]), { h: 360 }),
    },
    {
      key: 'B', name: 'At the foot of Settings’ list', from: 'new',
      desc: 'Below the last page in Settings’ nav, “agentZ 0.5.0” with a small Check; its states (Checking…, 0.5.1 ready) replace the text.',
      good: 'Always in view in Settings.', cost: 'No place for the automatic switch.',
      mock: () => frame(`<div class="col" style="height:100%;padding:12px 8px;gap:2px;font-size:13px">${['General', 'Appearance', 'Notifications', 'Machines', 'Storage'].map((name, index) => `<div class="row g2" style="height:28px;padding:0 8px;border-radius:6px;${index === 0 ? 'background:var(--sel)' : ''}">${ic(['settings', 'eye', 'bell', 'server', 'save'][index], 'sm mu')}${name}</div>`).join('')}<div class="grow"></div><div class="row g2 sm mu" style="padding:6px 8px;border-top:1px solid var(--bv)"><span class="grow">agentZ ${upVer(UP_FROM)}</span><span style="color:var(--ac)">Check</span></div></div>`, { w: 240, h: 280, style: 'background:var(--panel)' }),
    },
    {
      key: 'C', name: 'Check for Updates… in the agentZ menu', from: 'Zed’s app menu',
      desc: 'The agentZ menu gets Check for Updates…, which checks and answers in the title bar (Zed’s “Up to Date” for a moment, or the button).',
      good: 'Where Mac apps keep it.', cost: 'Only the menu: no version shown, no switch; Linux has no app menu.',
      mock: () => frame(`<div class="menu" style="position:relative;top:8px;left:8px;width:220px"><div class="it">About agentZ</div><div class="it hl">Check for Updates…</div><div class="hr"></div><div class="it">Settings…<span class="kb">⌘,</span></div><div class="hr"></div><div class="it">Quit agentZ<span class="kb">⌘Q</span></div></div>`, { w: 240, h: 170 }),
    },
    {
      key: 'D', name: 'A and C', from: 'Zed (both)',
      desc: 'The Updates section in General, and Check for Updates… in the agentZ menu on a Mac.',
      good: 'Every way people look for it.', cost: 'Two entry points to keep in step.',
      mock: () => `<div style="display:flex;gap:14px;align-items:flex-start">${naPiece(upPage('', [naSection('Updates', [naRow(`agentZ ${upVer(UP_FROM)}`, 'Up to date · checked 2 minutes ago', naBtn('Check Now', { ghost: true })), naRow('Download updates automatically', '', naSwitch(true))])], { w: 560 }), { w: 560, h: 200 })}${frame(`<div class="menu" style="position:relative;top:8px;left:8px;width:200px"><div class="it hl">Check for Updates…</div><div class="hr"></div><div class="it">Settings…<span class="kb">⌘,</span></div><div class="it">Quit agentZ<span class="kb">⌘Q</span></div></div>`, { w: 220, h: 130 })}</div>`,
    },
  ],
});

// 6. What changed.
TOPICS.push({
  id: 'notes', section: 'The app', title: 'What changed in a release',
  size: 'medium', rec: 'C',
  ask: 'Each release has notes on GitHub (generated from its pull requests). Do you see them from the app?',
  now: 'Nowhere in the app; the GitHub release page has them (<code>gh release create --generate-notes</code> in <code>release.yml</code>).',
  options: [
    {
      key: 'A', name: 'Not in the app', from: 'Today',
      desc: 'Release notes stay on GitHub.', good: 'Nothing to build.', cost: 'You don’t learn what an update brought.',
      mock: () => frame('<div style="padding:16px" class="sm mu">Nothing in the app.</div>', { w: 360, h: 60 }),
    },
    {
      key: 'B', name: 'What’s New in the update’s list', from: 't3code’s SidebarUpdateReleaseNotes',
      desc: 'The Update button’s list (topic 2) ends with What’s New, which opens the release on GitHub.',
      good: 'Read before you update.', cost: 'Only while an update waits.',
      mock: () => naPiece(upPop([...upEverythingRows(), `<span class="row g1" style="color:var(--ac)">${ic('external', 'xs')}What’s New in 0.5.1</span>`], 'top:10px;left:10px', { w: 300 }), { w: 340, h: 170 }),
    },
    {
      key: 'C', name: 'A notice after restarting', from: 'Zed’s auto_update_ui (“Updated to Zed …”, View Release Notes)',
      desc: 'The first launch of 0.5.1 shows “Updated to agentZ 0.5.1” in the corner with Release Notes, which opens the GitHub release, and goes away by itself.',
      good: 'Once, right when it matters.', cost: 'A notice each release.',
      mock: () => naPiece(`<div class="toast" style="right:14px;bottom:14px"><div class="row g2">${ic('sparkles', 'sm ac')}<span class="grow">Updated to agentZ 0.5.1</span>${ic('x', 'xs mu')}</div><div class="row" style="justify-content:flex-end;margin-top:8px">${naBtn('Release Notes', { icon: 'external' })}</div></div>`, { w: 360, h: 110 }),
    },
  ],
});
