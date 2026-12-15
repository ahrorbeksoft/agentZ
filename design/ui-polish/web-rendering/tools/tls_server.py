#!/usr/bin/env python3
"""Serves a folder over TLS on 127.0.0.1:443, so the harness's Chrome can load the web app at
https://agent.1lc.uz (the only Origin the server's browser WebSocket lets in). The certificate
is self-signed; Chrome runs with --ignore-certificate-errors."""
import http.server
import ssl
import sys

folder, cert, key = sys.argv[1], sys.argv[2], sys.argv[3]

class SpaHandler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=folder, **kwargs)

    # The app is a single page with its own routes (/pair, /settings, /<machine>/<thread>):
    # anything that isn't a file is the page.
    def send_head(self):
        path = self.translate_path(self.path)
        if not os.path.exists(path.split("?")[0]) and "." not in os.path.basename(self.path.split("?")[0]):
            self.path = "/index.html"
        return super().send_head()


import os

handler = SpaHandler
server = http.server.ThreadingHTTPServer(("127.0.0.1", 443), handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(cert, key)
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
