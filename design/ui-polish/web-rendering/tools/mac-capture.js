// Drives headless Chrome over plain CDP (Node's built-in WebSocket) to capture the web app's
// screens for the rendering harness. Usage:
//
//   node web-capture.js <devtools-port> <outdir> <scale> <pairing-file> <demo-thread-slug>
//
// <pairing-file> holds the pair link's fragment ("<address>/<code>") when pairing is needed,
// or is empty once the profile is paired. <demo-thread-slug> is the thread's route path, e.g.
// "remote-1/3" — when empty, the thread screen is reached through the Go To picker instead.
// Writes linux-web-<screen>-<scale>x.png into <outdir> and prints a JSON report of the
// devicePixelRatio, the canvas size and the graphics backend the page logged.

const fs = require("fs");

const [port, outdir, scale, pairingFile, threadSlug] = process.argv.slice(2);
const ORIGIN = "https://agent.1lc.uz";

function connect(wsUrl) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const pending = new Map();
    const listeners = [];
    let nextId = 1;
    ws.onopen = () =>
      resolve({
        send(method, params = {}) {
          return new Promise((res, rej) => {
            const id = nextId++;
            pending.set(id, { res, rej });
            ws.send(JSON.stringify({ id, method, params }));
          });
        },
        on(method, fn) {
          listeners.push({ method, fn });
        },
        close() {
          ws.close();
        },
      });
    ws.onerror = (e) => reject(new Error("websocket error"));
    ws.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.id && pending.has(message.id)) {
        const { res, rej } = pending.get(message.id);
        pending.delete(message.id);
        if (message.error) rej(new Error(`${message.error.message} (${message.error.code})`));
        else res(message.result);
      } else if (message.method) {
        for (const { method, fn } of listeners) {
          if (method === message.method) fn(message.params);
        }
      }
    };
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function evaluate(page, expression) {
  const result = await page.send("Runtime.evaluate", {
    expression,
    returnByValue: true,
    awaitPromise: true,
  });
  if (result.exceptionDetails) {
    throw new Error(`evaluate failed: ${JSON.stringify(result.exceptionDetails).slice(0, 400)}`);
  }
  return result.result.value;
}

async function shoot(page, name) {
  const png = await page.send("Page.captureScreenshot", {
    format: "png",
    captureBeyondViewport: false,
  });
  fs.writeFileSync(`${outdir}/${name}`, Buffer.from(png.data, "base64"));
  console.log(`wrote ${name}`);
}

async function click(page, x, y, button = "left") {
  for (const type of ["mousePressed", "mouseReleased"]) {
    await page.send("Input.dispatchMouseEvent", {
      type,
      x,
      y,
      button,
      clickCount: 1,
    });
    await sleep(60);
  }
}

async function key(page, keyName, code, keyCode, modifiers) {
  for (const type of ["rawKeyDown", "keyUp"]) {
    await page.send("Input.dispatchKeyEvent", {
      type,
      key: keyName,
      code,
      windowsVirtualKeyCode: keyCode,
      nativeVirtualKeyCode: keyCode,
      modifiers,
    });
    await sleep(50);
  }
}

async function typeText(page, text) {
  await page.send("Input.insertText", { text });
}

// Waits until the page's canvas has been up for `ms` without the URL changing underneath us.
async function settle(page, ms) {
  await sleep(ms);
}

async function main() {
  const version = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json());
  const browser = await connect(version.webSocketDebuggerUrl);
  // Chrome's Local Network Access check refuses ws://127.0.0.1 from a public page headless;
  // grant it as design/web-parity.md's tests did.
  try {
    await browser.send("Browser.setPermission", {
      permission: { name: "local-network-access" },
      setting: "granted",
      origin: ORIGIN,
    });
    console.log("local-network-access granted (setPermission)");
  } catch (error) {
    try {
      await browser.send("Browser.grantPermissions", {
        permissions: ["localNetworkAccess"],
        origin: ORIGIN,
      });
      console.log("local-network-access granted (grantPermissions)");
    } catch (second) {
      console.log(`permission grant failed: ${error.message}; ${second.message}`);
    }
  }

  const targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
  const target = targets.find((t) => t.type === "page");
  const page = await connect(target.webSocketDebuggerUrl);

  // WEBCAP_HOST_MAC spoofs a Mac's browser before the page loads, so the capture shows the
  // text style the app picks for macOS; files are named linux-web-as-mac-* then.
  const prefix = "mac-web";
  const asMac = false;
  if (asMac) {
    await page.send("Emulation.setUserAgentOverride", {
      userAgent:
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
      platform: "MacIntel",
    });
  }

  try {
    const state = JSON.parse(fs.readFileSync(`${process.env.HOME}/azwr-mac/ls-state.json`, "utf8"));
    const lines = Object.entries(state)
      .map(([k, v]) => `localStorage.setItem(${JSON.stringify(k)}, ${JSON.stringify(v)});`)
      .join("\n");
    await page.send("Page.addScriptToEvaluateOnNewDocument", {
      source: `try {\n${lines}\n} catch (e) {}`,
    });
    console.log(`localStorage state injected (${Object.keys(state).length} keys)`);
  } catch (e) { console.log("no ls-state.json injected: " + e.message); }

  const consoleLines = [];
  await page.send("Page.enable");
  await page.send("Runtime.enable");
  page.on("Runtime.consoleAPICalled", (params) => {
    consoleLines.push(params.args.map((a) => a.value ?? a.description ?? "").join(" "));
  });
  page.on("Log.entryAdded", (params) => {
    consoleLines.push(params.entry.text);
  });
  try {
    await page.send("Log.enable");
  } catch (_) {}

  // The scale reaches the page two ways, and they are not the same: overriding the
  // deviceScaleFactor here leaves ResizeObserver's device-pixel box (and with it the canvas
  // backing) at CSS pixels, so the capture is an upscale of a 1x render. Chrome started with
  // --force-device-scale-factor really renders at the scale; deviceScaleFactor 0 then keeps
  // the flag's factor and only pins the viewport size (box-capture.sh sets WEBCAP_DSF_ZERO).
  await page.send("Emulation.setDeviceMetricsOverride", {
    width: 1280,
    height: 800,
    deviceScaleFactor: process.env.WEBCAP_DSF_ZERO ? 0 : Number(scale),
    mobile: false,
  });
  await page.send("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-color-scheme", value: "dark" }],
  });

  // Pairing, the first time: the link's fragment carries <address>/<code>, and the app
  // redeems it and keeps the token in localStorage.
  let pairing = "";
  try {
    pairing = fs.readFileSync(pairingFile, "utf8").trim();
  } catch (_) {}
  if (pairing) {
    await page.send("Page.navigate", { url: `${ORIGIN}/pair#${pairing}` });
    // The link opens Add Machine with the address and secret filled in; Enter pairs.
    await sleep(9000);
    await key(page, "Enter", "Enter", 13, 0);
    let tokens = null;
    for (let i = 0; i < 120; i++) {
      await sleep(500);
      try {
        tokens = await evaluate(
          page,
          `localStorage.getItem("agentZ:device-tokens")`
        );
      } catch (_) {}
      if (tokens) break;
    }
    if (!tokens) {
      console.log("PAIRING FAILED: no device tokens in localStorage");
    } else {
      console.log(`paired: ${tokens}`);
      fs.unlinkSync(pairingFile);
    }
  }

  const demoText = "The quick brown fox jumps over the lazy dog 0123456789 -> != fi fl";

  async function openThread() {
    if (threadSlug) {
      await page.send("Page.navigate", { url: `${ORIGIN}/${threadSlug}` });
      await settle(page, 9000);
    } else {
      // The Go To picker: ctrl+p, the thread's title, Enter.
      await page.send("Page.navigate", { url: `${ORIGIN}/` });
      await settle(page, 9000);
      await key(page, "p", "KeyP", 80, 2);
      await sleep(700);
      await typeText(page, "Checkout page");
      await sleep(900);
      await key(page, "Enter", "Enter", 13, 0);
      await settle(page, 2500);
    }
  }

  async function diagnostics(tag) {
    const info = await evaluate(
      page,
      `(() => {
        const canvas = document.querySelector("canvas");
        const rect = canvas ? canvas.getBoundingClientRect() : null;
        return {
          dpr: window.devicePixelRatio,
          canvasWidth: canvas ? canvas.width : null,
          canvasHeight: canvas ? canvas.height : null,
          cssWidth: rect ? rect.width : null,
          cssHeight: rect ? rect.height : null,
          url: location.pathname,
          platform: navigator.platform,
          maxTouchPoints: navigator.maxTouchPoints,
        };
      })()`
    );
    console.log(`diag ${tag}: ${JSON.stringify(info)}`);
    return info;
  }

  // thread
  await openThread();
  const adapter = await evaluate(page, `(async () => {
    if (!navigator.gpu) return { gpu: null };
    const a = await navigator.gpu.requestAdapter();
    if (!a) return { gpu: true, adapter: null };
    const info = a.info || {};
    return { gpu: true, adapter: true, features: [...a.features], vendor: info.vendor, architecture: info.architecture, description: info.description };
  })()`);
  console.log(`adapter: ${JSON.stringify(adapter)}`);
  await diagnostics("thread");
  await shoot(page, `${prefix}-thread-${scale}x.png`);
  // The first capture forces the frames headless Chrome otherwise skips, and the
  // ResizeObserver's device-pixel size only reaches the canvas backing then: read again.
  await shoot(page, `.throwaway-${scale}x.png`);
  await diagnostics("thread-post-frame");
  fs.unlinkSync(`${outdir}/.throwaway-${scale}x.png`);

  // settings
  await page.send("Page.navigate", { url: `${ORIGIN}/settings` });
  await settle(page, 5000);
  await shoot(page, `${prefix}-settings-${scale}x.png`);

  // composer: the thread again, click the composer, type (replacing any draft left behind).
  await openThread();
  await click(page, 640, 720);
  await sleep(500);
  await key(page, "a", "KeyA", 65, 4);
  await sleep(300);
  await typeText(page, demoText);
  await sleep(1200);
  await shoot(page, `${prefix}-composer-${scale}x.png`);

  // selection: select all in the composer.
  await key(page, "a", "KeyA", 65, 4);
  await sleep(700);
  await shoot(page, `${prefix}-selection-${scale}x.png`);

  // menu: the composer's model picker, clicked where it sits at this layout.
  await key(page, "Escape", "Escape", 27, 0);
  await sleep(400);
  await click(page, 420, 763);
  await sleep(1200);
  await shoot(page, `${prefix}-menu-${scale}x.png`);

  // clean the composer for the next capture
  await key(page, "Escape", "Escape", 27, 0);
  await sleep(400);
  await click(page, 640, 720);
  await sleep(400);
  await key(page, "a", "KeyA", 65, 4);
  await sleep(300);
  await key(page, "Backspace", "Backspace", 8, 0);
  await sleep(500);

  console.log(`console: ${JSON.stringify(consoleLines.slice(0, 60))}`);
  browser.close();
  page.close();
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
