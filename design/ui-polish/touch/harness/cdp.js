// CDP harness for agentZ web-app touch/text-input testing.
// Library + CLI. No dependencies: uses Node 24's built-in WebSocket and fetch.
//
// Modes:
//   phone   390x660 DPR 3, touch emulation, Android Chrome UA
//   desktop 1280x800, no touch, default UA
//
// CLI:  node cdp.js <mode> <action> [args...]
//   actions: open <url>, tap x y, longpress x y ms, swipe x1 y1 x2 y2 ms,
//            insert <text>, key <key>, rawenter, rightclick x y, shot <path>,
//            mirror, eval <js>, console [n]
// Library: const {connect} = require("./cdp.js"); const h = await connect("phone", {...})

const { spawn, execSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const http = require("http");

const BASE = "/tmp/az-touch-102";
const CHROME = "/usr/bin/google-chrome";
const DEBUG_PORTS = { phone: 9262, desktop: 9263 };

const MODES = {
  phone: {
    width: 390,
    height: 660,
    dpr: 3,
    mobile: true,
    touch: true,
    ua: "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Mobile Safari/537.36",
    uaMetadata: {
      platform: "Android",
      platformVersion: "14",
      mobile: true,
      model: "Pixel 8",
      architecture: "arm",
      bitness: "64",
    },
  },
  desktop: { width: 1280, height: 800, dpr: 1, mobile: false, touch: false, ua: null },
};

function sleep(ms) { return new Promise((r) => setTimeout(r, ms)); }

function getJson(port, path) {
  return new Promise((resolve, reject) => {
    http.get({ host: "127.0.0.1", port, path }, (res) => {
      let body = "";
      res.on("data", (c) => (body += c));
      res.on("end", () => { try { resolve(JSON.parse(body)); } catch (e) { reject(e); } });
    }).on("error", reject);
  });
}

class CDP {
  constructor(ws) {
    this.ws = ws;
    this.id = 0;
    this.pending = new Map();
    this.listeners = [];
    ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(msg.error.message + " " + (msg.error.data || "")));
        else resolve(msg.result);
      } else if (msg.method) {
        for (const fn of this.listeners) fn(msg.method, msg.params);
      }
    });
  }
  static async connect(wsUrl) {
    const ws = new WebSocket(wsUrl);
    await new Promise((res, rej) => {
      ws.addEventListener("open", res, { once: true });
      ws.addEventListener("error", rej, { once: true });
    });
    return new CDP(ws);
  }
  send(method, params = {}) {
    const id = ++this.id;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  on(fn) { this.listeners.push(fn); }
}

function chromeRunning(port) {
  return getJson(port, "/json/version").then(() => true).catch(() => false);
}

async function launchChrome(mode, { fresh = false } = {}) {
  const port = DEBUG_PORTS[mode];
  const profile = `${BASE}/profiles/${mode}`;
  if (fresh) {
    try { execSync(`pkill -f "user-data-dir=${profile}" 2>/dev/null || true`); } catch {}
    fs.rmSync(profile, { recursive: true, force: true });
    await sleep(500);
  }
  if (await chromeRunning(port)) return port;
  fs.mkdirSync(profile, { recursive: true });
  const args = [
    ...(process.env.HEADFUL ? [] : ["--headless=new"]),
    `--remote-debugging-port=${port}`,
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-session-crashed-bubble",
    "--hide-crash-restore-bubble",
    "--disable-features=Translate",
    "--mute-audio",
    "--enable-unsafe-swiftshader",
    "--use-angle=swiftshader",
    "about:blank",
  ];
  const out = fs.openSync(`${BASE}/harness/chrome-${mode}.log`, "a");
  const child = spawn(CHROME, args, { detached: true, stdio: ["ignore", out, out] });
  child.unref();
  for (let i = 0; i < 50; i++) {
    await sleep(200);
    if (await chromeRunning(port)) return port;
  }
  throw new Error(`chrome (${mode}) didn't come up; see ${BASE}/harness/chrome-${mode}.log`);
}

class Harness {
  constructor(cdp, mode, targetId) {
    this.cdp = cdp;
    this.mode = mode;
    this.targetId = targetId;
    this.consoleLines = [];
    this.consoleFile = `${BASE}/harness/console-${mode}.log`;
  }

  async init() {
    const c = this.cdp;
    await c.send("Page.enable");
    await c.send("Runtime.enable");
    let m = MODES[this.mode];
    // Optional per-run metrics override, for reaching clipped UI in phone mode.
    const overrideFile = `${BASE}/harness/metrics-${this.mode}.json`;
    if (fs.existsSync(overrideFile)) {
      m = { ...m, ...JSON.parse(fs.readFileSync(overrideFile, "utf8")) };
    }
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: m.width, height: m.height, deviceScaleFactor: m.dpr, mobile: m.mobile,
    });
    if (m.touch) {
      await c.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
      await c.send("Emulation.setEmitTouchEventsForMouse", { enabled: false });
    }
    if (m.ua) {
      await c.send("Emulation.setUserAgentOverride", {
        userAgent: m.ua,
        userAgentMetadata: m.uaMetadata,
        acceptLanguage: "en-US",
      });
    }
    c.on((method, params) => {
      if (method === "Runtime.consoleAPICalled") {
        const line = `[${new Date().toISOString()}] ${params.type}: ` +
          params.args.map((a) => a.value !== undefined ? (typeof a.value === "string" ? a.value : JSON.stringify(a.value)) : (a.description || a.type)).join(" ");
        this.consoleLines.push(line);
        fs.appendFileSync(this.consoleFile, line + "\n");
      } else if (method === "Runtime.exceptionThrown") {
        const d = params.exceptionDetails;
        const line = `[${new Date().toISOString()}] exception: ${d.text} ${(d.exception && d.exception.description) || ""}`;
        this.consoleLines.push(line);
        fs.appendFileSync(this.consoleFile, line + "\n");
      }
    });
  }

  async navigate(url) {
    await this.cdp.send("Page.navigate", { url });
  }

  async evaluate(expression, awaitPromise = false) {
    const r = await this.cdp.send("Runtime.evaluate", {
      expression, returnByValue: true, awaitPromise,
    });
    if (r.exceptionDetails) throw new Error("eval failed: " + JSON.stringify(r.exceptionDetails).slice(0, 500));
    return r.result.value;
  }

  async tap(x, y) {
    const c = this.cdp;
    if (MODES[this.mode].touch) {
      await c.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y, id: 1 }] });
      await sleep(60);
      await c.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    } else {
      await c.send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
      await sleep(40);
      await c.send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
    }
  }

  async longPress(x, y, ms = 900) {
    const c = this.cdp;
    await c.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y, id: 1 }] });
    await sleep(ms);
    await c.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  }

  async swipe(x1, y1, x2, y2, ms = 300) {
    const c = this.cdp;
    await c.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: x1, y: y1, id: 1 }] });
    const steps = 10;
    for (let i = 1; i <= steps; i++) {
      await sleep(ms / steps);
      await c.send("Input.dispatchTouchEvent", {
        type: "touchMove",
        touchPoints: [{ x: x1 + ((x2 - x1) * i) / steps, y: y1 + ((y2 - y1) * i) / steps, id: 1 }],
      });
    }
    await c.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  }

  async insertText(text) {
    await this.cdp.send("Input.insertText", { text });
  }

  // key("Enter") — hardware-style rawKeyDown/char/keyUp; key("a") types 'a' similarly.
  async key(key, opts = {}) {
    const c = this.cdp;
    const defs = {
      Enter: { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: "\r" },
      Escape: { key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 },
      Backspace: { key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 },
    };
    const d = { ...(defs[key] || { key, code: key, windowsVirtualKeyCode: key.charCodeAt(0) }), ...opts };
    const base = { key: d.key, code: d.code, windowsVirtualKeyCode: d.windowsVirtualKeyCode, nativeVirtualKeyCode: d.windowsVirtualKeyCode };
    await c.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...base });
    if (d.text) {
      await c.send("Input.dispatchKeyEvent", { type: "char", text: d.text, ...base });
    }
    await c.send("Input.dispatchKeyEvent", { type: "keyUp", ...base });
  }

  async rawKeyEvent(params) {
    await this.cdp.send("Input.dispatchKeyEvent", params);
  }

  async rightClick(x, y) {
    const c = this.cdp;
    await c.send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "right", clickCount: 1 });
    await sleep(40);
    await c.send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "right", clickCount: 1 });
  }

  async click(x, y) {
    const c = this.cdp;
    await c.send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
    await sleep(40);
    await c.send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
  }

  async screenshot(file) {
    const r = await this.cdp.send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(file, Buffer.from(r.data, "base64"));
    return file;
  }

  async mirrorState() {
    return this.evaluate(`(() => {
      const t = document.querySelector("textarea");
      if (!t) return null;
      return {
        inputmode: t.getAttribute("inputmode"),
        readOnly: t.readOnly,
        disabled: t.disabled,
        value: t.value,
        selectionStart: t.selectionStart,
        selectionEnd: t.selectionEnd,
        selectionDirection: t.selectionDirection,
        active: document.activeElement === t,
        enterkeyhint: t.getAttribute("enterkeyhint"),
        rect: t.getBoundingClientRect().toJSON(),
      };
    })()`);
  }
}

// Connect (launching chrome if needed) to the first page target, or create one.
async function connect(mode, { fresh = false, url = null } = {}) {
  const port = await launchChrome(mode, { fresh });
  const targets = await getJson(port, "/json/list");
  let page = targets.find((t) => t.type === "page");
  if (!page) {
    const created = await getJson(port, "/json/new?about:blank").catch(() => null);
    if (!created) throw new Error("no page target");
    page = created;
  }
  const cdp = await CDP.connect(page.webSocketDebuggerUrl);
  const h = new Harness(cdp, mode, page.id);
  await h.init();
  if (url) await h.navigate(url);
  return h;
}

async function cli() {
  const [mode, action, ...args] = process.argv.slice(2);
  if (!MODES[mode]) { console.error("usage: node cdp.js <phone|desktop> <action> [args]"); process.exit(2); }
  const fresh = args.includes("--fresh") ? (args.splice(args.indexOf("--fresh"), 1), true) : false;
  const h = await connect(mode, { fresh });
  switch (action) {
    case "open": await h.navigate(args[0]); await sleep(1500); break;
    case "tap": await h.tap(Number(args[0]), Number(args[1])); break;
    case "click": await h.click(Number(args[0]), Number(args[1])); break;
    case "longpress": await h.longPress(Number(args[0]), Number(args[1]), Number(args[2] || 900)); break;
    case "swipe": await h.swipe(...args.slice(0, 5).map(Number)); break;
    case "insert": await h.insertText(args.join(" ").replace(/^"|"$/g, "")); break;
    case "key": await h.key(args[0]); break;
    case "rightclick": await h.rightClick(Number(args[0]), Number(args[1])); break;
    case "shot": await h.screenshot(args[0] || `${BASE}/shots/shot.png`); break;
    case "mirror": console.log(JSON.stringify(await h.mirrorState(), null, 2)); break;
    case "eval": console.log(JSON.stringify(await h.evaluate(args.join(" "), false), null, 2)); break;
    case "sleep": await sleep(Number(args[0] || 1000)); break;
    default: console.error("unknown action " + action); process.exit(2);
  }
  process.exit(0);
}

if (require.main === module) {
  cli().catch((e) => { console.error(e.message); process.exit(1); });
}

module.exports = { connect, Harness, MODES, sleep, BASE };
