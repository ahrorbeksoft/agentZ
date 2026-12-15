// Phone evidence capture: items 1 (composer comparison), 2 (long-press), 3 (enter variants).
const { connect, sleep } = require("./cdp.js");
const fs = require("fs");
const SHOTS = "/tmp/az-touch-102/shots";
const URL = "http://localhost:8102/remote-1/2";

(async () => {
  const h = await connect("phone");
  await h.navigate(URL);
  await sleep(7000);
  await h.screenshot(`${SHOTS}/phone-thread.png`);

  // ---- item 1 comparison: tap the composer, read mirror state
  // (find composer at the bottom of the thread view; tap center-bottom)
  // First look: take stock of layout from the screenshot; composer is near bottom.
  // We tap at (195, 600) initially; adjust after inspecting screenshot externally.
  const composerTap = async (x, y) => {
    await h.tap(x, y);
    await sleep(1200);
    return h.mirrorState();
  };

  // Install the DOM event capture listener on the mirror textarea (item 3).
  await h.evaluate(`(() => {
    const t = document.querySelector("textarea");
    window.__domEvents = [];
    for (const type of ["keydown", "keypress", "keyup", "beforeinput", "input", "compositionstart", "compositionend"]) {
      t.addEventListener(type, (e) => {
        window.__domEvents.push({
          type, key: e.key, code: e.code, inputType: e.inputType, data: e.data,
          defaultPrevented: e.defaultPrevented, ts: e.timeStamp | 0,
        });
        if (window.__domEvents.length > 300) window.__domEvents.shift();
      }, true);
    }
    return "capture installed";
  })()`);

  const out = { mirrorAfterComposerTap: null, longpress: {}, enter: {} };
  out.mirrorAfterComposerTap = await composerTap(195, 600);
  fs.writeFileSync("/tmp/az-touch-102/phone-scenario.json", JSON.stringify(out, null, 2));
  await h.screenshot(`${SHOTS}/phone-composer-tapped.png`);
  console.log("STAGE1 DONE");
  process.exit(0);
})().catch((e) => { console.error(e.stack || e.message); process.exit(1); });
