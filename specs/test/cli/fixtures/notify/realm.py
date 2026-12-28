#!/usr/bin/env python3
"""A local stand-in of the accounts' REALM for the notifier scenarios — never
a real one: it hands out a token and answers the search for one user by name,
from USERS.json ({"anna": "anna@example.org", "carl": null}; null = an account
without an address). It writes DIR/identity.yaml (AO_IDENTITY_FILE points at
it) and serves until killed. While DIR/away exists it answers 503.

    realm.py DIR USERS.json
"""
import http.server
import json
import os
import sys
import urllib.parse

base, users = sys.argv[1], json.load(open(sys.argv[2]))
os.makedirs(base, exist_ok=True)


class Realm(http.server.BaseHTTPRequestHandler):
    def end_headers(self):
        # HTTP/1.0 without it: the caller may use the connection again before it sees the close
        self.send_header("Connection", "close")
        super().end_headers()

    def answer(self, code: int, doc) -> None:
        body = json.dumps(doc).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self) -> None:
        self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.answer(200, {"access_token": "stand-in", "token_type": "Bearer", "expires_in": 60})

    def do_GET(self) -> None:
        if os.path.exists(os.path.join(base, "away")):
            return self.answer(503, {"error": "away"})
        u = urllib.parse.urlsplit(self.path)
        if u.path.startswith("/admin/") and u.path.endswith("/users"):
            name = urllib.parse.parse_qs(u.query).get("username", [""])[0].lower()
            rows = [{"id": name, "username": name, "enabled": True, **({"email": users[name]} if users[name] else {})}] if name in users else []
            return self.answer(200, rows)
        self.answer(404, {"error": "not here"})

    def log_message(self, *a) -> None:  # quiet
        pass


srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Realm)
secret = os.path.join(base, "kc.secret")
with open(os.open(secret, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
    f.write("stand-in\n")
tmp = os.path.join(base, "identity.yaml.tmp")
with open(tmp, "w") as f:
    f.write(f"""providers:
  - name: kc
    kind: keycloak
    label: Stand-in realm
    base_url: http://127.0.0.1:{srv.server_address[1]}
    realm: ao
    client_id: ao-fleet
    client_secret_file: {secret}
    group_prefix: "kc:"
""")
os.rename(tmp, os.path.join(base, "identity.yaml"))
srv.serve_forever()
