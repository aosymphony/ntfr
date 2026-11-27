#!/usr/bin/env bash
# LIVE CHECKS OF THE SHARED NOTIFIER against real servers in containers on
# the loopback — free and local: mailpit (SMTP), ntfy, Alertmanager, Gotify,
# a Matrix homeserver (conduit), and a syslog listener (UDP, TCP, and TLS
# through `openssl s_server` with a self-signed CA); ifsv through its CLI on
# a scratch store when `aoex-ifsv` is found. Every container is removed at
# the end, pass or fail. Nothing outside a temp dir is written.
#
#   scripts/notify-live.sh [path/to/aoex-ntfr]   (default: aoex-ntfr on the PATH)
#
# Ports: 127.0.0.1:11025/18025 mailpit · 18080 ntfy · 19093 alertmanager ·
# 18081 gotify · 16167 conduit · the kernel's ports for syslog (each listener writes its own). Exit 0 = all passed.
set -uo pipefail

AOEX_NTFR="${1:-aoex-ntfr}"
T="$(mktemp -d)"
P="ao-ntfr-live"
pass=0
fail=0
ok() { echo "PASS  $*"; pass=$((pass + 1)); }
no() { echo "FAIL  $*"; fail=$((fail + 1)); }
cleanup() {
  for c in mailpit ntfy alertmanager gotify conduit; do podman rm -f -v "$P-$c" >/dev/null 2>&1; done
  for pid in ${SINK_PIDS:-}; do kill "$pid" 2>/dev/null; done
  rm -rf "$T"
}
trap cleanup EXIT
SINK_PIDS=""

wait_http() { for _ in $(seq 1 120); do curl -fsS -o /dev/null "$1" 2>/dev/null && return 0; sleep 0.5; done; return 1; }

podman run -d --name "$P-mailpit" -p 127.0.0.1:11025:1025 -p 127.0.0.1:18025:8025 docker.io/axllent/mailpit:latest >/dev/null
podman run -d --name "$P-ntfy" -p 127.0.0.1:18080:80 docker.io/binwiederhier/ntfy:v2.11.0 serve >/dev/null
# one Alertmanager, no cluster: its gossip mesh wants a private address, which a rootless container
# may not have ("No private IP address found") — it then exits at once
podman run -d --name "$P-alertmanager" -p 127.0.0.1:19093:9093 quay.io/prometheus/alertmanager:v0.27.0 \
  --config.file=/etc/alertmanager/alertmanager.yml --storage.path=/alertmanager --cluster.listen-address= >/dev/null
podman run -d --name "$P-gotify" -p 127.0.0.1:18081:80 -e GOTIFY_DEFAULTUSER_PASS=live-only-pass docker.io/gotify/server:2.5.0 >/dev/null
podman run -d --name "$P-conduit" -p 127.0.0.1:16167:6167 \
  -e CONDUIT_SERVER_NAME=localhost -e CONDUIT_DATABASE_BACKEND=rocksdb -e CONDUIT_DATABASE_PATH=/var/lib/matrix-conduit/ \
  -e CONDUIT_ALLOW_REGISTRATION=true -e CONDUIT_ADDRESS=0.0.0.0 -e CONDUIT_PORT=6167 -e CONDUIT_CONFIG='' \
  docker.io/matrixconduit/matrix-conduit:v0.9.0 >/dev/null

wait_http http://127.0.0.1:18025/api/v1/info || no "mailpit did not come up"
wait_http http://127.0.0.1:18080/v1/health || no "ntfy did not come up"
wait_http http://127.0.0.1:19093/-/ready || no "alertmanager did not come up"
wait_http http://127.0.0.1:18081/health || no "gotify did not come up"
wait_http http://127.0.0.1:16167/_matrix/client/versions || no "conduit did not come up"

# gotify: an application and its token
GOTIFY_TOKEN=$(curl -fsS -u admin:live-only-pass -H 'Content-Type: application/json' -d '{"name":"ao"}' http://127.0.0.1:18081/application | python3 -c 'import json,sys; print(json.load(sys.stdin)["token"])')
# matrix: a bot account and a room #ops:localhost
MX_TOKEN=$(curl -fsS -H 'Content-Type: application/json' -d '{"username":"aobot","password":"live-only-pass","auth":{"type":"m.login.dummy"}}' http://127.0.0.1:16167/_matrix/client/v3/register | python3 -c 'import json,sys; print(json.load(sys.stdin)["access_token"])')
MX_ROOM=$(curl -fsS -H "Authorization: Bearer $MX_TOKEN" -H 'Content-Type: application/json' -d '{"room_alias_name":"ops"}' http://127.0.0.1:16167/_matrix/client/v3/createRoom | python3 -c 'import json,sys; print(json.load(sys.stdin)["room_id"])')
export GOTIFY_TOKEN MX_TOKEN

# syslog: UDP, TCP and TLS listeners (TLS with a private CA), each on the kernel's port, which it
# writes into <log>.port once it listens — never a port chosen here and let go
port_of() { for _ in $(seq 100); do [ -s "$1.port" ] && { cat "$1.port"; return 0; }; sleep 0.05; done; echo "no port in $1.port" >&2; return 1; }
python3 - "$T/udp.log" <<'PY' &
import os, socket, sys
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("127.0.0.1", 0))
open(sys.argv[1] + ".port.tmp", "w").write(str(s.getsockname()[1])); os.rename(sys.argv[1] + ".port.tmp", sys.argv[1] + ".port")
while True:
    d, _ = s.recvfrom(65535); open(sys.argv[1], "ab").write(d + b"\n")
PY
SINK_PIDS="$SINK_PIDS $!"
python3 - "$T/tcp.log" <<'PY' &
import os, socket, sys
l = socket.socket(); l.bind(("127.0.0.1", 0)); l.listen(5)
open(sys.argv[1] + ".port.tmp", "w").write(str(l.getsockname()[1])); os.rename(sys.argv[1] + ".port.tmp", sys.argv[1] + ".port")
while True:
    c, _ = l.accept(); b = b""
    while True:
        x = c.recv(65535)
        if not x: break
        b += x
    open(sys.argv[1], "ab").write(b + b"\n"); c.close()
PY
SINK_PIDS="$SINK_PIDS $!"
# a private CA and the collector's certificate it signs (a self-signed
# certificate is a CA, which webpki refuses as a server's own)
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=AO live CA" -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign -keyout "$T/ca-key.pem" -out "$T/ca.pem" >/dev/null 2>&1
openssl req -newkey rsa:2048 -nodes -subj /CN=localhost -keyout "$T/key.pem" -out "$T/srv.csr" >/dev/null 2>&1
printf 'subjectAltName=DNS:localhost,IP:127.0.0.1\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' > "$T/srv.ext"
openssl x509 -req -in "$T/srv.csr" -CA "$T/ca.pem" -CAkey "$T/ca-key.pem" -CAcreateserial -days 1 -extfile "$T/srv.ext" -out "$T/cert.pem" >/dev/null 2>&1
python3 - "$T/cert.pem" "$T/key.pem" "$T/tls.log" <<'PY' &
import os, socket, ssl, sys
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); ctx.load_cert_chain(sys.argv[1], sys.argv[2])
l = socket.create_server(("::", 0), family=socket.AF_INET6, dualstack_ipv6=True); l.listen(5)
open(sys.argv[3] + ".port.tmp", "w").write(str(l.getsockname()[1])); os.rename(sys.argv[3] + ".port.tmp", sys.argv[3] + ".port")
while True:
    c, _ = l.accept()
    try:
        t = ctx.wrap_socket(c, server_side=True); b = b""
        while True:
            x = t.recv(65535)
            if not x: break
            b += x
        open(sys.argv[3], "ab").write(b + b"\n")
    except Exception as e:
        open(sys.argv[3], "ab").write(("ERR %s\n" % e).encode())
PY
SINK_PIDS="$SINK_PIDS $!"
UDP=$(port_of "$T/udp.log"); TCP=$(port_of "$T/tcp.log"); TLS=$(port_of "$T/tls.log")

IFSV_BIN="$(command -v aoex-ifsv || true)"
IFSV_CHANNEL=""
if [ -n "$IFSV_BIN" ]; then
  IFSV_CHANNEL=$(printf '\n[channel.icsv]\nkind = "ifsv"\nvia = "cli"\nbin = "%s"\nstore = "%s/ifsv.redb"\nservice = "batch"\n' "$IFSV_BIN" "$T")
fi

# a scratch estate: no real $AO_HOME or $AO_DATA is read or written
export AO_HOME="$T/home" AO_DATA="$T/data"
mkdir -p "$T/config/ntfr" "$AO_HOME" "$AO_DATA"
export AO_NOTIFY_CONFIG="$T/config/ntfr/notify.toml" AO_NOTIFY_STATE="$T/state.json"
cat > "$AO_NOTIFY_CONFIG" <<EOF
[channel.mail]
kind = "smtp"
host = "127.0.0.1"
port = 11025
tls = "none"
from = "AO <ao@live.test>"
to = ["ops@live.test"]

[channel.push]
kind = "ntfy"
url = "http://127.0.0.1:18080"
topic = "ao-live"

[channel.am]
kind = "alertmanager"
url = "http://127.0.0.1:19093"
labels = { team = "live" }

[channel.gotify]
kind = "gotify"
url = "http://127.0.0.1:18081"
token = "env:GOTIFY_TOKEN"

[channel.matrix]
kind = "matrix"
homeserver = "http://127.0.0.1:16167"
room = "#ops:localhost"
access_token = "env:MX_TOKEN"

[channel.syslog-udp]
kind = "syslog"
address = "127.0.0.1:$UDP"

[channel.syslog-tcp]
kind = "syslog"
address = "127.0.0.1:$TCP"
transport = "tcp"
format = "cef"

[channel.syslog-tls]
kind = "syslog"
address = "localhost:$TLS"
transport = "tls"
ca_file = "$T/ca.pem"
$IFSV_CHANNEL
EOF

ALL="--channel mail --channel push --channel am --channel gotify --channel matrix --channel syslog-udp --channel syslog-tcp --channel syslog-tls"
[ -n "$IFSV_CHANNEL" ] && ALL="$ALL --channel icsv"
# shellcheck disable=SC2086
"$AOEX_NTFR" send --event wfen.run.failed --severity error --title 'live run r9 failed' --text 'step load exited 3' --field run=r9 --field card=nightly $ALL > "$T/send.out" 2>&1
cat "$T/send.out"
sleep 2

curl -fsS "http://127.0.0.1:18025/api/v1/search?query=subject:%22live%20run%20r9%20failed%22" | grep -q '\[AO\] \[error\] live run r9 failed' && ok "smtp → mailpit" || no "smtp → mailpit"
curl -fsS "http://127.0.0.1:18080/ao-live/json?poll=1" | grep -q '\[ERROR\] live run r9 failed' && ok "ntfy" || no "ntfy"
curl -fsS "http://127.0.0.1:19093/api/v2/alerts?filter=team%3D%22live%22" | grep -q '"alertname":"wfen.run"' && ok "alertmanager firing" || no "alertmanager firing"
curl -fsS -u admin:live-only-pass "http://127.0.0.1:18081/message" | grep -q 'live run r9 failed' && ok "gotify" || no "gotify"
curl -fsS -H "Authorization: Bearer $MX_TOKEN" "http://127.0.0.1:16167/_matrix/client/v3/rooms/$(python3 -c 'import sys,urllib.parse; print(urllib.parse.quote(sys.argv[1]))' "$MX_ROOM")/messages?dir=b&limit=5" | grep -q 'live run r9 failed' && ok "matrix (alias resolved)" || no "matrix"
grep -q 'wfen.run.failed \[ao@32473 event="wfen.run.failed"' "$T/udp.log" 2>/dev/null && ok "syslog udp rfc5424" || no "syslog udp"
grep -q 'CEF:0|AO|wfen|' "$T/tcp.log" 2>/dev/null && ok "syslog tcp cef" || no "syslog tcp"
grep -q '\[ERROR\] live run r9 failed' "$T/tls.log" 2>/dev/null && ok "syslog tls (private CA)" || no "syslog tls"
if [ -n "$IFSV_CHANNEL" ]; then
  grep -qE '^icsv +ifsv +ok +opened INC-' "$T/send.out" && ok "ifsv incident opened" || no "ifsv incident opened"
fi

# the resolution: Alertmanager ends the alert, ifsv resolves the incident
# shellcheck disable=SC2086
"$AOEX_NTFR" send --event wfen.run.recovered --severity info --title 'live run r9 recovered' --field run=r9 --channel am $([ -n "$IFSV_CHANNEL" ] && echo --channel icsv) > "$T/resolve.out" 2>&1
cat "$T/resolve.out"
sleep 2
if curl -fsS "http://127.0.0.1:19093/api/v2/alerts?filter=team%3D%22live%22&active=true" | grep -q '"alertname":"wfen.run"'; then no "alertmanager resolved"; else ok "alertmanager resolved"; fi
if [ -n "$IFSV_CHANNEL" ]; then
  grep -qE '^icsv +ifsv +ok +resolved INC-' "$T/resolve.out" && ok "ifsv incident resolved" || no "ifsv incident resolved"
fi

echo "notify-live: $pass passed, $fail failed"
[ "$fail" = 0 ]
