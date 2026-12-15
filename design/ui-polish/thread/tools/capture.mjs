#!/usr/bin/env node
// Drives headless Chrome over plain CDP (no dependencies, Node 24) for the web-rig
// captures of the agentZ thread view (design/mobile-view topics 6-11, 16). The GPUI web
// app draws to one canvas, so everything is coordinates: `shot` takes a screenshot,
// look at it, then `tap`/`type`/`key` by what you see.
//
//   node capture.mjs shot out.png [--profile phone]
//   node capture.mjs tap 100 200
//   node capture.mjs type "hello"
//   node capture.mjs key enter
//   node capture.mjs scroll 600          # wheel down at the window's center
//   node capture.mjs swipe 200 500 200 200
//   node capture.mjs open https://agent.1lc.uz/
//   node capture.mjs eval "document.title"
//   node capture.mjs wait 800
//
// Chrome: started by rig.sh on 127.0.0.1:9224 with agent.1lc.uz mapped to loopback.
// Profiles: phone (390x660, touch, Android UA) and desktop (1280x800); desktop-1024 is
// 1024x768. Pass `--profile` on EVERY invocation: each run re-applies its profile (phone
// by default) and dark `prefers-color-scheme`, so a bare `shot` flips the emulation back
// to the phone layout.

import fs from "node:fs";

const DEBUG_PORT = process.env.RIG_DEBUG_PORT || 9224;

const PROFILES = {
  phone: {
    width: 390, height: 660, deviceScaleFactor: 1, mobile: true, touch: true,
    userAgent: "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
  },
  desktop: {
    width: 1280, height: 800, deviceScaleFactor: 1, mobile: false, touch: false,
    userAgent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
  },
  "desktop-1024": {
    width: 1024, height: 768, deviceScaleFactor: 1, mobile: false, touch: false,
    userAgent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
  },
};

let profile = PROFILES.phone;
let nextId = 1;
const pending = new Map();
let ws;

async function connect() {
  const targets = await (await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`)).json();
  const page = targets.find((target) => target.type === "page");
  if (!page) throw new Error("no page target in chrome");
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  ws.onmessage = (event) => {
    const message = JSON.parse(event.data);
    if (message.id && pending.has(message.id)) {
      const { resolve, reject } = pending.get(message.id);
      pending.delete(message.id);
      if (message.error) reject(new Error(JSON.stringify(message.error)));
      else resolve(message.result);
    }
  };
}

function send(method, params = {}) {
  const id = nextId++;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
  });
}

async function applyProfile() {
  await send("Emulation.setDeviceMetricsOverride", {
    width: profile.width, height: profile.height,
    deviceScaleFactor: profile.deviceScaleFactor, mobile: profile.mobile,
  });
  await send("Emulation.setTouchEmulationEnabled", {
    enabled: profile.touch, maxTouchPoints: 5,
  });
  await send("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-color-scheme", value: "dark" }],
  });
  await send("Network.setUserAgentOverride", { userAgent: profile.userAgent });
  if (profile.touch) {
    await send("Emulation.setEmitTouchEventsForMouse", { enabled: true, configuration: "mobile" }).catch(() => {});
  }
}

export async function tap(x, y) {
  if (profile.touch) {
    await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } else {
    await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
    await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
  }
}

async function swipe(x1, y1, x2, y2, steps = 12) {
  if (profile.touch) {
    await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: x1, y: y1 }] });
    for (let step = 1; step <= steps; step++) {
      await send("Input.dispatchTouchEvent", {
        type: "touchMove",
        touchPoints: [{ x: x1 + ((x2 - x1) * step) / steps, y: y1 + ((y2 - y1) * step) / steps }],
      });
      await new Promise((resolve) => setTimeout(resolve, 16));
    }
    await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } else {
    await send("Input.dispatchMouseEvent", {
      type: "mouseWheel", x: x1, y: y1, deltaX: x1 - x2, deltaY: (y1 - y2) * 3,
    });
  }
}

async function shot(file) {
  const result = await send("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(file, Buffer.from(result.data, "base64"));
  console.log(`shot: ${file}`);
}

async function typeText(text) {
  await send("Input.insertText", { text });
}

const KEYS = {
  enter: { windowsVirtualKeyCode: 13, key: "Enter", text: "\r" },
  escape: { windowsVirtualKeyCode: 27, key: "Escape" },
  backspace: { windowsVirtualKeyCode: 8, key: "Backspace" },
  tab: { windowsVirtualKeyCode: 9, key: "Tab" },
};

async function key(name) {
  const description = KEYS[name];
  if (!description) throw new Error(`unknown key ${name}`);
  await send("Input.dispatchKeyEvent", { type: "keyDown", ...description });
  await send("Input.dispatchKeyEvent", { type: "keyUp", ...description });
}

async function main() {
  const args = process.argv.slice(2);
  let command;
  const rest = [];
  for (let index = 0; index < args.length; index++) {
    if (args[index] === "--profile") {
      profile = PROFILES[args[++index]];
      if (!profile) throw new Error("unknown profile");
    } else if (!command) {
      command = args[index];
    } else {
      rest.push(args[index]);
    }
  }
  await connect();
  await applyProfile();
  await send("Network.enable");
  await send("Network.setCacheDisabled", { cacheDisabled: true });
  await send("Page.enable");
  switch (command) {
    case "shot": await shot(rest[0] || "shot.png"); break;
    case "tap": await tap(Number(rest[0]), Number(rest[1])); break;
    case "swipe": await swipe(...rest.map(Number)); break;
    case "scroll": {
      const delta = Number(rest[0] || 300);
      await send("Input.dispatchMouseEvent", {
        type: "mouseWheel", x: profile.width / 2, y: profile.height / 2, deltaX: 0, deltaY: delta,
      });
      break;
    }
    case "type": await typeText(rest.join(" ")); break;
    case "key": await key(rest[0]); break;
    case "open": {
      // Through about:blank first: navigating to the URL the page is already on is a
      // same-document no-op, which after a reload at "/" a thread's URL would be.
      await send("Page.navigate", { url: "about:blank" });
      await new Promise((resolve) => setTimeout(resolve, 700));
      await send("Page.navigate", { url: rest[0] });
      await new Promise((resolve) => setTimeout(resolve, Number(rest[1] || 8000)));
      break;
    }
    case "eval": {
      const result = await send("Runtime.evaluate", { expression: rest.join(" "), returnByValue: true });
      console.log(JSON.stringify(result.result?.value));
      break;
    }
    case "wait": await new Promise((resolve) => setTimeout(resolve, Number(rest[0]))); break;
    default:
      console.error("commands: shot tap swipe scroll type key open eval wait");
      process.exit(2);
  }
  ws.close();
}

main().catch((error) => {
  console.error(error.message);
  process.exit(1);
});
