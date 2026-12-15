// Today, approximately: each call as agentZ stored it, drawn the way the app draws it now: the
// stored title (a command's with "Ran"), a chevron when it has text or input, and opened, the text
// as printed or the input's JSON. For the board's "Today" of the screen topics.

function todayCall(call) {
  const s = call.stored || { title: call.title, kind: call.kind, status: call.status, text: '', input: !!call.input };
  const icon = s.kind === 'execute' ? 'terminal' : s.kind === 'read' ? 'file' : s.kind === 'edit' ? 'pen' : s.kind === 'search' ? 'search' : 'hammer';
  const label = s.kind === 'execute' && !/^(Ran|Read|Wrote|Running) /.test(s.title) ? `<span>Ran</span><span class="mono-t trunc">${esc(s.title)}</span>` : `<span class="trunc">${esc(s.title)}</span>`;
  const body = s.text ? `<div class="printed">${esc(s.text.slice(0, 1500))}</div>` : s.diffs ? `<div class="kv dim">${s.diffs} diff${s.diffs > 1 ? 's' : ''}</div>` : s.images ? `<div class="img-ph" style="aspect-ratio:16/10"><span>${ic('image', 'sm')}image</span></div>` : s.input && !['execute', 'edit'].includes(s.kind) ? `<div class="printed">${esc(JSON.stringify(call.input, null, 2).slice(0, 800))}</div>` : '';
  const openable = !!(s.text || s.diffs || s.images || s.input);
  const failed = s.status === 'failed' ? `<span style="color:#d07277;display:inline-flex">${ic('x', 'xs')}</span>` : '';
  return `<div class="tc" ${openable ? 'onclick="this.classList.toggle(\'open\')"' : ''}><div class="r can"><span class="ri">${ic(icon, 'sm')}</span><span class="lab">${label}</span>${failed}${openable ? `<span class="chev dim">${ic('chev-down', 'xs')}</span>` : ''}</div><div class="tc-body" style="margin:2px 0 6px 30px;border:1px solid var(--bv);border-radius:6px;overflow:hidden">${body || '<div style="height:6px"></div>'}</div></div>`;
}
function todayPage() {
  const which = location.hash.slice(1) || 'gallery';
  const columns = AGENT_IDS.map((agent) => {
    let html = agentHead(agent);
    if (which === 'runs') html += (DATA.runs[agent] || []).filter((call) => !/^Ran hook/.test(call.title)).map(todayCall).join('');
    else html += everyTool(agent).map((tool) => `<div class="cat"><span class="mono-t" style="text-transform:none;letter-spacing:0">${esc(tool.name)}</span> · ${plural(tool.count, 'call')}</div>` + tool.variants.map(([variant, entry]) => `<div class="vnote">${esc(variant)} · ${plural(entry.count, 'time')}</div>` + (entry.not_kept ? '<div class="none-cell">agentZ keeps no copy of it</div>' : todayCall(entry.sample))).join('')).join('');
    return thread(html, 560);
  }).join('');
  document.body.innerHTML = `<div class="m" style="width:1764px;height:auto"><div class="cols">${columns}</div></div>`;
}
