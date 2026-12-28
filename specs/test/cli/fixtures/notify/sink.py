#!/usr/bin/env python3
"""A local SINK for the notifier scenarios: an SMTP server or an HTTP
receiver on a free loopback port. It writes the port it bound to PORTFILE and
every message (SMTP DATA, HTTP POST body) as a numbered file to OUTDIR, then
serves until killed. Standard library only.

    sink.py smtp PORTFILE OUTDIR
    sink.py http PORTFILE OUTDIR

The HTTP sink also stands in for the READ-BACK endpoints of the on-call
tools (`aoex ntfr sync acknowledgements`): a GET of a PagerDuty incident
list, an Opsgenie alert, an Alertmanager alert list or silence is answered
with the alert ACKNOWLEDGED (by "Alice" / "bob"), in each API's documented
shape; every GET is kept like a POST.
"""
import http.server
import os
import socketserver
import sys

kind, portfile, outdir = sys.argv[1:4]
os.makedirs(outdir, exist_ok=True)
count = [0]


def keep(data: bytes, ext: str) -> None:
    count[0] += 1
    with open(os.path.join(outdir, f"{count[0]:03d}.{ext}"), "wb") as f:
        f.write(data)


class Smtp(socketserver.StreamRequestHandler):
    def say(self, line: str) -> None:
        self.wfile.write((line + "\r\n").encode())

    def handle(self) -> None:
        self.say("220 sink ESMTP")
        envelope = []
        while True:
            line = self.rfile.readline()
            if not line:
                return
            cmd = line.decode(errors="replace").strip()
            up = cmd.upper()
            if up.startswith("EHLO") or up.startswith("HELO"):
                self.wfile.write(b"250-sink\r\n250 8BITMIME\r\n")
            elif up.startswith("MAIL FROM") or up.startswith("RCPT TO"):
                envelope.append(cmd)
                self.say("250 ok")
            elif up == "DATA":
                self.say("354 go ahead")
                body = b""
                while True:
                    l = self.rfile.readline()
                    if l in (b".\r\n", b".\n", b""):
                        break
                    body += l
                keep(("\r\n".join(envelope) + "\r\n\r\n").encode() + body, "eml")
                envelope = []
                self.say("250 2.0.0 queued as sink-%d" % count[0])
            elif up == "QUIT":
                self.say("221 bye")
                return
            else:
                self.say("250 ok")


class Http(http.server.BaseHTTPRequestHandler):
    def end_headers(self):
        # HTTP/1.0 without it: the caller may use the connection again before it sees the close
        self.send_header("Connection", "close")
        super().end_headers()

    def do_POST(self) -> None:
        n = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(n)
        auth = self.headers.get("Authorization", "")
        keep((f"path: {self.path}\nauthorization: {auth}\n\n").encode() + body, "json")
        self.send_response(200)
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"ok")

    def do_GET(self) -> None:
        auth = self.headers.get("Authorization", "")
        keep((f"GET path: {self.path}\nauthorization: {auth}\n\n").encode(), "get")
        from urllib.parse import unquote, urlparse, parse_qs
        u = urlparse(self.path)
        q = parse_qs(u.query)
        if u.path.endswith("/incidents"):
            # PagerDuty REST API v2, List incidents
            body = {"incidents": [{"id": "PQ1", "status": "acknowledged", "incident_key": q.get("incident_key", [""])[0],
                                   "acknowledgements": [{"at": "2026-12-15T10:05:00Z", "acknowledger": {"summary": "Alice", "type": "user_reference"}}]}]}
        elif "/v2/alerts/" in u.path:
            # Opsgenie Alert API, Get alert (by alias)
            body = {"data": {"id": "og-1", "status": "open", "acknowledged": True, "report": {"acknowledgedBy": "Alice"}}}
        elif u.path.endswith("/api/v2/alerts"):
            # Alertmanager API v2, GET /alerts?filter=dedup_key="…"
            f = unquote(q.get("filter", [""])[0])
            key = f.split("=", 1)[1].strip('"') if "=" in f else ""
            body = [{"labels": {"dedup_key": key}, "fingerprint": "fp1", "status": {"state": "suppressed", "silencedBy": ["s-1"], "inhibitedBy": []}}]
        elif "/api/v2/silence/" in u.path:
            body = {"id": "s-1", "createdBy": "bob", "comment": "on it"}
        else:
            self.send_response(404)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        import json
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *a) -> None:  # quiet
        pass


socketserver.TCPServer.allow_reuse_address = True
handler = Smtp if kind == "smtp" else Http
with socketserver.ThreadingTCPServer(("127.0.0.1", 0), handler) as srv:
    tmp = portfile + ".tmp"
    with open(tmp, "w") as f:
        f.write(str(srv.server_address[1]))
    os.rename(tmp, portfile)
    srv.serve_forever()
