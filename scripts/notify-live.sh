#!/usr/bin/env bash
# LIVE CHECKS OF THE SHARED NOTIFIER, in two stages.
#
# STAGE containers — against real servers in containers on the loopback,
# free and local: mailpit (SMTP), ntfy, Alertmanager, Gotify, a Matrix
# homeserver (conduit), and a syslog listener (UDP, TCP, and TLS through
# `openssl s_server` with a self-signed CA); icsf through its CLI on a
# scratch store when `aoex-icsf` is found. Every container is removed at
# the end, pass or fail.
#
# STAGE accounts — against the hosted services that have no free local
# server: Slack, Microsoft Teams, PagerDuty, Jira Service Management,
# Twilio, Amazon SNS and ServiceNow. Each needs an account of its vendor;
# the accounts file (--accounts FILE, lines NAME=value, never committed)
# names them, and a destination whose variables are absent is SKIPPED and
# said so. A trigger is sent to every destination the file names, then a
# resolution to those that keep an alert open (PagerDuty, Jira Service
# Management, ServiceNow); the far end's answer is the proof, and the
# record (--record FILE, JSON lines: destination, kind, action, ok, what
# the far end said — never a credential) is what a recorded run keeps.
#
#   AO_LIVE_SLACK_URL                 an incoming webhook
#   AO_LIVE_TEAMS_URL                 a workflow's webhook
#   AO_LIVE_PAGERDUTY_ROUTING_KEY     an Events API v2 integration key
#   AO_LIVE_JSM_API_KEY               a Jira Service Management operations integration key
#   AO_LIVE_TWILIO_ACCOUNT_SID  AO_LIVE_TWILIO_AUTH_TOKEN  AO_LIVE_TWILIO_FROM  AO_LIVE_TWILIO_TO
#   AO_LIVE_SNS_REGION  AO_LIVE_SNS_ACCESS_KEY_ID  AO_LIVE_SNS_SECRET_ACCESS_KEY
#                                     and AO_LIVE_SNS_TOPIC_ARN or AO_LIVE_SNS_PHONE
#   AO_LIVE_SERVICENOW_INSTANCE  AO_LIVE_SERVICENOW_USERNAME  AO_LIVE_SERVICENOW_PASSWORD
#                                     (the closed edition's binary)
#   AO_LIVE_<X>_URL                   another endpoint for PAGERDUTY, JSM, TWILIO, SNS
#                                     (a rehearsal against a local receiver)
#
#   scripts/notify-live.sh [path/to/aoex-ntfr] [--stage containers|accounts|all]
#                          [--accounts FILE] [--record FILE]
#   (default binary: aoex-ntfr on the PATH; default stage: containers, with
#   --accounts: all)
#
# Nothing outside a temp dir is written (but the record). Ports of the
# containers: 127.0.0.1:11025/18025 mailpit · 18080 ntfy · 19093
# alertmanager · 18081 gotify · 16167 conduit · the kernel's ports for
# syslog (each listener writes its own). Exit 0 = all passed (a skipped
# destination is no failure).
set -uo pipefail

AOEX_NTFR="aoex-ntfr"
STAGE=""
ACCOUNTS=""
RECORD=""
while [ $# -gt 0 ]; do
  case "$1" in
    --stage) STAGE="${2:-}"; shift 2 ;;
    --accounts) ACCOUNTS="${2:-}"; shift 2 ;;
    --record) RECORD="${2:-}"; shift 2 ;;
    -*) echo "notify-live: unknown option $1 (--stage containers|accounts|all, --accounts FILE, --record FILE)" >&2; exit 2 ;;
    *) AOEX_NTFR="$1"; shift ;;
  esac
done
[ -n "$STAGE" ] || { [ -n "$ACCOUNTS" ] && STAGE=all || STAGE=containers; }
case "$STAGE" in containers | accounts | all) ;; *) echo "notify-live: --stage $STAGE: containers | accounts | all" >&2; exit 2 ;; esac
if [ "$STAGE" != containers ] && [ -z "$ACCOUNTS" ]; then echo "notify-live: the stage accounts needs --accounts FILE" >&2; exit 2; fi
if [ -n "$ACCOUNTS" ] && [ ! -r "$ACCOUNTS" ]; then echo "notify-live: --accounts $ACCOUNTS: not readable" >&2; exit 2; fi
T="$(mktemp -d)"
P="ao-ntfr-live"
pass=0
fail=0
skip=0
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

if [ "$STAGE" != accounts ]; then
# ── STAGE containers ──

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

ICSF_BIN="$(command -v aoex-icsf || true)"
ICSF_CHANNEL=""
if [ -n "$ICSF_BIN" ]; then
  ICSF_CHANNEL=$(printf '\n[channel.icsm]\nkind = "icsf"\nvia = "cli"\nbin = "%s"\nstore = "%s/icsf.redb"\nservice = "batch"\n' "$ICSF_BIN" "$T")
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
$ICSF_CHANNEL
EOF

ALL="--channel mail --channel push --channel am --channel gotify --channel matrix --channel syslog-udp --channel syslog-tcp --channel syslog-tls"
[ -n "$ICSF_CHANNEL" ] && ALL="$ALL --channel icsm"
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
if [ -n "$ICSF_CHANNEL" ]; then
  grep -qE '^icsm +icsf +ok +opened INC-' "$T/send.out" && ok "icsf incident opened" || no "icsf incident opened"
fi

# the resolution: Alertmanager ends the alert, icsf resolves the incident
# shellcheck disable=SC2086
"$AOEX_NTFR" send --event wfen.run.recovered --severity info --title 'live run r9 recovered' --field run=r9 --channel am $([ -n "$ICSF_CHANNEL" ] && echo --channel icsm) > "$T/resolve.out" 2>&1
cat "$T/resolve.out"
sleep 2
if curl -fsS "http://127.0.0.1:19093/api/v2/alerts?filter=team%3D%22live%22&active=true" | grep -q '"alertname":"wfen.run"'; then no "alertmanager resolved"; else ok "alertmanager resolved"; fi
if [ -n "$ICSF_CHANNEL" ]; then
  grep -qE '^icsm +icsf +ok +resolved INC-' "$T/resolve.out" && ok "icsf incident resolved" || no "icsf incident resolved"
fi

fi

if [ "$STAGE" != containers ]; then
# ── STAGE accounts ──
# the accounts file: NAME=value lines of the AO_LIVE_* names only; nothing of it is echoed
while IFS= read -r line || [ -n "$line" ]; do
  case "$line" in '' | '#'*) continue ;; esac
  name="${line%%=*}"; value="${line#*=}"
  case "$name" in AO_LIVE_[A-Z0-9_]*) ;; *) echo "notify-live: $ACCOUNTS: \`$name\` is no AO_LIVE_ name" >&2; exit 2 ;; esac
  value="${value%\"}"; value="${value#\"}"
  export "$name=$value"
done < "$ACCOUNTS"
have() { for n in "$@"; do [ -n "${!n:-}" ] || return 1; done; }
skipped() { echo "SKIP  $1 — no account in the accounts file ($2)"; skip=$((skip + 1)); }
A="$T/accounts"
mkdir -p "$A/home" "$A/data"
export AO_HOME="$A/home" AO_DATA="$A/data" AO_NOTIFY_CONFIG="$A/notify.toml" AO_NOTIFY_STATE="$A/state.json"
: > "$AO_NOTIFY_CONFIG"
LIVE=""     # every destination of the run
OPEN=""     # those that keep an alert open: they get the resolution too
url_line() { [ -n "${!1:-}" ] && printf 'url = "%s"\n' "${!1}"; return 0; }
if have AO_LIVE_SLACK_URL; then
  printf '[channel.live-slack]\nkind = "slack"\nurl = "env:AO_LIVE_SLACK_URL"\n\n' >> "$AO_NOTIFY_CONFIG"; LIVE="$LIVE live-slack"
else skipped slack AO_LIVE_SLACK_URL; fi
if have AO_LIVE_TEAMS_URL; then
  printf '[channel.live-teams]\nkind = "teams"\nurl = "env:AO_LIVE_TEAMS_URL"\n\n' >> "$AO_NOTIFY_CONFIG"; LIVE="$LIVE live-teams"
else skipped teams AO_LIVE_TEAMS_URL; fi
if have AO_LIVE_PAGERDUTY_ROUTING_KEY; then
  { printf '[channel.live-pagerduty]\nkind = "pagerduty"\nrouting_key = "env:AO_LIVE_PAGERDUTY_ROUTING_KEY"\n'; url_line AO_LIVE_PAGERDUTY_URL; echo; } >> "$AO_NOTIFY_CONFIG"; LIVE="$LIVE live-pagerduty"; OPEN="$OPEN live-pagerduty"
else skipped pagerduty AO_LIVE_PAGERDUTY_ROUTING_KEY; fi
if have AO_LIVE_JSM_API_KEY; then
  { printf '[channel.live-jsm]\nkind = "opsgenie"\nflavor = "jsm"\napi_key = "env:AO_LIVE_JSM_API_KEY"\n'; url_line AO_LIVE_JSM_URL; echo; } >> "$AO_NOTIFY_CONFIG"; LIVE="$LIVE live-jsm"; OPEN="$OPEN live-jsm"
else skipped "jira service management" AO_LIVE_JSM_API_KEY; fi
if have AO_LIVE_TWILIO_ACCOUNT_SID AO_LIVE_TWILIO_AUTH_TOKEN AO_LIVE_TWILIO_FROM AO_LIVE_TWILIO_TO; then
  { printf '[channel.live-twilio]\nkind = "twilio"\naccount_sid = "%s"\nauth_token = "env:AO_LIVE_TWILIO_AUTH_TOKEN"\nfrom = "%s"\nto = ["%s"]\n' "$AO_LIVE_TWILIO_ACCOUNT_SID" "$AO_LIVE_TWILIO_FROM" "$AO_LIVE_TWILIO_TO"; url_line AO_LIVE_TWILIO_URL; echo; } >> "$AO_NOTIFY_CONFIG"; LIVE="$LIVE live-twilio"
else skipped twilio "AO_LIVE_TWILIO_ACCOUNT_SID, _AUTH_TOKEN, _FROM, _TO"; fi
if have AO_LIVE_SNS_REGION AO_LIVE_SNS_ACCESS_KEY_ID AO_LIVE_SNS_SECRET_ACCESS_KEY && { have AO_LIVE_SNS_TOPIC_ARN || have AO_LIVE_SNS_PHONE; }; then
  { printf '[channel.live-sns]\nkind = "sns"\nregion = "%s"\naccess_key_id = "env:AO_LIVE_SNS_ACCESS_KEY_ID"\nsecret_access_key = "env:AO_LIVE_SNS_SECRET_ACCESS_KEY"\n' "$AO_LIVE_SNS_REGION"
    if have AO_LIVE_SNS_TOPIC_ARN; then printf 'topic_arn = "%s"\n' "$AO_LIVE_SNS_TOPIC_ARN"; else printf 'phone_numbers = ["%s"]\n' "$AO_LIVE_SNS_PHONE"; fi
    url_line AO_LIVE_SNS_URL; echo; } >> "$AO_NOTIFY_CONFIG"; LIVE="$LIVE live-sns"
else skipped sns "AO_LIVE_SNS_REGION, _ACCESS_KEY_ID, _SECRET_ACCESS_KEY and _TOPIC_ARN or _PHONE"; fi
if have AO_LIVE_SERVICENOW_INSTANCE AO_LIVE_SERVICENOW_USERNAME AO_LIVE_SERVICENOW_PASSWORD; then
  printf '[channel.live-servicenow]\nkind = "servicenow"\ninstance = "%s"\nusername = "%s"\npassword = "env:AO_LIVE_SERVICENOW_PASSWORD"\nmode = "incident"\n\n' "$AO_LIVE_SERVICENOW_INSTANCE" "$AO_LIVE_SERVICENOW_USERNAME" >> "$AO_NOTIFY_CONFIG"; LIVE="$LIVE live-servicenow"; OPEN="$OPEN live-servicenow"
else skipped servicenow "AO_LIVE_SERVICENOW_INSTANCE, _USERNAME, _PASSWORD"; fi

RUN="live-$(date -u +%Y%m%dT%H%M%SZ)"
# record <channel> <action> <send output>: the destination's line of the output is the verdict
record() {
  local line kind
  line=$(grep -E "^$1 +" "$3" | head -1)
  kind=$(echo "$line" | awk '{print $2}')
  if echo "$line" | grep -qE "^$1 +[a-z0-9-]+ +ok( |$)"; then ok "$1 $2: ${line#"$1"}"; else no "$1 $2: ${line:-no line in the answer}"; fi
  [ -z "$RECORD" ] || python3 -c 'import json,sys; c,a,l,k,r=sys.argv[1:6]; print(json.dumps({"run":r,"destination":c,"kind":k,"action":a,"ok":" ok" in l.replace(c,"",1)[:40],"answer":" ".join(l.split()[3:])}))' "$1" "$2" "$line" "$kind" "$RUN" >> "$RECORD"
}
if [ -n "$LIVE" ]; then
  if ! "$AOEX_NTFR" channels > "$A/channels.out" 2>&1; then cat "$A/channels.out"; no "the accounts' configuration is refused"; LIVE=""; OPEN=""; fi
fi
if [ -n "$LIVE" ]; then
  # shellcheck disable=SC2046
  "$AOEX_NTFR" send --event wfen.run.failed --severity error --title "live run $RUN failed" --text 'step load exited 3 (a test of the AO notifier)' --field run="$RUN" --field card=nightly $(for c in $LIVE; do printf -- '--channel %s ' "$c"; done) > "$A/send.out" 2>&1
  for c in $LIVE; do record "$c" trigger "$A/send.out"; done
fi
if [ -n "$OPEN" ]; then
  sleep 2
  # shellcheck disable=SC2046
  "$AOEX_NTFR" send --event wfen.run.recovered --severity info --title "live run $RUN recovered" --field run="$RUN" --field card=nightly $(for c in $OPEN; do printf -- '--channel %s ' "$c"; done) > "$A/resolve.out" 2>&1
  for c in $OPEN; do record "$c" resolve "$A/resolve.out"; done
fi
fi

echo "notify-live: $pass passed, $fail failed, $skip skipped"
[ "$fail" = 0 ]
