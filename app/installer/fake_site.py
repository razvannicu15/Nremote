"""Stands in for noraz.ro/nremote during the check."""
import http.server, os, sys, urllib.parse

root = sys.argv[1]


class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        f = urllib.parse.parse_qs(urllib.parse.urlparse(self.path).query).get("f", [""])[0]
        p = os.path.join(root, {"version": "version.json", "setup": "setup"}.get(f, "-"))
        ok = self.headers.get("X-Nremote") == os.environ["NREMOTE_ACCESS"] and os.path.exists(p)
        b = open(p, "rb").read() if ok else b""
        self.send_response(200 if ok else 404)
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def log_message(self, *a):
        pass


http.server.ThreadingHTTPServer(("127.0.0.1", 8123), H).serve_forever()
