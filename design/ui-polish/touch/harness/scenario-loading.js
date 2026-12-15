// Item 5: page loading lifecycle investigation.
// usage: node scenario-loading.js <label> <url> <mode> [fresh]
const { connect, sleep, BASE } = require("./cdp.js");
const fs = require("fs");

(async () => {
  const [label, url, mode, freshArg] = process.argv.slice(2);
  const fresh = freshArg === "fresh";
  const h = await connect(mode, { fresh });
  const c = h.cdp;
  const events = [];
  const t0 = Date.now();
  const rel = () => Date.now() - t0;
  c.on((method, params) => {
    if (method.startsWith("Page.") || method.startsWith("Network.")) {
      const e = { t: rel(), method };
      if (method === "Network.requestWillBeSent") {
        e.url = params.request.url.slice(0, 160);
        e.type = params.type;
        e.initiator = params.initiator && params.initiator.type;
        e.requestId = params.requestId;
      } else if (method === "Network.loadingFinished" || method === "Network.loadingFailed") {
        e.requestId = params.requestId;
        if (params.errorText) e.errorText = params.errorText;
      } else if (method === "Network.webSocketCreated") {
        e.url = params.url;
        e.requestId = params.requestId;
      } else if (method === "Network.webSocketClosed") {
        e.requestId = params.requestId;
      } else if (method === "Page.lifecycleEvent") {
        e.name = params.name;
      } else if (method === "Page.frameStartedLoading" || method === "Page.frameStoppedLoading") {
        e.frameId = params.frameId;
      }
      events.push(e);
    }
  });
  await c.send("Network.enable");
  await c.send("Page.enable");
  try { await c.send("Page.setLifecycleEventsEnabled", { enabled: true }); } catch (e) { events.push({ t: rel(), method: "lifecycle-enable-error", error: e.message }); }
  await c.send("Page.navigate", { url });
  const ready = {};
  for (const wait of [5000, 15000, 30000]) {
    const before = rel();
    if (before < wait) await sleep(wait - before);
    ready[`at${wait / 1000}s`] = await h.evaluate("document.readyState").catch((e) => "eval-error");
  }
  // service workers + targets
  let targets = null;
  try {
    const r = await c.send("Target.getTargets");
    targets = r.targetInfos.map((t) => ({ type: t.type, url: (t.url || "").slice(0, 120), title: t.title }));
  } catch (e) { targets = "error: " + e.message; }
  let swRegistrations = await h.evaluate(`navigator.serviceWorker ? navigator.serviceWorker.getRegistrations().then(rs => rs.map(r => ({scope: r.scope, state: r.active && r.active.state, installing: !!r.installing, waiting: !!r.waiting}))) : "no sw"`, true).catch((e) => "eval-error");
  // summarize pending requests
  const started = new Map();
  const finished = new Set();
  for (const e of events) {
    if (e.method === "Network.requestWillBeSent") started.set(e.requestId, e);
    if (e.method === "Network.loadingFinished" || e.method === "Network.loadingFailed") finished.add(e.requestId);
  }
  const pending = [...started.entries()].filter(([id]) => !finished.has(id)).map(([, e]) => e);
  const stopped = events.find((e) => e.method === "Page.frameStoppedLoading");
  const load = events.find((e) => e.method === "Page.loadEventFired" || (e.method === "Page.lifecycleEvent" && e.name === "load"));
  const summary = {
    label, url, mode, fresh,
    frameStoppedLoading: stopped ? stopped.t : null,
    loadEvent: load ? load.t : null,
    readyState: ready,
    pendingAtEnd: pending,
    targets, swRegistrations,
    eventCount: events.length,
  };
  fs.writeFileSync(`/tmp/az-touch-102/loading-${label}.json`, JSON.stringify({ summary, events }, null, 2));
  console.log("LOADING", label, JSON.stringify({ stopped: summary.frameStoppedLoading, load: summary.loadEvent, ready: ready, pending: pending.length }));
  process.exit(0);
})().catch((e) => { console.error(e.stack || e.message); process.exit(1); });
