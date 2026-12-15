// The web app's dictation recognizer (crates/speech_worker), in a module worker so recognizing
// never holds up the page. It keeps the tinyasr model files the user picked in the browser's
// Cache Storage, downloaded from tinyasr's repository at the pinned commit, checked against their
// SHA-256 and unzipped; loads them into the recognizer for a dictation; and passes the app's
// audio to it, posting back what it tells (crates/app/src/dictation/web.rs).
import init, * as speech from "./__SPEECH_JS__";

const MODELS = "agentz-dictation-models";
const ready = init({ module_or_path: new URL("./__SPEECH_WASM__", import.meta.url) });

function modelKey(name) {
  return `/dictation-models/${name}`;
}

async function cachedNames() {
  const cache = await caches.open(MODELS);
  const keys = await cache.keys();
  return keys.map((request) => new URL(request.url).pathname.replace("/dictation-models/", ""));
}

async function cachedBytes(name) {
  const cache = await caches.open(MODELS);
  const response = await cache.match(modelKey(name));
  if (!response) {
    throw new Error(`${name} isn't downloaded`);
  }
  return new Uint8Array(await response.arrayBuffer());
}

function hex(buffer) {
  return Array.from(new Uint8Array(buffer), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

// Downloads one gzipped model file, checks it and keeps it unzipped, reporting its progress.
async function install(file) {
  const response = await fetch(file.url);
  if (!response.ok) {
    throw new Error(`the server answered ${response.status}`);
  }
  const reader = response.body.getReader();
  const chunks = [];
  let done = 0;
  let reported = -1;
  for (;;) {
    const { value, done: ended } = await reader.read();
    if (ended) {
      break;
    }
    chunks.push(value);
    done += value.length;
    const percent = Math.floor((done * 100) / Math.max(file.size, done));
    if (percent !== reported) {
      reported = percent;
      postMessage({ type: "progress", name: file.name, done, total: Math.max(file.size, done) });
    }
  }
  const gzip = new Blob(chunks);
  const digest = hex(await crypto.subtle.digest("SHA-256", await gzip.arrayBuffer()));
  if (digest !== file.sha256.toLowerCase()) {
    throw new Error("the download doesn't match its checksum");
  }
  const unzipped = await new Response(
    gzip.stream().pipeThrough(new DecompressionStream("gzip")),
  ).arrayBuffer();
  const cache = await caches.open(MODELS);
  await cache.put(
    modelKey(file.installed),
    new Response(unzipped, { headers: { "Content-Type": "application/octet-stream" } }),
  );
}

// Loads what a dictation needs that the recognizer doesn't have yet.
async function load(files) {
  await ready;
  const loaded = new Set(speech.loadedPacks());
  const missing = files.packs.filter((pack) => !loaded.has(pack.id));
  if (missing.length > 0) {
    const vad = await cachedBytes(files.vad);
    let paragraphs;
    try {
      paragraphs = await cachedBytes(files.paragraphs);
    } catch {
      paragraphs = undefined;
    }
    for (const pack of missing) {
      speech.loadPack(pack.id, await cachedBytes(pack.file), vad, paragraphs);
    }
  }
  if (files.lid) {
    try {
      speech.loadLid(await cachedBytes(files.lid));
    } catch (error) {
      console.warn("tinylid didn't load", error);
    }
  }
}

function tell(told) {
  postMessage({ type: "told", told });
}

// The worker's messages run one at a time, in order, so a push never overtakes its start.
let queue = Promise.resolve();

onmessage = (event) => {
  const message = event.data;
  queue = queue.then(() => handle(message)).catch((error) => {
    postMessage({ type: "error", request: message.type, message: String(error?.message ?? error) });
  });
};

async function handle(message) {
  if (message.type === "push" || message.type === "stop" || message.type === "cancel") {
    await ready;
  }
  switch (message.type) {
    case "files":
      postMessage({ type: "files", names: await cachedNames() });
      break;
    case "install":
      try {
        await install(message.file);
        postMessage({ type: "installed", name: message.file.name });
      } catch (error) {
        postMessage({ type: "install_failed", name: message.file.name, message: String(error?.message ?? error) });
      }
      break;
    case "remove": {
      const cache = await caches.open(MODELS);
      for (const name of message.names) {
        await cache.delete(modelKey(name));
      }
      break;
    }
    case "start":
      try {
        await load(message.files);
        speech.start(JSON.stringify(message.start));
        postMessage({ type: "started" });
      } catch (error) {
        tell({ kind: "failed", message: String(error?.message ?? error) });
      }
      break;
    case "push":
      for (const told of JSON.parse(speech.push(message.samples))) {
        tell(told);
      }
      break;
    case "stop":
      tell(JSON.parse(speech.stop()));
      break;
    case "cancel":
      speech.cancel();
      break;
  }
}
