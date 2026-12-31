// agentZ's service worker: a start after the first needs nothing from the network. Each build
// keeps its page, code and module in a cache of its own, `agentz-assets-<build>` (signing out
// keeps every `agentz-assets-*` cache: it holds only code), and the page is served from it at
// once while the network is asked for a newer one (stale-while-revalidate). A newer build
// comes with a newer copy of this script, which downloads that build in the background, so
// the start after it is instant too, and then drops the older build's cache.
const BUILD = "__BUILD_HASH__";
const CACHE = `agentz-assets-${BUILD}`;
const PAGE = "/";
// The page, the app's JS and module, and wasm-bindgen's snippets (`tooling/build-web.sh`).
const PRECACHE = __PRECACHE__;
// Kept once fetched: the rest of this build's files that never change within it.
const KEPT = new Set([
  "/icon.svg",
  "/apple-touch-icon.png",
  "/icon-192.png",
  "/icon-512.png",
  "/icon-maskable-512.png",
  "/manifest.webmanifest",
  "/dictation-worker.js",
]);
const KEPT_PREFIXES = ["/wasm/", "/mermaid.", "/fonts/", "/speech_worker", "/snippets/"];

function isModule(path) {
  return path.startsWith("/wasm/");
}

// The page, which the assets answer in place of a file they don't have, with 200.
function isHtml(response) {
  return (response.headers.get("content-type") ?? "").startsWith("text/html");
}

// Stores a response with its whole body read into memory first. Chrome's Cache Storage
// refuses a body it gets as a stream once it's over an eighth of a disk cache it sizes from
// the free disk: 10 MB on a Mac with 3 GB free, under the 34 MB module. A body in memory is
// stored whatever its size; a Blob that large is spilled to disk and fails the same way.
async function keep(cache, path, response) {
  const body = await response.arrayBuffer();
  await cache.put(
    path,
    new Response(body, {
      status: response.status,
      statusText: response.statusText,
      headers: response.headers,
    }),
  );
}

self.addEventListener("install", (event) => {
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE);
      // On the first install the page is downloading the module itself and keeps it here
      // (`index.html`); an update downloads this build's whole start now, while the older one runs.
      const update = self.registration.active !== null;
      for (const path of PRECACHE) {
        if ((!update && isModule(path)) || (await cache.match(path))) continue;
        // The app's files carry their hash in their names, so a copy the browser has is this
        // build's; it asks again itself for one that doesn't, a snippet.
        const response = await fetch(path === PAGE ? new Request(path, { cache: "no-cache" }) : path);
        if (!response.ok || (path !== PAGE && isHtml(response))) {
          throw new Error(`${path}: ${response.status}`);
        }
        if (path === PAGE && !(await response.clone().text()).includes(BUILD)) {
          // A newer deploy than this script: its own script keeps its page.
          continue;
        }
        try {
          await keep(cache, path, response);
        } catch (error) {
          // Out of room: this build still takes over, and what it couldn't keep is
          // downloaded as it's asked for. Failing the install would leave the older build
          // running for good, every start asking for this one again.
          console.warn(`keeping ${path}:`, error);
        }
      }
      await self.skipWaiting();
    })(),
  );
});

// A notification the page had this worker show (`gpui_web/src/notifications.rs`): its click
// brings the app forward, which opens what the tag names.
self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(
    (async () => {
      const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
      // The one used last comes first.
      const app = windows.find((client) => isAppPage(new URL(client.url)));
      if (!app) {
        await self.clients.openWindow(PAGE);
        return;
      }
      app.postMessage({ type: "NOTIFICATION_CLICKED", tag: event.notification.tag });
      await app.focus();
    })(),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      const keys = await caches.keys();
      await Promise.all(
        keys
          .filter(
            (key) =>
              (key.startsWith("agentz-assets-") && key !== CACHE) ||
              // Where older pages kept the unpacked module beside this cache's packed one.
              key.startsWith("agentz-wasm-"),
          )
          .map((key) => caches.delete(key)),
      );
      await self.clients.claim();
    })(),
  );
});

// The app's own pages: any path the Worker answers with index.html, not its API, files,
// OAuth documents or the owner's telemetry.
function isAppPage(url) {
  const path = url.pathname;
  if (path.startsWith("/api/") || path.startsWith("/oauth/") || path.startsWith("/wasm/")) {
    return false;
  }
  if (path === "/telemetry" || path.startsWith("/telemetry/")) {
    return false;
  }
  const name = path.slice(path.lastIndexOf("/") + 1);
  return !name.includes(".");
}

async function page(event) {
  const cache = await caches.open(CACHE);
  const network = fetch(new Request(PAGE, { cache: "no-cache" })).then(async (response) => {
    if (response.ok) {
      if ((await response.clone().text()).includes(BUILD)) {
        await cache.put(PAGE, response.clone());
      } else {
        // A newer deploy: its script downloads it for the next start.
        self.registration.update().catch(() => {});
      }
    }
    return response;
  });
  const cached = await cache.match(PAGE);
  if (cached) {
    event.waitUntil(network.catch(() => {}));
    return cached;
  }
  return network;
}

async function kept(event) {
  const request = event.request;
  const cache = await caches.open(CACHE);
  const cached = await cache.match(request, { ignoreVary: true });
  if (cached) {
    return cached;
  }
  const response = await fetch(request);
  if (response.status === 200 && !isHtml(response)) {
    // Stored as it streams to the page, which compiles a module as it arrives.
    event.waitUntil(keep(cache, request, response.clone()).catch(() => {}));
  }
  return response;
}

self.addEventListener("fetch", (event) => {
  const request = event.request;
  // A ranged request (an <audio> element's) is left to the browser's own cache.
  if (request.method !== "GET" || request.headers.has("range")) {
    return;
  }
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) {
    return;
  }
  if (request.mode === "navigate") {
    if (isAppPage(url)) {
      event.respondWith(page(event));
    }
    return;
  }
  const path = url.pathname;
  if (
    PRECACHE.includes(path) ||
    KEPT.has(path) ||
    KEPT_PREFIXES.some((prefix) => path.startsWith(prefix))
  ) {
    event.respondWith(kept(event));
  }
});
