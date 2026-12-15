const { connect, sleep } = require("./cdp.js");
const SHOTS = "/tmp/az-touch-102/shots";
(async () => {
  const h = await connect("phone");
  // long-press on the agent message body text ("The page builds...")
  await h.longPress(100, 219, 900);
  await sleep(700);
  await h.screenshot(`${SHOTS}/before-longpress-message.png`);
  // type "hello world" in the composer: tap the composer text area first
  await h.tap(150, 566);
  await sleep(900);
  await h.insertText("hello world");
  await sleep(900);
  await h.screenshot(`${SHOTS}/composer-hello.png`);
  process.exit(0);
})().catch((e) => { console.error(e.stack || e.message); process.exit(1); });
