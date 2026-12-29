import test from "node:test";
import assert from "node:assert/strict";
import { gzipSync, brotliCompressSync, gunzipSync, brotliDecompressSync } from "node:zlib";
import { serveWasm } from "./wasm.ts";

const MODULE = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 2, 3]);

function assets(files) {
  const asked = [];
  return {
    asked,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      asked.push(path);
      const body = files[path];
      if (body) return new Response(body);
      // What Cloudflare answers for a path the assets don't have (`not_found_handling`).
      return new Response("<!doctype html>", {
        headers: { "Content-Type": "text/html; charset=utf-8" },
      });
    },
  };
}

const stored = {
  "/wasm/agentz_bg.abc.wasm.br": brotliCompressSync(MODULE),
  "/wasm/agentz_bg.abc.wasm.gz": gzipSync(MODULE),
};

function get(acceptEncoding) {
  return new Request("https://agent.example/wasm/agentz_bg.abc.wasm", {
    headers: acceptEncoding === null ? {} : { "accept-encoding": acceptEncoding },
  });
}

test("a browser that takes brotli gets the brotli module as stored", async () => {
  const response = await serveWasm(get("gzip, deflate, br, zstd"), assets(stored));
  assert.equal(response.status, 200);
  assert.equal(response.headers.get("content-type"), "application/wasm");
  assert.equal(response.headers.get("content-encoding"), "br");
  assert.match(response.headers.get("cache-control"), /immutable/);
  const body = new Uint8Array(await response.arrayBuffer());
  assert.deepEqual(new Uint8Array(brotliDecompressSync(body)), MODULE);
});

test("gzip is sent where brotli isn't taken", async () => {
  const response = await serveWasm(get("gzip, br;q=0"), assets(stored));
  assert.equal(response.headers.get("content-encoding"), "gzip");
  const body = new Uint8Array(await response.arrayBuffer());
  assert.deepEqual(new Uint8Array(gunzipSync(body)), MODULE);
});

test("a client that takes neither gets the module unpacked", async () => {
  const response = await serveWasm(get(null), assets(stored));
  assert.equal(response.headers.get("content-encoding"), null);
  assert.deepEqual(new Uint8Array(await response.arrayBuffer()), MODULE);
});

test("a missing brotli file falls back to gzip, and a missing module is a 404", async () => {
  const onlyGzip = assets({ "/wasm/agentz_bg.abc.wasm.gz": stored["/wasm/agentz_bg.abc.wasm.gz"] });
  const response = await serveWasm(get("br, gzip"), onlyGzip);
  assert.equal(response.headers.get("content-encoding"), "gzip");
  assert.deepEqual(onlyGzip.asked, ["/wasm/agentz_bg.abc.wasm.br", "/wasm/agentz_bg.abc.wasm.gz"]);

  const missing = await serveWasm(get("br, gzip"), assets({}));
  assert.equal(missing.status, 404);
  assert.equal((await serveWasm(get(null), assets({}))).status, 404);
});

test("other files under /wasm/ are served as they are", async () => {
  const files = assets(stored);
  const response = await serveWasm(
    new Request("https://agent.example/wasm/agentz_bg.abc.wasm.gz"),
    files,
  );
  assert.equal(response.status, 200);
  assert.deepEqual(files.asked, ["/wasm/agentz_bg.abc.wasm.gz"]);
});
