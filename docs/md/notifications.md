# Notifications — the shared notifier of family ao

User decision C1 of the gap round (2026-10-30): **"use ao"**. One notifier,
owned by the platform family `ao`, carries every family's notifications —
mail, webhook, chat and PagerDuty. A family that has to tell a person something hands
the notifier an *event*; it does not own channels of its own.

| piece | where |
|---|---|
| the library | `ao-ao/lib/notify` — crate `ao-notify` (MIT, like `msgh-lib`) |
| the command | `aoex ao notify send \| test \| channels` — binary `aoex-ao` (`ao-ao/cli`) |
| the configuration | `$AO_HOME/config/ao/notify.toml` (`AO_NOTIFY_CONFIG` names another file) |
| the scenario | `ao-ao/specs/test/cli/wf/notify.yaml` |

## Channels

| kind | transport | payload |
|---|---|---|
| `smtp` | SMTP: `tls = none \| starttls \| tls` (default `starttls`, port 587; `tls` 465; `none` 25), AUTH PLAIN with `username` + `password` | a text mail: subject `[AO] [<severity>] <title>`, body = text, the event's fields, event, severity, host, time |
| `webhook` | HTTP POST, `Content-Type: application/json`, `token` → `Authorization: Bearer …`, optional plain `headers` | the event as JSON: `event`, `source`, `kind`, `severity`, `title`, `text`, `fields`, `link`, `at`, `host` |
| `chat` | HTTP POST to an incoming webhook | typed by `flavor`: `slack` and `mattermost` → `{"text": "*[SEVERITY] title*\n…", "username"?, "channel"?}`; `teams` → a message with an Adaptive Card (title, text, a fact set, an *Open* action for the link) — what a Teams workflow's "post when a webhook request is received" takes |
| `pagerduty` | HTTP POST to PagerDuty's Events API v2 (`url` defaults to `https://events.pagerduty.com/v2/enqueue`) | a `trigger` alert: summary = title, severity, source = host, component = family, the fields as custom details, `dedup_key` = event + run (or sla, asset); `routing_key` by reference |

## Routes

A route sends events to channels:

```toml
[[route]]
events = ["wfen.run.failed", "wfen.run.held", "wfen.sla.*"]   # exact, prefix.*, or *
min_severity = "warning"                                      # info | warning | error | critical
channels = ["ops-mail", "ops-chat"]
```

An event goes to every channel of every route that matches it, each channel
once. An event no route names goes nowhere — `send` says so and exits 0.
`send --channel C` and `test` go to the named channels past the routes.
`send --webhook-url URL` and `send --mail-to ADDR [--mail-via C]` are ad-hoc
targets: an alert rule that names its own URL or recipients (the latter
through the mail server of an smtp channel).

## Secrets by reference

A password or a token is **never plain** in the file: it is `env:NAME` or
`file:PATH` (`$AO_HOME`, `$AO_DATA` and other `$NAME`s expand). A plain value
is refused when the file is read — `aoex ao notify channels` names the
problem and exits 1. A URL may be plain or a reference; a chat incoming
webhook URL carries its own secret, so a reference is the better choice
there. `channels` never prints a secret: a referenced URL shows its
reference, a plain one only its scheme and host. The file belongs under
`$AO_HOME/config/ao/` (never the account's `~/.config`, fleet rule
2026-10-19), mode 600 when it names files of secrets.

## The events the families raise

| event | severity | raised by | fields |
|---|---|---|---|
| `wfen.run.failed` | error | the workflow engine, at the end of a top-level run that failed | `run`, `card`, `failed_step`, `family`, `user` |
| `wfen.run.held` | warning | `aoex wfen operate hold` | `run`, `card`, `by` (text: the reason) |
| `wfen.run.released` | info | `aoex wfen operate release` | `run`, `card`, `by` |
| `wfen.sla.at-risk` | warning | the workflow daemon's schedule tick, once per SLA, day and verdict | `sla`, `for`, `run`, `deadline`, `forecast_end` |
| `wfen.sla.breached`, `wfen.sla.missed` | error | the same | the same |
| `wfen.run.completed` | info | the old enterprise server's alert rules (`wfen-daemon`) | `run`, `card` |
| `moni.problem.opened`, `.escalated`, `.resolved` | the problem's (resolved: info) | moni's watch, through an action `kind: notify` | `trigger`, `asset`, `level` |
| `ao.test` | info | `aoex ao notify test` | `config` |

The engine says what it delivered as messages of the run (WFEN2006I
delivered, WFEN2007W not delivered); a notification never fails the work.
`AO_WFEN_NOTIFY=off` switches the engine's notifications off.

## How a family calls it

Through the command, today: `aoex ao notify send --json --event … --title …
[--severity …] [--text …] [--field K=V]… [--channel C]…` (`AO_NOTIFY_BIN`
names the binary, else `aoex-ao` on the PATH). The answer on stdout is
`{"delivered": [{"channel", "kind", "ok", "detail"}], "ok"}`; exit 1 when a
delivery failed. A host without the notifier notifies nobody — the families
stay buildable and runnable without family ao's binary. wfen (failed runs,
SLA alerts, holds), its old enterprise server's alert rules, and moni's
`notify` action call it this way.

The crate `ao-notify` is the same implementation as a library. A family may
link it once ao-ao's workspace is published and tagged with a cut (until
then a git dependency on `ao-ao` cannot resolve).

## Testing it

The scenario runs against local sinks (`fixtures/notify/sink.py`: an SMTP
server and an HTTP receiver on free loopback ports). With a mailpit running
— `podman run -d --name ao-mailpit -p 127.0.0.1:1025:1025 -p
127.0.0.1:8025:8025 docker.io/axllent/mailpit` — and
`MAILPIT_SMTP=127.0.0.1:1025 MAILPIT_API=http://127.0.0.1:8025` set, the mail
goes to mailpit and is read back through its API.

## Still to wire

mftr (transfer failures, O3), ctpl (approvals and request states, O7) and
svif (incident escalation) raise their events through the same command; their
own channel code is to be removed when they do.
