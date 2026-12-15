// Item 3: software-keyboard Enter variants in the phone composer.
const { connect, sleep } = require("./cdp.js");
const fs = require("fs");
const SHOTS = "/tmp/az-touch-102/shots";

(async () => {
  const h = await connect("phone");
  // Make sure the capture listener is installed (survives across sessions in the page,
  // but reinstall harmlessly duplicates — so guard).
  await h.evaluate(`(() => {
    if (window.__captureInstalled) return "already";
    window.__captureInstalled = true;
    const t = document.querySelector("textarea");
    window.__domEvents = [];
    for (const type of ["keydown", "keypress", "keyup", "beforeinput", "input", "compositionstart", "compositionend", "textInput"]) {
      t.addEventListener(type, (e) => {
        window.__domEvents.push({
          type, key: e.key, code: e.code, keyCode: e.keyCode, inputType: e.inputType,
          data: e.data, defaultPrevented: e.defaultPrevented, ts: e.timeStamp | 0,
        });
        if (window.__domEvents.length > 400) window.__domEvents.shift();
      }, true);
    }
    return "installed";
  })()`);

  const clearComposer = async () => {
    // ctrl+a then Backspace through the key pipeline
    await h.cdp.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "a", code: "KeyA", modifiers: 2, windowsVirtualKeyCode: 65 });
    await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "a", code: "KeyA", modifiers: 2, windowsVirtualKeyCode: 65 });
    await sleep(250);
    await h.cdp.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 });
    await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 });
    await sleep(400);
  };

  const ensureHello = async () => {
    // make sure composer is focused and contains exactly "hello"
    const cur = await h.evaluate(`document.querySelector("textarea").value`);
    if (cur !== "hello") {
      await h.tap(150, 608);
      await sleep(700);
      await clearComposer();
      await h.insertText("hello");
      await sleep(500);
    }
    return h.evaluate(`document.querySelector("textarea").value`);
  };

  const collect = async (name) => {
    const events = await h.evaluate(`window.__domEvents`);
    const value = await h.evaluate(`document.querySelector("textarea").value`);
    await h.screenshot(`${SHOTS}/before-enter-${name}.png`);
    return { events, valueAfter: value };
  };

  const resetCapture = () => h.evaluate(`window.__domEvents = []; "reset"`);

  const out = {};

  // ---------- variant a: hardware-style Enter (rawKeyDown + char \r + keyUp)
  let v = await ensureHello();
  out.a = { valueBefore: v };
  await resetCapture();
  await h.cdp.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, nativeVirtualKeyCode: 13 });
  await h.cdp.send("Input.dispatchKeyEvent", { type: "char", key: "Enter", code: "Enter", text: "\r", windowsVirtualKeyCode: 13, nativeVirtualKeyCode: 13 });
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, nativeVirtualKeyCode: 13 });
  await sleep(1200);
  Object.assign(out.a, await collect("a"));

  // ---------- variant b1: keyDown/keyUp Unidentified 229, browser-generated beforeinput attempt via char \r only
  v = await ensureHello();
  out.b1 = { valueBefore: v };
  await resetCapture();
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Unidentified", code: "", windowsVirtualKeyCode: 229 });
  await h.cdp.send("Input.dispatchKeyEvent", { type: "char", text: "\r", key: "Unidentified", windowsVirtualKeyCode: 229 });
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Unidentified", code: "", windowsVirtualKeyCode: 229 });
  await sleep(1200);
  Object.assign(out.b1, await collect("b1-char-only"));

  // ---------- variant b2: insertText("\n")
  v = await ensureHello();
  out.b2 = { valueBefore: v };
  await resetCapture();
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Unidentified", code: "", windowsVirtualKeyCode: 229 });
  await h.cdp.send("Input.insertText", { text: "\n" });
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Unidentified", code: "", windowsVirtualKeyCode: 229 });
  await sleep(1200);
  Object.assign(out.b2, await collect("b2-inserttext-nl"));

  // ---------- variant b3: synthetic beforeinput insertLineBreak on the textarea
  v = await ensureHello();
  out.b3 = { valueBefore: v };
  await resetCapture();
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Unidentified", code: "", windowsVirtualKeyCode: 229 });
  await h.evaluate(`(() => {
    const t = document.querySelector("textarea");
    const e = new InputEvent("beforeinput", { inputType: "insertLineBreak", bubbles: true, cancelable: true });
    t.dispatchEvent(e);
    return e.defaultPrevented;
  })()`);
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Unidentified", code: "", windowsVirtualKeyCode: 229 });
  await sleep(1200);
  Object.assign(out.b3, await collect("b3-synthetic-linebreak"));

  // ---------- variant c: synthetic beforeinput insertParagraph
  v = await ensureHello();
  out.c = { valueBefore: v };
  await resetCapture();
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Unidentified", code: "", windowsVirtualKeyCode: 229 });
  await h.evaluate(`(() => {
    const t = document.querySelector("textarea");
    const e = new InputEvent("beforeinput", { inputType: "insertParagraph", bubbles: true, cancelable: true });
    t.dispatchEvent(e);
    return e.defaultPrevented;
  })()`);
  await h.cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Unidentified", code: "", windowsVirtualKeyCode: 229 });
  await sleep(1200);
  Object.assign(out.c, await collect("c-synthetic-paragraph"));

  fs.writeFileSync("/tmp/az-touch-102/enter-results.json", JSON.stringify(out, null, 2));
  console.log("ENTER DONE");
  process.exit(0);
})().catch((e) => { console.error(e.stack || e.message); process.exit(1); });
