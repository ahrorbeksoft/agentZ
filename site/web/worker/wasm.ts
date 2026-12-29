// The web app's WebAssembly modules (`/wasm/<name>.<hash>.wasm`), served compressed. The
// app's module is over the 25 MiB Cloudflare takes for a static file, so `tooling/build-web.sh`
// stores each module brotli'd (`.wasm.br`) and gzipped (`.wasm.gz`), and this sends the one the
// browser takes as it is, labelled with its encoding: the browser unpacks it natively, as it
// downloads, and `WebAssembly.instantiateStreaming` compiles it meanwhile. Brotli at its
// highest level is a third smaller than gzip, and smaller than what Cloudflare compresses on
// the fly.

const IMMUTABLE = "public, max-age=31536000, immutable";

interface AssetFetcher {
  fetch(request: Request): Promise<Response>;
}

function accepts(acceptEncoding: string, encoding: string): boolean {
  return acceptEncoding
    .split(",")
    .map((part) => part.trim().split(";"))
    .some(
      ([name, ...parameters]) =>
        name.trim().toLowerCase() === encoding &&
        !parameters.some((parameter) => /^\s*q\s*=\s*0(\.0*)?\s*$/.test(parameter)),
    );
}

/**
 * Whether the assets have the file asked for. For a path they don't have they answer the page
 * (`not_found_handling` in wrangler.jsonc), with 200.
 */
function found(stored: Response): stored is Response & { body: ReadableStream } {
  const isPage = (stored.headers.get("content-type") ?? "").startsWith("text/html");
  return stored.ok && stored.body !== null && !isPage;
}

export async function serveWasm(request: Request, assets: AssetFetcher): Promise<Response> {
  const url = new URL(request.url);
  if (!url.pathname.endsWith(".wasm") || (request.method !== "GET" && request.method !== "HEAD")) {
    return assets.fetch(request);
  }
  const acceptEncoding = request.headers.get("accept-encoding") ?? "";
  for (const [encoding, suffix] of [
    ["br", ".br"],
    ["gzip", ".gz"],
  ]) {
    if (!accepts(acceptEncoding, encoding)) continue;
    const stored = await assets.fetch(new Request(new URL(url.pathname + suffix, url)));
    if (!found(stored)) continue;
    return new Response(request.method === "HEAD" ? null : stored.body, {
      headers: {
        "Content-Type": "application/wasm",
        "Content-Encoding": encoding,
        "Cache-Control": IMMUTABLE,
        Vary: "Accept-Encoding",
      },
      // Sent as stored: the body is already in its encoding.
      encodeBody: "manual",
    } as ResponseInit);
  }
  // A client that takes neither gets the module unpacked here.
  const stored = await assets.fetch(new Request(new URL(url.pathname + ".gz", url)));
  if (!found(stored)) {
    return new Response("Not found.", { status: 404 });
  }
  return new Response(
    request.method === "HEAD" ? null : stored.body.pipeThrough(new DecompressionStream("gzip")),
    { headers: { "Content-Type": "application/wasm", "Cache-Control": IMMUTABLE } },
  );
}
