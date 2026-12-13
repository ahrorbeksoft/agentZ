// Secret requests, part 1: the card in the thread.

const SC_NOW = 'No tool asks for a secret. An agent can ask in chat, and the user pastes the value into a message; or through an ACP form (an MCP server’s elicitation, the mock’s <code>form</code>), which agentZ draws as its form card with plain text fields. Either way the value goes into the agent’s context, its vendor’s logs and its session files, and agentZ’s transcript keeps it: in the message, or on the row of a form tied to a tool call (<code>ToolAnswer::Answered</code>, “You answered: …”). The only masked field in the app is the API-key login’s (<code>TextInput::masked</code>, with Show Key).';

TOPICS.push({
  id: 'card', section: 'The card', title: 'The card in the thread',
  size: 'wide', rec: 'A',
  ask: 'An agent calls <code>request_secret</code> for a Cloudflare API token. What shows in the thread while it waits?',
  now: SC_NOW, nowImg: 'img/now-form.png',
  issues: ['A form’s field shows what’s typed, and its answer goes to the agent as text.', 'Nothing says where the value goes or for how long.'],
  options: [
    {
      key: 'A', name: 'agentZ’s card, t3code’s contents', from: 'agentZ’s form card (elicitation_card.rs) with t3code’s SecretRequestCard.tsx inside',
      desc: 'The card frame questions and forms already use (header, body, footer), with a lock in the header. Inside, t3code’s: what it’s for and where to get it, an Open button for the page, one masked field with Save securely beside it, and a footer saying where the value goes, with Decline. The tool’s row stays hidden while the card shows, as a question’s does.',
      good: 'Reads as the same kind of thing as every other request in agentZ; t3code’s words were tested against real users.', cost: 'Two styles of footer button exist in agentZ’s cards today (Submit) and here (Save securely): the words differ on purpose.',
      mock: () => scThread({ conv: scAsk + scBefore + scAgentzCard({ typed: 0, focus: true }) + scGen() }),
    },
    {
      key: 'B', name: 't3code’s card as is', from: 't3code SecretRequestCard.tsx',
      desc: 'No header row: the label in bold, the reason under it, the Open button with the full address under it, the field with Save securely, and a footer with the shield note and Decline.',
      good: 'A port of the original, every detail as t3code has it.', cost: 'Looks unlike agentZ’s other request cards (questions, forms, logins), which all have a header row.',
      mock: () => scThread({ conv: scAsk + scBefore + `<div style="border:1px solid var(--b);border-radius:10px;background:${SC.card};padding:12px;margin:4px 0" class="col g2"><div class="b6" style="font-size:14px">${SC.label}</div>${scReason()}<div class="col g1" style="align-items:flex-start">${scOpen()}${scUrl()}</div><div class="row g2">${scSecret({ focus: true })}${scBtn('Save securely')}</div><div class="row g2" style="margin-top:2px">${scPrivacy()}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost', small: true })}</div></div>` + scGen() }),
    },
    {
      key: 'C', name: 'Docked over the composer', from: 'new (as the login card and prompt suggestions sit over the composer)',
      desc: 'The card sits between the conversation and the composer, so it stays in view while the conversation scrolls, and goes once answered. The conversation shows only the row “Asking for Cloudflare API token”.',
      good: 'Can’t be scrolled away from; it’s where the user is about to type anyway.', cost: 'Takes height from a short window; differs from questions and forms, which sit in the conversation.',
      mock: () => scThread({ conv: scAsk + scBefore + scToolRow('asking'), dock: scAgentzCard({ focus: true, link: true }), h: 480 }),
    },
    {
      key: 'D', name: 'A row with a field in it', from: 'new',
      desc: 'No card: the tool’s row itself holds the field, Save and Decline, with the reason under it and the page as a link. The smallest footprint.',
      good: 'Small; stays in the flow of the work.', cost: 'Little room for the reason, the page and where the value goes; several fields don’t fit.',
      mock: () => scThread({ conv: scAsk + scBefore + `<div class="col" style="gap:4px;padding:2px 0">${scRow('lock', 'Asking for', SC.label, { iconColor: 'var(--pur)' })}<div class="row g2" style="margin-left:32px">${scSecret({ focus: true, h: 26 })}${scBtn('Save', { kind: 'outline', small: true })}${scBtn('Decline', { kind: 'ghost', small: true })}</div><div style="margin-left:32px;font-size:12px;color:var(--ph)">${SC.reason} <span class="ac">${SC.host} ↗</span></div></div>` + scGen() }),
    },
  ],
});

TOPICS.push({
  id: 'fields', section: 'The card', title: 'Several values at once',
  size: 'wide', rec: 'A',
  ask: 'To sign in to a staging app the agent needs an email and a password. How does one request ask for both?',
  now: 'An ACP form can have several fields, each a plain text input.',
  options: [
    {
      key: 'A', name: 'One card with a field each', from: 't3code request_secret’s fields (1 to 8, each masked unless secret: false)',
      desc: 'Each value has its label and its own field; one that isn’t secret (an email) shows what’s typed. Save securely moves to the footer and saves them all; each value goes to its own file.',
      good: 'One request, one answer; the agent can’t mix the values into one field.', cost: 'A card with many fields grows tall (at most 8).',
      mock: () => scThread({ conv: scUser('Try the sign-up flow on staging') + scCard({ title: 'Staging tester login', body: `${scReason('The test account for staging.acme.dev. It’s in the team’s 1Password under “Staging tester”.')}${scLabel('Email')}${scSecret({ plain: 'qa@acme.dev', eye: false })}${scLabel('Password')}${scSecret({ typed: 14, focus: true })}`, foot: `${scPrivacy('Kept out of chat, in private files only this thread’s commands can read, for 24 hours')}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}${scBtn('Save securely', { kind: 'primary' })}` }) + scGen(), h: 470 }),
    },
    {
      key: 'B', name: 'A card per value', from: 'new',
      desc: 'The agent calls the tool once per value. Each card is answered on its own, the next shows as the first is saved.',
      good: 'One shape of card; nothing new.', cost: 'Two waits and two saves for one login; t3code’s evals caught agents asking for the email in chat between cards.',
      mock: () => scThread({ conv: scUser('Try the sign-up flow on staging') + scRow('lock', 'Asked for', 'Staging tester email', { trailing: `<span class="row g1 xs okc">${ic('check', 'xs')}Saved</span>` }) + scCard({ title: 'Staging tester password', body: `${scReason('The test account’s password, in the team’s 1Password under “Staging tester”.')}<div class="row g2">${scSecret({ typed: 14, focus: true })}${scBtn('Save securely', { kind: 'primary' })}</div>`, foot: `${scPrivacy()}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}` }) + scGen(), h: 440 }),
    },
    {
      key: 'C', name: 'One card, a value at a time', from: 'agentZ’s questions card, which asks one question at a time',
      desc: 'One card with a step counter: the email, Next, then the password, Save securely. Back goes to the previous value.',
      good: 'Matches how agentZ’s questions card goes through several questions.', cost: 'An extra click; the user can’t see both values together.',
      mock: () => scThread({ conv: scUser('Try the sign-up flow on staging') + scCard({ title: 'Staging tester login', body: `${scReason('The test account for staging.acme.dev.')}${scLabel('Password', '<span class="grow"></span><span class="xs ph">2 of 2</span>')}${scSecret({ typed: 14, focus: true })}`, foot: `${scPrivacy('Kept out of chat, in private files only this thread’s commands can read, for 24 hours')}<span class="grow"></span>${scBtn('Back', { kind: 'ghost' })}${scBtn('Save securely', { kind: 'primary' })}` }) + scGen(), h: 400 }),
    },
  ],
});

TOPICS.push({
  id: 'link', section: 'The card', title: 'The page to get it from',
  size: 'medium', rec: 'A',
  ask: 'The agent knows where the user makes the token. How does the card take them there?',
  now: 'A form card shows its message as text; a link in it is plain text. A page an agent asks to open (an ACP URL elicitation) has its own card with an Open button.',
  options: [
    {
      key: 'A', name: 'An Open button, the address under it', from: 't3code SecretRequestCard (url, “Open {host}”)',
      desc: 'The tool’s <code>url</code> (http or https only) becomes “Open dash.cloudflare.com”, which opens the browser; the full address shows under it so the user sees where it goes. Without <code>url</code>, the one link in the reason is used.',
      good: 'One click; the address is checked before it’s shown; an agent can’t open another kind of link.', cost: 'Takes a line.',
      mock: () => frame(`<div style="padding:12px">${scAgentzCard({ saveInline: true })}</div>`, { w: 520, h: 250 }),
    },
    {
      key: 'B', name: 'A link in the reason', from: 'new',
      desc: 'The reason’s text links the page, like any link in a message. No button.',
      good: 'Smallest.', cost: 'Easy to miss; t3code’s users missed a sign-in link that was plain text in the reason, so it added <code>url</code>.',
      mock: () => frame(`<div style="padding:12px">${scCard({ body: `${scReason(`To deploy the worker with wrangler. Create one at <span class="ac" style="text-decoration:underline">${SC.host}/profile/api-tokens</span> with the “Edit Cloudflare Workers” template.`)}<div class="row g2">${scSecret()}${scBtn('Save securely')}</div>`, foot: `${scPrivacy()}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}` })}</div>`, { w: 520, h: 210 }),
    },
    {
      key: 'C', name: 'In the header', from: 'new',
      desc: 'A small Open ↗ in the card’s header, beside the title.',
      good: 'Saves a line.', cost: 'The host isn’t shown, so the user can’t tell where it goes before clicking.',
      mock: () => frame(`<div style="padding:12px">${scCard({ title: `${SC.label}<span class="grow"></span>`, body: `${scReason()}<div class="row g2">${scSecret()}${scBtn('Save securely')}</div>`, foot: `${scPrivacy()}<span class="grow"></span>${scBtn('Decline', { kind: 'ghost' })}` }).replace('</span><span class="grow"></span></span>', `</span><span class="grow"></span><span class="row g1 sm ac">Open ${ic('arrow-up-right', 'xs')}</span></span>`)}</div>`, { w: 520, h: 210 }),
    },
  ],
});

TOPICS.push({
  id: 'input', section: 'The card', title: 'The masked field and paste',
  size: 'medium', rec: 'A',
  ask: 'How does the field show what’s typed or pasted?',
  now: 'agentZ’s <code>TextInput</code> can be masked: a dot a character, copy and cut off, paste on. Only the API-key login uses it, with an eye button (Show Key, Hide Key) and the input cleared once it’s sent.',
  options: [
    {
      key: 'A', name: 'Dots, with Show', from: 'agentZ’s API-key login (TextInput::masked, Show Key); t3code’s field',
      desc: 'Dots as the value is typed or pasted (⌘V), with the eye to show it and hide it again. Copy and cut stay off while masked. The field is cleared as it’s sent. Password managers are told not to fill it.',
      good: 'Already in agentZ; the user can check a pasted value before saving.', cost: 'Shown, it’s on screen for anyone behind the user.',
      mock: () => frame(`<div class="col g3" style="padding:16px">${scLabel('Typed or pasted')}${scSecret({ typed: 40, focus: true })}${scLabel('Shown with the eye')}${scSecret({ shown: 'cf_9Xq2LmP4vT7wR1sK8dH3nB6yE0aZ5uJcQ1w', focus: true })}</div>`, { w: 460, h: 170 }),
    },
    {
      key: 'B', name: 'Dots only', from: 'new',
      desc: 'Dots, never shown. A length shows under it (“40 characters”) so a paste that went wrong is noticed.',
      good: 'Never on screen.', cost: 'A wrong paste (a trailing space, the wrong token) can’t be checked.',
      mock: () => frame(`<div class="col g3" style="padding:16px">${scLabel('Typed or pasted')}${scSecret({ typed: 40, focus: true, eye: false })}<span class="xs ph">40 characters</span></div>`, { w: 460, h: 130 }),
    },
    {
      key: 'C', name: 'Dots, with a Paste button', from: 'new',
      desc: 'A, plus Paste in the field, which pastes the clipboard without showing it, for someone who copied the token from the page they just opened.',
      good: 'One click after copying.', cost: 'Reads the clipboard on a click (the web app asks the browser for permission); ⌘V does the same.',
      mock: () => frame(`<div class="col g3" style="padding:16px">${scLabel('Empty')}${scSecret({ paste: true })}${scLabel('Pasted')}${scSecret({ typed: 40, paste: true })}</div>`, { w: 460, h: 160 }),
    },
  ],
});

TOPICS.push({
  id: 'answered', section: 'The card', title: 'What stays once it’s answered',
  size: 'wide', rec: 'B',
  ask: 'The user saved the token (or declined). What does the thread show from then on?',
  now: 'An answered question becomes its tool’s row with the answer under it (“Asked: …”, then the answers). A form’s answer stays on its row.',
  options: [
    {
      key: 'A', name: 'One row with the outcome', from: 't3code SecretRequestCard (WorkLogRow: “{label} · Saved securely and kept private”)',
      desc: 'The card becomes one row: a check and “Saved securely” or a dash and “Declined”, “Request ended” if the turn stopped first. Never the value.',
      good: 'Quiet; the conversation reads on.', cost: 'Says nothing of where the value went or until when.',
      mock: () => scThread({ conv: scAsk + scBefore + scRow('lock', 'Asked for', SC.label, { trailing: `<span class="row g1 xs okc">${ic('check', 'xs')}Saved securely</span>` }) + scRow('terminal', 'Ran', 'wrangler deploy', { trailing: scDim('Exit code 0') }) + scPara('Deployed <b>edge-api</b> to <span class="ac">edge-api.acme.workers.dev</span>.'), h: 300 }),
    },
    {
      key: 'B', name: 'The row, and when the file goes', from: 't3code’s row, with agentZ’s file lifetime (topic Lifetime)',
      desc: 'As A, with when the value’s file is deleted (“kept until 15:42 tomorrow”), and, on hover, Delete now, which deletes the file at once. After that, “Deleted”.',
      good: 'The user sees the value is still around, and can end it early.', cost: 'One more control; the agent’s next command that reads the file fails once it’s deleted.',
      mock: () => scThread({ conv: scAsk + scBefore + scRow('lock', 'Asked for', SC.label, { trailing: `<span class="row g2 xs"><span class="row g1 okc">${ic('check', 'xs')}Saved</span><span class="ph">kept until 15:42 tomorrow</span>${scBtn('Delete now', { kind: 'outline', small: true })}</span>` }) + scRow('terminal', 'Ran', 'wrangler deploy', { trailing: scDim('Exit code 0') }) + scPara('Deployed <b>edge-api</b> to <span class="ac">edge-api.acme.workers.dev</span>.'), h: 300 }),
    },
    {
      key: 'C', name: 'The card stays, answered', from: 'new',
      desc: 'The card stays at its size with its title and reason, its field replaced by “Saved securely · kept until 15:42 tomorrow” and Delete now.',
      good: 'The reason stays readable later.', cost: 'A large card in the conversation for the rest of the thread.',
      mock: () => scThread({ conv: scAsk + scBefore + scCard({ body: `${scReason()}<div class="row g2 sm"><span class="row g1 okc">${ic('check', 'xs')}Saved securely</span><span class="ph">kept until 15:42 tomorrow</span><span class="grow"></span>${scBtn('Delete now', { small: true })}</div>` }) + scRow('terminal', 'Ran', 'wrangler deploy', { trailing: scDim('Exit code 0') }), h: 330 }),
    },
  ],
});
