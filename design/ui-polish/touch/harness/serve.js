// Static server for target/web with SPA fallback, reading files per request.
const http = require("http");
const fs = require("fs");
const path = require("path");
const ROOT = "/home/ubuntu/work/agentz-cd90a82f/target/web";
const PORT = 8102;
const types = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".gz": "application/octet-stream",
  ".svg": "image/svg+xml",
  ".webmanifest": "application/manifest+json",
  ".png": "image/png",
  ".woff2": "font/woff2",
  ".json": "application/json",
  ".css": "text/css",
};
http.createServer((req, res) => {
  let pathname = decodeURIComponent(new URL(req.url, "http://x").pathname);
  let file = path.join(ROOT, pathname);
  if (!file.startsWith(ROOT)) { res.writeHead(403); res.end(); return; }
  const send = (f) => {
    fs.readFile(f, (err, data) => {
      if (err) { res.writeHead(404); res.end("not found"); return; }
      const ext = path.extname(f);
      const headers = { "Content-Type": types[ext] || "application/octet-stream" };
      if (/index\.html$|sw\.js$|manifest/.test(f) || f === path.join(ROOT, "index.html")) {
        headers["Cache-Control"] = "no-cache";
      }
      res.writeHead(200, headers);
      res.end(data);
    });
  };
  fs.stat(file, (err, st) => {
    if (!err && st.isFile()) return send(file);
    // SPA fallback
    send(path.join(ROOT, "index.html"));
  });
}).listen(PORT, "127.0.0.1", () => console.log("serving on " + PORT));
