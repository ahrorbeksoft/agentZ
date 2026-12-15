#!/usr/bin/env node
// Captures the thread-view screenshots of design/mobile-view topics 6-11 and 16 from the
// web rig in one Chrome session (CDP emulation overrides die with the session that set
// them, so every step of a run has to share one connection — never drive multi-step
// phone interactions through separate capture.mjs invocations: re-applying the profile
// resizes the window and the sheets close themselves).
//
//   node capture_all.mjs <outdir> --profile phone|desktop|desktop-1024 [--only name,name]
//
// Needs the rig running (rig.sh): the scratch server with its threads, the static servers
// and headless Chrome on 127.0.0.1:9224. Creates the approval/question/plan threads fresh
// through azctl.py (their prompts stay pending), so the attention banner is up only for
// the captures that want it. Thread ids are read from /tmp/az-rig-104/threads.json, which
// setup_threads.py writes.

import fs from "node:fs";
import { execFileSync } from "node:child_process";

const DEBUG_PORT = process.env.RIG_DEBUG_PORT || 9224;
const RIG = process.env.RIG_DIR || "/tmp/az-rig-104";
const DATA = process.env.RIG_DATA || "/tmp/az-data-104";
const ORIGIN = "https://agent.1lc.uz";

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

const args = process.argv.slice(2);
const outdir = args[0] || "/tmp/az-shots-out";
let profileName = "phone";
let only = null;
for (let index = 1; index < args.length; index++) {
  if (args[index] === "--profile") profileName = args[++index];
  if (args[index] === "--only") only = args[++index].split(",");
}
const profile = PROFILES[profileName];
fs.mkdirSync(outdir, { recursive: true });

let ws;
let nextId = 1;
const pending = new Map();

async function connect() {
  const targets = await (await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`)).json();
  const pages = targets.filter((target) => target.type === "page");
  if (pages.length !== 1) console.error(`warning: ${pages.length} page targets, driving the first`);
  ws = new WebSocket(pages[0].webSocketDebuggerUrl);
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

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function open(url, wait = 8000) {
  await send("Page.navigate", { url: "about:blank" });
  await sleep(500);
  await send("Page.navigate", { url });
  await sleep(wait);
}

async function tap(x, y) {
  if (profile.touch) {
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

async function swipe(x, y1, y2) {
  await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y: y1 }] });
  for (let step = 1; step <= 10; step++) {
    await send("Input.dispatchTouchEvent", {
      type: "touchMove",
      touchPoints: [{ x, y: y1 + ((y2 - y1) * step) / 10 }],
    });
    await sleep(16);
  }
  await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await sleep(500);
}

async function dragX(x1, x2, y) {
  await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: x1, y }] });
  for (let step = 1; step <= 10; step++) {
    await send("Input.dispatchTouchEvent", {
      type: "touchMove",
      touchPoints: [{ x: x1 + ((x2 - x1) * step) / 10, y }],
    });
    await sleep(16);
  }
  await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await sleep(500);
}

async function swipeDown(x = 200, y1 = 500, y2 = 200) {
  if (!profile.touch) return;
  await swipe(x, y1, y2);
}

async function typeText(text) {
  await send("Input.insertText", { text });
  await sleep(300);
}

async function shot(name) {
  await sleep(300);
  const result = await send("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(`${outdir}/${name}.png`, Buffer.from(result.data, "base64"));
  console.log(`${name}.png`);
}

function azctl(command, argsList) {
  return execFileSync("python3", [`${RIG}/azctl.py`, DATA, command, ...argsList], { encoding: "utf8" }).trim().replace(/^"|"$/g, "");
}

function newThread(promptText) {
  return azctl("new-thread", ["0", promptText]);
}

const threadUrl = (id) => `${ORIGIN}/remote-1/${id}`;

async function run() {
  await connect();
  await send("Emulation.setDeviceMetricsOverride", {
    width: profile.width, height: profile.height,
    deviceScaleFactor: profile.deviceScaleFactor, mobile: profile.mobile,
  });
  await send("Emulation.setTouchEmulationEnabled", { enabled: profile.touch, maxTouchPoints: 5 });
  await send("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-color-scheme", value: "dark" }],
  });
  await send("Network.setUserAgentOverride", { userAgent: profile.userAgent });
  await send("Network.enable");
  await send("Network.setCacheDisabled", { cacheDisabled: true });
  await send("Page.enable");

  const threads = JSON.parse(fs.readFileSync(`${RIG}/threads.json`, "utf8"));
  const phone = profileName === "phone";
  const wanted = (name) => !only || only.includes(name);

  // Phone layout anchors (390x660), read off the exploration shots of the redesigned UI:
  //   resting composer pill (180,632); expanded card: textarea (180,570), + (37,627),
  //   model chip (140,627); header back (28,30), menu (360,30); sheet scrim (195,80);
  //   Thread-settings rows: Sonnet (100,383), Done (355,169);
  //   Thread menu rows: Review Changes (100,341); approval dock Deny (105,617) Allow
  //   (270,617). Desktop anchors are the before-script's, the desktop layout is unchanged.
  const at = phone
    ? {
        pill: [180, 632], chip: [140, 627], add: [37, 627], textarea: [180, 570],
        back: [28, 30], menu: [360, 30], scrim: [195, 80], send: [347, 627],
        done: [355, 169], reviewChanges: [100, 341],
      }
    : {
        composer: [620, 706], chip: [420, 762], add: [328, 762],
      };

  if (wanted("06-conversation")) {
    await open(threadUrl(threads.conversation));
    await swipeDown();
    await swipeDown();
    await shot(phone ? "06-conversation" : profileName === "desktop-1024" ? "desktop-1024-conversation" : "desktop-conversation");
  }

  if (wanted("06-tool-call")) {
    await open(threadUrl(threads["tool-call"]));
    // The finished turn's calls fold into "Worked for 0s ›"; it opens to one condensed
    // summary row, which opens into the cards. Coordinates verified per layout.
    if (phone) {
      // The fold sits just over the composer; opening it pushes the rows under the
      // "Scroll to end" pill, which the tap clears, then the condensed row opens
      // into the cards and the pill scrolls them into view.
      await tap(70, 557);   // the fold
      await tap(195, 578);  // scroll-to-end pill
      await tap(150, 561);  // the condensed summary row
      await tap(195, 578);  // scroll-to-end pill again
    } else {
      await tap(360, 514);
      await tap(475, 560);
    }
    await shot(phone ? "06-tool-call" : "desktop-tool-call");
  }

  if (wanted("07-diff")) {
    await open(threadUrl(threads.diff));
    if (phone) {
      await tap(70, 557);   // the fold
      await tap(195, 578);  // scroll-to-end pill
      await tap(150, 561);  // the edit row inside it
      await tap(195, 578);  // scroll the open diff into view
      await sleep(600);
      await shot("07-diff");
      // Horizontal drag inside the open diff: long lines scroll sideways in the card.
      await dragX(300, 60, 500);
      await shot("07-diff-scrolled");
    } else {
      await tap(400, 466);
      await tap(612, 506);
      await sleep(600);
      await shot("desktop-diff");
    }
  }

  if (phone && wanted("16-home")) {
    await open(threadUrl(threads.conversation));
    await tap(...at.back);
    await sleep(1500);
    await shot("16-home");
  }

  if (phone && (wanted("08-composer-rest") || wanted("16-message-actions"))) {
    // The typed text of earlier runs is a draft on the thread; clear it for the
    // empty-composer shots.
    azctl("raw", [JSON.stringify({ SetUnsentText: { thread_id: threads.hello, text: null, mentions: [] } })]);
    await open(threadUrl(threads.hello));
    if (wanted("08-composer-rest")) await shot("08-composer-rest");
    if (wanted("16-message-actions")) await shot("16-message-actions");

    if (wanted("16-message-sheet")) {
      // The footer's more button (copy at x22, more at x63 in the hello layout).
      await tap(63, 225);
      await shot("16-message-sheet");
      await tap(...at.scrim);
    }
    if (wanted("16-user-message-sheet")) {
      await longPress(350, 85);
      await shot("16-user-message-sheet");
      await tap(...at.scrim);
    }
    if (wanted("16-thread-menu") || wanted("16-after-tap-header")) {
      await tap(...at.menu);
      if (wanted("16-thread-menu")) await shot("16-thread-menu");
      if (wanted("16-after-tap-header")) {
        await tap(...at.reviewChanges);
        await sleep(1200);
        await shot("16-review-changes");
        await tap(...at.back);
        await sleep(900);
        await shot("16-after-tap-header");
      } else {
        await tap(...at.scrim);
      }
    }
  }

  if (wanted("08-composer-focused")) {
    await open(threadUrl(threads.hello));
    await tap(...(phone ? at.pill : at.composer));
    await typeText("Also hide the traffic lights on the web");
    await sleep(500);
    await shot(phone ? "08-composer-focused" : "desktop-composer-focused");
  }

  if (wanted("09-picker-model")) {
    if (phone) {
      // Open the thread fresh and grow the pill (the draft keeps it grown either way),
      // then the chip opens Thread settings.
      await open(threadUrl(threads.hello));
      await tap(...at.pill);
      await tap(...at.chip);
      await sleep(900);
      await shot("09-picker-model");
      if (wanted("09-picker-model-scrolled")) {
        await swipe(195, 450, 200);
        await shot("09-picker-model-scrolled");
      }
      await tap(...at.done);
    } else {
      await tap(...at.chip);
      await sleep(900);
      await shot("desktop-picker-model");
    }
  }

  if (phone && wanted("09-picker-add")) {
    await tap(...at.add);
    await sleep(900);
    await shot("09-picker-add");
    await tap(...at.scrim);
  }

  // The pending scenarios: fresh threads, so their waiting state is certain and the
  // attention banner exists only from here on.
  let approvalId = null;
  if (wanted("10-approval")) {
    approvalId = newThread("permission");
    await sleep(2500);
    await open(threadUrl(approvalId));
    await sleep(2500);
    await shot(phone ? "10-approval" : "desktop-approval");
    fs.writeFileSync(`${outdir}/approval-thread`, approvalId);
    // Answer it right away: the banner is only for 11-banner, which makes its own.
    if (phone) {
      await tap(270, 617);
      await sleep(1500);
    }
    azctl("cancel", [approvalId]);
    approvalId = null;
  }

  if (wanted("11-question")) {
    const id = newThread("question");
    await sleep(2500);
    await open(threadUrl(id));
    await sleep(2500);
    await shot(phone ? "11-question" : "desktop-question");
    // Answer it so the banner doesn't leak into later captures: first option, then Answer.
    if (phone) {
      await tap(150, 478);
      await tap(270, 618);
    }
    azctl("cancel", [id]);
  }

  if (phone && wanted("11-questions")) {
    const id = newThread("questions");
    await sleep(2500);
    await open(threadUrl(id));
    await sleep(2500);
    await shot("11-questions");
    azctl("cancel", [id]);
  }

  if (wanted("11-plan")) {
    const id = newThread("plan");
    await sleep(2500);
    await open(threadUrl(id));
    await sleep(2500);
    await shot(phone ? "11-plan" : "desktop-plan");
    azctl("cancel", [id]);
  }

  if (phone && wanted("11-banner")) {
    // A fresh approval waits in one thread while another is open: the banner shows.
    const waiting = newThread("permission");
    await sleep(2500);
    await open(threadUrl(threads.conversation));
    await shot("11-banner");
    azctl("cancel", [waiting]);
  }

  ws.close();
}

run().catch((error) => {
  console.error(error);
  process.exit(1);
});
