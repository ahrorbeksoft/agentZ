const { connect, sleep } = require("./cdp.js");
const SHOTS = "/tmp/az-touch-102/shots";
(async () => {
  const h = await connect("desktop");
  // click into the composer text area (has "hello world" draft), select all, delete
  await h.click(500, 706);
  await sleep(700);
  await h.cdp.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "a", code: "KeyA", modifiers: 2, windowsVirtualKeyCode: 65 });
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "a", code: "KeyA", modifiers: 2, windowsVirtualKeyCode: 65 });
  await sleep(300);
  await h.cdp.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 });
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 });
  await sleep(600);
  const v = await h.evaluate(`document.querySelector("textarea").value`);
  console.log("composer mirror after clear:", JSON.stringify(v));
  await h.screenshot(`${SHOTS}/menu-empty-check.png`);
  // right-click the composer
  await h.rightClick(500, 706);
  await sleep(900);
  await h.screenshot(`${SHOTS}/before-composer-menu-cut.png`);
  console.log("MENU2 DONE");
  process.exit(0);
})().catch((e) => { console.error(e.stack || e.message); process.exit(1); });
