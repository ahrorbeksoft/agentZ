// Devin Fusion round, defaults and agent control: defaults (3), what orchestrators see and pass
// (4), when they should pick fusion (5), and smaller finds (7). Sizes in the mocks are computed
// from Devin's real list (devin-models.js) as the tool returns it, compact JSON.

// ---- Settings mock --------------------------------------------------------------------------

const dfDrop = (value, w = 170) => `<span style="width:${w}px;height:28px;padding:0 8px;display:inline-flex;align-items:center;gap:6px;border-radius:7px;border:1px solid ${MP6C.line};background:rgba(255,255,255,.04);font-size:12px;color:${MP6C.text};flex:none"><span style="flex:1;min-width:0;${mp7Trunc}">${value}</span>${dfSvg(DF_PATHS.chevronDown, 12, MP6C.muted)}</span>`;

// A Settings › Agents › Devin › Defaults page: rows of a label, a muted description and controls.
function dfSettings(rows, { w = 640, h = 330, title = 'Defaults', crumb = 'Devin' } = {}) {
  const body = rows.map((row) => row.heading
    ? `<div style="padding:14px 0 4px;color:${MP6C.muted};font-size:11px;font-weight:600">${row.heading}</div>`
    : `<div style="display:flex;align-items:center;gap:12px;padding:10px 0;border-bottom:1px solid ${MP6C.line}">
      <div style="flex:1;min-width:0;display:flex;flex-direction:column;gap:2px">
        <span style="font-size:13px;color:${MP6C.text}">${row.label}</span>
        ${row.desc ? `<span style="font-size:11px;color:${MP6C.muted};line-height:1.35">${row.desc}</span>` : ''}
      </div>
      <div style="display:flex;align-items:center;gap:6px;flex:none">${row.controls}</div>
    </div>`).join('');
  return `<div class="m" style="width:${w}px;height:${h}px;background:${MP6C.canvas};font-family:${DF_FONT};color:${MP6C.text};padding:18px 24px;display:flex;flex-direction:column">
    <div style="font-size:11px;color:${MP6C.muted}">Agents › ${crumb}</div>
    <div style="font-size:16px;font-weight:600;margin:4px 0 6px">${title}</div>
    ${body}
  </div>`;
}

const DF_SHARED_NOTE = 'Shared by every account unless one keeps its own (Account settings).';

TOPICS.push({
  id: 'defaults',
  section: 'Defaults',
  title: 'Default fusion pairing',
  size: 'wide',
  rec: 'C',
  now: 'Settings › Agents › Devin › Defaults keeps one model value and one Thinking level, shared by the accounts unless one keeps its own: today <code>claude-opus-5-5-medium</code> at High. A pairing is just one of the 185 values in its Model menu. Devin\'s own CLI keeps a preferred variant per family in <code>~/.config/devin/config.json</code> (<code>agent.preferred_family_models</code>: swe-2 → swe-2-max, gpt-5.6-sol → gpt-5-6-sol-medium, gpt-6-astra → gpt-6-astra-low, fusion → fusion-claude-opus-5-5-high-sidekick-swe-2-high, claude-fable-5-1 → claude-fable-5-1-medium). That\'s the CLI\'s own home; agentZ\'s Devin accounts have their own config, which holds only <code>{"version": 1}</code>. Those ids are the CLI\'s, effort included: ACP refuses <code>fusion-claude-opus-5-5-high-sidekick-swe-2-high</code> ("Invalid value … for config option \'model\'"); its ACP form is <code>…-medium-sidekick-swe-2-high</code> with Thinking on High.',
  issues: ['No "the pairing I use" separate from the model I use: picking Fusion or asking an orchestrator for fusion has nothing to start from.'],
  options: [
    {
      key: 'A', name: 'Today: the default is one model value', from: 'agentZ today',
      desc: 'A pairing is a default like any model, chosen from the Model menu\'s 185 values. Nothing else remembered.',
      good: 'Nothing to build.', cost: 'Topic 1\'s Fusion row (B, C, D) and topic 4\'s <code>model: "fusion"</code> have no pairing to start from unless fusion is the default model.',
      mock: () => dfSettings([
        { label: 'Model', desc: DF_SHARED_NOTE, controls: dfDrop('Claude Opus 5.5', 230) },
        { label: 'Thinking', controls: dfDrop('High') },
        { label: 'Mode', controls: dfDrop('Bypass Permissions') },
      ], { h: 240 }),
    },
    {
      key: 'B', name: 'A default pairing beside the default model', from: 'new (Defaults page rows)',
      desc: 'A "Fusion pairing" row under Model: <b>Lead</b> and <b>Sidekick</b> menus (11 each; a sidekick Devin doesn\'t pair with the lead is dimmed). Shared like the others, per account when it keeps its own. Picking Fusion in the picker, and an orchestrator\'s <code>model: "fusion"</code>, start from it.',
      good: 'One place, the defaults page you know.', cost: 'Every pick of a different pairing in the picker is forgotten next time unless you change it here.',
      mock: () => dfSettings([
        { label: 'Model', desc: DF_SHARED_NOTE, controls: dfDrop('Claude Opus 5.5', 230) },
        { label: 'Fusion pairing', desc: 'Used when you pick Fusion, and when an orchestrator asks Devin for fusion.', controls: `${dfDrop('Claude Opus 5.5', 150)}<span style="color:${MP6C.muted};font-size:12px">+</span>${dfDrop('SWE-2 High', 130)}` },
        { label: 'Thinking', controls: dfDrop('High') },
        { label: 'Mode', controls: dfDrop('Bypass Permissions') },
      ], { h: 300 }),
    },
    {
      key: 'C', name: 'B, and each lead remembers its last sidekick', from: 'Devin\'s CLI (a preferred variant per family)',
      desc: 'B\'s default pairing, plus: whenever a pairing is used, agentZ remembers that lead\'s sidekick (per account, in the account\'s settings, like the last picks). A lead row in the picker (topic 1 C) uses its remembered sidekick, else the default\'s. Orchestrators asking for a lead without a sidekick get the same.',
      good: 'What you last ran with each lead comes back; works with 1 C\'s lead rows and with orchestrators.', cost: 'Two sources (default, last) to explain; the row\'s muted "+ SWE-2 High" shows which.',
      mock: () => dfSettings([
        { label: 'Model', desc: DF_SHARED_NOTE, controls: dfDrop('Claude Opus 5.5', 230) },
        { label: 'Fusion pairing', desc: 'A lead you\'ve used keeps its last sidekick; this pairing is the start.', controls: `${dfDrop('Claude Opus 5.5', 150)}<span style="color:${MP6C.muted};font-size:12px">+</span>${dfDrop('SWE-2 High', 130)}` },
        { heading: 'Remembered sidekicks' },
        { label: 'GPT-6.3 Astra', desc: 'Last used 2 days ago', controls: `<span style="font-size:12px;color:${MP6C.muted}">+ SWE-2 Medium</span><span style="font-size:11px;color:${MP6C.accent}">Forget</span>` },
      ], { h: 340 }),
    },
    {
      key: 'D', name: 'B, seeded once from Devin\'s own config', from: 'Devin\'s CLI config (read only)',
      desc: 'When Devin\'s first account is added (or on a "Use Devin\'s preferences" button), agentZ reads <code>agent.preferred_family_models</code> from <code>~/.config/devin/config.json</code> once, read only, and fills the default pairing (fusion-claude-opus-5-5-high-sidekick-swe-2-high → Claude Opus 5.5 at High + SWE-2 High).',
      good: 'Starts where your Devin CLI already is.', cost: 'Reads the CLI\'s home, which agentZ otherwise leaves alone (accounts have their own config, empty here); its ids need translating to ACP\'s (the lead\'s effort becomes Thinking), and on another machine there may be no such file.',
      mock: () => dfSettings([
        { label: 'Model', desc: DF_SHARED_NOTE, controls: dfDrop('Claude Opus 5.5', 230) },
        { label: 'Fusion pairing', desc: 'From your Devin CLI\'s preferences: Claude Opus 5.5 at High with SWE-2 High.', controls: `${dfDrop('Claude Opus 5.5', 150)}<span style="color:${MP6C.muted};font-size:12px">+</span>${dfDrop('SWE-2 High', 130)}` },
        { label: 'Thinking', controls: dfDrop('High') },
        { label: '', desc: '', controls: `<span style="height:26px;padding:0 10px;display:inline-flex;align-items:center;border-radius:7px;border:1px solid ${MP6C.line};font-size:12px;color:${MP6C.text}">Use Devin's preferences</span>` },
      ], { h: 320 }),
    },
  ],
});

// ---- Orchestrator payloads ------------------------------------------------------------------

const DF_MODES = [['accept-edits', 'Code'], ['smart', 'Smart'], ['ask', 'Ask'], ['plan', 'Plan'], ['bypass', 'Bypass Permissions']].map(([id, name]) => ({ id, name }));
const DF_ACCOUNTS = ['4', '5', '6'];
const dfIdName = (list) => list.map(([id, name]) => ({ id, name }));
const dfPretty = (value) => JSON.stringify(value, null, 1).replace(/\n\s*(\]|\})/g, ' $1').replace(/\{\n\s+/g, '{ ').replace(/,\n\s+(?="(name|isDefault)")/g, ', ');

// Today's Devin entry, every model shown (none hidden), as orchestrator_capabilities builds it.
function dfToday() {
  const models = dfIdName(DEVIN_MODELS);
  const efforts = [{ id: 'medium', name: 'Medium' }, { id: 'high', name: 'High' }, { id: 'max', name: 'Max' }];
  return {
    agentId: 'devin', name: 'Devin', models, efforts, modes: DF_MODES, canRunChildTask: true,
    accounts: DF_ACCOUNTS.map((account, index) => ({ account, name: `Account ${account}`, isDefault: index === 0, models, efforts, modes: DF_MODES })),
  };
}

const DF_ABOUT = 'Fusion: the lead plans, reviews and answers; the sidekick, which costs a fraction of the lead, reads, edits and runs.';
const dfLeadFamily = (lead) => lead.family;

// Option B's entry: models without the pairings, fusion as leads and sidekicks, accounts that
// offer the same as the agent say so.
function dfStructured() {
  const unpaired = [];
  DF_LEADS.forEach((lead) => DF_SIDEKICKS.forEach((side) => { if (!dfPaired(lead.id, side.id)) unpaired.push([lead.family, side.id]); }));
  return {
    agentId: 'devin', name: 'Devin',
    models: dfIdName(DF_PLAIN),
    efforts: [{ id: 'medium', name: 'Medium' }, { id: 'high', name: 'High' }, { id: 'max', name: 'Max' }],
    effortsDependOnModel: true,
    fusion: {
      about: DF_ABOUT,
      leads: DF_LEADS.map((l) => ({ id: l.family, name: l.name })),
      sidekicks: DF_SIDEKICKS.map((k) => ({ id: k.id, name: k.name })),
      unpaired,
      default: { lead: 'claude-opus-5-5', sidekick: 'swe-2-high' },
    },
    modes: DF_MODES, canRunChildTask: true,
    accounts: DF_ACCOUNTS.map((account, index) => ({ account, name: `Account ${account}`, isDefault: index === 0, sameAsAgent: true })),
  };
}

// Option C's: the pairings' ids kept, listed by lead.
function dfByLead() {
  const byLead = {};
  DF_FUSION.forEach((f) => { (byLead[f.lead] = byLead[f.lead] || []).push(f.sidekick); });
  return {
    agentId: 'devin', name: 'Devin', models: dfIdName(DF_PLAIN),
    fusionIds: 'fusion-<lead>-sidekick-<sidekick>', fusionByLead: byLead,
    efforts: [{ id: 'medium', name: 'Medium' }, { id: 'high', name: 'High' }, { id: 'max', name: 'Max' }],
    modes: DF_MODES, canRunChildTask: true,
    accounts: DF_ACCOUNTS.map((account, index) => ({ account, name: `Account ${account}`, isDefault: index === 0, sameAsAgent: true })),
  };
}

// Option D's: B with topic 2's families and per-model efforts.
function dfFamilies() {
  const structured = dfStructured();
  const families = [];
  DF_PLAIN.forEach(([id, name]) => {
    const { family, effort } = dfSplitEffort(id.replace(/-priority$/, ''));
    const base = family.replace(/-(thinking-1m|thinking|1m)$/, '');
    let entry = families.find((f) => f.id === base);
    if (!entry) { entry = { id: base, name: dfStripEffortName(name).replace(/ (Priority|Thinking 1M|Thinking|1M)$/, ''), startsAt: effort || undefined }; families.push(entry); }
    const variant = id.endsWith('-priority') ? 'priority' : (family.match(/-(thinking-1m|thinking|1m)$/) || [])[1];
    if (variant) (entry.variants = entry.variants || []).push(variant);
  });
  return { ...structured, models: families };
}

// Option E's: what's shown in the picker, and a count.
function dfOnDemand() {
  const shown = ['swe-2-1-medium', 'claude-opus-5-5-medium', 'gpt-6-3-astra-medium', 'gemini-4-neon-high'];
  return {
    agentId: 'devin', name: 'Devin',
    models: dfIdName(DEVIN_MODELS.filter(([id]) => shown.includes(id))),
    moreModels: { count: 185, fusionPairings: 118, tool: 'agent_models' },
    efforts: [{ id: 'medium', name: 'Medium' }, { id: 'high', name: 'High' }, { id: 'max', name: 'Max' }],
    modes: DF_MODES, canRunChildTask: true,
    accounts: DF_ACCOUNTS.map((account, index) => ({ account, name: `Account ${account}`, isDefault: index === 0, sameAsAgent: true })),
  };
}

const dfSize = (value) => { const text = JSON.stringify(value); return `${dfKb(text)} KB ≈ ${dfTokens(text).toLocaleString('en')} tokens`; };

// Two panels: Devin's capabilities entry and a delegate_task call with its answer.
function dfAgentMock(entry, call, { note = '', excerpt } = {}) {
  const left = dfCode(excerpt || dfPretty(entry), { w: 520, h: 430, title: 'orchestrator_capabilities · Devin\'s entry', footer: `Devin's entry, 3 accounts: <b style="color:${MP6C.text};margin-left:4px">${dfSize(entry)}</b>` });
  const right = dfCode(call, { w: 460, h: 430, title: 'delegate_task' });
  return dfStage([[left, ''], [right, '']], { w: 520 + 460 + 28 + 48, h: 430 + 70 + (note ? 24 : 0), note });
}

const dfTodayError = () => `Devin's account 4 has no model fusion-claude-opus-5-5-high-sidekick-swe-2-high. Its models: ${DEVIN_MODELS.map(([id]) => id).join(', ')}.`;

TOPICS.push({
  id: 'orchestrators',
  section: 'Agent control',
  title: 'What orchestrators see and pass',
  size: 'wide',
  rec: 'B',
  now: `<code>orchestrator_capabilities</code> lists each agent's shown models as <code>{id, name}</code> (hidden ones left out), its efforts and modes, and for an agent with several accounts the same again per account. With nothing hidden, Devin's entry is the 185 ids four times over: <b>${dfSize(dfToday())}</b>; with your hidden list it is 5 models. <code>efforts</code> are the current model's only (SWE-2's Medium/High/Max, though Claude Opus 5.5 in Devin offers Low–Max). <code>delegate_task</code> takes <code>model</code> (an id or name, exact, hidden ones accepted) and <code>effort</code>, checked against the efforts known <i>before</i> the switch; an effort the new model lacks is then dropped silently. An unknown model answers with every id: ${dfKb(dfTodayError())} KB. agentZ's orchestrator instructions say only "Choose with agentId, account, model and effort … Never switch unasked."`,
  issues: [
    `${dfKb(JSON.stringify(dfToday()))} KB of ids to read to find "Opus with SWE-2", when nothing is hidden.`,
    'Efforts are wrong for most models; a bad effort fails silently after the switch.',
    'No way to say "fusion" or "the pairing the user uses".',
  ],
  options: [
    {
      key: 'A', name: 'Ids as today, efforts made right', from: 'agentZ today',
      desc: 'Keep every id. Fix efforts: list each model\'s efforts where agentZ has seen them (it learns them as models are used), and check <code>effort</code> after the switch, failing with the new model\'s efforts instead of dropping it.',
      good: 'Smallest change; nothing new to learn for orchestrators.', cost: 'Still 185 ids per account; fusion still found by reading names.',
      mock: () => dfAgentMock(dfToday(), `{"agentId": "devin",
 "model": "fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
 "effort": "xhigh", "task": "…"}

→ started (effort xhigh checked after the model switch)

{"agentId": "devin", "model": "swe-2-high", "effort": "low"}

→ effort_unavailable: SWE-2 High on Devin's account 4
  has no effort low. Its efforts: medium, high, max.`, { excerpt: dfPretty({ agentId: 'devin', name: 'Devin', models: dfIdName(DEVIN_MODELS.slice(0, 3)).map((m, i) => ({ ...m, efforts: i === 2 ? ['medium', 'high', 'max'] : ['low', 'medium', 'high', 'xhigh', 'max'] })), '…': '182 more models, then 118 of them fusion' }) }),
    },
    {
      key: 'B', name: 'Fusion as leads and sidekicks; model + sidekick', from: 'new',
      desc: 'Devin\'s entry lists its 67 models, and <code>fusion</code>: a one-line <code>about</code>, 11 <code>leads</code>, 11 <code>sidekicks</code>, the 3 <code>unpaired</code> combinations and the <code>default</code> pairing (topic 3). Accounts that offer what the agent does say <code>sameAsAgent</code>. <code>delegate_task</code> gets one new parameter, <code>sidekick</code>: a lead as <code>model</code> plus a <code>sidekick</code> runs that pairing, <code>model: "fusion"</code> alone runs the default (or the lead\'s last, 3 C), and <code>effort</code> is the lead\'s. agentZ finds the pairing\'s ACP id. A full fusion id is still accepted.',
      good: `${dfSize(dfStructured())} in place of ${dfSize(dfToday())}; the choice is the one a person makes (which lead, which helper); errors name the right list.`, cost: 'A Devin-specific shape in a generic tool; agentZ parses Devin\'s ids to build it, which a new id format would break (it falls back to listing ids).',
      mock: () => dfAgentMock(dfStructured(), `{"agentId": "devin", "model": "Claude Opus 5.5",
 "sidekick": "SWE-2 High", "effort": "high", "task": "…"}
→ started: fusion-claude-opus-5-5-medium-sidekick-swe-2-high,
  Thinking high

{"agentId": "devin", "model": "fusion", "task": "…"}
→ started: the default pairing, Claude Opus 5.5 + SWE-2 High

{"agentId": "devin", "model": "Claude Sonnet 5.5",
 "sidekick": "Claude Sonnet 5.5 Medium"}
→ model_unavailable: Devin has no pairing of Claude Sonnet 5.5
  with Claude Sonnet 5.5 Medium. Its sidekicks for Claude
  Sonnet 5.5: SWE-2 Medium, SWE-2.1 Medium, GPT-6 Luna High,
  GPT-6.1 Terra High, GLM-5.2 High, GPT-5.6 Sol High,
  GPT-6.2 Sol High, SWE-2 High, SWE-2 Flash Max,
  Claude Haiku 5.5 Medium.`, { excerpt: dfPretty({ ...dfStructured(), models: [...dfIdName(DF_PLAIN.slice(0, 3)), '… 64 more'] }) }),
    },
    {
      key: 'C', name: 'Fusion ids listed by lead', from: 'new',
      desc: 'Devin\'s 67 models, then <code>fusionByLead</code>: each lead id with the sidekick ids it pairs with, and the rule to join them (<code>fusion-&lt;lead&gt;-sidekick-&lt;sidekick&gt;</code>). The orchestrator builds and passes the full id; <code>delegate_task</code> is unchanged.',
      good: 'No new parameter; still exact Devin ids.', cost: 'The orchestrator builds ids by a rule (easy to get wrong: the lead id carries its effort); efforts as today.',
      mock: () => dfAgentMock(dfByLead(), `{"agentId": "devin",
 "model": "fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
 "effort": "high", "task": "…"}
→ started

{"agentId": "devin",
 "model": "fusion-claude-opus-5-5-high-sidekick-swe-2-high"}
→ model_unavailable: Devin has no model fusion-claude-opus-
  5-5-high-sidekick-swe-2-high. Its fusion leads: claude-
  opus-5-5-medium, claude-fable-5-2-medium, …`, { excerpt: dfPretty({ ...dfByLead(), models: [...dfIdName(DF_PLAIN.slice(0, 3)), '… 64 more'], fusionByLead: Object.fromEntries(Object.entries(dfByLead().fusionByLead).slice(0, 2)) }) }),
    },
    {
      key: 'D', name: 'B, with families everywhere', from: 'topic 2 D (variants) applied to agent control',
      desc: 'B\'s fusion, and the other models as families too: <code>{id: "swe-2-1", name: "SWE-2.1", startsAt: "medium", variants: ["priority"]}</code>. <code>delegate_task</code> also takes <code>variant</code>. Pairs with 2 D or 2 E.',
      good: `Smallest: ${dfSize(dfFamilies())}. One concept (family + choices) for people and orchestrators.`, cost: 'The most parsing of Devin\'s names; a third parameter; only worth it if the picker shows families too.',
      mock: () => dfAgentMock(dfFamilies(), `{"agentId": "devin", "model": "SWE-2.1",
 "variant": "priority", "effort": "high", "task": "…"}
→ started: swe-2-1-priority, Thinking high`, { excerpt: dfPretty({ ...dfFamilies(), models: [...dfFamilies().models.slice(0, 6), '… more'], fusion: '(as B)' }) }),
    },
    {
      key: 'E', name: 'A short list, the rest on request', from: 'new',
      desc: 'Capabilities list only the models shown in the picker (your hidden list applies, as today) and a count; a new tool <code>agent_models</code> (agentId, account, query) returns the rest, fusion included, when an orchestrator needs one that isn\'t listed.',
      good: 'Smallest first call for every agent; your hiding decides what orchestrators see first.', cost: 'A second round trip for anything unlisted; fusion still found by name search unless combined with B.',
      mock: () => dfAgentMock(dfOnDemand(), `{"agentId": "devin", "query": "opus swe-2"}   ← agent_models
→ [{"id": "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium", …},
   {"id": "fusion-claude-opus-5-5-medium-sidekick-swe-2-high", …},
   …8 more]`),
    },
  ],
});

// ---- Guidance text ------------------------------------------------------------------------

const DF_RULES_NOW = `## agentZ orchestration
…
- Call \`orchestrator_capabilities\` once per thread, before the first
  \`delegate_task\`. Again only after an error or a user-named agent
  change. Choose with \`agentId\`, \`account\`, \`model\` and \`effort\`.
  Agent or model unavailable: say so. Never switch unasked or fall
  back to your own subagents or CLIs.
…`;

TOPICS.push({
  id: 'guidance',
  section: 'Agent control',
  title: 'When an orchestrator picks fusion or a Devin model',
  size: 'wide',
  rec: 'B',
  now: 'Nothing tells an orchestrator what fusion is or when to use it. The orchestration instructions (above, in every thread\'s first prompt) say to choose with <code>model</code> and <code>effort</code> and never to switch unasked; a task without a model runs on the parent\'s model for the same agent, or the agent\'s default. Your rule that subthreads run Claude Opus unless you say otherwise is your own instruction to your agents; agentZ\'s defaults don\'t change in any option. Devin\'s own lead prompt describes fusion: the lead plans, reviews and talks to the user; "the sidekick costs a small fraction of what your own turns cost", and does the reading, editing, running and verifying.',
  issues: ['An orchestrator told "use Devin" can\'t know that fusion exists or what the pairing means without reading 118 names.'],
  options: [
    {
      key: 'A', name: 'Say nothing', from: 'agentZ today',
      desc: 'Orchestrators pick a Devin model or pairing only when you name one; the list (topic 4) is all they see.',
      good: 'No words spent in every prompt.', cost: 'Asking for "Devin with fusion" relies on the orchestrator decoding names.',
      mock: () => dfStage([[dfCode(DF_RULES_NOW, { w: 560, h: 200, title: 'Orchestration instructions (unchanged)' }), '']], { w: 560 + 48, h: 270 }),
    },
    {
      key: 'B', name: 'Describe fusion where it\'s listed', from: 'Devin\'s own description of the sidekick',
      desc: 'Topic 4\'s <code>fusion.about</code>, one sentence in Devin\'s capabilities entry, read only when an orchestrator looks at agents: "Fusion: the lead plans, reviews and answers; the sidekick, which costs a fraction of the lead, reads, edits and runs." <code>delegate_task</code>\'s <code>sidekick</code> description says "only when the user asks for fusion or names a pairing". The instructions don\'t change.',
      good: 'Costs nothing in prompts without Devin; the rule "never switch unasked" stays the only rule.', cost: 'An orchestrator still won\'t suggest fusion on its own (by design).',
      mock: () => dfStage([[dfCode(`"fusion": {
 "about": "${DF_ABOUT}",
 "leads": [ … ], "sidekicks": [ … ],
 "default": {"lead": "claude-opus-5-5", "sidekick": "swe-2-high"}
}

delegate_task.sidekick: "A Devin fusion sidekick from
orchestrator_capabilities' fusion.sidekicks, with model as its
lead (or model \\"fusion\\" for the default pairing). Only when the
user asks for fusion or names a pairing."`, { w: 560, h: 240, title: 'Capabilities entry and tool description' }), '']], { w: 560 + 48, h: 310 }),
    },
    {
      key: 'C', name: 'B, and a line on Devin without a model', from: 'new',
      desc: 'B, plus one line in the orchestration instructions: "Devin asked for without a model: its default (fusion pairing if that\'s the default). Name a model or pairing only when the user does."',
      good: '"Hand this to Devin" lands on what you set in Defaults, not the parent\'s model name (which Devin doesn\'t have).', cost: '~40 tokens in every thread\'s first prompt for an agent-specific case.',
      mock: () => dfStage([[dfCode(`${DF_RULES_NOW.replace('…\n', '')}
+ - An agent asked for without a model runs its default (Devin's may
+   be a fusion pairing). Name a model or pairing only when the user
+   does.`, { w: 560, h: 240, title: 'Orchestration instructions' }), '']], { w: 560 + 48, h: 310 }),
    },
    {
      key: 'D', name: 'Your own hints per model', from: 'new (Settings › Models notes)',
      desc: 'Settings › Agents › Devin › Models gets an optional "When to use" note per model or pairing, written by you ("long refactors: Opus + SWE-2 High"); notes appear in capabilities beside the model.',
      good: 'Your judgment, not agentZ\'s, guides orchestrators.', cost: 'A new field to write and keep current; text in every capabilities call that lists the agent.',
      mock: () => dfSettings([
        { label: 'Claude Opus 5.5 + SWE-2 High', desc: 'Shown in the picker', controls: `<span style="width:280px;height:28px;padding:0 8px;display:inline-flex;align-items:center;border-radius:7px;border:1px solid ${MP6C.line};font-size:12px;color:${MP6C.text}">Long refactors and multi-file changes</span>` },
        { label: 'SWE-2.1', desc: 'Shown in the picker', controls: `<span style="width:280px;height:28px;padding:0 8px;display:inline-flex;align-items:center;border-radius:7px;border:1px solid ${MP6C.line};font-size:12px;color:${MP6C.placeholder}">When to use…</span>` },
      ], { h: 220, title: 'Models' }),
    },
  ],
});

// ---- Smaller finds ------------------------------------------------------------------------

TOPICS.push({
  id: 'also',
  section: 'Also found',
  title: 'Smaller things found along the way',
  size: 'wide',
  type: 'multi',
  rec: 'A,B',
  now: 'Devin marks each model with <code>_meta["cognition.ai/supportsImages"]</code> (10 of its 67 models take no images: SWE-2 Flash and its Priority twin, GLM-5.3, GLM-5.2 and its 1M, Ergo 1.0, Nemotron 3.5 Lightning, Nemotron 3 Ultra, DeepSeek V4 Flash and V4 Pro), which agentZ ignores. The picker opens at the top of the list even when the current model is a pairing 130 rows down. Devin\'s usage read (GetUserStatus) is per account, not per model, so there is nothing per model to show.',
  options: [
    {
      key: 'A', name: 'Open the picker on the current model', from: 'Zed\'s pickers (scroll to the selected item)',
      desc: 'The model list scrolls so the current model\'s row is in view when the picker opens and when a tab is switched to.',
      good: 'With any long list the current model is where you look.', cost: 'None worth naming.',
      mock: () => dfStage([[dfCard({ items: DEVIN_MODELS.slice(60, 70).map(([id, name]) => ({ name, current: id === DEVIN_MODELS[64][0] })), selected: 4, right: dfFusionRight(DEVIN_MODELS[64][1]), scrollbar: { top: 92, height: 15 } }), 'Opens scrolled to the current pairing']], { w: 496 + 48, h: 316 + 80 }),
    },
    {
      key: 'B', name: 'Mark models that take no images', from: 'Devin\'s own _meta',
      desc: 'A muted no-image icon on those rows (tooltip "Takes no images"); attaching an image while one is chosen shows a notice above the composer.',
      good: 'You find out before sending, not from an error.', cost: 'Only Devin sends it today; a Devin <code>_meta</code> key read by name.',
      mock: () => dfStage([[dfCard({ items: DEVIN_MODELS.slice(41, 51).map(([id, name, images]) => ({ name, noImage: !images, current: id === 'glm-5-3-flash-max' })), selected: 7, right: { model: 'GLM-5.3 Flash', efforts: ['Medium', 'High', 'Max'], effort: 'Max', sections: [{ heading: 'Mode', value: 'Bypass Permissions' }] } }), 'No-image marks on Devin\'s rows']], { w: 496 + 48, h: 316 + 80 }),
    },
    {
      key: 'C', name: 'Hide pairings by lead or sidekick in Settings › Models', from: 'agentZ Models tab (groups, round model-visibility)',
      desc: 'If fusion stays a list (1 A or E), Settings › Models groups the pairings under each lead with one switch per lead and per sidekick ("Hide every pairing with GLM-5.2").',
      good: 'You hid 117 pairings one by one; this is 11 switches.', cost: 'Unneeded with 1 B, C or D.',
      mock: () => dfSettings(DF_LEADS.slice(0, 5).map((lead, index) => ({ label: `${lead.name} · ${DF_FUSION.filter((f) => f.lead === lead.id).length} pairings`, desc: index === 0 ? 'Shown: SWE-2 High, SWE-2 Medium' : 'All hidden', controls: mp7Track(DF) })), { h: 330, title: 'Models · Fusion' }),
    },
  ],
});
