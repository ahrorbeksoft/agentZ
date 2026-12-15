// Does DPR 3 render correctly when metrics are applied before the first navigation
// of a fresh tab?
const fs = require("fs");
const http = require("http");

function getJson(port, path) {
  return new Promise((resolve, reject) => {
    http.get({ host: "127.0.0.1", port, path }, (res) => {
      let body = "";
      res.on("data", (c) => (body += c));
      res.on("end", () => { try { resolve(JSON.parse(body)); } catch (e) { reject(e); } });
    }).on("error", reject);
  });
}
function sleep(ms) { return new Promise((r) => setTimeout(r, ms)); }

(async () => {
  // Fresh tab on about:blank in the phone chrome (port 9262).
  const created = await new Promise((resolve, reject) => {
    const req = http.request({ host: "127.0.0.1", port: 9262, path: "/json/new?about:blank", method: "PUT" }, (res) => {
      let body = "";
      res.on("data", (c) => (body += c));
      res.on("end", () => resolve(JSON.parse(body)));
    });
    req.on("error", reject);
    req.end();
  });
  const ws = new WebSocket(created.webSocketDebuggerUrl);
  await new Promise((res, rej) => { ws.addEventListener("open", res, { once: true }); ws.addEventListener("error", rej, { once: true }); });
  let id = 0;
  const pending = new Map();
  ws.addEventListener("message", (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
  });
  const send = (method, params = {}) => new Promise((resolve) => {
    const i = ++id;
    pending.set(i, resolve);
    ws.send(JSON.stringify({ id: i, method, params }));
  });
  // Metrics BEFORE any navigation away from about:blank.
  await send("Emulation.setDeviceMetricsOverride", { width: 390, height: 660, deviceScaleFactor: 3, mobile: true });
  await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await send("Emulation.setUserAgentOverride", {
    userAgent: "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Mobile Safari/537.36",
    userAgentMetadata: { platform: "Android", platformVersion: "14", mobile: true, model: "Pixel 8", architecture: "arm", bitness: "64" },
  });
  await send("Page.enable");
  await send("Page.navigate", { url: "http://localhost:8102/remote-1/2" });
  await sleep(9000);
  const metrics = await send("Runtime.evaluate", { expression: `JSON.stringify({
    innerWidth, innerHeight, devicePixelRatio,
    canvas: (() => { const el = document.querySelector("canvas"); return el ? { w: el.width, h: el.height, cw: el.clientWidth, ch: el.clientHeight } : null; })(),
  })`, returnByValue: true });
  console.log("METRICS", metrics.result && metrics.result.result && metrics.result.result.value);
  const shot = await send("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync("/tmp/az-touch-102/shots/dpr3-zoom.png", Buffer.from(shot.result.data, "base64"));
  console.log("SHOTDONE");
  process.exit(0);
})().catch((e) => { console.error("ERR", e.message); process.exit(1); });
