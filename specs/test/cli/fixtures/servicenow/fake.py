#!/usr/bin/env python3
"""A FAKE SERVICENOW INSTANCE for the notifier scenarios (no instance is
reachable from the lab): the Table API on `incident` and `em_alert` and the
Event Management inbound API, answering with the documented response shapes.
It writes the port it bound to PORTFILE and every request as a numbered file
(`<METHOD> <path>` on the first line, the body after a blank line) to OUTDIR,
then serves until killed. It refuses a request without HTTP Basic auth (401,
ServiceNow's error body). Standard library only.

    fake.py PORTFILE OUTDIR

The incident it opens is INC0010042; read back it stands In Progress,
assigned to Beth Anglin — what `sync tickets` turns into an acknowledgement.
"""
import http.server
import json
import os
import sys

portfile, outdir = sys.argv[1:3]
os.makedirs(outdir, exist_ok=True)
count = [0]
SYS_ID = "9d385017c611228701d22104cc95c371"


def dv(v, d=None):
    return {"value": v, "display_value": v if d is None else d}


class H(http.server.BaseHTTPRequestHandler):
    def end_headers(self):
        # HTTP/1.0 without it: the caller may use the connection again before it sees the close
        self.send_header("Connection", "close")
        super().end_headers()

    def log_message(self, *a):
        pass

    def answer(self, code, doc):
        b = json.dumps(doc).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def handle_any(self, method):
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n) if n else b""
        count[0] += 1
        with open(os.path.join(outdir, f"{count[0]:03d}.req"), "wb") as f:
            f.write(f"{method} {self.path}\n\n".encode() + body)
        if not (self.headers.get("Authorization") or "").startswith("Basic "):
            return self.answer(401, {"error": {"message": "User Not Authenticated", "detail": "Required to provide Auth information"}, "status": "failure"})
        p = self.path
        if method == "POST" and p == "/api/global/em/jsonv2":
            return self.answer(200, {"result": {"Default Bulk Endpoint": "1 events were inserted"}})
        if method == "GET" and p.startswith("/api/now/table/incident?"):
            return self.answer(200, {"result": []})
        if method == "POST" and p == "/api/now/table/incident":
            return self.answer(201, {"result": {"sys_id": SYS_ID, "number": "INC0010042", "state": "1", "active": "true"}})
        if p.startswith(f"/api/now/table/incident/{SYS_ID}"):
            if method == "GET":
                return self.answer(200, {"result": {"sys_id": dv(SYS_ID), "number": dv("INC0010042"), "state": dv("2", "In Progress"), "assigned_to": dv("46d44a23a9fe19810012d100cca80666", "Beth Anglin"), "assignment_group": dv("287ebd7da9fe198100f92cc8d1d2154e", "Monitoring")}})
            return self.answer(200, {"result": {"sys_id": SYS_ID, "number": "INC0010042", "state": "6"}})
        if method == "GET" and p.startswith("/api/now/table/em_alert?"):
            return self.answer(200, {"result": [{"sys_id": dv("46d0f8c0db1033004a5a5e2b4b961903"), "number": dv("Alert0010023"), "state": dv("Open"), "acknowledged": dv("true"), "assigned_to": dv(""), "incident": dv(""), "severity": dv("1", "Critical")}]})
        return self.answer(404, {"error": {"message": "No Record found", "detail": "Record doesn't exist or ACL restricts the record retrieval"}, "status": "failure"})

    def do_GET(self):
        self.handle_any("GET")

    def do_POST(self):
        self.handle_any("POST")

    def do_PATCH(self):
        self.handle_any("PATCH")


srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
with open(portfile + ".tmp", "w") as f:
    f.write(str(srv.server_address[1]))
os.rename(portfile + ".tmp", portfile)
srv.serve_forever()
