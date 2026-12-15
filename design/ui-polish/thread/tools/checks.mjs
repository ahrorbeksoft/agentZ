#!/usr/bin/env node
// Interaction checks for the redesigned phone thread UI on the web rig:
// drives the phone profile in one CDP session and screenshots each step into
// /tmp/az-out-checks/. Pass/fail is read off the shots and the console notes.
//
//   node checks.mjs [a|b|c|d|e|f|g]     (default: all of them)
import fs from "node:fs";
import { execFileSync } from "node:child_process";

const RIG = "/tmp/az-rig-104";
const DATA = "/tmp/az-data-104";
const ORIGIN = "https://agent.1lc.uz";
const OUT = "/tmp/az-out-checks";
const which = process.argv[2] || "all";

const targets = await (await fetch("http://127.0.0.1:9224/json")).json();
const page = targets.find((t) => t.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
let nextId = 1;
const pending = new Map();
ws.onmessage = (event) => {
  const m = JSON.parse(event.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m.result); pending.delete(m.id); }
};
const send = (method, params = {}) => new Promise((r) => { const id = nextId++; pending.set(id, r); ws.send(JSON.stringify({ id, method, params })); });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function phoneProfile() {
  await send("Emulation.setDeviceMetricsOverride", { width: 390, height: 660, deviceScaleFactor: 1, mobile: true });
  await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
  await send("Network.setUserAgentOverride", { userAgent: "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36" });
}
async function desktop760() {
  await send("Emulation.setDeviceMetricsOverride", { width: 760, height: 700, deviceScaleFactor: 1, mobile: false });
  await send("Emulation.setTouchEmulationEnabled", { enabled: false });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
  await send("Network.setUserAgentOverride", { userAgent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36" });
}
async function tap(x, y, touch = true) {
  if (touch) {
    await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    await sleep(50);
    await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } else {
    await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
    await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
  }
  await sleep(800);
}
async function longPress(x, y, holdMs = 700) {
  await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
  await sleep(holdMs);
  await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await sleep(800);
}
async function shot(name) {
  await sleep(250);
  const r = await send("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(`${OUT}/${name}.png`, Buffer.from(r.data, "base64"));
  console.log(`shot ${name}`);
}
async function open(url, wait = 8000) {
  await send("Page.navigate", { url: "about:blank" });
  await sleep(400);
  await send("Page.navigate", { url });
  await sleep(wait);
}
async function evalJs(expression) {
  const r = await send("Runtime.evaluate", { expression, returnByValue: true });
  return r?.result?.value;
}
function azctl(command, argsList) {
  return execFileSync("python3", [`${RIG}/azctl.py`, DATA, command, ...argsList], { encoding: "utf8" }).trim().replace(/^"|"$/g, "");
}
const threads = JSON.parse(fs.readFileSync(`${RIG}/threads.json`, "utf8"));
const threadUrl = (id) => `${ORIGIN}/remote-1/${id}`;

await send("Page.enable");
await send("Runtime.enable");

// a. pill -> card, inputmode, typing, send, collapse on conversation tap
if (which === "all" || which === "a") {
  await phoneProfile();
  azctl("raw", [JSON.stringify({ SetUnsentText: { thread_id: threads.hello, text: null, mentions: [] } })]);
  await open(threadUrl(threads.hello));
  await shot("a1-rest");
  await tap(180, 632);
  await shot("a2-expanded");
  const inputmode = await evalJs("document.querySelector('textarea')?.inputMode || document.querySelector('textarea')?.getAttribute('inputmode') || 'none'");
  console.log("a: inputmode =", inputmode);
  await send("Input.insertText", { text: "hello" });
  await sleep(400);
  await shot("a3-typed");
  await tap(347, 627); // send
  await sleep(3500);
  await shot("a4-sent");
  // collapse: tap the conversation with the composer empty (it is, after sending)
  await tap(195, 400);
  await sleep(600);
  await shot("a5-after-conversation-tap");
}

// b. thread settings: model and thinking picks change the chip; scrim closes
if (which === "all" || which === "b") {
  await phoneProfile();
  await open(threadUrl(threads.hello));
  await tap(180, 632);      // expand
  await tap(140, 627);      // chip -> settings sheet
  await sleep(600);
  await shot("b1-settings");
  await tap(90, 338);       // Opus row
  await sleep(500);
  await tap(60, 516);       // Thinking Low
  await sleep(400);
  await shot("b2-picked");
  await tap(355, 169);      // Done
  await sleep(700);
  await shot("b3-chip-after-done");
  // reopen and close via scrim
  await tap(140, 627);
  await sleep(600);
  await tap(195, 80);       // scrim
  await sleep(600);
  await shot("b4-after-scrim");
  // restore Sonnet/Medium for the other checks
  await tap(140, 627);
  await sleep(600);
  await tap(100, 383);
  await sleep(400);
  await tap(180, 516);
  await sleep(400);
  await tap(355, 169);
  await tap(195, 400);      // collapse composer
}

// c. add sheet: File in… starts a mention; Photos opens the file chooser
if (which === "all" || which === "c") {
  await phoneProfile();
  await open(threadUrl(threads.hello));
  await tap(180, 632);
  await tap(37, 627);       // + -> Add sheet
  await sleep(700);
  await shot("c1-add-sheet");
  await tap(110, 525);      // File in az-proj-104…
  await sleep(900);
  await shot("c2-file-mention");
  // Photos opens the file chooser
  await send("Page.setInterceptFileChooserDialog", { enabled: true });
  let chooser = false;
  const chooserPromise = new Promise((r) => {
    const listener = (event) => {
      const m = JSON.parse(event.data);
      if (m.method === "Page.fileChooserOpened") { chooser = true; r(true); }
    };
    ws.addEventListener("message", listener);
    setTimeout(() => r(false), 4000);
  });
  await tap(37, 627);
  await sleep(600);
  await tap(66, 408);       // Photos tile
  const got = await chooserPromise;
  console.log("c: file chooser opened =", got || chooser);
  await shot("c3-photos");
  await send("Page.setInterceptFileChooserDialog", { enabled: false });
}

// d. approval dock deny/allow; question dock answer; plan buttons
if (which === "all" || which === "d") {
  await phoneProfile();
  // Deny
  let id = azctl("new-thread", ["0", "permission"]);
  await sleep(2500);
  await open(threadUrl(id));
  await sleep(2000);
  await shot("d1-approval-pending");
  await tap(105, 617);      // Deny
  await sleep(2500);
  await shot("d2-after-deny");
  // Allow
  id = azctl("new-thread", ["0", "permission"]);
  await sleep(2500);
  await open(threadUrl(id));
  await sleep(2000);
  await tap(270, 617);      // Allow
  await sleep(2500);
  await shot("d3-after-allow");
  // question: Other… opens a text field; an option + Answer continues the turn
  id = azctl("new-thread", ["0", "question"]);
  await sleep(2500);
  await open(threadUrl(id));
  await sleep(2000);
  await tap(105, 618);      // Other…
  await sleep(700);
  await shot("d4-other-field");
  await tap(150, 478);      // first option
  await sleep(400);
  await tap(270, 618);      // Answer
  await sleep(2500);
  await shot("d5-after-answer");
  // plan: stacked buttons answer
  id = azctl("new-thread", ["0", "plan"]);
  await sleep(2500);
  await open(threadUrl(id));
  await sleep(2000);
  await shot("d6-plan-pending");
  await tap(195, 617);      // "No, keep planning" — the bottom stacked button
  await sleep(2500);
  await shot("d7-after-plan-answer");
}

// e. thread menu: Review Changes + Back; Rename
if (which === "all" || which === "e") {
  await phoneProfile();
  await open(threadUrl(threads.conversation));
  await tap(360, 30);       // header menu
  await sleep(600);
  await tap(100, 341);      // Review Changes
  await sleep(1200);
  await shot("e1-changes");
  await tap(28, 30);        // Back -> the thread, not the list
  await sleep(900);
  await shot("e2-back-to-thread");
  await tap(360, 30);
  await sleep(600);
  await tap(80, 481);       // Rename
  await sleep(900);
  await shot("e3-rename-bar");
  await send("Input.insertText", { text: "Renamed thread" });
  await sleep(300);
  await send("Input.dispatchKeyEvent", { type: "keyDown", windowsVirtualKeyCode: 13, key: "Enter", text: "\r" });
  await send("Input.dispatchKeyEvent", { type: "keyUp", windowsVirtualKeyCode: 13, key: "Enter" });
  await sleep(900);
  await shot("e4-renamed");
}

// f. long-press message sheet; copy; folded work line toggles
if (which === "all" || which === "f") {
  await phoneProfile();
  await open(threadUrl(threads.hello));
  await longPress(350, 85);
  await shot("f1-message-sheet");
  // Copy Message row: position read off f1 — first row under the title usually ~y+50
  await tap(120, 320);
  await sleep(600);
  await shot("f2-after-copy");
  // work line toggle in the tool-call thread
  await open(threadUrl(threads["tool-call"]));
  await tap(90, 487);       // open the fold
  await sleep(700);
  await shot("f3-fold-open");
  await tap(90, 487);
  await sleep(700);
  await shot("f4-fold-closed-or-open");
}

// g. desktop 760x700: settings/sign-in clicks leave no tooltip over the sheet
if (which === "all" || which === "g") {
  await desktop760();
  await open(threadUrl(threads.hello));
  // settings is the gear in the sidebar's footer; at 760 the desktop layout shows.
  // move the mouse onto it, click, wait without moving.
  await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 40, y: 630 });
  await sleep(600);
  await tap(40, 630, false);
  await sleep(1200);
  await shot("g1-settings-sheet");
  await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 640, y: 22 });
  await sleep(300);
  await tap(640, 22, false);   // Sign in
  await sleep(1200);
  await shot("g2-signin");
}

console.log("checks done");
ws.close();
