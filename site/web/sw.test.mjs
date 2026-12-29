// The service worker (`sw.js`) run in a context of its own, with a fake Cache Storage, as
// `tooling/build-web.sh` fills it in.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const BUILD = "abc123";
const MODULE_PATH = `/wasm/agentz_bg.${BUILD}.wasm`;
const PRECACHE = ["/", `/agentz.${BUILD}.js`, MODULE_PATH];

// `refuses(path, response)` says whether a put fails, as Chrome's does when out of room.
// The assets lack the paths in `missing`: they answer the page, as Cloudflare's do.
function load({ refuses = () => false, missing = [] } = {}) {
  const source = readFileSync(new URL("./sw.js", import.meta.url), "utf8")
    .replace("__BUILD_HASH__", BUILD)
    .replace("__PRECACHE__", JSON.stringify(PRECACHE));
  const listeners = {};
  const stores = new Map();
  const worker = { skippedWaiting: false, warnings: [], stores };
  const cacheFor = (name) => {
    if (!stores.has(name)) {
      stores.set(name, new Map());
    }
    const entries = stores.get(name);
    return {
      async match(path) {
        return entries.get(typeof path === "string" ? path : new URL(path.url).pathname);
      },
      async put(path, response) {
        const key = typeof path === "string" ? path : new URL(path.url).pathname;
        if (refuses(key, response)) {
          throw new Error("Cache.put() encountered a network error");
        }
        entries.set(key, response);
      },
    };
  };
  const self = {
    location: { origin: "https://agent.example" },
    registration: { active: {}, update: async () => {} },
    clients: { claim: async () => {} },
    addEventListener: (name, listener) => {
      listeners[name] = listener;
    },
    skipWaiting: async () => {
      worker.skippedWaiting = true;
    },
  };
  const context = vm.createContext({
    self,
    caches: {
      open: async (name) => cacheFor(name),
      keys: async () => [...stores.keys()],
      delete: async (name) => stores.delete(name),
    },
    fetch: async (request) => {
      const path = new URL(request.url ?? request, "https://agent.example").pathname;
      const page = path === "/" || missing.includes(path);
      const response = new Response(
        page ? `<script src="/agentz.${BUILD}.js"></script>` : `${path} body`,
        { headers: { "content-type": page ? "text/html; charset=utf-8" : "application/wasm" } },
      );
      // Its body comes as a stream, of no length known ahead.
      response.streamed = true;
      return response;
    },
    Request: class extends Request {
      constructor(input, init) {
        super(new URL(input, "https://agent.example"), init);
      }
    },
    Response,
    URL,
    console: { warn: (...args) => worker.warnings.push(args.join(" ")) },
  });
  vm.runInContext(source, context);
  worker.install = async () => {
    let done;
    listeners.install({ waitUntil: (promise) => (done = promise) });
    await done;
  };
  worker.get = async (path) => {
    const waits = [];
    let answer;
    listeners.fetch({
      request: { url: `https://agent.example${path}`, method: "GET", headers: new Headers() },
      respondWith: (promise) => (answer = promise),
      waitUntil: (promise) => waits.push(promise),
    });
    const response = await answer;
    await Promise.all(waits);
    return response;
  };
  return worker;
}

test("an update keeps its whole start, the module read into memory", async () => {
  // Chrome refuses a streamed body over an eighth of its disk cache; one in memory it keeps.
  const worker = load({ refuses: (path, response) => path === MODULE_PATH && response.streamed });
  await worker.install();
  assert.ok(worker.skippedWaiting);
  const kept = worker.stores.get(`agentz-assets-${BUILD}`);
  assert.deepEqual([...kept.keys()].sort(), [...PRECACHE].sort());
  assert.equal(await kept.get(MODULE_PATH).text(), `${MODULE_PATH} body`);
  assert.equal(kept.get(MODULE_PATH).headers.get("content-type"), "application/wasm");
});

test("an update with no room for its module still takes over", async () => {
  const worker = load({ refuses: (path) => path === MODULE_PATH });
  await worker.install();
  assert.ok(worker.skippedWaiting, "installed");
  const kept = worker.stores.get(`agentz-assets-${BUILD}`);
  assert.ok(!kept.has(MODULE_PATH));
  assert.ok(kept.has(`/agentz.${BUILD}.js`));
  assert.equal(worker.warnings.length, 1);
});

test("a build whose files are gone already neither takes over nor keeps the page as one", async () => {
  const gone = `/agentz.${BUILD}.js`;
  const worker = load({ missing: [gone] });
  await assert.rejects(worker.install());
  assert.ok(!worker.skippedWaiting);

  await worker.get(gone);
  assert.ok(!worker.stores.get(`agentz-assets-${BUILD}`).has(gone));
});
