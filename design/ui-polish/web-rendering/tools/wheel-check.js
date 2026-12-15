// Measures gpui_web's smooth wheel animation in headless Chrome on the Linux box: how far one
// mouse-wheel notch moves the content in the end, and over how many presented positions it gets
// there. Run on devin-linux with the harness up (scratch server on :9106, TLS shim, web build
// served):
//
//   google-chrome --headless=new --remote-debugging-port=0 \
//     --user-data-dir=$HOME/azwr/wchrome-profile \
//     --host-resolver-rules="MAP agent.1lc.uz 127.0.0.2" --ignore-certificate-errors \
//     --no-first-run --force-device-scale-factor=1 --window-size=1280,500 about:blank &
//   node wheel-check.js <devtools-port> <outdir>
//
// Method notes: headless Chrome only produces frames on demand, and Page.startScreencast
// delivers next to nothing on this box, so instead the script samples the animation with rapid
// small clipped screenshots (each forces a frame; the animation steps by real elapsed time, so
// the samples track the real-time curve). Offsets are measured exactly, matching a 60-row band
// of pixels between screenshots inside the page (the browser decodes the PNGs). CDP's synthetic
// mouseWheel always reports wheelDeltaY ±120 regardless of deltaY, so the notched/not-notch
// distinction in these runs comes from |deltaY| alone (>= 40 is a notch).

const fs = require("fs");
const [port, outdir] = process.argv.slice(2);
const ORIGIN = "https://agent.1lc.uz";
const STRIP = { x: 200, y: 100, w: 400, h: 200 };
// reference band: rows 60..120 inside the 200-row strip; measurable movement up to 140px.

function connect(wsUrl) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const pending = new Map(); const listeners = []; let nextId = 1;
    ws.onopen = () => resolve({
      send(method, params = {}) { return new Promise((res, rej) => { const id = nextId++; pending.set(id, { res, rej }); ws.send(JSON.stringify({ id, method, params })); }); },
      on(method, fn) { listeners.push({ method, fn }); },
      close() { ws.close(); },
    });
    ws.onerror = () => reject(new Error("websocket error"));
    ws.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.id && pending.has(message.id)) { const { res, rej } = pending.get(message.id); pending.delete(message.id); if (message.error) rej(new Error(message.error.message)); else res(message.result); }
      else if (message.method) { for (const { method, fn } of listeners) if (method === message.method) fn(message.params); }
    };
  });
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function evaluate(page, expression, awaitP = true) {
  const result = await page.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: awaitP });
  if (result.exceptionDetails) throw new Error(`evaluate failed: ${JSON.stringify(result.exceptionDetails).slice(0, 300)}`);
  return result.result.value;
}
async function installLab(page) {
  await evaluate(page, `
    window.__lab = {
      async pixels(b64) {
        const img = new Image();
        await new Promise((res, rej) => { img.onload = res; img.onerror = rej; img.src = "data:image/png;base64," + b64; });
        const c = document.createElement("canvas");
        c.width = img.width; c.height = img.height;
        const ctx = c.getContext("2d");
        ctx.drawImage(img, 0, 0);
        return { w: img.width, h: img.height, d: ctx.getImageData(0, 0, img.width, img.height).data };
      },
      bandOffset(ref, cur, bandY, bandH, search) {
        const w = ref.w;
        let best = null;
        const scores = [];
        for (let off = -search; off <= search; off++) {
          let mism = 0;
          for (let y = 0; y < bandH; y += 2) {
            const ry = bandY + y, cy = bandY + y + off;
            if (ry < 0 || ry >= ref.h || cy < 0 || cy >= cur.h) { mism += w; continue; }
            for (let x = 0; x < w; x += 3) {
              const ri = (ry * w + x) * 4, ci = (cy * w + x) * 4;
              if (ref.d[ri] !== cur.d[ci] || ref.d[ri+1] !== cur.d[ci+1] || ref.d[ri+2] !== cur.d[ci+2]) mism++;
            }
          }
          scores.push([off, mism]);
          if (!best || mism < best.mism) best = { off, mism };
        }
        best.runnerUp = scores.filter(([o]) => Math.abs(o - best.off) > 2).sort((a, b) => a[1] - b[1])[0];
        return best;
      },
    };
    true;
  `);
}
async function shoot(page, clip) {
  const params = { format: "png", captureBeyondViewport: false };
  if (clip) params.clip = { x: 0, y: clip.y, width: 1280, height: clip.h, scale: 1 };
  const png = await page.send("Page.captureScreenshot", params);
  return png.data;
}
async function wheel(page, x, y, deltaY) {
  await page.send("Input.dispatchMouseEvent", { type: "mouseWheel", x, y, deltaX: 0, deltaY });
}

async function main() {
  fs.mkdirSync(outdir, { recursive: true });
  const version = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json());
  const browser = await connect(version.webSocketDebuggerUrl);
  try {
    await browser.send("Browser.setPermission", { permission: { name: "local-network-access" }, setting: "granted", origin: ORIGIN });
  } catch (_) {}
  const targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
  const page = await connect(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
  await page.send("Page.enable");
  await page.send("Runtime.enable");
  await page.send("Page.addScriptToEvaluateOnNewDocument", {
    source: `window.__wheelLog = [];
      window.addEventListener("wheel", (e) => {
        __wheelLog.push({ deltaY: e.deltaY, wheelDeltaY: e.wheelDeltaY, deltaMode: e.deltaMode });
        if (__wheelLog.length > 40) __wheelLog.shift();
      }, true);`,
  });
  await page.send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 500, deviceScaleFactor: 0, mobile: false });
  await page.send("Page.navigate", { url: `${ORIGIN}/settings` });
  await sleep(8000);
  await shoot(page);
  await sleep(1200);
  await installLab(page);

  // scroll positions rest at the top already after navigation; make sure: jump up hard, pump.
  await wheel(page, 640, 250, -823);
  await sleep(900);
  await shoot(page); await shoot(page);

    async function trial(deltaY, tag) {
    // Rest position: top of the page, animation settled (extra shots pump frames).
    await wheel(page, 640, 250, -823);
    await sleep(900);
    await shoot(page);
    const stripRest = await shoot(page, STRIP);
    const A = await shoot(page);
    fs.writeFileSync(`${outdir}/${tag}-rest.png`, Buffer.from(A, "base64"));

    // Sample the animation: rapid clipped screenshots for ~700ms after one event.
    const samples = [];
    const t0 = Date.now();
    await wheel(page, 640, 250, deltaY);
    for (let i = 0; i < 16; i++) {
      const strip = await shoot(page, STRIP);
      samples.push({ t: Date.now() - t0, strip });
    }
    const B = await shoot(page);
    fs.writeFileSync(`${outdir}/${tag}-after.png`, Buffer.from(B, "base64"));

    // That measures at offset 0 only; do the real search per strip against the rest strip.
    const realOffsets = await evaluate(page, `(async () => {
      const ref = await __lab.pixels("${stripRest}");
      const strips = ${JSON.stringify(samples.map((s) => s.strip))};
      const out = [];
      for (const b64 of strips) {
        const cur = await __lab.pixels(b64);
        let best = null;
        for (let off = -170; off <= 170; off++) {
          let mism = 0;
          for (let y = 60; y < 120; y += 2) {
            const cy = y - off;
            if (cy < 0 || cy >= 200) { mism += 9999; continue; }
            for (let x = 0; x < ref.w; x += 2) {
              const ri = (y * ref.w + x) * 4, ci = (cy * ref.w + x) * 4;
              if (ref.d[ri] !== cur.d[ci] || ref.d[ri+1] !== cur.d[ci+1] || ref.d[ri+2] !== cur.d[ci+2]) mism++;
            }
          }
          if (!best || mism < best.mism) best = { off, mism };
        }
        out.push(best);
      }
      return out;
    })()`);
    const seq = samples.map((s, i) => ({ t: s.t, off: realOffsets[i].off, mism: realOffsets[i].mism }));
    console.log(`${tag}: samples: ${JSON.stringify(seq)}`);
    const log = await evaluate(page, `JSON.stringify(window.__wheelLog)`);
    console.log(`${tag}: wheel events: ${log}`);
    await evaluate(page, `window.__wheelLog = []; true`, false);
  }

  await trial(100, "notch100");
  await trial(37, "small37");
  browser.close();
  page.close();
}
main().catch((e) => { console.error(e); process.exit(1); });
