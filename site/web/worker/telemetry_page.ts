// The page at /telemetry: how many use agentZ, for its owner alone (`telemetry.ts` lets them in
// and answers /telemetry/data, which this draws). One file with no dependencies; names in the
// data are set as text, never as HTML.

export const TELEMETRY_PAGE = String.raw`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>agentZ telemetry</title>
<link rel="icon" href="/icon.svg">
<style>
:root {
  color-scheme: light;
  --plane: #f9f9f9; --surface: #ffffff; --ink: #191919; --ink-2: #666666;
  --grid: #e7e7e7; --axis: #c2c2c2; --ring: rgba(11,11,11,.10); --wash: rgba(11,11,11,.05);
  --s1: #257de0; --s2: #f47230; --s3: #00b894; --heat: 37,125,224;
}
@media (prefers-color-scheme: dark) {
  :root {
    color-scheme: dark;
    --plane: #0b0b0b; --surface: #191919; --ink: #efefef; --ink-2: #9c9c9c;
    --grid: #303030; --axis: #474747; --ring: rgba(255,255,255,.10); --wash: rgba(255,255,255,.07);
    --s1: #338ced; --s2: #e76624; --s3: #00a888; --heat: 51,140,237;
  }
}
* { box-sizing: border-box; }
body { margin: 0; background: var(--plane); color: var(--ink);
  font: 14px/1.45 system-ui, -apple-system, "Segoe UI", sans-serif; }
main { max-width: 1080px; margin: 0 auto; padding: 28px 20px 48px; }
header { display: flex; flex-wrap: wrap; gap: 12px; align-items: center; margin-bottom: 20px; }
h1 { font-size: 20px; margin: 0; font-weight: 600; flex: 1; }
h2 { font-size: 14px; margin: 0; font-weight: 600; }
p { margin: 2px 0 0; color: var(--ink-2); font-size: 13px; }
button { font: inherit; font-size: 13px; color: var(--ink-2); background: none; border: 0;
  border-radius: 6px; padding: 4px 10px; cursor: pointer; }
button:hover { background: var(--wash); }
button[aria-pressed=true] { color: var(--ink); background: var(--wash); font-weight: 600; }
.grid { display: grid; gap: 12px; grid-template-columns: repeat(12, 1fr); transition: opacity .15s; }
.card { background: var(--surface); box-shadow: 0 0 0 1px var(--ring); border-radius: 10px;
  padding: 16px; min-width: 0; grid-column: span 12; }
.tile { grid-column: span 2; }
.half { grid-column: span 6; }
.third { grid-column: span 4; }
@media (max-width: 860px) { .tile { grid-column: span 4; } .half, .third { grid-column: span 12; } }
@media (max-width: 480px) { .tile { grid-column: span 6; } }
.tile .label { color: var(--ink-2); font-size: 13px; }
.tile .value { font-size: 28px; font-weight: 600; line-height: 1.25; }
.tile .note { color: var(--ink-2); font-size: 12px; }
.head { display: flex; gap: 8px; align-items: flex-start; margin-bottom: 12px; }
.head > div { flex: 1; }
.legend { display: flex; flex-wrap: wrap; gap: 4px 16px; margin-bottom: 8px; color: var(--ink-2); font-size: 12px; }
.key { display: inline-block; width: 14px; height: 2px; border-radius: 1px; vertical-align: middle; margin-right: 6px; }
svg { display: block; width: 100%; overflow: visible; }
svg text { fill: var(--ink-2); font-size: 11px; font-variant-numeric: tabular-nums; }
svg:focus-visible { outline: 2px solid var(--s1); outline-offset: 4px; border-radius: 4px; }
.bars { display: grid; gap: 10px; }
.bar .names { display: flex; gap: 8px; font-size: 13px; }
.bar .names span:first-child { flex: 1; min-width: 0; overflow-wrap: anywhere; }
.bar .names .more { color: var(--ink-2); }
.bar .fill { height: 8px; background: var(--s1); border-radius: 0 4px 4px 0; margin-top: 4px; min-width: 2px; }
.scroll { overflow-x: auto; }
table { border-collapse: collapse; width: 100%; font-size: 13px; font-variant-numeric: tabular-nums; }
th, td { text-align: right; padding: 6px 8px; white-space: nowrap; }
th { color: var(--ink-2); font-weight: 400; }
th:first-child, td:first-child { text-align: left; }
.data { max-height: 260px; overflow: auto; }
.data td { border-top: 1px solid var(--grid); }
.empty { color: var(--ink-2); font-size: 13px; padding: 16px 0; }
#tip { position: fixed; pointer-events: none; background: var(--surface); box-shadow: 0 0 0 1px var(--ring), 0 6px 20px rgba(0,0,0,.18);
  border-radius: 8px; padding: 8px 10px; font-size: 12px; z-index: 1; }
#tip .day { color: var(--ink-2); margin-bottom: 2px; }
#tip b { font-weight: 600; margin-right: 6px; }
[hidden] { display: none !important; }
</style>
</head>
<body>
<main>
  <header>
    <h1>agentZ telemetry</h1>
    <div role="group" aria-label="Range">
      <button data-range="30" aria-pressed="true">30 days</button>
      <button data-range="90" aria-pressed="false">90 days</button>
    </div>
  </header>
  <div class="grid" id="grid"><div class="card empty" role="status">Loading…</div></div>
</main>
<div id="tip" hidden></div>
<script>
const AGENTS = { "claude-acp": "Claude Agent", "codex-acp": "Codex", devin: "Devin", "grok-build": "Grok Build",
  "antigravity-acp": "Google Antigravity", qoder: "Qoder CLI", custom: "Custom agents" };
const PLATFORMS = { web: "Web app", "macos-aarch64": "macOS, Apple silicon", "macos-x86_64": "macOS, Intel",
  "linux-x86_64": "Linux, x86-64", "linux-aarch64": "Linux, ARM", "windows-x86_64": "Windows, x86-64",
  "windows-aarch64": "Windows, ARM" };
const grid = document.getElementById("grid");
const tip = document.getElementById("tip");
let shown = null;
let asked = 0;

function el(tag, props, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(props || {})) {
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else if (name === "style") node.style.cssText = value;
    else node.setAttribute(name, value);
  }
  node.append(...children.filter((child) => child !== null));
  return node;
}
function svg(tag, props, text) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [name, value] of Object.entries(props)) node.setAttribute(name, value);
  if (text !== undefined) node.textContent = text;
  return node;
}
const number = (value) => value.toLocaleString("en");
const compact = (value) => value < 10000 ? number(value)
  : new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(value);
const plural = (count, one, many) => number(count) + " " + (count === 1 ? one : many);
const percent = (part, whole) => whole ? Math.round((100 * part) / whole) + "%" : "–";
const dayName = (day) => new Date(day + "T00:00:00Z").toLocaleDateString("en",
  { month: "short", day: "numeric", timeZone: "UTC" });

function tile(label, value, note) {
  return el("div", { class: "card tile" }, el("div", { class: "label" }, label),
    el("div", { class: "value" }, value), el("div", { class: "note" }, note));
}

function card(size, title, about, body, table) {
  const chart = el("div", {}, body);
  const head = el("div", { class: "head" }, el("div", {}, el("h2", {}, title), el("p", {}, about)));
  const node = el("section", { class: "card " + size }, head, chart);
  if (table) {
    const rows = el("div", { class: "data", hidden: "" }, table);
    const toggle = el("button", { "aria-pressed": "false", onclick: () => {
      rows.hidden = !rows.hidden;
      chart.hidden = !rows.hidden;
      toggle.setAttribute("aria-pressed", String(!rows.hidden));
    } }, "Table");
    head.append(toggle);
    node.append(rows);
  }
  return node;
}

function tableOf(names, rows) {
  return el("table", {}, el("thead", {}, el("tr", {}, ...names.map((name) => el("th", {}, name)))),
    el("tbody", {}, ...rows.map((row) => el("tr", {}, ...row.map((cell) => el("td", {}, String(cell)))))));
}

function showTip(x, y, title, rows) {
  tip.replaceChildren(el("div", { class: "day" }, title), ...rows.map((row) => el("div", {},
    row.color ? el("span", { class: "key", style: "background:" + row.color }) : null,
    el("b", {}, number(row.value)), row.name)));
  tip.hidden = false;
  const box = tip.getBoundingClientRect();
  tip.style.left = Math.max(8, x + 14 + box.width > innerWidth ? x - box.width - 14 : x + 14) + "px";
  tip.style.top = Math.max(8, Math.min(y - box.height / 2, innerHeight - box.height - 8)) + "px";
}

// Whole numbers only: 0, and up to four steps of 1, 2 or 5 times a power of ten.
function ticksTo(most) {
  let step = 1;
  while (step * 4 < most) {
    const lead = String(step)[0];
    step = lead === "2" ? step * 2.5 : step * 2;
  }
  const ticks = [0];
  while (ticks[ticks.length - 1] < Math.max(most, 1)) ticks.push(ticks[ticks.length - 1] + step);
  return ticks;
}

// Days along the bottom, as lines or as columns, with every series read out at the day pointed at.
function dayChart(days, series, columns, title) {
  // On a phone a wide chart would shrink its text away.
  const narrow = columns || innerWidth < 700;
  const width = narrow ? 480 : 1000, height = 220;
  const left = 34, right = columns ? 4 : 68, top = 8, bottom = 22;
  const ticks = ticksTo(Math.max(...days.flatMap((day) => series.map((one) => day[one.key]))));
  const most = ticks[ticks.length - 1];
  const band = (width - left - right) / (columns ? days.length : Math.max(1, days.length - 1));
  const x = (index) => left + band * (columns ? index + 0.5 : index);
  const y = (value) => top + (height - top - bottom) * (1 - value / most);
  const root = svg("svg", { viewBox: "0 0 " + width + " " + height, role: "img", tabindex: "0",
    "aria-label": title + ". Arrow keys read each day; Table lists them all." });
  for (const tick of ticks) {
    root.append(svg("line", { x1: left, x2: width - right, y1: y(tick), y2: y(tick),
      stroke: tick ? "var(--grid)" : "var(--axis)" }));
    root.append(svg("text", { x: left - 8, y: y(tick) + 4, "text-anchor": "end" }, compact(tick)));
  }
  const every = Math.ceil(days.length / (narrow ? 5 : 8));
  days.forEach((day, index) => {
    if ((days.length - 1 - index) % every === 0) {
      root.append(svg("text", { x: x(index), y: height - 4, "text-anchor": columns && index === days.length - 1 ? "end" : "middle" },
        dayName(day.day)));
    }
  });
  const cross = svg("line", { y1: top, y2: height - bottom, stroke: "var(--axis)", visibility: "hidden" });
  if (!columns) root.append(cross);
  const marks = [];
  if (columns) {
    const bar = Math.min(24, Math.max(2, band - 2));
    days.forEach((day, index) => {
      const value = day[series[0].key];
      if (!value) return;
      const from = x(index) - bar / 2, up = y(value), down = y(0);
      const r = Math.min(4, bar / 2, down - up);
      marks[index] = svg("path", { fill: series[0].color, d: "M" + from + " " + down + "V" + (up + r) +
        "Q" + from + " " + up + " " + (from + r) + " " + up + "H" + (from + bar - r) +
        "Q" + (from + bar) + " " + up + " " + (from + bar) + " " + (up + r) + "V" + down + "Z" });
      root.append(marks[index]);
    });
  } else {
    const ends = [];
    for (const one of series) {
      root.append(svg("path", { fill: "none", stroke: one.color, "stroke-width": 2, "stroke-linejoin": "round",
        "stroke-linecap": "round", d: days.map((day, index) =>
          (index ? "L" : "M") + x(index).toFixed(1) + " " + y(day[one.key]).toFixed(1)).join("") }));
      const last = days[days.length - 1][one.key];
      root.append(svg("circle", { cx: x(days.length - 1), cy: y(last), r: 4, fill: one.color,
        stroke: "var(--surface)", "stroke-width": 2 }));
      // One that would sit on another's is left to the legend.
      if (ends.every((other) => Math.abs(other - y(last)) >= 14)) {
        ends.push(y(last));
        root.append(svg("text", { x: x(days.length - 1) + 10, y: y(last) + 4 }, one.short + " " + compact(last)));
      }
    }
  }
  let at = days.length - 1;
  const read = (index, clientX, clientY) => {
    clear();
    at = Math.max(0, Math.min(days.length - 1, index));
    cross.setAttribute("x1", x(at));
    cross.setAttribute("x2", x(at));
    cross.setAttribute("visibility", "visible");
    marks[at]?.setAttribute("opacity", ".75");
    const box = root.getBoundingClientRect();
    showTip(clientX ?? box.left + (x(at) / width) * box.width, clientY ?? box.top + box.height / 2,
      dayName(days[at].day), series.map((one) =>
        ({ name: one.name, value: days[at][one.key], color: series.length > 1 ? one.color : null })));
  };
  const clear = () => {
    tip.hidden = true;
    cross.setAttribute("visibility", "hidden");
    marks[at]?.removeAttribute("opacity");
  };
  root.addEventListener("pointermove", (event) => {
    const box = root.getBoundingClientRect();
    const across = ((event.clientX - box.left) / box.width) * width - left;
    read(columns ? Math.floor(across / band) : Math.round(across / band), event.clientX, event.clientY);
  });
  root.addEventListener("pointerleave", clear);
  root.addEventListener("focus", () => { if (root.matches(":focus-visible")) read(days.length - 1); });
  root.addEventListener("blur", clear);
  root.addEventListener("keydown", (event) => {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (by) { event.preventDefault(); read(at + by); }
  });
  return root;
}

function ranked(rows, names, more) {
  if (!rows.length) return el("div", { class: "empty" }, "Nothing yet.");
  const most = Math.max(...rows.map((row) => row.users));
  return el("div", { class: "bars" }, ...rows.map((row) => el("div", { class: "bar" },
    el("div", { class: "names" }, el("span", {}, names[row.name] || row.name),
      more ? el("span", { class: "more" }, more(row)) : null, el("span", {}, number(row.users))),
    el("div", { class: "fill", style: "width:" + (100 * row.users) / most + "%" }))));
}

function retentionTable(weeks) {
  if (!weeks.length) return el("div", { class: "empty" }, "Nothing yet.");
  const later = weeks[0].returned.map((_, index) => "Week " + (index + 1));
  return el("div", { class: "scroll" }, el("table", {},
    el("thead", {}, el("tr", {}, ...["Started in the week of", "New", ...later].map((name) => el("th", {}, name)))),
    el("tbody", {}, ...weeks.map((week) => el("tr", {}, el("td", {}, dayName(week.week)),
      el("td", {}, number(week.size)), ...week.returned.map((users) => users === null ? el("td", {})
        : el("td", { title: number(users) + " of " + number(week.size),
          style: "background:rgba(var(--heat)," + (0.4 * users) / week.size + ")" }, percent(users, week.size))))))));
}

function draw(data) {
  const days = data.days;
  const now = days[days.length - 1];
  const before = days.slice(-8, -1);
  const average = before.reduce((sum, day) => sum + day.daily, 0) / before.length;
  const total = (key) => days.reduce((sum, day) => sum + day[key], 0);
  const inRange = "in " + data.range + " days";
  const users = [
    { key: "daily", name: "daily", short: "Daily", color: "var(--s1)" },
    { key: "weekly", name: "weekly", short: "Weekly", color: "var(--s2)" },
    { key: "monthly", name: "monthly", short: "Monthly", color: "var(--s3)" },
  ];
  const nameTable = (first, rows, names) => tableOf([first, "Users"], rows.map((row) => [names[row.name] || row.name, number(row.users)]));
  grid.replaceChildren(
    tile("Daily active", compact(now.daily), "today so far, " + compact(before[before.length - 1].daily) + " yesterday"),
    tile("Weekly active", compact(now.weekly), "last 7 days"),
    tile("Monthly active", compact(now.monthly), "last 30 days"),
    tile("Stickiness", percent(average, now.monthly), "of the month's users on an average day"),
    tile("New", compact(total("added")), inRange),
    tile("Messages", compact(total("messages")), inRange),
    card("", "Active users", "Installs used that day, in the 7 days up to it and in the 30 days up to it. Today isn't over.",
      el("div", {}, el("div", { class: "legend" }, ...users.map((one) => el("span", {},
        el("span", { class: "key", style: "background:" + one.color }), one.short))), dayChart(days, users, false, "Active users")),
      tableOf(["Day", "Daily", "Weekly", "Monthly"], [...days].reverse().map((day) =>
        [dayName(day.day), number(day.daily), number(day.weekly), number(day.monthly)]))),
    card("half", "New users", "Installs seen for the first time.",
      dayChart(days, [{ key: "added", name: "new", color: "var(--s1)" }], true, "New users"),
      tableOf(["Day", "New"], [...days].reverse().map((day) => [dayName(day.day), number(day.added)]))),
    card("half", "Messages", "Sent to agents, each day.",
      dayChart(days, [{ key: "messages", name: "messages", color: "var(--s1)" }], true, "Messages"),
      tableOf(["Day", "Messages"], [...days].reverse().map((day) => [dayName(day.day), number(day.messages)]))),
    card("third", "Agents", "Users of each, " + inRange + ".",
      ranked(data.agents, AGENTS, (row) => plural(row.messages, "message", "messages")),
      tableOf(["Agent", "Users", "Messages"], data.agents.map((row) =>
        [AGENTS[row.name] || row.name, number(row.users), number(row.messages)]))),
    card("third", "Platforms", "Where each was last used, " + inRange + ".", ranked(data.platforms, PLATFORMS),
      nameTable("Platform", data.platforms, PLATFORMS)),
    card("third", "Versions", "What each last ran, " + inRange + ".", ranked(data.versions, {}),
      nameTable("Version", data.versions, {})),
    card("", "Retention", "Of the users new in a week, how many came back in each week after.", retentionTable(data.retention)),
    el("p", { style: "grid-column:span 12" }, "A user here is one install: someone with the app on two computers counts twice, and so does one who also uses the web app. " +
      plural(data.total, "install", "installs") + " seen in the last 13 months. Days are in UTC."));
}

async function load(range) {
  const mine = ++asked;
  grid.style.opacity = shown ? ".5" : "1";
  try {
    const response = await fetch("/telemetry/data?days=" + range, { redirect: "manual" });
    // Access answers with its sign-in once the session is over.
    if (response.type === "opaqueredirect" || response.status === 401) return location.reload();
    if (!response.ok) throw new Error("the server answered " + response.status);
    const data = await response.json();
    if (mine !== asked) return;
    shown = data;
    draw(data);
    for (const button of document.querySelectorAll("[data-range]")) {
      button.setAttribute("aria-pressed", String(Number(button.dataset.range) === data.range));
    }
  } catch (error) {
    if (mine === asked && !shown) {
      grid.replaceChildren(el("div", { class: "card empty" }, "Couldn't load the numbers: " + error.message));
    }
  } finally {
    if (mine === asked) grid.style.opacity = "1";
  }
}
for (const button of document.querySelectorAll("[data-range]")) {
  button.addEventListener("click", () => load(Number(button.dataset.range)));
}
load(30);
</script>
</body>
</html>
`;
