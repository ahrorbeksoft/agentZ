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
  "/manifest.webmanifest",
  "/dictation-worker.js",
]);
const KEPT_PREFIXES = ["/wasm/", "/mermaid.", "/fonts/", "/speech_worker", "/snippets/"];

function isModule(path) {
  return path.startsWith("/wasm/");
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
        const response = await fetch(new Request(path, { cache: "no-cache" }));
        if (!response.ok) {
          throw new Error(`${path}: ${response.status}`);
        }
        if (path === PAGE && !(await response.clone().text()).includes(BUILD)) {
          // A newer deploy than this script: its own script keeps its page.
          continue;
        }
        await cache.put(path, response);
      }
      await self.skipWaiting();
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

// The app's own pages: any path the Worker answers with index.html, not its API, files or
// OAuth documents.
function isAppPage(url) {
  const path = url.pathname;
  if (path.startsWith("/api/") || path.startsWith("/oauth/") || path.startsWith("/wasm/")) {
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
  if (response.status === 200) {
    // Stored as it streams to the page, which compiles a module as it arrives.
    event.waitUntil(cache.put(request, response.clone()).catch(() => {}));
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
