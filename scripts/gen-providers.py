#!/usr/bin/env python3
"""ntfr's providers: the outside destinations the shared notifier DELIVERS
to (user 2026-11-25: "all providers of all families should be displayed like
in prot").

Writes specs/extension-points.yaml (the point ntfr HOSTS) and one manifest
part per destination product in specs/providers/<provider>.yaml (ao/docs/md/
provider-concept.md §2.3). A destination is a `[channel.<name>]` of
notify.toml; its `kind` is the selection key. The destination `icsf` is AO's
own ICT service management, no outside system: it has no part.

`state` is true to the code: `live` only where a run against a real system
is on record. No destination has one today — scripts/notify-live.sh checks
smtp, ntfy, Alertmanager, Gotify, Matrix and syslog against real servers in
containers, but it is no gate scenario and no run of it is recorded; the
other destinations are tested against local mock servers. So every part is
`partial`, and its note says what it was proven against. Run it from the
repository root; it writes (--check compares):

    scripts/gen-providers.py && aoex prvd check

    scripts/gen-providers.py            write the parts and specs/extension-points.yaml
    scripts/gen-providers.py --check    write nothing; exit 1 when a file is stale
"""
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "specs" / "providers"

CHECK = "--check" in sys.argv[1:]      # compare with the committed files, write nothing; exit 1 when one is stale
WRITTEN, STALE = set(), []


def put(path, text):
    """Write `text` to `path` — with --check compare instead."""
    WRITTEN.add(path)
    if not CHECK:
        path.write_text(text)
    elif not path.is_file() or path.read_text() != text:
        STALE.append(path)


def drop(path):
    """Remove a part no row writes any more — with --check it is stale."""
    if CHECK:
        if path not in WRITTEN:
            STALE.append(path)
    else:
        path.unlink()


def checked():
    """--check: say what is stale and exit (0 current, 1 stale)."""
    if CHECK:
        for p in STALE:
            print(f"stale: {p.relative_to(ROOT)} — run scripts/gen-providers.py")
        print(f"{len(WRITTEN)} file(s), {len(STALE)} stale")
        sys.exit(1 if STALE else 0)

CHANNEL = "ntfr.channel@1"
L = "ntfr-lib"
T = "tiny"
MOCK = "proven against a local mock server in the unit tests only — its real endpoint is not free and local"


def live_script(server):
    return (f"scripts/notify-live.sh checks it against {server} in a container on the loopback; the script is no gate scenario and no run of it "
            f"is on record, so it does not count as proven")


def ch(kind, how, proof, ops=("send", "test"), crate=L, edition=T):
    return (CHANNEL, kind, crate, list(ops), edition, "partial", f"`kind = \"{kind}\"` — {how}; {proof}")


# a service desk: the add-on ntfr.enterprise
DESK = {"ops": ("send", "resolve", "sync", "test"), "crate": "ntfr-dest-itsm", "edition": "enterprise"}
M = "messaging"
# (provider, title, vendor, class, subclass, also, what ntfr does with it, supports, connections, [contributions])
P = [
    ("smtp", "SMTP mail servers", "the IETF (RFC 5321) — Postfix, Exchange, any relay", M, "", [],
     "a text mail per event through a mail server", [], [],
     [ch("smtp", "SMTP with `tls = none | starttls | tls` and AUTH PLAIN; `send --mail-to` reaches one ad hoc",
         "the scenario notify delivers to a local SMTP sink (fixtures/notify/sink.py), or to a mailpit when MAILPIT_SMTP is set; " + live_script("mailpit"))]),
    ("webhook", "HTTP webhook receivers", "any HTTP receiver", M, "", [],
     "an event posted as JSON to any HTTP receiver", [], [],
     [ch("webhook", "POST JSON with an optional Bearer token and an HMAC-SHA256 signature; `send --webhook-url` reaches one ad hoc",
         "the scenarios notify and notify-routes deliver to a local HTTP sink (fixtures/notify/sink.py) — the receiver is the operator's own, there is no product to prove it on")]),
    ("slack", "Slack", "Salesforce (Slack)", M, "", [],
     "a message per event into a Slack channel", [], [],
     [ch("slack", "an incoming webhook (also `kind = \"chat\"` with `flavor = \"slack\"`)", "the scenario notify posts the Slack payload to a local HTTP sink; " + MOCK)]),
    ("microsoft-teams", "Microsoft Teams", "Microsoft", M, "", [],
     "a message per event into a Teams channel", [], [],
     [ch("teams", "a Teams workflow's webhook URL (also `kind = \"chat\"` with `flavor = \"teams\"`)", MOCK)]),
    ("mattermost", "Mattermost", "Mattermost Inc.", M, "", [],
     "a message per event into a Mattermost channel", [], [],
     [ch("mattermost", "an incoming webhook (also `kind = \"chat\"` with `flavor = \"mattermost\"`)", MOCK)]),
    ("matrix", "Matrix homeservers", "the Matrix.org Foundation — Synapse, Conduit, Dendrite", M, "", [],
     "a message per event into a Matrix room", [], [],
     [ch("matrix", "the client-server API with an access token", live_script("a Matrix homeserver (conduit v0.9.0)"))]),
    ("google-chat", "Google Chat", "Google", M, "", [],
     "a message per event into a Google Chat space", [], [],
     [ch("google-chat", "a space's incoming webhook, a `cardsV2` card; `thread = true` keeps an alert and its resolution in one thread",
         "the scenario notify-more-channels posts it to a local HTTP sink; " + MOCK)]),
    ("rocket-chat", "Rocket.Chat", "Rocket.Chat Technologies", M, "", [],
     "a message per event into a Rocket.Chat channel", [], [],
     [ch("rocketchat", "an incoming webhook integration, an attachment in the severity's colour",
         "the scenario notify-more-channels posts it to a local HTTP sink; " + MOCK)]),
    ("discord", "Discord", "Discord Inc.", M, "", [],
     "a message per event into a Discord channel", [], [],
     [ch("discord", "a channel webhook, an embed in the severity's colour",
         "the scenario notify-more-channels posts it to a local HTTP sink; " + MOCK)]),
    ("telegram", "Telegram", "Telegram Messenger", M, "", [],
     "a message per event into a Telegram chat, group or channel", [], [],
     [ch("telegram", "the Bot API's sendMessage (HTML), the bot token by reference",
         "the scenario notify-more-channels posts it to a local HTTP sink standing in for the Bot API; " + MOCK)]),
    ("pagerduty", "PagerDuty", "PagerDuty", M, "", [],
     "an on-call incident triggered per problem and resolved with it", [], [],
     [ch("pagerduty", "the Events API v2: trigger, and resolve by the dedup key; the acknowledgement read back by the REST API v2 (List incidents by incident_key, with `api_token`)", MOCK, ("send", "resolve", "sync", "test"))]),
    ("opsgenie", "Opsgenie · Jira Service Management", "Atlassian", M, "", [],
     "an on-call alert created per problem and closed with it", [], [],
     [ch("opsgenie", "the Alerts API: create, and close by alias; `flavor = \"jsm\"` for Jira Service Management's ops integration; the acknowledgement read back by Get alert (by alias; jsm: the JSM Operations REST API Get alert by alias with an Atlassian API token)", MOCK, ("send", "resolve", "sync", "test"))]),
    ("splunk-on-call", "Splunk On-Call (VictorOps)", "Splunk (Cisco)", M, "", [],
     "an on-call incident triggered per problem and recovered with it", [], [],
     [ch("splunk-oncall", "the REST endpoint integration: `entity_id` = the dedup key, RECOVERY on resolve; the acknowledgement and the resolution read back by the public API's incident list",
         "the scenario notify-more-channels posts it to a local HTTP sink, notify-overrides reads it back from a stand-in; " + MOCK, ("send", "resolve", "sync", "test"))]),
    ("prometheus-alertmanager", "Prometheus Alertmanager", "the Prometheus project (CNCF)", "monitoring", "", [],
     "an alert posted per problem; its resolution ends it", ["Alertmanager 0.27"], [],
     [ch("alertmanager", "POST /api/v2/alerts; a resolution sends `endsAt`; a silence over the alert read back as its acknowledgement (GET /api/v2/alerts, /api/v2/silence)", live_script("an Alertmanager v0.27.0"), ("send", "resolve", "sync", "test"))]),
    ("twilio", "Twilio SMS", "Twilio", M, "", [],
     "an SMS per event", [], [],
     [ch("twilio", "Programmable Messaging", MOCK)]),
    ("aws-sns", "Amazon SNS", "Amazon Web Services", M, "", [],
     "an SMS or a topic message per event", [], [],
     [ch("sns", "`Publish`, signed with Signature Version 4", MOCK)]),
    ("ntfy", "ntfy", "the ntfy project", M, "", [],
     "a push notification per event through an ntfy server", ["ntfy 2.11"], [],
     [ch("ntfy", "JSON publish (default server https://ntfy.sh)", live_script("an ntfy v2.11.0"))]),
    ("gotify", "Gotify", "the Gotify project", M, "", [],
     "a push notification per event through a Gotify server", ["Gotify 2.5"], [],
     [ch("gotify", "POST /message with an application token", live_script("a Gotify 2.5.0"))]),
    ("syslog", "syslog (RFC 5424, RFC 3164)", "the IETF — rsyslog, syslog-ng, device senders and SIEMs", "monitoring", "", [],
     "an event written to a syslog collector or SIEM", [], [],
     [ch("syslog", "RFC 5424 over UDP, TCP or TLS; CEF with `format = \"cef\"`",
         "scripts/notify-live.sh checks it against plain listeners (UDP, TCP, and TLS through `openssl s_server`), not against a syslog daemon or a SIEM; no run of it is on record")]),
    ("snmp", "SNMP notifications (RFC 3416, RFC 3414)", "the IETF — network management stations and SNMP notification receivers (net-snmp snmptrapd)", "network", "switching", ["monitoring"],
     "an event sent as an SNMP trap or inform to a network management station", ["net-snmp 5.9"], [],
     [ch("snmp", "SNMPv2c trap or inform, SNMPv3 trap (USM: HMAC-SHA-1/-256/-512, AES-128) over UDP; the MIB is specs/mibs/AO-NOTIFICATION-MIB.txt",
         "the scenario notify-snmp delivers to net-snmp's snmptrapd on the loopback (v2c trap, v2c inform acknowledged, v3 authenticated, v3 encrypted); no run against a vendor's network management system is on record")]),
    ("splunk", "Splunk HTTP Event Collector", "Splunk (Cisco)", "monitoring", "", [],
     "an event written to a Splunk index", [], [],
     [ch("splunk-hec", "POST /services/collector/event with `Authorization: Splunk <token>`, the event JSON as `event`",
         "the scenario notify-more-channels posts it to a local HTTP sink; " + MOCK)]),
    ("servicenow", "ServiceNow", "ServiceNow", "itsm", "", [],
     "the two-way ITOM link — an AO problem becomes an Event Management event or an incident, and the ticket's number and state flow back", [], ["servicenow"],
     [ch("servicenow", "`mode = \"event\"` (POST /api/global/em/jsonv2) or `mode = \"incident\"` (the Table API); `aoex ntfr sync tickets` reads the ticket back and acknowledges the AO problem; the credentials inline by reference or a prvd connection of type `servicenow`",
         "proven against a fake instance answering the Table API and the Event Management inbound API with the documented answers (scenario notify-servicenow) — no ServiceNow instance is reachable from the lab",
         **DESK)]),
    ("jira-service-management", "Jira Service Management", "Atlassian", "itsm", "", [],
     "a ticket per alert — updated, resolved with it, its number and state read back", ["Jira Cloud", "Jira Data Center"], [],
     [ch("jira-sm", "the REST API v2: an issue of a service project, its notes as internal comments, resolved by the workflow's transition",
         "proven against a stand-in with the documented answers (scenario notify-service-desks) — no Jira instance has been reached", **DESK)]),
    ("jira", "Jira", "Atlassian", "documents", "planning", ["itsm"],
     "an issue per alert in a project that is no service project — updated, resolved with it, its number and state read back", ["Jira Cloud", "Jira Data Center"], [],
     [ch("jira", "the REST API v2: an issue (default a Task) of any project, its notes as comments, resolved by the workflow's transition",
         "proven against a stand-in with the documented answers (scenario notify-service-desks) — no Jira instance has been reached", **DESK)]),
    ("bmc-helix-itsm", "BMC Helix ITSM", "BMC", "itsm", "", [],
     "a ticket per alert — updated, resolved with it, its number and state read back", [], [],
     [ch("bmc", "the platform REST API: an incident of HPD:IncidentInterface_Create, its notes as work log entries",
         "proven against a stand-in with the documented answers (scenario notify-service-desks) — no BMC Helix instance has been reached", **DESK)]),
]

HEAD = """# ntfr's manifest part for this provider (ao/docs/md/provider-concept.md
# §2.3): what ntfr does with the outside system for ITS purpose — delivering
# a notification to it. WRITTEN BY scripts/gen-providers.py — edit the
# script, not this file. Checked by `aoex prvd check`. `state: partial` =
# wired, proven against a mock, a stand-in or an unrecorded live check only;
# the note says which.
"""

POINTS = """# The extension point ntfr HOSTS (ao/docs/md/provider-concept.md §2.3): the
# destinations a notification is delivered to. A part in
# specs/providers/<p>.yaml names it as ntfr.channel@1; `aoex prvd check`
# refuses an undeclared point. WRITTEN BY scripts/gen-providers.py.
family: ntfr
points:
  - id: ntfr.channel
    contract: 1
    what: delivers an event to one outside destination — a mail, a chat message, an on-call alert, a push, a syslog line, an SNMP trap, a ticket — and resolves or syncs it where the destination can
    rust: ntfr_lib::channels::Channel
    protocol: {operations: [send, resolve, sync, test]}
    selection: "`kind = \\"<kind>\\"` of a `[channel.<name>]` in notify.toml; `aoex ntfr channels` lists them"
    external: false
"""


def q(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


ORDER = {"live": 0, "partial": 1, "planned": 2, "stub": 3}


def part(p, title, vendor, cls, sub, also, what, sup, conns, contribs):
    state = min((c[5] for c in contribs), key=ORDER.get)
    if state != "live":
        sup = [s.replace(" (tested)", "") for s in sup]
    y = HEAD + f"provider: {p}\ntitle: {q(title)}\nvendor: {q(vendor)}\nwhat: {q(what)}\nclass: {cls}\n"
    if sub:
        y += f"subclass: {sub}\n"
    if also:
        y += f"also: [{', '.join(also)}]\n"
    y += "version: 0.1.0\n"
    if sup:
        y += "supports:\n" + "".join(f"  - {q(s)}\n" for s in sup)
    y += f"state: {state}\nlicence: Proprietary\n"
    if conns:
        y += f"connections: [{', '.join(conns)}]\n"
    y += "contributes:\n"
    for point, name, crate, ops, edition, st, note in contribs:
        y += (f"  - point: {point}\n    name: {name}\n    load: builtin\n    crate: {crate}\n"
              f"    operations: [{', '.join(ops)}]\n    edition: {edition}\n    state: {st}\n    note: {q(note)}\n")
    return y


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    names, counts = set(), {}
    for row in P:
        text = part(*row)
        put(OUT / f"{row[0]}.yaml", text)
        names.add(f"{row[0]}.yaml")
        st = text.split("\nstate: ")[1].split("\n")[0]
        counts[st] = counts.get(st, 0) + 1
    for old in OUT.glob("*.yaml"):
        if old.name not in names and "gen-providers.py" in old.read_text():
            drop(old)
    put(ROOT / "specs" / "extension-points.yaml", POINTS)
    checked()
    print(f"wrote {len(names)} part(s) {counts} and specs/extension-points.yaml")


if __name__ == "__main__":
    main()
