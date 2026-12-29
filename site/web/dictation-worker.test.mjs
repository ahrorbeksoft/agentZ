// The dictation worker (`dictation-worker.js`) run in a context of its own, with a fake
// recognizer, Cache Storage and downloads the tests finish by hand.
import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { gzipSync } from "node:zlib";

const IMPORT = 'import init, * as speech from "./__SPEECH_JS__";';
const FILE = gzipSync("a model");

function pack(name) {
  return {
    name: `${name}.gz`,
    installed: name,
    url: `https://models.example/${name}.gz`,
    size: FILE.length,
    sha256: crypto.createHash("sha256").update(FILE).digest("hex"),
  };
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 20));

function load({ init = async () => {} } = {}) {
  const source = readFileSync(new URL("./dictation-worker.js", import.meta.url), "utf8")
    .replace(IMPORT, "")
    .replace("import.meta.url", '"https://agent.example/dictation-worker.js"');
  const kept = new Map();
  const worker = { posted: [], downloads: [], kept };
  const context = vm.createContext({
    init,
    speech: {
      loadedPacks: () => [],
      loadPack: () => {},
      start: () => {},
      push: () => JSON.stringify([{ kind: "text", committed: "", tentative: "hello", language: "en" }]),
      stop: () => JSON.stringify({ kind: "done", text: "Hello.", language: "en" }),
    },
    caches: {
      open: async () => ({
        match: async (key) => kept.get(key)?.clone(),
        put: async (key, response) => kept.set(key, response),
        delete: async (key) => kept.delete(key),
      }),
    },
    fetch: (url, { signal }) =>
      new Promise((resolve, reject) => {
        signal.addEventListener("abort", () => reject(signal.reason));
        worker.downloads.push({ url, finish: () => resolve(new Response(FILE)) });
      }),
    postMessage: (message) => worker.posted.push(structuredClone(message)),
    AbortController,
    Blob,
    DecompressionStream,
    Response,
    URL,
    crypto,
    console: { warn: () => {} },
  });
  vm.runInContext(source, context);
  worker.send = (...messages) => {
    for (const data of messages) context.onmessage({ data });
    return settled();
  };
  worker.told = () => worker.posted.filter((message) => message.type === "told").map((m) => m.told.kind);
  worker.of = (type) => worker.posted.filter((message) => message.type === type);
  return worker;
}

const START = {
  type: "start",
  start: {},
  files: { packs: [{ id: "en", file: "en" }], vad: "vad", paragraphs: "paragraphs" },
};

test("a dictation goes on while another language downloads", async () => {
  const worker = load();
  worker.kept.set("/dictation-models/en", new Response("model"));
  worker.kept.set("/dictation-models/vad", new Response("model"));
  await worker.send(
    { type: "install", file: pack("uz") },
    START,
    { type: "push", samples: [] },
    { type: "stop" },
  );
  assert.deepEqual(worker.told(), ["text", "done"]);
  assert.deepEqual(worker.of("installed"), []);

  worker.downloads[0].finish();
  await settled();
  assert.deepEqual(worker.of("installed"), [{ type: "installed", name: "uz.gz" }]);
  assert.equal(await worker.kept.get("/dictation-models/uz").text(), "a model");
});

test("a language removed as it downloads isn't kept, and picked again it downloads anew", async () => {
  const worker = load();
  const install = { type: "install", file: pack("uz") };
  await worker.send(install, { type: "remove", names: ["uz"] }, install);
  assert.equal(worker.downloads.length, 2);
  worker.downloads[0].finish();
  await settled();
  assert.equal(worker.kept.size, 0);
  assert.deepEqual([...worker.of("installed"), ...worker.of("install_failed")], []);

  worker.downloads[1].finish();
  await settled();
  assert.deepEqual(worker.of("installed"), [{ type: "installed", name: "uz.gz" }]);
  assert.ok(worker.kept.has("/dictation-models/uz"));
});

test("a recognizer that didn't load is asked for again by the next dictation", async () => {
  let tries = 0;
  const worker = load({
    init: async () => {
      tries += 1;
      if (tries < 3) throw new Error("offline");
    },
  });
  worker.kept.set("/dictation-models/en", new Response("model"));
  worker.kept.set("/dictation-models/vad", new Response("model"));
  await settled();
  await worker.send(START);
  assert.deepEqual(worker.told(), ["failed"]);
  await worker.send(START);
  assert.deepEqual(worker.of("started").length, 1);
});
