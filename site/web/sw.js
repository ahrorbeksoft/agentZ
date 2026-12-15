// Caches immutable content-hashed web app assets (JS, fonts, icon) so refreshes load
// without re-downloading them, and cleans up older caches after a new deploy.
const CACHE = "agentz-assets-__BUILD_HASH__";
const IMMUTABLE_PATHS = new Set([
  "/__AGENTZ_JS__",
  "/__AGENTZ_WASM__",
  "/icon.svg",
  "/apple-touch-icon.png",
  "/icon-192.png",
  "/icon-512.png",
]);

self.addEventListener("install", () => {
  self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(
          keys
            .filter((key) => key.startsWith("agentz-assets-") && key !== CACHE)
            .map((key) => caches.delete(key)),
        ),
      )
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  if (event.request.method !== "GET") {
    return;
  }
  const url = new URL(event.request.url);
  if (url.origin !== self.location.origin) {
    return;
  }
  const isImmutable =
    IMMUTABLE_PATHS.has(url.pathname) || url.pathname.startsWith("/fonts/");
  if (!isImmutable) {
    return;
  }
  event.respondWith(
    caches.open(CACHE).then(async (cache) => {
      const cached = await cache.match(event.request);
      if (cached) {
        return cached;
      }
      const response = await fetch(event.request);
      if (response.ok) {
        cache.put(event.request, response.clone());
      }
      return response;
    }),
  );
});
