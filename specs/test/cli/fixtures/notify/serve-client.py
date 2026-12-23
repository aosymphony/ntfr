#!/usr/bin/env python3
"""serve-client.py PORT KEY — asks the notifier's listener (`aoex ntfr serve`)
three things on the loopback: /healthz answers 200, a JSON intake with a wrong
key is 401, the same with the intake's key is 200. Exit 0 when all hold."""
import sys
import urllib.error
import urllib.request

base = f"http://127.0.0.1:{sys.argv[1]}"
key = sys.argv[2]
assert urllib.request.urlopen(base + "/healthz").status == 200


def post(auth: str) -> int:
    body = b'{"title":"nas backup failed","severity":"error"}'
    req = urllib.request.Request(base + "/intake/ext", data=body, headers={"Authorization": f"Bearer {auth}"}, method="POST")
    try:
        return urllib.request.urlopen(req).status
    except urllib.error.HTTPError as e:
        return e.code


assert post("wrong") == 401, "a wrong key was taken"
assert post(key) == 200, "the intake's key was refused"
