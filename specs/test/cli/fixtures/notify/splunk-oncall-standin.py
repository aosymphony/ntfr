#!/usr/bin/env python3
"""A stand-in for Splunk On-Call (VictorOps) on a free loopback port: the REST
endpoint integration that takes an alert, and the public API's incident list.

    splunk-oncall-standin.py PORTFILE STATEFILE

POST /integrations/generic/20131114/alert/<api key>/<routing key>
     keeps an incident per entity_id (CRITICAL/WARNING opens, RECOVERY ends it)
GET  /api-public/v1/incidents   with X-VO-Api-Id and X-VO-Api-Key: the incidents
POST /person?phase=ACKED&by=alice&message=...   what a person does in the tool
     (the stand-in's own address, not the product's)
Standard library only.
"""
import http.server
import json
import sys
import urllib.parse

portfile, statefile = sys.argv[1:3]
incidents = []


class H(http.server.BaseHTTPRequestHandler):
    def end_headers(self):
        # HTTP/1.0 without it: the caller may use the connection again before it sees the close
        self.send_header("Connection", "close")
        super().end_headers()

    def answer(self, code, body):
        b = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)
        with open(statefile, "w") as f:
            json.dump(incidents, f)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        u = urllib.parse.urlparse(self.path)
        if u.path == "/person":
            q = dict(urllib.parse.parse_qsl(u.query))
            for i in incidents:
                i["currentPhase"] = q["phase"]
                i["transitions"].append({"name": q["phase"], "at": "2026-01-01T00:00:00Z", "by": q.get("by", "SYSTEM"), "message": q.get("message", "")})
            return self.answer(200, {})
        a = json.loads(body)
        if not u.path.startswith("/integrations/generic/20131114/alert/"):
            return self.answer(404, {"result": "failure"})
        if a["message_type"] != "RECOVERY" and not any(i["entityId"] == a["entity_id"] and i["currentPhase"] != "RESOLVED" for i in incidents):
            incidents.append({"incidentNumber": str(len(incidents) + 1), "currentPhase": "UNACKED", "entityId": a["entity_id"], "transitions": []})
        self.answer(200, {"result": "success", "entity_id": a["entity_id"]})

    def do_GET(self):
        if self.path != "/api-public/v1/incidents":
            return self.answer(404, {})
        if not (self.headers.get("X-VO-Api-Id") == "vo-id" and self.headers.get("X-VO-Api-Key") == "vo-read"):
            return self.answer(401, {"error": "unauthorized"})
        self.answer(200, {"incidents": incidents})

    def log_message(self, *a):
        pass


s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
with open(portfile, "w") as f:
    f.write(str(s.server_address[1]))
s.serve_forever()
