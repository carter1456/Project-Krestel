#!/usr/bin/env python3
"""Local preview server for the Project Krestel dashboard.
Serves web/ and adds the same restrictive Content-Security-Policy as the page's meta tag.
/api/v1/* returns 404 on purpose so the dashboard falls back to example data."""
import http.server, os, sys

CSP = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)))

class Handler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        # No kresteld here: answer the live-session probe with "no content" so the
        # dashboard falls back to example data without a 404 in the browser console.
        if self.path.split("?")[0].startswith("/api/"):
            self.send_response(204)
            self.end_headers()
            return
        super().do_GET()
    def __init__(self, *a, **kw):
        super().__init__(*a, directory=ROOT, **kw)
    def end_headers(self):
        self.send_header("Content-Security-Policy", CSP)
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8080
    http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
