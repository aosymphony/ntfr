#!/usr/bin/env python3
"""STAND-INS of two service desks for the notifier's scenarios: Jira Service
Management (REST API v2) and BMC Helix ITSM (the platform REST API), with the
documented answers. It writes the port it bound to PORTFILE and every request
as a line of LOG, remembers the tickets opened, then serves until killed.
A new ticket takes half a second: two notifications at once overlap.

    fake.py PORTFILE LOG
"""
import http.server
import json
import sys
import threading
import time
from urllib.parse import unquote

portfile, log = sys.argv[1:3]
lock = threading.Lock()
jira, bmc = [], []          # the marks of the tickets, in the order they were opened; None = resolved


class H(http.server.BaseHTTPRequestHandler):
    def end_headers(self):
        # HTTP/1.0 without it: the caller may use the connection again before it sees the close
        self.send_header("Connection", "close")
        super().end_headers()

    def log_message(self, *a):
        pass

    def answer(self, code, doc):
        b = doc.encode() if isinstance(doc, str) else json.dumps(doc).encode()
        self.send_response(code)
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def do(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode()
        p = unquote(self.path)
        with lock, open(log, "a") as f:
            f.write(f"{self.command} {p.split('?')[0]} {body}\n")
        doc = json.loads(body) if body.startswith("{") else {}
        post = self.command == "POST"
        if p == "/api/jwt/login":
            return self.answer(200, "jwt")
        if not self.headers.get("Authorization"):
            return self.answer(401, {"errorMessages": ["Client must be authenticated"]})
        status = lambda done: {"name": "Completed" if done else "Open", "statusCategory": {"key": "done" if done else "new"}}
        if p.startswith("/rest/api/2/search?"):
            hit = [i for i, m in enumerate(jira) if m and m in p]
            return self.answer(200, {"issues": [{"key": f"ITSM-{i + 1}", "fields": {"status": status(False)}} for i in hit[:1]]})
        if post and p == "/rest/api/2/issue":
            time.sleep(0.5)
            with lock:
                jira.append(doc["fields"]["labels"][1])
                return self.answer(201, {"key": f"ITSM-{len(jira)}"})
        if p.startswith("/rest/api/2/issue/"):
            n = int(p.split("?")[0].split("/")[5].split("-")[1]) - 1
            if "/transitions" in p:
                if post:
                    jira[n] = None
                    return self.answer(204, "")
                return self.answer(200, {"transitions": [{"id": "7", "name": "Resolve", "to": status(True)}]})
            return self.answer(200, {"key": f"ITSM-{n + 1}", "fields": {"status": status(jira[n] is None), "assignee": {"displayName": "Ada Byron"}}})
        if p.startswith("/api/arsys/v1/entry/HPD:IncidentInterface_Create"):
            bmc.append(doc["values"]["Description"])
            return self.answer(201, {"values": {"Incident Number": f"INC{len(bmc)}"}})
        if p.startswith("/api/arsys/v1/entry/HPD:IncidentInterface"):
            if self.command == "PUT":
                bmc[int(p.rsplit("INC", 1)[1]) - 1] = None
                return self.answer(204, "")
            # by its number, or an open one by the mark in its summary
            q = p.split("q=")[1]
            hit = [i for i, d in enumerate(bmc) if (f'"INC{i + 1}"' in q) or (d and "LIKE" in q and d.rsplit("(", 1)[1] in q)]
            return self.answer(200, {"entries": [{"values": {"Request ID": f"INC{i + 1}|INC{i + 1}", "Incident Number": f"INC{i + 1}", "Status": "Resolved" if bmc[i] is None else "In Progress", "Assignee": "Bea Lee"}} for i in hit[:1]]})
        return self.answer(200, {})

    do_GET = do_POST = do_PUT = do


s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
with open(portfile, "w") as f:
    f.write(str(s.server_address[1]))
s.serve_forever()
