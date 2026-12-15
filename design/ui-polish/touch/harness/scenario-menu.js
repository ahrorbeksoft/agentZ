// Item 4: desktop composer right-click menu with nothing selected.
const { connect, sleep } = require("./cdp.js");
const SHOTS = "/tmp/az-touch-102/shots";
(async () => {
  const h = await connect("desktop");
  await h.navigate("http://localhost:8102/remote-1/2");
  await sleep(6500);
  // click the composer (empty) then right-click it
  await h.click(500, 480);
  await sleep(800);
  await h.rightClick(500, 480);
  await sleep(900);
  await h.screenshot(`${SHOTS}/before-composer-menu-cut.png`);
  console.log("MENU DONE");
  process.exit(0);
})().catch((e) => { console.error(e.stack || e.message); process.exit(1); });
