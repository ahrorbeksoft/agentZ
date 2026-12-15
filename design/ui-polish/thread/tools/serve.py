#!/usr/bin/env python3
"""Serves target/web two ways for the capture rig:
- plain HTTP on 127.0.0.1:8104 (the rig's convention port; a page there cannot pair,
  since the server only lets WebSockets from https://agent.1lc.uz in)
- TLS on 127.0.0.1:443 with a self-signed cert for agent.1lc.uz, so with chrome's
  --host-resolver-rules mapping that name to loopback the page's origin is exactly
  https://agent.1lc.uz, the only Origin the server's /connect lets in
  (crates/agentz_server/src/network/websocket.rs).

Run with sudo (443 is privileged): sudo python3 serve.py
"""

import http.server
import os
import ssl
import threading

WEB = os.environ.get("RIG_WEB", "/home/ubuntu/work/agentz-55d97ad1/target/web")
os.chdir(WEB)


class Handler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {
        **http.server.SimpleHTTPRequestHandler.extensions_map,
        ".js": "text/javascript",
        ".wasm": "application/wasm",
        ".gz": "application/octet-stream",
        ".webmanifest": "application/manifest+json",
    }

    def log_message(self, *args):
        pass

    def send_head(self):
        # Every route is the one page's (the wasm app routes /pair, /<machine>/<thread>
        # itself), apart from the files it loads.
        path = self.translate_path(self.path)
        if not os.path.isfile(path):
            self.path = "/index.html"
        return super().send_head()

    def end_headers(self):
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()


httpd_plain = http.server.ThreadingHTTPServer(("127.0.0.1", 8104), Handler)
httpd_tls = http.server.ThreadingHTTPServer(("127.0.0.1", 443), Handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain("/tmp/az-rig-104/cert.pem", "/tmp/az-rig-104/key.pem")
httpd_tls.socket = context.wrap_socket(httpd_tls.socket, server_side=True)
threading.Thread(target=httpd_plain.serve_forever, daemon=True).start()
print("serving 127.0.0.1:8104 (http) and 127.0.0.1:443 (https)", flush=True)
httpd_tls.serve_forever()
