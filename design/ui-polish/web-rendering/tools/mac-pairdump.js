// Pairs with the fragment in ~/azwr-mac/pairing-fragment, then dumps ALL of localStorage
// into ~/azwr-mac/ls-state.json (in-memory read, no reliance on chrome's disk flush).
const fs = require("fs");
const [port] = process.argv.slice(2);
const ORIGIN = "https://agent.1lc.uz";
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
async function evaluate(page, expression) {
  const result = await page.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails).slice(0, 300));
  return result.result.value;
}
async function key(page, keyName, code, keyCode, modifiers) {
  for (const type of ["rawKeyDown", "keyUp"]) {
    await page.send("Input.dispatchKeyEvent", { type, key: keyName, code, windowsVirtualKeyCode: keyCode, nativeVirtualKeyCode: keyCode, modifiers });
    await sleep(50);
  }
}
async function main() {
  const version = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json());
  const browser = await connect(version.webSocketDebuggerUrl);
  try { await browser.send("Browser.setPermission", { permission: { name: "local-network-access" }, setting: "granted", origin: ORIGIN }); } catch (_) {}
  const targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
  const page = await connect(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
  await page.send("Page.enable"); await page.send("Runtime.enable");
  const fragment = fs.readFileSync(`${process.env.HOME}/azwr-mac/pairing-fragment`, "utf8").trim();
  await page.send("Page.navigate", { url: `${ORIGIN}/pair#${fragment}` });
  await sleep(9000);
  await key(page, "Enter", "Enter", 13, 0);
  let tokens = null;
  for (let i = 0; i < 100; i++) {
    await sleep(500);
    try { tokens = await evaluate(page, `localStorage.getItem("agentZ:device-tokens")`); } catch (_) {}
    if (tokens) break;
  }
  if (!tokens) { console.log("PAIRING FAILED"); process.exit(1); }
  console.log("paired, dumping localStorage");
  await sleep(4000);
  const dump = await evaluate(page, `JSON.stringify(Object.fromEntries(Object.keys(localStorage).map(k => [k, localStorage.getItem(k)])))`);
  fs.writeFileSync(`${process.env.HOME}/azwr-mac/ls-state.json`, dump);
  console.log("keys:", Object.keys(JSON.parse(dump)).join(", "));
  browser.close(); page.close();
}
main().catch((e) => { console.error(e); process.exit(1); });
