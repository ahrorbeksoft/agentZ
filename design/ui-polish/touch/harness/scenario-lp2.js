const { connect, sleep } = require("./cdp.js");
const SHOTS = "/tmp/az-touch-102/shots";
(async () => {
  const h = await connect("phone");
  await h.tap(150, 608);
  await sleep(900);
  await h.insertText("hello world");
  await sleep(900);
  const v = await h.evaluate(`document.querySelector("textarea").value`);
  console.log("mirror value after typing:", JSON.stringify(v));
  await h.screenshot(`${SHOTS}/composer-hello2.png`);
  process.exit(0);
})().catch((e) => { console.error(e.stack || e.message); process.exit(1); });
