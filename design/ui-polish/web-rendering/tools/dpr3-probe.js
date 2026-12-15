// Reads how the web app sizes its canvas at device pixel ratio 3 on a 390x660 phone viewport,
// two ways:
//   emulated: Chrome at scale 1, DevTools' Emulation.setDeviceMetricsOverride with
//             deviceScaleFactor 3 (what the phone harnesses did)
//   real:     Chrome started with --force-device-scale-factor=3, the override only pinning
//             the viewport (deviceScaleFactor 0 keeps the browser's own factor), which is how
//             a device whose screen really is 3x reports itself
// It prints devicePixelRatio, the canvas's backing and CSS sizes and what a ResizeObserver of
// its own is told (the device-pixel box and the content rect), saves a screenshot, and with a
// point taps there and saves another.
//
//   google-chrome --headless=new --enable-unsafe-swiftshader --window-size=390,660 \
//     [--force-device-scale-factor=3] --remote-debugging-port=<port> --user-data-dir=<dir> &
//   node dpr3-probe.js <port> <url of a served target/web> <emulated|real> <out-prefix> [tapX tapY]
const fs = require("fs");
const http = require("http");
const [port, url, mode, out, tapX, tapY] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
(async () => {
  const created = await new Promise((resolve, reject) => {
    const req = http.request({ host: "127.0.0.1", port, path: "/json/new?about:blank", method: "PUT" }, (res) => {
      let body = ""; res.on("data", (c) => (body += c)); res.on("end", () => resolve(JSON.parse(body)));
    });
    req.on("error", reject); req.end();
  });
  const ws = new WebSocket(created.webSocketDebuggerUrl);
  await new Promise((res, rej) => { ws.addEventListener("open", res, { once: true }); ws.addEventListener("error", rej, { once: true }); });
  let id = 0; const pending = new Map();
  ws.addEventListener("message", (ev) => { const m = JSON.parse(ev.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } });
  const send = (method, params = {}) => new Promise((resolve) => { const i = ++id; pending.set(i, resolve); ws.send(JSON.stringify({ id: i, method, params })); });
  await send("Emulation.setDeviceMetricsOverride", { width: 390, height: 660, deviceScaleFactor: mode === "emulated" ? 3 : 0, mobile: true });
  await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await send("Emulation.setUserAgentOverride", {
    userAgent: "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Mobile Safari/537.36",
    userAgentMetadata: { platform: "Android", platformVersion: "14", mobile: true, model: "Pixel 8", architecture: "arm", bitness: "64" },
  });
  await send("Page.enable");
  await send("Page.navigate", { url });
  await sleep(12000);
  const shoot = async (name) => {
    const shot = await send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(`${out}-${name}.png`, Buffer.from(shot.result.data, "base64"));
  };
  // The first screenshot is also what makes headless Chrome produce a frame.
  await shoot("warm");
  await sleep(1500);
  const metrics = await send("Runtime.evaluate", { awaitPromise: true, returnByValue: true, expression: `new Promise((resolve) => {
    const el = document.querySelector("canvas");
    const base = { innerWidth, innerHeight, devicePixelRatio,
      canvas: el ? { backingWidth: el.width, backingHeight: el.height, cssWidth: el.clientWidth, cssHeight: el.clientHeight } : null };
    if (!el) return resolve(JSON.stringify(base));
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      const box = entry.devicePixelContentBoxSize && entry.devicePixelContentBoxSize[0];
      base.resizeObserver = { devicePixelBox: box ? [box.inlineSize, box.blockSize] : null, contentRect: [entry.contentRect.width, entry.contentRect.height] };
      observer.disconnect();
      resolve(JSON.stringify(base));
    });
    try { observer.observe(el, { box: "device-pixel-content-box" }); } catch (error) { base.resizeObserver = String(error); resolve(JSON.stringify(base)); }
    setTimeout(() => resolve(JSON.stringify(base)), 3000);
  })` });
  console.log(mode, url, metrics.result.result.value);
  await shoot("rest");
  if (tapX) {
    const point = { x: Number(tapX), y: Number(tapY) };
    await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [point] });
    await sleep(60);
    await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(1500);
    await shoot("tapped-warm");
    await sleep(800);
    await shoot("tapped");
  }
  await send("Page.close");
  process.exit(0);
})().catch((e) => { console.error("ERR", e.message); process.exit(1); });
