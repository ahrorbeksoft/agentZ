// Captures Page/Network lifecycle events from the headful chrome on :9471.
const fs = require("fs");
(async () => {
  const list = await fetch("http://127.0.0.1:9471/json/list").then(r => r.json());
  const page = list.find(t => t.type === "page" && t.url.includes("localhost:8102"));
  if (!page) { console.error("no page target", list.map(t=>t.type+":"+t.url).join(", ")); process.exit(1); }
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  const events = [];
  const t0 = Date.now();
  const log = (kind, data) => events.push({ t: Date.now() - t0, kind, ...data });
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
    if (msg.method === "Page.frameStartedLoading") log("frameStartedLoading", { frame: msg.params.frameId });
    if (msg.method === "Page.frameStoppedLoading") log("frameStoppedLoading", { frame: msg.params.frameId });
    if (msg.method === "Page.loadEventFired") log("loadEventFired", {});
    if (msg.method === "Network.requestWillBeSent") log("request", { url: msg.params.request.url.slice(0, 120), type: msg.params.type, id: msg.params.requestId });
    if (msg.method === "Network.loadingFinished") log("finished", { id: msg.params.requestId });
    if (msg.method === "Network.loadingFailed") log("failed", { id: msg.params.requestId, error: msg.params.errorText });
    if (msg.method === "Network.webSocketCreated") log("wsCreated", { url: msg.params.url });
    if (msg.method === "Network.webSocketClosed") log("wsClosed", {});
  };
  const send = (method, params = {}) => new Promise(res => { const i = ++id; pending.set(i, res); ws.send(JSON.stringify({ id: i, method, params })); });
  ws.onopen = async () => {
    await send("Page.enable");
    await send("Network.enable");
    await send("Page.setLifecycleEventsEnabled", { enabled: true });
    console.log("capturing");
    const save = () => fs.writeFileSync("/tmp/az-touch-102/item15-events.json", JSON.stringify(events, null, 1));
    setInterval(save, 5000);
    process.on("SIGTERM", () => { save(); process.exit(0); });
    process.on("SIGINT", () => { save(); process.exit(0); });
  };
})().catch(e => { console.error("ERR", e.message); process.exit(1); });
